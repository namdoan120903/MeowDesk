//! What all three input hooks have in common: which paw a key belongs to, and the numbers that
//! the hook threads share with the window thread.

#[cfg(target_os = "windows")]
use std::sync::atomic::AtomicU8;
use std::sync::{
    atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering},
    mpsc::SyncSender,
};
use std::time::Instant;

#[cfg(target_os = "windows")]
use super::GamepadState;
use super::TapKind;
use crate::domain::types::InputDelta;

/// A key that is still down after this long without any key event was released unseen, for
/// example on the lock screen.
const STALE_KEY_MS: u64 = 2_000;
/// Paws cannot visibly click or scroll faster than about 30 times a second.
const MOUSE_TAP_GAP_MS: u64 = 33;
/// A longer step is a jump to another monitor and not a movement of the hand.
const MAX_STEP_PX: u32 = 800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Paw {
    Left,
    Right,
}

/// A set of key codes below 256.
#[derive(Clone, Copy, Debug, Default)]
struct KeySet([u64; 4]);

impl KeySet {
    fn place(key: u32) -> (usize, u64) {
        let key = (key & 0xFF) as usize;
        (key >> 6, 1 << (key & 63))
    }

    /// Returns false when the key was already in the set.
    fn insert(&mut self, key: u32) -> bool {
        let (word, bit) = Self::place(key);
        let is_new = self.0[word] & bit == 0;
        self.0[word] |= bit;
        is_new
    }

    /// Returns whether the key was in the set.
    fn remove(&mut self, key: u32) -> bool {
        let (word, bit) = Self::place(key);
        let was_in = self.0[word] & bit != 0;
        self.0[word] &= !bit;
        was_in
    }

    fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }
}

/// Turns key events into taps. It ignores the repeats of a held key, and lifts a paw only when
/// the last key under it is released.
#[derive(Debug)]
pub(super) struct KeyTracker {
    left: KeySet,
    right: KeySet,
    /// Whether the left and the right paw had keys that were forgotten. They may still come up.
    forgotten: [bool; 2],
    last_event_ms: u64,
    /// The paw for the next key in the middle, such as space.
    next: Paw,
}

impl KeyTracker {
    pub const fn new() -> Self {
        Self {
            left: KeySet([0; 4]),
            right: KeySet([0; 4]),
            forgotten: [false; 2],
            last_event_ms: 0,
            next: Paw::Left,
        }
    }

    /// Returns `None` for a repeat. `paw` is `None` for keys that both paws take in turn.
    pub fn press(&mut self, key: u32, paw: Option<Paw>, now_ms: u64) -> Option<TapKind> {
        if now_ms.saturating_sub(self.last_event_ms) >= STALE_KEY_MS {
            self.forgotten[0] |= !self.left.is_empty();
            self.forgotten[1] |= !self.right.is_empty();
            self.left = KeySet::default();
            self.right = KeySet::default();
        }
        self.last_event_ms = now_ms;
        if self.is_held(key) {
            return None;
        }
        let paw = paw.unwrap_or_else(|| {
            let other = match self.next {
                Paw::Left => Paw::Right,
                Paw::Right => Paw::Left,
            };
            std::mem::replace(&mut self.next, other)
        });
        match paw {
            Paw::Left => {
                self.left.insert(key);
                Some(TapKind::LeftPaw)
            }
            Paw::Right => {
                self.right.insert(key);
                Some(TapKind::RightPaw)
            }
        }
    }

    /// Returns the paw to lift, if no other key keeps it down.
    pub fn release(&mut self, key: u32, now_ms: u64) -> Option<TapKind> {
        self.last_event_ms = now_ms;
        let was_left = self.left.remove(key);
        let was_right = !was_left && self.right.remove(key);
        // A key that is in neither set may be one that was held for long and forgotten.
        let is_lost = !was_left && !was_right;
        if self.left.is_empty() && (was_left || is_lost && self.forgotten[0]) {
            self.forgotten[0] = false;
            Some(TapKind::LeftPawUp)
        } else if self.right.is_empty() && (was_right || is_lost && self.forgotten[1]) {
            self.forgotten[1] = false;
            Some(TapKind::RightPawUp)
        } else {
            None
        }
    }

    fn is_held(&self, key: u32) -> bool {
        let (word, bit) = KeySet::place(key);
        (self.left.0[word] | self.right.0[word]) & bit != 0
    }
}

/// Written by the hook threads and read by the window thread.
pub(super) struct SharedInput {
    clock: Instant,
    taps: SyncSender<TapKind>,
    last_mouse_tap_ms: AtomicU64,
    keys: AtomicU32,
    clicks: AtomicU32,
    /// All clicks since the start.
    #[cfg(target_os = "linux")]
    presses: AtomicU32,
    scroll_ticks: AtomicU32,
    mouse_distance_px: AtomicU32,
    cursor: [AtomicI32; 2],
    /// Where the cursor was when the distance was last counted.
    counted: [AtomicI32; 2],
    right_clicks: AtomicU32,
    right_click: [AtomicI32; 2],
    /// Packed `GamepadState` without `pressed`: stick_x (i16), stick_y (i16), buttons (u8),
    /// flags (u8: bit0 connected, bit1 active), revision (u16).
    #[cfg(target_os = "windows")]
    gamepad: AtomicU64,
    /// Newly pressed face buttons latched until the window thread reads them.
    #[cfg(target_os = "windows")]
    gamepad_pressed: AtomicU8,
}

