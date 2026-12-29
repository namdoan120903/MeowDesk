use std::f32::consts::PI;

use super::Rng;
use crate::art::{ART_H, ART_W};

/// The middle of every cat's mouth, in art units.
const MOUTH: (f32, f32) = (114., 76.);
/// Where a dropped fish comes to rest.
const FLOOR: (f32, f32) = (206., 112.);
const SIZE: f32 = 0.88;

const FALL_MS: f32 = 550.;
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

impl Fish {
    pub fn schedule_surprise(&mut self, now: u64, rng: &mut Rng) {
        self.next_surprise = now + rng.between(SURPRISE_MS);
    }

    pub fn drop_now(&mut self, now: u64) {
        self.state = State::Falling { start: now };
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
                let u = progress(now, start, FALL_MS);
                if u >= 1. {
                    self.state = State::OnGround { since: now };
                }
                // Falls faster and faster, then bounces a little.
                let fallen = if u < 0.8 {
                    let s = u / 0.8;
                    s * s
                } else {
                    let bounce = (u - 0.8) / 0.2;
                    1. - (bounce * PI).sin() * 0.09
                };
                Some(Look {
                    x: 208. - u * 2.,
                    y: 18. + fallen * 94.,
                    angle: -18. * (1. - u),
                    scale: SIZE,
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
