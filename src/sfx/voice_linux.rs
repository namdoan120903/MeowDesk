//! Low-latency Linux audio via `libpulse-simple.so.0` (PipeWire & PulseAudio) with an in-process
//! float32 software mixer, falling back to `paplay`/`aplay` if PulseAudio is unavailable.

use std::{
    ffi::{c_char, c_int, c_void, CStr},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Arc, Condvar, LazyLock, Mutex, OnceLock,
    },
    thread,
};

use meodesk::platform::data_dir;

use super::RATE;

/// ~11.6 ms per mixed chunk at 44.1 kHz (crisp latency with half the wakeups of 256).
const CHUNK_FRAMES: usize = 512;
/// ~1.45 ms fade at voice edges to prevent clicks and pops.
const FADE_FRAMES: usize = 64;
/// Cap keep-alive silence on Linux so idle audio drops to 0 wakeups/s quickly.
const MAX_SILENCE_SECS: u32 = 15;
/// Soft-limiter knee on the summed mix.
const MIX_KNEE: f32 = 0.7;

// Dynamic loader (POSIX libdl, linked via libc on Linux).
const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

// PulseAudio Simple API ABI (`pulse/simple.h`, `pulse/sample.h`, `pulse/def.h`).
const PA_STREAM_PLAYBACK: c_int = 1;
#[cfg(target_endian = "little")]
const PA_SAMPLE_FLOAT32NE: c_int = 5;
#[cfg(target_endian = "big")]
const PA_SAMPLE_FLOAT32NE: c_int = 6;

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type PaSimpleNewFn = unsafe extern "C" fn(
    server: *const c_char,
    name: *const c_char,
    dir: c_int,
    dev: *const c_char,
    stream_name: *const c_char,
    ss: *const PaSampleSpec,
    map: *const c_void,
    attr: *const PaBufferAttr,
    error: *mut c_int,
) -> *mut c_void;

type PaSimpleWriteFn = unsafe extern "C" fn(
    s: *mut c_void,
    data: *const c_void,
    bytes: usize,
    error: *mut c_int,
) -> c_int;

type PaSimpleDrainFn = unsafe extern "C" fn(s: *mut c_void, error: *mut c_int) -> c_int;

type PaSimpleFreeFn = unsafe extern "C" fn(s: *mut c_void);

struct PulseLib {
    new: PaSimpleNewFn,
    write: PaSimpleWriteFn,
    drain: PaSimpleDrainFn,
    free: PaSimpleFreeFn,
}

// SAFETY: loaded C function pointers live for the entire lifetime of the process.
unsafe impl Send for PulseLib {}
// SAFETY: loaded C function pointers are immutable and safe to call from any thread.
unsafe impl Sync for PulseLib {}

impl PulseLib {
    fn load() -> Option<&'static Self> {
        static LIB: OnceLock<Option<PulseLib>> = OnceLock::new();
        LIB.get_or_init(|| {
            // SAFETY: `dlopen` and `dlsym` are called with valid NUL-terminated static strings.
            unsafe {
                let handle = dlopen(c"libpulse-simple.so.0".as_ptr(), RTLD_NOW | RTLD_LOCAL);
                if handle.is_null() {
                    return None;
                }
                let sym = |name: &CStr| {
                    let p = dlsym(handle, name.as_ptr());
                    (!p.is_null()).then_some(p)
                };
                let (Some(new_p), Some(write_p), Some(drain_p), Some(free_p)) = (
                    sym(c"pa_simple_new"),
                    sym(c"pa_simple_write"),
                    sym(c"pa_simple_drain"),
                    sym(c"pa_simple_free"),
                ) else {
                    dlclose(handle);
                    return None;
                };
                let new = std::mem::transmute::<*mut c_void, PaSimpleNewFn>(new_p);
                let write = std::mem::transmute::<*mut c_void, PaSimpleWriteFn>(write_p);
                let drain = std::mem::transmute::<*mut c_void, PaSimpleDrainFn>(drain_p);
                let free = std::mem::transmute::<*mut c_void, PaSimpleFreeFn>(free_p);
                Some(Self {
                    new,
                    write,
                    drain,
                    free,
                })
            }
        })
        .as_ref()
    }

    fn open_stream(&self) -> Option<*mut c_void> {
        let spec = PaSampleSpec {
            format: PA_SAMPLE_FLOAT32NE,
            rate: RATE,
            channels: 1,
        };
        let frame_bytes = std::mem::size_of::<f32>() as u32;
        let attr = PaBufferAttr {
            maxlength: u32::MAX,
            // ~11.6 ms target latency, ~5.8 ms minimum request size.
            tlength: (CHUNK_FRAMES as u32 * 2) * frame_bytes,
            prebuf: (CHUNK_FRAMES as u32) * frame_bytes,
            minreq: (CHUNK_FRAMES as u32) * frame_bytes,
            fragsize: u32::MAX,
        };
        let mut err: c_int = 0;
        // SAFETY: all pointers are valid static C strings or stack locals for the duration of the
        // `pa_simple_new` call.
        let stream = unsafe {
            (self.new)(
                std::ptr::null(),
                c"MeowDesk".as_ptr(),
                PA_STREAM_PLAYBACK,
                std::ptr::null(),
                c"MeowDesk Audio".as_ptr(),
                &spec,
                std::ptr::null(),
                &attr,
                &mut err,
            )
        };
        (!stream.is_null()).then_some(stream)
    }
}

