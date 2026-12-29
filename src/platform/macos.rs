use std::ffi::c_void;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use core_graphics::display::CGDisplay;
use core_graphics::event::{CGEvent, CGEventField, CGEventType, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;

use super::focus_rules::app_use;
use super::input::{KeyTracker, Paw, SharedInput};
use super::{Rect, TapKind};
use crate::domain::types::{AppUse, InputDelta, SmartFocusConsent};

pub fn query_primary_work_area() -> Option<Rect> {
    let bounds = CGDisplay::main().bounds();
    let left = bounds.origin.x.round() as i32;
    let top = bounds.origin.y.round() as i32;
    let right = (bounds.origin.x + bounds.size.width).round() as i32;
    let bottom = (bounds.origin.y + bounds.size.height).round() as i32;
    if right > left && bottom > top {
        // Reserve standard macOS top menu bar (25 pt) so cats/panel stay below it.
        Some(Rect::new(left, top + 25, right, bottom))
    } else {
        None
    }
}

/// The user's Pictures folder.
pub fn pictures_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Pictures"))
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
        use objc2::{class, msg_send, runtime::AnyObject};
        use objc2_foundation::NSRect;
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
            let f: NSRect = msg_send![screen, frame];
            let bottom = CGDisplay::main().bounds().size.height - f.origin.y;
            Some(Rect::new(
                f.origin.x as i32,
                (bottom - f.size.height) as i32,
                (f.origin.x + f.size.width) as i32,
                bottom as i32,
            ))
        }
    }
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
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.meodesk.app</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#,
        exe.display()
    );
    std::fs::write(agent, text)
}

/// The app that the user works in. Without consent it asks macOS nothing at all.
pub fn sample_foreground_app(consent: SmartFocusConsent) -> Option<AppUse> {
    (consent == SmartFocusConsent::Granted)
        .then(|| app_use(&foreground_program().unwrap_or_default()))
}

fn foreground_program() -> Option<String> {
    let ask = |args: &[&str]| {
        let answer = Command::new("lsappinfo").args(args).output().ok()?;
        let text = String::from_utf8_lossy(&answer.stdout).trim().to_string();
        (answer.status.success() && !text.is_empty()).then_some(text)
    };
    let id = ask(&["front"])?;
    // The answer looks like "LSDisplayName"="Safari".
    let info = ask(&["info", "-only", "name", &id])?;
    let (_, name) = info.split_once('=')?;
    Some(name.trim().trim_matches('"').to_string())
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
}

fn current_cursor() -> (i32, i32) {
    if let Ok(src) = CGEventSource::new(CGEventSourceStateID::CombinedSessionState) {
        if let Ok(ev) = CGEvent::new(src) {
            let pt: CGPoint = ev.location();
            return (pt.x.round() as i32, pt.y.round() as i32);
        }
    }
    (0, 0)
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
    fn CFRelease(cf: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
    static kCFRunLoopDefaultMode: *const c_void;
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
        // kCGEventMouseMoved = 5, LeftMouseDragged = 6, RightMouseDragged = 7
        5..=7 => {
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
    event
}

pub struct MacInputHook {
    shared: Arc<HookShared>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl MacInputHook {
    /// The window thread polls by itself here, so there is nothing to wake.
    pub fn acknowledge(&self) {}

    pub fn start(taps: SyncSender<TapKind>) -> Self {
        let shared = Arc::new(HookShared {
            input: SharedInput::new(taps, current_cursor()),
            running: AtomicBool::new(true),
        });

        let bg = shared.clone();
        let handle = thread::Builder::new()
            .name("macos-input".to_string())
            .spawn(move || {
                let mask: u64 = (1 << (CGEventType::LeftMouseDown as u64))
                    | (1 << (CGEventType::RightMouseDown as u64))
                    | (1 << (CGEventType::MouseMoved as u64))
                    | (1 << (CGEventType::LeftMouseDragged as u64))
                    | (1 << (CGEventType::RightMouseDragged as u64))
                    | (1 << (CGEventType::KeyDown as u64))
                    | (1 << (CGEventType::KeyUp as u64))
                    | (1 << (CGEventType::ScrollWheel as u64));

                let mut ctx = Box::new(TapContext {
                    shared: bg.clone(),
                    keys: KeyTracker::new(),
                    port: std::ptr::null_mut(),
                });

                let ctx_ptr = (&mut *ctx as *mut TapContext).cast::<c_void>();
                // kCGSessionEventTap = 1, kCGHeadInsertEventTap = 0, kCGEventTapOptionListenOnly = 1
                // SAFETY: `ctx` lives until this thread ends, after the tap is released.
                let port = unsafe { CGEventTapCreate(1, 0, 1, mask, event_tap_callback, ctx_ptr) };

                if !port.is_null() {
                    ctx.port = port;
                    // SAFETY: the port is valid, and both objects are released once, after the
                    // last run of the loop that uses them.
                    unsafe {
                        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
                        let rl = CFRunLoopGetCurrent();
                        CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                        CGEventTapEnable(port, true);
                        while bg.running.load(Ordering::Relaxed) {
                            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, false);
                        }
                        CFRelease(source);
                        CFRelease(port);
                    }
                } else {
                    eprintln!(
                        "MeowDesk: grant Input Monitoring / Accessibility permission in System Settings for global keyboard reactions. Falling back to cursor tracking."
                    );
                    while bg.running.load(Ordering::Relaxed) {
                        bg.input.moved_to(current_cursor());
                        thread::sleep(Duration::from_millis(33));
                    }
                }
            })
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

    pub fn cursor_pos(&self) -> (i32, i32) {
        self.shared.input.cursor()
    }

    pub fn drain_delta(&self) -> InputDelta {
        self.shared.input.drain_delta()
    }

    pub fn last_right_click(&self) -> (u32, (i32, i32)) {
        self.shared.input.last_right_click()
    }

    pub fn shutdown(&self) {
        self.shared.running.store(false, Ordering::Release);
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
