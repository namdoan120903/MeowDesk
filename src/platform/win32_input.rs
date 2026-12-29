use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::{
    mem::{size_of, size_of_val, zeroed},
    ptr::{null, null_mut},
};

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::{
    GetRawInputBuffer,
    KeyboardAndMouse::{GetAsyncKeyState, VK_BACK, VK_CONTROL, VK_LBUTTON, VK_PACKET, VK_RBUTTON},
    RegisterRawInputDevices,
    XboxController::{
        XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE,
        XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE, XINPUT_GAMEPAD_TRIGGER_THRESHOLD, XINPUT_GAMEPAD_X,
        XINPUT_GAMEPAD_Y, XINPUT_STATE, XUSER_MAX_COUNT,
    },
    RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, MsgWaitForMultipleObjectsEx, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HWND_MESSAGE, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, PM_REMOVE, QS_POSTMESSAGE, QS_RAWINPUT, QS_SENDMESSAGE,
    RI_MOUSE_HWHEEL, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_WHEEL,
    SM_SWAPBUTTON, WH_KEYBOARD_LL, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

use super::input::{KeyTracker, Paw, SharedInput};
use super::{GamepadState, TapKind};
use crate::domain::types::InputDelta;

struct HookShared {
    input: SharedInput,
    ui_thread: u32,
    waiting: AtomicBool,
    stop: AtomicBool,
}

impl HookShared {
    // Coalesce input while the window thread is already awake.
    fn notify_ui(&self) {
        if !self.waiting.swap(true, Ordering::AcqRel)
            // SAFETY: no preconditions. It fails when the thread is gone.
            && unsafe { PostThreadMessageW(self.ui_thread, 0, 0, 0) } == 0
        {
            self.waiting.store(false, Ordering::Release);
        }
    }

    /// The real cursor position, or the last known one while the desktop is locked.
    fn cursor(&self) -> (i32, i32) {
        if let Some(at) = cursor_now() {
            self.input.set_cursor(at);
        }
        self.input.cursor()
    }

    /// Adds the distance since the last batch and wakes the window thread.
    fn mouse_moved(&self) {
        if self.input.moved_to(self.cursor()) {
            self.notify_ui();
        }
    }

    fn mouse_buttons(&self, flags: u32) {
        // Raw input names the physical buttons, so apply the left-handed setting here.
        let (mut left, mut right) = (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN);
        // SAFETY: no preconditions.
        if flags & (left | right) != 0 && unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
            std::mem::swap(&mut left, &mut right);
        }
        let mut is_new = false;
        if flags & left != 0 {
            is_new |= self.input.clicked();
        }
        if flags & right != 0 {
            self.input.right_clicked(self.cursor());
            is_new = true;
        }
        if flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0 {
            is_new |= self.input.scrolled();
        }
        if is_new {
            self.notify_ui();
        }
    }
}

fn cursor_now() -> Option<(i32, i32)> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: `at` is a live local.
    (unsafe { GetCursorPos(&mut at) } != 0).then_some((at.x, at.y))
}

static HOOK_SHARED: OnceLock<Arc<HookShared>> = OnceLock::new();

thread_local! {
    static KEYS: RefCell<KeyTracker> = const { RefCell::new(KeyTracker::new()) };
    static SEEN: RefCell<SeenKeys> = const { RefCell::new(SeenKeys([false; 256])) };
}

/// The paw nearest to a key, or `None` for keys in the middle.
fn paw_for_key(virtual_key: u32) -> Option<Paw> {
    match virtual_key {
        0x51 | 0x57 | 0x45 | 0x52 | 0x54 // Q W E R T
        | 0x41 | 0x53 | 0x44 | 0x46 | 0x47 // A S D F G
        | 0x5A | 0x58 | 0x43 | 0x56 | 0x42 // Z X C V B
        | 0x31..=0x35 // 1 2 3 4 5
        | 0xC0 // ` ~
        | 0x09 | 0x14 | 0x1B // Tab, CapsLock, Esc
        | 0xA0 | 0xA2 | 0xA4 | 0x5B // LShift, LCtrl, LAlt, LWin
        | 0x70..=0x75 // F1..F6
        => Some(Paw::Left),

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
        => Some(Paw::Right),

        _ => None,
    }
}

/// Whether an input method such as UniKey sent this key to put a letter with accents in place of
/// the typed ones. Other keys from programs count, because remote desktops send them too. Text
/// that a remote keyboard sends as whole letters looks the same as this, and is not counted.
fn is_correction(key: &KBDLLHOOKSTRUCT) -> bool {
    key.flags & LLKHF_INJECTED != 0 && [VK_BACK, VK_PACKET].map(u32::from).contains(&key.vkCode)
}

