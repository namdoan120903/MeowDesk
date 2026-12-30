//! Paces animation, like the compositor does on Windows.

use std::time::{Duration, Instant};

/// How long each frame lasts on a display with this many refreshes a second: an even number of
/// refreshes, at about 50 fps or more.
fn frame_time(hz: f32) -> Duration {
    let period = 1. / if hz > 1. { hz } else { 60. };
    let refreshes = (0.0204 / period).clamp(1., 20.) as u32;
    Duration::from_secs_f32(period * refreshes as f32)
}

pub struct Clock {
    frame: Duration,
    refresh: Duration,
    due: Instant,
}

impl Clock {
    pub fn new(hz: f32) -> Self {
        Self {
            frame: frame_time(hz),
            refresh: Duration::from_secs_f32(1. / if hz > 1. { hz } else { 60. }),
            due: Instant::now(),
        }
    }

    /// When the next frame starts. It counts from when this one should have started, so that
    /// small delays do not add up and slow the animation down.
    pub fn next(&mut self, now: Instant, full_rate: bool) -> Instant {
        let step = if full_rate { self.refresh } else { self.frame };
        self.due += step;
        // A frame may start a little early, so the next one may be a little further away.
        if self.due <= now || self.due > now + step + self.refresh {
            self.due = now + step;
        }
        self.due
    }

    /// Whether a frame that is due then may start now. On macOS and Linux the refreshes of the
    /// display say when, and the closest one counts.
    pub fn is_time(&self, now: Instant, due: Instant) -> bool {
        let early = if cfg!(any(target_os = "macos", target_os = "linux")) {
            self.refresh / 2
        } else {
            Duration::ZERO
        };
        now + early >= due
    }

    pub fn frame(&self) -> Duration {
        self.frame
    }
}

/// Wakes up the event loop at each refresh of the display. macOS may delay the timers of an app
/// that is not in front, by up to 70 ms, and then the cats jerk.
#[cfg(target_os = "macos")]
pub struct Refreshes {
    link: *mut std::ffi::c_void,
    running: bool,
}

#[cfg(target_os = "macos")]
mod core_video {
    use std::ffi::c_void;

    type OutputCallback =
        extern "C" fn(*mut c_void, *const c_void, *const c_void, u64, *mut u64, *mut c_void) -> i32;

    #[link(name = "CoreVideo", kind = "framework")]
    extern "C" {
        pub fn CVDisplayLinkCreateWithActiveCGDisplays(link: *mut *mut c_void) -> i32;
        pub fn CVDisplayLinkSetOutputCallback(
            link: *mut c_void,
            callback: OutputCallback,
            context: *mut c_void,
        ) -> i32;
        pub fn CVDisplayLinkStart(link: *mut c_void) -> i32;
        pub fn CVDisplayLinkStop(link: *mut c_void) -> i32;
        pub fn CVDisplayLinkRelease(link: *mut c_void);
    }

    pub extern "C" fn refreshed(
        _link: *mut c_void,
        _now: *const c_void,
        _shown_at: *const c_void,
        _flags_in: u64,
        _flags_out: *mut u64,
        _context: *mut c_void,
    ) -> i32 {
        meodesk::platform::wake_main_loop();
        0
    }
}

#[cfg(target_os = "macos")]
impl Refreshes {
    /// Makes one for the displays that are there now.
    pub fn new() -> Self {
        let mut link = std::ptr::null_mut();
        // SAFETY: the pointer is to a live local, and the callback needs no context.
        unsafe {
            if core_video::CVDisplayLinkCreateWithActiveCGDisplays(&mut link) != 0 {
                link = std::ptr::null_mut();
            } else {
                core_video::CVDisplayLinkSetOutputCallback(
                    link,
                    core_video::refreshed,
                    std::ptr::null_mut(),
                );
            }
        }
        Self {
            link,
            running: false,
        }
    }

    /// Without a display it does nothing. The timer of the event loop is still there then.
    pub fn run(&mut self, on: bool) {
        if self.link.is_null() || self.running == on {
            return;
        }
        // SAFETY: the link is alive.
        let result = unsafe {
            if on {
                core_video::CVDisplayLinkStart(self.link)
            } else {
                core_video::CVDisplayLinkStop(self.link)
            }
        };
        if result == 0 {
            self.running = on;
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Refreshes {
    fn drop(&mut self) {
        self.run(false);
        if !self.link.is_null() {
            // SAFETY: it was created once, and nothing uses it after this.
            unsafe { core_video::CVDisplayLinkRelease(self.link) };
        }
    }
}

/// Ends the wait of the event loop. On Linux `tao` sleeps until the next event, whatever time
/// it was asked to wake up at, so without this the cats would only move together with the mouse.
/// When animating, attaches a `GdkFrameClock` tick callback so frames align with compositor VSync.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub struct Alarm {
    timer: Option<gtk::glib::SourceId>,
    scheduled_at: Option<Instant>,
    vsync: Option<gtk::TickCallbackId>,
    vsync_area: Option<gtk::glib::WeakRef<gtk::DrawingArea>>,
}

#[cfg(target_os = "linux")]
impl Alarm {
    /// Drives the loop with `GdkFrameClock` VSync while animating, or falls back to a one-shot
    /// GLib timer when ambient/resting so idle CPU stays near zero.
    pub fn schedule(&mut self, at: Instant, area: Option<&gtk::DrawingArea>, use_vsync: bool) {
        use gtk::prelude::{ObjectExt, WidgetExt, WidgetExtManual};
        if use_vsync {
            if let Some(area) = area.filter(|a| a.is_mapped()) {
                if let Some(old) = self.timer.take() {
                    old.remove();
                }
                self.scheduled_at = None;
                let same_area = self
                    .vsync_area
                    .as_ref()
                    .and_then(gtk::glib::WeakRef::upgrade)
                    .is_some_and(|current| &current == area);
                if self.vsync.is_some() && !same_area {
                    self.stop_vsync();
                }
                if self.vsync.is_none() {
                    self.vsync =
                        Some(area.add_tick_callback(|_, _| gtk::glib::ControlFlow::Continue));
                    self.vsync_area = Some(area.downgrade());
                }
                return;
            }
        }
        self.stop_vsync();
        if self.timer.is_some() && self.scheduled_at == Some(at) {
            return;
        }
        if let Some(old) = self.timer.take() {
            old.remove();
        }
        let wait = at.saturating_duration_since(Instant::now());
        // It repeats, so the loop also wakes up when the first ring came a little early.
        let wait = Duration::from_millis(wait.as_micros().div_ceil(1_000).max(1) as u64);
        let ring = || gtk::glib::ControlFlow::Continue;
        self.timer = Some(gtk::glib::timeout_add_local(wait, ring));
        self.scheduled_at = Some(at);
    }

    pub fn stop_vsync(&mut self) {
        if let Some(id) = self.vsync.take() {
            id.remove();
        }
        self.vsync_area = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_an_even_pace_on_every_display() {
        for (hz, fps) in [(60., 60.), (100., 50.), (120., 60.), (144., 72.), (0., 60.)] {
            let frame = frame_time(hz).as_secs_f32();
            assert!((1. / frame - fps).abs() < 0.1, "{hz} Hz");
        }
    }

    #[test]
    fn small_delays_do_not_add_up_but_long_ones_are_forgotten() {
        let mut clock = Clock::new(100.);
        let start = clock.due;
        let ms = Duration::from_millis;
        assert_eq!(clock.next(start, false), start + ms(20));
        assert_eq!(clock.next(start + ms(23), false), start + ms(40));
        assert_eq!(clock.next(start + ms(900), false), start + ms(920));
    }
}
