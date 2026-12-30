use std::ffi::c_void;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_graphics::display::CGDisplay;
use core_graphics::event::{CGEvent, CGEventField, CGEventType, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSRect;

use super::focus_rules::app_use;
use super::input::{KeyTracker, Paw, SharedInput};
use super::{Rect, TapKind};
use crate::domain::types::{AppUse, InputDelta, SmartFocusConsent};

/// Turns a rectangle of AppKit, which counts y upward from the bottom of the primary screen,
/// into one that counts downward from its top.
fn from_app_kit(r: NSRect) -> Rect {
    let bottom = CGDisplay::main().bounds().size.height - r.origin.y;
    Rect::new(
        r.origin.x.round() as i32,
        (bottom - r.size.height).round() as i32,
        (r.origin.x + r.size.width).round() as i32,
        bottom.round() as i32,
    )
}

/// The frame of each screen, and the part without the menu bar and the Dock. The primary screen
/// comes first. Call this on the main thread.
fn screens() -> Vec<(Rect, Rect)> {
    // SAFETY: these are documented AppKit calls with matching types, on the main thread.
    unsafe {
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        if screens.is_null() {
            return Vec::new();
        }
        let count: usize = msg_send![screens, count];
        (0..count)
            .map(|i| {
                let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                let whole: NSRect = msg_send![screen, frame];
                let usable: NSRect = msg_send![screen, visibleFrame];
                (from_app_kit(whole), from_app_kit(usable))
            })
            .collect()
    }
}

pub fn query_primary_work_area() -> Option<Rect> {
    screens().first().map(|&(_, usable)| usable)
}

/// The usable area of the screen under the center of `r`, or `None` when it was unplugged.
pub fn work_area_near(r: Rect) -> Option<Rect> {
    screens()
        .into_iter()
        .find(|(whole, _)| r.is_centered_in(whole))
        .map(|(_, usable)| usable)
}

/// Ends the wait of the event loop. Any thread may call this.
pub fn wake_main_loop() {
    // SAFETY: the main loop lives as long as the app, and waking it is allowed from anywhere.
    unsafe { CFRunLoopWakeUp(CFRunLoopGetMain()) };
}

/// Another app that had the focus. Hiding a window does not give it back by itself on macOS.
pub struct FocusedApp(Retained<AnyObject>);

fn this_app() -> Option<Retained<AnyObject>> {
    // SAFETY: a documented call with matching types.
    unsafe { msg_send![class!(NSRunningApplication), currentApplication] }
}

impl FocusedApp {
    /// The app that has the focus now, unless it is this one.
    pub fn now() -> Option<Self> {
        // SAFETY: documented calls with matching types.
        unsafe {
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: Option<Retained<AnyObject>> = msg_send![workspace, frontmostApplication];
            let app = app?;
            let is_this: bool = msg_send![&*app, isEqual: &*this_app()?];
            (!is_this).then_some(Self(app))
        }
    }

    /// Gives the focus back, unless the user already went on to another app.
    pub fn restore(self) {
        const IGNORING_OTHER_APPS: usize = 2;
        // SAFETY: as above.
        unsafe {
            let is_active = this_app().is_some_and(|app| msg_send![&*app, isActive]);
            if is_active {
                let _: bool = msg_send![&*self.0, activateWithOptions: IGNORING_OTHER_APPS];
            }
        }
    }
}

/// Whether the user wants animations, from the accessibility settings.
pub fn animations_enabled() -> bool {
    // SAFETY: as above.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduced: bool = msg_send![workspace, accessibilityDisplayShouldReduceMotion];
        !reduced
    }
}

/// The user's Pictures folder.
pub fn pictures_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Pictures"))
}

/// Opens a page in the browser of the user.
pub fn open_link(url: &str) {
    let _ = Command::new("open").arg(url).spawn();
}

/// Shows a saved file in Finder.
pub fn reveal_file(path: &std::path::Path) {
    let _ = Command::new("open").arg("-R").arg(path).spawn();
}

/// Finds the screen that shows a full-screen app. It never reads names or titles.
/// macOS reports only the app in front, so the cats return when another app gets focus.
#[derive(Default)]
pub struct FullscreenWatch;

impl FullscreenWatch {
    pub fn new() -> Self {
        Self
    }

    /// Call this on the main thread.
    pub fn poll(&mut self) -> Option<Rect> {
        // NSApplicationPresentationOptions: HideMenuBar for games, FullScreen for the rest.
        const FULL_SCREEN: usize = 1 << 3 | 1 << 10;
        // SAFETY: these are documented AppKit calls with matching types, on the main thread.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let options: usize = msg_send![app, currentSystemPresentationOptions];
            if options & FULL_SCREEN == 0 {
                return None;
            }
            // The screen with keyboard focus. AppKit counts y upward from the primary screen.
            let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
            if screen.is_null() {
                return None;
            }
            Some(from_app_kit(msg_send![screen, frame]))
        }
    }
}

