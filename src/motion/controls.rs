use std::collections::VecDeque;

use crate::platform::{
    layout::{screen_mouse_offset, slide_mouse},
    GamepadState, Rect, TapKind,
};

/// How long a click keeps the mouse button down, in milliseconds.
const CLICK_MS: u64 = 145;
/// How long the paw takes to stroke the wheel in one direction.
const STROKE_MS: u64 = 230;
/// How long a quick key keeps the paw down.
const TAP_MS: u64 = 90;
/// A paw does not stay on a held key longer than this.
const HOLD_MS: u64 = 2_500;
/// How long a paw that is still down comes up a little, so that the next key or click shows.
const LIFT_MS: u64 = 40;
/// The least time between two such lifts. Faster input stays calm instead of trembling.
const LIFT_GAP_MS: u64 = 90;
/// Keys within `RECENT_MS` from which the paws stay closer to the keyboard, and at which they
/// are as close as they get. That is about 85 and 145 words per minute.
const HURRY_KEYS: [f32; 2] = [10., 17.];
const RECENT_MS: u64 = 1_400;
/// How long after a key the right paw waits for a real movement before it takes the mouse.
const TYPING_MS: u64 = 1_000;
/// Cursor travel that counts as a real movement while typing. A desk that shakes stays below it.
const TAKE_MOUSE_PX: u32 = 24;
/// So does this much travel back and forth within `MOVE_PAUSE_MS`. Some games put the cursor
/// back in the middle after each step, so it never gets far.
const SWEEP_PX: u32 = 60;
/// A pause this long ends one movement of the mouse.
const MOVE_PAUSE_MS: u64 = 300;
/// A held key counts as activity this often, but not forever, because the release can be missed
/// on the lock screen.
const HELD_KEY_EVERY_MS: u64 = 5_000;
const HELD_KEY_LIMIT_MS: u64 = 10 * 60_000;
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

/// Short lifts between presses that follow each other closely.
#[derive(Clone, Copy, Default)]
struct Lift(Option<u64>);

impl Lift {
    fn start(&mut self, now: u64) {
        if self.0.is_none_or(|at| now - at >= LIFT_GAP_MS) {
            self.0 = Some(now);
        }
    }

