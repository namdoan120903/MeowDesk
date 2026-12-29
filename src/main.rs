#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod session;
mod sfx;
mod tray_menu;

#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod desktop;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    windows::run()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() -> std::io::Result<()> {
    desktop::run()
}
