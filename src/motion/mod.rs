//! Turns input and time into the pose of one cat. All times are in milliseconds of one steady
//! clock, and every random choice comes from a seed, so a replay gives the same poses.

mod controls;
mod fish;
mod habits;
mod petting;
mod quirks;

use std::{collections::HashMap, sync::LazyLock};

pub use controls::Controls;
use fish::Fish;
use habits::{Allowed, Habits};
use petting::Petting;
use quirks::Quirks;

use crate::{
    art::{Face, Pose},
    domain::{
        catalog::{find_cat, hat_motion, HatMotion, Personality},
        types::{CatMoments, CatMood},
    },
    platform::{layout::eye_offset, Rect},
};

/// How far a goofy cat's tongue sticks out.
const BLEP: f32 = 0.92;

/// The timings of one personality.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    blink_interval_ms: [u64; 2],
    blink_duration_ms: u64,
    slow_blink_duration_ms: u64,
    ear_twitch_interval_ms: [u64; 2],
    ear_twitch_duration_ms: u64,
    tail_sway_interval_ms: [u64; 2],
    tail_sway_duration_ms: u64,
    yawn_interval_ms: [u64; 2],
    yawn_duration_ms: u64,
    sleep_after_ms: u64,
    drowsy_before_sleep_ms: u64,
    mouth_hold_ms: u64,
    pet_swipes_required: u32,
    tail_shy_cooldown_ms: u64,
}

static PROFILES: LazyLock<HashMap<Personality, Profile>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/personalities.json"))
        .expect("the embedded personalities are valid")
});

struct Rng(u64);

impl Rng {
    /// A number in the range, including both ends.
    fn between(&mut self, [low, high]: [u64; 2]) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        low + (self.0 >> 32) % (high - low + 1)
    }
}

/// Everything around the cat that changes how it behaves.
#[derive(Clone, Copy)]
pub struct View {
    /// The user is moving the cat.
    pub drag: bool,
    /// The side of a cat right next to this one: -1, 1, or 0 for none.
    pub buddy: i8,
    /// The eyes follow the cursor.
    pub follow: bool,
    /// Where the cat is on the screen, in the same units as the cursor.
    pub place: Rect,
    pub mood: CatMood,
    /// The user is deep in work, so quirks come less often.
    pub focused: bool,
}

/// What the cat is doing in this frame.
struct Doing {
    dragged: bool,
    asleep: bool,
    drowsy: bool,
    waking: bool,
    petted: bool,
    relaxed: bool,
    celebrating: bool,
    offered_fish: bool,
    eating: bool,
}

impl Doing {
    /// Being petted or fed, which every cat loves.
    fn loves_it(&self) -> bool {
        self.petted || self.offered_fish || self.eating
    }
}

pub struct Motion {
    personality: Personality,
    profile: &'static Profile,
    hat: HatMotion,
    rng: Rng,
    pose: Pose,
    habits: Habits,
    petting: Petting,
    quirks: Quirks,
    fish: Fish,
    asleep: bool,
    wake_end: u64,
    buddy: i8,
    greet_until: u64,
    was_focused: bool,
    relaxed_until: u64,
    /// How long the cat has been purring, and how long its hearts or "z" have been floating.
    purr: f32,
    effect_time: f32,
    pets: u32,
    naps: u32,
    pub animating: bool,
    /// Only the slow sleep animation is moving, so a low frame rate is enough.
    pub ambient: bool,
}