enum Source {
    Clip {
        samples: Vec<i16>,
        pos: usize,
        stopping: bool,
        fade_out_left: usize,
    },
    Silence {
        remaining: usize,
    },
}

struct ActiveVoice {
    id: u64,
    source: Source,
    active: Arc<AtomicBool>,
}

struct Mixer {
    state: Mutex<Vec<ActiveVoice>>,
    wake: Condvar,
    /// Set to false if opening a PulseAudio stream fails so voices fall back cleanly.
    healthy: AtomicBool,
}

impl Mixer {
    fn global() -> Option<&'static Self> {
        static MIXER: OnceLock<Option<Mixer>> = OnceLock::new();
        let mixer = MIXER
            .get_or_init(|| {
                let lib = PulseLib::load()?;
                // Probe once so we immediately know whether PulseAudio/PipeWire is reachable.
                let probe = lib.open_stream()?;
                // SAFETY: `probe` was returned by `pa_simple_new`.
                unsafe { (lib.free)(probe) };
                Some(Self {
                    state: Mutex::new(Vec::new()),
                    wake: Condvar::new(),
                    healthy: AtomicBool::new(true),
                })
            })
            .as_ref()?;
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            let started = PulseLib::load().is_some_and(|lib| {
                thread::Builder::new()
                    .name("audio-mixer".into())
                    .spawn(move || mixer.run(lib))
                    .is_ok()
            });
            if !started {
                mixer.healthy.store(false, Ordering::Release);
            }
        });
        mixer.healthy.load(Ordering::Acquire).then_some(mixer)
    }

    fn start(&self, id: u64, source: Source, active: Arc<AtomicBool>) -> bool {
        if !self.healthy.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut voices) = self.state.lock() else {
            return false;
        };
        // Replace any previous playback for this voice id.
        voices.retain(|v| v.id != id);
        active.store(true, Ordering::Release);
        voices.push(ActiveVoice { id, source, active });
        self.wake.notify_one();
        true
    }

    fn stop(&self, id: u64) {
        let Ok(mut voices) = self.state.lock() else {
            return;
        };
        for v in voices.iter_mut() {
            if v.id == id {
                match &mut v.source {
                    Source::Clip {
                        stopping,
                        fade_out_left,
                        ..
                    } => {
                        if !*stopping {
                            *stopping = true;
                            *fade_out_left = FADE_FRAMES;
                        }
                    }
                    Source::Silence { remaining } => {
                        *remaining = 0;
                    }
                }
            }
        }
    }

    fn run(&self, lib: &'static PulseLib) {
        let mut stream: Option<*mut c_void> = None;
        let mut mix = [0.0_f32; CHUNK_FRAMES];
        let mut idle_chunks = 0_u8;

        loop {
            let has_work = {
                let mut voices = match self.state.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                if voices.is_empty() && stream.is_none() {
                    let Ok(g) = self.wake.wait(voices) else {
                        return;
                    };
                    voices = g;
                }
                mix.fill(0.0);
                let any = !voices.is_empty();
                voices.retain_mut(|v| {
                    let keep = mix_voice(&mut v.source, &mut mix);
                    if !keep {
                        v.active.store(false, Ordering::Release);
                    }
                    keep
                });
                any
            };

            if has_work {
                idle_chunks = 0;
                if stream.is_none() {
                    match lib.open_stream() {
                        Some(s) => stream = Some(s),
                        None => {
                            // Transient server restart / suspend: drop current clips and retry
                            // opening on the next sound instead of permanently disabling Pulse.
                            if let Ok(mut voices) = self.state.lock() {
                                for v in voices.drain(..) {
                                    v.active.store(false, Ordering::Release);
                                }
                            }
                            continue;
                        }
                    }
                }
                for sample in &mut mix {
                    *sample = soft_limit(*sample);
                }
            } else if stream.is_some() {
                idle_chunks += 1;
                if idle_chunks > 2 {
                    if let Some(s) = stream.take() {
                        let mut err: c_int = 0;
                        // SAFETY: `s` is a live stream created by `pa_simple_new`. Draining
                        // ensures high-latency/Bluetooth sinks finish playing the tail.
                        unsafe {
                            let _ = (lib.drain)(s, &mut err);
                            (lib.free)(s);
                        }
                    }
                    idle_chunks = 0;
                    continue;
                }
            } else {
                continue;
            }

            if let Some(s) = stream {
                let mut err: c_int = 0;
                // SAFETY: `s` is a valid stream and `mix` is a contiguous `[f32; CHUNK_FRAMES]`.
                let ok = unsafe {
                    (lib.write)(
                        s,
                        mix.as_ptr().cast(),
                        std::mem::size_of_val(&mix),
                        &mut err,
                    ) == 0
                };
                if !ok {
                    // Device changed or server restarted; close and reopen on next sound.
                    // SAFETY: `s` is a live stream created by `pa_simple_new`.
                    unsafe { (lib.free)(s) };
                    stream = None;
                }
            }
        }
    }
}

