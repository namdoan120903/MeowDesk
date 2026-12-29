//! Experience and levels. The rules are the same for everyone, so levels can be compared:
//! settings such as app tracking make no difference.

use super::types::{CatProgress, InputDelta};

/// More than this in one second is no real work, for example a key that is held down.
const MAX_KEYS_PER_SEC: u32 = 10;
const MAX_CLICKS_PER_SEC: u32 = 5;
const CLICK_XP: u32 = 2;

/// What a cat gets for being petted or fed, and how often that counts in a day. All of it
/// together is worth half an hour of the user's time, so work stays the main way to level up.
const PET_XP: u64 = 30;
const PETS_PER_DAY: u64 = 30;
const TREAT_XP: u64 = 60;
const TREATS_PER_DAY: u64 = 15;

/// Level 2 needs this much, and level n needs (n - 1)³ times as much. An hour of work gives
/// about level 4, a day 8, a month 20, and a year 45. Level 100 takes more than ten years.
const CURVE: u64 = 200;
/// Out of reach. It keeps a damaged save from asking for a level without end.
const MAX_LEVEL: u32 = 10_000;

/// One point for each second at work and each key, and two for each click. Time that the user
/// is away, while the cats sleep, gives nothing.
pub fn xp_for_second(input: &InputDelta, is_present: bool) -> u64 {
    let keys = input.keys.min(MAX_KEYS_PER_SEC);
    let clicks = input.clicks.min(MAX_CLICKS_PER_SEC);
    u64::from(is_present) + u64::from(keys) + u64::from(clicks * CLICK_XP)
}

/// Experience for the pets and treats that one cat got during a day.
pub fn xp_for_care(pets: u64, treats: u64) -> u64 {
    pets.min(PETS_PER_DAY) * PET_XP + treats.min(TREATS_PER_DAY) * TREAT_XP
}

/// All the experience that a cat needs to reach a level.
pub fn xp_at_level(level: u32) -> u64 {
    let steps = u64::from(level.saturating_sub(1));
    CURVE.saturating_mul(steps.saturating_pow(3))
}

pub fn level_for(total_xp: u64) -> u32 {
    let mut level = (total_xp as f64 / CURVE as f64).cbrt() as u32 + 1;
    // The root is not exact.
    while xp_at_level(level) > total_xp {
        level -= 1;
    }
    while xp_at_level(level + 1) <= total_xp {
        level += 1;
    }
    level
}

impl CatProgress {
    /// Works out the level again. Only the total counts.
    pub fn update_level(&mut self) {
        self.total_xp = self.total_xp.min(xp_at_level(MAX_LEVEL));
        self.level = level_for(self.total_xp);
        self.current_xp = self.total_xp - xp_at_level(self.level);
    }

    /// Returns whether the cat reached a new level.
    pub fn gain(&mut self, xp: u64) -> bool {
        let before = self.level;
        self.total_xp = self.total_xp.saturating_add(xp);
        self.update_level();
        self.level > before
    }

    /// The experience between this level and the next one. `current_xp` is the part that is done.
    pub fn level_size(&self) -> u64 {
        xp_at_level(self.level + 1) - xp_at_level(self.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_start_exactly_at_their_experience() {
        assert_eq!([0, 199, 200, 1_599, 1_600].map(level_for), [1, 1, 2, 2, 3]);
        for level in 2..2_000 {
            assert_eq!(level_for(xp_at_level(level)), level);
            assert_eq!(level_for(xp_at_level(level) - 1), level - 1);
        }
    }

    #[test]
    fn levels_come_quickly_at_first_and_never_stop() {
        // Seven hours a day with much typing.
        let day = 72_000;
        let levels = [day / 7, day, 22 * day, 250 * day].map(level_for);
        assert_eq!(levels, [4, 8, 20, 45]);
    }

    #[test]
    fn a_damaged_total_still_gives_a_level() {
        let mut cat = CatProgress {
            total_xp: u64::MAX,
            ..Default::default()
        };
        cat.update_level();
        assert_eq!((cat.level, cat.current_xp), (MAX_LEVEL, 0));
        assert!(!cat.gain(u64::MAX));
    }

    #[test]
    fn holding_a_key_or_waiting_gives_little() {
        let input = |keys, clicks| InputDelta {
            keys,
            clicks,
            ..Default::default()
        };
        assert_eq!(xp_for_second(&input(4, 1), true), 7);
        assert_eq!(xp_for_second(&input(500, 500), true), 21);
        assert_eq!(xp_for_second(&input(0, 0), false), 0);
    }

    #[test]
    fn care_counts_up_to_half_an_hour_a_day() {
        assert_eq!(xp_for_care(1, 1), 90);
        assert_eq!(xp_for_care(1_000, 1_000), 30 * 60);
    }
}
