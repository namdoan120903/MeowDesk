use super::{Profile, Rng};

/// Something that a cat does by itself at random times.
#[derive(Default)]
struct Habit {
    next: u64,
    end: u64,
}

impl Habit {
    fn new(now: u64, every: [u64; 2], rng: &mut Rng) -> Self {
        Self {
            next: now + rng.between(every),
            end: 0,
        }
    }

    /// Whether its time has come. This also chooses the next time.
    fn take_due(&mut self, now: u64, every: [u64; 2], rng: &mut Rng) -> bool {
        let due = now >= self.next;
        if due {
            self.next = now + rng.between(every);
        }
        due
    }

    fn is_active(&self, now: u64) -> bool {
        now < self.end
    }
}

/// What may start in this frame.
pub(super) struct Allowed {
    pub tail: bool,
    pub yawn: bool,
    /// Blinks, ear twitches and yawns.
    pub face: bool,
}

pub(super) struct Habits {
    blink: Habit,
    ear: Habit,
    tail: Habit,
    yawn: Habit,
    right_ear: bool,
}

impl Habits {
    pub fn new(p: &Profile, now: u64, rng: &mut Rng) -> Self {
        Self {
            blink: Habit::new(now, p.blink_interval_ms, rng),
            ear: Habit::new(now, p.ear_twitch_interval_ms, rng),
            tail: Habit::new(now, p.tail_sway_interval_ms, rng),
            yawn: Habit::new(now, p.yawn_interval_ms, rng),
            right_ear: false,
        }
    }

    pub fn stop(&mut self) {
        for habit in [
            &mut self.blink,
            &mut self.ear,
            &mut self.tail,
            &mut self.yawn,
        ] {
            habit.end = 0;
        }
    }

    pub fn stop_yawn(&mut self) {
        self.yawn.end = 0;
    }

    pub fn blink_until(&mut self, end: u64) {
        self.blink.end = end;
    }

    pub fn step(&mut self, p: &Profile, now: u64, allowed: Allowed, rng: &mut Rng) {
        if self.blink.take_due(now, p.blink_interval_ms, rng) && allowed.face && !self.yawning(now)
        {
            self.blink.end = now + p.blink_duration_ms;
        }
        if self.ear.take_due(now, p.ear_twitch_interval_ms, rng) && allowed.face {
            self.ear.end = now + p.ear_twitch_duration_ms;
            self.right_ear = rng.between([0, 1]) == 1;
        }
        if self.tail.take_due(now, p.tail_sway_interval_ms, rng) && allowed.tail {
            self.tail.end = now + p.tail_sway_duration_ms;
        }
        if self.yawn.take_due(now, p.yawn_interval_ms, rng) && allowed.face && allowed.yawn {
            self.yawn.end = now + p.yawn_duration_ms;
        }
    }

    pub fn blinking(&self, now: u64) -> bool {
        self.blink.is_active(now)
    }

    pub fn yawning(&self, now: u64) -> bool {
        self.yawn.is_active(now)
    }

    pub fn swaying(&self, now: u64) -> bool {
        self.tail.is_active(now)
    }

    /// The angles of the left and the right ear.
    pub fn ears(&self, now: u64) -> [f32; 2] {
        match (self.ear.is_active(now), self.right_ear) {
            (false, _) => [0., 0.],
            (true, false) => [-2.2, 0.],
            (true, true) => [0., 2.2],
        }
    }
}
