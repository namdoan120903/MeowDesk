use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::domain::types::InputDelta;
pub use crate::platform::input_filter::KeyRepeatFilter;
use crate::platform::{InputSensor, TapKind};

const TAP_THROTTLE_MS: u64 = 33; // max ~30 Hz IPC tap stream

struct HookShared {
    ui_thread: u32,
    waiting: AtomicBool,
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
    tap_tx: SyncSender<TapKind>,
}

impl HookShared {
    // Coalesce input while the window thread is already awake.
    fn notify_ui(&self) {
        if !self.waiting.swap(true, Ordering::AcqRel)
            && unsafe { PostThreadMessageW(self.ui_thread, 0, 0, 0) } == 0
        {
            self.waiting.store(false, Ordering::Release)
        }
    }

    fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    fn try_emit_tap(&self, kind: TapKind, now_ms: u64) {
        let prev = self.last_tap_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= TAP_THROTTLE_MS {
            self.last_tap_ms.store(now_ms, Ordering::Relaxed);
            let _ = self.tap_tx.try_send(kind);
            self.notify_ui();
        }
    }
}

static HOOK_SHARED: OnceLock<Arc<HookShared>> = OnceLock::new();

thread_local! {
    static LOCAL_REPEAT_FILTER: Cell<KeyRepeatFilter> = const { Cell::new(KeyRepeatFilter::new()) };
}

