//! Sounds: meows and typing.
//!
//! Playing never blocks the caller. A thread owns the voices, so sounds can overlap, and
//! closes them when it has been quiet for a while. Silence plays a little longer, because wireless
//! headphones fall asleep without it and then swallow the next key.

#[cfg_attr(windows, path = "voice_windows.rs")]
#[cfg_attr(not(windows), path = "voice_unix.rs")]
mod voice;

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender, TrySendError},
        OnceLock,
    },
    time::{Duration, Instant},
};

use meodesk::domain::types::{TypingSound, Volume};
use voice::Voice;

const RATE: u32 = 44_100;
const WAV_HEADER: usize = 44;
const MAX_VOICES: usize = 8;
const CLOSE_AFTER: Duration = Duration::from_secs(5);
/// How long silence keeps the headphones awake. While it plays, the computer may not go to sleep
/// by itself, so it has to end.
const SILENCE: Duration = Duration::from_secs(5 * 60);

/// When each key of the sample of a keyboard goes down, in milliseconds: two short words, with
/// the uneven rhythm of a hand.
const PHRASE: [u64; 10] = [0, 125, 225, 350, 455, 650, 790, 885, 1_010, 1_120];

const MEOW_GAIN: f32 = 0.4;
const KEY_GAIN: f32 = 1.;

/// Samples louder than this are pressed together instead of cut off.
const KNEE: f32 = 0.4;

const KEYS_PER_SET: usize = 8;
type KeySet = [&'static [u8]; KEYS_PER_SET];

macro_rules! key_set {
    ($folder:literal) => {
        key_set!($folder, "1", "2", "3", "4", "5", "6", "7", "8")
    };
    ($folder:literal, $($file:literal),*) => {
        [$(include_bytes!(
            concat!("../../assets/sounds/typing/", $folder, "/", $file, ".wav")
        )),*]
    };
}

static THOCK: KeySet = key_set!("thock");
static CREAMY: KeySet = key_set!("creamy");
static POPPY: KeySet = key_set!("poppy");
static CLACKY: KeySet = key_set!("clacky");
static CLICKY: KeySet = key_set!("clicky");

macro_rules! meow_file {
    ($cat:literal) => {
        include_bytes!(concat!("../../assets/sounds/meow/", $cat, ".wav"))
    };
}

fn meow_of(cat: &str) -> Option<&'static [u8]> {
    Some(match cat {
        "bongo_classic" => meow_file!("bongo_classic"),
        "popcat" => meow_file!("popcat"),
        "smudge_table" => meow_file!("smudge_table"),
        "catjam" => meow_file!("catjam"),
        "polite_ollie" => meow_file!("polite_ollie"),
        "loaf_bread" => meow_file!("loaf_bread"),
        "scottish_fold" => meow_file!("scottish_fold"),
        "siamese" => meow_file!("siamese"),
        "tuxedo" => meow_file!("tuxedo"),
        _ => return None,
    })
}

/// Plays the voice of a cat. Returns how long it lasts, in milliseconds.
pub fn meow(cat: &str, volume: Volume) -> Option<u64> {
    let clip = samples(meow_of(cat)?);
    let sound = render(&clip, MEOW_GAIN * gain(volume), vary(0.04));
    let length = sound.len() as u64 * 1000 / u64::from(RATE);
    send(Request::Play(sound));
    Some(length)
}

/// Plays one key of a keyboard.
pub fn key(sound: TypingSound, volume: Volume) {
    if let Some(set) = keys_of(sound) {
        send(Request::Play(render_key(set, volume)));
    }
}

/// Plays a sample of someone typing on this keyboard. It replaces the last sample, so trying
/// one keyboard after the other never mixes them. `Off` only ends the last one.
pub fn typing_sample(sound: TypingSound, volume: Volume) {
    let sample = keys_of(sound).map(|set| phrase(set, volume));
    send(Request::Sample(sample));
}

