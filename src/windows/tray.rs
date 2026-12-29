//! The notification area icon and its menu.

use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};

use meodesk::domain::types::UserSettings;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD,
            NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu,
            GetCursorPos, LoadIconW, PostMessageW, SetForegroundWindow, TrackPopupMenu,
            IDI_APPLICATION, LR_DEFAULTSIZE, MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD,
            TPM_RIGHTBUTTON, WM_APP, WM_NULL,
        },
    },
};

use super::layered::wide;
use crate::tray_menu::{MenuEntry, TrayCommand, MENU, QUIT_LABEL};

/// Sent to the tray icon's window. The `lParam` is the mouse message.
pub const TRAY_MESSAGE: u32 = WM_APP + 1;

const ICON_PNG: &[u8] = include_bytes!("../../assets/tray.png");
const TIP: &str = "MeowDesk · Right-click to open settings";

pub enum MenuChoice {
    Command(TrayCommand),
    Quit,
}

pub struct Tray {
    data: NOTIFYICONDATAW,
    /// True when `hIcon` was created by us and must be destroyed on drop.
    owns_icon: bool,
}

impl Tray {
    pub fn new() -> Self {
        // SAFETY: zero is valid for every field of this struct.
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.uID = 1;
        // SAFETY: the pointer and length describe the embedded PNG.
        data.hIcon = unsafe {
            CreateIconFromResourceEx(
                ICON_PNG.as_ptr(),
                ICON_PNG.len() as u32,
                1,
                0x30000, // The only icon format version that Windows defines.
                0,
                0,
                LR_DEFAULTSIZE,
            )
        };
        let owns_icon = !data.hIcon.is_null();
        if !owns_icon {
            // SAFETY: a null module selects the built-in icons.
            data.hIcon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
        }
        copy_text(&mut data.szTip, TIP);
        Self { data, owns_icon }
    }

    /// Adds the icon. Its messages go to `window`. Returns false when there is no tray.
    pub fn attach(&mut self, window: HWND) -> bool {
        self.remove();
        self.data.hWnd = window;
        self.add()
    }

    /// Adds the icon again, for example after Explorer restarted. Adding twice is harmless.
    pub fn add(&self) -> bool {
        // SAFETY: `data` is fully initialized.
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.data) != 0 }
    }

    pub fn remove(&self) {
        // SAFETY: `data` is fully initialized. Removing a missing icon only fails.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data) };
    }

    pub fn warn(&self, text: &str) {
        let mut note = self.data;
        note.uFlags = NIF_INFO;
        note.dwInfoFlags = NIIF_WARNING;
        copy_text(&mut note.szInfoTitle, "MeowDesk");
        copy_text(&mut note.szInfo, text);
        // SAFETY: `note` is fully initialized.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &note) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        if self.owns_icon && !self.data.hIcon.is_null() {
            // SAFETY: `hIcon` was created by `CreateIconFromResourceEx` and removed from the tray.
            unsafe { DestroyIcon(self.data.hIcon) };
        }
    }
}

/// Copies as much as fits, always leaving a null at the end.
fn copy_text(target: &mut [u16], text: &str) {
    let last = target.len() - 1;
    target.fill(0);
    for (out, unit) in target[..last].iter_mut().zip(text.encode_utf16()) {
        *out = unit;
    }
}

/// Shows the menu at the cursor and waits for a choice.
pub fn ask(window: HWND, settings: &UserSettings, hidden: bool) -> Option<MenuChoice> {
    let append = |menu, flags, id, label: &str| {
        // SAFETY: the menu exists, and it copies the label.
        unsafe { AppendMenuW(menu, flags, id, wide(label).as_ptr()) };
    };
    // SAFETY: the menu is destroyed before returning.
    let id = unsafe {
        let menu = CreatePopupMenu();
        for (id, entry) in (1..).zip(MENU) {
            match entry {
                MenuEntry::Command(command) => {
                    let is_on = command.checked(settings) == Some(true);
                    let flags = if is_on { MF_CHECKED } else { MF_STRING };
                    append(menu, flags, id, command.label(hidden));
                }
                MenuEntry::Separator => append(menu, MF_SEPARATOR, 0, ""),
                MenuEntry::Quit => append(menu, MF_STRING, id, QUIT_LABEL),
            }
        }
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu would stay open when the user clicks elsewhere.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let id = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        DestroyMenu(menu);
        PostMessageW(window, WM_NULL, 0, 0);
        id
    };
    // Zero means that the user chose nothing.
    let index = usize::try_from(id).ok()?.checked_sub(1)?;
    match MENU.get(index)? {
        MenuEntry::Command(command) => Some(MenuChoice::Command(*command)),
        MenuEntry::Quit => Some(MenuChoice::Quit),
        MenuEntry::Separator => None,
    }
}
