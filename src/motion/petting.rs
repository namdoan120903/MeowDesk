/// The smallest move that counts as a stroke, as a fraction of the cat's width.
const STROKE: f32 = 0.05;

/// Recognizes strokes over the head and pokes at the tail.
#[derive(Default)]
pub(super) struct Petting {
    last_x: Option<f32>,
    direction: f32,
    swipes: u32,
    moved_at: u64,
    pet_until: u64,
    pub shy_until: u64,
    tail_ready: u64,
}

impl Petting {
    pub fn is_petted(&self, now: u64) -> bool {
        now < self.pet_until
    }

    /// Returns when the petting ended, once.
    pub fn take_end(&mut self, now: u64) -> Option<u64> {
        if self.pet_until == 0 || now < self.pet_until {
            return None;
        }
        let end = std::mem::take(&mut self.pet_until);
        self.forget();
        Some(end)
    }

    fn forget(&mut self) {
        self.last_x = None;
        self.swipes = 0;
        self.direction = 0.;
    }

    /// Follows the cursor over the cat, with both positions as fractions of its picture.
    pub fn hover(&mut self, (x, y): (f32, f32), now: u64, tail_rest: Option<u64>, needed: u32) {
        if !(0. ..=1.).contains(&x) || !(0. ..=1.).contains(&y) {
            self.forget();
            return;
        }
        if x >= 0.72 && (0.38..=0.85).contains(&y) {
            if let Some(rest) = tail_rest.filter(|_| now >= self.tail_ready) {
                self.shy_until = now + 420;
                self.tail_ready = now + rest;
            }
            return;
        }
        if !(0.16..=0.82).contains(&x) || !(0.08..=0.62).contains(&y) {
            self.last_x = None;
            return;
        }
        if now - self.moved_at > 900 {
            self.swipes = 0;
            self.direction = 0.;
        }
        self.moved_at = now;
        let moved = x - *self.last_x.get_or_insert(x);
        if moved.abs() >= STROKE {
            if moved.signum() != self.direction {
                self.direction = moved.signum();
                self.swipes += 1;
            }
            self.last_x = Some(x);
        }
        if self.swipes >= needed {
            self.pet_until = now + 600;
        }
    }
}
