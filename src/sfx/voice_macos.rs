//! Low-latency macOS audio via `AudioToolbox` (`AudioQueue`) with an in-process float32 mixer,
//! falling back to `afplay` if CoreAudio is unavailable.

use std::{
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

use super::{
    mixer::{mix_all, stop_voice, ActiveVoice, Source, CHUNK_FRAMES, MAX_SILENCE_SECS},
    voice_unix::Voice as SubprocessVoice,
    RATE,
};

const BUFFER_COUNT: usize = 3;
/// A queue that plays asks for more sound about 86 times a second. One that did not ask for this
/// long has stopped, for example because its headphones are gone.
const STALLED_AFTER: Duration = Duration::from_secs(2);
const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const K_LINEAR_PCM_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
const K_LINEAR_PCM_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;

type AudioQueueRef = *mut c_void;
type AudioQueueBufferRef = *mut AudioQueueBuffer;
type AudioQueueOutputCallback =
    unsafe extern "C" fn(*mut c_void, AudioQueueRef, AudioQueueBufferRef);

#[repr(C)]
struct AudioStreamBasicDescription {
    m_sample_rate: f64,
    m_format_id: u32,
    m_format_flags: u32,
    m_bytes_per_packet: u32,
    m_frames_per_packet: u32,
    m_bytes_per_frame: u32,
    m_channels_per_frame: u32,
    m_bits_per_channel: u32,
    m_reserved: u32,
}

#[repr(C)]
struct AudioQueueBuffer {
    m_audio_data_bytes_capacity: u32,
    m_audio_data: *mut c_void,
    m_audio_data_byte_size: u32,
    m_user_data: *mut c_void,
    m_packet_description_capacity: u32,
    m_packet_descriptions: *mut c_void,
    m_packet_description_count: u32,
}

#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn AudioQueueNewOutput(
        in_format: *const AudioStreamBasicDescription,
        in_callback_proc: AudioQueueOutputCallback,
        in_user_data: *mut c_void,
        in_callback_run_loop: *mut c_void,
        in_callback_run_loop_mode: *const c_void,
        in_flags: u32,
        out_aq: *mut AudioQueueRef,
    ) -> i32;
    fn AudioQueueAllocateBuffer(
        in_aq: AudioQueueRef,
        in_buffer_byte_size: u32,
        out_buffer: *mut AudioQueueBufferRef,
    ) -> i32;
    fn AudioQueueEnqueueBuffer(
        in_aq: AudioQueueRef,
        in_buffer: AudioQueueBufferRef,
        in_num_packet_descs: u32,
        in_packet_descs: *const c_void,
    ) -> i32;
    fn AudioQueueStart(in_aq: AudioQueueRef, in_start_time: *const c_void) -> i32;
    fn AudioQueueDispose(in_aq: AudioQueueRef, in_immediate: u8) -> i32;
}

struct QueueState {
    handle: Option<usize>,
    close_requested: bool,
}

struct MacMixer {
    voices: Mutex<Vec<ActiveVoice>>,
    queue: Mutex<QueueState>,
    reaper_wake: Condvar,
    idle_chunks: AtomicU32,
    healthy: AtomicBool,
    created: Instant,
    /// When the queue last asked for sound, in milliseconds after `created`.
    asked_at: AtomicU64,
}

