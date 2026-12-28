use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDelta {
    pub keys: u32,
    pub clicks: u32,
    pub scroll_ticks: u32,
    pub mouse_distance_px: u32,
}

impl InputDelta {
    pub fn has_any_activity(&self) -> bool {
        self.keys > 0 || self.clicks > 0 || self.scroll_ticks > 0 || self.mouse_distance_px >= 120
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkCategory {
    VibeCode,
    OfficeDocs,
    Neutral,
    Distraction,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartFocusConsent {
    Unset,
    Granted,
    Denied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "memeId", rename_all = "camelCase")]
pub enum EquipMode {
    SmartAutoMorph,
    Pinned(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CornerAnchor {
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CatMood {
    BongoTyping,
    ChillVibing,
    ReadingFocus,
    DeepFlow,
    JudgingDistraction,
    SleepyIdle,
    Celebrating,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatOutfit {
    #[serde(default)]
    pub hat: Option<String>,
    #[serde(default)]
    pub glasses: Option<String>,
    #[serde(default)]
    pub collar: Option<String>,
    #[serde(default)]
    pub prop: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSettings {
    pub smart_focus_consent: SmartFocusConsent,
    pub browser_keyword_nudge: bool,
    pub ghost_lock: bool,
    pub sound_enabled: bool,
    #[serde(default = "default_follow_cursor")]
    pub follow_cursor: bool,
    pub corner: CornerAnchor,
    #[serde(default)]
    pub hat: Option<String>,
    #[serde(default)]
    pub glasses: Option<String>,
    #[serde(default)]
    pub collar: Option<String>,
    #[serde(default)]
    pub prop: Option<String>,
    #[serde(default)]
    pub desk_skin: Option<String>,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default)]
    pub active_cats: Vec<String>,
    #[serde(default)]
    pub cat_outfits: BTreeMap<String, CatOutfit>,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default = "default_break_reminder")]
    pub break_reminder: bool,
}

fn default_follow_cursor() -> bool {
    true
}

fn default_break_reminder() -> bool {
    true
}

fn default_scale() -> f32 {
    1.0
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            smart_focus_consent: SmartFocusConsent::Unset,
            browser_keyword_nudge: false,
            ghost_lock: false,
            sound_enabled: false,
            follow_cursor: default_follow_cursor(),
            corner: CornerAnchor::BottomRight,
            hat: None,
            glasses: None,
            collar: None,
            prop: None,
            desk_skin: None,
            scale: default_scale(),
            active_cats: Vec::new(),
            cat_outfits: BTreeMap::new(),
            auto_start: false,
            break_reminder: default_break_reminder(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategorySeconds {
    pub vibe_code: u32,
    pub office_docs: u32,
    pub neutral: u32,
    pub distraction: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStats {
    pub date: String,
    pub keys: u64,
    pub clicks: u64,
    pub scrolls: u64,
    pub distance_px: u64,
    #[serde(default)]
    pub pets: u64,
    #[serde(default)]
    pub naps: u64,
    #[serde(default)]
    pub treats: u64,
    #[serde(default)]
    pub cat_pets: BTreeMap<String, u64>,
    #[serde(default)]
    pub cat_naps: BTreeMap<String, u64>,
    #[serde(default)]
    pub cat_treats: BTreeMap<String, u64>,
    pub active_seconds: u32,
    pub longest_streak_seconds: u32,
    pub category_seconds: CategorySeconds,
    #[serde(default)]
    pub app_seconds: BTreeMap<String, u32>,
}

impl DailyStats {
    pub fn new(date: impl Into<String>) -> Self {
        Self {
            date: date.into(),
            keys: 0,
            clicks: 0,
            scrolls: 0,
            distance_px: 0,
            pets: 0,
            naps: 0,
            treats: 0,
            cat_pets: BTreeMap::new(),
            cat_naps: BTreeMap::new(),
            cat_treats: BTreeMap::new(),
            active_seconds: 0,
            longest_streak_seconds: 0,
            category_seconds: CategorySeconds::default(),
            app_seconds: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatProgress {
    pub level: u32,
    pub current_xp: u64,
    pub total_xp: u64,
}

impl Default for CatProgress {
    fn default() -> Self {
        Self {
            level: 1,
            current_xp: 0,
            total_xp: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatProgressSnapshot {
    pub level: u32,
    pub current_xp: u64,
    pub next_level_xp: u64,
    pub total_xp: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileState {
    pub schema_version: u32,
    pub level: u32,
    pub current_xp: u64,
    pub total_lifetime_xp: u64,
    pub unlocked_memes: Vec<String>,
    pub equip_mode: EquipMode,
    pub prestige_stars: u32,
    pub settings: UserSettings,
    #[serde(default)]
    pub cat_progress: BTreeMap<String, CatProgress>,
}

impl Default for ProfileState {
    fn default() -> Self {
        Self {
            schema_version: 2,
            level: 1,
            current_xp: 0,
            total_lifetime_xp: 0,
            unlocked_memes: vec!["bongo_classic".to_string()],
            equip_mode: EquipMode::SmartAutoMorph,
            prestige_stars: 0,
            settings: UserSettings::default(),
            cat_progress: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSnapshot {
    pub level: u32,
    pub current_xp: u64,
    pub next_level_xp: u64,
    pub multiplier: f32,
    pub streak_seconds: u32,
    pub mood: CatMood,
    pub prestige_stars: u32,
    pub today: DailyStats,
    pub unlocked_memes: Vec<String>,
    pub equip_mode: EquipMode,
    pub settings: UserSettings,
    pub cat_progress: BTreeMap<String, CatProgressSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum DomainEvent {
    LevelUp { new_level: u32 },
    MemeUnlocked { meme_id: String },
    DailyRollover { completed_day: DailyStats },
}