fn mix_voice(source: &mut Source, out: &mut [f32; CHUNK_FRAMES]) -> bool {
    match source {
        Source::Silence { remaining } => {
            if *remaining == 0 {
                return false;
            }
            *remaining = remaining.saturating_sub(CHUNK_FRAMES);
            *remaining > 0
        }
        Source::Clip {
            samples,
            pos,
            stopping,
            fade_out_left,
        } => {
            let total = samples.len();
            if *pos >= total {
                return false;
            }
            let tail_start = total.saturating_sub(FADE_FRAMES);
            for slot in out.iter_mut() {
                if *pos >= total {
                    return false;
                }
                let mut gain = 1.0_f32;
                if *pos < FADE_FRAMES {
                    gain *= *pos as f32 / FADE_FRAMES as f32;
                }
                if *pos >= tail_start {
                    gain *= (total - *pos) as f32 / FADE_FRAMES as f32;
                }
                if *stopping {
                    if *fade_out_left == 0 {
                        return false;
                    }
                    gain *= *fade_out_left as f32 / FADE_FRAMES as f32;
                    *fade_out_left -= 1;
                }
                *slot += (f32::from(samples[*pos]) / 32_768.0) * gain;
                *pos += 1;
            }
            *pos < total && (!*stopping || *fade_out_left > 0)
        }
    }
}

/// Smooth soft-knee limiter on the mixed float32 output so overlapping sounds never clip.
fn soft_limit(sample: f32) -> f32 {
    let level = sample.abs();
    if level <= MIX_KNEE {
        return sample;
    }
    let room = 1.0 - MIX_KNEE;
    let over = (level - MIX_KNEE) / room;
    (MIX_KNEE + room * over / (1.0 + over)).copysign(sample)
}

// Fallback subprocess player (used only if libpulse-simple is unavailable).
const PLAYERS: [(&str, &[&str]); 2] = [("paplay", &[]), ("aplay", &["-q"])];

static FOLDER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let folder = data_dir().ok()?.join("playing");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
});

struct SubprocessVoice {
    file: PathBuf,
    player: Option<Child>,
}