impl Motion {
    pub fn new(cat: &str, hat: Option<&str>, seed: u64, now: u64) -> Self {
        let known = find_cat(cat);
        let personality = known
            .as_ref()
            .map_or_else(Personality::default, |c| c.personality);
        let profile = &PROFILES[&personality];
        let mut rng = Rng(seed);
        let habits = Habits::new(profile, now, &mut rng);
        let mut fish = Fish::default();
        fish.schedule_surprise(now, &mut rng);
        let quirks = Quirks::new(known.and_then(|c| c.quirk), now, &mut rng);
        Self {
            personality,
            profile,
            hat: hat_motion(hat),
            rng,
            pose: Pose {
                blep: if personality == Personality::Goofy {
                    BLEP
                } else {
                    0.
                },
                ..Pose::default()
            },
            habits,
            petting: Petting::default(),
            quirks,
            fish,
            asleep: false,
            wake_end: 0,
            buddy: 0,
            greet_until: 0,
            was_focused: false,
            relaxed_until: 0,
            purr: 0.,
            effect_time: 0.,
            pets: 0,
            naps: 0,
            animating: false,
            ambient: false,
        }
    }

    /// Goes on with the nap of the cat that this one replaces, so it is not counted twice.
    pub fn resume_nap(&mut self, controls: &Controls, now: u64) {
        let idle = now.saturating_sub(controls.activity);
        self.asleep = idle >= self.profile.sleep_after_ms;
        self.pose.asleep = self.asleep;
    }

    pub fn set_hat(&mut self, hat: Option<&str>) {
        self.hat = hat_motion(hat);
    }

    /// Drops a fish onto the right side of the desk, where the user can pick it up.
    pub fn feed(&mut self, now: u64) {
        self.fish.drop_now(now);
    }

    /// Takes the fish when the point is on it. Like the other points here, it is a fraction of
    /// the picture.
    pub fn try_grab_fish(&mut self, x: f32, y: f32) -> bool {
        let grabbed = self.fish.grab(x, y);
        if grabbed {
            // The cat goes straight for the fish instead of stretching first.
            self.asleep = false;
        }
        grabbed
    }

    /// Moves the held fish. Returns true when the cat ate it.
    pub fn move_fish(&mut self, x: f32, y: f32, now: u64) -> bool {
        self.fish.drag(x, y, now)
    }

    /// Lets go of the held fish. Returns true when the cat ate it.
    pub fn release_fish(&mut self, now: u64) -> bool {
        self.fish.release(now)
    }

    pub fn hover(&mut self, x: f32, y: f32, now: u64) {
        let tail_rest = (!self.asleep).then_some(self.profile.tail_shy_cooldown_ms);
        let needed = self.profile.pet_swipes_required;
        self.petting.hover((x, y), now, tail_rest, needed);
    }

    /// What happened since the last call.
    pub fn take_moments(&mut self) -> CatMoments {
        CatMoments {
            pets: std::mem::take(&mut self.pets),
            naps: std::mem::take(&mut self.naps),
            treats: std::mem::take(&mut self.fish.eaten),
        }
    }

    /// Moves on to `now`. An infinite `dt` skips all animation, for users who asked for less.
    pub fn step(&mut self, controls: &Controls, now: u64, dt: f32, view: View) -> Pose {
        let doing = self.observe(controls, now, view);
        let idle = now - controls.activity;
        if !doing.asleep {
            self.fish.maybe_surprise(now, idle, &mut self.rng);
        }
        let fish = self.fish.step(now);
        let allowed = Allowed {
            tail: !doing.asleep && now >= self.petting.shy_until,
            yawn: !controls.fast,
            face: !doing.asleep && !doing.petted && !doing.dragged,
        };
        self.habits.step(self.profile, now, allowed, &mut self.rng);

        let reduced = dt.is_infinite();
        self.quirks
            .step(controls, now, view, &doing, reduced, &mut self.rng);
        let dt = if reduced { 1. } else { dt.clamp(0.001, 0.05) };
        let mut goal = self.goal(controls, now, view, &doing);
        self.quirks.apply(now, &doing, &mut goal);
        if let Some(gaze) = self.fish.gaze() {
            (goal.look, goal.look_y) = gaze;
        }
        let stroke = controls.stroke(now).filter(|_| !doing.dragged && !reduced);
        if let Some(up) = stroke {
            goal.wheel = if up { -2.6 } else { 1. };
        }
        goal.fish_visible = fish.is_some();
        let look = fish.unwrap_or(fish::Look::REST);
        (goal.fish_x, goal.fish_y) = (look.x, look.y);
        (goal.fish_rot, goal.fish_scale) = (look.angle, look.scale);
        self.purr = if doing.petted && !reduced {
            self.purr + dt * 28.
        } else {
            0.
        };
        self.effect_time = if (doing.petted || doing.eating || doing.asleep) && !reduced {
            self.effect_time + dt
        } else {
            0.
        };
        goal.purr = self.purr.sin() * 0.45;
        goal.vfx = self.effect_time;

        let easing = ease_pose(&mut self.pose, goal, dt);
        let active = easing
            || doing.petted
            || doing.eating
            || self.fish.is_moving()
            || controls.has_gamepad_pulse(now);
        self.ambient = doing.asleep && !active && !reduced;
        self.animating = (active || doing.asleep) && !reduced;
        self.pose
    }

