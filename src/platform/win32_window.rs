use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SystemParametersInfoW,
    GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, SPI_GETWORKAREA, WS_CAPTION, WS_EX_TRANSPARENT,
    WS_THICKFRAME,
};

use crate::platform::Rect;

/// Work area of the monitor showing most of `r`, or the closest one if it was unplugged.
pub fn work_area_near(r: Rect) -> Option<Rect> {
    let rect = RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    // SAFETY: `rect` is a live local, and the system returns a valid monitor.
    unsafe {
        let w = monitor_info(MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST))?.rcWork;
        Some(Rect::new(w.left, w.top, w.right, w.bottom))
    }
}

unsafe fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info: MONITORINFO = core::mem::zeroed();
    info.cbSize = core::mem::size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
}

/// The desktop and the task switcher, which are as large as the screen but no app.
unsafe fn is_shell_window(h: HWND) -> bool {
    let mut name = [0_u16; 64];
    let len = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
    matches!(
        String::from_utf16_lossy(&name[..len]).as_str(),
        "Progman" | "WorkerW" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame"
    )
}

/// The monitor that `h` fills completely, or `None` for ordinary and maximized windows.
unsafe fn filled_monitor(h: HWND) -> Option<Rect> {
    if h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return None;
    }
    // A maximized window also fills the monitor when the taskbar hides itself.
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    if IsZoomed(h) != 0 && (style & WS_CAPTION == WS_CAPTION || style & WS_THICKFRAME != 0) {
        return None;
    }
    // Windows on another virtual desktop count as visible but are cloaked.
    let mut cloaked = 0_u32;
    DwmGetWindowAttribute(
        h,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        4,
    );
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if cloaked != 0 || pid == GetCurrentProcessId() || is_shell_window(h) {
        return None;
    }
    let mut r: RECT = core::mem::zeroed();
    if GetWindowRect(h, &mut r) == 0 {
        return None;
    }
    let m = monitor_info(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST))?.rcMonitor;
    (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom)
        .then(|| Rect::new(m.left, m.top, m.right, m.bottom))
}

/// Whether a full-screen app lies above the window `h` of this app, which is at `rect`.
/// Smaller windows and overlays that let clicks through do not count, so menus and
/// notifications stay above the cats.
pub fn is_under_fullscreen_app(h: HWND, rect: Rect) -> bool {
    // Other apps can reorder their windows during the walk, so it needs an end.
    const MOST_WINDOWS: usize = 1000;
    // SAFETY: a window that closed meanwhile only makes these calls fail.
    unsafe {
        let next = |&h: &HWND| Some(GetWindow(h, GW_HWNDPREV)).filter(|h| !h.is_null());
        std::iter::successors(next(&h), next)
            .take(MOST_WINDOWS)
            .filter(|&above| GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0)
            .filter_map(|above| filled_monitor(above))
            .any(|area| rect.is_centered_in(&area))
    }
}

/// Finds the monitor that shows a full-screen app. It reads the size, state, and
/// class of windows, never app names or titles.
pub struct FullscreenWatch {
    window: HWND,
}

impl FullscreenWatch {
    pub fn new() -> Self {
        Self {
            window: core::ptr::null_mut(),
        }
    }

    pub fn poll(&mut self) -> Option<Rect> {
        // SAFETY: a window that closed meanwhile only makes these calls fail.
        unsafe {
            let front = GetForegroundWindow();
            if let Some(area) = filled_monitor(front) {
                self.window = front;
                return Some(area);
            }
            // A game or video still fills its monitor while the user works on another one.
            // The desktop spans all monitors, and there may be no front window for a moment,
            // so neither says that the user came back to this one.
            let elsewhere = front.is_null()
                || is_shell_window(front)
                || MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST)
                    != MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST);
            let area = filled_monitor(self.window).filter(|_| elsewhere);
            if area.is_none() {
                self.window = core::ptr::null_mut();
            }
            area
        }
    }
}

impl Default for FullscreenWatch {
    fn default() -> Self {
        Self::new()
    }
}

/// Opens a page in the browser of the user.
pub fn open_link(url: &str) {
    use windows_sys::{
        core::w,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let (none, no_window) = (core::ptr::null(), core::ptr::null_mut());
    // SAFETY: both strings end with a null and outlive the call.
    unsafe {
        ShellExecuteW(
            no_window,
            w!("open"),
            url.as_ptr(),
            none,
            none,
            SW_SHOWNORMAL,
        )
    };
}

/// Shows a saved file in Explorer.
pub fn reveal_file(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
}

/// Opens a folder in Explorer.
pub fn open_folder(path: &std::path::Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::{
        core::w,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let target: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (none, no_window) = (core::ptr::null(), core::ptr::null_mut());
    // SAFETY: both strings end with a null and outlive the call.
    unsafe {
        ShellExecuteW(
            no_window,
            w!("explore"),
            target.as_ptr(),
            none,
            none,
            SW_SHOWNORMAL,
        )
    };
}

/// The user's Pictures folder, even when it was moved or is synced by OneDrive.
pub fn pictures_dir() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath},
    };
    // SAFETY: `raw` is a null-terminated string that is copied before it is freed.
    unsafe {
        let mut raw = core::ptr::null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_Pictures, 0, core::ptr::null_mut(), &mut raw) >= 0;
        let path = (ok && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            std::ffi::OsString::from_wide(core::slice::from_raw_parts(raw, len)).into()
        });
        CoTaskMemFree(raw.cast());
        path
    }
}

pub fn query_primary_work_area() -> Option<Rect> {
    // SAFETY: this action writes one RECT to the pointer.
    unsafe {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rect as *mut RECT as *mut core::ffi::c_void,
            0,
        );
        if ok != 0 && rect.right > rect.left && rect.bottom > rect.top {
            Some(Rect::new(rect.left, rect.top, rect.right, rect.bottom))
        } else {
            None
        }
    }
}
