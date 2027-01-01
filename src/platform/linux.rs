//! Linux desktop helpers: monitors, work areas, pictures folder, and quit signals.

use std::ffi::{c_int, c_uint, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use gtk::gdk::prelude::MonitorExt;
use gtk::prelude::GtkSettingsExt;

use super::Rect;

/// Call this before the first window. Wayland does not let an app place its windows, keep them
/// on top, or see the pointer, so there the app runs through XWayland, which does.
pub fn prefer_x11() {
    gtk::gdk::set_allowed_backends("x11,*");
}

pub(super) fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Whether the user wants animations, from the accessibility settings.
pub fn animations_enabled() -> bool {
    gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
}

fn work_area_of(monitor: &gtk::gdk::Monitor) -> Option<Rect> {
    let area = monitor.workarea();
    let (x, y) = (area.x(), area.y());
    (area.width() > 0 && area.height() > 0)
        .then(|| Rect::new(x, y, x + area.width(), y + area.height()))
}

pub fn query_primary_work_area() -> Option<Rect> {
    let display = gtk::gdk::Display::default()?;
    let monitor = display.primary_monitor().or_else(|| display.monitor(0))?;
    work_area_of(&monitor)
}

/// The usable area of the monitor under the center of `r`, or `None` when it was unplugged.
pub fn work_area_near(r: Rect) -> Option<Rect> {
    let display = gtk::gdk::Display::default()?;
    (0..display.n_monitors())
        .filter_map(|i| display.monitor(i))
        .find(|monitor| {
            let g = monitor.geometry();
            let whole = Rect::new(g.x(), g.y(), g.x() + g.width(), g.y() + g.height());
            r.is_centered_in(&whole)
        })
        .and_then(|monitor| work_area_of(&monitor))
}

/// The user's Pictures folder.
pub fn pictures_dir() -> Option<PathBuf> {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

/// Opens a page in the browser of the user.
pub fn open_link(url: &str) {
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Opens the folder that holds a saved file.
pub fn reveal_file(path: &std::path::Path) {
    if let Some(dir) = path.parent() {
        open_folder(dir);
    }
}

/// Opens a folder in the file manager of the user.
pub fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Device pixels per logical pixel. X11 uses one scale for all monitors.
/// Call this on the main thread.
pub(super) fn logical_scale() -> i32 {
    gtk::gdk::Display::default()
        .and_then(|d| d.monitor(0))
        .map_or(1, |m| m.scale_factor().max(1))
}

pub(super) fn to_logical((x, y): (i32, i32)) -> (i32, i32) {
    let scale = logical_scale();
    (x / scale, y / scale)
}

static QUIT: AtomicBool = AtomicBool::new(false);

// GLib is linked already, but its crate leaves this function out.
extern "C" {
    fn g_unix_signal_add(
        signal: c_int,
        handler: extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
    ) -> c_uint;
}

/// Lets the app save before it ends when the system, an update or Ctrl+C in a terminal stops it.
/// Call this on the thread of the main loop.
pub fn hear_quit_signals() {
    extern "C" fn quit(_: *mut c_void) -> c_int {
        QUIT.store(true, Ordering::Relaxed);
        1
    }
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;
    for signal in [SIGINT, SIGTERM] {
        // SAFETY: GLib allows both signals, and calls the handler from the main loop.
        unsafe { g_unix_signal_add(signal, quit, std::ptr::null_mut()) };
    }
}

pub fn asked_to_quit() -> bool {
    QUIT.load(Ordering::Relaxed)
}