/// The keys whose press reached this app.
struct SeenKeys([bool; 256]);

impl SeenKeys {
    /// Returns true when a key goes up that never came down. An input method that gets the keys
    /// first keeps the press of an accent key to itself, but the user did type it.
    fn missed_press(&mut self, key: &KBDLLHOOKSTRUCT, is_down: bool) -> bool {
        // Programs may lift a key that the user still holds, so only the real release counts.
        if !is_down && key.flags & LLKHF_INJECTED != 0 {
            return false;
        }
        let seen = std::mem::replace(&mut self.0[(key.vkCode & 0xFF) as usize], is_down);
        !is_down && !seen
    }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        // SAFETY: Windows passes a valid key event when the code is not negative.
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if let Some(shared) = HOOK_SHARED.get().filter(|_| !is_correction(event)) {
            let key = event.vkCode;
            let now = shared.input.now_ms();
            let press = || {
                let press = |keys: &mut KeyTracker| keys.press(key, paw_for_key(key), now);
                if let Some(tap) = KEYS.with_borrow_mut(press) {
                    shared.input.key_pressed(tap);
                    shared.notify_ui();
                }
            };
            match wparam as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    SEEN.with_borrow_mut(|seen| seen.missed_press(event, true));
                    press();
                }
                WM_KEYUP | WM_SYSKEYUP => {
                    if SEEN.with_borrow_mut(|seen| seen.missed_press(event, false)) {
                        press();
                    }
                    if let Some(lift) = KEYS.with_borrow_mut(|keys| keys.release(key, now)) {
                        shared.input.key_released(lift);
                        shared.notify_ui();
                    }
                }
                _ => {}
            }
        }
    }
    // SAFETY: these are the arguments that Windows gave to this hook.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// How long mouse events may gather before they are read together.
const MOUSE_BATCH: Duration = Duration::from_millis(8);

/// A quit message can arrive just before the wait and go unnoticed, so look again after this.
const QUIT_CHECK_MS: u32 = 1000;

/// Reads mouse input in batches. A low-level mouse hook would make Windows wait for this app
/// on every single move, which is up to 8000 times a second with a gaming mouse.
///
/// # Safety
/// The calling thread must not use other windows, because all their messages are handled here.
unsafe fn run_mouse_thread(shared: &HookShared) {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        null(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        null_mut(),
        null_mut(),
        null(),
    );
    if h.is_null() {
        return;
    }
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1, // Generic desktop controls
        usUsage: 2,     // Mouse
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: h,
    };
    if RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
        DestroyWindow(h);
        return;
    }
    // Holds u64 so every entry has the alignment that Windows requires.
    let mut buffer = [0_u64; 1024];
    loop {
        // Wait for new input only. With MWMO_INPUTAVAILABLE this returned at once, again and
        // again, before the first mouse move, which kept a whole CPU core busy.
        let wake = QS_RAWINPUT | QS_POSTMESSAGE | QS_SENDMESSAGE;
        MsgWaitForMultipleObjectsEx(0, null(), QUIT_CHECK_MS, wake, 0);
        // Leave WM_INPUT in the queue, because removing it would drop its data.
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, WM_INPUT - 1, PM_REMOVE) != 0
            || PeekMessageW(&mut msg, null_mut(), WM_INPUT + 1, u32::MAX, PM_REMOVE) != 0
        {
            if msg.message == WM_QUIT {
                DestroyWindow(h);
                return;
            }
            DispatchMessageW(&msg);
        }
        loop {
            let mut size = size_of_val(&buffer) as u32;
            let count = GetRawInputBuffer(
                buffer.as_mut_ptr().cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if count == 0 || count == u32::MAX {
                break;
            }
            // Windows wrote `count` entries, each of the size given in its header.
            let mut entry = buffer.as_ptr().cast::<u8>();
            let end = entry.add(size_of_val(&buffer));
            for _ in 0..count {
                let remaining = end.offset_from(entry) as usize;
                if remaining < size_of::<RAWINPUTHEADER>() {
                    break;
                }
                let raw = entry.cast::<RAWINPUT>();
                let head = &(*raw).header;
                // The next entry starts at the following pointer-sized boundary.
                let Some(step) =
                    (head.dwSize as usize).checked_next_multiple_of(size_of::<usize>())
                else {
                    break;
                };
                if step < size_of::<RAWINPUTHEADER>() || remaining < step {
                    break;
                }
                if head.dwType == RIM_TYPEMOUSE && (head.dwSize as usize) >= size_of::<RAWINPUT>() {
                    let state = (*raw).data.mouse.Anonymous.Anonymous;
                    shared.mouse_buttons(state.usButtonFlags as u32);
                }
                entry = entry.add(step);
            }
        }
        shared.mouse_moved();
        thread::sleep(MOUSE_BATCH);
    }
}

