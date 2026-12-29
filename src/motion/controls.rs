use std::collections::VecDeque;

use crate::platform::{layout::screen_mouse_offset, Rect, TapKind};

/// How long a click keeps the mouse button down, in milliseconds.
const CLICK_MS: u64 = 145;
/// How long the paw takes to stroke the wheel in one direction.
const STROKE_MS: u64 = 230;

/// What the user's hands are doing. All times are in milliseconds of one steady clock.
#[derive(Default)]
pub struct Controls {
    /// When each paw last came down, and whether its key is still held.
    down: [Option<u64>; 2],
    held: [bool; 2],
    mouse_at: Option<u64>,
    /// When the cursor last moved. Clicks and scrolling do not count.
    moved_at: Option<u64>,
    /// The right paw rests on the mouse instead of the keyboard.
    pub(super) on_mouse: bool,
    click_end: Option<u64>,
    button_down: bool,
    /// When the paw began to stroke the wheel, and when it stops.
    scroll_start: u64,
    scroll_end: u64,
    pub activity: u64,
    pub cursor: (i32, i32),
    pub(super) offset: (i8, i8),
    recent: VecDeque<u64>,
    burst: u32,
    pub(super) fast: bool,
    pub(super) relax_until: u64,
}

impl Controls {
    pub fn pointer(&mut self, point: (i32, i32), area: Rect, now: u64) {
        self.cursor = point;
        self.offset = screen_mouse_offset(point, area);
        self.activity = now;
        self.moved_at = Some(now);
        self.mouse_at = Some(now);
        self.on_mouse = true;
    }

    pub fn event(&mut self, tap: TapKind, now: u64) {
        match tap {
            TapKind::LeftPawUp => {
                self.held[0] = false;
                return;
            }
            TapKind::RightPawUp => {
                self.held[1] = false;
                return;
            }
            TapKind::MouseClick => {
                self.use_mouse(now);
                self.click_end = Some(now + CLICK_MS);
            }
            TapKind::Scroll => {
                self.use_mouse(now);
                if now >= self.scroll_end {
                    self.scroll_start = now;
                }
                // Even a single step gets one whole stroke, up and down.
                self.scroll_end = now + 2 * STROKE_MS;
            }
            TapKind::LeftPaw => self.press(0, now),
            TapKind::RightPaw => {
                if self.mouse_at.is_some_and(|at| now - at >= 700) {
                    self.on_mouse = false;
                }
                self.press(1, now);
            }
        }
        self.activity = now;
    }

    /// Call this in every frame with the state of the main mouse button. A click lasts until the
    /// button goes up, and a quick one still gets its usual length.
    pub fn hold_button(&mut self, down: bool, now: u64) {
        self.button_down = down;
        if down {
            self.use_mouse(now);
            self.click_end = self.click_end.max(Some(now));
            self.activity = now;
        }
    }

    fn use_mouse(&mut self, now: u64) {
        self.mouse_at = Some(now);
        self.on_mouse = true;
    }

    fn press(&mut self, paw: usize, now: u64) {
        self.down[paw] = Some(now);
        self.held[paw] = true;
        self.recent.retain(|at| now - at <= 1400);
        self.recent.push_back(now);
        self.burst += 1;
        if self.recent.len() >= 6 {
            self.fast = true;
            self.relax_until = 0;
        }
    }

    /// Ends a burst of typing after a pause.
    pub fn settle(&mut self, now: u64) {
        if self.recent.back().is_some_and(|last| now - last >= 1500) {
            if self.burst >= 10 {
                self.relax_until = now + 950;
            }
            self.burst = 0;
            self.fast = false;
            self.recent.clear();
        }
    }

    pub(super) fn moved_within(&self, now: u64, time: u64) -> bool {
        self.moved_at.is_some_and(|at| now - at < time)
    }

    /// Whether the paw strokes the wheel upwards, or `None` while it rests.
    pub(super) fn stroke(&self, now: u64) -> Option<bool> {
        let strokes = (now - self.scroll_start) / STROKE_MS;
        (now < self.scroll_end).then_some(strokes.is_multiple_of(2))
    }

    /// Whether a burst of typing is going on.
    pub(super) fn typing(&self) -> bool {
        !self.recent.is_empty()
    }

    pub(super) fn clicking(&self, now: u64) -> bool {
        self.clicked_within(now, 0)
    }

    /// Whether the mouse button is down or went up less than `extra` ago.
    pub(super) fn clicked_within(&self, now: u64, extra: u64) -> bool {
        self.button_down || self.click_end.is_some_and(|end| now < end + extra)
    }

    /// The paws that are down, and those that hold a key long enough to light it.
    /// The first bit is the left paw and the second one the right paw.
    pub(super) fn paws(&self, now: u64) -> (u8, u8) {
        let (mut taps, mut holds) = (0, 0);
        for paw in 0..2 {
            let Some(start) = self.down[paw] else {
                continue;
            };
            let age = now - start;
            // With the right paw on the mouse, the left one does all the typing.
            let bit = if self.on_mouse { 1 } else { 1 << paw };
            if age < 90 || self.held[paw] && age < 2500 {
                taps |= bit;
                if age >= 240 {
                    holds |= bit;
                }
            }
        }
        (taps, holds)
    }
}