    /// Finds out what the cat is doing, and starts or stops what depends on it.
    fn observe(&mut self, controls: &Controls, now: u64, view: View) -> Doing {
        let p = self.profile;
        let idle = now - controls.activity;
        let offered_fish = self.fish.is_offered();
        let eating = self.fish.is_enjoyed(now);
        let asleep = idle >= p.sleep_after_ms && !offered_fish && !eating;
        if self.asleep && !asleep {
            self.wake_end = now + 650;
        }
        self.asleep = asleep;
        if let Some(end) = self.petting.take_end(now) {
            self.habits.blink_until(end + p.slow_blink_duration_ms);
        }
        let petted = self.petting.is_petted(now) && !view.drag;
        let resting = asleep || view.drag;
        if view.buddy != 0 && self.buddy == 0 && !resting {
            self.greet_until = now + 1200;
        }
        self.buddy = view.buddy;
        if self.was_focused && view.mood == CatMood::ChillVibing && !asleep {
            self.relaxed_until = now + 1200;
        }
        self.was_focused = view.mood == CatMood::DeepFlow;
        if resting {
            self.habits.stop();
        }
        if idle == 0 || petted || controls.fast {
            self.habits.stop_yawn();
        }
        // The pose is still the one of the last frame.
        self.pets += u32::from(petted && !self.pose.petting);
        self.naps += u32::from(asleep && !self.pose.asleep);
        Doing {
            dragged: view.drag,
            asleep,
            drowsy: !resting && !petted && idle >= p.sleep_after_ms - p.drowsy_before_sleep_ms,
            waking: now < self.wake_end,
            petted,
            relaxed: now + 250 < self.greet_until
                || now < controls.relax_until
                || now < self.relaxed_until,
            celebrating: view.mood == CatMood::Celebrating,
            offered_fish,
            eating,
        }
    }

