//! Decides when to remind the user to take a break.

use std::time::SystemTime;

use crate::domain::focus::BREAK_RESET_IDLE_SECS;

/// How long the user works before a reminder, and between two reminders.
pub const BREAK_EVERY_MINUTES: u32 = 45;
const BREAK_EVERY_SECS: u32 = BREAK_EVERY_MINUTES * 60;

pub struct BreakTimer {
    due_at: u32,
    last_look: SystemTime,
}

impl BreakTimer {
    pub fn new(now: SystemTime) -> Self {
        Self {
            due_at: BREAK_EVERY_SECS,
            last_look: now,
        }
    }

    /// Whether the computer slept long enough since the last call to count as a break.
    /// Only the wall clock shows this, because steady clocks stop during sleep on some systems.
    pub fn slept(&mut self, now: SystemTime) -> bool {
        let last = std::mem::replace(&mut self.last_look, now);
        now.duration_since(last)
            .is_ok_and(|gap| gap.as_secs() > u64::from(BREAK_RESET_IDLE_SECS))
    }

    /// Whether to show a reminder now. While it cannot be shown it stays due.
    pub fn take_due(&mut self, streak_secs: u32, can_show: bool) -> bool {
        if streak_secs < 60 {
            self.due_at = BREAK_EVERY_SECS;
        }
        let due = can_show && streak_secs >= self.due_at;
        if due {
            self.due_at = streak_secs + BREAK_EVERY_SECS;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reminders_wait_until_they_can_be_shown_and_come_back() {
        let mut timer = BreakTimer::new(SystemTime::UNIX_EPOCH);
        assert!(!timer.take_due(BREAK_EVERY_SECS - 1, true));
        assert!(!timer.take_due(BREAK_EVERY_SECS, false));
        assert!(timer.take_due(BREAK_EVERY_SECS + 30, true));
        assert!(!timer.take_due(BREAK_EVERY_SECS + 31, true));
        assert!(timer.take_due(2 * BREAK_EVERY_SECS + 30, true));
        // A break starts the count again.
        assert!(!timer.take_due(0, true));
        assert!(timer.take_due(BREAK_EVERY_SECS, true));
    }

    #[test]
    fn only_a_long_sleep_counts_as_a_break() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut timer = BreakTimer::new(start);
        let short = start + Duration::from_secs(300);
        assert!(!timer.slept(short));
        let long = short + Duration::from_secs(8 * 3600);
        assert!(timer.slept(long));
        assert!(!timer.slept(long + Duration::from_secs(1)));
        // The clock was set back.
        assert!(!timer.slept(start));
    }
}