    fn is_up(self, now: u64) -> bool {
        self.0.is_some_and(|at| now - at < LIFT_MS)
    }
}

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
    click_lift: Lift,
    /// One for each paw that is seen typing.
    key_lifts: [Lift; 2],
    /// Where the current movement of the mouse began, or where it last took the paw.
    moved_from: (i32, i32),
    /// When the latest stretch of travel began, and how long it is.
    sweep: (u64, u32),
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
    /// Where the cat's mouse is on its pad, once the cursor was seen.
    pub(super) offset: (f32, f32),
    knows_cursor: bool,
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
        let before = std::mem::replace(&mut self.cursor, point);
        self.offset = if std::mem::replace(&mut self.knows_cursor, true) {
            slide_mouse(self.offset, before, point, area)
        } else {
            screen_mouse_offset(point, area)
        };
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
        if !self.moved_within(now, MOVE_PAUSE_MS) {
            self.moved_from = before;
        }
        self.moved_at = Some(now);
        let (x, y) = self.moved_from;
        let is_typing = self.recent.back().is_some_and(|at| now - at < TYPING_MS);
        if now - self.sweep.0 >= MOVE_PAUSE_MS {
            self.sweep = (now, 0);
        }
        self.sweep.1 = self.sweep.1.saturating_add(step);
        let distance = point.0.abs_diff(x).saturating_add(point.1.abs_diff(y));
        if is_typing && distance < TAKE_MOUSE_PX && self.sweep.1 < SWEEP_PX {
            return;
        }
        // Start over, or a shaking desk would hold on to the mouse after a real movement.
        self.moved_from = point;
        self.sweep = (now, 0);
        self.use_mouse(now);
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
                // The last click still shows, so let go first or both would look like one.
                if self.click_end.is_some_and(|end| now < end + LIFT_MS) {
                    self.click_lift.start(now);
                }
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
        // With the right paw on the mouse, the left one does all the typing.
        let seen = if self.on_mouse { 0 } else { paw };
        let was_down = (0..2).any(|other| {
            (self.on_mouse || other == paw)
                && self.down[other].is_some_and(|at| {
                    let age = now - at;
                    age < TAP_MS || self.held[other] && age < HOLD_MS
                })
        });
        if was_down {
            self.key_lifts[seen].start(now);
        }
        self.down[paw] = Some(now);
        self.held[paw] = true;
        self.recent.retain(|at| now - at <= RECENT_MS);
        self.recent.push_back(now);
        self.burst += 1;
        if self.recent.len() >= 6 {
            self.fast = true;
            self.relax_until = 0;
        }
    }

    /// Ends a burst of typing after a pause, and keeps the cat awake while a key is held.
    pub fn settle(&mut self, now: u64) {
        let holds_key = (0..2).any(|paw| {
            self.held[paw] && self.down[paw].is_some_and(|at| now - at < HELD_KEY_LIMIT_MS)
        });
        if holds_key && now - self.activity >= HELD_KEY_EVERY_MS {
            self.activity = now;
        }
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

    /// How much the user hurries, from 0 to 1. Fast typists keep their hands close to the keys,
    /// and so does the cat. It still shows the keys, but without flailing.
    pub(super) fn hurry(&self) -> f32 {
        let [from, to] = HURRY_KEYS;
        ((self.recent.len() as f32 - from) / (to - from)).clamp(0., 1.)
    }

    pub(super) fn clicking(&self, now: u64) -> bool {
        self.clicked_within(now, 0) && !self.click_lift.is_up(now)
    }

    /// Whether this paw comes up a little between two keys.
    pub(super) fn lifts(&self, paw: usize, now: u64) -> bool {
        self.key_lifts[paw].is_up(now)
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
            if age < TAP_MS || self.held[paw] && age < HOLD_MS {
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

    const AREA: Rect = Rect::new(0, 0, 1920, 1080);

    #[test]
    fn the_mouse_never_jumps_between_monitors() {
        let mut c = Controls::default();
        // The main monitor is in the middle, with one on each side and one above.
        let path = (900..3_800)
            .chain((-1_900..3_800).rev())
            .chain(-1_900..900)
            .map(|x| (x, 500));
        let path = path.chain((-1_000..500).rev().map(|y| (900, y)));
        let mut last = None;
        for (i, point) in path.enumerate() {
            c.pointer(point, AREA, i as u64);
            if let Some((x, y)) = last.replace(c.offset) {
                let (dx, dy) = (c.offset.0 - x, c.offset.1 - y);
                assert!(dx.abs() < 0.01 && dy.abs() < 0.01, "jumped at {point:?}");
            }
        }
        // It also moves on the second monitor, and as soon as the hand turns back.
        c.pointer((3_800, 500), AREA, 20_000);
        assert_eq!(c.offset.0, 6.);
        c.pointer((3_640, 500), AREA, 20_010);
        assert!((c.offset.0 - 5.).abs() < 0.01);
    }

    #[test]
    fn a_shaking_mouse_does_not_take_the_paw_from_the_keys() {
        let mut c = Controls {
            cursor: (900, 500),
            ..Default::default()
        };
        c.event(TapKind::RightPaw, 1_000);
        for i in 0..90 {
            c.pointer((900 + i % 2, 500), AREA, 1_001 + i as u64 * 10);
        }
        assert!(!c.on_mouse);
        // Many small shakes far apart never add up.
        for i in 0..60 {
            let now = 2_000 + i as u64 * 400;
            c.event(TapKind::LeftPaw, now);
            c.pointer((900 + i, 500), AREA, now + 10);
        }
        assert!(!c.on_mouse);
        // A real movement takes the mouse at once.
        c.pointer((1_000, 500), AREA, 25_620);
        assert!(c.on_mouse);
    }

    #[test]
    fn a_shaking_desk_does_not_keep_the_paw_on_the_mouse_after_a_real_movement() {
        let mut c = Controls::default();
        for i in 0..57 {
            c.pointer((i * 10, 500), AREA, 1_000 + i as u64 * 8);
        }
        assert!(c.on_mouse);
        for i in 0..10 {
            let now = 1_500 + i as u64 * 200;
            let paw = [TapKind::LeftPaw, TapKind::RightPaw][i % 2];
            c.event(paw, now);
            c.pointer((560 + i as i32 % 2, 500), AREA, now + 5);
        }
        assert!(!c.on_mouse);
    }

    #[test]
    fn aiming_takes_the_mouse_in_a_game_that_puts_the_cursor_back() {
        let mut c = Controls {
            cursor: (960, 540),
            ..Default::default()
        };
        for i in 0..100 {
            let now = 1_000 + i * 8;
            if i % 60 == 0 {
                c.event(TapKind::LeftPaw, now);
            }
            c.pointer([(972, 545), (960, 540)][i as usize % 2], AREA, now);
        }
        assert!(c.on_mouse);
    }

    #[test]
    fn any_movement_takes_the_mouse_when_nobody_types() {
        let mut c = Controls::default();
        c.event(TapKind::LeftPaw, 1_000);
        c.pointer((1, 0), AREA, 2_500);
        assert!(c.on_mouse);
    }

    #[test]
    fn quick_clicks_let_go_in_between_and_a_single_click_does_not() {
        let mut c = Controls::default();
        c.event(TapKind::MouseClick, 1_000);
        assert!((1_000..1_145).all(|now| c.clicking(now)));
        c.event(TapKind::MouseClick, 1_100);
        c.hold_button(true, 1_100);
        assert!(!c.clicking(1_100) && !c.clicking(1_139));
        assert!(c.clicked_within(1_100, 0), "the mouth stays open");
        assert!(c.clicking(1_140));
        // A click so soon after a lift gets none of its own, or the button would never go down.
        c.event(TapKind::MouseClick, 1_150);
        assert!(c.clicking(1_150));
    }

    #[test]
    fn a_paw_that_is_still_down_lifts_for_the_next_key() {
        let mut c = Controls::default();
        c.event(TapKind::LeftPaw, 1_000);
        assert!(!c.lifts(0, 1_000));
        c.event(TapKind::RightPaw, 1_050);
        assert!(!c.lifts(1, 1_050), "the other paw was up");
        c.event(TapKind::LeftPaw, 1_080);
        assert!(c.lifts(0, 1_080) && !c.lifts(0, 1_120));
        // With the right paw on the mouse, its keys are typed by the left one.
        c.on_mouse = true;
        c.mouse_at = Some(1_200);
        c.event(TapKind::RightPaw, 1_200);
        assert!(c.lifts(0, 1_200) && !c.lifts(1, 1_200));
    }

    #[test]
    fn the_paws_stay_close_to_the_keys_only_in_a_hurry() {
        let hurry = |gap: usize| {
            let mut c = Controls::default();
            for now in (0..3_000).step_by(gap) {
                c.event(TapKind::LeftPaw, now);
                c.settle(now);
            }
            let typing = c.hurry();
            c.settle(5_000);
            assert_eq!(c.hurry(), 0., "the paws rest after a pause");
            typing
        };
        assert_eq!(hurry(200), 0.);
        assert!((0.1..0.6).contains(&hurry(111)));
        assert_eq!(hurry(80), 1.);
    }

    #[test]
    fn a_held_key_keeps_the_cat_awake_but_a_lost_release_does_not_forever() {
        let mut c = Controls::default();
        c.event(TapKind::LeftPaw, 0);
        for now in (0..1_200_000).step_by(100) {
            c.settle(now);
            if now < HELD_KEY_LIMIT_MS {
                assert!(now - c.activity <= HELD_KEY_EVERY_MS);
            }
        }
        assert!(c.activity <= HELD_KEY_LIMIT_MS);
        c.event(TapKind::LeftPawUp, 1_200_000);
        c.settle(1_300_000);
        assert!(c.activity <= HELD_KEY_LIMIT_MS);
    }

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
