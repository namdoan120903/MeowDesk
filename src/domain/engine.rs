//! Counts what the user does each second, and turns it into progress and a mood for the cats.

use std::collections::BTreeMap;

use super::{
    focus::{FocusTracker, DEEP_WORK_SECS, DISTRACTION_NUDGE_SECS},
    profile::normalize,
    progression::{xp_for_care, xp_for_second},
    types::{
        AppUse, CatMoments, CatMood, DailyStats, EngineSnapshot, InputDelta, ProfileState,
        UserSettings, WorkCategory,
    },
};

const CELEBRATION_SECS: u8 = 6;

pub struct CompanionEngine {
    profile: ProfileState,
    today: DailyStats,
    focus: FocusTracker,
    mood: CatMood,
    streak_seconds: u32,
    celebrating_secs: u8,
}

impl CompanionEngine {
    pub fn new(mut profile: ProfileState, today: DailyStats) -> Self {
        normalize(&mut profile);
        Self {
            profile,
            today,
            focus: FocusTracker::default(),
            mood: CatMood::ChillVibing,
            streak_seconds: 0,
            celebrating_secs: 0,
        }
    }

    pub fn profile(&self) -> &ProfileState {
        &self.profile
    }

    pub fn settings(&self) -> &UserSettings {
        &self.profile.settings
    }

    pub fn set_settings(&mut self, settings: UserSettings) {
        self.profile.settings = settings;
        normalize(&mut self.profile);
    }

    pub fn today(&self) -> &DailyStats {
        &self.today
    }

    /// Switches to another day, continuing from whatever was already recorded for it.
    pub fn set_today(&mut self, today: DailyStats) {
        self.today = today;
    }

    pub fn mood(&self) -> CatMood {
        self.mood
    }

    /// Whether the user has been working for a long time, whatever they do right now.
    pub fn is_deep_work(&self) -> bool {
        self.streak_seconds >= DEEP_WORK_SECS
    }

    /// How long the user has been working without a break.
    pub fn streak_seconds(&self) -> u32 {
        self.streak_seconds
    }

