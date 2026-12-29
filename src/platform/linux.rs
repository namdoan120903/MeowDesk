use std::ffi::{c_ulong, CString};
use std::io;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use gtk::gdk::prelude::MonitorExt;
use x11::xlib;

use super::focus_rules::app_use;
use super::input::{KeyTracker, Paw, SharedInput};
use super::{Rect, TapKind};
use crate::domain::types::{AppUse, InputDelta, SmartFocusConsent};

/// How often the keyboard and the pointer are read.
const POLL_EVERY: Duration = Duration::from_millis(16);

pub fn query_primary_work_area() -> Option<Rect> {
    // Prefer GDK primary monitor workarea (works on both X11 and Wayland once GTK is initialized).
    if let Some(display) = gtk::gdk::Display::default() {
        let monitor = display.primary_monitor().or_else(|| display.monitor(0));
        if let Some(mon) = monitor {
            let wa = mon.workarea();
            if wa.width() > 0 && wa.height() > 0 {
                return Some(Rect::new(
                    wa.x(),
                    wa.y(),
                    wa.x() + wa.width(),
                    wa.y() + wa.height(),
                ));
            }
        }
    }
    // Without GDK, use the whole X11 screen.
    with_display(|dpy| {
        // SAFETY: the connection is open.
        let (w, h) = unsafe {
            let screen = xlib::XDefaultScreen(dpy);
            (
                xlib::XDisplayWidth(dpy, screen),
                xlib::XDisplayHeight(dpy, screen),
            )
        };
        (w > 0 && h > 0).then(|| Rect::new(0, 0, w, h))
    })?
}

