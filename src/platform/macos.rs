use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_graphics::display::CGDisplay;
use core_graphics::event::{CGEvent, CGEventField, CGEventType, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;

use crate::domain::types::{InputDelta, SmartFocusConsent, WorkCategory};
use crate::platform::focus_rules::{classify_process_and_title, friendly_app_name, is_browser_app};
use crate::platform::input_filter::KeyRepeatFilter;
use crate::platform::{FocusSensor, InputSensor, Rect, TapKind};

const TAP_THROTTLE_MS: u64 = 33;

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

pub fn set_auto_start(enabled: bool) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let dir = PathBuf::from(home).join("Library/LaunchAgents");
    let plist = dir.join("com.meodesk.app.plist");
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let content = format!(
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
            exe.to_string_lossy()
        );
        let _ = std::fs::write(&plist, content);
    } else {
        let _ = std::fs::remove_file(&plist);
    }
}

pub fn sample_foreground_app(
    consent: SmartFocusConsent,
    browser_keyword_nudge: bool,
) -> Option<(WorkCategory, Option<String>)> {
    if consent != SmartFocusConsent::Granted {
        return None;
    }
    let front = Command::new("lsappinfo").arg("front").output().ok()?;
    if !front.status.success() {
        return Some((WorkCategory::Neutral, None));
    }
    let asn = String::from_utf8_lossy(&front.stdout).trim().to_string();
    if asn.is_empty() {
        return Some((WorkCategory::Neutral, None));
    }
    let info = Command::new("lsappinfo")
        .args(["info", "-only", "name", &asn])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&info.stdout);
    let raw_name = text
        .split('=')
        .nth(1)
        .map(|s| s.trim().trim_matches('"').to_string())
        .unwrap_or_default();
    if raw_name.is_empty() {
        return Some((WorkCategory::Neutral, None));
    }
    let lower = raw_name.to_ascii_lowercase();
    let app_name = friendly_app_name(&lower);
    let category = if is_browser_app(&lower) && browser_keyword_nudge {
        classify_process_and_title(&lower, None, true)
    } else {
        classify_process_and_title(&lower, None, false)
    };
    Some((category, app_name))
}

pub struct MacFocusSensor;

impl FocusSensor for MacFocusSensor {
    fn sample_category(
        &self,
        consent: SmartFocusConsent,
        browser_keyword_nudge: bool,
    ) -> Option<WorkCategory> {
        sample_foreground_app(consent, browser_keyword_nudge).map(|(c, _)| c)
    }
}

/// Maps macOS ANSI virtual keycodes (CGKeyCode) to left/right paws.
pub fn paw_for_macos_keycode(keycode: u32, fallback_flip: &AtomicBool) -> TapKind {
    match keycode {
        // Left-hand keys: A S D F H(4=H is right) G Z X C V B Q W E R T 1 2 3 4 5 ` Tab Esc Caps LShift LCtrl LOpt LCmd
        0..=3 | 5..=15 | 17..=23 | 50 | 48 | 53 | 55 | 56 | 57 | 58 | 59 => TapKind::LeftPaw,
        // Right-hand keys: Y U I O P H J K L N M 6 7 8 9 0 Return Backspace Arrows Punctuation
        4 | 16 | 24..=47 | 51 | 54 | 60..=62 | 115..=126 => TapKind::RightPaw,
        // Space (49) and neutral keys alternate
        _ => {
            if fallback_flip.fetch_xor(true, Ordering::Relaxed) {
                TapKind::LeftPaw
            } else {
                TapKind::RightPaw
            }
        }
    }
}

struct HookShared {
    clock: Instant,
    keys: AtomicU32,
    clicks: AtomicU32,
    scroll_ticks: AtomicU32,
    mouse_distance_px: AtomicU32,
    cursor_x: AtomicI32,
    cursor_y: AtomicI32,
    prev_x: AtomicI32,
    prev_y: AtomicI32,
    rclick_seq: AtomicU32,
    rclick_x: AtomicI32,
    rclick_y: AtomicI32,
    paw_flip: AtomicBool,
    last_tap_ms: AtomicU64,
    running: AtomicBool,
    tap_tx: SyncSender<TapKind>,
}

impl HookShared {
    fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    fn try_emit_tap(&self, kind: TapKind, now_ms: u64) {
        let prev = self.last_tap_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= TAP_THROTTLE_MS {
            self.last_tap_ms.store(now_ms, Ordering::Relaxed);
            let _ = self.tap_tx.try_send(kind);
        }
    }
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
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source_handled: bool) -> i32;
    fn CFRelease(cf: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
    static kCFRunLoopDefaultMode: *const c_void;
}

struct TapContext {
    shared: Arc<HookShared>,
    filter: KeyRepeatFilter,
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
    let ctx = unsafe { &mut *(user_info as *mut TapContext) };
    // kCGEventTapDisabledByTimeout (0xFFFFFFFE) or DisabledByUserInput (0xFFFFFFFF)
    if event_type == 0xFFFF_FFFE || event_type == 0xFFFF_FFFF {
        if !ctx.port.is_null() {
            unsafe { CGEventTapEnable(ctx.port, true) };
        }
        return event;
    }
    if event.is_null() {
        return event;
    }

