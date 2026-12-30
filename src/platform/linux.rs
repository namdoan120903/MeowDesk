use std::ffi::{c_int, c_uint, c_ulong, c_void, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gtk::gdk::prelude::MonitorExt;
use gtk::gio::{self, prelude::DBusProxyExt};
use gtk::prelude::GtkSettingsExt;
use x11::{xinput2, xlib};

use super::focus_rules::app_use;
use super::input::{KeyTracker, Paw, SharedInput};
use super::{Rect, TapKind};
use crate::domain::types::{AppUse, InputDelta, SmartFocusConsent};

/// How often new events of the keyboard and the mouse are fetched. None get lost in between.
const POLL_EVERY: Duration = Duration::from_millis(8);

/// Call this before the first window. Wayland does not let an app place its windows, keep them
/// on top, or see the pointer, so there the app runs through XWayland, which does.
pub fn prefer_x11() {
    gtk::gdk::set_allowed_backends("x11,*");
}

fn is_wayland_session() -> bool {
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
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

unsafe extern "C" fn ignore_x_error(_: *mut xlib::Display, _: *mut xlib::XErrorEvent) -> i32 {
    0
}

struct XDisplay(*mut xlib::Display);

impl Drop for XDisplay {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the connection and closes it once when the thread exits.
        unsafe { xlib::XCloseDisplay(self.0) };
    }
}

thread_local! {
    static X_DISPLAY: std::cell::RefCell<Option<XDisplay>> = const { std::cell::RefCell::new(None) };
}

/// Runs `ask` with a reusable X11 connection. Returns `None` when there is no X11.
/// Call this on the main thread.
fn with_display<T>(ask: impl FnOnce(*mut xlib::Display) -> T) -> Option<T> {
    X_DISPLAY.with_borrow_mut(|slot| {
        if slot.is_none() {
            // SAFETY: opened on the main thread and closed on drop.
            let dpy = unsafe { xlib::XOpenDisplay(ptr::null()) };
            if dpy.is_null() {
                return None;
            }
            *slot = Some(XDisplay(dpy));
        }
        let dpy = slot.as_ref()?.0;
        // SAFETY: `dpy` is an open connection used only on this thread.
        unsafe {
            // A window can close at any moment, and the default handler would end the app.
            let handler = xlib::XSetErrorHandler(Some(ignore_x_error));
            let answer = ask(dpy);
            xlib::XSync(dpy, xlib::False);
            xlib::XSetErrorHandler(handler);
            Some(answer)
        }
    })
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

/// Escapes a value of type `string` per the Freedesktop Desktop Entry Specification.
fn escape_desktop_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escapes a path for a double-quoted `Exec` entry in a Freedesktop `.desktop` file.
/// Desktop Entry parsers apply general string unescaping before `Exec` unescaping.
fn escape_desktop_exec(path: &str) -> String {
    let mut quoted = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    escape_desktop_string(&quoted)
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
    let raw = exe.to_string_lossy();
    let try_exec = escape_desktop_string(&raw);
    let exec = escape_desktop_exec(&raw);
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=MeowDesk\nTryExec={try_exec}\nExec=\"{exec}\"\nX-GNOME-Autostart-enabled=true\n"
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

/// Hears every key, button and wheel step from the X server, whichever window they go to. This
/// needs no permission.
struct Listener {
    dpy: *mut xlib::Display,
    root: xlib::Window,
    /// The number that marks events of the input extension.
    extension: c_int,
    tracker: KeyTracker,
    seen_pointer: bool,
}

impl Listener {
    fn open() -> Option<Self> {
        // SAFETY: only this value uses the connection, and it closes it when dropped.
        let (dpy, root) = unsafe {
            let dpy = xlib::XOpenDisplay(ptr::null());
            if dpy.is_null() {
                return None;
            }
            (dpy, xlib::XDefaultRootWindow(dpy))
        };
        // From here on, dropping it closes the connection.
        let mut listener = Self {
            dpy,
            root,
            extension: 0,
            tracker: KeyTracker::new(),
            seen_pointer: false,
        };
        let (mut event, mut error, mut major, mut minor) = (0, 0, 2, 2);
        let mut mask = [0_u8; 4];
        for kind in [
            xinput2::XI_RawKeyPress,
            xinput2::XI_RawKeyRelease,
            xinput2::XI_RawButtonPress,
        ] {
            mask[kind as usize / 8] |= 1 << (kind % 8);
        }
        let mut wanted = xinput2::XIEventMask {
            deviceid: xinput2::XIAllMasterDevices,
            mask_len: mask.len() as c_int,
            mask: mask.as_mut_ptr(),
        };
        // SAFETY: the connection is open, and all pointers are to live locals.
        let is_ready = unsafe {
            xlib::XQueryExtension(
                dpy,
                c"XInputExtension".as_ptr(),
                &mut listener.extension,
                &mut event,
                &mut error,
            ) != 0
                && xinput2::XIQueryVersion(dpy, &mut major, &mut minor) == 0
                && xinput2::XISelectEvents(dpy, root, &mut wanted, 1) == 0
        };
        is_ready.then_some(listener)
    }

    /// Handles what happened since the last call. `devices` were read before, so what they told
    /// is not counted again.
    fn read_events(&mut self, input: &SharedInput, devices: Option<&Devices>) {
        // SAFETY: the connection is open. The data of an event is read only between getting and
        // freeing it, and only as the type that its number stands for.
        unsafe {
            while xlib::XPending(self.dpy) > 0 {
                let mut event: xlib::XEvent = std::mem::zeroed();
                xlib::XNextEvent(self.dpy, &mut event);
                if event.get_type() != xlib::GenericEvent {
                    continue;
                }
                let cookie = &mut event.generic_event_cookie;
                if cookie.extension != self.extension || xlib::XGetEventData(self.dpy, cookie) == 0
                {
                    continue;
                }
                let kind = cookie.evtype;
                let detail = (*cookie.data.cast::<xinput2::XIRawEvent>()).detail;
                xlib::XFreeEventData(self.dpy, cookie);
                let is_known = devices.is_some_and(|d| d.told(kind, detail));
                if !is_known {
                    self.handle(kind, detail, input);
                } else if (kind, detail) == (xinput2::XI_RawButtonPress, 3) {
                    // Only X11 knows where it was.
                    input.right_click_was_at(input.cursor());
                }
            }
        }
    }

    fn handle(&mut self, kind: c_int, detail: c_int, input: &SharedInput) {
        match kind {
            xinput2::XI_RawKeyPress => press(&mut self.tracker, detail as u32, input),
            xinput2::XI_RawKeyRelease => release(&mut self.tracker, detail as u32, input),
            xinput2::XI_RawButtonPress => match detail {
                1 => {
                    input.clicked();
                }
                3 => input.right_clicked(input.cursor()),
                // The wheel, up and down.
                4 | 5 => {
                    input.scrolled();
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Reads where the pointer is, and what is held down.
    fn read_pointer(&mut self, shared: &HookShared, devices: Option<&Devices>) {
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
        shared.ctrl.store(
            is_down(xlib::ControlMask) || devices.is_some_and(Devices::ctrl_held),
            Ordering::Relaxed,
        );
        if std::mem::replace(&mut self.seen_pointer, true) {
            shared.input.moved_to((x, y));
        } else {
            shared.input.start_at((x, y));
        }
        // Comes after the position, so that a release is never seen with an older one.
        shared
            .left_button
            .store(is_down(xlib::Button1Mask), Ordering::Release);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: nothing uses the connection after this.
        unsafe { xlib::XCloseDisplay(self.dpy) };
    }
}

/// `key` is an X11 keycode.
fn press(tracker: &mut KeyTracker, key: u32, input: &SharedInput) {
    if let Some(tap) = tracker.press(key, paw_for_key(key), input.now_ms()) {
        input.key_pressed(tap);
    }
}

fn release(tracker: &mut KeyTracker, key: u32, input: &SharedInput) {
    if let Some(lift) = tracker.release(key, input.now_ms()) {
        input.key_released(lift);
    }
}

/// The input devices themselves. Wayland tells an app nothing about keys that go to other apps,
/// so this is the only way there. It works for users in the `input` group.
struct Devices {
    files: Vec<(PathBuf, File)>,
    tracker: KeyTracker,
    /// Whether the left and the right Ctrl key are down.
    ctrl: [bool; 2],
    clicked: Option<Instant>,
    wheeled: Option<Instant>,
    session: Option<gio::DBusProxy>,
}

/// The login session of this user, which knows whether the screen is locked. `None` on systems
/// that do not have it.
fn login_session() -> Option<gio::DBusProxy> {
    let proxy = gio::DBusProxy::for_bus_sync(
        gio::BusType::System,
        gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES | gio::DBusProxyFlags::DO_NOT_CONNECT_SIGNALS,
        None,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.DBus.Properties",
        gio::Cancellable::NONE,
    );
    proxy.ok().filter(|p| property(p, "Active").is_some())
}

fn property(session: &gio::DBusProxy, name: &str) -> Option<bool> {
    const TIMEOUT_MS: i32 = 500;
    let what = ("org.freedesktop.login1.Session", name);
    let answer = session.call_sync(
        "Get",
        Some(&what.into()),
        gio::DBusCallFlags::NONE,
        TIMEOUT_MS,
        gio::Cancellable::NONE,
    );
    answer.ok()?.child_value(0).as_variant()?.get()
}

/// One `input_event` of a 64-bit kernel: the time, then the type, the code and the value.
const EVENT_SIZE: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceEvent {
    KeyDown(u32),
    KeyUp(u32),
    Button,
    Wheel,
}

fn device_event(raw: &[u8; EVENT_SIZE]) -> Option<DeviceEvent> {
    const EV_KEY: u16 = 1;
    const EV_REL: u16 = 2;
    const REL_WHEEL: u16 = 8;
    const BTN_LEFT: u16 = 0x110;
    const BTN_RIGHT: u16 = 0x111;
    let kind = u16::from_ne_bytes([raw[16], raw[17]]);
    let code = u16::from_ne_bytes([raw[18], raw[19]]);
    let value = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
    // X11 keycodes are the ones of the kernel plus 8, and end at 255.
    let key = u32::from(code) + 8;
    match (kind, code, value) {
        (EV_KEY, BTN_LEFT | BTN_RIGHT, 1) => Some(DeviceEvent::Button),
        (EV_KEY, 1..=247, 1) => Some(DeviceEvent::KeyDown(key)),
        (EV_KEY, 1..=247, 0) => Some(DeviceEvent::KeyUp(key)),
        (EV_REL, REL_WHEEL, _) => Some(DeviceEvent::Wheel),
        _ => None,
    }
}

fn device_paths() -> Vec<PathBuf> {
    let is_device = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default();
        name.to_string_lossy().starts_with("event")
    };
    let entries = std::fs::read_dir("/dev/input").into_iter().flatten();
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(is_device)
        .collect()
}

impl Devices {
    fn new() -> Self {
        let mut devices = Self {
            files: Vec::new(),
            tracker: KeyTracker::new(),
            ctrl: [false; 2],
            clicked: None,
            wheeled: None,
            session: login_session(),
        };
        devices.look();
        devices
    }

    /// Devices hear every key of the computer, so they are closed while the screen is locked or
    /// shows another user. Also opens what was plugged in since the last time.
    fn look(&mut self) {
        const O_NONBLOCK: i32 = 0o4000;
        if self.session.as_ref().is_some_and(|session| {
            property(session, "Active") != Some(true)
                || property(session, "LockedHint") == Some(true)
        }) {
            self.files.clear();
            self.ctrl = [false; 2];
            return;
        }
        for path in device_paths() {
            if self.files.iter().any(|(known, _)| *known == path) {
                continue;
            }
            let file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(O_NONBLOCK)
                .open(&path);
            if let Ok(file) = file {
                self.files.push((path, file));
            }
        }
    }

    fn ctrl_held(&self) -> bool {
        self.ctrl != [false; 2]
    }

    /// Whether an event of X11 was already told by the devices. Taps and two-finger scrolling on
    /// a touchpad are not: only X11 makes clicks and wheel steps of them.
    fn told(&self, kind: c_int, detail: c_int) -> bool {
        const SAME: Duration = Duration::from_millis(150);
        if self.files.is_empty() || kind != xinput2::XI_RawButtonPress {
            return !self.files.is_empty();
        }
        let last = match detail {
            4 | 5 => self.wheeled,
            _ => self.clicked,
        };
        last.is_some_and(|at| at.elapsed() < SAME)
    }

    /// Handles what happened since the last call.
    fn read_events(&mut self, input: &SharedInput) {
        // X11 keycodes of the left and the right Ctrl key.
        const CTRL: [u32; 2] = [37, 105];
        let mut buffer = [0_u8; EVENT_SIZE * 32];
        let open = self.files.len();
        let (tracker, ctrl) = (&mut self.tracker, &mut self.ctrl);
        let (clicked, wheeled) = (&mut self.clicked, &mut self.wheeled);
        let mut hold = |key, down| {
            if let Some(i) = CTRL.iter().position(|&k| k == key) {
                ctrl[i] = down;
            }
        };
        self.files.retain_mut(|(_, file)| loop {
            match file.read(&mut buffer) {
                Ok(0) => break true,
                Ok(size) => {
                    for event in buffer[..size].as_chunks().0.iter().filter_map(device_event) {
                        match event {
                            DeviceEvent::KeyDown(key) => {
                                hold(key, true);
                                press(tracker, key, input);
                            }
                            DeviceEvent::KeyUp(key) => {
                                hold(key, false);
                                release(tracker, key, input);
                            }
                            // Nobody knows where the pointer is while it is over other apps.
                            DeviceEvent::Button => {
                                *clicked = Some(Instant::now());
                                input.clicked();
                            }
                            DeviceEvent::Wheel => {
                                *wheeled = Some(Instant::now());
                                input.scrolled();
                            }
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break true,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // It was unplugged.
                Err(_) => break false,
            }
        });
        if self.files.len() < open {
            // Its keys can no longer be released.
            self.ctrl = [false; 2];
        }
    }
}

fn watch_input(shared: &HookShared) {
    /// How often to look for a locked screen and for new devices.
    const LOOK_AGAIN: Duration = Duration::from_secs(1);
    let Some(mut listener) = Listener::open() else {
        eprintln!("MeowDesk: there is no X11, so the cats cannot react to input.");
        return;
    };
    let mut devices = is_wayland_session().then(Devices::new);
    if devices.as_ref().is_some_and(|d| d.files.is_empty()) {
        eprintln!(
            "MeowDesk: on Wayland the cats only notice typing in some apps. See the README to \
             let them notice all of it."
        );
    }
    let mut looked = Instant::now();
    while shared.running.load(Ordering::Relaxed) {
        if let Some(devices) = &mut devices {
            if looked.elapsed() >= LOOK_AGAIN {
                looked = Instant::now();
                devices.look();
            }
            devices.read_events(&shared.input);
        }
        listener.read_events(&shared.input, devices.as_ref());
        listener.read_pointer(shared, devices.as_ref());
        thread::sleep(POLL_EVERY);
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
            .spawn(move || watch_input(&for_thread))
            .expect("failed to start the input thread");
        Self {
            shared,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// The window thread polls by itself here, so there is nothing to wake.
    pub fn acknowledge(&self) {}

    /// How many clicks there were since the start, in any window.
    pub fn presses(&self) -> u32 {
        self.shared.input.presses()
    }

    pub fn left_button_held(&self) -> bool {
        self.shared.left_button.load(Ordering::Acquire)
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

    pub fn gamepad_state(&self) -> super::GamepadState {
        super::GamepadState::default()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_events_are_read_like_the_ones_of_x11() {
        let event = |kind: u16, code: u16, value: i32| {
            let mut raw = [7_u8; EVENT_SIZE];
            raw[16..18].copy_from_slice(&kind.to_ne_bytes());
            raw[18..20].copy_from_slice(&code.to_ne_bytes());
            raw[20..].copy_from_slice(&value.to_ne_bytes());
            device_event(&raw)
        };
        // The A key is 30 for the kernel and 38 for X11, and lies on the left.
        assert_eq!(event(1, 30, 1), Some(DeviceEvent::KeyDown(38)));
        assert_eq!(event(1, 30, 0), Some(DeviceEvent::KeyUp(38)));
        assert_eq!(paw_for_key(38), Some(Paw::Left));
        assert_eq!(event(1, 30, 2), None, "a held key repeats");
        assert_eq!(event(1, 0x110, 1), Some(DeviceEvent::Button));
        assert_eq!(event(1, 0x111, 1), Some(DeviceEvent::Button));
        assert_eq!(event(2, 8, -1), Some(DeviceEvent::Wheel));
        assert_eq!(event(2, 0, 5), None, "a movement");
    }
}