/// Polling intervals for XInput controllers: fast when active, gentle when idle, sleepy when unplugged.
const GAMEPAD_ACTIVE_POLL: Duration = Duration::from_millis(8);
const GAMEPAD_IDLE_POLL: Duration = Duration::from_millis(16);
const GAMEPAD_SCAN_STEP: Duration = Duration::from_millis(50);
/// How many `GAMEPAD_SCAN_STEP` slices to wait between hot-plug checks when no gamepad is connected.
const GAMEPAD_SCAN_SLICES: u32 = 10;

/// How often to rescan all 4 XInput slots for another active controller when one is already
/// connected, avoiding expensive disconnected-slot queries on every 8-16ms poll.
const GAMEPAD_RESCAN_MS: u64 = 500;

/// Normalizes a raw XInput thumbstick `(x, y)` into `[-1.0, 1.0]` with a circular radial deadzone.
/// Negates `y` so `+y` points down, matching screen and art coordinates.
fn normalize_stick(raw_x: i16, raw_y: i16, deadzone: f32) -> [f32; 2] {
    let x = f32::from(raw_x);
    let y = -f32::from(raw_y);
    let mag = (x * x + y * y).sqrt();
    if mag <= deadzone {
        return [0., 0.];
    }
    let norm = ((mag - deadzone) / (32_767. - deadzone)).min(1.);
    [x / mag * norm, y / mag * norm]
}

fn face_buttons(w_buttons: u16) -> u8 {
    let mut mask = 0u8;
    if w_buttons & XINPUT_GAMEPAD_A != 0 {
        mask |= 1 << 0;
    }
    if w_buttons & XINPUT_GAMEPAD_B != 0 {
        mask |= 1 << 1;
    }
    if w_buttons & XINPUT_GAMEPAD_X != 0 {
        mask |= 1 << 2;
    }
    if w_buttons & XINPUT_GAMEPAD_Y != 0 {
        mask |= 1 << 3;
    }
    mask
}

fn is_gamepad_busy(gp: &windows_sys::Win32::UI::Input::XboxController::XINPUT_GAMEPAD) -> bool {
    let left_dz = XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE as f32;
    let right_dz = XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE as f32;
    let trig_dz = XINPUT_GAMEPAD_TRIGGER_THRESHOLD as u8;
    gp.wButtons != 0
        || normalize_stick(gp.sThumbLX, gp.sThumbLY, left_dz) != [0., 0.]
        || normalize_stick(gp.sThumbRX, gp.sThumbRY, right_dz) != [0., 0.]
        || gp.bLeftTrigger > trig_dz
        || gp.bRightTrigger > trig_dz
}

