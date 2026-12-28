use crate::domain::types::InputDelta;

pub const MAX_KEYS_PER_SEC: u32 = 18;
pub const MAX_CLICKS_PER_SEC: u32 = 10;
pub const SCROLL_TICKS_PER_XP: u32 = 3;
pub const MOUSE_PX_PER_XP: u32 = 1_500;
pub const HEARTBEAT_INTERVAL_SECS: u8 = 10;
pub const HEARTBEAT_XP: u64 = 8;
pub const MAX_ROSTER_LEVEL: u32 = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XpAccumulator {
    pub scroll_rem: u32,
    pub distance_rem_px: u32,
    pub heartbeat_elapsed_secs: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelProgressResult {
    pub gained_xp: u64,
    pub new_level: u32,
    pub new_current_xp: u64,
    pub levels_gained: Vec<u32>,
    pub prestige_gained: u32,
}

pub const BASE_LEVEL_XP: u64 = 150;
pub const MAX_LEVEL_XP: u64 = 10_000_000;

/// Exponential XP curve (2x per level) so each milestone feels earned:
/// ♥1->2: 150, ♥2->3: 300, ♥3->4: 600, ♥4->5: 1,200, ♥5->6: 2,400, ...
pub fn xp_for_next_level(level: u32) -> u64 {
    let shift = level.saturating_sub(1).min(20);
    BASE_LEVEL_XP
        .saturating_mul(1_u64 << shift)
        .min(MAX_LEVEL_XP)
}

pub fn apply_tick_xp(
    level: u32,
    current_xp: u64,
    delta: &InputDelta,
    active_heartbeat: bool,
    multiplier: f32,
    acc: &mut XpAccumulator,
) -> LevelProgressResult {
    let capped_keys = delta.keys.min(MAX_KEYS_PER_SEC) as u64;
    let capped_clicks = delta.clicks.min(MAX_CLICKS_PER_SEC) as u64;

    let total_scroll = acc.scroll_rem.saturating_add(delta.scroll_ticks);
    let scroll_xp = (total_scroll / SCROLL_TICKS_PER_XP) as u64;
    acc.scroll_rem = total_scroll % SCROLL_TICKS_PER_XP;

    let total_dist = acc.distance_rem_px.saturating_add(delta.mouse_distance_px);
    let dist_xp = (total_dist / MOUSE_PX_PER_XP) as u64;
    acc.distance_rem_px = total_dist % MOUSE_PX_PER_XP;

    let mut heartbeat_xp = 0_u64;
    if active_heartbeat {
        acc.heartbeat_elapsed_secs = acc.heartbeat_elapsed_secs.saturating_add(1);
        if acc.heartbeat_elapsed_secs >= HEARTBEAT_INTERVAL_SECS {
            acc.heartbeat_elapsed_secs = 0;
            heartbeat_xp = HEARTBEAT_XP;
        }
    }

    let base_xp = capped_keys + capped_clicks + scroll_xp + dist_xp + heartbeat_xp;
    let safe_mult = multiplier.clamp(1.0, 5.0) as f64;
    let gained_xp = ((base_xp as f64) * safe_mult).round() as u64;

    let mut new_level = level.max(1);
    let mut pool_xp = current_xp.saturating_add(gained_xp);
    let mut levels_gained = Vec::new();
    let mut prestige_gained = 0_u32;

    loop {
        let needed = xp_for_next_level(new_level);
        if pool_xp < needed {
            break;
        }
        pool_xp -= needed;
        new_level = new_level.saturating_add(1);
        levels_gained.push(new_level);
        if new_level > MAX_ROSTER_LEVEL {
            prestige_gained = prestige_gained.saturating_add(1);
        }
    }

    LevelProgressResult {
        gained_xp,
        new_level,
        new_current_xp: pool_xp,
        levels_gained,
        prestige_gained,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_curve_matches_spec_milestones() {
        assert_eq!(xp_for_next_level(1), 150);
        assert_eq!(xp_for_next_level(2), 300);
        assert_eq!(xp_for_next_level(3), 600);
        assert_eq!(xp_for_next_level(5), 2_400);
        assert_eq!(xp_for_next_level(10), 76_800);
    }

    #[test]
    fn enforces_anti_spam_caps_for_keys_and_clicks() {
        let mut acc = XpAccumulator::default();
        let delta = InputDelta {
            keys: 50,
            clicks: 30,
            scroll_ticks: 0,
            mouse_distance_px: 0,
        };
        let res = apply_tick_xp(1, 0, &delta, false, 1.0, &mut acc);
        assert_eq!(res.gained_xp, 28);
        assert_eq!(res.new_level, 1);
        assert_eq!(res.new_current_xp, 28);
    }

    #[test]
    fn carries_over_scroll_distance_and_10s_heartbeat_remainders() {
        let mut acc = XpAccumulator::default();
        let d = InputDelta {
            keys: 0,
            clicks: 0,
            scroll_ticks: 1,
            mouse_distance_px: 600,
        };

        let r1 = apply_tick_xp(1, 0, &d, true, 1.0, &mut acc);
        assert_eq!(r1.gained_xp, 0);
        let r2 = apply_tick_xp(1, r1.new_current_xp, &d, true, 1.0, &mut acc);
        assert_eq!(r2.gained_xp, 0);
        let r3 = apply_tick_xp(1, r2.new_current_xp, &d, true, 1.0, &mut acc);
        assert_eq!(r3.gained_xp, 2);
        assert_eq!(acc.scroll_rem, 0);
        assert_eq!(acc.distance_rem_px, 300);

        let mut xp = r3.new_current_xp;
        for i in 4..=10 {
            let step = apply_tick_xp(1, xp, &InputDelta::default(), true, 1.0, &mut acc);
            xp = step.new_current_xp;
            if i == 10 {
                assert_eq!(step.gained_xp, 8);
            }
        }
        assert_eq!(xp, 10);
    }

    #[test]
    fn handles_multi_level_burst_and_post_lv30_prestige() {
        let mut acc = XpAccumulator::default();
        let res = apply_tick_xp(
            29,
            MAX_LEVEL_XP * 2 - 10,
            &InputDelta {
                keys: 10,
                ..Default::default()
            },
            false,
            2.0,
            &mut acc,
        );
        assert_eq!(res.levels_gained, vec![30, 31]);
        assert_eq!(res.new_level, 31);
        assert_eq!(res.prestige_gained, 1);
    }
}
