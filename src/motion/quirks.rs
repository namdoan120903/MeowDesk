//! The one thing that each cat does in its own way. Quirks are small and rare on purpose, so
//! that they stay a nice surprise and never pull the user away from work.

use super::{Controls, Doing, Rng, View, BLEP};
use crate::{
    art::{Face, Pose},
    domain::catalog::Quirk,
};

/// How long Oreo waits after the last input before it plays with the mouse.
const BORED_MS: u64 = 4_000;
/// How long Shadow pretends not to like being petted.
const PROUD_MS: u64 = 2_200;
/// How long Pudding keeps glowing after being petted.
const GLOW_MS: u64 = 2_500;

/// A cat that was asleep, held or petted stays calm for this long afterwards.
const REST_MS: u64 = 20_000;
/// How much rarer quirks are while the user is deep in work.
const FOCUS_FACTOR: u64 = 3;

/// How often a quirk may come by itself, and how long it takes. The others are reactions.
fn timing(quirk: Quirk) -> Option<([u64; 2], u64)> {
    match quirk {
        Quirk::TiltHead => Some(([60_000, 120_000], 2_200)),
        Quirk::Stalk => Some(([45_000, 90_000], 2_600)),
        Quirk::PokeMouse => Some(([60_000, 120_000], 3_600)),
        Quirk::DozeOff => Some(([120_000, 240_000], 3_000)),
        Quirk::PlayCool | Quirk::SleepBlep | Quirk::Melt => None,
    }
}

/// Goes from 0 to 1 between two ages, with a soft start and end.
fn glide(age: u64, from: u64, to: u64) -> f32 {
    let u = (age.saturating_sub(from) as f32 / (to - from) as f32).min(1.);
    u * u * (3. - 2. * u)
}

pub(super) struct Quirks {
    quirk: Option<Quirk>,
    /// The earliest time for the next one.
    next: u64,
    started: Option<u64>,
    /// The side it tilts to: -1 or 1.
    side: f32,
    petted_since: Option<u64>,
    glow_until: u64,
}

impl Quirks {
    pub fn new(quirk: Option<Quirk>, now: u64, rng: &mut Rng) -> Self {
        let wait = quirk
            .and_then(timing)
            .map_or(0, |(every, _)| rng.between(every));
        Self {
            quirk,
            next: now + wait,
            started: None,
            side: 1.,
            petted_since: None,
            glow_until: 0,
        }
    }

    /// Starts and ends the quirk. `reduced` is for users who asked for less animation.
    pub fn step(
        &mut self,
        controls: &Controls,
        now: u64,
        view: View,
        doing: &Doing,
        reduced: bool,
        rng: &mut Rng,
    ) {
        if doing.petted {
            // A wagging tail would jump from side to side without animation.
            if !reduced {
                self.petted_since.get_or_insert(now);
            }
            self.glow_until = now + GLOW_MS;
        } else {
            self.petted_since = None;
        }

        let Some((quirk, (every, length))) = self.quirk.and_then(|q| Some((q, timing(q)?))) else {
            return;
        };
        let idle = now - controls.activity;
        let calm = !(reduced
            || doing.dragged
            || doing.asleep
            || doing.drowsy
            || doing.waking
            || doing.celebrating
            || doing.loves_it());
        if !calm {
            self.next = self.next.max(now + REST_MS);
        }
        let may_go_on = calm
            && match quirk {
                Quirk::PokeMouse => !controls.gamepad_mode && idle >= BORED_MS,
                Quirk::Stalk => !controls.gamepad_mode && !controls.typing(),
                _ => true,
            };
        if self.started.is_some_and(|at| now >= at + length) || !may_go_on {
            self.started = None;
        }
        let fits = match quirk {
            Quirk::TiltHead => !controls.fast && !doing.relaxed,
            Quirk::Stalk => view.follow && controls.moved_within(now, 800),
            Quirk::PokeMouse => idle < BORED_MS + 6_000,
            Quirk::DozeOff => controls.fast,
            Quirk::PlayCool | Quirk::SleepBlep | Quirk::Melt => false,
        };
        if self.started.is_none() && may_go_on && fits && now >= self.next {
            self.started = Some(now);
            let rarer = if view.focused { FOCUS_FACTOR } else { 1 };
            self.next = now + length + rng.between(every) * rarer;
            self.side = [-1., 1.][rng.between([0, 1]) as usize];
        }
    }

    /// Changes the pose that the cat moves towards.
    pub fn apply(&self, now: u64, doing: &Doing, goal: &mut Pose) {
        let Some(quirk) = self.quirk else {
            return;
        };
        match quirk {
            Quirk::SleepBlep if doing.asleep => goal.blep = BLEP,
            // Wakes up with a small start.
            Quirk::SleepBlep if doing.waking => goal.lift = -4.,
            // Nobody plays cool in front of a fish.
            Quirk::PlayCool if !doing.offered_fish && !doing.eating => {
                if self.petted_since.is_some_and(|at| now < at + PROUD_MS) {
                    goal.face = Face::Open;
                    (goal.look, goal.look_y) = (-3., -1.);
                    goal.tilt = -2.5;
                    // The tail gives it away.
                    goal.tail = if (now / 420).is_multiple_of(2) {
                        -7.
                    } else {
                        4.
                    };
                }
            }
            Quirk::Melt if now < self.glow_until && !doing.asleep && !doing.dragged => {
                goal.ears = [-4., 4.];
                goal.blush = 1.;
            }
            _ => {}
        }
        let (Some(start), Some((_, length))) = (self.started, timing(quirk)) else {
            return;
        };
        let age = now.saturating_sub(start);
        // Leaves time to move back before the end.
        let holds = age + 350 < length;
        match quirk {
            Quirk::TiltHead if holds => goal.tilt = self.side * 6.,
            Quirk::Stalk => {
                // Keeps its eyes on the cursor all the time.
                goal.look = (goal.look * 1.5).clamp(-3.5, 3.5);
                match age {
                    // Crouches, wiggles, and hops up a little.
                    0..=1_899 => {
                        (goal.lift, goal.stretch, goal.compress) = (5., 0.02, -0.04);
                        if age >= 900 {
                            let left = ((age - 900) / 330).is_multiple_of(2);
                            (goal.tilt, goal.tail) = if left { (-2.4, 6.) } else { (2.4, -6.) };
                        }
                    }
                    1_900..=2_249 => (goal.lift, goal.compress) = (-3., 0.01),
                    _ => {}
                }
            }
            Quirk::PokeMouse => {
                // Reaches over slowly, gives the mouse two soft pushes, and goes back. The user
                // is likely to be reading now, so nothing here may be sudden.
                let reach = glide(age, 0, 900) - glide(age, 2_700, length);
                let push =
                    |from| 5. * (glide(age, from, from + 350) - glide(age, from + 350, from + 700));
                let push = push(1_100) + push(1_950);
                if goal.travel == 0. {
                    goal.travel = (43. + goal.dx) * reach;
                    goal.travel_y = (5. + goal.dy) * reach;
                }
                goal.travel += push;
                goal.dx += push;
                // From wherever the eyes look now, which may be the pointer.
                goal.look += (3. - goal.look) * reach;
                goal.look_y += (1.6 - goal.look_y) * reach;
            }
            Quirk::DozeOff => {
                // Nods off slowly, then catches itself.
                let (face, lift) = match age {
                    0..=799 => (Face::Sleepy, 2.),
                    800..=2_199 => (Face::Closed, 6.),
                    _ => (Face::Open, -1.5),
                };
                (goal.face, goal.lift) = (face, lift);
            }
            _ => {}
        }
    }
}
