//! One sound at a time through the player that comes with the system.

use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering},
        LazyLock,
    },
};

use meodesk::platform::data_dir;

use super::RATE;

#[cfg(target_os = "macos")]
const PLAYERS: [(&str, &[&str]); 1] = [("afplay", &[])];
#[cfg(not(target_os = "macos"))]
const PLAYERS: [(&str, &[&str]); 2] = [("paplay", &[]), ("aplay", &["-q"])];

/// The players read files, which live here. Quitting can leave some behind, so start empty.
static FOLDER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let folder = data_dir().ok()?.join("playing");
    // It is missing on the first start.
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
});

pub struct Voice {
    file: PathBuf,
    player: Option<Child>,
}

impl Voice {
    /// Returns `None` when there is no place for its file.
    pub fn open() -> Option<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("{}.wav", COUNT.fetch_add(1, Ordering::Relaxed));
        Some(Self {
            file: FOLDER.as_ref()?.join(name),
            player: None,
        })
    }

    /// Asking also releases a player that has finished.
    pub fn is_idle(&mut self) -> bool {
        let playing = |player: &mut Child| matches!(player.try_wait(), Ok(None));
        if self.player.as_mut().is_some_and(playing) {
            return false;
        }
        self.player = None;
        true
    }

    /// Starts a sound. The voice must be idle. Returns false when nothing can play it.
    pub fn play(&mut self, samples: Vec<i16>) -> bool {
        self.play_at(RATE, &samples)
    }

    /// Like `play`, with nothing to hear. A low rate keeps the file small.
    pub fn play_silence(&mut self, seconds: u32) -> bool {
        const LOW_RATE: u32 = 8_000;
        self.play_at(LOW_RATE, &vec![0; (LOW_RATE * seconds) as usize])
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

impl Drop for Voice {
    fn drop(&mut self) {
        if let Some(player) = &mut self.player {
            // This fails when it has finished, which is fine.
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
