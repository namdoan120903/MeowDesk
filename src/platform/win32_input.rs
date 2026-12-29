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

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::{
    GetRawInputBuffer,
    KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL},
    RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK,
    RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, MsgWaitForMultipleObjectsEx, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HWND_MESSAGE, KBDLLHOOKSTRUCT, MSG,
    PM_NOREMOVE, PM_REMOVE, QS_POSTMESSAGE, QS_RAWINPUT, QS_SENDMESSAGE, RI_MOUSE_HWHEEL,
    RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_WHEEL, SM_SWAPBUTTON,
    WH_KEYBOARD_LL, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use super::input::{KeyTracker, Paw, SharedInput};
use super::TapKind;
use crate::domain::types::InputDelta;

struct HookShared {
    input: SharedInput,
    ui_thread: u32,
    waiting: AtomicBool,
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

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        if let Some(shared) = HOOK_SHARED.get() {
            // SAFETY: Windows passes a valid key event when the code is not negative.
            let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) }.vkCode;
            let now = shared.input.now_ms();
            match wparam as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let press = |keys: &mut KeyTracker| keys.press(key, paw_for_key(key), now);
                    if let Some(tap) = KEYS.with_borrow_mut(press) {
                        shared.input.key_pressed(tap);
                        shared.notify_ui();
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => {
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
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1, // Generic desktop controls
        usUsage: 2,     // Mouse
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: h,
    };
    if h.is_null() || RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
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
            let mut entry = buffer.as_ptr().cast::<RAWINPUT>();
            for _ in 0..count {
                let head = &(*entry).header;
                if head.dwType == RIM_TYPEMOUSE {
                    let state = (*entry).data.mouse.Anonymous.Anonymous;
                    shared.mouse_buttons(state.usButtonFlags as u32);
                }
                // The next entry starts at the following pointer-sized boundary.
                let step = (head.dwSize as usize).next_multiple_of(size_of::<usize>());
                entry = entry.byte_add(step);
            }
        }
        shared.mouse_moved();
        thread::sleep(MOUSE_BATCH);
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
                })
            })
            .clone();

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

        Self {
            shared,
            threads: Mutex::new(vec![keyboard, mouse]),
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

    pub fn shutdown(&self) {
        let Ok(mut threads) = self.threads.lock() else {
            return;
        };
        for (id, handle) in threads.drain(..) {
            // SAFETY: no preconditions, and the thread runs until it is joined below.
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
            let _ = handle.join();
        }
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
}
