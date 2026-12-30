use super::Rng;
use crate::art::{ART_H, ART_W};

/// The middle of every cat's mouth, in art units.
const MOUTH: (f32, f32) = (114., 76.);
/// Where a dropped fish comes to rest.
const FLOOR: (f32, f32) = (206., 112.);
const SIZE: f32 = 0.88;

/// Where a dropped fish appears.
const SKY: (f32, f32) = (208., 18.);
/// From the sky to the first touch of the floor.
const FALL_MS: f32 = 480.;
const APPEAR_MS: f32 = 140.;
/// The speed that is left after each touch of the floor.
const BOUNCE: f32 = 0.36;
const BOUNCES: i32 = 2;
const CHOMP_MS: f32 = 280.;
const HAPPY_MS: u64 = 1_600;
/// A fish that nobody picks up disappears after this.
const STAYS_MS: u64 = 30_000;
/// How often a fish drops by itself while the user is working.
const SURPRISE_MS: [u64; 2] = [480_000, 720_000];
const WORKING_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, Default)]
enum State {
    #[default]
    None,
    Falling {
        start: u64,
    },
    OnGround {
        since: u64,
    },
    Held {
        at: (f32, f32),
    },
    Chomping {
        start: u64,
        from: (f32, f32),
    },
}

/// How a visible fish is drawn, in art units and degrees.
#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub scale: f32,
}

impl Look {
    pub const REST: Self = Self {
        x: FLOOR.0,
        y: FLOOR.1,
        angle: 0.,
        scale: SIZE,
    };
}

/// The treat that the user drags into the cat's mouth.
#[derive(Default)]
pub(super) struct Fish {
    state: State,
    /// Where it was drawn last, which is where the user sees it.
    drawn: (f32, f32),
    happy_until: u64,
    next_surprise: u64,
    pub eaten: u32,
}

fn to_mouth((x, y): (f32, f32)) -> f32 {
    (x - MOUTH.0).hypot(y - MOUTH.1)
}

/// How far an effect that takes `length` has come, from 0 to 1.
fn progress(now: u64, start: u64, length: f32) -> f32 {
    (now.saturating_sub(start) as f32 / length).clamp(0., 1.)
}

/// How high the fish is after `time`, from 1 in the sky to 0 on the floor. It falls faster and
/// faster, and each bounce is lower and shorter. `None` once it lies still.
fn height(time: f32) -> Option<f32> {
    if time < FALL_MS {
        return Some(1. - (time / FALL_MS).powi(2));
    }
    let mut left = time - FALL_MS;
    for bounce in 1..=BOUNCES {
        let speed = BOUNCE.powi(bounce);
        let length = 2. * FALL_MS * speed;
        if left < length {
            let u = left / length;
            return Some(4. * u * (1. - u) * speed * speed);
        }
        left -= length;
    }
    None
}

impl Fish {
    pub fn schedule_surprise(&mut self, now: u64, rng: &mut Rng) {
        self.next_surprise = now + rng.between(SURPRISE_MS);
    }

    /// Drops a fish. One that lies there already hops instead, and one in the air falls on.
    pub fn drop_now(&mut self, now: u64) {
        let start = match self.state {
            State::None => now,
            State::OnGround { .. } => now.saturating_sub(FALL_MS as u64),
            State::Falling { .. } | State::Held { .. } | State::Chomping { .. } => return,
        };
        self.state = State::Falling { start };
    }

    /// Now and then drops a fish while the user is working.
    pub fn maybe_surprise(&mut self, now: u64, idle: u64, rng: &mut Rng) {
        if matches!(self.state, State::None) && now >= self.next_surprise && idle < WORKING_MS {
            self.drop_now(now);
            self.schedule_surprise(now, rng);
        }
    }

    /// Whether it needs smooth frames.
    pub fn is_moving(&self) -> bool {
        !matches!(self.state, State::None | State::OnGround { .. })
    }

    /// The cat opens its mouth for a fish that comes closer.
    pub fn is_offered(&self) -> bool {
        matches!(self.state, State::Held { .. } | State::Chomping { .. })
    }

    /// Where the eyes turn to see the fish, or `None` when nobody offers one.
    pub fn gaze(&self) -> Option<(f32, f32)> {
        let State::Held { at: (x, y) } = self.state else {
            return None;
        };
        // Relative to the middle between the eyes.
        let (dx, dy) = ((x - 114.) / 22., (y - 66.) / 18.);
        Some((dx.clamp(-3., 3.), dy.clamp(-1.6, 1.6)))
    }