/// Escapes text for use inside an XML element.
fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Chooses whether macOS starts the app when the user signs in.
pub fn set_auto_start(enabled: bool) -> io::Result<()> {
    let home = std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?;
    let dir = PathBuf::from(home).join("Library/LaunchAgents");
    let agent = dir.join("com.meodesk.app.plist");
    if !enabled {
        return super::remove_if_present(&agent);
    }
    let exe = std::env::current_exe()?;
    std::fs::create_dir_all(&dir)?;
    let escaped = escape_xml(&exe.to_string_lossy());
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.meodesk.app</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
    );
    // macOS may tell the user about every change here.
    if std::fs::read_to_string(&agent).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(agent, text)
}

/// The app that the user works in. Without consent it asks macOS nothing at all.
pub fn sample_foreground_app(consent: SmartFocusConsent) -> Option<AppUse> {
    (consent == SmartFocusConsent::Granted)
        .then(|| app_use(&foreground_program().unwrap_or_default()))
}

fn foreground_program() -> Option<String> {
    // SAFETY: documented AppKit/Foundation calls with matching types, on the main thread.
    // `utf8` points into `name` and is copied before `name` is dropped.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = msg_send![workspace, frontmostApplication];
        let app = app?;
        let name: Option<Retained<AnyObject>> = msg_send![&*app, localizedName];
        let name = name?;
        let utf8: *const std::ffi::c_char = msg_send![&*name, UTF8String];
        if utf8.is_null() {
            return None;
        }
        let text = std::ffi::CStr::from_ptr(utf8)
            .to_string_lossy()
            .into_owned();
        (!text.is_empty()).then_some(text)
    }
}

/// The paw nearest to a key, or `None` for keys in the middle.
fn paw_for_key(keycode: u32) -> Option<Paw> {
    match keycode {
        // A S D F G Z X C V B Q W E R T 1 2 3 4 5 ` Tab Esc Caps LShift LCtrl LOpt LCmd
        0..=3 | 5..=15 | 17..=23 | 48 | 50 | 53 | 55..=59 => Some(Paw::Left),
        // Y U I O P H J K L N M 6 7 8 9 0 Return Backspace Arrows Punctuation
        4 | 16 | 24..=47 | 51 | 54 | 60..=62 | 115..=126 => Some(Paw::Right),
        _ => None,
    }
}

struct HookShared {
    input: SharedInput,
    running: AtomicBool,
    /// True while a `CGEventTap` is actively delivering cursor updates, so `cursor_pos()` avoids
    /// per-frame `CGEventSource`/`CGEvent` allocations.
    tap_active: AtomicBool,
    /// One-shot gate re-armed by `acknowledge()` so rapid typing does not flood `CFRunLoopWakeUp`.
    wake_armed: AtomicBool,
    /// Current `CFRunLoopRef` of the input thread, stopped immediately in `shutdown()`.
    run_loop: Mutex<Option<usize>>,
}

fn current_cursor() -> Option<(i32, i32)> {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let at = CGEvent::new(source).ok()?.location();
    Some((at.x.round() as i32, at.y.round() as i32))
}

// Raw CoreGraphics/CoreFoundation FFI for listen-only CGEventTap.
type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type CGEventRef = *mut c_void;

type CGEventTapCallBack = extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CFRunLoopGetMain() -> CFRunLoopRef;
    fn CFRunLoopWakeUp(run_loop: CFRunLoopRef);
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: CGEventField) -> i64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: *const c_void);
    fn CFRunLoopRunInMode(
        mode: *const c_void,
        seconds: f64,
        return_after_source_handled: bool,
    ) -> i32;
    fn CFRunLoopStop(rl: CFRunLoopRef);
    fn CFRelease(cf: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
    static kCFRunLoopDefaultMode: *const c_void;
}

/// The bit that is set while this very key is down. Left and right keys have their own ones.
fn modifier_flag(keycode: u32) -> Option<u64> {
    Some(match keycode {
        59 => 0x1,
        56 => 0x2,
        60 => 0x4,
        55 => 0x8,
        54 => 0x10,
        58 => 0x20,
        61 => 0x40,
        62 => 0x2000,
        _ => return None,
    })
}

struct TapContext {
    shared: Arc<HookShared>,
    keys: KeyTracker,
    port: CFMachPortRef,
}

