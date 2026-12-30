//! A borderless, always-on-top window with per-pixel transparency.

use std::{
    io,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    slice,
};

use meodesk::platform::{is_under_fullscreen_app, Rect};
use resvg::tiny_skia::Pixmap;
use windows_sys::core::PCWSTR;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowLongW, LoadCursorW, RegisterClassW,
        SetWindowLongW, SetWindowPos, ShowWindow, UpdateLayeredWindow, GWL_EXSTYLE, HWND_TOPMOST,
        SHOW_WINDOW_CMD, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, ULW_ALPHA,
        WINDOW_EX_STYLE, WNDCLASSW, WNDPROC, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    },
};

/// A null-terminated UTF-16 string for Win32.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn register_class(name: &str, proc: WNDPROC, cursor: PCWSTR) -> io::Result<()> {
    let name = wide(name);
    // SAFETY: `name` outlives the call, Windows copies it, and the other fields may be zero.
    let atom = unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), cursor),
            lpszClassName: name.as_ptr(),
            ..zeroed()
        })
    };
    if atom == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A bitmap that both this app and Windows can read. It is reused for every frame.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut [u8; 4],
    size: (u32, u32),
}

impl Surface {
    fn new(size: (u32, u32)) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0 as i32,
                // Negative means that the first row is the top one.
                biHeight: -(size.1 as i32),
                biPlanes: 1,
                biBitCount: 32,
                // SAFETY: every field is an integer, for which zero is valid.
                ..unsafe { zeroed() }
            },
            // SAFETY: as above.
            ..unsafe { zeroed() }
        };
        // SAFETY: `info` describes the bitmap, and each handle is released on failure.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let error = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                let error = io::Error::last_os_error();
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                size,
            })
        }
    }

    /// Copies the picture. Both sides use premultiplied alpha, but Windows expects BGRA.
    fn copy_from(&mut self, picture: &Pixmap) {
        debug_assert_eq!((picture.width(), picture.height()), self.size);
        let len = self.size.0 as usize * self.size.1 as usize;
        // SAFETY: the bitmap has `len` pixels of 4 bytes and lives as long as `self`.
        let target = unsafe { slice::from_raw_parts_mut(self.bits, len) };
        for (out, c) in target.iter_mut().zip(picture.pixels()) {
            *out = [c.blue(), c.green(), c.red(), c.alpha()];
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: this type owns the handles, and nothing uses them after this.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct LayeredWindow {
    handle: HWND,
    surface: Surface,
    pos: (i32, i32),
}

impl LayeredWindow {
    /// Creates a hidden window. Its class must be registered.
    pub fn create(
        class: &str,
        title: &str,
        style: WINDOW_EX_STYLE,
        size: (u32, u32),
        pos: (i32, i32),
    ) -> io::Result<Self> {
        let surface = Surface::new(size)?;
        let (class, title) = (wide(class), wide(title));
        // SAFETY: both strings are null-terminated and outlive the call.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | style,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                pos.0,
                pos.1,
                size.0 as i32,
                size.1 as i32,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            surface,
            pos,
        })
    }

    pub fn handle(&self) -> HWND {
        self.handle
    }

    pub fn rect(&self) -> Rect {
        let (x, y) = self.pos;
        let (w, h) = self.surface.size;
        Rect::new(x, y, x + w as i32, y + h as i32)
    }

    /// Prepares for pictures of another size.
    pub fn resize(&mut self, size: (u32, u32)) -> io::Result<()> {
        self.surface = Surface::new(size)?;
        Ok(())
    }

    /// Takes effect with the next `present`.
    pub fn set_pos(&mut self, pos: (i32, i32)) {
        self.pos = pos;
    }

    /// Moves and resizes the window immediately, without waiting for the next `present`.
    pub fn set_bounds(&mut self, pos: (i32, i32), size: (u32, u32)) {
        self.pos = pos;
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: this type owns the window.
        unsafe {
            SetWindowPos(
                self.handle,
                null_mut(),
                pos.0,
                pos.1,
                size.0 as i32,
                size.1 as i32,
                flags,
            );
        }
    }

    pub fn move_to(&mut self, pos: (i32, i32)) {
        self.pos = pos;
        let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: this type owns the window.
        unsafe { SetWindowPos(self.handle, null_mut(), pos.0, pos.1, 0, 0, flags) };
    }

    /// Comes back above a game that also asked to be on top. Does nothing otherwise, so the
    /// window never competes with menus, and never takes the focus.
    pub fn stay_above_games(&self) {
        if !is_under_fullscreen_app(self.handle, self.rect()) {
            return;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: this type owns the window.
        unsafe { SetWindowPos(self.handle, HWND_TOPMOST, 0, 0, 0, 0, flags) };
    }

    /// Shows a picture of the current size, with `alpha` on top of its own transparency.
    pub fn present(&mut self, picture: &Pixmap, alpha: u8) -> io::Result<()> {
        self.surface.copy_from(picture);
        let (w, h) = self.surface.size;
        let blend = BLENDFUNCTION {
            BlendOp: 0, // AC_SRC_OVER
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: 1, // AC_SRC_ALPHA
        };
        // SAFETY: the window and bitmap belong to `self`, and every pointer is to a live local.
        let ok = unsafe {
            UpdateLayeredWindow(
                self.handle,
                null_mut(),
                &POINT {
                    x: self.pos.0,
                    y: self.pos.1,
                },
                &SIZE {
                    cx: w as i32,
                    cy: h as i32,
                },
                self.surface.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn show(&self, command: SHOW_WINDOW_CMD) {
        // SAFETY: this type owns the window.
        unsafe { ShowWindow(self.handle, command) };
    }

    pub fn set_click_through(&self, on: bool) {
        let flag = WS_EX_TRANSPARENT as i32;
        // SAFETY: this type owns the window, and only a documented style bit changes.
        unsafe {
            let style = GetWindowLongW(self.handle, GWL_EXSTYLE);
            let style = if on { style | flag } else { style & !flag };
            SetWindowLongW(self.handle, GWL_EXSTYLE, style);
        }
    }
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        // SAFETY: this type owns the window and nothing uses it after this.
        unsafe { DestroyWindow(self.handle) };
    }
}
