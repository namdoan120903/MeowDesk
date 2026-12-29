use std::ffi::CString;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gtk::gdk::prelude::MonitorExt;
use x11::xlib;

use crate::domain::types::{InputDelta, SmartFocusConsent, WorkCategory};
use crate::platform::focus_rules::{classify_process_and_title, friendly_app_name, is_browser_app};
use crate::platform::input_filter::KeyRepeatFilter;
use crate::platform::{FocusSensor, InputSensor, Rect, TapKind};

const TAP_THROTTLE_MS: u64 = 33;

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
    // Fallback to X11 root screen dimensions.
    unsafe {
        let dpy = xlib::XOpenDisplay(ptr::null());
        if dpy.is_null() {
            return None;
        }
        let screen = xlib::XDefaultScreen(dpy);
        let w = xlib::XDisplayWidth(dpy, screen);
        let h = xlib::XDisplayHeight(dpy, screen);
        xlib::XCloseDisplay(dpy);
        if w > 0 && h > 0 {
            Some(Rect::new(0, 0, w, h))
        } else {
            None
        }
    }
}

pub fn set_auto_start(enabled: bool) {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    let Some(config_dir) = base else {
        return;
    };
    let dir = config_dir.join("autostart");
    let desktop = dir.join("meodesk.desktop");
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=MeowDesk\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            exe.to_string_lossy()
        );
        let _ = std::fs::write(&desktop, content);
    } else {
        let _ = std::fs::remove_file(&desktop);
    }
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