/// Polls connected XInput (Xbox) controllers on a lightweight background thread.
fn run_gamepad_thread(shared: &HookShared) {
    let left_dz = XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE as f32;

    let mut active_slot: Option<u32> = None;
    let mut prev_connected = false;
    let mut prev_buttons = 0u8;
    let mut prev_w_buttons = 0u16;
    let mut prev_stick = [0i16; 2];
    let mut prev_active = false;
    let mut last_activity_ms = 0u64;
    let mut last_scan_ms = 0u64;

    while !shared.stop.load(Ordering::Acquire) {
        let now = shared.input.now_ms();
        let mut chosen: Option<(u32, XINPUT_STATE)> = None;

        // Fast path: poll only the known connected slot to avoid expensive HID probes on empty slots.
        if let Some(slot) = active_slot {
            // SAFETY: `XINPUT_STATE` is a plain C struct where all-zero is valid.
            let mut state: XINPUT_STATE = unsafe { zeroed() };
            // SAFETY: `state` is a valid aligned `XINPUT_STATE` local.
            if unsafe { XInputGetState(slot, &mut state) } == ERROR_SUCCESS {
                chosen = Some((slot, state));
            } else {
                active_slot = None;
            }
        }

        // Rescan all 4 slots when no controller is active, or periodically (~500ms) while idle
        // so a player picking up a controller on another slot is picked up cleanly.
        let need_scan = chosen.is_none()
            || (!chosen
                .as_ref()
                .is_some_and(|(_, s)| is_gamepad_busy(&s.Gamepad))
                && now.saturating_sub(last_scan_ms) >= GAMEPAD_RESCAN_MS);
        if need_scan {
            last_scan_ms = now;
            let mut first_connected = chosen;
            for slot in 0..XUSER_MAX_COUNT {
                if chosen.as_ref().is_some_and(|(s, _)| *s == slot) {
                    continue;
                }
                // SAFETY: `XINPUT_STATE` is a plain C struct where all-zero is valid.
                let mut state: XINPUT_STATE = unsafe { zeroed() };
                // SAFETY: `state` is a valid aligned `XINPUT_STATE` local.
                if unsafe { XInputGetState(slot, &mut state) } != ERROR_SUCCESS {
                    continue;
                }
                if first_connected.is_none() {
                    first_connected = Some((slot, state));
                }
                if is_gamepad_busy(&state.Gamepad) {
                    chosen = Some((slot, state));
                    break;
                }
            }
            chosen = chosen.or(first_connected);
        }

        if let Some((slot, state)) = chosen {
            if active_slot != Some(slot) {
                active_slot = Some(slot);
                prev_w_buttons = 0;
            }
            let gp = state.Gamepad;
            let stick = normalize_stick(gp.sThumbLX, gp.sThumbLY, left_dz);
            let buttons = face_buttons(gp.wButtons);
            let active = is_gamepad_busy(&gp);
            let q_stick = [
                (stick[0] * 10_000.).round() as i16,
                (stick[1] * 10_000.).round() as i16,
            ];
            let newly_pressed = buttons & !prev_buttons;
            let any_new_btn = (gp.wButtons & !prev_w_buttons).count_ones();
            prev_w_buttons = gp.wButtons;
            let stick_moved = q_stick != prev_stick;
            let changed = !prev_connected
                || buttons != prev_buttons
                || stick_moved
                || active != prev_active
                || any_new_btn > 0;
            if active || changed {
                last_activity_ms = now;
            }
            if changed {
                shared
                    .input
                    .set_gamepad(stick, buttons, newly_pressed, active, true, any_new_btn);
                shared.notify_ui();
                prev_connected = true;
                prev_buttons = buttons;
                prev_stick = q_stick;
                prev_active = active;
            }
            let sleep_for = if active || now.saturating_sub(last_activity_ms) < 2_000 {
                GAMEPAD_ACTIVE_POLL
            } else {
                GAMEPAD_IDLE_POLL
            };
            thread::sleep(sleep_for);
        } else {
            active_slot = None;
            if prev_connected {
                shared.input.set_gamepad([0., 0.], 0, 0, false, false, 0);
                shared.notify_ui();
                prev_connected = false;
                prev_buttons = 0;
                prev_w_buttons = 0;
                prev_stick = [0, 0];
                prev_active = false;
            }
            // Sleep in short slices so shutdown joins promptly while scanning only every ~500ms.
            for _ in 0..GAMEPAD_SCAN_SLICES {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(GAMEPAD_SCAN_STEP);
            }
        }
    }
}

pub struct Win32InputHook {
    shared: Arc<HookShared>,
    /// The keyboard hook thread and the mouse thread. They are separate so that
    /// gathering mouse input never delays a key press.
    threads: Mutex<Vec<(u32, JoinHandle<()>)>>,
}

/// Starts a thread and waits until its id is known, so it can be told to quit.
fn spawn_input_thread(name: &str, run: impl FnOnce() + Send + 'static) -> (u32, JoinHandle<()>) {
    let (ready, started) = std::sync::mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            // Create the message queue first, or an early quit message would be lost.
            // SAFETY: zero is valid for a message, and `msg` is a live local.
            let id = unsafe {
                let mut msg: MSG = zeroed();
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                GetCurrentThreadId()
            };
            let _ = ready.send(id);
            run();
        })
        .expect("failed to spawn a Win32 input thread");
    (
        started.recv().expect("the input thread stopped early"),
        handle,
    )
}