fn phrase(set: &KeySet, volume: Volume) -> Vec<i16> {
    let mut mix: Vec<i16> = Vec::new();
    for at in PHRASE {
        let from = (at * u64::from(RATE) / 1000) as usize;
        let key = render_key(set, volume);
        mix.resize(mix.len().max(from + key.len()), 0);
        for (sum, sample) in mix[from..].iter_mut().zip(key) {
            *sum = sum.saturating_add(sample);
        }
    }
    mix
}

fn keys_of(sound: TypingSound) -> Option<&'static KeySet> {
    Some(match sound {
        TypingSound::Off => return None,
        TypingSound::Thock => &THOCK,
        TypingSound::Creamy => &CREAMY,
        TypingSound::Poppy => &POPPY,
        TypingSound::Clacky => &CLACKY,
        TypingSound::Clicky => &CLICKY,
    })
}

fn render_key(set: &KeySet, volume: Volume) -> Vec<i16> {
    let loudness = KEY_GAIN * gain(volume) * vary(0.15);
    render(&samples(next_key(set)), loudness, vary(0.03))
}

fn gain(volume: Volume) -> f32 {
    match volume {
        Volume::Quiet => 0.5,
        Volume::Normal => 1.,
        Volume::Loud => 1.7,
    }
}

// Shaping sounds

/// The samples of a bundled file. All of them are 16-bit mono with a plain header.
fn samples(wav: &[u8]) -> Vec<i16> {
    let (pairs, _) = wav[WAV_HEADER..].as_chunks();
    pairs.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
}

/// Changes the loudness, and the speed together with the pitch.
fn render(clip: &[i16], gain: f32, speed: f32) -> Vec<i16> {
    let last = clip.len().saturating_sub(1);
    let length = (last as f32 / speed) as usize;
    (0..length)
        .map(|i| {
            let at = i as f32 * speed;
            let (from, part) = (at as usize, at.fract());
            let (a, b) = (f32::from(clip[from]), f32::from(clip[(from + 1).min(last)]));
            limit((a + (b - a) * part) * gain) as i16
        })
        .collect()
}

/// Rounds off the sharp click at the start of a key, so that its body can be loud.
fn limit(sample: f32) -> f32 {
    let full = f32::from(i16::MAX);
    let (level, room) = (sample.abs() / full, 1. - KNEE);
    if level <= KNEE {
        return sample;
    }
    let over = (level - KNEE) / room;
    (KNEE + room * over / (1. + over)).copysign(sample) * full
}

// Variation, so that repeated sounds do not feel like a machine

fn random() -> u64 {
    // SplitMix64: a counter with large steps, whose bits are then mixed.
    const STEP: u64 = 0x9e37_79b9_7f4a_7c15;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut x = COUNTER.fetch_add(STEP, Ordering::Relaxed);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A factor that is at most `by` away from one.
fn vary(by: f32) -> f32 {
    1. + by * (random() % 2001) as f32 / 1000. - by
}

/// Any key of the set except the one that was heard last.
fn next_key(set: &KeySet) -> &'static [u8] {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let count = KEYS_PER_SET as u64;
    let next = (LAST.load(Ordering::Relaxed) + 1 + random() % (count - 1)) % count;
    LAST.store(next, Ordering::Relaxed);
    set[next as usize]
}

// Playing sounds

enum Request {
    Play(Vec<i16>),
    /// Ends the last sample of a keyboard, and may start another one.
    Sample(Option<Vec<i16>>),
}

fn send(request: Request) {
    static PLAYER: OnceLock<Option<SyncSender<Request>>> = OnceLock::new();
    let player = PLAYER.get_or_init(|| {
        let (sender, requests) = mpsc::sync_channel(MAX_VOICES);
        let thread = std::thread::Builder::new().name("sound".into());
        let started = thread.spawn(move || run_player(&requests));
        started.is_ok().then_some(sender)
    });
    if let Some(player) = player {
        // A sound that comes late is worse than none, so a full queue drops it.
        let (Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_))) =
            player.try_send(request);
    }
}