extern "C" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    // SAFETY: `start` passes a context that outlives the tap, and only this thread uses it.
    let ctx = unsafe { &mut *(user_info as *mut TapContext) };
    // kCGEventTapDisabledByTimeout (0xFFFFFFFE) or DisabledByUserInput (0xFFFFFFFF)
    if event_type == 0xFFFF_FFFE || event_type == 0xFFFF_FFFF {
        if !ctx.port.is_null() {
            // SAFETY: the port is alive for as long as its callback runs.
            unsafe { CGEventTapEnable(ctx.port, true) };
        }
        return event;
    }
    if event.is_null() {
        return event;
    }

    let input = &ctx.shared.input;
    let key = || {
        // SAFETY: the system keeps the event alive during this callback.
        unsafe { CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_KEYCODE) as u32 }
    };
    let position = || {
        // SAFETY: as above.
        let at = unsafe { CGEventGetLocation(event) };
        (at.x.round() as i32, at.y.round() as i32)
    };
    match event_type {
        // kCGEventKeyDown = 10
        10 => {
            let key = key();
            if let Some(tap) = ctx.keys.press(key, paw_for_key(key), input.now_ms()) {
                input.key_pressed(tap);
            }
        }
        // kCGEventKeyUp = 11
        11 => {
            if let Some(lift) = ctx.keys.release(key(), input.now_ms()) {
                input.key_released(lift);
            }
        }
        // kCGEventFlagsChanged = 12: Shift, Control, Option and Command have no other events.
        12 => {
            let key = key();
            // SAFETY: the system keeps the event alive during this callback.
            let flags = unsafe { CGEventGetFlags(event) };
            let Some(flag) = modifier_flag(key) else {
                return event;
            };
            let now = input.now_ms();
            if flags & flag != 0 {
                if let Some(tap) = ctx.keys.press(key, paw_for_key(key), now) {
                    input.key_pressed(tap);
                }
            } else if let Some(lift) = ctx.keys.release(key, now) {
                input.key_released(lift);
            }
        }
        // kCGEventMouseMoved = 5, LeftMouseDragged = 6, RightMouseDragged = 7,
        // kCGEventOtherMouseDragged = 27
        5..=7 | 27 => {
            input.moved_to(position());
        }
        // kCGEventLeftMouseDown = 1
        1 => {
            input.clicked();
        }
        // kCGEventRightMouseDown = 3
        3 => input.right_clicked(position()),
        // kCGEventScrollWheel = 22
        22 => {
            input.scrolled();
        }
        _ => {}
    }
    // The cats react at once, and not when they would have moved anyway.
    if !matches!(event_type, 5..=7 | 27) && ctx.shared.wake_armed.swap(false, Ordering::AcqRel) {
        wake_main_loop();
    }
    event
}

fn mask_of(kinds: &[CGEventType]) -> u64 {
    kinds.iter().fold(0, |mask, &kind| mask | 1 << kind as u64)
}

/// Where a tap sits.
const HARDWARE: u32 = 0;
const SESSION: u32 = 1;

/// Listens to events until `stop` says so. Returns false when macOS does not allow it.
fn listen(
    shared: &Arc<HookShared>,
    place: u32,
    mask: u64,
    poll_seconds: f64,
    stop: impl Fn() -> bool,
) -> bool {
    let mut ctx = Box::new(TapContext {
        shared: shared.clone(),
        keys: KeyTracker::new(),
        port: std::ptr::null_mut(),
    });
    let ctx_ptr = (&raw mut *ctx).cast::<c_void>();
    // kCGHeadInsertEventTap = 0, kCGEventTapOptionListenOnly = 1
    // SAFETY: `ctx` lives until this function ends, after the tap is gone.
    let port = unsafe { CGEventTapCreate(place, 0, 1, mask, event_tap_callback, ctx_ptr) };
    if port.is_null() {
        return false;
    }
    // SAFETY: the callback only runs inside the loop below, on this thread. The port is valid,
    // and both objects are released once, after the last run of the loop that uses them.
    unsafe {
        (*ctx_ptr.cast::<TapContext>()).port = port;
        let rl = CFRunLoopGetCurrent();
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
        CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
        CGEventTapEnable(port, true);
        if let Ok(mut guard) = shared.run_loop.lock() {
            *guard = Some(rl as usize);
        }
        shared.tap_active.store(true, Ordering::Release);
        while !stop() {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, poll_seconds, false);
        }
        shared.tap_active.store(false, Ordering::Release);
        if let Ok(mut guard) = shared.run_loop.lock() {
            *guard = None;
        }
        CFMachPortInvalidate(port);
        CFRelease(source);
        CFRelease(port);
    }
    true
}

