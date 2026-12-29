use std::collections::BTreeMap;

use crate::domain::catalog::{Cat, DEFAULT_CAT_ID};
use crate::domain::focus::{FocusTracker, DISTRACTION_NUDGE_SECS};
use crate::domain::progression::{apply_tick_xp, xp_for_next_level, XpAccumulator};
use crate::domain::types::{
    CatMood, CatProgress, CatProgressSnapshot, DailyStats, DomainEvent, EngineSnapshot, EquipMode,
    InputDelta, ProfileState, SmartFocusConsent, UserSettings, WorkCategory,
};

pub struct CompanionEngine {
    profile: ProfileState,
    today: DailyStats,
    catalog: Vec<Cat>,
    focus: FocusTracker,
    xp_acc: XpAccumulator,
    last_mood: CatMood,
    last_multiplier: f32,
    last_streak_seconds: u32,
    celebrating_remaining_ticks: u8,
}

impl CompanionEngine {
    pub fn new(mut profile: ProfileState, today: DailyStats, catalog: Vec<Cat>) -> Self {
        // All catalog cats are available from the start — no level-gated cat unlocking.
        profile.unlocked_memes = catalog.iter().map(|c| c.id.clone()).collect();

        // Ensure every cat in the catalog has an independent progression record.
        for cat in &catalog {
            profile.cat_progress.entry(cat.id.clone()).or_default();
        }

        // Normalize legacy equip_mode if it referenced a removed cat ID.
        if let EquipMode::Pinned(id) = &profile.equip_mode {
            if !catalog.iter().any(|c| &c.id == id) {
                profile.equip_mode = EquipMode::Pinned(DEFAULT_CAT_ID.to_string());
            }
        }

        // Migrate legacy v1 profile level onto the active cat if it has no XP yet.
        let active_id = Self::resolve_active_cat_id(&profile.equip_mode, &catalog);
        if profile.schema_version < 2 {
            if let Some(entry) = profile.cat_progress.get_mut(&active_id) {
                if entry.level == 1 && entry.current_xp == 0 && entry.total_xp == 0 {
                    entry.level = profile.level.max(1);
                    entry.current_xp = profile.current_xp;
                    entry.total_xp = profile.total_lifetime_xp;
                }
            }
            profile.schema_version = 2;
        }

        Self {
            profile,
            today,
            catalog,
            focus: FocusTracker::new(),
            xp_acc: XpAccumulator::default(),
            last_mood: CatMood::ChillVibing,
            last_multiplier: 1.0,
            last_streak_seconds: 0,
            celebrating_remaining_ticks: 0,
        }
    }

    fn resolve_active_cat_id(mode: &EquipMode, catalog: &[Cat]) -> String {
        if let EquipMode::Pinned(id) = mode {
            if catalog.iter().any(|c| &c.id == id) {
                return id.clone();
            }
        }
        catalog
            .first()
            .map(|c| c.id.clone())
            .unwrap_or_else(|| DEFAULT_CAT_ID.to_string())
    }

    pub fn active_cat_id(&self) -> String {
        Self::resolve_active_cat_id(&self.profile.equip_mode, &self.catalog)
    }

    pub fn profile(&self) -> &ProfileState {
        &self.profile
    }

    /// Switches to another day, continuing from whatever was already recorded for it.
    pub fn set_today(&mut self, today: DailyStats) {
        self.today = today;
    }

    pub fn today(&self) -> &DailyStats {
        &self.today
    }

