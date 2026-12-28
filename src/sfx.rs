//! PCM equivalents of the original Web Audio tap and level-up envelopes.
use meodesk::platform::TapKind;
use std::{f32::consts::TAU, sync::OnceLock};

const RATE: u32 = 44100;

fn wav(freq: f32) -> Vec<u8> {
    let level = freq == 0.;
    let n = (RATE as f32 * if level { 0.32 } else { 0.055 }) as u32;
    let mut data = Vec::with_capacity((44 + n * 2) as usize);
    data.extend(b"RIFF");
    data.extend((36 + n * 2).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(RATE.to_le_bytes());
    data.extend((2 * RATE).to_le_bytes());
    data.extend(2u16.to_le_bytes());
    data.extend(16u16.to_le_bytes());
    data.extend(b"data");
    data.extend((n * 2).to_le_bytes());
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let sample = if level {
            [523.25, 659.25, 783.99]
                .into_iter()
                .enumerate()
                .map(|(j, f)| {
                    let age = t - j as f32 * 0.075;
                    if (0.0..0.17).contains(&age) {
                        (age * f * TAU).sin()
                            * 0.045
                            * (0.0008f32 / 0.045).powf((age / 0.16).min(1.))
                    } else {
                        0.
                    }
                })
                .sum::<f32>()
        } else {
            let tri = 1. - 4. * ((phase + 0.25).fract() - 0.5).abs();
            phase += freq * 0.58f32.powf((t / 0.045).min(1.)) / RATE as f32;
            tri * 0.035 * (0.0008f32 / 0.035).powf((t / 0.05).min(1.))
        };
        data.extend(((sample * i16::MAX as f32) as i16).to_le_bytes());
    }
    data
}

pub fn play(kind: Option<TapKind>) {
    let i = match kind {
        Some(TapKind::LeftPaw) => 0,
        Some(TapKind::RightPaw) => 1,
        Some(TapKind::MouseClick) => 2,
        Some(TapKind::Scroll) => 3,
        None => 4,
        _ => return,
    };

    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        static SOUNDS: [OnceLock<Vec<u8>>; 5] = [const { OnceLock::new() }; 5];
        let data = SOUNDS[i].get_or_init(|| wav([230., 275., 340., 190., 0.][i]));
        // SND_MEMORY needs the WAV to remain alive asynchronously.
        unsafe {
            PlaySoundW(
                data.as_ptr().cast(),
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::path::PathBuf;
        use std::process::{Command, Stdio};

        static SOUND_FILES: [OnceLock<Option<PathBuf>>; 5] = [const { OnceLock::new() }; 5];
        let path_opt = SOUND_FILES[i].get_or_init(|| {
            let dir = std::env::temp_dir().join("meodesk_sfx");
            let _ = std::fs::create_dir_all(&dir);
            let file = dir.join(format!("tap_{i}.wav"));
            let data = wav([230., 275., 340., 190., 0.][i]);
            std::fs::write(&file, data).ok().map(|_| file)
        });
        let Some(path) = path_opt else {
            return;
        };

        #[cfg(target_os = "macos")]
        {
            let _ = Command::new("afplay")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }

        #[cfg(target_os = "linux")]
        {
            let spawned = Command::new("paplay")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if spawned.is_err() {
                let _ = Command::new("aplay")
                    .args(["-q"])
                    .arg(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
        }
    }
}
