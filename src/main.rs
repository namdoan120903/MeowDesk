#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod session;
mod tray_menu;

#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod desktop;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    meodesk::diag::init();
    meodesk::mods::init_default();
    windows::run()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() -> std::io::Result<()> {
    meodesk::diag::init();
    meodesk::mods::init_default();
    desktop::run()
}
