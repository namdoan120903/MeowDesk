//! Follows how long the user works without a break.

use super::types::WorkCategory;

/// Pauses up to this long still count as work.
const BASE_INPUT_GRACE_SECS: u32 = 90;
/// The same in apps for work, where the user often stops to think or read.
const SMART_WORK_GRACE_SECS: u32 = 180;
/// Being away for longer than this is a break.
pub const BREAK_RESET_IDLE_SECS: u32 = 600;
/// Working for this long without a break is deep work.
pub const DEEP_WORK_SECS: u32 = 3600;
pub const DISTRACTION_NUDGE_SECS: u32 = 180;
const DISTRACTION_DECAY_SECS: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusTickOutcome {
    pub streak_seconds: u32,
    pub multiplier: f32,
    pub is_working: bool,
    pub category: WorkCategory,
    pub distraction_seconds: u32,
}

#[derive(Clone, Debug, Default)]
pub struct FocusTracker {
    streak_seconds: u32,
    idle_seconds: u32,
    distraction_seconds: u32,
    session_started: bool,
}

fn multiplier_for_streak(streak_seconds: u32) -> f32 {
    if streak_seconds >= 3600 {
        2.0
    } else if streak_seconds >= 1800 {
        1.5
    } else if streak_seconds >= 900 {
        1.25
    } else {
        1.0
    }
}

impl FocusTracker {
    /// Counts one second. `category` is `None` while the kind of app is not known.
    pub fn tick(&mut self, had_input: bool, category: Option<WorkCategory>) -> FocusTickOutcome {
        if had_input {
            self.idle_seconds = 0;
            self.session_started = true;
        } else {
            self.idle_seconds = self.idle_seconds.saturating_add(1);
        }

        let raw_cat = category.unwrap_or(WorkCategory::Neutral);
        let grace_limit = match raw_cat {
            WorkCategory::VibeCode | WorkCategory::OfficeDocs => SMART_WORK_GRACE_SECS,
            _ => BASE_INPUT_GRACE_SECS,
        };

        let within_grace = self.session_started && self.idle_seconds <= grace_limit;
        let watching_distraction = self.session_started
            && raw_cat == WorkCategory::Distraction
            && self.idle_seconds <= BREAK_RESET_IDLE_SECS;

        let (category, is_working) = if watching_distraction {
            self.distraction_seconds = self.distraction_seconds.saturating_add(1);
            if self
                .distraction_seconds
                .is_multiple_of(DISTRACTION_DECAY_SECS)
            {
                self.streak_seconds = if self.streak_seconds >= 3600 {
                    1800
                } else if self.streak_seconds >= 1800 {
                    900
                } else {
                    0
                };
            }
            (WorkCategory::Distraction, false)
        } else if !within_grace || raw_cat == WorkCategory::Idle {
            self.distraction_seconds = 0;
            if self.streak_seconds > 0 && self.idle_seconds > BREAK_RESET_IDLE_SECS {
                self.streak_seconds = 0;
                self.session_started = false;
            }
            (WorkCategory::Idle, false)
        } else {
            self.distraction_seconds = 0;
            self.streak_seconds = self.streak_seconds.saturating_add(1);
            (raw_cat, true)
        };

        FocusTickOutcome {
            streak_seconds: self.streak_seconds,
            multiplier: multiplier_for_streak(self.streak_seconds),
            is_working,
            category,
            distraction_seconds: self.distraction_seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplier_changes_at_15_30_and_60_minutes() {
        let mut ft = FocusTracker::default();
        for sec in 1..=3600 {
            let out = ft.tick(true, None);
            let expected = match sec {
                1..=899 => 1.0,
                900..=1799 => 1.25,
                1800..=3599 => 1.5,
                _ => 2.0,
            };
            assert_eq!(out.multiplier, expected);
        }
    }

    #[test]
    fn grants_180s_grace_in_vibe_code_vs_90s_in_input_only_mode() {
        let mut smart = FocusTracker::default();
        let mut basic = FocusTracker::default();

        smart.tick(true, Some(WorkCategory::VibeCode));
        basic.tick(true, None);

        for elapsed in 1..=150 {
            let s = smart.tick(false, Some(WorkCategory::VibeCode));
            let b = basic.tick(false, None);
            assert!(s.is_working, "VibeCode should stay active at <=180s wait");
            if elapsed > 90 {
                assert!(!b.is_working, "InputOnly should pause after 90s");
            }
        }
    }

    #[test]
    fn pauses_streak_on_short_coffee_break_and_resets_after_10_minutes_idle() {
        let mut ft = FocusTracker::default();
        for _ in 0..1000 {
            ft.tick(true, None);
        }

        let mut out = ft.tick(false, None);
        for _ in 1..300 {
            out = ft.tick(false, None);
        }
        assert!(out.streak_seconds >= 1000);
        assert_eq!(out.category, WorkCategory::Idle);

        for _ in 300..BREAK_RESET_IDLE_SECS {
            out = ft.tick(false, None);
        }
        assert!(out.streak_seconds > 0);
        out = ft.tick(false, None);
        assert_eq!(out.streak_seconds, 0);
        assert_eq!(out.multiplier, 1.0);
    }

    #[test]
    fn distraction_reduces_multiplier_after_five_minutes() {
        let mut ft = FocusTracker::default();
        for _ in 0..1800 {
            ft.tick(true, Some(WorkCategory::VibeCode));
        }
        for sec in 1..=300 {
            let out = ft.tick(true, Some(WorkCategory::Distraction));
            assert_eq!(out.multiplier, if sec < 300 { 1.5 } else { 1.25 });
        }
    }

    #[test]
    fn passive_distraction_counts_past_the_input_grace_period() {
        let mut ft = FocusTracker::default();
        ft.tick(true, Some(WorkCategory::VibeCode));
        for sec in 1..=DISTRACTION_NUDGE_SECS {
            let out = ft.tick(false, Some(WorkCategory::Distraction));
            assert_eq!(out.category, WorkCategory::Distraction);
            assert_eq!(out.distraction_seconds, sec);
            assert!(!out.is_working);
        }
    }
}