fn pair((x, y): (i32, i32)) -> [AtomicI32; 2] {
    [AtomicI32::new(x), AtomicI32::new(y)]
}

fn store(to: &[AtomicI32; 2], (x, y): (i32, i32)) {
    to[0].store(x, Ordering::Relaxed);
    to[1].store(y, Ordering::Relaxed);
}

fn load(from: &[AtomicI32; 2]) -> (i32, i32) {
    (
        from[0].load(Ordering::Relaxed),
        from[1].load(Ordering::Relaxed),
    )
}

impl SharedInput {
    pub fn new(taps: SyncSender<TapKind>, cursor: (i32, i32)) -> Self {
        Self {
            clock: Instant::now(),
            taps,
            last_mouse_tap_ms: AtomicU64::new(0),
            keys: AtomicU32::new(0),
            clicks: AtomicU32::new(0),
            #[cfg(target_os = "linux")]
            presses: AtomicU32::new(0),
            scroll_ticks: AtomicU32::new(0),
            mouse_distance_px: AtomicU32::new(0),
            cursor: pair(cursor),
            counted: pair(cursor),
            right_clicks: AtomicU32::new(0),
            right_click: pair((0, 0)),
            #[cfg(target_os = "windows")]
            gamepad: AtomicU64::new(0),
            #[cfg(target_os = "windows")]
            gamepad_pressed: AtomicU8::new(0),
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    // For the hook threads. The ones that return a `bool` tell whether there is something new
    // to show.

    pub fn key_pressed(&self, tap: TapKind) {
        self.keys.fetch_add(1, Ordering::Relaxed);
        self.send(tap);
    }

    pub fn key_released(&self, lift: TapKind) {
        self.send(lift);
    }

    pub fn clicked(&self) -> bool {
        self.clicks.fetch_add(1, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        self.presses.fetch_add(1, Ordering::Relaxed);
        self.mouse_tap(TapKind::MouseClick)
    }

    pub fn right_clicked(&self, at: (i32, i32)) {
        self.right_click_was_at(at);
        self.clicked();
    }

    /// Tells where a right-click was that is counted elsewhere.
    pub fn right_click_was_at(&self, at: (i32, i32)) {
        store(&self.right_click, at);
        self.right_clicks.fetch_add(1, Ordering::Release);
    }

    pub fn scrolled(&self) -> bool {
        self.scroll_ticks.fetch_add(1, Ordering::Relaxed);
        self.mouse_tap(TapKind::Scroll)
    }

    pub fn moved_to(&self, at: (i32, i32)) -> bool {
        store(&self.cursor, at);
        let x = self.counted[0].swap(at.0, Ordering::Relaxed);
        let y = self.counted[1].swap(at.1, Ordering::Relaxed);
        let step = at.0.abs_diff(x).saturating_add(at.1.abs_diff(y));
        self.mouse_distance_px
            .fetch_add(step.min(MAX_STEP_PX), Ordering::Relaxed);
        step > 0
    }

    fn mouse_tap(&self, tap: TapKind) -> bool {
        let now = self.now_ms();
        let last = self.last_mouse_tap_ms.load(Ordering::Relaxed);
        let due = now.saturating_sub(last) >= MOUSE_TAP_GAP_MS;
        if due {
            self.last_mouse_tap_ms.store(now, Ordering::Relaxed);
            self.send(tap);
        }
        due
    }

    fn send(&self, tap: TapKind) {
        // The queue is only full while the window thread is stuck. A lost tap is harmless.
        let _ = self.taps.try_send(tap);
    }

    // For the window thread

    /// Everything since the last call.
    pub fn drain_delta(&self) -> InputDelta {
        let take = |count: &AtomicU32| count.swap(0, Ordering::Relaxed);
        InputDelta {
            keys: take(&self.keys),
            clicks: take(&self.clicks),
            scroll_ticks: take(&self.scroll_ticks),
            mouse_distance_px: take(&self.mouse_distance_px),
        }
    }

    /// Changes what `cursor` returns, without counting a distance.
    #[cfg(target_os = "windows")]
    pub fn set_cursor(&self, at: (i32, i32)) {
        store(&self.cursor, at);
    }

    /// Starts counting the distance from here.
    #[cfg(target_os = "linux")]
    pub fn start_at(&self, at: (i32, i32)) {
        store(&self.cursor, at);
        store(&self.counted, at);
    }

    /// How many clicks there were since the start.
    #[cfg(target_os = "linux")]
    pub fn presses(&self) -> u32 {
        self.presses.load(Ordering::Relaxed)
    }

    pub fn cursor(&self) -> (i32, i32) {
        load(&self.cursor)
    }

    /// How many right-clicks there were, and where the last one was.
    pub fn last_right_click(&self) -> (u32, (i32, i32)) {
        let count = self.right_clicks.load(Ordering::Acquire);
        (count, load(&self.right_click))
    }

    #[cfg(target_os = "windows")]
    pub fn set_gamepad(
        &self,
        stick: [f32; 2],
        buttons: u8,
        newly_pressed: u8,
        active: bool,
        connected: bool,
        bump_activity: u32,
    ) {
        if newly_pressed != 0 {
            self.gamepad_pressed
                .fetch_or(newly_pressed, Ordering::Relaxed);
        }
        if bump_activity > 0 {
            self.keys.fetch_add(bump_activity, Ordering::Relaxed);
        }
        let prev = self.gamepad.load(Ordering::Relaxed);
        let revision = ((prev >> 48) as u16).wrapping_add(1);
        let sx = (stick[0].clamp(-1., 1.) * 10_000.).round() as i16 as u16 as u64;
        let sy = (stick[1].clamp(-1., 1.) * 10_000.).round() as i16 as u16 as u64;
        let flags = u64::from(connected) | (u64::from(active) << 1);
        let packed = sx
            | (sy << 16)
            | (u64::from(buttons) << 32)
            | (flags << 40)
            | (u64::from(revision) << 48);
        self.gamepad.store(packed, Ordering::Release);
    }

    #[cfg(target_os = "windows")]
    pub fn gamepad_state(&self) -> GamepadState {
        let packed = self.gamepad.load(Ordering::Acquire);
        let sx = (packed & 0xFFFF) as u16 as i16 as f32 / 10_000.;
        let sy = ((packed >> 16) & 0xFFFF) as u16 as i16 as f32 / 10_000.;
        let buttons = ((packed >> 32) & 0xFF) as u8;
        let flags = ((packed >> 40) & 0xFF) as u8;
        let revision = (packed >> 48) as u16;
        let pressed = self.gamepad_pressed.swap(0, Ordering::Relaxed);
        GamepadState {
            stick: [sx, sy],
            buttons,
            pressed,
            connected: flags & 1 != 0,
            active: flags & 2 != 0,
            revision,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn repeats_are_ignored_until_the_key_was_released_or_forgotten() {
        let (mut keys, left) = (KeyTracker::new(), Some(Paw::Left));
        assert_eq!(keys.press(65, left, 100), Some(TapKind::LeftPaw));
        assert_eq!(keys.press(65, left, 130), None);
        assert_eq!(keys.press(66, left, 175), Some(TapKind::LeftPaw));

        assert_eq!(keys.release(65, 200), None, "the other key is still down");
        assert_eq!(keys.press(65, left, 220), Some(TapKind::LeftPaw));
        // Its release was never seen.
        assert_eq!(keys.press(65, left, 2_500), Some(TapKind::LeftPaw));
        assert_eq!(keys.release(65, 2_600), Some(TapKind::LeftPawUp));
        assert_eq!(keys.release(65, 2_700), None);
    }

    #[test]
    fn a_forgotten_key_still_lifts_its_paw() {
        let mut keys = KeyTracker::new();
        assert_eq!(keys.press(87, Some(Paw::Left), 0), Some(TapKind::LeftPaw));
        let right = Some(Paw::Right);
        assert_eq!(keys.press(74, right, 3_000), Some(TapKind::RightPaw));
        assert_eq!(keys.release(74, 3_050), Some(TapKind::RightPawUp));
        assert_eq!(keys.release(87, 3_500), Some(TapKind::LeftPawUp));
        assert_eq!(keys.release(87, 3_600), None);
    }

    #[test]
    fn both_paws_take_turns_on_keys_in_the_middle() {
        let mut keys = KeyTracker::new();
        assert_eq!(keys.press(32, None, 0), Some(TapKind::LeftPaw));
        assert_eq!(keys.release(32, 10), Some(TapKind::LeftPawUp));
        assert_eq!(keys.press(32, None, 20), Some(TapKind::RightPaw));
        assert_eq!(keys.release(32, 30), Some(TapKind::RightPawUp));
    }

    #[test]
    fn every_key_is_a_tap_but_the_mouse_is_slowed_down() {
        let (sender, taps) = sync_channel(16);
        let input = SharedInput::new(sender, (10, 10));
        input.last_mouse_tap_ms.store(0, Ordering::Relaxed);
        for _ in 0..3 {
            input.key_pressed(TapKind::LeftPaw);
        }
        assert_eq!(taps.try_iter().count(), 3);

        input.right_clicked((5, 6));
        input.scrolled();
        assert!(taps.try_iter().count() <= 1);
        assert_eq!(input.last_right_click(), (1, (5, 6)));

        assert!(!input.moved_to((10, 10)));
        assert!(input.moved_to((13, 6)));
        assert_eq!(input.cursor(), (13, 6));
        let delta = input.drain_delta();
        assert_eq!((delta.keys, delta.clicks, delta.scroll_ticks), (3, 1, 1));
        assert_eq!(delta.mouse_distance_px, 7);
        assert_eq!(input.drain_delta(), InputDelta::default());
    }
}