/// The user's Pictures folder.
pub fn pictures_dir() -> Option<PathBuf> {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

/// Opens the folder that holds a saved file.
pub fn reveal_file(path: &std::path::Path) {
    if let Some(dir) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

unsafe extern "C" fn ignore_x_error(_: *mut xlib::Display, _: *mut xlib::XErrorEvent) -> i32 {
    0
}

/// Runs `ask` with a connection of its own. Returns `None` when there is no X11.
/// Call this on the main thread.
fn with_display<T>(ask: impl FnOnce(*mut xlib::Display) -> T) -> Option<T> {
    // SAFETY: the connection is opened and closed here and used by this thread only.
    unsafe {
        let dpy = xlib::XOpenDisplay(ptr::null());
        if dpy.is_null() {
            return None;
        }
        // A window can close at any moment, and the default handler would end the app.
        let handler = xlib::XSetErrorHandler(Some(ignore_x_error));
        let answer = ask(dpy);
        xlib::XSync(dpy, xlib::False);
        xlib::XSetErrorHandler(handler);
        xlib::XCloseDisplay(dpy);
        Some(answer)
    }
}

/// Finds the monitor that shows a full-screen app. It reads window states and sizes, never
/// names. Windows of native Wayland apps are not visible to it.
#[derive(Default)]
pub struct FullscreenWatch {
    window: xlib::Window,
}

impl FullscreenWatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Call this on the main thread.
    pub fn poll(&mut self) -> Option<Rect> {
        // SAFETY: the connection stays open during the call.
        with_display(|dpy| unsafe { self.find(dpy) })?
    }

    unsafe fn find(&mut self, dpy: *mut xlib::Display) -> Option<Rect> {
        let root = xlib::XDefaultRootWindow(dpy);
        let front = window_list(dpy, root, "_NET_ACTIVE_WINDOW", xlib::XA_WINDOW)
            .first()
            .copied()
            // The wallpaper can be one window behind all monitors, so a click on it does not
            // say which monitor the user went to.
            .filter(|&w| w != 0 && !is_desktop(dpy, w));
        if let Some(front) = front.filter(|&w| is_fullscreen(dpy, w)) {
            self.window = front;
            return window_area(dpy, front);
        }
        // A game or video still fills its monitor while the user works on another one.
        let area = Some(self.window)
            .filter(|&w| w != 0 && is_fullscreen(dpy, w))
            .and_then(|w| window_area(dpy, w))
            .filter(|area| {
                front
                    .and_then(|w| window_area(dpy, w))
                    .is_none_or(|r| !r.is_centered_in(area))
            });
        if area.is_none() {
            self.window = 0;
        }
        area
    }
}

/// Reads a window property that holds a list of ids.
unsafe fn window_list(
    dpy: *mut xlib::Display,
    window: xlib::Window,
    name: &str,
    kind: xlib::Atom,
) -> Vec<c_ulong> {
    let Some((bytes, 32)) = x11_window_property(dpy, window, name, kind) else {
        return Vec::new();
    };
    // Xlib hands out 32-bit items as C longs, whatever their size is.
    let (items, _) = bytes.as_chunks();
    items
        .iter()
        .map(|&item| c_ulong::from_ne_bytes(item))
        .collect()
}

unsafe fn is_fullscreen(dpy: *mut xlib::Display, window: xlib::Window) -> bool {
    let wanted = xlib::XInternAtom(dpy, c"_NET_WM_STATE_FULLSCREEN".as_ptr(), xlib::False);
    window_list(dpy, window, "_NET_WM_STATE", xlib::XA_ATOM).contains(&wanted)
}

unsafe fn is_desktop(dpy: *mut xlib::Display, window: xlib::Window) -> bool {
    let wanted = xlib::XInternAtom(dpy, c"_NET_WM_WINDOW_TYPE_DESKTOP".as_ptr(), xlib::False);
    window_list(dpy, window, "_NET_WM_WINDOW_TYPE", xlib::XA_ATOM).contains(&wanted)
}

/// Where a visible window is, in the logical pixels that cat positions use.
unsafe fn window_area(dpy: *mut xlib::Display, window: xlib::Window) -> Option<Rect> {
    let root = xlib::XDefaultRootWindow(dpy);
    let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
    let (mut x, mut y, mut child) = (0, 0, 0);
    if xlib::XGetWindowAttributes(dpy, window, &mut attrs) == 0
        || attrs.map_state != xlib::IsViewable
        || xlib::XTranslateCoordinates(dpy, window, root, 0, 0, &mut x, &mut y, &mut child) == 0
    {
        return None;
    }
    let scale = logical_scale();
    Some(Rect::new(
        x / scale,
        y / scale,
        (x + attrs.width) / scale,
        (y + attrs.height) / scale,
    ))
}

/// Device pixels per logical pixel. X11 uses one scale for all monitors.
/// Call this on the main thread.
fn logical_scale() -> i32 {
    gtk::gdk::Display::default()
        .and_then(|d| d.monitor(0))
        .map_or(1, |m| m.scale_factor().max(1))
}

fn to_logical((x, y): (i32, i32)) -> (i32, i32) {
    let scale = logical_scale();
    (x / scale, y / scale)
}

/// Chooses whether the desktop starts the app when the user signs in.
pub fn set_auto_start(enabled: bool) -> io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or(io::ErrorKind::NotFound)?;
    let dir = config.join("autostart");
    let entry = dir.join("meodesk.desktop");
    if !enabled {
        return super::remove_if_present(&entry);
    }
    let exe = std::env::current_exe()?;
    std::fs::create_dir_all(&dir)?;
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=MeowDesk\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::write(entry, text)
}

unsafe fn x11_window_property(
    dpy: *mut xlib::Display,
    win: xlib::Window,
    atom_name: &str,
    req_type: xlib::Atom,
) -> Option<(Vec<u8>, i32)> {
    let cname = CString::new(atom_name).ok()?;
    let atom = xlib::XInternAtom(dpy, cname.as_ptr(), xlib::True);
    if atom == 0 {
        return None;
    }
    let mut actual_type: xlib::Atom = 0;
    let mut actual_format: i32 = 0;
    let mut nitems: u64 = 0;
    let mut bytes_after: u64 = 0;
    let mut prop: *mut u8 = ptr::null_mut();
    let status = xlib::XGetWindowProperty(
        dpy,
        win,
        atom,
        0,
        1024,
        xlib::False,
        req_type,
        &mut actual_type,
        &mut actual_format,
        &mut nitems,
        &mut bytes_after,
        &mut prop,
    );
    if status != xlib::Success as i32 || prop.is_null() || nitems == 0 {
        if !prop.is_null() {
            xlib::XFree(prop.cast());
        }
        return None;
    }
    let elem_size = match actual_format {
        8 => 1,
        16 => 2,
        32 => std::mem::size_of::<std::ffi::c_long>(),
        _ => {
            xlib::XFree(prop.cast());
            return None;
        }
    };
    let slice = std::slice::from_raw_parts(prop, (nitems as usize) * elem_size).to_vec();
    xlib::XFree(prop.cast());
    Some((slice, actual_format))
}

