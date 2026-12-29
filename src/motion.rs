//! Input transitions from companionStore and MiniDeskStage, in monotonic milliseconds.
use crate::{
    art::Pose,
    domain::types::CatMood,
    platform::{
        layout::screen_mouse_offset,
        Rect, TapKind,
    },
};
#[derive(Default)]
pub struct Controls {
    down: [Option<u64>; 2],
    held: [bool; 2],
    mouse_at: Option<u64>,
    on_mouse: bool,
    click_end: Option<u64>,
    pub activity: u64,
    pub cursor: (i32, i32),
    offset: (i8, i8),
    recent: std::collections::VecDeque<u64>,
    burst: u32,
    fast: bool,
    relax_until: u64,
}
impl Controls {
    pub fn pointer(&mut self, point: (i32, i32), area: Rect, now: u64) {
        self.cursor = point;
        self.offset = screen_mouse_offset(point, area);
        self.activity = now;
        self.mouse_at = Some(now);
        self.on_mouse = true;
    }
    pub fn event(&mut self, e: TapKind, now: u64) {
        use TapKind::*;
        match e {
            LeftPawUp | RightPawUp => {
                self.held[(e == RightPawUp) as usize] = false;
                return;
            }
            MouseClick | Scroll => {
                self.mouse_at = Some(now);
                self.on_mouse = true;
                if e == MouseClick {
                    self.click_end = Some(now + 145)
                }
            }
            LeftPaw | RightPaw => {
                let i = (e == RightPaw) as usize;
                if i == 1 && self.mouse_at.is_some_and(|m| now - m >= 700) {
                    self.on_mouse = false
                }
                self.down[i] = Some(now);
                self.held[i] = true;
                self.recent.retain(|t| now - t <= 1400);
                self.recent.push_back(now);
                self.burst += 1;
                if self.recent.len() >= 6 {
                    self.fast = true;
                    self.relax_until = 0;
                }
            }
        }
        self.activity = now;
    }
    pub fn settle(&mut self, now: u64) {
        if self.recent.back().is_some_and(|last| now - last >= 1500) {
            if self.burst >= 10 {
                self.relax_until = now + 950
            }
            self.burst = 0;
            self.fast = false;
            self.recent.clear();
        }
    }
    fn paws(&self, now: u64) -> (u8, u8) {
        let (mut taps, mut holds) = (0, 0);
        for i in 0..2 {
            if let Some(start) = self.down[i] {
                let age = now - start;
                let bit = if self.on_mouse { 1 } else { 1 << i };
                if age < 90 || self.held[i] && age < 2500 {
                    taps |= bit;
                    if age >= 240 {
                        holds |= bit
                    }
                }
            }
        }
        (taps, holds)
    }
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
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
    #[serde(default)]
    _gaze_delay_ms: u64,
    #[serde(default)]
    _gaze_threshold: i8,
    pet_swipes_required: u32,
    tail_shy_cooldown_ms: u64,
    blep_chance: f32,
    blep_duration_ms: u64,
}
#[derive(Default)]
struct Gesture {
    last: Option<f32>,
    dir: f32,
    swipes: u32,
    at: u64,
    pet_until: u64,
    shy_until: u64,
    tail_ready: u64,
}
#[derive(Clone, Copy, Debug, Default)]
enum FishState {
    #[default]
    None,
    Falling { start: u64 },
    OnGround { since: u64 },
    Held { x: f32, y: f32 },
    Chomping { start: u64, from_x: f32, from_y: f32 },
}

#[derive(Default)]
struct Timers {
    next: [u64; 4],
    end: [u64; 4],
    ear_right: bool,
    blep_end: u64,
    asleep: bool,
    wake_end: u64,
    buddy: i8,
    greet: u64,
    gesture: Gesture,
    purr: f32,
    vfx: f32,
    was_focused: bool,
    relaxed_until: u64,
    was_petting: bool,
    was_asleep: bool,
    pending_pets: u32,
    pending_naps: u32,
    pending_treats: u32,
    fish: FishState,
    eat_happy_until: u64,
    next_treat_at: u64,
}
pub struct Motion {
    profile: Profile,
    clock: Timers,
    seed: u64,
    pose: Pose,
    pub animating: bool,
    /// Only the slow sleep animation is moving, so a low frame rate is enough.
    pub ambient: bool,
    hat: String,
}
fn between(seed: &mut u64, [lo, hi]: [u64; 2]) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    lo + (*seed >> 32) % (hi - lo + 1)
}
fn ease(x: &mut f32, target: f32, speed: f32, dt: f32) -> bool {
    *x += (target - *x) * (1. - (-speed * dt).exp());
    if (*x - target).abs() < 0.004 {
        *x = target;
        false
    } else {
        true
    }
}
impl Motion {
    /// Drops a cute fish treat onto the right side of the desk so the user can pick it up and feed the cat.
    pub fn feed(&mut self, now: u64) {
        self.clock.fish = FishState::Falling { start: now };
    }