/// Maps physical keyboard zones so pressing a left-hand key taps only the left paw
/// and pressing a right-hand key taps only the right paw.
pub fn paw_for_vk(vk_code: u32, fallback_flip: &AtomicBool) -> TapKind {
    match vk_code {
        // Left-hand alpha, numbers, modifiers, and function keys
        0x51 | 0x57 | 0x45 | 0x52 | 0x54 // Q W E R T
        | 0x41 | 0x53 | 0x44 | 0x46 | 0x47 // A S D F G
        | 0x5A | 0x58 | 0x43 | 0x56 | 0x42 // Z X C V B
        | 0x31..=0x35 // 1 2 3 4 5
        | 0xC0 // ` ~
        | 0x09 | 0x14 | 0x1B // Tab, CapsLock, Esc
        | 0xA0 | 0xA2 | 0xA4 | 0x5B // LShift, LCtrl, LAlt, LWin
        | 0x70..=0x75 // F1..F6
        => TapKind::LeftPaw,

        // Right-hand alpha, numbers, navigation, editing, and numpad
        0x59 | 0x55 | 0x49 | 0x4F | 0x50 // Y U I O P
        | 0x48 | 0x4A | 0x4B | 0x4C // H J K L
        | 0x4E | 0x4D // N M
        | 0x36..=0x39 | 0x30 // 6 7 8 9 0
        | 0x08 | 0x0D | 0x2E // Backspace, Enter, Delete
        | 0x21..=0x28 // PgUp, PgDn, End, Home, Arrows
        | 0x60..=0x6F // Numpad
        | 0xA1 | 0xA3 | 0xA5 | 0x5C // RShift, RCtrl, RAlt, RWin
        | 0x76..=0x7B // F7..F12
        | 0xBA..=0xBF | 0xDB..=0xDF // Punctuation
        => TapKind::RightPaw,

        // Space and other neutral keys alternate cleanly
        _ => {
            let left = fallback_flip.fetch_xor(true, Ordering::Relaxed);
            if left {
                TapKind::LeftPaw
            } else {
                TapKind::RightPaw
            }
        }
    }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        if let Some(shared) = HOOK_SHARED.get() {
            let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let now_ms = shared.now_ms();
            let msg = wparam as u32;
            match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let is_fresh = LOCAL_REPEAT_FILTER.with(|cell| {
                        let mut f = cell.get();
                        let fresh = f.on_key_down(kb.vkCode, now_ms);
                        cell.set(f);
                        fresh
                    });
                    if is_fresh {
                        shared.keys.fetch_add(1, Ordering::Relaxed);
                        let tap = paw_for_vk(kb.vkCode, &shared.paw_flip);
                        let is_right = matches!(tap, TapKind::RightPaw);
                        LOCAL_REPEAT_FILTER.with(|cell| {
                            let mut f = cell.get();
                            f.record_paw(kb.vkCode, is_right);
                            cell.set(f);
                        });
                        shared.try_emit_tap(tap, now_ms);
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => {
                    let release_tap = LOCAL_REPEAT_FILTER.with(|cell| {
                        let mut f = cell.get();
                        let released = f.on_key_up(kb.vkCode, now_ms);
                        cell.set(f);
                        released
                    });
                    if let Some(up_kind) = release_tap {
                        // Never throttle key-up releases so held paws always lift cleanly.
                        let _ = shared.tap_tx.try_send(up_kind);
                        shared.notify_ui();
                    }
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(core::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        if let Some(shared) = HOOK_SHARED.get() {
            let ms = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            let x = ms.pt.x;
            let y = ms.pt.y;
            shared.cursor_x.store(x, Ordering::Relaxed);
            shared.cursor_y.store(y, Ordering::Relaxed);

            shared.notify_ui();
            let msg = wparam as u32;
            match msg {
                WM_MOUSEMOVE => {
                    let px = shared.prev_x.swap(x, Ordering::Relaxed);
                    let py = shared.prev_y.swap(y, Ordering::Relaxed);
                    let step = (x.saturating_sub(px).unsigned_abs()
                        + y.saturating_sub(py).unsigned_abs())
                    .min(800);
                    if step > 0 {
                        shared.mouse_distance_px.fetch_add(step, Ordering::Relaxed);
                    }
                }
                WM_LBUTTONDOWN => {
                    shared.clicks.fetch_add(1, Ordering::Relaxed);
                    shared.try_emit_tap(TapKind::MouseClick, shared.now_ms());
                }
                WM_RBUTTONDOWN => {
                    shared.clicks.fetch_add(1, Ordering::Relaxed);
                    shared.rclick_x.store(x, Ordering::Relaxed);
                    shared.rclick_y.store(y, Ordering::Relaxed);
                    shared.rclick_seq.fetch_add(1, Ordering::Release);
                    shared.try_emit_tap(TapKind::MouseClick, shared.now_ms());
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    shared.scroll_ticks.fetch_add(1, Ordering::Relaxed);
                    shared.try_emit_tap(TapKind::Scroll, shared.now_ms());
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(core::ptr::null_mut(), code, wparam, lparam) }
}

pub struct Win32InputHook {
    shared: Arc<HookShared>,
    hook_thread_id: Arc<AtomicU32>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl Win32InputHook {
    pub fn acknowledge(&self) {
        self.shared.waiting.store(false, Ordering::Release);
    }
    pub fn start(tap_tx: SyncSender<TapKind>) -> Self {
        let mut init_pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut init_pt);
        }

        let shared = HOOK_SHARED
            .get_or_init(|| {
                Arc::new(HookShared {
                    clock: Instant::now(),
                    keys: AtomicU32::new(0),
                    clicks: AtomicU32::new(0),
                    scroll_ticks: AtomicU32::new(0),
                    mouse_distance_px: AtomicU32::new(0),
                    ui_thread: unsafe { GetCurrentThreadId() },
                    waiting: AtomicBool::new(false),
                    cursor_x: AtomicI32::new(init_pt.x),
                    cursor_y: AtomicI32::new(init_pt.y),
                    prev_x: AtomicI32::new(init_pt.x),
                    prev_y: AtomicI32::new(init_pt.y),
                    rclick_seq: AtomicU32::new(0),
                    rclick_x: AtomicI32::new(0),
                    rclick_y: AtomicI32::new(0),
                    paw_flip: AtomicBool::new(true),
                    last_tap_ms: AtomicU64::new(0),
                    tap_tx,
                })
            })
            .clone();

        let hook_thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = hook_thread_id.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<u32>(1);

        let handle = thread::Builder::new()
            .name("win32-bongo-input-hook".to_string())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                tid_clone.store(tid, Ordering::Release);
                let _ = ready_tx.send(tid);

                let kb_hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(keyboard_hook_proc),
                    core::ptr::null_mut(),
                    0,
                );
                let ms_hook =
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), core::ptr::null_mut(), 0);

                let mut msg: MSG = core::mem::zeroed();
                while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !kb_hook.is_null() {
                    UnhookWindowsHookEx(kb_hook);
                }
                if !ms_hook.is_null() {
                    UnhookWindowsHookEx(ms_hook);
                }
            })
            .expect("failed to spawn Win32 low-level input hook thread");

        let _ = ready_rx.recv_timeout(std::time::Duration::from_millis(500));

        Self {
            shared,
            hook_thread_id,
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
        let tid = self.hook_thread_id.swap(0, Ordering::AcqRel);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(h) = guard.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for Win32InputHook {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl InputSensor for Win32InputHook {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_key_hold_repeats_and_auto_clears_after_2s_swallowed_keyup() {
        let mut filter = KeyRepeatFilter::new();
        assert!(filter.on_key_down(0x41, 100));
        assert!(!filter.on_key_down(0x41, 130));
        assert!(!filter.on_key_down(0x41, 160));
        assert!(filter.on_key_down(0x42, 175));

        filter.on_key_up(0x41, 200);
        assert!(filter.on_key_down(0x41, 220));

        assert!(
            filter.on_key_down(0x41, 2_500),
            "2s idle silence must clear stale key-down bit after swallowed WM_KEYUP"
        );
    }

    #[test]
    fn maps_left_and_right_keyboard_keys_to_single_matching_paw() {
        let flip = AtomicBool::new(true);
        assert_eq!(paw_for_vk(0x41, &flip), TapKind::LeftPaw); // A
        assert_eq!(paw_for_vk(0x57, &flip), TapKind::LeftPaw); // W
        assert_eq!(paw_for_vk(0x0D, &flip), TapKind::RightPaw); // Enter
        assert_eq!(paw_for_vk(0x4C, &flip), TapKind::RightPaw); // L
        assert_eq!(paw_for_vk(0x20, &flip), TapKind::LeftPaw);
        assert_eq!(paw_for_vk(0x20, &flip), TapKind::RightPaw);
    }
}