    /// The pose that the cat moves towards, without the fish and the effects.
    fn goal(&self, controls: &Controls, now: u64, view: View, doing: &Doing) -> Pose {
        let click = controls.clicking(now);
        // The user may still hold the button after the fish is gone, but the cat chews.
        let clicked = controls.clicked_within(now, self.profile.mouth_hold_ms) && !doing.eating;
        let mouth = doing.offered_fish || clicked;
        let yawn = self.habits.yawning(now);
        let blep = self.personality == Personality::Goofy
            && !controls.fast
            && !mouth
            && !yawn
            && !doing.asleep;
        let (mouse_x, mouse_y) = controls.offset;
        let (travel, travel_y) = if controls.on_mouse {
            (43. + mouse_x, 5. + mouse_y)
        } else {
            (0., 0.)
        };
        let (look, look_y) = self.gaze(controls, now, view);
        let (lift, stretch, compress) = self.posture(doing);
        let (hat_y, hat_rot, hat_scale) = self.hat_pose(doing);
        let (taps, holds) = controls.paws(now);
        let gp_mode = controls.gamepad_mode;
        let gp_buttons = if gp_mode {
            controls.gamepad_buttons(now)
        } else {
            0
        };
        let gp_paw_r = if gp_mode {
            controls.gamepad_paw_r(now)
        } else {
            [0., 0.]
        };
        let mut goal = Pose {
            face: if doing.asleep || self.habits.blinking(now) || yawn {
                Face::Closed
            } else if doing.offered_fish {
                Face::Sparkle
            } else if doing.loves_it() || doing.celebrating || doing.relaxed {
                Face::Grin
            } else if doing.drowsy {
                Face::Sleepy
            } else {
                Face::Open
            },
            keys: if gp_mode { 0 } else { holds },
            click: !gp_mode && click,
            petting: doing.petted,
            asleep: doing.asleep,
            eating: doing.eating,
            ears: if doing.petted {
                [0.; 2]
            } else {
                self.habits.ears(now)
            },
            blush: if doing.loves_it() || doing.celebrating {
                0.85
            } else {
                0.
            },
            dx: mouse_x,
            dy: mouse_y,
            travel,
            travel_y,
            look,
            look_y,
            mouth: if mouth { 1. } else { 0. },
            blep: if blep { BLEP } else { 0. },
            yawn: if yawn && !mouth { 1. } else { 0. },
            lift,
            stretch,
            compress,
            tail: if doing.asleep {
                5.
            } else if now < self.petting.shy_until {
                9.
            } else if self.habits.swaying(now) {
                -5.
            } else if doing.celebrating {
                -4.
            } else {
                0.
            },
            tail_scale: if doing.asleep { -0.22 } else { 0. },
            hat_y,
            hat_rot,
            hat_scale,
            gamepad: if gp_mode { 1. } else { 0. },
            stick: if gp_mode { controls.stick } else { [0.; 2] },
            buttons: gp_buttons,
            gp_paw_r,
            ..Pose::default()
        };
        let hurry = controls.hurry();
        for paw in 0..2 {
            let bit = 1 << paw;
            let (y, rot, squish) = if doing.dragged {
                (8., 0., 0.)
            } else if doing.waking {
                (-3., 0., 0.)
            } else if gp_mode {
                if paw == 1 && gp_buttons != 0 {
                    (2.0, -3.0, -0.09)
                } else if paw == 0
                    && (controls.stick[0].abs() > 0.25 || controls.stick[1].abs() > 0.25)
                {
                    (0.5, 0., -0.04)
                } else {
                    (0., 0., 0.)
                }
            } else if paw == 1 && click {
                (3.5, 0., -0.08)
            } else if taps & bit != 0 && controls.lifts(paw, now) {
                (2. + 0.7 * hurry, 0., -0.03)
            } else if taps & bit != 0 {
                (5., [4.5, -4.5][paw], -0.09)
            } else if paw == 0 || !controls.on_mouse {
                (2. * hurry, 0., 0.)
            } else {
                (0., 0., 0.)
            };
            goal.paw_y[paw] = y;
            goal.rot[paw] = rot;
            goal.squish[paw] = squish;
            goal.key_y[paw] = if !gp_mode && holds & bit != 0 {
                1.6
            } else {
                0.
            };
        }
        goal
    }

    /// Where the eyes look.
    fn gaze(&self, controls: &Controls, now: u64, view: View) -> (f32, f32) {
        if controls.fast || view.mood == CatMood::DeepFlow {
            return (0., 0.);
        }
        if view.mood == CatMood::JudgingDistraction {
            return (-2.5, 0.);
        }
        let (x, y) = if now < self.greet_until && view.buddy != 0 {
            (f32::from(view.buddy) * 1.5, 0.)
        } else if controls.gamepad_mode {
            if controls.stick[0].abs() > 0.1 || controls.stick[1].abs() > 0.1 {
                (controls.stick[0] * 1.6, controls.stick[1] * 0.9)
            } else {
                (0., 0.)
            }
        } else if view.follow {
            let (x, y) = eye_offset(controls.cursor, view.place);
            (f32::from(x) * 0.6, f32::from(y) * 0.4)
        } else {
            (0., 0.)
        };
        if self.personality == Personality::Curious {
            (x * 1.25, y * 1.2)
        } else {
            (x, y)
        }
    }

