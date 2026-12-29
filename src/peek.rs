//! Holding Ctrl over a cat fades it, so the user can read and click what is behind it.

/// Shorter presses are usually keyboard shortcuts such as Ctrl+C.
const HOLD_MS: u64 = 250;
const FADED: f32 = 0.18;
const FADE_SECS: f32 = 0.12;

#[derive(Default)]
pub struct Peek {
    held_since: Option<u64>,
}

impl Peek {
    /// Whether Ctrl has been held long enough to fade the cat under the cursor.
    pub fn update(&mut self, ctrl_held: bool, now_ms: u64) -> bool {
        if !ctrl_held {
            self.held_since = None;
            return false;
        }
        now_ms - *self.held_since.get_or_insert(now_ms) >= HOLD_MS
    }
}

/// Opacity of one cat window, from `FADED` to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade(f32);

impl Default for Fade {
    fn default() -> Self {
        Self(1.)
    }
}

impl Fade {
    /// Moves toward the wanted opacity. Returns true while it is still changing.
    pub fn step(&mut self, faded: bool, dt: f32) -> bool {
        let target = if faded { FADED } else { 1. };
        let most = dt / FADE_SECS;
        self.0 += (target - self.0).clamp(-most, most);
        self.0 != target
    }

    pub fn alpha(self) -> u8 {
        (self.0 * 255.).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_do_not_fade_but_a_long_hold_does() {
        let mut peek = Peek::default();
        assert!(!peek.update(true, 1000));
        assert!(!peek.update(true, 1200));
        assert!(!peek.update(false, 1210));
        assert!(!peek.update(true, 1300));
        assert!(peek.update(true, 1550));
        assert!(!peek.update(false, 1560));
    }

    #[test]
    fn fade_reaches_both_ends_and_stops() {
        let mut fade = Fade::default();
        assert!(!fade.step(false, 0.016));
        assert!(fade.step(true, 0.016));
        while fade.step(true, 0.016) {}
        assert_eq!(fade.alpha(), 46);
        assert!(!fade.step(false, f32::INFINITY));
        assert_eq!(fade.alpha(), 255);
    }
}
