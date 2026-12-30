//! Shared in-process float32 audio mixer used by the Linux (`libpulse-simple`) and macOS
//! (`AudioToolbox` `AudioQueue`) backends.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// ~11.6 ms per mixed chunk at 44.1 kHz.
pub const CHUNK_FRAMES: usize = 512;
/// ~1.45 ms fade at voice edges to prevent clicks and pops.
pub const FADE_FRAMES: usize = 64;
/// Cap keep-alive silence so idle audio streams close promptly and drop to 0% CPU.
pub const MAX_SILENCE_SECS: u32 = 15;
/// Soft-limiter knee on the summed mix.
pub const MIX_KNEE: f32 = 0.7;

pub enum Source {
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

pub struct ActiveVoice {
    pub id: u64,
    pub source: Source,
    pub active: Arc<AtomicBool>,
}

/// Mixes all active voices into `out`, removing finished voices and clearing their `active` flag.
/// Returns `true` if at least one voice was active during this chunk.
pub fn mix_all(voices: &mut Vec<ActiveVoice>, out: &mut [f32; CHUNK_FRAMES]) -> bool {
    out.fill(0.0);
    let any = !voices.is_empty();
    voices.retain_mut(|v| {
        let keep = mix_voice(&mut v.source, out);
        if !keep {
            v.active.store(false, Ordering::Release);
        }
        keep
    });
    if any {
        for sample in out.iter_mut() {
            *sample = soft_limit(*sample);
        }
    }
    any
}

/// Marks a playing voice as stopping with a short edge fade-out.
pub fn stop_voice(voices: &mut [ActiveVoice], id: u64) {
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

pub fn mix_voice(source: &mut Source, out: &mut [f32; CHUNK_FRAMES]) -> bool {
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
pub fn soft_limit(sample: f32) -> f32 {
    let level = sample.abs();
    if level <= MIX_KNEE {
        return sample;
    }
    let room = 1.0 - MIX_KNEE;
    let over = (level - MIX_KNEE) / room;
    (MIX_KNEE + room * over / (1.0 + over)).copysign(sample)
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
        assert_eq!(out[0], 0.0);
        assert!((out[FADE_FRAMES] - 0.5).abs() < 1e-4);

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