fn watch_input(shared: Arc<HookShared>) {
    let mouse = mask_of(&[
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::MouseMoved,
        CGEventType::LeftMouseDragged,
        CGEventType::RightMouseDragged,
        CGEventType::OtherMouseDragged,
        CGEventType::ScrollWheel,
    ]);
    let keys = mask_of(&[
        CGEventType::KeyDown,
        CGEventType::KeyUp,
        CGEventType::FlagsChanged,
    ]);
    let quit = || !shared.running.load(Ordering::Acquire);
    // SAFETY: these calls have no preconditions.
    let is_allowed = || unsafe { CGPreflightListenEventAccess() };
    if !is_allowed() {
        eprintln!(
            "MeowDesk: allow Input Monitoring in System Settings, so the cats notice your typing."
        );
        // Shows the question of the system, but only the first time.
        // SAFETY: as above.
        unsafe { CGRequestListenEventAccess() };
    }
    while !quit() {
        let allowed = is_allowed();
        // Only the first place tells left and right modifier keys apart, but macOS may refuse it.
        // Once allowed, `shutdown()` wakes the run loop via `CFRunLoopStop`, and a 2 s cap keeps
        // shutdown bounded even if `CFRunLoopStop` races just before `CFRunLoopRunInMode`.
        if allowed
            && (listen(&shared, HARDWARE, mouse | keys, 2.0, quit)
                || listen(&shared, SESSION, mouse | keys, 2.0, quit))
        {
            return;
        }
        // The mouse needs no permission. The keys follow as soon as the user allows them.
        let since = Instant::now();
        let try_keys = || {
            if allowed {
                since.elapsed() >= Duration::from_secs(30)
            } else {
                is_allowed()
            }
        };
        if !listen(&shared, SESSION, mouse, 0.25, || quit() || try_keys()) {
            thread::sleep(Duration::from_millis(500));
        }
    }
}

pub struct MacInputHook {
    shared: Arc<HookShared>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl MacInputHook {
    /// Re-arms the main-loop wakeup gate so the next discrete event wakes AppKit immediately.
    pub fn acknowledge(&self) {
        self.shared.wake_armed.store(true, Ordering::Release);
    }

    pub fn start(taps: SyncSender<TapKind>) -> Self {
        let shared = Arc::new(HookShared {
            input: SharedInput::new(taps, current_cursor().unwrap_or_default()),
            running: AtomicBool::new(true),
            tap_active: AtomicBool::new(false),
            wake_armed: AtomicBool::new(true),
            run_loop: Mutex::new(None),
        });

        let bg = shared.clone();
        let handle = thread::Builder::new()
            .name("macos-input".to_string())
            .spawn(move || watch_input(bg))
            .expect("failed to spawn macOS input hook thread");

        Self {
            shared,
            join_handle: Mutex::new(Some(handle)),
        }
    }

    pub fn left_button_held(&self) -> bool {
        // kCGEventSourceStateCombinedSessionState = 0, kCGMouseButtonLeft = 0
        // SAFETY: no preconditions.
        unsafe { CGEventSourceButtonState(0, 0) }
    }

    pub fn ctrl_held(&self) -> bool {
        // kCGEventSourceStateCombinedSessionState = 0, kCGEventFlagMaskControl = 1 << 18
        // SAFETY: no preconditions.
        unsafe { CGEventSourceFlagsState(0) & (1 << 18) != 0 }
    }

    /// Reads the tap-updated cursor atomically when the tap is active; only queries CoreGraphics
    /// directly while the tap is not running.
    pub fn cursor_pos(&self) -> (i32, i32) {
        if self.shared.tap_active.load(Ordering::Acquire) {
            return self.shared.input.cursor();
        }
        current_cursor().unwrap_or_else(|| self.shared.input.cursor())
    }

    pub fn drain_delta(&self) -> InputDelta {
        self.shared.input.drain_delta()
    }

    pub fn last_right_click(&self) -> (u32, (i32, i32)) {
        self.shared.input.last_right_click()
    }

    pub fn gamepad_state(&self) -> super::GamepadState {
        super::GamepadState::default()
    }

    pub fn shutdown(&self) {
        self.shared.running.store(false, Ordering::Release);
        if let Ok(guard) = self.shared.run_loop.lock() {
            if let Some(rl) = *guard {
                // SAFETY: `rl` is a live `CFRunLoopRef` guarded by the mutex while `listen()`
                // is inside its run-loop. `CFRunLoopStop` is thread-safe.
                unsafe { CFRunLoopStop(rl as CFRunLoopRef) };
            }
        }
        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(h) = guard.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for MacInputHook {
    fn drop(&mut self) {
        self.shutdown();
    }
}
