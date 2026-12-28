use crate::platform::TapKind;

const STALE_KEYUP_SILENCE_MS: u64 = 2_000;

/// Filters OS key-repeat events and tracks which paw (left/right) owns each held key
/// so held paws lift cleanly only when the last key on that side is released.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyRepeatFilter {
    bits: [u64; 4],
    paw_bits: [u64; 4], // 0 = left paw, 1 = right paw
    last_event_ms: u64,
}

impl KeyRepeatFilter {
    pub const fn new() -> Self {
        Self {
            bits: [0; 4],
            paw_bits: [0; 4],
            last_event_ms: 0,
        }
    }

    pub fn on_key_down(&mut self, key_code: u32, now_ms: u64) -> bool {
        if self.last_event_ms > 0
            && now_ms.saturating_sub(self.last_event_ms) >= STALE_KEYUP_SILENCE_MS
        {
            self.bits = [0; 4];
            self.paw_bits = [0; 4];
        }
        self.last_event_ms = now_ms;

        let idx = (key_code & 0xFF) as usize;
        let word = idx >> 6;
        let mask = 1_u64 << (idx & 63);
        if (self.bits[word] & mask) != 0 {
            return false;
        }
        self.bits[word] |= mask;
        true
    }

    pub fn record_paw(&mut self, key_code: u32, is_right: bool) {
        let idx = (key_code & 0xFF) as usize;
        let word = idx >> 6;
        let mask = 1_u64 << (idx & 63);
        if is_right {
            self.paw_bits[word] |= mask;
        } else {
            self.paw_bits[word] &= !mask;
        }
    }

    /// Releases a key and returns `Some(TapKind::LeftPawUp | RightPawUp)` if that was
    /// the last held key on that paw's side.
    pub fn on_key_up(&mut self, key_code: u32, now_ms: u64) -> Option<TapKind> {
        self.last_event_ms = now_ms;
        let idx = (key_code & 0xFF) as usize;
        let word = idx >> 6;
        let mask = 1_u64 << (idx & 63);
        if (self.bits[word] & mask) == 0 {
            return None;
        }
        let was_right = (self.paw_bits[word] & mask) != 0;
        self.bits[word] &= !mask;
        self.paw_bits[word] &= !mask;

        let mut still_held = false;
        for w in 0..4 {
            let held_on_side = if was_right {
                self.bits[w] & self.paw_bits[w]
            } else {
                self.bits[w] & !self.paw_bits[w]
            };
            if held_on_side != 0 {
                still_held = true;
                break;
            }
        }
        if still_held {
            None
        } else if was_right {
            Some(TapKind::RightPawUp)
        } else {
            Some(TapKind::LeftPawUp)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_key_hold_repeats_and_auto_clears_after_2s_swallowed_keyup() {
        let mut filter = KeyRepeatFilter::new();
        assert!(filter.on_key_down(0x41, 100));
        assert!(!filter.on_key_down(0x41, 130));
        assert!(!filter.on_key_down(0x41, 160));
        assert!(filter.on_key_down(0x42, 175));

        filter.on_key_up(0x41, 200);
        assert!(filter.on_key_down(0x41, 220));

        assert!(
            filter.on_key_down(0x41, 2_500),
            "2s idle silence must clear stale key-down bit after swallowed key-up"
        );
    }
}