/// The app that the user works in. Without consent it asks the system nothing at all.
pub fn sample_foreground_app(consent: SmartFocusConsent) -> Option<AppUse> {
    (consent == SmartFocusConsent::Granted)
        .then(|| app_use(&foreground_program().unwrap_or_default()))
}

fn foreground_program() -> Option<String> {
    let pid = with_display(|dpy| {
        // SAFETY: the connection stays open during the calls.
        unsafe {
            let root = xlib::XDefaultRootWindow(dpy);
            let front = *window_list(dpy, root, "_NET_ACTIVE_WINDOW", xlib::XA_WINDOW).first()?;
            let pids = window_list(dpy, front, "_NET_WM_PID", xlib::XA_CARDINAL);
            pids.first().copied()
        }
    })??;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim().to_string())
}

/// The paw nearest to a key, or `None` for keys in the middle.
fn paw_for_key(keycode: u32) -> Option<Paw> {
    // X11 keycodes are the ones of the kernel plus 8.
    match keycode.saturating_sub(8) {
        // Esc, 1..=5, Tab, Q..=T, LCtrl, A..=G, Grave, LShift, Z..=B, LAlt, Caps, F1..=F6, LSuper
        1 | 2..=6 | 15..=20 | 29..=34 | 41..=42 | 44..=48 | 56 | 58..=64 | 125 => Some(Paw::Left),
        // 6..=0, Backspace, Y..=P, Enter, H..=L, N..=M, RShift, RAlt, F7..=F12, Nav/Arrows/Numpad
        7..=14 | 21..=28 | 35..=40 | 43 | 49..=55 | 65..=111 | 126 => Some(Paw::Right),
        _ => None,
    }
}

struct HookShared {
    input: SharedInput,
    running: AtomicBool,
    ctrl: AtomicBool,
    left_button: AtomicBool,
}

/// Compares the state of the keyboard and the pointer with the last one. This needs no
/// permission, unlike reading the input devices.
struct Poller {
    dpy: *mut xlib::Display,
    root: xlib::Window,
    keys: [u8; 32],
    tracker: KeyTracker,
    /// The buttons that were down. `None` until the pointer was seen once.
    buttons: Option<u32>,
}

impl Poller {
    fn open() -> Option<Self> {
        // SAFETY: only this value uses the connection, and it closes it when dropped.
        let (dpy, root) = unsafe {
            let dpy = xlib::XOpenDisplay(ptr::null());
            if dpy.is_null() {
                return None;
            }
            (dpy, xlib::XDefaultRootWindow(dpy))
        };
        let mut poller = Self {
            dpy,
            root,
            keys: [0; 32],
            tracker: KeyTracker::new(),
            buttons: None,
        };
        poller.keys = poller.pressed_keys();
        Some(poller)
    }

    /// One bit for each keycode.
    fn pressed_keys(&self) -> [u8; 32] {
        let mut keys = [0_u8; 32];
        // SAFETY: the connection is open, and Xlib fills exactly 32 bytes.
        unsafe { xlib::XQueryKeymap(self.dpy, keys.as_mut_ptr().cast()) };
        keys
    }