impl SubprocessVoice {
    fn open() -> Option<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("{}.wav", COUNT.fetch_add(1, Ordering::Relaxed));
        Some(Self {
            file: FOLDER.as_ref()?.join(name),
            player: None,
        })
    }

    fn is_idle(&mut self) -> bool {
        let playing = |player: &mut Child| matches!(player.try_wait(), Ok(None));
        if self.player.as_mut().is_some_and(playing) {
            return false;
        }
        self.player = None;
        true
    }

    fn play_at(&mut self, rate: u32, samples: &[i16]) -> bool {
        if std::fs::write(&self.file, wav(rate, samples)).is_err() {
            return false;
        }
        self.player = PLAYERS.iter().find_map(|(program, args)| {
            Command::new(program)
                .args(*args)
                .arg(&self.file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        self.player.is_some()
    }
}

impl Drop for SubprocessVoice {
    fn drop(&mut self) {
        if let Some(player) = &mut self.player {
            let _ = player.kill();
            let _ = player.wait();
        }
        let _ = std::fs::remove_file(&self.file);
    }
}

fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut data = Vec::with_capacity(super::WAV_HEADER + size as usize);
    data.extend(b"RIFF");
    data.extend((36 + size).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(rate.to_le_bytes());
    data.extend((rate * 2).to_le_bytes());
    data.extend(2u16.to_le_bytes());
    data.extend(16u16.to_le_bytes());
    data.extend(b"data");
    data.extend(size.to_le_bytes());
    data.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    data
}

enum Backend {
    Pulse {
        mixer: &'static Mixer,
        id: u64,
        active: Arc<AtomicBool>,
    },
    Subprocess(SubprocessVoice),
}

pub struct Voice(Backend);

impl Voice {
    /// Returns `None` when no audio backend is available.
    pub fn open() -> Option<Self> {
        if let Some(mixer) = Mixer::global() {
            static NEXT_ID: AtomicU64 = AtomicU64::new(1);
            return Some(Self(Backend::Pulse {
                mixer,
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                active: Arc::new(AtomicBool::new(false)),
            }));
        }
        SubprocessVoice::open().map(|v| Self(Backend::Subprocess(v)))
    }

    pub fn is_idle(&mut self) -> bool {
        match &mut self.0 {
            Backend::Pulse { active, .. } => !active.load(Ordering::Acquire),
            Backend::Subprocess(v) => v.is_idle(),
        }
    }

    pub fn play(&mut self, samples: Vec<i16>) -> bool {
        match &mut self.0 {
            Backend::Pulse { mixer, id, active } => mixer.start(
                *id,
                Source::Clip {
                    samples,
                    pos: 0,
                    stopping: false,
                    fade_out_left: 0,
                },
                active.clone(),
            ),
            Backend::Subprocess(v) => v.play_at(RATE, &samples),
        }
    }

    pub fn play_silence(&mut self, seconds: u32) -> bool {
        match &mut self.0 {
            Backend::Pulse { mixer, id, active } => {
                let capped = seconds.min(MAX_SILENCE_SECS);
                mixer.start(
                    *id,
                    Source::Silence {
                        remaining: capped as usize * RATE as usize,
                    },
                    active.clone(),
                )
            }
            Backend::Subprocess(v) => {
                const LOW_RATE: u32 = 8_000;
                v.play_at(LOW_RATE, &vec![0; (LOW_RATE * seconds) as usize])
            }
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if let Backend::Pulse { mixer, id, .. } = &self.0 {
            mixer.stop(*id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_limit_is_linear_below_knee_and_bounded_above() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.5), -0.5);
        assert!(soft_limit(3.0) > MIX_KNEE && soft_limit(3.0) < 1.0);
        assert_eq!(soft_limit(-3.0), -soft_limit(3.0));
    }

    #[test]
    fn mix_voice_fades_edges_and_stops_smoothly() {
        let mut src = Source::Clip {
            samples: vec![16_384; CHUNK_FRAMES * 2],
            pos: 0,
            stopping: false,
            fade_out_left: 0,
        };
        let mut out = [0.0_f32; CHUNK_FRAMES];
        assert!(mix_voice(&mut src, &mut out));
        // Fade-in starts at 0 and reaches full amplitude (0.5) after FADE_FRAMES.
        assert_eq!(out[0], 0.0);
        assert!((out[FADE_FRAMES] - 0.5).abs() < 1e-4);

        // Stopping mid-clip fades out cleanly within FADE_FRAMES and ends.
        if let Source::Clip {
            stopping,
            fade_out_left,
            ..
        } = &mut src
        {
            *stopping = true;
            *fade_out_left = FADE_FRAMES;
        }
        out.fill(0.0);
        assert!(!mix_voice(&mut src, &mut out));
        assert!(out[0] > out[FADE_FRAMES / 2]);
        assert_eq!(out[FADE_FRAMES], 0.0);
    }

    #[test]
    fn mix_voice_silence_counts_down_without_writing_samples() {
        let mut src = Source::Silence {
            remaining: CHUNK_FRAMES + 10,
        };
        let mut out = [0.0_f32; CHUNK_FRAMES];
        assert!(mix_voice(&mut src, &mut out));
        assert!(out.iter().all(|&s| s == 0.0));
        assert!(!mix_voice(&mut src, &mut out));
    }
}