impl Win32InputHook {
    pub fn start(taps: SyncSender<TapKind>) -> Self {
        let shared = HOOK_SHARED
            .get_or_init(|| {
                Arc::new(HookShared {
                    input: SharedInput::new(taps, cursor_now().unwrap_or_default()),
                    // SAFETY: no preconditions.
                    ui_thread: unsafe { GetCurrentThreadId() },
                    waiting: AtomicBool::new(false),
                    stop: AtomicBool::new(false),
                })
            })
            .clone();
        shared.stop.store(false, Ordering::Release);

        // SAFETY: the hook is a static function, and this thread removes it before it ends.
        let keyboard = spawn_input_thread("win32-keyboard-hook", || unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), null_mut(), 0);
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !hook.is_null() {
                UnhookWindowsHookEx(hook);
            }
        });
        let for_mouse = shared.clone();
        // SAFETY: the new thread has no other windows.
        let mouse = spawn_input_thread("win32-mouse-input", move || unsafe {
            run_mouse_thread(&for_mouse)
        });
        let for_gamepad = shared.clone();
        let gamepad = spawn_input_thread("win32-gamepad-input", move || {
            run_gamepad_thread(&for_gamepad)
        });

        Self {
            shared,
            threads: Mutex::new(vec![keyboard, mouse, gamepad]),
        }
    }

    pub fn left_button_held(&self) -> bool {
        // Windows names the physical buttons here, so apply the left-handed setting.
        // SAFETY: no preconditions.
        unsafe {
            let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let button = if swapped { VK_RBUTTON } else { VK_LBUTTON };
            GetAsyncKeyState(i32::from(button)) < 0
        }
    }

    pub fn ctrl_held(&self) -> bool {
        // SAFETY: no preconditions.
        unsafe { GetAsyncKeyState(VK_CONTROL as i32) < 0 }
    }

    /// Lets the next input wake the window thread again.
    pub fn acknowledge(&self) {
        self.shared.waiting.store(false, Ordering::Release);
    }

    pub fn cursor_pos(&self) -> (i32, i32) {
        self.shared.cursor()
    }

    pub fn drain_delta(&self) -> InputDelta {
        self.shared.input.drain_delta()
    }

    pub fn last_right_click(&self) -> (u32, (i32, i32)) {
        self.shared.input.last_right_click()
    }

    pub fn gamepad_state(&self) -> GamepadState {
        self.shared.input.gamepad_state()
    }

    pub fn shutdown(&self) {
        self.shared.stop.store(true, Ordering::Release);
        let Ok(mut threads) = self.threads.lock() else {
            return;
        };
        for (id, handle) in threads.drain(..) {
            // SAFETY: no preconditions, and the thread runs until it is joined below.
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
            let _ = handle.join();
        }
        self.shared
            .input
            .set_gamepad([0., 0.], 0, 0, false, false, 0);
    }
}

impl Drop for Win32InputHook {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_side_of_the_keyboard_has_its_paw() {
        let (a, w, enter, l, space) = (0x41, 0x57, 0x0D, 0x4C, 0x20);
        assert_eq!([a, w].map(paw_for_key), [Some(Paw::Left); 2]);
        assert_eq!([enter, l].map(paw_for_key), [Some(Paw::Right); 2]);
        assert_eq!(paw_for_key(space), None);
    }

    fn key(code: u32, flags: u32) -> KBDLLHOOKSTRUCT {
        KBDLLHOOKSTRUCT {
            vkCode: code,
            scanCode: 0,
            flags,
            time: 0,
            dwExtraInfo: 0,
        }
    }

    #[test]
    fn a_press_that_an_input_method_kept_is_noticed_at_the_release() {
        let (mut seen, s) = (SeenKeys([false; 256]), 0x53);
        assert!(!seen.missed_press(&key(s, 0), true));
        assert!(!seen.missed_press(&key(s, 0), true), "a repeat");
        assert!(!seen.missed_press(&key(s, 0), false));
        assert!(seen.missed_press(&key(s, 0), false));
        // A program lifts the key while the user holds it.
        assert!(!seen.missed_press(&key(s, 0), true));
        assert!(!seen.missed_press(&key(s, LLKHF_INJECTED), false));
        assert!(!seen.missed_press(&key(s, 0), false));
    }

    #[test]
    fn keys_from_an_input_method_do_not_count() {
        let (a, back, packet) = (0x41, u32::from(VK_BACK), u32::from(VK_PACKET));
        assert!(is_correction(&key(back, LLKHF_INJECTED)));
        assert!(is_correction(&key(packet, LLKHF_INJECTED)));
        assert!(!is_correction(&key(back, 0)));
        assert!(!is_correction(&key(a, LLKHF_INJECTED)));
    }

    #[test]
    fn thumbstick_deadzone_is_radial_and_flips_y_downward() {
        let dz = XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE as f32;
        assert_eq!(normalize_stick(3000, -3000, dz), [0., 0.]);
        let up = normalize_stick(0, 32_767, dz);
        assert!(up[0].abs() < 1e-4 && (up[1] + 1.).abs() < 1e-4);
        let right = normalize_stick(32_767, 0, dz);
        assert!((right[0] - 1.).abs() < 1e-4 && right[1].abs() < 1e-4);
        let diag = normalize_stick(23_170, 23_170, dz);
        let mag = (diag[0] * diag[0] + diag[1] * diag[1]).sqrt();
        assert!(mag > 0.99 && mag <= 1.001);
        assert!(diag[0] > 0.69 && diag[1] < -0.69);
    }
}