impl MacMixer {
    fn global() -> Option<&'static Self> {
        static MIXER: OnceLock<MacMixer> = OnceLock::new();
        let mixer = MIXER.get_or_init(|| Self {
            voices: Mutex::new(Vec::new()),
            queue: Mutex::new(QueueState {
                handle: None,
                close_requested: false,
            }),
            reaper_wake: Condvar::new(),
            idle_chunks: AtomicU32::new(0),
            healthy: AtomicBool::new(true),
            created: Instant::now(),
            asked_at: AtomicU64::new(0),
        });
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            let ok = thread::Builder::new()
                .name("audio-reaper".into())
                .spawn(move || mixer.reap_loop())
                .is_ok();
            if !ok {
                mixer.healthy.store(false, Ordering::Release);
            }
        });
        mixer.healthy.load(Ordering::Acquire).then_some(mixer)
    }

    fn start(&'static self, id: u64, source: Source, active: Arc<AtomicBool>) -> bool {
        if !self.healthy.load(Ordering::Acquire) {
            return false;
        }
        self.drop_stalled_queue();
        {
            let Ok(mut voices) = self.voices.lock() else {
                return false;
            };
            voices.retain(|v| v.id != id);
            active.store(true, Ordering::Release);
            voices.push(ActiveVoice { id, source, active });
        }
        self.idle_chunks.store(0, Ordering::Release);
        if !self.ensure_running() {
            if let Ok(mut voices) = self.voices.lock() {
                for v in voices.drain(..) {
                    v.active.store(false, Ordering::Release);
                }
            }
            return false;
        }
        true
    }

    fn stop(&self, id: u64) {
        if let Ok(mut voices) = self.voices.lock() {
            stop_voice(&mut voices, id);
        }
    }

    fn note_asked(&self) {
        let now = self.created.elapsed().as_millis() as u64;
        self.asked_at.store(now, Ordering::Release);
    }

    /// Whether the queue stopped asking for sound. Only means something while there is a queue.
    fn is_stalled(&self) -> bool {
        let asked_at = Duration::from_millis(self.asked_at.load(Ordering::Acquire));
        self.created.elapsed().saturating_sub(asked_at) > STALLED_AFTER
    }

    /// Lets the next sound open a new queue when this one has stopped. What it did not play is
    /// too old to be heard now.
    fn drop_stalled_queue(&self) {
        let Ok(mut q) = self.queue.lock() else {
            return;
        };
        if q.handle.is_none() || !self.is_stalled() {
            return;
        }
        if let Some(raw) = q.handle.take() {
            // SAFETY: the queue is owned by `self.queue`, and nothing uses it after this. Its
            // callback never waits for that lock, so this cannot deadlock.
            unsafe { AudioQueueDispose(raw as AudioQueueRef, 1) };
        }
        if let Ok(mut voices) = self.voices.lock() {
            for v in voices.drain(..) {
                v.active.store(false, Ordering::Release);
            }
        }
    }

    fn ensure_running(&'static self) -> bool {
        let Ok(mut q) = self.queue.lock() else {
            return false;
        };
        q.close_requested = false;
        if q.handle.is_some() {
            return true;
        }
        let format = AudioStreamBasicDescription {
            m_sample_rate: f64::from(RATE),
            m_format_id: K_AUDIO_FORMAT_LINEAR_PCM,
            m_format_flags: K_LINEAR_PCM_FORMAT_FLAG_IS_FLOAT | K_LINEAR_PCM_FORMAT_FLAG_IS_PACKED,
            m_bytes_per_packet: 4,
            m_frames_per_packet: 1,
            m_bytes_per_frame: 4,
            m_channels_per_frame: 1,
            m_bits_per_channel: 32,
            m_reserved: 0,
        };
        let mut aq: AudioQueueRef = ptr::null_mut();
        let user_data = (self as *const Self as *mut Self).cast::<c_void>();
        // SAFETY: `self` has `'static` lifetime, `format` is valid for the call, and
        // `audio_callback` matches `AudioQueueOutputCallback`.
        let status = unsafe {
            AudioQueueNewOutput(
                &format,
                audio_callback,
                user_data,
                ptr::null_mut(),
                ptr::null(),
                0,
                &mut aq,
            )
        };
        if status != 0 || aq.is_null() {
            return false;
        }
        let byte_size = (CHUNK_FRAMES * std::mem::size_of::<f32>()) as u32;
        for _ in 0..BUFFER_COUNT {
            let mut buf: AudioQueueBufferRef = ptr::null_mut();
            // SAFETY: `aq` is a live queue created above; `buf` is allocated and owned by `aq`.
            unsafe {
                if AudioQueueAllocateBuffer(aq, byte_size, &mut buf) != 0 || buf.is_null() {
                    AudioQueueDispose(aq, 1);
                    return false;
                }
                (*buf).m_audio_data_byte_size = byte_size;
                ptr::write_bytes((*buf).m_audio_data.cast::<u8>(), 0, byte_size as usize);
                if AudioQueueEnqueueBuffer(aq, buf, 0, ptr::null()) != 0 {
                    AudioQueueDispose(aq, 1);
                    return false;
                }
            }
        }
        self.note_asked();
        // SAFETY: `aq` has `BUFFER_COUNT` enqueued buffers and is ready to start.
        if unsafe { AudioQueueStart(aq, ptr::null()) } != 0 {
            // SAFETY: `aq` was created above and failed to start.
            unsafe { AudioQueueDispose(aq, 1) };
            return false;
        }
        q.handle = Some(aq as usize);
        true
    }

    /// Disposes idle `AudioQueue` instances outside the real-time audio callback (Apple forbids
    /// calling `AudioQueueDispose` from within the callback itself). Holding `self.queue` across
    /// `AudioQueueDispose` prevents a new queue from racing with in-flight callbacks of the old
    /// one and cannot deadlock because `audio_callback` only uses `try_lock()` on `self.queue`.
    fn reap_loop(&self) {
        let Ok(mut q) = self.queue.lock() else {
            return;
        };
        loop {
            while !q.close_requested {
                let Ok(next) = self.reaper_wake.wait(q) else {
                    return;
                };
                q = next;
            }
            q.close_requested = false;
            let still_empty = self.voices.lock().is_ok_and(|v| v.is_empty());
            if !still_empty {
                continue;
            }
            if let Some(raw) = q.handle.take() {
                let aq = raw as AudioQueueRef;
                // SAFETY: `aq` is owned by `self.queue` and we already flushed `BUFFER_COUNT`
                // silent buffers before requesting close; `AudioQueueDispose(aq, 1)` stops the
                // queue synchronously and waits for any in-flight callback to return.
                unsafe {
                    AudioQueueDispose(aq, 1);
                }
            }
        }
    }
}

