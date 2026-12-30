//! Event-driven Linux input hook: XInput2 on X11 plus optional `/dev/input` on Wayland.

use std::ffi::{c_int, c_uint, c_ulong, c_void};
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gtk::gio::{self, prelude::DBusProxyExt};
use x11::{xinput2, xlib};

use super::input::{KeyTracker, Paw, SharedInput};
use super::linux::{is_wayland_session, to_logical};
use super::TapKind;
use crate::domain::types::InputDelta;

/// Maximum wait in `poll()` on Wayland (to check device hotplug/lock state) or if `eventfd` fails.
const WAYLAND_POLL_MS: c_int = 1_000;
const FALLBACK_POLL_MS: c_int = 100;
/// How long mouse movements may gather before they are read together. A gaming mouse sends up to
/// 8000 a second, and each would wake this thread and ask the X server for the pointer.
const MOVE_BATCH: Duration = Duration::from_millis(8);
const EFD_NONBLOCK: c_int = 0o4000;
const EFD_CLOEXEC: c_int = 0o2_000_000;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const POLLIN: i16 = 0x0001;
const POLLERR: i16 = 0x0008;
const POLLHUP: i16 = 0x0010;
const POLLNVAL: i16 = 0x0020;

extern "C" {
    fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
    fn eventfd(initval: c_uint, flags: c_int) -> c_int;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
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
    /// One-shot gate so the input thread wakes the GTK main loop at most once per frame.
    wake_armed: AtomicBool,
    /// Set by the input thread when fresh input arrived, so resting/ambient frames run at once.
    input_pending: AtomicBool,
    /// `eventfd` written on shutdown so `poll()` can sleep indefinitely while idle on X11.
    wake_fd: c_int,
}

impl HookShared {
    fn notify_main_loop(&self) {
        self.input_pending.store(true, Ordering::Release);
        if self.wake_armed.swap(false, Ordering::AcqRel) {
            gtk::glib::MainContext::default().wakeup();
        }
    }
}

impl Drop for HookShared {
    fn drop(&mut self) {
        if self.wake_fd >= 0 {
            // SAFETY: `wake_fd` is an owned file descriptor created by `eventfd`.
            unsafe { close(self.wake_fd) };
        }
    }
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
            xinput2::XI_RawButtonRelease,
            xinput2::XI_RawMotion,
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

    fn fd(&self) -> c_int {
        // SAFETY: `self.dpy` is an open X11 display connection.
        unsafe { xlib::XConnectionNumber(self.dpy) }
    }

    fn has_pending(&self) -> bool {
        // SAFETY: `self.dpy` is an open X11 display connection.
        unsafe { xlib::XPending(self.dpy) > 0 }
    }

    /// Handles what happened since the last call. Returns `(pointer_dirty, discrete_input)`, where
    /// `discrete_input` is true for keys/buttons/wheel (excluding high-rate `XI_RawMotion`) so
    /// 500–1000 Hz mice cannot cause wakeup storms when cats are hidden or resting.
    fn read_events(&mut self, input: &SharedInput, devices: Option<&Devices>) -> (bool, bool) {
        let mut pointer_dirty = false;
        let mut discrete_input = false;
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
                pointer_dirty = true;
                if kind != xinput2::XI_RawMotion {
                    discrete_input = true;
                }
                let is_known = devices.is_some_and(|d| d.told(kind, detail));
                if !is_known {
                    self.handle(kind, detail, input);
                } else if (kind, detail) == (xinput2::XI_RawButtonPress, 3) {
                    // Only X11 knows where it was.
                    input.right_click_was_at(input.cursor());
                }
            }
        }
        (pointer_dirty, discrete_input)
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

    /// Handles what happened since the last call. Returns `true` if any input event was read.
    fn read_events(&mut self, input: &SharedInput) -> bool {
        // X11 keycodes of the left and the right Ctrl key.
        const CTRL: [u32; 2] = [37, 105];
        let mut buffer = [0_u8; EVENT_SIZE * 32];
        let open = self.files.len();
        let mut any = false;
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
                        any = true;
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
        any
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
    let mut pollfds = Vec::new();
    // Seed initial cursor position and modifier state once on startup.
    listener.read_pointer(shared, devices.as_ref());
    while shared.running.load(Ordering::Acquire) {
        if !listener.has_pending() {
            pollfds.clear();
            pollfds.push(PollFd {
                fd: listener.fd(),
                events: POLLIN,
                revents: 0,
            });
            if shared.wake_fd >= 0 {
                pollfds.push(PollFd {
                    fd: shared.wake_fd,
                    events: POLLIN,
                    revents: 0,
                });
            }
            if let Some(devs) = &devices {
                for (_, file) in &devs.files {
                    pollfds.push(PollFd {
                        fd: file.as_raw_fd(),
                        events: POLLIN,
                        revents: 0,
                    });
                }
            }
            let timeout = if devices.is_some() {
                WAYLAND_POLL_MS
            } else if shared.wake_fd >= 0 {
                -1
            } else {
                FALLBACK_POLL_MS
            };
            // SAFETY: `pollfds` points to valid, initialized `PollFd` entries for `pollfds.len()`.
            let ready = unsafe { poll(pollfds.as_mut_ptr(), pollfds.len() as c_ulong, timeout) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if pollfds[0].revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
                break;
            }
        }
        if !shared.running.load(Ordering::Acquire) {
            break;
        }
        let mut evdev_activity = false;
        if let Some(devices) = &mut devices {
            if looked.elapsed() >= LOOK_AGAIN {
                looked = Instant::now();
                devices.look();
            }
            evdev_activity = devices.read_events(&shared.input);
        }
        let (pointer_dirty, discrete_input) = listener.read_events(&shared.input, devices.as_ref());
        if pointer_dirty || shared.left_button.load(Ordering::Relaxed) {
            listener.read_pointer(shared, devices.as_ref());
        } else if let Some(devs) = &devices {
            // On Wayland, native apps emit no X11 events, so mirror `/dev/input` Ctrl directly.
            shared.ctrl.store(devs.ctrl_held(), Ordering::Relaxed);
        }
        if discrete_input || evdev_activity {
            shared.notify_main_loop();
        } else {
            // Only the mouse moved. A key that comes now waits no longer than this.
            thread::sleep(MOVE_BATCH);
        }
    }
}

pub struct LinuxInputHook {
    shared: Arc<HookShared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl LinuxInputHook {
    pub fn start(taps: SyncSender<TapKind>) -> Self {
        // SAFETY: `eventfd` is a standard Linux syscall; failure returns -1 and is handled.
        let wake_fd = unsafe { eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC) };
        let shared = Arc::new(HookShared {
            input: SharedInput::new(taps, (0, 0)),
            running: AtomicBool::new(true),
            ctrl: AtomicBool::new(false),
            left_button: AtomicBool::new(false),
            wake_armed: AtomicBool::new(true),
            input_pending: AtomicBool::new(false),
            wake_fd,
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

    /// Re-arms the main-loop wakeup gate so the next input event wakes GTK immediately.
    pub fn acknowledge(&self) {
        self.shared.wake_armed.store(true, Ordering::Release);
    }

    /// Returns `true` if fresh input arrived since the last check.
    pub fn take_input_pending(&self) -> bool {
        self.shared.input_pending.swap(false, Ordering::AcqRel)
    }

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
        if self.shared.wake_fd >= 0 {
            let one = 1_u64.to_ne_bytes();
            // SAFETY: `wake_fd` is a live `eventfd` owned by `self.shared`.
            unsafe {
                let _ = write(self.shared.wake_fd, one.as_ptr().cast(), one.len());
            }
        }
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