    let now_ms = ctx.shared.now_ms();
    match event_type {
        // kCGEventKeyDown = 10
        10 => {
            let code =
                unsafe { CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_KEYCODE) }
                    as u32;
            if ctx.filter.on_key_down(code, now_ms) {
                ctx.shared.keys.fetch_add(1, Ordering::Relaxed);
                let tap = paw_for_macos_keycode(code, &ctx.shared.paw_flip);
                ctx.filter
                    .record_paw(code, matches!(tap, TapKind::RightPaw));
                ctx.shared.try_emit_tap(tap, now_ms);
            }
        }
        // kCGEventKeyUp = 11
        11 => {
            let code =
                unsafe { CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_KEYCODE) }
                    as u32;
            if let Some(up_kind) = ctx.filter.on_key_up(code, now_ms) {
                let _ = ctx.shared.tap_tx.try_send(up_kind);
            }
        }
        // kCGEventMouseMoved = 5, LeftMouseDragged = 6, RightMouseDragged = 7
        5 | 6 | 7 => {
            let pt = unsafe { CGEventGetLocation(event) };
            let (x, y) = (pt.x.round() as i32, pt.y.round() as i32);
            ctx.shared.cursor_x.store(x, Ordering::Relaxed);
            ctx.shared.cursor_y.store(y, Ordering::Relaxed);
            let px = ctx.shared.prev_x.swap(x, Ordering::Relaxed);
            let py = ctx.shared.prev_y.swap(y, Ordering::Relaxed);
            let step =
                (x.saturating_sub(px).unsigned_abs() + y.saturating_sub(py).unsigned_abs()).min(800);
            if step > 0 {
                ctx.shared
                    .mouse_distance_px
                    .fetch_add(step, Ordering::Relaxed);
            }
        }
        // kCGEventLeftMouseDown = 1
        1 => {
            ctx.shared.clicks.fetch_add(1, Ordering::Relaxed);
            ctx.shared.try_emit_tap(TapKind::MouseClick, now_ms);
        }
        // kCGEventRightMouseDown = 3
        3 => {
            let pt = unsafe { CGEventGetLocation(event) };
            ctx.shared.clicks.fetch_add(1, Ordering::Relaxed);
            ctx.shared
                .rclick_x
                .store(pt.x.round() as i32, Ordering::Relaxed);
            ctx.shared
                .rclick_y
                .store(pt.y.round() as i32, Ordering::Relaxed);
            ctx.shared.rclick_seq.fetch_add(1, Ordering::Release);
            ctx.shared.try_emit_tap(TapKind::MouseClick, now_ms);
        }
        // kCGEventScrollWheel = 22
        22 => {
            ctx.shared.scroll_ticks.fetch_add(1, Ordering::Relaxed);
            ctx.shared.try_emit_tap(TapKind::Scroll, now_ms);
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
    pub fn acknowledge(&self) {}

    pub fn start(tap_tx: SyncSender<TapKind>) -> Self {
        let (ix, iy) = current_cursor();
        let shared = Arc::new(HookShared {
            clock: Instant::now(),
            keys: AtomicU32::new(0),
            clicks: AtomicU32::new(0),
            scroll_ticks: AtomicU32::new(0),
            mouse_distance_px: AtomicU32::new(0),
            cursor_x: AtomicI32::new(ix),
            cursor_y: AtomicI32::new(iy),
            prev_x: AtomicI32::new(ix),
            prev_y: AtomicI32::new(iy),
            rclick_seq: AtomicU32::new(0),
            rclick_x: AtomicI32::new(0),
            rclick_y: AtomicI32::new(0),
            paw_flip: AtomicBool::new(true),
            last_tap_ms: AtomicU64::new(0),
            running: AtomicBool::new(true),
            tap_tx,
        });

        let bg = shared.clone();
        let handle = thread::Builder::new()
            .name("macos-bongo-input-hook".to_string())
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
                    filter: KeyRepeatFilter::new(),
                    port: std::ptr::null_mut(),
                });

                let ctx_ptr = (&mut *ctx as *mut TapContext).cast::<c_void>();
                // kCGSessionEventTap = 1, kCGHeadInsertEventTap = 0, kCGEventTapOptionListenOnly = 1
                let port = unsafe { CGEventTapCreate(1, 0, 1, mask, event_tap_callback, ctx_ptr) };

                if !port.is_null() {
                    ctx.port = port;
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
                        let (x, y) = current_cursor();
                        bg.cursor_x.store(x, Ordering::Relaxed);
                        bg.cursor_y.store(y, Ordering::Relaxed);
                        let px = bg.prev_x.swap(x, Ordering::Relaxed);
                        let py = bg.prev_y.swap(y, Ordering::Relaxed);
                        let step = (x.saturating_sub(px).unsigned_abs()
                            + y.saturating_sub(py).unsigned_abs())
                        .min(800);
                        if step > 0 {
                            bg.mouse_distance_px.fetch_add(step, Ordering::Relaxed);
                        }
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

    pub fn last_right_click(&self) -> (u32, i32, i32) {
        let seq = self.shared.rclick_seq.load(Ordering::Acquire);
        (
            seq,
            self.shared.rclick_x.load(Ordering::Relaxed),
            self.shared.rclick_y.load(Ordering::Relaxed),
        )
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

impl InputSensor for MacInputHook {
    fn drain_delta(&self) -> InputDelta {
        InputDelta {
            keys: self.shared.keys.swap(0, Ordering::Relaxed),
            clicks: self.shared.clicks.swap(0, Ordering::Relaxed),
            scroll_ticks: self.shared.scroll_ticks.swap(0, Ordering::Relaxed),
            mouse_distance_px: self.shared.mouse_distance_px.swap(0, Ordering::Relaxed),
        }
    }

    fn cursor_pos(&self) -> (i32, i32) {
        (
            self.shared.cursor_x.load(Ordering::Relaxed),
            self.shared.cursor_y.load(Ordering::Relaxed),
        )
    }
}