    /// The cat still enjoys the last fish.
    pub fn is_enjoyed(&self, now: u64) -> bool {
        now < self.happy_until
    }

    /// Takes the fish when the point is on it. All points are fractions of the picture.
    pub fn grab(&mut self, x: f32, y: f32) -> bool {
        if !matches!(self.state, State::Falling { .. } | State::OnGround { .. }) {
            return false;
        }
        let at = (x * ART_W, y * ART_H);
        let near = (at.0 - self.drawn.0).hypot(at.1 - self.drawn.1) <= 28.;
        if near {
            self.state = State::Held { at };
        }
        near
    }

    /// Returns true when the cat ate the fish.
    pub fn drag(&mut self, x: f32, y: f32, now: u64) -> bool {
        if !matches!(self.state, State::Held { .. }) {
            return false;
        }
        let at = ((x * ART_W).clamp(16., 206.), (y * ART_H).clamp(12., 114.));
        let reached = to_mouth(at) <= 22.;
        if reached {
            self.eat(at, now);
        } else {
            self.state = State::Held { at };
        }
        reached
    }

    /// Lets go of the fish. Returns true when the cat was close enough to eat it.
    pub fn release(&mut self, now: u64) -> bool {
        let State::Held { at } = self.state else {
            return false;
        };
        let reached = to_mouth(at) <= 32.;
        if reached {
            self.eat(at, now);
        } else {
            self.state = State::OnGround { since: now };
        }
        reached
    }

    fn eat(&mut self, from: (f32, f32), now: u64) {
        self.state = State::Chomping { start: now, from };
        self.happy_until = now + HAPPY_MS;
        self.eaten = self.eaten.saturating_add(1);
    }

    /// Moves on to `now`. Returns `None` while there is no fish.
    pub fn step(&mut self, now: u64) -> Option<Look> {
        let look = match self.state {
            State::None => None,
            State::Falling { start } => {
                let time = now.saturating_sub(start) as f32;
                let height = height(time).unwrap_or_else(|| {
                    self.state = State::OnGround { since: now };
                    0.
                });
                let u = progress(now, start, FALL_MS);
                let appeared = progress(now, start, APPEAR_MS);
                Some(Look {
                    x: SKY.0 + (FLOOR.0 - SKY.0) * u,
                    y: FLOOR.1 - height * (FLOOR.1 - SKY.1),
                    angle: -18. * (1. - u),
                    scale: SIZE * (0.4 + 0.6 * appeared * (2. - appeared)),
                })
            }
            State::OnGround { since } => {
                if now.saturating_sub(since) >= STAYS_MS {
                    self.state = State::None;
                    None
                } else {
                    // It lies still, so that it does not distract from work.
                    Some(Look::REST)
                }
            }
            State::Held { at: (x, y) } => Some(Look {
                x,
                y,
                angle: -12.,
                scale: 1.15,
            }),
            State::Chomping { start, from } => {
                let u = progress(now, start, CHOMP_MS);
                if u >= 1. {
                    self.state = State::None;
                    None
                } else {
                    Some(Look {
                        x: from.0 + (MOUTH.0 - from.0) * u,
                        y: from.1 + (MOUTH.1 - from.1) * u,
                        angle: -15. + u * 25.,
                        scale: (1. - u) * 1.1,
                    })
                }
            }
        };
        let Look { x, y, .. } = look.unwrap_or(Look::REST);
        self.drawn = (x, y);
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_fish_lands_without_jumps() {
        let mut fish = Fish::default();
        fish.drop_now(1_000);
        let mut last = fish.step(1_000).unwrap();
        assert_eq!((last.x, last.y), SKY);
        let mut now = 1_000;
        while fish.is_moving() {
            now += 10;
            // Clicking again and again changes nothing while it falls.
            fish.drop_now(now);
            let look = fish.step(now).unwrap();
            assert!((look.y - last.y).abs() < 4.5, "{last:?} to {look:?}");
            last = look;
        }
        assert!(now < 2_200);
        assert_eq!((last.x, last.y), FLOOR);
    }

    #[test]
    fn a_fish_on_the_floor_hops_when_dropped_again() {
        let mut fish = Fish::default();
        fish.drop_now(0);
        fish.step(5_000);
        fish.drop_now(5_000);
        let hop: Vec<_> = (5_000..6_000)
            .step_by(10)
            .map(|now| FLOOR.1 - fish.step(now).unwrap().y)
            .collect();
        let highest = hop.iter().copied().fold(0., f32::max);
        assert!(hop[0].abs() < 0.1);
        assert!((5. ..20.).contains(&highest), "{highest}");
        assert!(!fish.is_moving());
    }
}