    /// Everything the panel shows.
    pub fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            today: self.today.clone(),
            settings: self.profile.settings.clone(),
            cat_progress: self.profile.cat_progress.clone(),
        }
    }

    pub fn record_moments(&mut self, cat: &str, moments: CatMoments) {
        let care_before = self.care_xp(cat);
        let today = &mut self.today;
        for (count, all, by_cat) in [
            (moments.pets, &mut today.pets, &mut today.cat_pets),
            (moments.naps, &mut today.naps, &mut today.cat_naps),
            (moments.treats, &mut today.treats, &mut today.cat_treats),
        ] {
            if count > 0 {
                *all = all.saturating_add(count.into());
                add_for_cat(by_cat, cat, count.into());
            }
        }
        let xp = self.care_xp(cat) - care_before;
        if xp > 0 {
            self.gain_xp(&[cat.to_string()], xp);
        }
    }

    /// The experience that a cat got today for pets and treats. Naps give none.
    fn care_xp(&self, cat: &str) -> u64 {
        let of = |by_cat: &BTreeMap<String, u64>| by_cat.get(cat).copied().unwrap_or(0);
        xp_for_care(of(&self.today.cat_pets), of(&self.today.cat_treats))
    }

    /// The user was away, for example because the computer slept.
    pub fn take_break(&mut self) {
        self.focus = FocusTracker::default();
        self.streak_seconds = 0;
    }

    /// Counts one second. `app` is `None` while the user does not share which app they use.
    pub fn tick(&mut self, input: InputDelta, app: Option<&AppUse>) {
        self.celebrating_secs = self.celebrating_secs.saturating_sub(1);
        let category = app.map(|app| app.category);
        let focus = self.focus.tick(input.has_any_activity(), category);
        self.streak_seconds = focus.streak_seconds;

        let today = &mut self.today;
        today.keys = today.keys.saturating_add(input.keys.into());
        today.clicks = today.clicks.saturating_add(input.clicks.into());
        today.scrolls = today.scrolls.saturating_add(input.scroll_ticks.into());
        today.distance_px = today
            .distance_px
            .saturating_add(input.mouse_distance_px.into());
        today.longest_streak_seconds = today.longest_streak_seconds.max(focus.streak_seconds);
        if focus.is_working {
            count_second(&mut today.active_seconds);
            if let Some(name) = app.and_then(|app| app.name.as_ref()) {
                count_app_second(&mut today.app_seconds, name);
            }
        }
        for cat in &self.profile.settings.active_cats {
            for (count, by_cat) in [
                (input.keys, &mut today.cat_keys),
                (input.clicks, &mut today.cat_clicks),
                (focus.is_working.into(), &mut today.cat_seconds),
            ] {
                add_for_cat(by_cat, cat, count.into());
            }
        }
        let seconds = &mut today.category_seconds;
        match focus.category {
            WorkCategory::VibeCode => count_second(&mut seconds.vibe_code),
            WorkCategory::OfficeDocs => count_second(&mut seconds.office_docs),
            WorkCategory::Neutral => count_second(&mut seconds.neutral),
            WorkCategory::Distraction => count_second(&mut seconds.distraction),
            WorkCategory::Idle => {}
        }

        // All cats on the desk get the same.
        let cats = self.profile.settings.active_cats.clone();
        self.gain_xp(&cats, xp_for_second(&input, focus.is_present));
        self.mood = if focus.category == WorkCategory::Idle {
            CatMood::SleepyIdle
        } else if focus.distraction_seconds >= DISTRACTION_NUDGE_SECS {
            CatMood::JudgingDistraction
        } else if self.celebrating_secs > 0 {
            CatMood::Celebrating
        } else if input.keys >= 3 || (input.keys > 0 && input.clicks > 0) {
            CatMood::BongoTyping
        } else if focus.streak_seconds >= DEEP_WORK_SECS && input.scroll_ticks == 0 {
            CatMood::DeepFlow
        } else if input.scroll_ticks > 0 && input.keys == 0 {
            CatMood::ReadingFocus
        } else {
            CatMood::ChillVibing
        };
    }

    /// Gives each of these cats the experience, and celebrates when one reaches a new level.
    fn gain_xp(&mut self, cats: &[String], xp: u64) {
        let profile = &mut self.profile;
        for id in cats {
            if let Some(cat) = profile.cat_progress.get_mut(id) {
                if cat.gain(xp) {
                    self.celebrating_secs = CELEBRATION_SECS;
                }
            }
        }

        // Version 0.2 still reads these.
        if let Some(lead) = profile.cat_progress.get(&profile.settings.active_cats[0]) {
            profile.level = lead.level;
            profile.current_xp = lead.current_xp;
        }
        profile.total_lifetime_xp = profile.total_lifetime_xp.saturating_add(xp);
    }
}

fn add_for_cat(by_cat: &mut BTreeMap<String, u64>, cat: &str, count: u64) {
    // Looks first, because an entry would need a new string every second.
    match by_cat.get_mut(cat) {
        Some(sum) => *sum = sum.saturating_add(count),
        None if count > 0 => {
            by_cat.insert(cat.to_string(), count);
        }
        None => {}
    }
}

fn count_second(seconds: &mut u32) {
    *seconds = seconds.saturating_add(1);
}

