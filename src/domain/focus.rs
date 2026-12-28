use crate::domain::types::{SmartFocusConsent, WorkCategory};

pub const BASE_INPUT_GRACE_SECS: u32 = 90;
pub const SMART_WORK_GRACE_SECS: u32 = 180;
pub const BREAK_RESET_IDLE_SECS: u32 = 600;
pub const DISTRACTION_NUDGE_SECS: u32 = 180;
pub const DISTRACTION_DECAY_SECS: u32 = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct FocusTickOutcome {
    pub streak_seconds: u32,
    pub multiplier: f32,
    pub is_active_for_heartbeat: bool,
    pub effective_category: WorkCategory,
    pub distraction_seconds: u32,
}

#[derive(Clone, Debug, Default)]
pub struct FocusTracker {
    streak_seconds: u32,
    idle_seconds: u32,
    distraction_seconds: u32,
    session_started: bool,
}

pub fn multiplier_for_streak(streak_seconds: u32) -> f32 {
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
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(
        &mut self,
        had_input: bool,
        detected_category: Option<WorkCategory>,
        consent: SmartFocusConsent,
    ) -> FocusTickOutcome {
        if had_input {
            self.idle_seconds = 0;
            self.session_started = true;
        } else {
            self.idle_seconds = self.idle_seconds.saturating_add(1);
        }

        let raw_cat = if consent == SmartFocusConsent::Granted {
            detected_category.unwrap_or(WorkCategory::Neutral)
        } else {
            WorkCategory::Neutral
        };

        let grace_limit = if consent == SmartFocusConsent::Granted
            && matches!(raw_cat, WorkCategory::VibeCode | WorkCategory::OfficeDocs)
        {
            SMART_WORK_GRACE_SECS
        } else {
            BASE_INPUT_GRACE_SECS
        };

        let within_grace = self.session_started && self.idle_seconds <= grace_limit;
        let watching_distraction = self.session_started
            && raw_cat == WorkCategory::Distraction
            && self.idle_seconds <= BREAK_RESET_IDLE_SECS;

        let (effective_category, is_active_for_heartbeat) = if watching_distraction {
            self.distraction_seconds = self.distraction_seconds.saturating_add(1);
            if self.distraction_seconds % DISTRACTION_DECAY_SECS == 0 {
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
            is_active_for_heartbeat,
            effective_category,
            distraction_seconds: self.distraction_seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplier_changes_at_15_30_and_60_minutes() {
        let mut ft = FocusTracker::new();
        for sec in 1..=3600 {
            let out = ft.tick(true, None, SmartFocusConsent::Denied);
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
        let mut smart = FocusTracker::new();
        let mut basic = FocusTracker::new();

        smart.tick(
            true,
            Some(WorkCategory::VibeCode),
            SmartFocusConsent::Granted,
        );
        basic.tick(
            true,
            Some(WorkCategory::VibeCode),
            SmartFocusConsent::Denied,
        );

        for elapsed in 1..=150 {
            let s = smart.tick(
                false,
                Some(WorkCategory::VibeCode),
                SmartFocusConsent::Granted,
            );
            let b = basic.tick(
                false,
                Some(WorkCategory::VibeCode),
                SmartFocusConsent::Denied,
            );
            assert!(
                s.is_active_for_heartbeat,
                "VibeCode should stay active at <=180s wait"
            );
            if elapsed > 90 {
                assert!(
                    !b.is_active_for_heartbeat,
                    "InputOnly should pause after 90s"
                );
            }
        }
    }

    #[test]
    fn pauses_streak_on_short_coffee_break_and_resets_after_10_minutes_idle() {
        let mut ft = FocusTracker::new();
        for _ in 0..1000 {
            ft.tick(true, None, SmartFocusConsent::Denied);
        }

        let mut out = ft.tick(false, None, SmartFocusConsent::Denied);
        for _ in 1..300 {
            out = ft.tick(false, None, SmartFocusConsent::Denied);
        }
        assert!(out.streak_seconds >= 1000);
        assert_eq!(out.effective_category, WorkCategory::Idle);

        for _ in 300..BREAK_RESET_IDLE_SECS {
            out = ft.tick(false, None, SmartFocusConsent::Denied);
        }
        assert!(out.streak_seconds > 0);
        out = ft.tick(false, None, SmartFocusConsent::Denied);
        assert_eq!(out.streak_seconds, 0);
        assert_eq!(out.multiplier, 1.0);
    }

    #[test]
    fn distraction_reduces_multiplier_after_five_minutes() {
        let mut ft = FocusTracker::new();
        for _ in 0..1800 {
            ft.tick(
                true,
                Some(WorkCategory::VibeCode),
                SmartFocusConsent::Granted,
            );
        }
        for sec in 1..=300 {
            let out = ft.tick(
                true,
                Some(WorkCategory::Distraction),
                SmartFocusConsent::Granted,
            );
            assert_eq!(out.multiplier, if sec < 300 { 1.5 } else { 1.25 });
        }
    }

    #[test]
    fn passive_distraction_counts_past_the_input_grace_period() {
        let mut ft = FocusTracker::new();
        ft.tick(
            true,
            Some(WorkCategory::VibeCode),
            SmartFocusConsent::Granted,
        );
        for sec in 1..=DISTRACTION_NUDGE_SECS {
            let out = ft.tick(
                false,
                Some(WorkCategory::Distraction),
                SmartFocusConsent::Granted,
            );
            assert_eq!(out.effective_category, WorkCategory::Distraction);
            assert_eq!(out.distraction_seconds, sec);
            assert!(!out.is_active_for_heartbeat);
        }
    }
}