unsafe extern "C" fn audio_callback(
    user_data: *mut c_void,
    aq: AudioQueueRef,
    buf: AudioQueueBufferRef,
) {
    if user_data.is_null() || buf.is_null() {
        return;
    }
    // SAFETY: `user_data` points to the `'static` `MacMixer` singleton.
    let mixer = &*(user_data as *const MacMixer);
    mixer.note_asked();
    let mut mix = [0.0_f32; CHUNK_FRAMES];
    let has_work = mixer
        .voices
        .lock()
        .is_ok_and(|mut voices| mix_all(&mut voices, &mut mix));

    let capacity = (*buf).m_audio_data_bytes_capacity as usize;
    let byte_size = std::mem::size_of_val(&mix).min(capacity);
    ptr::copy_nonoverlapping(
        mix.as_ptr().cast::<u8>(),
        (*buf).m_audio_data.cast::<u8>(),
        byte_size,
    );
    (*buf).m_audio_data_byte_size = byte_size as u32;

    // Always re-enqueue so the queue never stalls with 0 live buffers if a new sound arrives
    // before `reap_loop` disposes it (or if `try_lock` contends).
    let _ = AudioQueueEnqueueBuffer(aq, buf, 0, ptr::null());

    if has_work {
        mixer.idle_chunks.store(0, Ordering::Release);
    } else {
        let idle = mixer.idle_chunks.fetch_add(1, Ordering::AcqRel) + 1;
        if idle > BUFFER_COUNT as u32 {
            if let Ok(mut q) = mixer.queue.try_lock() {
                q.close_requested = true;
                mixer.reaper_wake.notify_one();
            }
        }
    }
}

enum Backend {
    CoreAudio {
        mixer: &'static MacMixer,
        id: u64,
        active: Arc<AtomicBool>,
    },
    Subprocess(SubprocessVoice),
}

pub struct Voice(Backend);

impl Voice {
    /// Returns `None` when no audio backend is available.
    pub fn open() -> Option<Self> {
        if let Some(mixer) = MacMixer::global() {
            static NEXT_ID: AtomicU64 = AtomicU64::new(1);
            return Some(Self(Backend::CoreAudio {
                mixer,
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                active: Arc::new(AtomicBool::new(false)),
            }));
        }
        SubprocessVoice::open().map(|v| Self(Backend::Subprocess(v)))
    }

    pub fn is_idle(&mut self) -> bool {
        match &mut self.0 {
            // A voice of a stopped queue never ends by itself, and would keep its place forever.
            Backend::CoreAudio { mixer, active, .. } => {
                !active.load(Ordering::Acquire) || mixer.is_stalled()
            }
            Backend::Subprocess(v) => v.is_idle(),
        }
    }

    pub fn play(&mut self, samples: Vec<i16>) -> bool {
        match &mut self.0 {
            Backend::CoreAudio { mixer, id, active } => mixer.start(
                *id,
                Source::Clip {
                    samples,
                    pos: 0,
                    stopping: false,
                    fade_out_left: 0,
                },
                active.clone(),
            ),
            Backend::Subprocess(v) => v.play(samples),
        }
    }

    pub fn play_silence(&mut self, seconds: u32) -> bool {
        match &mut self.0 {
            Backend::CoreAudio { mixer, id, active } => {
                let capped = seconds.min(MAX_SILENCE_SECS);
                mixer.start(
                    *id,
                    Source::Silence {
                        remaining: capped as usize * RATE as usize,
                    },
                    active.clone(),
                )
            }
            Backend::Subprocess(v) => v.play_silence(seconds),
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if let Backend::CoreAudio { mixer, id, .. } = &self.0 {
            mixer.stop(*id);
        }
    }
}