    /// How far the body sinks, widens and gets taller.
    fn posture(&self, doing: &Doing) -> (f32, f32, f32) {
        let lazy = self.personality == Personality::Lazy;
        if doing.dragged {
            (-4., 0., 0.)
        } else if doing.loves_it() {
            (1.2, 0.026, -0.026)
        } else if doing.asleep && lazy {
            (7., 0.06, -0.12)
        } else if doing.asleep {
            (6., 0., 0.)
        } else if doing.drowsy && lazy {
            (3., 0.03, -0.06)
        } else if doing.drowsy {
            (2., 0., 0.)
        } else if doing.waking {
            (-2., 0., 0.)
        } else {
            (0., 0., 0.)
        }
    }

    /// How far the hat moves down, turns and grows.
    fn hat_pose(&self, doing: &Doing) -> (f32, f32, f32) {
        if doing.dragged {
            return (-1., -6., 0.);
        }
        match self.hat {
            HatMotion::Droop if doing.asleep => (4., 2., 0.),
            _ if doing.asleep => (1., 3., 0.),
            HatMotion::Sway if doing.petted || doing.relaxed => (-1., 0., 0.06),
            HatMotion::Bounce if doing.celebrating => (-2., -3., 0.),
            _ => (0., 0., 0.),
        }
    }
}

/// Moves every smooth part of `pose` towards `goal` and copies the rest. Returns whether
/// anything still moves.
fn ease_pose(pose: &mut Pose, goal: Pose, dt: f32) -> bool {
    let from = std::mem::replace(pose, goal);
    let mut moving = false;
    // `value` holds the goal and becomes the next step towards it.
    let mut ease = |value: &mut f32, from: f32, speed: f32| {
        let next = from + (*value - from) * (1. - (-speed * dt).exp());
        if (next - *value).abs() >= 0.004 {
            *value = next;
            moving = true;
        }
    };
    ease(&mut pose.blush, from.blush, 12.);
    ease(&mut pose.dx, from.dx, 24.);
    ease(&mut pose.dy, from.dy, 24.);
    ease(&mut pose.travel, from.travel, 22.);
    ease(&mut pose.travel_y, from.travel_y, 22.);
    ease(&mut pose.wheel, from.wheel, 11.);
    for side in 0..2 {
        ease(&mut pose.ears[side], from.ears[side], 14.);
        ease(&mut pose.paw_y[side], from.paw_y[side], 28.);
        ease(&mut pose.rot[side], from.rot[side], 28.);
        ease(&mut pose.squish[side], from.squish[side], 28.);
        ease(&mut pose.key_y[side], from.key_y[side], 24.);
    }
    ease(&mut pose.look, from.look, 14.);
    ease(&mut pose.look_y, from.look_y, 14.);
    ease(&mut pose.mouth, from.mouth, 20.);
    ease(&mut pose.blep, from.blep, 14.);
    ease(&mut pose.yawn, from.yawn, 14.);
    ease(&mut pose.lift, from.lift, 8.);
    ease(&mut pose.tilt, from.tilt, 7.);
    ease(&mut pose.stretch, from.stretch, 8.);
    ease(&mut pose.compress, from.compress, 8.);
    ease(&mut pose.tail, from.tail, 7.);
    ease(&mut pose.tail_scale, from.tail_scale, 7.);
    ease(&mut pose.hat_y, from.hat_y, 12.);
    ease(&mut pose.hat_rot, from.hat_rot, 12.);
    ease(&mut pose.hat_scale, from.hat_scale, 12.);
    ease(&mut pose.gamepad, from.gamepad, 9.);
    ease(&mut pose.stick[0], from.stick[0], 42.);
    ease(&mut pose.stick[1], from.stick[1], 42.);
    ease(&mut pose.gp_paw_r[0], from.gp_paw_r[0], 38.);
    ease(&mut pose.gp_paw_r[1], from.gp_paw_r[1], 38.);
    moving
}
