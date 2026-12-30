//! X11 fullscreen detection and optional foreground app sampling on Linux.

use std::collections::HashMap;
use std::ffi::{c_ulong, CString};
use std::ptr;

use x11::xlib;

use super::focus_rules::app_use;
use super::linux::logical_scale;
use super::Rect;
use crate::domain::types::{AppUse, SmartFocusConsent};

unsafe extern "C" fn ignore_x_error(_: *mut xlib::Display, _: *mut xlib::XErrorEvent) -> i32 {
    0
}

struct XDisplay {
    dpy: *mut xlib::Display,
    atoms: HashMap<&'static str, xlib::Atom>,
}

impl XDisplay {
    unsafe fn atom(&mut self, name: &'static str, only_if_exists: bool) -> xlib::Atom {
        if let Some(&cached) = self.atoms.get(name) {
            return cached;
        }
        let Ok(cname) = CString::new(name) else {
            return 0;
        };
        let atom = xlib::XInternAtom(
            self.dpy,
            cname.as_ptr(),
            if only_if_exists {
                xlib::True
            } else {
                xlib::False
            },
        );
        if atom != 0 {
            self.atoms.insert(name, atom);
        }
        atom
    }
}

impl Drop for XDisplay {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the connection and closes it once when the thread exits.
        unsafe { xlib::XCloseDisplay(self.dpy) };
    }
}

thread_local! {
    static X_DISPLAY: std::cell::RefCell<Option<XDisplay>> = const { std::cell::RefCell::new(None) };
}

/// Runs `ask` with a reusable X11 connection. Returns `None` when there is no X11.
/// Call this on the main thread.
fn with_display<T>(ask: impl FnOnce(&mut XDisplay) -> T) -> Option<T> {
    X_DISPLAY.with_borrow_mut(|slot| {
        if slot.is_none() {
            // SAFETY: opened on the main thread and closed on drop.
            let dpy = unsafe { xlib::XOpenDisplay(ptr::null()) };
            if dpy.is_null() {
                return None;
            }
            *slot = Some(XDisplay {
                dpy,
                atoms: HashMap::new(),
            });
        }
        let x = slot.as_mut()?;
        // SAFETY: `x.dpy` is an open connection used only on this thread.
        unsafe {
            // A window can close at any moment, and the default handler would end the app.
            let handler = xlib::XSetErrorHandler(Some(ignore_x_error));
            let answer = ask(x);
            xlib::XSetErrorHandler(handler);
            Some(answer)
        }
    })
}

/// Finds the monitor that shows a full-screen app. It reads window states and sizes, never
/// names. Windows of native Wayland apps are not visible to it.
#[derive(Default)]
pub struct FullscreenWatch {
    window: xlib::Window,
}

impl FullscreenWatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Call this on the main thread.
    pub fn poll(&mut self) -> Option<Rect> {
        // SAFETY: the connection stays open during the call.
        with_display(|x| unsafe { self.find(x) })?
    }

    unsafe fn find(&mut self, x: &mut XDisplay) -> Option<Rect> {
        let root = xlib::XDefaultRootWindow(x.dpy);
        let front = window_list(x, root, "_NET_ACTIVE_WINDOW", xlib::XA_WINDOW)
            .first()
            .copied()
            // The wallpaper can be one window behind all monitors, so a click on it does not
            // say which monitor the user went to.
            .filter(|&w| w != 0 && !is_desktop(x, w));
        if let Some(front) = front.filter(|&w| is_fullscreen(x, w)) {
            self.window = front;
            return window_area(x.dpy, front);
        }
        // A game or video still fills its monitor while the user works on another one.
        let area = Some(self.window)
            .filter(|&w| w != 0 && is_fullscreen(x, w))
            .and_then(|w| window_area(x.dpy, w))
            .filter(|area| {
                front
                    .and_then(|w| window_area(x.dpy, w))
                    .is_none_or(|r| !r.is_centered_in(area))
            });
        if area.is_none() {
            self.window = 0;
        }
        area
    }
}

/// Reads a window property that holds a list of ids.
unsafe fn window_list(
    x: &mut XDisplay,
    window: xlib::Window,
    name: &'static str,
    kind: xlib::Atom,
) -> Vec<c_ulong> {
    let Some((bytes, 32)) = x11_window_property(x, window, name, kind) else {
        return Vec::new();
    };
    // Xlib hands out 32-bit items as C longs, whatever their size is.
    let (items, _) = bytes.as_chunks();
    items
        .iter()
        .map(|&item| c_ulong::from_ne_bytes(item))
        .collect()
}

unsafe fn is_fullscreen(x: &mut XDisplay, window: xlib::Window) -> bool {
    let wanted = x.atom("_NET_WM_STATE_FULLSCREEN", false);
    wanted != 0 && window_list(x, window, "_NET_WM_STATE", xlib::XA_ATOM).contains(&wanted)
}

unsafe fn is_desktop(x: &mut XDisplay, window: xlib::Window) -> bool {
    let wanted = x.atom("_NET_WM_WINDOW_TYPE_DESKTOP", false);
    wanted != 0 && window_list(x, window, "_NET_WM_WINDOW_TYPE", xlib::XA_ATOM).contains(&wanted)
}

/// Where a visible window is, in the logical pixels that cat positions use.
unsafe fn window_area(dpy: *mut xlib::Display, window: xlib::Window) -> Option<Rect> {
    let root = xlib::XDefaultRootWindow(dpy);
    let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
    let (mut x, mut y, mut child) = (0, 0, 0);
    if xlib::XGetWindowAttributes(dpy, window, &mut attrs) == 0
        || attrs.map_state != xlib::IsViewable
        || xlib::XTranslateCoordinates(dpy, window, root, 0, 0, &mut x, &mut y, &mut child) == 0
    {
        return None;
    }
    let scale = logical_scale();
    Some(Rect::new(
        x / scale,
        y / scale,
        (x + attrs.width) / scale,
        (y + attrs.height) / scale,
    ))
}

unsafe fn x11_window_property(
    x: &mut XDisplay,
    win: xlib::Window,
    atom_name: &'static str,
    req_type: xlib::Atom,
) -> Option<(Vec<u8>, i32)> {
    let atom = x.atom(atom_name, true);
    if atom == 0 {
        return None;
    }
    let mut actual_type: xlib::Atom = 0;
    let mut actual_format: i32 = 0;
    let mut nitems: u64 = 0;
    let mut bytes_after: u64 = 0;
    let mut prop: *mut u8 = ptr::null_mut();
    let status = xlib::XGetWindowProperty(
        x.dpy,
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

/// The app that the user works in. Without consent it asks the system nothing at all.
pub fn sample_foreground_app(consent: SmartFocusConsent) -> Option<AppUse> {
    (consent == SmartFocusConsent::Granted)
        .then(|| app_use(&foreground_program().unwrap_or_default()))
}

fn foreground_program() -> Option<String> {
    let pid = with_display(|x| {
        // SAFETY: the connection stays open during the calls.
        unsafe {
            let root = xlib::XDefaultRootWindow(x.dpy);
            let front = *window_list(x, root, "_NET_ACTIVE_WINDOW", xlib::XA_WINDOW).first()?;
            let pids = window_list(x, front, "_NET_WM_PID", xlib::XA_CARDINAL);
            pids.first().copied()
        }
    })??;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim().to_string())
}