pub fn sample_foreground_app(
    consent: SmartFocusConsent,
    browser_keyword_nudge: bool,
) -> Option<(WorkCategory, Option<String>)> {
    if consent != SmartFocusConsent::Granted {
        return None;
    }
    unsafe {
        let dpy = xlib::XOpenDisplay(ptr::null());
        if dpy.is_null() {
            return Some((WorkCategory::Neutral, None));
        }
        let root = xlib::XDefaultRootWindow(dpy);
        let active_win = x11_window_property(dpy, root, "_NET_ACTIVE_WINDOW", xlib::XA_WINDOW)
            .and_then(|(bytes, fmt)| {
                if fmt == 32 && bytes.len() >= std::mem::size_of::<std::ffi::c_long>() {
                    let raw = std::ffi::c_long::from_ne_bytes(
                        bytes[..std::mem::size_of::<std::ffi::c_long>()]
                            .try_into()
                            .ok()?,
                    );
                    Some(raw as xlib::Window)
                } else {
                    None
                }
            })
            .unwrap_or(0);

        if active_win == 0 {
            xlib::XCloseDisplay(dpy);
            return Some((WorkCategory::Neutral, None));
        }

        let pid = x11_window_property(dpy, active_win, "_NET_WM_PID", xlib::XA_CARDINAL)
            .and_then(|(bytes, fmt)| {
                if fmt == 32 && bytes.len() >= std::mem::size_of::<std::ffi::c_long>() {
                    let raw = std::ffi::c_long::from_ne_bytes(
                        bytes[..std::mem::size_of::<std::ffi::c_long>()]
                            .try_into()
                            .ok()?,
                    );
                    Some(raw as u32)
                } else {
                    None
                }
            })
            .unwrap_or(0);

        let comm = if pid > 0 {
            std::fs::read_to_string(format!("/proc/{pid}/comm"))
                .ok()
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let app_name = friendly_app_name(&comm);
        let title_opt = if is_browser_app(&comm) && browser_keyword_nudge {
            x11_window_property(dpy, active_win, "_NET_WM_NAME", xlib::AnyPropertyType as u64)
                .or_else(|| {
                    x11_window_property(dpy, active_win, "WM_NAME", xlib::AnyPropertyType as u64)
                })
                .map(|(bytes, _)| String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_string())
        } else {
            None
        };

        xlib::XCloseDisplay(dpy);
        Some((
            classify_process_and_title(&comm, title_opt.as_deref(), browser_keyword_nudge),
            app_name,
        ))
    }
}

pub struct LinuxFocusSensor;

impl FocusSensor for LinuxFocusSensor {
    fn sample_category(
        &self,
        consent: SmartFocusConsent,
        browser_keyword_nudge: bool,
    ) -> Option<WorkCategory> {
        sample_foreground_app(consent, browser_keyword_nudge).map(|(c, _)| c)
    }
}

/// Maps X11 hardware keycodes (evdev + 8) to left/right paws.
pub fn paw_for_x11_keycode(keycode: u32, fallback_flip: &AtomicBool) -> TapKind {
    let evdev = keycode.saturating_sub(8);
    match evdev {
        // Esc, 1..=5, Tab, Q..=T, LCtrl, A..=G, Grave, LShift, Z..=B, LAlt, Caps, F1..=F6, LSuper
        1 | 2..=6 | 15..=20 | 29..=34 | 41..=42 | 44..=48 | 56 | 58..=64 | 125 => TapKind::LeftPaw,
        // 6..=0, Backspace, Y..=P, Enter, H..=L, N..=M, RShift, RAlt, F7..=F12, Nav/Arrows/Numpad
        7..=14 | 21..=28 | 35..=40 | 43 | 49..=55 | 65..=111 | 126 => TapKind::RightPaw,
        // Space (57) and neutral keys alternate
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

pub struct LinuxInputHook {
    shared: Arc<HookShared>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl LinuxInputHook {
    pub fn acknowledge(&self) {}

    pub fn start(tap_tx: SyncSender<TapKind>) -> Self {
        let shared = Arc::new(HookShared {
            clock: Instant::now(),
            keys: AtomicU32::new(0),
            clicks: AtomicU32::new(0),
            scroll_ticks: AtomicU32::new(0),
            mouse_distance_px: AtomicU32::new(0),
            cursor_x: AtomicI32::new(0),
            cursor_y: AtomicI32::new(0),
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
            .name("linux-bongo-input-hook".to_string())
            .spawn(move || unsafe {
                let dpy = xlib::XOpenDisplay(ptr::null());
                if dpy.is_null() {
                    eprintln!("MeowDesk: X11 display unavailable; global input reactions disabled.");
                    return;
                }
                let root = xlib::XDefaultRootWindow(dpy);
                let mut prev_keys = [0i8; 32];
                xlib::XQueryKeymap(dpy, prev_keys.as_mut_ptr());
                let mut prev_mask: u32 = 0;
                let mut prev_x: i32 = 0;
                let mut prev_y: i32 = 0;
                let mut first_ptr = true;
                let mut filter = KeyRepeatFilter::new();

                while bg.running.load(Ordering::Relaxed) {
                    let now_ms = bg.now_ms();

                    // Poll keyboard state diff via XQueryKeymap (no elevated permissions needed).
                    let mut cur_keys = [0i8; 32];
                    xlib::XQueryKeymap(dpy, cur_keys.as_mut_ptr());
                    for byte_idx in 0..32 {
                        let diff = (cur_keys[byte_idx] ^ prev_keys[byte_idx]) as u8;
                        if diff == 0 {
                            continue;
                        }
                        for bit in 0..8 {
                            if (diff & (1 << bit)) != 0 {
                                let code = (byte_idx * 8 + bit) as u32;
                                let down = ((cur_keys[byte_idx] as u8) & (1 << bit)) != 0;
                                if down {
                                    if filter.on_key_down(code, now_ms) {
                                        bg.keys.fetch_add(1, Ordering::Relaxed);
                                        let tap = paw_for_x11_keycode(code, &bg.paw_flip);
                                        filter.record_paw(code, matches!(tap, TapKind::RightPaw));
                                        bg.try_emit_tap(tap, now_ms);
                                    }
                                } else if let Some(up_kind) = filter.on_key_up(code, now_ms) {
                                    let _ = bg.tap_tx.try_send(up_kind);
                                }
                            }
                        }
                    }
                    prev_keys = cur_keys;

                    // Poll pointer position & mouse buttons via XQueryPointer.
                    let mut rwin: xlib::Window = 0;
                    let mut cwin: xlib::Window = 0;
                    let mut rx: i32 = 0;
                    let mut ry: i32 = 0;
                    let mut wx: i32 = 0;
                    let mut wy: i32 = 0;
                    let mut mask: u32 = 0;
                    if xlib::XQueryPointer(
                        dpy, root, &mut rwin, &mut cwin, &mut rx, &mut ry, &mut wx, &mut wy,
                        &mut mask,
                    ) != 0
                    {
                        bg.cursor_x.store(rx, Ordering::Relaxed);
                        bg.cursor_y.store(ry, Ordering::Relaxed);
                        if !first_ptr {
                            let step = (rx.saturating_sub(prev_x).unsigned_abs()
                                + ry.saturating_sub(prev_y).unsigned_abs())
                            .min(800);
                            if step > 0 {
                                bg.mouse_distance_px.fetch_add(step, Ordering::Relaxed);
                            }
                            let pressed = mask & !prev_mask;
                            if (pressed & xlib::Button1Mask) != 0 {
                                bg.clicks.fetch_add(1, Ordering::Relaxed);
                                bg.try_emit_tap(TapKind::MouseClick, now_ms);
                            }
                            if (pressed & xlib::Button3Mask) != 0 {
                                bg.clicks.fetch_add(1, Ordering::Relaxed);
                                bg.rclick_x.store(rx, Ordering::Relaxed);
                                bg.rclick_y.store(ry, Ordering::Relaxed);
                                bg.rclick_seq.fetch_add(1, Ordering::Release);
                                bg.try_emit_tap(TapKind::MouseClick, now_ms);
                            }
                            if (pressed & (xlib::Button4Mask | xlib::Button5Mask)) != 0 {
                                bg.scroll_ticks.fetch_add(1, Ordering::Relaxed);
                                bg.try_emit_tap(TapKind::Scroll, now_ms);
                            }
                        }
                        first_ptr = false;
                        prev_x = rx;
                        prev_y = ry;
                        prev_mask = mask;
                    }

                    thread::sleep(Duration::from_millis(16));
                }

                xlib::XCloseDisplay(dpy);
            })
            .expect("failed to spawn Linux X11 input hook thread");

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

impl Drop for LinuxInputHook {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl InputSensor for LinuxInputHook {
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
