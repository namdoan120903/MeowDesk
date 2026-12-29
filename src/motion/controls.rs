use std::collections::VecDeque;

use crate::platform::{layout::screen_mouse_offset, GamepadState, Rect, TapKind};

/// How long a click keeps the mouse button down, in milliseconds.
const CLICK_MS: u64 = 145;
/// How long the paw takes to stroke the wheel in one direction.
const STROKE_MS: u64 = 230;
/// Minimum visual press duration for a quick Xbox face-button tap, in milliseconds.
const GAMEPAD_TAP_MS: u64 = 85;
/// Cursor travel needed to leave gamepad mode on mouse movement alone (avoids desk-bump flips).
const MOUSE_LEAVE_GAMEPAD_PX: u32 = 24;
/// Right paw reach offsets toward `[A, B, X, Y]` on the compact tabletop Xbox controller.
const GAMEPAD_BUTTON_OFFSETS: [[f32; 2]; 4] = [
    [-10.0, 10.5], // A (bottom)
    [-3.5, 7.0],   // B (right)
    [-17.0, 7.0],  // X (left)
    [-10.0, 4.0],  // Y (top)
];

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
    /// The user is currently playing with the Xbox gamepad instead of keyboard/mouse.
    pub(super) gamepad_mode: bool,
    gamepad_at: Option<u64>,
    gamepad_rev: u16,
    pub(super) stick: [f32; 2],
    gp_buttons: u8,
    gp_until: [u64; 4],
    mouse_leave_px: u32,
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
        let step = point
            .0
            .abs_diff(self.cursor.0)
            .saturating_add(point.1.abs_diff(self.cursor.1));
        self.cursor = point;
        self.offset = screen_mouse_offset(point, area);
        if self.gamepad_mode {
            self.mouse_leave_px = self.mouse_leave_px.saturating_add(step);
            let recent_gp = self
                .gamepad_at
                .is_some_and(|at| now.saturating_sub(at) < 2_500);
            if recent_gp && self.mouse_leave_px < MOUSE_LEAVE_GAMEPAD_PX {
                return;
            }
            self.gamepad_mode = false;
            self.mouse_leave_px = 0;
        }
        self.activity = now;
        self.moved_at = Some(now);
        self.mouse_at = Some(now);
        self.on_mouse = true;
    }

    pub fn gamepad(&mut self, state: GamepadState, now: u64) {
        if !state.connected {
            if self.gamepad_mode {
                self.gamepad_mode = false;
                self.stick = [0.; 2];
                self.gp_buttons = 0;
                self.gp_until = [0; 4];
            }
            self.gamepad_rev = state.revision;
            return;
        }
        let changed = state.revision != self.gamepad_rev;
        self.stick = state.stick;
        self.gp_buttons = state.buttons;
        for (i, until) in self.gp_until.iter_mut().enumerate() {
            if state.pressed & (1 << i) != 0 {
                *until = now + GAMEPAD_TAP_MS;
            }
        }
        if (changed && state.active) || state.pressed != 0 {
            self.gamepad_mode = true;
            self.gamepad_at = Some(now);
            self.mouse_leave_px = 0;
            self.activity = now;
        } else if changed && self.gamepad_mode {
            self.gamepad_at = Some(now);
            self.activity = now;
        }
        self.gamepad_rev = state.revision;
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
                self.gamepad_mode = false;
                self.mouse_leave_px = 0;
                self.use_mouse(now);
                self.click_end = Some(now + CLICK_MS);
            }
            TapKind::Scroll => {
                self.gamepad_mode = false;
                self.mouse_leave_px = 0;
                self.use_mouse(now);
                if now >= self.scroll_end {
                    self.scroll_start = now;
                }
                // Even a single step gets one whole stroke, up and down.
                self.scroll_end = now + 2 * STROKE_MS;
            }
            TapKind::LeftPaw => {
                self.gamepad_mode = false;
                self.mouse_leave_px = 0;
                self.press(0, now);
            }
            TapKind::RightPaw => {
                self.gamepad_mode = false;
                self.mouse_leave_px = 0;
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
            self.gamepad_mode = false;
            self.mouse_leave_px = 0;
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

    /// Active Xbox face buttons (held or within their minimum tap hold).
    pub(super) fn gamepad_buttons(&self, now: u64) -> u8 {
        let mut mask = self.gp_buttons;
        for (i, &until) in self.gp_until.iter().enumerate() {
            if now < until {
                mask |= 1 << i;
            }
        }
        mask
    }

    /// True while a brief Xbox button tap is still completing its minimum visible hold.
    pub(super) fn has_gamepad_pulse(&self, now: u64) -> bool {
        self.gp_until.iter().any(|&until| now < until)
    }

    /// Right paw offset toward the active Xbox face button(s), averaged for combos.
    pub(super) fn gamepad_paw_r(&self, now: u64) -> [f32; 2] {
        let mask = self.gamepad_buttons(now);
        if mask == 0 {
            return [0., 0.];
        }
        let (mut x, mut y, mut count) = (0., 0., 0.);
        for (i, target) in GAMEPAD_BUTTON_OFFSETS.iter().enumerate() {
            if mask & (1 << i) != 0 {
                x += target[0];
                y += target[1];
                count += 1.;
            }
        }
        [x / count, y / count]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamepad_swaps_in_tracks_combos_and_ignores_tiny_mouse_bumps() {
        let mut c = Controls::default();
        let area = Rect::new(0, 0, 1920, 1080);
        assert!(!c.gamepad_mode);

        // Quick tap on A + stick tilted enters gamepad mode immediately.
        c.gamepad(
            GamepadState {
                stick: [0.5, -0.5],
                buttons: 0,
                pressed: 1 << 0,
                active: true,
                connected: true,
                revision: 1,
            },
            100,
        );
        assert!(c.gamepad_mode);
        assert_eq!(c.gamepad_buttons(140), 1 << 0);
        assert!(c.has_gamepad_pulse(140));
        assert_eq!(c.gamepad_buttons(200), 0);

        // Tiny desk bump on the mouse does not swap back while gaming.
        c.pointer((5, 5), area, 220);
        assert!(c.gamepad_mode);

        // Multi-button combo (A + Y) averages right paw target.
        c.gamepad(
            GamepadState {
                stick: [0., 0.],
                buttons: (1 << 0) | (1 << 3),
                pressed: 0,
                active: true,
                connected: true,
                revision: 2,
            },
            250,
        );
        assert_eq!(c.gamepad_paw_r(250), [-10.0, 7.25]);

        // Deliberate mouse movement or key press switches back to keyboard/mouse.
        c.pointer((60, 5), area, 300);
        assert!(!c.gamepad_mode);

        // A stationary resting/drifting controller (unchanged revision) must NOT hijack keyboard mode.
        c.gamepad(
            GamepadState {
                stick: [0., 0.],
                buttons: (1 << 0) | (1 << 3),
                pressed: 0,
                active: true,
                connected: true,
                revision: 2,
            },
            310,
        );
        assert!(!c.gamepad_mode);

        // Re-enter gamepad mode on a fresh change, then disconnect cleanly stows gamepad.
        c.gamepad(
            GamepadState {
                stick: [1., 0.],
                buttons: 0,
                pressed: 0,
                active: true,
                connected: true,
                revision: 3,
            },
            350,
        );
        assert!(c.gamepad_mode);
        c.gamepad(
            GamepadState {
                connected: false,
                revision: 4,
                ..Default::default()
            },
            400,
        );
        assert!(!c.gamepad_mode);
    }
}
