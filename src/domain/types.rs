//! What the parts of the app tell each other, and what is written to save files.
//! Version 0.2 must still be able to read a save, so never remove or rename a saved field.

use std::collections::BTreeMap;

use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};

use super::catalog::{DeskTheme, GearSlot};

/// What the user did since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkCategory {
    VibeCode,
    OfficeDocs,
    Neutral,
    Distraction,
    Idle,
}

/// The app in the foreground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUse {
    pub category: WorkCategory,
    /// `None` when the app should not be listed, such as the lock screen.
    pub name: Option<String>,
}

/// What happened to a cat, as counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatMoments {
    pub pets: u32,
    pub naps: u32,
    pub treats: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartFocusConsent {
    #[default]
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CornerAnchor {
    #[default]
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl CatOutfit {
    /// The id of the item in this slot.
    pub fn slot_mut(&mut self, slot: GearSlot) -> &mut Option<String> {
        match slot {
            GearSlot::Hat => &mut self.hat,
            GearSlot::Glasses => &mut self.glasses,
            GearSlot::Collar => &mut self.collar,
            GearSlot::Prop => &mut self.prop,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TypingSound {
    #[default]
    Off,
    // From soft to strong.
    Thock,
    Creamy,
    Poppy,
    Clacky,
    Clicky,
}

impl TypingSound {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Thock,
        Self::Creamy,
        Self::Poppy,
        Self::Clacky,
        Self::Clicky,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Volume {
    Quiet,
    #[default]
    Normal,
    Loud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSettings {
    #[serde(deserialize_with = "known_or_default")]
    pub smart_focus_consent: SmartFocusConsent,
    /// Not used any more.
    pub browser_keyword_nudge: bool,
    /// Clicks go through the cats to whatever is behind them.
    pub ghost_lock: bool,
    /// Turns every sound on or off. The fields below choose which ones are heard.
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub cat_sounds: bool,
    /// Saves from before there was a choice always had a typing sound.
    #[serde(default = "creamy_typing", deserialize_with = "known_or_default")]
    pub typing_sound: TypingSound,
    #[serde(default, deserialize_with = "known_or_default")]
    pub volume: Volume,
    #[serde(default = "default_true")]
    pub follow_cursor: bool,
    #[serde(deserialize_with = "known_or_default")]
    pub corner: CornerAnchor,
    /// From before each cat had its own outfit. Loading a save moves it to `cat_outfits`.
    #[serde(flatten, skip_serializing)]
    pub old_outfit: CatOutfit,
    /// `None` gives each cat its own theme.
    #[serde(default, deserialize_with = "known_or_default")]
    pub desk_skin: Option<DeskTheme>,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default)]
    pub active_cats: Vec<String>,
    #[serde(default)]
    pub cat_outfits: BTreeMap<String, CatOutfit>,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default = "default_true")]
    pub break_reminder: bool,
    #[serde(default = "default_true")]
    pub hide_in_fullscreen: bool,
    #[serde(default = "default_true")]
    pub peek_with_ctrl: bool,
}

/// Reads a choice. One that only a newer version knows becomes the default, because an error
/// here would make the whole save, with all the progress in it, count as broken.
fn known_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let choice = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(choice).unwrap_or_default())
}

fn default_true() -> bool {
    true
}

fn creamy_typing() -> TypingSound {
    TypingSound::Creamy
}

impl UserSettings {
    pub fn outfit(&self, cat: &str) -> CatOutfit {
        self.cat_outfits.get(cat).cloned().unwrap_or_default()
    }

    /// Whether the cats meow.
    pub fn hears_cats(&self) -> bool {
        self.sound_enabled && self.cat_sounds
    }

    /// The typing sound that is heard now.
    pub fn heard_typing(&self) -> TypingSound {
        if self.sound_enabled {
            self.typing_sound
        } else {
            TypingSound::Off
        }
    }

    /// Chooses what is heard from now on.
    pub fn set_sounds(&mut self, cats: bool, typing: TypingSound) {
        self.cat_sounds = cats;
        self.typing_sound = typing;
        self.sound_enabled = cats || typing != TypingSound::Off;
    }

    /// Mutes everything, or brings back what was heard before.
    pub fn toggle_sound(&mut self) {
        self.sound_enabled = !self.sound_enabled;
        // Turning sounds on must not stay silent.
        if self.typing_sound == TypingSound::Off {
            self.cat_sounds = true;
        }
    }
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
            sound_enabled: true,
            cat_sounds: true,
            typing_sound: TypingSound::Off,
            volume: Volume::Normal,
            follow_cursor: true,
            corner: CornerAnchor::BottomRight,
            old_outfit: CatOutfit::default(),
            desk_skin: None,
            scale: default_scale(),
            active_cats: Vec::new(),
            cat_outfits: BTreeMap::new(),
            auto_start: false,
            break_reminder: true,
            hide_in_fullscreen: true,
            peek_with_ctrl: true,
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
    /// What was done while each cat was on the desk. Cats that sit together all count it.
    #[serde(default)]
    pub cat_keys: BTreeMap<String, u64>,
    #[serde(default)]
    pub cat_clicks: BTreeMap<String, u64>,
    #[serde(default)]
    pub cat_seconds: BTreeMap<String, u64>,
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
            cat_keys: BTreeMap::new(),
            cat_clicks: BTreeMap::new(),
            cat_seconds: BTreeMap::new(),
            cat_pets: BTreeMap::new(),
            cat_naps: BTreeMap::new(),
            cat_treats: BTreeMap::new(),
            active_seconds: 0,
            longest_streak_seconds: 0,
            category_seconds: CategorySeconds::default(),
            app_seconds: BTreeMap::new(),
        }
    }

    /// Whether the work of each cat is known. Version 0.3 only counted all of it together.
    pub fn knows_cats(&self) -> bool {
        self.keys == 0 || !self.cat_keys.is_empty()
    }

    /// The same day with the keys, clicks and time of one cat instead of all of them.
    pub fn of_cat(&self, cat: &str) -> Self {
        let of = |by_cat: &BTreeMap<String, u64>| by_cat.get(cat).copied().unwrap_or(0);
        Self {
            keys: of(&self.cat_keys),
            clicks: of(&self.cat_clicks),
            active_seconds: of(&self.cat_seconds).try_into().unwrap_or(u32::MAX),
            pets: of(&self.cat_pets),
            naps: of(&self.cat_naps),
            treats: of(&self.cat_treats),
            ..self.clone()
        }
    }

    /// Adds what the week view shows of another day.
    pub fn add_counts(&mut self, day: &DailyStats) {
        self.keys += day.keys;
        self.clicks += day.clicks;
        self.pets += day.pets;
        self.naps += day.naps;
        self.treats += day.treats;
        self.active_seconds = self.active_seconds.saturating_add(day.active_seconds);
        for (sum, more) in [
            (&mut self.cat_keys, &day.cat_keys),
            (&mut self.cat_clicks, &day.cat_clicks),
            (&mut self.cat_seconds, &day.cat_seconds),
            (&mut self.cat_pets, &day.cat_pets),
            (&mut self.cat_naps, &day.cat_naps),
            (&mut self.cat_treats, &day.cat_treats),
        ] {
            for (id, n) in more {
                *sum.entry(id.clone()).or_default() += n;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatProgress {
    /// Follows from `total_xp`, like `current_xp`. Older versions read both.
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

/// What the panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineSnapshot {
    pub today: DailyStats,
    pub settings: UserSettings,
    pub cat_progress: BTreeMap<String, CatProgress>,
}
