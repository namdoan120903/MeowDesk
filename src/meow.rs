//! Decides when a cat may meow, so that petting without a break does not become noise.

use std::collections::BTreeMap;

/// How long a cat stays quiet after it started to meow.
const REST_MS: u64 = 4000;

#[derive(Default)]
pub struct MeowTurns {
    /// The end of the meow that is heard now.
    busy_until: u64,
    rested_at: BTreeMap<String, u64>,
}

impl MeowTurns {
    /// Whether another cat is still meowing. Only one is heard at a time.
    pub fn is_busy(&self, now: u64) -> bool {
        now < self.busy_until
    }

    pub fn may_start(&self, cat: &str, now: u64) -> bool {
        !self.is_busy(now) && self.rested_at.get(cat).is_none_or(|rested| now >= *rested)
    }

    pub fn started(&mut self, cat: &str, now: u64, length_ms: u64) {
        self.busy_until = now + length_ms;
        self.rested_at.insert(cat.to_string(), now + REST_MS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cat_rests_and_only_one_meows_at_a_time() {
        let mut turns = MeowTurns::default();
        assert!(turns.may_start("a", 0));
        turns.started("a", 0, 700);
        assert!(!turns.may_start("b", 699));
        assert!(turns.may_start("b", 700));
        assert!(!turns.may_start("a", 3999));
        assert!(turns.may_start("a", 4000));
    }
}