    pub fn is_holding_fish(&self) -> bool {
        matches!(self.clock.fish, FishState::Held { .. })
    }

    /// Tries to grab a visible fish on the right side of the desk. Returns true if grabbed.
    pub fn try_grab_fish(&mut self, nx: f32, ny: f32) -> bool {
        let (fx, fy) = match self.clock.fish {
            FishState::Falling { .. } | FishState::OnGround { .. } => {
                (self.pose.fish_x, self.pose.fish_y)
            }
            _ => return false,
        };
        let cx = nx * 222.0;
        let cy = ny * 124.0;
        if (cx - fx).hypot(cy - fy) <= 28.0 {
            self.clock.fish = FishState::Held { x: cx, y: cy };
            self.clock.asleep = false;
            self.clock.blep_end = 0;
            true
        } else {
            false
        }
    }

    /// Moves a held fish with the cursor; returns true if it entered the cat's mouth and got eaten.
    pub fn move_fish(&mut self, nx: f32, ny: f32, now: u64) -> bool {
        if !matches!(self.clock.fish, FishState::Held { .. }) {
            return false;
        }
        let cx = (nx * 222.0).clamp(16.0, 206.0);
        let cy = (ny * 124.0).clamp(12.0, 114.0);
        if (cx - 114.0).hypot(cy - 76.0) <= 22.0 {
            self.trigger_chomp(cx, cy, now);
            true
        } else {
            self.clock.fish = FishState::Held { x: cx, y: cy };
            false
        }
    }

    /// Releases a held fish. If near the mouth, feeds the cat (returns true); otherwise sets it back on the ground.
    pub fn release_fish(&mut self, now: u64) -> bool {
        if let FishState::Held { x, y } = self.clock.fish {
            if (x - 114.0).hypot(y - 76.0) <= 32.0 {
                self.trigger_chomp(x, y, now);
                return true;
            }
            self.clock.fish = FishState::OnGround { since: now };
        }
        false
    }

    fn trigger_chomp(&mut self, from_x: f32, from_y: f32, now: u64) {
        self.clock.fish = FishState::Chomping {
            start: now,
            from_x,
            from_y,
        };
        self.clock.eat_happy_until = now + 1_600;
        self.clock.pending_treats = self.clock.pending_treats.saturating_add(1);
    }

    /// Drains newly triggered (petting, nap, treat) edge events since the last call.
    pub fn take_events(&mut self) -> (u32, u32, u32) {
        let p = self.clock.pending_pets;
        let n = self.clock.pending_naps;
        let tr = self.clock.pending_treats;
        self.clock.pending_pets = 0;
        self.clock.pending_naps = 0;
        self.clock.pending_treats = 0;
        (p, n, tr)
    }

    pub fn set_hat(&mut self, hat: Option<&str>) {
        self.hat = crate::art::items()
            .into_iter()
            .find(|g| g.slot == "hat" && Some(g.id.as_str()) == hat)
            .and_then(|g| g.motion)
            .unwrap_or_default();
    }

