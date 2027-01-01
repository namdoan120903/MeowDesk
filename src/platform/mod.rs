//! Everything that needs the operating system, except the windows themselves.

mod focus_rules;
mod input;
pub mod layout;

#[cfg(target_os = "windows")]
mod win32_autostart;
#[cfg(target_os = "windows")]
mod win32_focus;
#[cfg(target_os = "windows")]
mod win32_input;
#[cfg(target_os = "windows")]
mod win32_window;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_autostart;
#[cfg(target_os = "linux")]
mod linux_focus;
#[cfg(target_os = "linux")]
mod linux_input;

#[cfg(target_os = "windows")]
pub use {
    win32_autostart::set_auto_start,
    win32_focus::sample_foreground_app,
    win32_input::Win32Input as PlatformInputHook,
    win32_window::{
        is_under_fullscreen_app, open_folder, open_link, pictures_dir, query_primary_work_area,
        reveal_file, work_area_near, FullscreenWatch,
    },
};

#[cfg(target_os = "macos")]
pub use macos::{
    animations_enabled, open_folder, open_link, pictures_dir, query_primary_work_area, reveal_file,
    sample_foreground_app, set_auto_start, wake_main_loop, work_area_near, FocusedApp,
    FullscreenWatch, MacInputHook as PlatformInputHook,
};

#[cfg(target_os = "linux")]
pub use {
    linux::{
        animations_enabled, asked_to_quit, hear_quit_signals, open_folder, open_link, pictures_dir,
        prefer_x11, query_primary_work_area, reveal_file, work_area_near,
    },
    linux_autostart::set_auto_start,
    linux_focus::{sample_foreground_app, FullscreenWatch},
    linux_input::LinuxInputHook as PlatformInputHook,
};

use std::{io, path::PathBuf};

/// Where profiles and stats are kept. The folder names keep the older "MeoDesk" spelling,
/// because existing users have their saves there.
pub fn data_dir() -> io::Result<PathBuf> {
    let base = |variable| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("{variable} is not set"))
            })
    };
    if cfg!(target_os = "windows") {
        Ok(base("LOCALAPPDATA")?.join("MeoDeskNative"))
    } else if cfg!(target_os = "macos") {
        Ok(base("HOME")?.join("Library/Application Support/MeoDesk"))
    } else if let Ok(data) = base("XDG_DATA_HOME") {
        Ok(data.join("meodesk"))
    } else {
        Ok(base("HOME")?.join(".local/share/meodesk"))
    }
}

/// Deletes a file. It is fine when there is none.
#[cfg(not(target_os = "windows"))]
fn remove_if_present(path: &std::path::Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Something the user did that moves a paw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapKind {
    LeftPaw,
    RightPaw,
    LeftPawUp,
    RightPawUp,
    MouseClick,
    Scroll,
}

/// Snapshot of an Xbox-style gamepad (left analog stick + A/B/X/Y face buttons).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadState {
    /// Left analog stick deflection in `[-1.0, 1.0]` for `(x, y)` where `+x` is right and `+y` is down.
    pub stick: [f32; 2],
    /// Currently held face buttons: bit 0 = A, bit 1 = B, bit 2 = X, bit 3 = Y.
    pub buttons: u8,
    /// Face buttons newly pressed since the previous poll (so quick taps are never missed).
    pub pressed: u8,
    /// True while any stick, button, D-pad, or trigger is active on the controller.
    pub active: bool,
    /// True while at least one controller is connected.
    pub connected: bool,
    /// Monotonic counter incremented on every observed controller change.
    pub revision: u16,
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

    /// Position inside this rectangle, from 0 at the left and top to 1 at the right and bottom.
    pub fn relative(&self, x: i32, y: i32) -> (f32, f32) {
        (
            (x - self.left) as f32 / (self.right - self.left).max(1) as f32,
            (y - self.top) as f32 / (self.bottom - self.top).max(1) as f32,
        )
    }

    /// Whether the middle of this rectangle lies inside `area`.
    pub fn is_centered_in(&self, area: &Rect) -> bool {
        area.contains((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}