    fn poll_keys(&mut self, input: &SharedInput) {
        let now = input.now_ms();
        let keys = self.pressed_keys();
        let before = std::mem::replace(&mut self.keys, keys);
        for code in 0..256_usize {
            let is_down = |keys: &[u8; 32]| keys[code / 8] >> (code % 8) & 1 != 0;
            let key = code as u32;
            match (is_down(&before), is_down(&keys)) {
                (false, true) => {
                    if let Some(tap) = self.tracker.press(key, paw_for_key(key), now) {
                        input.key_pressed(tap);
                    }
                }
                (true, false) => {
                    if let Some(lift) = self.tracker.release(key, now) {
                        input.key_released(lift);
                    }
                }
                _ => {}
            }
        }
    }

    fn poll_pointer(&mut self, shared: &HookShared) {
        let (mut root, mut child) = (0, 0);
        let (mut x, mut y, mut window_x, mut window_y, mut mask) = (0, 0, 0, 0, 0);
        // SAFETY: the connection is open, and all pointers are to live locals.
        let is_on_screen = unsafe {
            xlib::XQueryPointer(
                self.dpy,
                self.root,
                &mut root,
                &mut child,
                &mut x,
                &mut y,
                &mut window_x,
                &mut window_y,
                &mut mask,
            )
        };
        if is_on_screen == 0 {
            return;
        }
        let is_down = |button| mask & button != 0;
        shared
            .left_button
            .store(is_down(xlib::Button1Mask), Ordering::Relaxed);
        shared
            .ctrl
            .store(is_down(xlib::ControlMask), Ordering::Relaxed);
        let input = &shared.input;
        let Some(before) = self.buttons.replace(mask) else {
            input.start_at((x, y));
            return;
        };
        input.moved_to((x, y));
        let is_pressed = |buttons| mask & !before & buttons != 0;
        if is_pressed(xlib::Button1Mask) {
            input.clicked();
        }
        if is_pressed(xlib::Button3Mask) {
            input.right_clicked((x, y));
        }
        if is_pressed(xlib::Button4Mask | xlib::Button5Mask) {
            input.scrolled();
        }
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        // SAFETY: nothing uses the connection after this.
        unsafe { xlib::XCloseDisplay(self.dpy) };
    }
}

pub struct LinuxInputHook {
    shared: Arc<HookShared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl LinuxInputHook {
    pub fn start(taps: SyncSender<TapKind>) -> Self {
        let shared = Arc::new(HookShared {
            input: SharedInput::new(taps, (0, 0)),
            running: AtomicBool::new(true),
            ctrl: AtomicBool::new(false),
            left_button: AtomicBool::new(false),
        });
        let for_thread = shared.clone();
        let thread = thread::Builder::new()
            .name("x11-input".to_string())
            .spawn(move || {
                let Some(mut poller) = Poller::open() else {
                    eprintln!("MeowDesk: there is no X11, so the cats cannot react to input.");
                    return;
                };
                while for_thread.running.load(Ordering::Relaxed) {
                    poller.poll_keys(&for_thread.input);
                    poller.poll_pointer(&for_thread);
                    thread::sleep(POLL_EVERY);
                }
            })
            .expect("failed to start the input thread");
        Self {
            shared,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// The window thread polls by itself here, so there is nothing to wake.
    pub fn acknowledge(&self) {}

    pub fn left_button_held(&self) -> bool {
        self.shared.left_button.load(Ordering::Relaxed)
    }

    pub fn ctrl_held(&self) -> bool {
        self.shared.ctrl.load(Ordering::Relaxed)
    }

    pub fn cursor_pos(&self) -> (i32, i32) {
        to_logical(self.shared.input.cursor())
    }

    pub fn drain_delta(&self) -> InputDelta {
        self.shared.input.drain_delta()
    }

    pub fn last_right_click(&self) -> (u32, (i32, i32)) {
        let (count, at) = self.shared.input.last_right_click();
        (count, to_logical(at))
    }

    pub fn shutdown(&self) {
        self.shared.running.store(false, Ordering::Release);
        if let Ok(mut guard) = self.thread.lock() {
            if let Some(h) = guard.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for LinuxInputHook {
    fn drop(&mut self) {
        self.shutdown();
    }
}