    pub fn record_pet(&mut self, cat_id: &str) {
        self.today.pets = self.today.pets.saturating_add(1);
        let entry = self.today.cat_pets.entry(cat_id.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn record_nap(&mut self, cat_id: &str) {
        self.today.naps = self.today.naps.saturating_add(1);
        let entry = self.today.cat_naps.entry(cat_id.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn record_treat(&mut self, cat_id: &str) {
        self.today.treats = self.today.treats.saturating_add(1);
        let entry = self.today.cat_treats.entry(cat_id.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn set_smart_focus_consent(&mut self, consent: SmartFocusConsent) -> EngineSnapshot {
        self.profile.settings.smart_focus_consent = consent;
        self.snapshot()
    }

    pub fn update_settings(&mut self, settings: UserSettings) -> EngineSnapshot {
        self.profile.settings = settings;
        self.snapshot()
    }

    pub fn set_equip_mode(&mut self, mode: EquipMode) -> EngineSnapshot {
        if let EquipMode::Pinned(id) = &mode {
            if !self.catalog.iter().any(|c| &c.id == id) {
                return self.snapshot();
            }
        }
        self.profile.equip_mode = mode;
        self.snapshot()
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let active_id = self.active_cat_id();
        let active_prog = self
            .profile
            .cat_progress
            .get(&active_id)
            .cloned()
            .unwrap_or_default();

        let cat_progress: BTreeMap<String, CatProgressSnapshot> = self
            .catalog
            .iter()
            .map(|cat| {
                let prog = self
                    .profile
                    .cat_progress
                    .get(&cat.id)
                    .cloned()
                    .unwrap_or_default();
                (
                    cat.id.clone(),
                    CatProgressSnapshot {
                        level: prog.level,
                        current_xp: prog.current_xp,
                        next_level_xp: xp_for_next_level(prog.level),
                        total_xp: prog.total_xp,
                    },
                )
            })
            .collect();

        EngineSnapshot {
            level: active_prog.level,
            current_xp: active_prog.current_xp,
            next_level_xp: xp_for_next_level(active_prog.level),
            multiplier: self.last_multiplier,
            streak_seconds: self.last_streak_seconds,
            mood: self.last_mood,
            prestige_stars: self.profile.prestige_stars,
            today: self.today.clone(),
            unlocked_memes: self.profile.unlocked_memes.clone(),
            equip_mode: self.profile.equip_mode.clone(),
            settings: self.profile.settings.clone(),
            cat_progress,
        }
    }

    pub fn tick(
        &mut self,
        today_date: &str,
        delta: InputDelta,
        detected_category: Option<WorkCategory>,
    ) -> (EngineSnapshot, Vec<DomainEvent>) {
        self.tick_with_app(today_date, delta, detected_category, None)
    }

    pub fn tick_with_app(
        &mut self,
        today_date: &str,
        delta: InputDelta,
        detected_category: Option<WorkCategory>,
        active_app: Option<&str>,
    ) -> (EngineSnapshot, Vec<DomainEvent>) {
        let mut events = Vec::new();

        if self.today.date != today_date {
            events.push(DomainEvent::DailyRollover {
                completed_day: self.today.clone(),
            });
            self.today = DailyStats::new(today_date);
        }

        if self.celebrating_remaining_ticks > 0 {
            self.celebrating_remaining_ticks -= 1;
        }

        let focus_out = self.focus.tick(
            delta.has_any_activity(),
            detected_category,
            self.profile.settings.smart_focus_consent,
        );
        self.last_multiplier = focus_out.multiplier;
        self.last_streak_seconds = focus_out.streak_seconds;

        self.today.keys = self.today.keys.saturating_add(delta.keys as u64);
        self.today.clicks = self.today.clicks.saturating_add(delta.clicks as u64);
        self.today.scrolls = self.today.scrolls.saturating_add(delta.scroll_ticks as u64);
        self.today.distance_px = self
            .today
            .distance_px
            .saturating_add(delta.mouse_distance_px as u64);

        if focus_out.is_active_for_heartbeat {
            self.today.active_seconds = self.today.active_seconds.saturating_add(1);
            if let Some(app_name) = active_app {
                let entry = self
                    .today
                    .app_seconds
                    .entry(app_name.to_string())
                    .or_insert(0);
                *entry = entry.saturating_add(1);
            }
        }
        self.today.longest_streak_seconds = self
            .today
            .longest_streak_seconds
            .max(focus_out.streak_seconds);

        match focus_out.effective_category {
            WorkCategory::VibeCode => {
                self.today.category_seconds.vibe_code =
                    self.today.category_seconds.vibe_code.saturating_add(1);
            }
            WorkCategory::OfficeDocs => {
                self.today.category_seconds.office_docs =
                    self.today.category_seconds.office_docs.saturating_add(1);
            }
            WorkCategory::Neutral if focus_out.is_active_for_heartbeat => {
                self.today.category_seconds.neutral =
                    self.today.category_seconds.neutral.saturating_add(1);
            }
            WorkCategory::Distraction => {
                self.today.category_seconds.distraction =
                    self.today.category_seconds.distraction.saturating_add(1);
            }
            _ => {}
        }

        let active_id = self.active_cat_id();
        let active_entry = self
            .profile
            .cat_progress
            .entry(active_id)
            .or_insert_with(CatProgress::default);

        let prog = apply_tick_xp(
            active_entry.level,
            active_entry.current_xp,
            &delta,
            focus_out.is_active_for_heartbeat,
            focus_out.multiplier,
            &mut self.xp_acc,
        );

        active_entry.level = prog.new_level;
        active_entry.current_xp = prog.new_current_xp;
        active_entry.total_xp = active_entry.total_xp.saturating_add(prog.gained_xp);

        // Mirror active cat level/xp on top-level profile fields for backward compatibility.
        self.profile.level = active_entry.level;
        self.profile.current_xp = active_entry.current_xp;
        self.profile.total_lifetime_xp = self
            .profile
            .total_lifetime_xp
            .saturating_add(prog.gained_xp);
        self.profile.prestige_stars = self
            .profile
            .prestige_stars
            .saturating_add(prog.prestige_gained);

        for &lv in &prog.levels_gained {
            events.push(DomainEvent::LevelUp { new_level: lv });
            self.celebrating_remaining_ticks = 6;
        }

        self.last_mood = if focus_out.effective_category == WorkCategory::Idle {
            CatMood::SleepyIdle
        } else if focus_out.effective_category == WorkCategory::Distraction
            && focus_out.distraction_seconds >= DISTRACTION_NUDGE_SECS
        {
            CatMood::JudgingDistraction
        } else if self.celebrating_remaining_ticks > 0 {
            CatMood::Celebrating
        } else if delta.keys >= 3 || (delta.keys > 0 && delta.clicks > 0) {
            CatMood::BongoTyping
        } else if focus_out.streak_seconds >= 3600 && delta.scroll_ticks == 0 {
            CatMood::DeepFlow
        } else if delta.scroll_ticks > 0 && delta.keys == 0 {
            CatMood::ReadingFocus
        } else {
            CatMood::ChillVibing
        };

        (self.snapshot(), events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::cats;

    #[test]
    fn transitions_moods_accurately_across_typing_reading_vibing_distraction_and_sleep() {
        let mut profile = ProfileState::default();
        profile.settings.smart_focus_consent = SmartFocusConsent::Granted;
        let mut engine = CompanionEngine::new(profile, DailyStats::new("2026-12-27"), cats());

        let (snap_type, _) = engine.tick(
            "2026-12-27",
            InputDelta {
                keys: 8,
                ..Default::default()
            },
            Some(WorkCategory::VibeCode),
        );
        assert_eq!(snap_type.mood, CatMood::BongoTyping);

        let (snap_read, _) = engine.tick(
            "2026-12-27",
            InputDelta {
                scroll_ticks: 4,
                ..Default::default()
            },
            Some(WorkCategory::OfficeDocs),
        );
        assert_eq!(snap_read.mood, CatMood::ReadingFocus);

        let (snap_vibe, _) = engine.tick(
            "2026-12-27",
            InputDelta::default(),
            Some(WorkCategory::VibeCode),
        );
        assert_eq!(snap_vibe.mood, CatMood::ChillVibing);

        let mut last_snap = snap_vibe;
        for _ in 0..185 {
            let (s, _) = engine.tick(
                "2026-12-27",
                InputDelta {
                    clicks: 1,
                    ..Default::default()
                },
                Some(WorkCategory::Distraction),
            );
            last_snap = s;
        }
        assert_eq!(last_snap.mood, CatMood::JudgingDistraction);

        for _ in 0..200 {
            let (s, _) = engine.tick(
                "2026-12-27",
                InputDelta::default(),
                Some(WorkCategory::VibeCode),
            );
            last_snap = s;
        }
        assert_eq!(last_snap.mood, CatMood::SleepyIdle);
    }

    #[test]
    fn all_curated_cats_are_available_immediately_without_level_gating() {
        let mut engine = CompanionEngine::new(
            ProfileState::default(),
            DailyStats::new("2026-12-27"),
            cats(),
        );
        for cat in cats() {
            let mode = EquipMode::Pinned(cat.id);
            assert_eq!(engine.set_equip_mode(mode.clone()).equip_mode, mode);
        }
        assert_eq!(engine.profile().unlocked_memes.len(), cats().len());
        assert_eq!(engine.snapshot().level, 1);
    }

    #[test]
    fn levels_up_only_the_active_cat_independently() {
        let mut engine = CompanionEngine::new(
            ProfileState::default(),
            DailyStats::new("2026-12-27"),
            cats(),
        );

        engine.set_equip_mode(EquipMode::Pinned("popcat".into()));

        let mut all_events = Vec::new();
        let mut final_snap = engine.snapshot();
        for _ in 0..9 {
            let (s, evs) = engine.tick(
                "2026-12-27",
                InputDelta {
                    keys: 18,
                    ..Default::default()
                },
                None,
            );
            final_snap = s;
            all_events.extend(evs);
        }

        assert_eq!(final_snap.level, 2);
        assert_eq!(final_snap.cat_progress["popcat"].level, 2);
        assert_eq!(final_snap.cat_progress["bongo_classic"].level, 1);
        assert!(all_events
            .iter()
            .any(|e| matches!(e, DomainEvent::LevelUp { new_level: 2 })));
        assert!(!all_events
            .iter()
            .any(|e| matches!(e, DomainEvent::MemeUnlocked { .. })));

        // Switching back to Bông shows Bông's own level 1.
        let bong_snap = engine.set_equip_mode(EquipMode::Pinned("bongo_classic".into()));
        assert_eq!(bong_snap.level, 1);
        assert_eq!(bong_snap.current_xp, 0);
    }

    #[test]
    fn migrates_legacy_v1_profile_and_removed_cat_selection_gracefully() {
        let mut legacy = ProfileState::default();
        legacy.schema_version = 1;
        legacy.level = 5;
        legacy.current_xp = 320;
        legacy.equip_mode = EquipMode::Pinned("pikachu".into());

        let engine = CompanionEngine::new(legacy, DailyStats::new("2026-12-27"), cats());
        let snap = engine.snapshot();
        assert_eq!(snap.equip_mode, EquipMode::Pinned("bongo_classic".into()));
        assert_eq!(snap.level, 5);
        assert_eq!(snap.current_xp, 320);
        assert_eq!(snap.cat_progress["bongo_classic"].level, 5);
        assert_eq!(snap.cat_progress["popcat"].level, 1);
    }

    #[test]
    fn rolls_over_midnight_and_year_end_without_losing_xp_level_or_streak() {
        let mut profile = ProfileState::default();
        profile.schema_version = 1;
        profile.level = 5;
        profile.current_xp = 320;
        let mut engine = CompanionEngine::new(profile, DailyStats::new("2026-12-31"), cats());

        for _ in 0..10 {
            engine.tick(
                "2026-12-31",
                InputDelta {
                    keys: 10,
                    clicks: 2,
                    ..Default::default()
                },
                None,
            );
        }
        assert_eq!(engine.today().keys, 100);

        let (snap_new_day, events) = engine.tick(
            "2027-01-01",
            InputDelta {
                keys: 5,
                ..Default::default()
            },
            None,
        );

        assert!(events.iter().any(|e| matches!(
            e,
            DomainEvent::DailyRollover { completed_day }
                if completed_day.date == "2026-12-31" && completed_day.keys == 100
        )));
        assert_eq!(snap_new_day.today.date, "2027-01-01");
        assert_eq!(snap_new_day.today.keys, 5);
        assert_eq!(snap_new_day.level, 5);
        assert!(snap_new_day.current_xp > 320);
        assert_eq!(snap_new_day.streak_seconds, 11);
    }
}
