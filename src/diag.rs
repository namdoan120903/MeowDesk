//! Lightweight, privacy-safe diagnostic log file (`meodesk.log`).
//!
//! Only startup metadata, mod load warnings, and system/storage errors are recorded here — never
//! keystrokes, window titles, or user content. The log is size-capped and rotated so it never
//! grows unbounded, and is never touched on the typing/mouse hot path.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use chrono::Local;

use crate::platform;

const LOG_FILENAME: &str = "meodesk.log";
const BACKUP_FILENAME: &str = "meodesk.log.1";
const MAX_LOG_BYTES: u64 = 128 * 1024;

static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());

/// Initializes the diagnostic log in the app's data directory and records the startup banner.
pub fn init() {
    let path = platform::data_dir().ok().map(|dir| {
        let _ = fs::create_dir_all(&dir);
        let log_path = dir.join(LOG_FILENAME);
        rotate_if_oversized(&log_path);
        log_path
    });
    let _ = LOG_PATH.set(path);
    info(&format!(
        "MeowDesk v{} started on {}/{}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
}

/// Writes an informational diagnostic line to `meodesk.log` (no-op if `init()` was not called).
pub fn info(message: &str) {
    write_line("INFO", message);
}

/// Writes a warning line to `meodesk.log` and `stderr`.
pub fn warn(message: &str) {
    let clean = sanitize(message);
    eprintln!("meodesk: {clean}");
    write_line("WARN", &clean);
}

fn sanitize(message: &str) -> String {
    message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn rotate_if_oversized(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_file() && meta.len() >= MAX_LOG_BYTES {
        let backup = path.with_file_name(BACKUP_FILENAME);
        let _ = fs::rename(path, backup);
    }
}

fn write_line(level: &str, message: &str) {
    let Some(Some(path)) = LOG_PATH.get() else {
        return;
    };
    write_line_to(path, level, message);
}

fn write_line_to(path: &Path, level: &str, message: &str) {
    let Ok(_guard) = LOG_LOCK.lock() else {
        return;
    };
    // Refuse to follow a symlink at `meodesk.log`.
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_file() {
            return;
        }
    }
    rotate_if_oversized(path);
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let clean = sanitize(message);
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    let _ = writeln!(file, "[{ts}] [{level}] {clean}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_rotates_when_over_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join(LOG_FILENAME);

        write_line_to(&log, "INFO", "hello");
        let content = fs::read_to_string(&log).unwrap();
        assert!(content.contains("[INFO] hello"));

        // Fill past MAX_LOG_BYTES and ensure the next write rotates cleanly.
        fs::write(&log, vec![b'x'; MAX_LOG_BYTES as usize + 16]).unwrap();
        write_line_to(&log, "WARN", "after rotation");

        let backup = dir.path().join(BACKUP_FILENAME);
        assert!(backup.is_file());
        let fresh = fs::read_to_string(&log).unwrap();
        assert!(fresh.contains("[WARN] after rotation"));
        assert!(fresh.len() < 256);
    }
}