fn count_app_second(apps: &mut BTreeMap<String, u32>, name: &str) {
    // Looks first, because an entry would need a new string every second.
    match apps.get_mut(name) {
        Some(seconds) => count_second(seconds),
        None => {
            apps.insert(name.to_string(), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> CompanionEngine {
        CompanionEngine::new(ProfileState::default(), DailyStats::new("2026-12-27"))
    }

    fn app(category: WorkCategory) -> AppUse {
        AppUse {
            category,
            name: Some("Editor".into()),
        }
    }

    fn keys(keys: u32) -> InputDelta {
        InputDelta {
            keys,
            ..Default::default()
        }
    }

    #[test]
    fn the_mood_follows_what_the_user_does() {
        let mut engine = engine();
        let (code, video) = (app(WorkCategory::VibeCode), app(WorkCategory::Distraction));
        engine.tick(keys(8), Some(&code));
        assert_eq!(engine.mood(), CatMood::BongoTyping);

        let scrolling = InputDelta {
            scroll_ticks: 4,
            ..Default::default()
        };
        engine.tick(scrolling, Some(&app(WorkCategory::OfficeDocs)));
        assert_eq!(engine.mood(), CatMood::ReadingFocus);

        engine.tick(InputDelta::default(), Some(&code));
        assert_eq!(engine.mood(), CatMood::ChillVibing);

        let clicking = InputDelta {
            clicks: 1,
            ..Default::default()
        };
        for _ in 0..185 {
            engine.tick(clicking, Some(&video));
        }
        assert_eq!(engine.mood(), CatMood::JudgingDistraction);

        for _ in 0..200 {
            engine.tick(InputDelta::default(), Some(&code));
        }
        assert_eq!(engine.mood(), CatMood::SleepyIdle);
        assert!(engine.today().app_seconds["Editor"] > 100);
    }

    #[test]
    fn cats_on_the_desk_count_the_work_and_level_up() {
        let mut engine = engine();
        let mut settings = engine.settings().clone();
        settings.active_cats = vec!["popcat".into(), "tuxedo".into()];
        engine.set_settings(settings.clone());
        for _ in 0..20 {
            engine.tick(keys(9), None);
        }
        assert_eq!(engine.mood(), CatMood::Celebrating);
        settings.active_cats = vec!["popcat".into()];
        engine.set_settings(settings);
        engine.tick(keys(5), None);

        let today = engine.today();
        assert_eq!((today.keys, today.active_seconds), (185, 21));
        let of = |cat: &str| (today.cat_keys[cat], today.cat_seconds[cat]);
        assert_eq!((of("popcat"), of("tuxedo")), ((185, 21), (180, 20)));
        assert!(today.cat_clicks.is_empty());

        let progress = &engine.profile().cat_progress;
        let xp = |cat: &str| (progress[cat].level, progress[cat].total_xp);
        assert_eq!((xp("popcat"), xp("tuxedo")), ((2, 206), (2, 200)));
        assert_eq!(xp("bongo_classic"), (1, 0));
        assert_eq!(engine.profile().level, 2);
    }

    #[test]
    fn app_tracking_makes_no_difference_for_the_level() {
        let kinds = [
            None,
            Some(WorkCategory::VibeCode),
            Some(WorkCategory::Distraction),
        ];
        let totals = kinds.map(|kind| {
            let (mut engine, app) = (engine(), kind.map(app));
            engine.tick(keys(1), app.as_ref());
            for _ in 0..1_000 {
                engine.tick(InputDelta::default(), app.as_ref());
            }
            engine.profile().total_lifetime_xp
        });
        assert!(totals[0] > 10 && totals.iter().all(|xp| *xp == totals[0]));
    }

    #[test]
    fn a_new_day_keeps_the_streak_and_the_experience() {
        let mut engine = engine();
        for _ in 0..10 {
            engine.tick(keys(10), None);
        }
        assert_eq!(engine.today().keys, 100);
        let xp = engine.profile().total_lifetime_xp;
        engine.set_today(DailyStats::new("2026-12-28"));
        engine.tick(keys(5), None);
        assert_eq!(engine.today().keys, 5);
        assert!(engine.profile().total_lifetime_xp > xp);
        assert_eq!(engine.streak_seconds(), 11);

        engine.take_break();
        engine.tick(keys(5), None);
        assert_eq!(engine.streak_seconds(), 1);
    }

    #[test]
    fn moments_count_for_the_day_and_for_the_cat() {
        let mut engine = engine();
        let moments = CatMoments {
            pets: 2,
            naps: 0,
            treats: 1,
        };
        engine.record_moments("popcat", moments);
        engine.record_moments("tuxedo", moments);
        let today = engine.today();
        assert_eq!((today.pets, today.naps, today.treats), (4, 0, 2));
        assert_eq!(today.cat_pets["popcat"], 2);
        assert!(today.cat_naps.is_empty());
    }

    #[test]
    fn only_the_cat_that_gets_care_gains_from_it() {
        let mut engine = engine();
        let care = |pets, naps, treats| CatMoments { pets, naps, treats };
        engine.record_moments("popcat", care(4, 0, 2));
        engine.record_moments("popcat", care(0, 5, 0));
        let xp = |engine: &CompanionEngine, cat| engine.profile().cat_progress[cat].total_xp;
        assert_eq!((xp(&engine, "popcat"), xp(&engine, "tuxedo")), (240, 0));
        engine.tick(InputDelta::default(), None);
        assert_eq!(engine.celebrating_secs, CELEBRATION_SECS - 1);

        // There is a limit, which starts again on the next day.
        for _ in 0..100 {
            engine.record_moments("popcat", care(1, 0, 1));
        }
        assert_eq!(xp(&engine, "popcat"), 1_800);
        engine.set_today(DailyStats::new("2026-12-28"));
        engine.record_moments("popcat", care(1, 0, 0));
        assert_eq!(xp(&engine, "popcat"), 1_830);
    }
}
