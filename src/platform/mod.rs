pub mod focus_rules;
pub mod input_filter;
pub mod layout;

#[cfg(target_os = "windows")]
pub mod win32_focus;
#[cfg(target_os = "windows")]
pub mod win32_input;
#[cfg(target_os = "windows")]
pub mod win32_window;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub use win32_focus::sample_foreground_app;
#[cfg(target_os = "windows")]
pub use win32_input::Win32InputHook as PlatformInputHook;
#[cfg(target_os = "windows")]
pub use win32_window::{query_primary_work_area, work_area_near};

#[cfg(target_os = "macos")]
pub use macos::{
    query_primary_work_area, sample_foreground_app, set_auto_start,
    MacInputHook as PlatformInputHook,
};

#[cfg(target_os = "linux")]
pub use linux::{
    query_primary_work_area, sample_foreground_app, set_auto_start,
    LinuxInputHook as PlatformInputHook,
};

use std::io;
use std::path::PathBuf;

/// Returns the platform-appropriate persistent data directory for MeowDesk profiles and stats.
pub fn data_dir() -> io::Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        Ok(
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?)
                .join("MeoDeskNative"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        Ok(
            PathBuf::from(std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?)
                .join("Library/Application Support/MeoDesk"),
        )
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return Ok(PathBuf::from(xdg).join("meodesk"));
        }
        Ok(
            PathBuf::from(std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?)
                .join(".local/share/meodesk"),
        )
    }
}

#[cfg(target_os = "windows")]
pub fn set_auto_start(enabled: bool) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "MeoDeskNative";

    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let cmd = format!("\"{}\"", exe.to_string_lossy());
        let _ = Command::new("reg")
            .args([
                "add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &cmd, "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    } else {
        let _ = Command::new("reg")
            .args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

use serde::{Deserialize, Serialize};

use crate::domain::types::{InputDelta, SmartFocusConsent, WorkCategory};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TapKind {
    LeftPaw,
    RightPaw,
    LeftPawUp,
    RightPawUp,
    MouseClick,
    Scroll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

pub trait InputSensor: Send + Sync {
    fn drain_delta(&self) -> InputDelta;
    fn cursor_pos(&self) -> (i32, i32);
}

pub trait FocusSensor: Send + Sync {
    fn sample_category(
        &self,
        consent: SmartFocusConsent,
        browser_keyword_nudge: bool,
    ) -> Option<WorkCategory>;
}
