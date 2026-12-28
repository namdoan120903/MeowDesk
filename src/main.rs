#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod sfx;

#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod desktop;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    unsafe { windows::run() }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() -> std::io::Result<()> {
    desktop::run()
}