fn run_player(requests: &mpsc::Receiver<Request>) {
    let mut voices: Vec<Voice> = Vec::new();
    let mut sample: Option<Voice> = None;
    let mut silence: Option<Silence> = None;
    loop {
        let next = if voices.is_empty() && sample.is_none() && silence.is_none() {
            requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            requests.recv_timeout(CLOSE_AFTER)
        };
        match next {
            Ok(Request::Play(sound)) => {
                start(&mut voices, sound);
                // After the sound, so that it never comes late.
                if silence.as_mut().is_none_or(Silence::is_ending) {
                    silence = Silence::start();
                }
            }
            Ok(Request::Sample(sound)) => {
                // Dropping a voice ends its sound.
                drop(sample.take());
                sample = sound.and_then(|sound| {
                    let mut voice = Voice::open()?;
                    voice.play(sound).then_some(voice)
                });
            }
            // An open voice can keep the sound card, and so the computer, awake.
            Err(RecvTimeoutError::Timeout) => {
                voices.retain_mut(|voice| !voice.is_idle());
                if sample.as_mut().is_some_and(Voice::is_idle) {
                    sample = None;
                }
                if silence.as_mut().is_some_and(|s| s.voice.is_idle()) {
                    silence = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

struct Silence {
    voice: Voice,
    since: Instant,
}

impl Silence {
    fn start() -> Option<Self> {
        let mut voice = Voice::open()?;
        voice.play_silence(SILENCE.as_secs() as u32).then(|| Self {
            voice,
            since: Instant::now(),
        })
    }

    /// Whether it is time for a new one. Not at every key, because starting one takes work.
    fn is_ending(&mut self) -> bool {
        self.since.elapsed() > SILENCE / 2 || self.voice.is_idle()
    }
}

fn start(voices: &mut Vec<Voice>, sound: Vec<i16>) {
    let idle = voices.iter_mut().position(Voice::is_idle);
    let index = match idle {
        Some(index) => index,
        None if voices.len() < MAX_VOICES => {
            let Some(voice) = Voice::open() else {
                return;
            };
            voices.push(voice);
            voices.len() - 1
        }
        None => return,
    };
    if !voices[index].play(sound) {
        // The device is gone. The next sound opens the current one.
        voices.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meodesk::domain::catalog::cats;

    /// Checks what `samples` relies on, and returns the loudest sample.
    fn check(wav: &[u8]) -> i32 {
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav[20..24], [1, 0, 1, 0], "PCM, mono");
        assert_eq!(wav[24..28], RATE.to_le_bytes());
        assert_eq!(wav[34..36], [16, 0]);
        assert_eq!(&wav[36..40], b"data");
        let size = u32::from_le_bytes(wav[40..44].try_into().unwrap());
        assert_eq!(size as usize, wav.len() - WAV_HEADER);
        samples(wav)
            .iter()
            .map(|s| i32::from(*s).abs())
            .max()
            .unwrap()
    }

    #[test]
    fn every_cat_has_a_short_voice() {
        for cat in cats() {
            let wav = meow_of(&cat.id).unwrap_or_else(|| panic!("{} is silent", cat.name));
            assert!(check(wav) > 0, "{}", cat.name);
            let seconds = samples(wav).len() as f32 / RATE as f32;
            assert!((0.4..1.2).contains(&seconds), "{}: {seconds}", cat.name);
        }
    }

    #[test]
    fn keys_are_short_and_never_repeat() {
        for set in [&THOCK, &CREAMY, &POPPY, &CLACKY, &CLICKY] {
            for wav in set {
                assert!(check(wav) > 0);
                assert!(samples(wav).len() < RATE as usize / 5);
            }
            let heard: Vec<_> = (0..50).map(|_| next_key(set).as_ptr()).collect();
            assert!(heard.windows(2).all(|pair| pair[0] != pair[1]));
        }
    }

    #[test]
    fn a_sample_is_short_and_has_every_key() {
        for sound in TypingSound::ALL {
            let Some(set) = keys_of(sound) else {
                continue;
            };
            let sample = phrase(set, Volume::Normal);
            let seconds = sample.len() as f32 / RATE as f32;
            assert!((1.1..1.5).contains(&seconds), "{sound:?}: {seconds}");
            for at in PHRASE {
                let from = at as usize * RATE as usize / 1000;
                let key = &sample[from..from + RATE as usize / 20];
                assert!(key.iter().any(|s| s.unsigned_abs() > 1_000), "{sound:?}");
            }
            let clipped = sample.iter().any(|s| s.unsigned_abs() >= 32_767);
            assert!(!clipped, "{sound:?}");
        }
    }

    #[test]
    fn rendering_changes_loudness_and_speed() {
        let clip: Vec<i16> = (0..1000).collect();
        assert_eq!(render(&clip, 0.5, 1.)[100], 50);
        assert_eq!(render(&clip, 1., 2.)[100], 200);
        assert_eq!(render(&clip, 1., 2.).len(), 499);
        assert!(render(&[], 1., 1.).is_empty());
        assert!((0..500).all(|_| (0.97..=1.03).contains(&vary(0.03))));
    }

    #[test]
    fn loud_samples_are_rounded_off_and_never_clip() {
        let full = f32::from(i16::MAX);
        assert_eq!(limit(0.3 * full), 0.3 * full);
        assert_eq!(limit(-0.9 * full), -limit(0.9 * full));
        let levels: Vec<f32> = (0..=400).map(|i| limit(i as f32 / 100. * full)).collect();
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(levels.iter().all(|level| *level < full));
    }

    /// How loud typing is next to a meow. A key that is much quieter cannot be heard.
    #[test]
    fn typing_is_about_as_loud_as_a_meow() {
        let loudness = |clip: Vec<i16>| {
            let power = |part: &[i16]| part.iter().map(|s| f32::from(*s).powi(2)).sum::<f32>();
            let part = RATE as usize * 30 / 1000;
            let loudest = clip.windows(part).step_by(part / 4).map(power);
            (loudest.fold(0., f32::max) / part as f32).sqrt() / f32::from(i16::MAX)
        };
        for set in [&THOCK, &CREAMY, &POPPY, &CLACKY, &CLICKY] {
            for wav in set {
                let level = loudness(render(&samples(wav), KEY_GAIN, 1.));
                assert!((0.06..0.13).contains(&level), "{level}");
            }
        }
        for cat in cats() {
            let level = loudness(render(&samples(meow_of(&cat.id).unwrap()), MEOW_GAIN, 1.));
            assert!((0.07..0.13).contains(&level), "{}: {level}", cat.name);
        }
    }

    /// cargo test --bin meodesk -- --ignored silence
    #[test]
    #[ignore = "needs a sound device"]
    fn silence_plays_for_its_time_and_then_ends() {
        let mut voice = Voice::open().unwrap();
        assert!(voice.play_silence(3));
        std::thread::sleep(Duration::from_millis(2_300));
        assert!(!voice.is_idle());
        std::thread::sleep(Duration::from_millis(2_000));
        assert!(voice.is_idle());
    }

    /// Plays everything: cargo test --bin meodesk -- --ignored listen
    #[test]
    #[ignore = "makes noise"]
    fn listen() {
        for cat in cats() {
            let length = meow(&cat.id, Volume::Normal).unwrap();
            std::thread::sleep(Duration::from_millis(length + 300));
        }
        for sound in TypingSound::ALL {
            typing_sample(sound, Volume::Normal);
            std::thread::sleep(Duration::from_millis(1_700));
        }
    }
}