    pub fn new(cat: &str, hat: Option<&str>, seed: u64, now: u64) -> Self {
        let id = crate::domain::catalog::cats()
            .into_iter()
            .find(|c| c.id == cat)
            .unwrap()
            .personality;
        let mut profiles: std::collections::HashMap<String, Profile> =
            serde_json::from_str(include_str!("../assets/personalities.json")).unwrap();
        let profile = profiles.remove(&id).unwrap();
        let hat = crate::art::items()
            .into_iter()
            .find(|g| g.slot == "hat" && Some(g.id.as_str()) == hat)
            .and_then(|g| g.motion)
            .unwrap_or_default();
        let initial = Pose {
            blep: if profile.id == "goofy" { 0.92 } else { 0. },
            ..Default::default()
        };
        let mut m = Self {
            profile,
            clock: Default::default(),
            seed,
            pose: initial,
            animating: false,
            ambient: false,
            hat,
        };
        for (i, range) in m.intervals().into_iter().enumerate() {
            m.clock.next[i] = now + between(&mut m.seed, range)
        }
        m.clock.next_treat_at = now + between(&mut m.seed, [480_000, 720_000]);
        m
    }
    fn intervals(&self) -> [[u64; 2]; 4] {
        let p = &self.profile;
        [
            p.blink_interval_ms,
            p.ear_twitch_interval_ms,
            p.tail_sway_interval_ms,
            p.yawn_interval_ms,
        ]
    }
    pub fn hover(&mut self, x: f32, y: f32, now: u64) {
        let g = &mut self.clock.gesture;
        if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
            g.last = None;
            g.dir = 0.;
            g.swipes = 0;
            return;
        }
        if x >= 0.72 && (0.38..=0.85).contains(&y) {
            if !self.clock.asleep && now >= g.tail_ready {
                g.shy_until = now + 420;
                g.tail_ready = now + self.profile.tail_shy_cooldown_ms
            }
            return;
        }
        if !(0.16..=0.82).contains(&x) || !(0.08..=0.62).contains(&y) {
            g.last = None;
            return;
        }
        if now - g.at > 900 {
            g.swipes = 0;
            g.dir = 0.
        }
        g.at = now;
        if let Some(prev) = g.last {
            let dx = x - prev;
            if dx.abs() >= 0.05 {
                if dx.signum() != g.dir {
                    g.dir = dx.signum();
                    g.swipes += 1
                }
                g.last = Some(x)
            }
        } else {
            g.last = Some(x)
        }
        if g.swipes >= self.profile.pet_swipes_required {
            g.pet_until = now + 600;
        }
    }
    pub fn step(&mut self, c: &Controls, now: u64, dt: f32, view: View) -> Pose {
        let View {
            rect: _,
            drag,
            buddy,
            follow,
            mood,
        } = view;
        let ranges = self.intervals();
        let t = &mut self.clock;
        let p = &self.profile;
        let idle = now - c.activity;
        let holding_fish = matches!(t.fish, FishState::Held { .. });
        let chomping = matches!(t.fish, FishState::Chomping { .. });
        let eat_happy = now < t.eat_happy_until;
        let sleep = idle >= p.sleep_after_ms && !holding_fish && !chomping && !eat_happy;
        if t.asleep && !sleep {
            t.wake_end = now + 650
        }
        t.asleep = sleep;
        let wake = now < t.wake_end;
        let g = &mut t.gesture;
        if g.pet_until > 0 && now >= g.pet_until {
            t.end[0] = g.pet_until + p.slow_blink_duration_ms;
            g.pet_until = 0;
            g.last = None;
            g.swipes = 0;
            g.dir = 0.
        }
        let pet = now < g.pet_until && !drag;
        let drowsy = !sleep && !pet && !drag && idle >= p.sleep_after_ms - p.drowsy_before_sleep_ms;
        if buddy != 0 && t.buddy == 0 && !sleep && !drag {
            t.greet = now + 1200
        }
        t.buddy = buddy;
        if t.was_focused && mood == CatMood::ChillVibing && !sleep {
            t.relaxed_until = now + 1200
        }
        t.was_focused = mood == CatMood::DeepFlow;
        let relaxed = now + 250 < t.greet || now < c.relax_until || now < t.relaxed_until;
        if sleep || drag {
            t.end = [0; 4];
            t.blep_end = 0
        }
        if idle == 0 || pet || c.fast {
            t.end[3] = 0
        }
        // Occasionally drop a surprise fish onto the right side of the desk while working.
        if !sleep
            && matches!(t.fish, FishState::None)
            && now >= t.next_treat_at
            && now.saturating_sub(c.activity) < 30_000
        {
            t.fish = FishState::Falling { start: now };
            t.next_treat_at = now + between(&mut self.seed, [480_000, 720_000]);
        }

        // Advance fish state machine
        let mut fish_visible = false;
        let mut fish_x = 206.0f32;
        let mut fish_y = 112.0f32;
        let mut fish_rot = 0.0f32;
        let mut fish_scale = 0.88f32;
        let mut fish_animating = false;
        match t.fish {
            FishState::None => {}
            FishState::Falling { start } => {
                let u = ((now.saturating_sub(start)) as f32 / 550.0).clamp(0.0, 1.0);
                fish_visible = true;
                fish_animating = true;
                fish_x = 208.0 - u * 2.0;
                // Smooth gravity fall with a cute little bounce at the end
                let drop = if u < 0.8 {
                    let s = u / 0.8;
                    s * s
                } else {
                    let b = (u - 0.8) / 0.2;
                    1.0 - (b * std::f32::consts::PI).sin() * 0.09
                };
                fish_y = 18.0 + drop * 94.0;
                fish_rot = -18.0 * (1.0 - u);
                fish_scale = 0.88;
                if u >= 1.0 {
                    t.fish = FishState::OnGround { since: now };
                }
            }
            FishState::OnGround { since } => {
                let age = now.saturating_sub(since);
                if age >= 30_000 {
                    t.fish = FishState::None;
                } else {
                    fish_visible = true;
                    fish_x = 206.0;
                    fish_y = 112.0 + ((age as f32 * 0.004).sin() * 1.1);
                    fish_rot = (age as f32 * 0.003).sin() * 4.0;
                    fish_scale = 0.88;
                    fish_animating = true;
                }
            }
            FishState::Held { x, y } => {
                fish_visible = true;
                fish_x = x;
                fish_y = y;
                fish_rot = -12.0;
                fish_scale = 1.15;
                fish_animating = true;
            }
            FishState::Chomping {
                start,
                from_x,
                from_y,
            } => {
                let u = ((now.saturating_sub(start)) as f32 / 280.0).clamp(0.0, 1.0);
                if u >= 1.0 {
                    t.fish = FishState::None;
                } else {
                    fish_visible = true;
                    fish_animating = true;
                    fish_x = from_x + (114.0 - from_x) * u;
                    fish_y = from_y + (76.0 - from_y) * u;
                    fish_rot = -15.0 + u * 25.0;
                    fish_scale = (1.0 - u) * 1.1;
                }
            }
        }

        let waiting_for_food = holding_fish || chomping;
        let eating = eat_happy;
        let click = c.click_end.is_some_and(|e| now < e);
        let mouth = waiting_for_food || c.click_end.is_some_and(|e| now < e + p.mouth_hold_ms);
        if click || pet || waiting_for_food || eating || c.fast {
            t.blep_end = 0
        }
        for (i, range) in ranges.into_iter().enumerate() {
            if now < t.next[i] {
                continue;
            }
            t.next[i] = now + between(&mut self.seed, range);
            if sleep || ((pet || drag) && i != 2) {
                continue;
            }
            match i {
                0 if now >= t.end[3] => {
                    t.end[0] = now + p.blink_duration_ms;
                    if !c.fast
                        && p.blep_chance > 0.
                        && (between(&mut self.seed, [0, 9999]) as f32) < p.blep_chance * 4000.
                    {
                        t.blep_end = now + p.blep_duration_ms
                    }
                }
                1 => {
                    t.end[1] = now + p.ear_twitch_duration_ms;
                    t.ear_right = between(&mut self.seed, [0, 1]) == 1
                }
                2 if now >= g.shy_until => t.end[2] = now + p.tail_sway_duration_ms,
                3 if !c.fast => {
                    t.end[3] = now + p.yawn_duration_ms;
                    t.blep_end = 0
                }
                _ => {}
            }
        }
        let yawn = now < t.end[3];
        let blep = (now < t.blep_end || p.id == "goofy" && !c.fast) && !mouth && !yawn && !sleep;
        let (mx, my) = (c.offset.0 as f32, c.offset.1 as f32);
        let mut look = if now < t.greet && buddy != 0 {
            buddy as f32 * 1.5
        } else if follow {
            (mx * 0.48).clamp(-3.0, 3.0)
        } else {
            0.
        };
        let mut look_y = if now < t.greet && buddy != 0 {
            0.
        } else if follow {
            (my * 0.52).clamp(-1.6, 1.6)
        } else {
            0.
        };
        if p.id == "curious" {
            look *= 1.25;
            look_y *= 1.2;
        }
        if c.fast || mood == CatMood::DeepFlow {
            look = 0.;
            look_y = 0.;
        } else if mood == CatMood::JudgingDistraction {
            look = -2.5;
            look_y = 0.;
        }
        let celebrating = mood == CatMood::Celebrating;
        let (taps, holds) = c.paws(now);
        let a = &mut self.pose;
        a.keys = holds;
        a.click = click;
        a.petting = pet;
        a.asleep = sleep;
        a.eating = eating;
        a.fish_visible = fish_visible;
        a.fish_x = fish_x;
        a.fish_y = fish_y;
        a.fish_rot = fish_rot;
        a.fish_scale = fish_scale;
        a.face = if sleep || now < t.end[0] || yawn {
            "closed"
        } else if pet || waiting_for_food || eating || celebrating || relaxed {
            "grin"
        } else if drowsy {
            "sleepy_eyes"
        } else {
            "eyes"
        };
        let mut active = pet || eating || fish_animating;
        let reduced = dt.is_infinite();
        let dt = if reduced { 1.0 } else { dt.clamp(0.001, 0.05) };
        macro_rules! channel {
            ($x:expr,$v:expr,$rate:expr) => {
                active |= ease(&mut $x, $v, $rate, dt)
            };
        }
        channel!(
            a.ears[0],
            if now < t.end[1] && !pet && !t.ear_right {
                -2.2
            } else {
                0.
            },
            14.
        );
        channel!(
            a.ears[1],
            if now < t.end[1] && !pet && t.ear_right {
                2.2
            } else {
                0.
            },
            14.
        );
        channel!(a.blush, if pet || waiting_for_food || eating || celebrating { 0.85 } else { 0. }, 12.);
        channel!(a.dx, mx, 24.);
        channel!(a.dy, my, 24.);
        channel!(a.travel, if c.on_mouse { 43. + mx } else { 0. }, 22.);
        channel!(a.travel_y, if c.on_mouse { 5. + my } else { 0. }, 22.);
        for i in 0..2 {
            let (dy, r, s) = if drag {
                (8., 0., 0.)
            } else if wake {
                (-3., 0., 0.)
            } else if i == 1 && click {
                (3.5, 0., -0.08)
            } else if taps & (1 << i) != 0 {
                (5., if i == 0 { 4.5 } else { -4.5 }, -0.09)
            } else {
                (0., 0., 0.)
            };
            channel!(a.paw_y[i], dy, 28.);
            channel!(a.rot[i], r, 28.);
            channel!(a.squish[i], s, 28.);
            channel!(
                a.key_y[i],
                if holds & (1 << i) != 0 { 1.6 } else { 0. },
                24.
            );
        }
        channel!(a.look, look, 14.);
        channel!(a.look_y, look_y, 14.);
        channel!(a.mouth, if mouth { 1. } else { 0. }, 20.);
        channel!(a.blep, if blep { 0.92 } else { 0. }, 14.);
        channel!(a.yawn, if yawn && !mouth { 1. } else { 0. }, 14.);
        let lazy = p.id == "lazy";
        let (y, sx, sy) = if drag {
            (-4., 0., 0.)
        } else if pet || waiting_for_food || eating {
            (1.2, 0.026, -0.026)
        } else if sleep {
            if lazy {
                (7., 0.06, -0.12)
            } else {
                (6., 0., 0.)
            }
        } else if drowsy {
            if lazy {
                (3., 0.03, -0.06)
            } else {
                (2., 0., 0.)
            }
        } else if wake {
            (-2., 0., 0.)
        } else {
            (0., 0., 0.)
        };
        channel!(a.lift, y, 8.);
        channel!(a.stretch, sx, 8.);
        channel!(a.compress, sy, 8.);
        channel!(
            a.tail,
            if sleep {
                5.
            } else if now < g.shy_until {
                9.
            } else if now < t.end[2] {
                -5.
            } else if celebrating {
                -4.
            } else {
                0.
            },
            7.
        );
        channel!(a.tail_scale, if sleep { -0.22 } else { 0. }, 7.);
        let (hy, hr, hs) = if drag {
            (-1., -6., 0.)
        } else if sleep {
            if self.hat == "droop" {
                (4., 2., 0.)
            } else {
                (1., 3., 0.)
            }
        } else if self.hat == "sway" && (pet || relaxed) {
            (-1., 0., 0.06)
        } else if celebrating && self.hat == "bounce" {
            (-2., -3., 0.)
        } else {
            (0., 0., 0.)
        };
        channel!(a.hat_y, hy, 12.);
        channel!(a.hat_rot, hr, 12.);
        channel!(a.hat_scale, hs, 12.);
        t.purr = if pet && !reduced {
            t.purr + dt * 28.
        } else {
            0.
        };
        t.vfx = if (pet || eating || sleep) && !reduced {
            t.vfx + dt
        } else {
            0.
        };
        if a.petting && !t.was_petting {
            t.pending_pets = t.pending_pets.saturating_add(1);
        }
        t.was_petting = a.petting;
        if a.asleep && !t.was_asleep {
            t.pending_naps = t.pending_naps.saturating_add(1);
        }
        t.was_asleep = a.asleep;
        a.purr = t.purr.sin() * 0.45;
        a.vfx = t.vfx;
        self.ambient = sleep && !active && !reduced;
        self.animating = (active || sleep) && !reduced;
        *a
    }
}
#[derive(Clone, Copy)]
pub struct View {
    pub rect: Rect,
    pub drag: bool,
    pub buddy: i8,
    pub follow: bool,
    pub mood: CatMood,
}
