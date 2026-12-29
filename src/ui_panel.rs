//! 100% pure-Rust native Settings Panel rendered via `tiny-skia`, `resvg`, and `fontdue`.
//! Matches the MeowDesk dark lavender palette, 4-tab layout (Stats / Cats / Gear / Settings),
//! and live vector cat/gear previews with zero WebView dependency.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, IntRect, LineCap, LineJoin, LinearGradient,
    Paint, Path, PathBuilder, Pixmap, PixmapPaint, Point, Rect as SkRect, SpreadMode, Stroke,
    Transform,
};
use resvg::usvg;

use crate::art::{items, Item, Painter, Pose};
use crate::domain::catalog::{cats, Cat};
use crate::domain::types::{
    CatOutfit, EngineSnapshot, EquipMode, SmartFocusConsent, UserSettings,
};

pub const PANEL_LOGICAL_W: f32 = 362.0;
pub const PANEL_LOGICAL_H: f32 = 410.0;

// Exact MeowDesk palette from overlay.css
const C_BASE: [u8; 4] = [0x21, 0x1e, 0x2b, 255];
const C_BORDER: [u8; 4] = [0x51, 0x49, 0x60, 255];
const C_TAB_BG: [u8; 4] = [0x17, 0x15, 0x20, 255];
const C_TILE: [u8; 4] = [0x30, 0x2c, 0x3e, 255];
const C_TILE_HOVER: [u8; 4] = [0x40, 0x39, 0x51, 255];
const C_TILE_ACTIVE: [u8; 4] = [0x44, 0x31, 0x44, 255];
const C_CHIP_ACTIVE: [u8; 4] = [0x49, 0x36, 0x4c, 255];
const C_PINK: [u8; 4] = [0xff, 0xab, 0xc4, 255];
const C_PINK_INK: [u8; 4] = [0x36, 0x1f, 0x32, 255];
const C_LILAC: [u8; 4] = [0xc5, 0xb5, 0xff, 255];
const C_LILAC_HOVER: [u8; 4] = [0xdd, 0xd0, 0xff, 255];
const C_MUTED: [u8; 4] = [0xc3, 0xbb, 0xd3, 255];
const C_RULE: [u8; 4] = [0x44, 0x3e, 0x54, 255];
const C_DIVIDER: [u8; 4] = [0x55, 0x4b, 0x67, 255];
const C_WHITE: [u8; 4] = [0xff, 0xf8, 0xff, 255];
const C_SOFT_LAV: [u8; 4] = [0xe5, 0xda, 0xfc, 255];
const C_TOGGLE_OFF: [u8; 4] = [0x57, 0x50, 0x63, 255];
const C_TOGGLE_KNOB_ON: [u8; 4] = [0x38, 0x26, 0x37, 255];
const C_SKY_0: [u8; 4] = [0x43, 0x37, 0x5e, 255];
const C_SKY_1: [u8; 4] = [0x53, 0x43, 0x73, 255];
const C_MINT: [u8; 4] = [0x88, 0xda, 0xcb, 255];
const C_BAR_TONES: [[u8; 4]; 4] = [
    [0xff, 0xab, 0xc4, 255],
    [0xc5, 0xb5, 0xff, 255],
    [0x88, 0xda, 0xcb, 255],
    [0xff, 0xd1, 0x97, 255],
];

const ICON_PAW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffabc4"><g transform="rotate(-14 12 12)"><ellipse cx="5" cy="10" rx="2" ry="2.7"/><ellipse cx="10" cy="6" rx="2" ry="3"/><ellipse cx="16" cy="6" rx="2" ry="3"/><ellipse cx="20" cy="11" rx="2" ry="2.7"/><path d="M6 18Q12 5 19 18Q20 23 13 21Q5 23 6 18Z"/></g></svg>"##;
const ICON_SKY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 330 100"><path fill="#ffdfa9" d="M155 13a12 12 0 1 0 14 16q-16 1-14-16Z"/><path fill="#ffedcd" d="m187 39 2 6 6 2-6 2-2 6-2-6-6-2 6-2ZM302 12l2 5 5 2-5 2-2 5-2-5-5-2 5-2ZM145 68l1 4 4 1-4 1-1 4-1-4-4-1 4-1Z"/><g fill="#c5b5ff"><circle cx="205" cy="17" r="2"/><circle cx="317" cy="47" r="1.5"/><circle cx="173" cy="78" r="2"/></g></svg>"##;

fn icon_svg(name: &str, color_hex: &str) -> String {
    let body = match name {
        "stats" => r#"<path d="M5 19v-6m7 6V5m7 14V9" stroke-width="3"/>"#,
        "cats" => r#"<path d="M3 13V4l6 4q3-1 6 0l6-4v9q0 8-9 8t-9-8Z"/><path d="M8 13v1m8-1v1m-5 2h2"/>"#,
        "hats" => r#"<path d="M5 15Q5 4 12 4t7 11M5 11h14M2 16q10-3 20 0v2q-10 3-20 0Z"/>"#,
        "settings" => r#"<path d="M3 7h3m6 0h9M3 17h9m6 0h3"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>"#,
        "keys" => r#"<rect x="2" y="5" width="20" height="14" rx="3"/><path d="M6 10h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8"/>"#,
        "mouse" => r#"<rect x="5" y="2" width="14" height="20" rx="7"/><path d="M12 6v4"/>"#,
        "heart" => r#"<path d="M12 20C12 20 4 14.8 4 9.5C4 6.5 6.3 4.5 8.8 4.5C10.5 4.5 11.5 5.5 12 6.6C12.5 5.5 13.5 4.5 15.2 4.5C17.7 4.5 20 6.5 20 9.5C20 14.8 12 20 12 20Z"/>"#,
        "sleep" => r#"<path d="M19 14.5C17.8 15.1 16.5 15.4 15.1 15.4C10.8 15.4 7.3 11.9 7.3 7.6C7.3 6.2 7.6 4.9 8.2 3.8C5.2 5 3.2 8 3.2 11.5C3.2 16.1 6.9 19.8 11.5 19.8C15 19.8 18 17.6 19 14.5Z"/>"#,
        "eye_off" => r#"<path d="M3 3l18 18M10.5 10.6a2.5 2.5 0 0 0 3 3M9.9 5.2A9.5 9.5 0 0 1 12 5c5 0 8.8 3.5 10 7a11 11 0 0 1-2.6 4M6.6 6.7A11 11 0 0 0 2 12c1.2 3.5 5 7 10 7a9.7 9.7 0 0 0 4-.8"/>"#,
        "fish" => r#"<path d="M16 12L21 8v8l-5-4ZM3 12c2.2-3.8 6.5-5 10.5-3.4C15.5 9.4 16.5 10.7 16.5 12s-1 2.6-3 3.4C9.5 17 5.2 15.8 3 12Z"/><circle cx="7.5" cy="11.2" r="0.8"/>"#,
        "dice" => r#"<rect x="4" y="4" width="16" height="16" rx="3"/><circle cx="9" cy="9" r="0.9"/><circle cx="15" cy="9" r="0.9"/><circle cx="12" cy="12" r="0.9"/><circle cx="9" cy="15" r="0.9"/><circle cx="15" cy="15" r="0.9"/>"#,
        "undo" => r#"<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#,
        "drop" => r#"<path d="M12 3.5C12 3.5 6 10.2 6 14.2C6 17.6 8.7 20.3 12 20.3C15.3 20.3 18 17.6 18 14.2C18 10.2 12 3.5 12 3.5Z"/>"#,
        "close" => r#"<path d="m6 6 12 12M6 18 18 6"/>"#,
        "check" => r#"<path d="m6 12.5 4 4 8-9" stroke-width="3"/>"#,
        _ => "",
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="{color_hex}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Stats,
    Cats,
    Gear,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearSlot {
    Hat,
    Glasses,
    Collar,
    Prop,
}

impl GearSlot {
    fn as_str(self) -> &'static str {
        match self {
            Self::Hat => "hat",
            Self::Glasses => "glasses",
            Self::Collar => "collar",
            Self::Prop => "prop",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Hat => "Hats",
            Self::Glasses => "Glasses",
            Self::Collar => "Collar",
            Self::Prop => "Desk",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    None,
    Close,
    HideCats,
    FeedCat(Option<String>),
    UpdateSettings(UserSettings),
    UpdateCats(UserSettings, EquipMode),
    AlignCats,
}

#[derive(Clone, Debug, PartialEq)]
enum HitTarget {
    Close,
    HideCats,
    Tab(Tab),
    StatsCat(Option<String>),
    FeedCat,
    EnableAppTracking,
    CatCard(String),
    AlignCats,
    GearCat(String),
    GearSlot(GearSlot),
    GearRandom,
    GearUndo,
    GearItem(GearSlot, Option<String>),
    Scale(f32),
    DeskSkin(Option<String>),
    ToggleSmartFocus,
    ToggleGhostLock,
    ToggleFollowCursor,
    ToggleBreakReminder,
    ToggleAutoStart,
}

#[derive(Clone, Debug)]
struct HitBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    target: HitTarget,
}

impl HitBox {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

struct FontSet {
    regular: Option<Font>,
    bold: Option<Font>,
}

impl FontSet {
    fn load_embedded() -> Self {
        let regular = Font::from_bytes(
            include_bytes!("../assets/fonts/Fredoka-Medium.ttf") as &[u8],
            FontSettings::default(),
        )
        .ok();
        let bold = Font::from_bytes(
            include_bytes!("../assets/fonts/Fredoka-Bold.ttf") as &[u8],
            FontSettings::default(),
        )
        .ok();
        Self { regular, bold }
    }

    fn get(&self, bold: bool) -> Option<&Font> {
        if bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref().or(self.bold.as_ref())
        }
    }
}

pub struct UiPanel {
    pub pixels: Pixmap,
    dpi: f32,
    tab: Tab,
    gear_slot: GearSlot,
    editing_cat: Option<String>,
    stats_cat: Option<String>,
    undo_outfit: Option<(String, CatOutfit)>,
    scroll_y: f32,
    max_scroll: f32,
    hover: Option<HitTarget>,
    hits: Vec<HitBox>,
    cats: Vec<Cat>,
    gear_items: Vec<Item>,
    fonts: FontSet,
    icon_cache: HashMap<String, Pixmap>,
    thumb_cache: HashMap<String, Pixmap>,
    dirty: bool,
}

impl UiPanel {
    pub fn new(dpi: f32) -> Self {
        let dpi = dpi.clamp(1.0, 3.0);
        let w = (PANEL_LOGICAL_W * dpi).round() as u32;
        let h = (PANEL_LOGICAL_H * dpi).round() as u32;
        Self {
            pixels: Pixmap::new(w, h).expect("panel pixmap"),
            dpi,
            tab: Tab::Stats,
            gear_slot: GearSlot::Hat,
            editing_cat: None,
            stats_cat: None,
            undo_outfit: None,
            scroll_y: 0.0,
            max_scroll: 0.0,
            hover: None,
            hits: Vec::with_capacity(48),
            cats: cats(),
            gear_items: items(),
            fonts: FontSet::load_embedded(),
            icon_cache: HashMap::new(),
            thumb_cache: HashMap::new(),
            dirty: true,
        }
    }

    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    pub fn set_dpi(&mut self, dpi: f32) {
        let dpi = dpi.clamp(1.0, 3.0);
        if (self.dpi - dpi).abs() > 0.01 {
            self.dpi = dpi;
            let w = (PANEL_LOGICAL_W * dpi).round() as u32;
            let h = (PANEL_LOGICAL_H * dpi).round() as u32;
            self.pixels = Pixmap::new(w, h).expect("panel pixmap");
            self.icon_cache.clear();
            self.thumb_cache.clear();
            self.dirty = true;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn on_pointer_move(&mut self, lx: f32, ly: f32) -> bool {
        let next = self
            .hits
            .iter()
            .rev()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.target.clone());
        if next != self.hover {
            self.hover = next;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn on_pointer_leave(&mut self) -> bool {
        if self.hover.take().is_some() {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn on_scroll(&mut self, delta_px: f32) -> bool {
        if self.max_scroll <= 0.0 {
            return false;
        }
        let next = (self.scroll_y - delta_px).clamp(0.0, self.max_scroll);
        if (next - self.scroll_y).abs() > 0.5 {
            self.scroll_y = next;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn on_click(&mut self, lx: f32, ly: f32, snap: &EngineSnapshot) -> PanelAction {
        let Some(target) = self
            .hits
            .iter()
            .rev()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.target.clone())
        else {
            return PanelAction::None;
        };
        self.dirty = true;
        match target {
            HitTarget::Close => PanelAction::Close,
            HitTarget::HideCats => PanelAction::HideCats,
            HitTarget::Tab(t) => {
                if self.tab != t {
                    self.tab = t;
                    self.scroll_y = 0.0;
                }
                PanelAction::None
            }
            HitTarget::StatsCat(cat_opt) => {
                self.stats_cat = cat_opt;
                PanelAction::None
            }
            HitTarget::FeedCat => PanelAction::FeedCat(self.stats_cat.clone()),
            HitTarget::GearRandom => {
                let target_cat = self.target_gear_cat_id(snap);
                // Keep the original outfit from BEFORE the first Random click so Undo always restores it.
                if self
                    .undo_outfit
                    .as_ref()
                    .is_none_or(|(id, _)| id != &target_cat)
                {
                    let prev_outfit = outfit_for_cat(snap, &target_cat);
                    self.undo_outfit = Some((target_cat.clone(), prev_outfit));
                }
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1337);
                let mut next_rand = || {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 32) as usize
                };
                let mut pick_slot = |slot: &str, chance_pct: usize| -> Option<String> {
                    if next_rand() % 100 >= chance_pct {
                        return None;
                    }
                    let pool: Vec<&str> = self
                        .gear_items
                        .iter()
                        .filter(|it| it.slot == slot)
                        .map(|it| it.id.as_str())
                        .collect();
                    if pool.is_empty() {
                        None
                    } else {
                        Some(pool[next_rand() % pool.len()].to_string())
                    }
                };
                let outfit = CatOutfit {
                    hat: pick_slot("hat", 90),
                    glasses: pick_slot("glasses", 50),
                    collar: pick_slot("collar", 60),
                    prop: pick_slot("prop", 75),
                };
                let mut s = snap.settings.clone();
                s.cat_outfits.insert(target_cat.clone(), outfit.clone());
                let active = self.active_cat_ids(snap);
                if active.first().map(String::as_str) == Some(target_cat.as_str()) {
                    s.hat = outfit.hat;
                    s.glasses = outfit.glasses;
                    s.collar = outfit.collar;
                    s.prop = outfit.prop;
                }
                PanelAction::UpdateSettings(s)
            }
            HitTarget::GearUndo => {
                let target_cat = self.target_gear_cat_id(snap);
                let Some((saved_cat, saved_outfit)) = self.undo_outfit.take() else {
                    return PanelAction::None;
                };
                if saved_cat != target_cat {
                    self.undo_outfit = Some((saved_cat, saved_outfit));
                    return PanelAction::None;
                }
                let mut s = snap.settings.clone();
                s.cat_outfits.insert(target_cat.clone(), saved_outfit.clone());
                let active = self.active_cat_ids(snap);
                if active.first().map(String::as_str) == Some(target_cat.as_str()) {
                    s.hat = saved_outfit.hat;
                    s.glasses = saved_outfit.glasses;
                    s.collar = saved_outfit.collar;
                    s.prop = saved_outfit.prop;
                }
                PanelAction::UpdateSettings(s)
            }
            HitTarget::EnableAppTracking => {
                let mut s = snap.settings.clone();
                s.smart_focus_consent = SmartFocusConsent::Granted;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::AlignCats => PanelAction::AlignCats,
            HitTarget::CatCard(cat_id) => {
                let mut list = self.active_cat_ids(snap);
                if let Some(pos) = list.iter().position(|id| id == &cat_id) {
                    if list.len() <= 1 {
                        return PanelAction::None;
                    }
                    list.remove(pos);
                } else {
                    if list.len() >= 4 {
                        list.truncate(3);
                    }
                    list.push(cat_id.clone());
                    self.editing_cat = Some(cat_id);
                }
                let mut s = snap.settings.clone();
                s.active_cats = list.clone();
                let primary = &list[0];
                let outfit = outfit_for_cat(snap, primary);
                s.hat = outfit.hat;
                s.glasses = outfit.glasses;
                s.collar = outfit.collar;
                s.prop = outfit.prop;
                PanelAction::UpdateCats(s, EquipMode::Pinned(list[0].clone()))
            }
            HitTarget::GearCat(cat_id) => {
                self.editing_cat = Some(cat_id);
                PanelAction::None
            }
            HitTarget::GearSlot(slot) => {
                if self.gear_slot != slot {
                    self.gear_slot = slot;
                    self.scroll_y = 0.0;
                }
                PanelAction::None
            }
            HitTarget::GearItem(slot, item_id) => {
                let target_cat = self.target_gear_cat_id(snap);
                let mut s = snap.settings.clone();
                let mut outfit = outfit_for_cat(snap, &target_cat);
                match slot {
                    GearSlot::Hat => outfit.hat = item_id,
                    GearSlot::Glasses => outfit.glasses = item_id,
                    GearSlot::Collar => outfit.collar = item_id,
                    GearSlot::Prop => outfit.prop = item_id,
                }
                s.cat_outfits.insert(target_cat.clone(), outfit.clone());
                let active = self.active_cat_ids(snap);
                if active.first().map(String::as_str) == Some(target_cat.as_str()) {
                    s.hat = outfit.hat;
                    s.glasses = outfit.glasses;
                    s.collar = outfit.collar;
                    s.prop = outfit.prop;
                }
                PanelAction::UpdateSettings(s)
            }
            HitTarget::Scale(scale) => {
                let mut s = snap.settings.clone();
                s.scale = scale;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::DeskSkin(skin) => {
                let mut s = snap.settings.clone();
                s.desk_skin = skin;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::ToggleSmartFocus => {
                let mut s = snap.settings.clone();
                s.smart_focus_consent = if s.smart_focus_consent == SmartFocusConsent::Granted {
                    SmartFocusConsent::Denied
                } else {
                    SmartFocusConsent::Granted
                };
                PanelAction::UpdateSettings(s)
            }
            HitTarget::ToggleGhostLock => {
                let mut s = snap.settings.clone();
                s.ghost_lock = !s.ghost_lock;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::ToggleFollowCursor => {
                let mut s = snap.settings.clone();
                s.follow_cursor = !s.follow_cursor;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::ToggleBreakReminder => {
                let mut s = snap.settings.clone();
                s.break_reminder = !s.break_reminder;
                PanelAction::UpdateSettings(s)
            }
            HitTarget::ToggleAutoStart => {
                let mut s = snap.settings.clone();
                s.auto_start = !s.auto_start;
                PanelAction::UpdateSettings(s)
            }
        }
    }

    fn active_cat_ids(&self, snap: &EngineSnapshot) -> Vec<String> {
        let list: Vec<String> = snap
            .settings
            .active_cats
            .iter()
            .filter(|id| self.cats.iter().any(|c| &c.id == *id))
            .cloned()
            .collect();
        if !list.is_empty() {
            list
        } else {
            vec![self.cats[0].id.clone()]
        }
    }

    fn target_gear_cat_id(&mut self, snap: &EngineSnapshot) -> String {
        let active = self.active_cat_ids(snap);
        if let Some(ref cur) = self.editing_cat {
            if active.contains(cur) {
                return cur.clone();
            }
        }
        let first = active[0].clone();
        self.editing_cat = Some(first.clone());
        first
    }

    pub fn render(&mut self, snap: &EngineSnapshot) {
        self.dirty = false;
        self.hits.clear();
        self.max_scroll = 0.0;
        self.pixels.fill(Color::TRANSPARENT);

        // Panel card background + 1px border (anti-aliased 18px rounded corners)
        self.fill_round_rect(0.5, 0.5, PANEL_LOGICAL_W - 1.0, PANEL_LOGICAL_H - 1.0, 18.0, C_BASE, None);
        self.stroke_round_rect(0.5, 0.5, PANEL_LOGICAL_W - 1.0, PANEL_LOGICAL_H - 1.0, 18.0, 1.0, C_BORDER, None);

        // 1. Header
        self.draw_svg("paw", ICON_PAW, 16.0, 11.0, 23.0, 23.0, None);
        self.draw_text_centered_y("MeowDesk", 47.0, 10.0, 26.0, 20.0, true, C_WHITE, None);

        // Quick Hide pill button next to Close X
        let hide_hover = self.hover == Some(HitTarget::HideCats);
        self.fill_round_rect(
            246.0,
            10.0,
            66.0,
            26.0,
            13.0,
            if hide_hover { C_RULE } else { C_CHIP_ACTIVE },
            None,
        );
        self.stroke_round_rect(246.5, 10.5, 65.0, 25.0, 13.0, 1.0, C_PINK, None);
        self.draw_icon("eye_off", "#ffabc4", 254.0, 16.0, 14.0, 14.0, None);
        self.draw_text_centered_y("Hide", 272.0, 10.0, 26.0, 12.5, true, C_PINK, None);
        self.hits.push(HitBox {
            x: 246.0,
            y: 10.0,
            w: 66.0,
            h: 26.0,
            target: HitTarget::HideCats,
        });

        let close_hover = self.hover == Some(HitTarget::Close);
        if close_hover {
            self.fill_round_rect(320.0, 8.0, 30.0, 30.0, 15.0, C_RULE, None);
        }
        self.draw_icon("close", "#c3bbd3", 325.5, 13.5, 19.0, 19.0, None);
        self.hits.push(HitBox {
            x: 320.0,
            y: 8.0,
            w: 30.0,
            h: 30.0,
            target: HitTarget::Close,
        });

        // 2. Navigation tabs
        self.fill_round_rect(12.0, 46.0, 338.0, 40.0, 20.0, C_TAB_BG, None);
        let tabs = [
            (Tab::Stats, "stats", "Stats", 78.0),
            (Tab::Cats, "cats", "Cats", 78.0),
            (Tab::Gear, "hats", "Gear", 78.0),
            (Tab::Settings, "settings", "Settings", 90.0),
        ];
        let mut tx = 16.0;
        for (tab, ico, label, tw) in tabs {
            let selected = self.tab == tab;
            let hovered = self.hover == Some(HitTarget::Tab(tab));
            if selected {
                self.fill_round_rect(tx, 50.0, tw, 32.0, 16.0, C_PINK, None);
            } else if hovered {
                self.fill_round_rect(tx, 50.0, tw, 32.0, 16.0, C_RULE, None);
            }
            let fg = if selected { C_PINK_INK } else { C_MUTED };
            let hex = if selected { "#361f32" } else { "#c3bbd3" };
            let text_w = self.measure_text(label, 13.0, true);
            let total_w = 15.0 + 5.0 + text_w;
            let sx = tx + (tw - total_w) * 0.5;
            self.draw_icon(ico, hex, sx, 58.5, 15.0, 15.0, None);
            self.draw_text_centered_y(label, sx + 20.0, 50.0, 32.0, 13.0, true, fg, None);
            self.hits.push(HitBox {
                x: tx,
                y: 50.0,
                w: tw,
                h: 32.0,
                target: HitTarget::Tab(tab),
            });
            tx += tw + 2.0;
        }

        // 3. Active tab content
        match self.tab {
            Tab::Stats => self.render_stats(snap),
            Tab::Cats => self.render_cats(snap),
            Tab::Gear => self.render_gear(snap),
            Tab::Settings => self.render_settings(snap),
        }
    }

    fn render_stats(&mut self, snap: &EngineSnapshot) {
        let active = self.active_cat_ids(snap);
        // Reset stats_cat to All if the previously selected cat is no longer active.
        if let Some(ref sel) = self.stats_cat {
            if !active.contains(sel) {
                self.stats_cat = None;
            }
        }
        let multi = active.len() > 1;
        let mut card_y = 98.0;

        if multi {
            let mut chips: Vec<(Option<String>, String)> = vec![(None, "All".to_string())];
            for id in &active {
                let name = self
                    .cats
                    .iter()
                    .find(|c| &c.id == id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| id.clone());
                chips.push((Some(id.clone()), name));
            }
            let chip_w = (334.0 - (chips.len() - 1) as f32 * 4.0) / chips.len() as f32;
            for (i, (cat_opt, label)) in chips.into_iter().enumerate() {
                let cx = 14.0 + i as f32 * (chip_w + 4.0);
                let is_sel = self.stats_cat == cat_opt;
                let target = HitTarget::StatsCat(cat_opt);
                let hovered = self.hover.as_ref() == Some(&target);
                let bg = if is_sel {
                    C_CHIP_ACTIVE
                } else if hovered {
                    C_RULE
                } else {
                    C_TILE
                };
                self.fill_round_rect(cx, 93.0, chip_w, 27.0, 10.0, bg, None);
                let text = truncate_text(&label, 9);
                let lw = self.measure_text(&text, 12.5, true);
                self.draw_text_centered_y(
                    &text,
                    cx + (chip_w - lw) * 0.5,
                    93.0,
                    27.0,
                    12.5,
                    true,
                    if is_sel { C_PINK } else { C_MUTED },
                    None,
                );
                self.hits.push(HitBox {
                    x: cx,
                    y: 93.0,
                    w: chip_w,
                    h: 27.0,
                    target,
                });
            }
            card_y = 126.0;
        }

        let card_x = 14.0;
        let card_w = 334.0;
        let card_h = 150.0;

        // Outer stats card
        self.fill_round_rect(card_x, card_y, card_w, card_h, 15.0, C_TILE, None);

        // Top night-desk gradient banner (98px tall, top corners rounded)
        self.fill_top_round_gradient(card_x, card_y, card_w, 98.0, 15.0, C_SKY_0, C_SKY_1);
        self.draw_svg("sky", ICON_SKY, card_x, card_y, card_w, 98.0, None);

        // Active today text
        self.draw_text("Active today", card_x + 18.0, card_y + 18.0, 14.5, true, C_SOFT_LAV, None);
        let dur = format_duration(snap.today.active_seconds);
        self.draw_text(&dur, card_x + 18.0, card_y + 42.0, 33.0, true, C_WHITE, None);

        // Live cat portrait on right side of night-desk (click to drop a fish treat!)
        let cat_id = self
            .stats_cat
            .clone()
            .unwrap_or_else(|| active[0].clone());
        let outfit = outfit_for_cat(snap, &cat_id);
        let portrait_x = card_x + card_w - 153.0;
        let portrait_y = card_y + 9.0;
        let portrait_hover = self.hover == Some(HitTarget::FeedCat);
        self.draw_cat_thumb(
            &cat_id,
            &outfit,
            snap.settings.desk_skin.as_deref(),
            portrait_x,
            if portrait_hover { portrait_y - 2.0 } else { portrait_y },
            147.0,
            82.0,
            None,
        );
        self.hits.push(HitBox {
            x: portrait_x,
            y: portrait_y,
            w: 147.0,
            h: 82.0,
            target: HitTarget::FeedCat,
        });

        // Bottom 5-column counters bar (keys | clicks | pets | naps | treats)
        let (pets_count, naps_count, treats_count) = match self.stats_cat.as_deref() {
            Some(id) => (
                snap.today.cat_pets.get(id).copied().unwrap_or(0),
                snap.today.cat_naps.get(id).copied().unwrap_or(0),
                snap.today.cat_treats.get(id).copied().unwrap_or(0),
            ),
            None => (snap.today.pets, snap.today.naps, snap.today.treats),
        };
        let cy = card_y + 98.0;
        let col_w = card_w / 5.0;
        let counters = [
            ("keys", "#ffabc4", format_compact(snap.today.keys), "keys"),
            ("mouse", "#c5b5ff", format_compact(snap.today.clicks), "clicks"),
            ("heart", "#ff8fb1", format_compact(pets_count), "pets"),
            ("sleep", "#88dacb", format_compact(naps_count), "naps"),
            ("fish", "#ffd197", format_compact(treats_count), "treats"),
        ];
        for (i, (ico, hex, val, label)) in counters.iter().enumerate() {
            let cx = card_x + i as f32 * col_w;
            if i > 0 {
                self.fill_rect(cx.round(), cy + 12.0, 1.0, 28.0, C_DIVIDER, None);
            }
            let vw = self.measure_text(val, 13.5, true);
            let top_w = 14.0 + 3.5 + vw;
            let sx = cx + (col_w - top_w) * 0.5;
            self.draw_icon(ico, hex, sx, cy + 8.0, 14.0, 14.0, None);
            self.draw_text_centered_y(val, sx + 17.5, cy + 6.0, 18.0, 13.5, true, C_WHITE, None);

            let lw = self.measure_text(label, 11.5, false);
            self.draw_text_centered_y(
                label,
                cx + (col_w - lw) * 0.5,
                cy + 27.0,
                18.0,
                11.5,
                false,
                C_MUTED,
                None,
            );
        }

        // App activity section
        let ay = card_y + card_h + 12.0;
        self.draw_text("App activity", 17.0, ay, 16.5, true, C_WHITE, None);

        if snap.settings.smart_focus_consent != SmartFocusConsent::Granted {
            self.draw_text(
                "See time spent in each app. Only app names and durations",
                17.0,
                ay + 25.0,
                13.0,
                false,
                C_MUTED,
                None,
            );
            self.draw_text(
                "are saved on this device.",
                17.0,
                ay + 43.0,
                13.0,
                false,
                C_MUTED,
                None,
            );

            let btn_x = 17.0;
            let btn_y = ay + 66.0;
            let btn_w = 152.0;
            let btn_h = 34.0;
            let hovered = self.hover == Some(HitTarget::EnableAppTracking);
            self.fill_round_rect(
                btn_x,
                btn_y,
                btn_w,
                btn_h,
                10.0,
                if hovered { C_LILAC_HOVER } else { C_LILAC },
                None,
            );
            let lw = self.measure_text("Enable app tracking", 13.0, true);
            self.draw_text_centered_y(
                "Enable app tracking",
                btn_x + (btn_w - lw) * 0.5,
                btn_y,
                btn_h,
                13.0,
                true,
                C_BASE,
                None,
            );
            self.hits.push(HitBox {
                x: btn_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                target: HitTarget::EnableAppTracking,
            });
        } else {
            let mut entries: Vec<(&String, u32)> = snap
                .today
                .app_seconds
                .iter()
                .filter(|(_, &s)| s > 0)
                .map(|(k, &v)| (k, v))
                .collect();
            entries.sort_by(|a, b| b.1.cmp(&a.1));
            entries.truncate(if multi { 4 } else { 5 });

            if entries.is_empty() {
                self.draw_text(
                    "Your most used apps will appear here as you work.",
                    17.0,
                    ay + 25.0,
                    13.0,
                    false,
                    C_MUTED,
                    None,
                );
            } else {
                let total: u32 = entries.iter().map(|(_, s)| *s).sum::<u32>().max(1);
                for (idx, (name, secs)) in entries.into_iter().enumerate() {
                    let ry = ay + 25.0 + idx as f32 * 23.0;
                    let label = truncate_text(name, 14);
                    self.draw_text(&label, 17.0, ry, 13.5, false, C_WHITE, None);

                    let bar_x = 138.0;
                    let bar_w = 140.0;
                    self.fill_round_rect(bar_x, ry + 6.0, bar_w, 6.5, 3.25, C_RULE, None);
                    let pct = (secs as f32 / total as f32).clamp(0.03, 1.0);
                    self.fill_round_rect(
                        bar_x,
                        ry + 6.0,
                        (bar_w * pct).max(6.0),
                        6.5,
                        3.25,
                        C_BAR_TONES[idx % C_BAR_TONES.len()],
                        None,
                    );

                    let dur_s = format_duration(secs);
                    let dw = self.measure_text(&dur_s, 13.0, false);
                    self.draw_text(&dur_s, 345.0 - dw, ry + 0.5, 13.0, false, C_MUTED, None);
                }
            }
        }
    }

    fn render_cats(&mut self, snap: &EngineSnapshot) {
        let active = self.active_cat_ids(snap);
        let clip = SkRect::from_xywh(12.0, 96.0, 338.0, 266.0);
        let card_w = 106.0;
        let card_h = 114.0;
        let gap = 8.0;

        let rows = (self.cats.len() + 2) / 3;
        let content_h = rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap;
        self.max_scroll = (content_h - 262.0).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let cats_clone = self.cats.clone();
        for (i, cat) in cats_clone.iter().enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let x = 14.0 + col * (card_w + gap);
            let y = 98.0 + row * (card_h + gap) - self.scroll_y;
            if y + card_h < 96.0 || y > 362.0 {
                continue;
            }
            let selected = active.contains(&cat.id);
            let target = HitTarget::CatCard(cat.id.clone());
            let hovered = self.hover.as_ref() == Some(&target);
            let bg = if selected {
                C_TILE_ACTIVE
            } else if hovered {
                C_TILE_HOVER
            } else {
                C_TILE
            };
            self.fill_round_rect(x, y, card_w, card_h, 14.0, bg, clip);
            if selected {
                self.stroke_round_rect(x + 0.5, y + 0.5, card_w - 1.0, card_h - 1.0, 14.0, 1.2, C_PINK, clip);
            }

            let outfit = outfit_for_cat(snap, &cat.id);
            self.draw_cat_thumb(
                &cat.id,
                &outfit,
                snap.settings.desk_skin.as_deref(),
                x + 5.0,
                y + 12.0,
                96.0,
                54.0,
                clip,
            );

            let nw = self.measure_text(&cat.name, 14.0, true);
            self.draw_text(
                &cat.name,
                x + (card_w - nw) * 0.5,
                y + 70.0,
                14.0,
                true,
                if selected { C_PINK } else { C_WHITE },
                clip,
            );
            let tw = self.measure_text(&cat.tagline, 12.0, false);
            self.draw_text(
                &cat.tagline,
                x + (card_w - tw) * 0.5,
                y + 89.0,
                12.0,
                false,
                C_MUTED,
                clip,
            );

            if selected {
                self.draw_check_badge(x + card_w - 20.0, y + 5.0, clip);
            }

            // Clamp hit box to visible viewport
            let hy0 = y.max(96.0);
            let hy1 = (y + card_h).min(362.0);
            if hy1 > hy0 {
                self.hits.push(HitBox {
                    x,
                    y: hy0,
                    w: card_w,
                    h: hy1 - hy0,
                    target,
                });
            }
        }

        // Footer bar (y = 366..404)
        let fy = 368.0;
        let note = format!("{} of 4 on your desk", active.len());
        self.draw_text(&note, 16.0, fy + 8.0, 12.5, false, C_MUTED, None);

        if active.len() > 1 {
            let bx = 290.0;
            let by = fy + 2.0;
            let bw = 58.0;
            let bh = 28.0;
            let hovered = self.hover == Some(HitTarget::AlignCats);
            self.fill_round_rect(
                bx,
                by,
                bw,
                bh,
                10.0,
                if hovered { C_RULE } else { C_CHIP_ACTIVE },
                None,
            );
            let aw = self.measure_text("Align", 12.0, true);
            self.draw_text_centered_y("Align", bx + (bw - aw) * 0.5, by, bh, 12.0, true, C_PINK, None);
            self.hits.push(HitBox {
                x: bx,
                y: by,
                w: bw,
                h: bh,
                target: HitTarget::AlignCats,
            });
        }
    }

    fn render_gear(&mut self, snap: &EngineSnapshot) {
        let active = self.active_cat_ids(snap);
        let gear_cat_id = self.target_gear_cat_id(snap);
        let gear_cat = self
            .cats
            .iter()
            .find(|c| c.id == gear_cat_id)
            .cloned()
            .unwrap_or_else(|| self.cats[0].clone());
        let gear = outfit_for_cat(snap, &gear_cat.id);

        // Fitting header (y = 94..144)
        self.draw_cat_thumb(
            &gear_cat.id,
            &gear,
            snap.settings.desk_skin.as_deref(),
            14.0,
            94.0,
            82.0,
            46.0,
            None,
        );
        self.draw_text("Styling", 104.0, 100.0, 12.0, false, C_MUTED, None);
        self.draw_text(&gear_cat.name, 104.0, 116.0, 16.5, true, C_WHITE, None);

        // Undo + Random buttons on right side of Styling row
        let can_undo = self
            .undo_outfit
            .as_ref()
            .is_some_and(|(id, _)| id == &gear_cat.id);
        if can_undo {
            let undo_hover = self.hover == Some(HitTarget::GearUndo);
            let ux = 224.0;
            let uy = 102.0;
            self.fill_round_rect(
                ux,
                uy,
                28.0,
                28.0,
                10.0,
                if undo_hover { C_RULE } else { C_TILE },
                None,
            );
            self.draw_icon("undo", "#c3bbd3", ux + 7.0, uy + 7.0, 14.0, 14.0, None);
            self.hits.push(HitBox {
                x: ux,
                y: uy,
                w: 28.0,
                h: 28.0,
                target: HitTarget::GearUndo,
            });
        }

        let rand_hover = self.hover == Some(HitTarget::GearRandom);
        let rx = 258.0;
        let ry = 102.0;
        let rw = 90.0;
        let rh = 28.0;
        self.fill_round_rect(
            rx,
            ry,
            rw,
            rh,
            10.0,
            if rand_hover { C_LILAC_HOVER } else { C_LILAC },
            None,
        );
        self.draw_icon("dice", "#211e2b", rx + 9.0, ry + 7.0, 14.0, 14.0, None);
        self.draw_text_centered_y("Random", rx + 27.0, ry, rh, 12.5, true, C_BASE, None);
        self.hits.push(HitBox {
            x: rx,
            y: ry,
            w: rw,
            h: rh,
            target: HitTarget::GearRandom,
        });

        let mut y_cursor = 146.0;

        // Optional active cat picker row
        if active.len() > 1 {
            let chip_w = (334.0 - (active.len() - 1) as f32 * 4.0) / active.len() as f32;
            for (i, id) in active.iter().enumerate() {
                if let Some(cat_name) = self.cats.iter().find(|c| &c.id == id).map(|c| c.name.clone()) {
                    let cx = 14.0 + i as f32 * (chip_w + 4.0);
                    let is_sel = id == &gear_cat.id;
                    let target = HitTarget::GearCat(id.clone());
                    let hovered = self.hover.as_ref() == Some(&target);
                    let bg = if is_sel {
                        C_CHIP_ACTIVE
                    } else if hovered {
                        C_RULE
                    } else {
                        C_TILE
                    };
                    self.fill_round_rect(cx, y_cursor, chip_w, 26.0, 9.0, bg, None);
                    let nw = self.measure_text(&cat_name, 11.5, true);
                    self.draw_text_centered_y(
                        &cat_name,
                        cx + (chip_w - nw) * 0.5,
                        y_cursor,
                        26.0,
                        11.5,
                        true,
                        if is_sel { C_PINK } else { C_MUTED },
                        None,
                    );
                    self.hits.push(HitBox {
                        x: cx,
                        y: y_cursor,
                        w: chip_w,
                        h: 26.0,
                        target,
                    });
                }
            }
            y_cursor += 32.0;
        }

        // 4 Accessory slot subtabs
        let slots = [
            GearSlot::Hat,
            GearSlot::Glasses,
            GearSlot::Collar,
            GearSlot::Prop,
        ];
        let sub_w = (334.0 - 12.0) / 4.0;
        for (i, slot) in slots.iter().enumerate() {
            let sx = 14.0 + i as f32 * (sub_w + 4.0);
            let is_sel = *slot == self.gear_slot;
            let target = HitTarget::GearSlot(*slot);
            let hovered = self.hover.as_ref() == Some(&target);
            if is_sel {
                self.fill_round_rect(sx, y_cursor, sub_w, 28.0, 10.0, C_CHIP_ACTIVE, None);
            } else if hovered {
                self.fill_round_rect(sx, y_cursor, sub_w, 28.0, 10.0, C_RULE, None);
            }
            let lw = self.measure_text(slot.label(), 13.0, true);
            self.draw_text_centered_y(
                slot.label(),
                sx + (sub_w - lw) * 0.5,
                y_cursor,
                28.0,
                13.0,
                true,
                if is_sel { C_PINK } else { C_MUTED },
                None,
            );
            self.hits.push(HitBox {
                x: sx,
                y: y_cursor,
                w: sub_w,
                h: 28.0,
                target,
            });
        }
        y_cursor += 36.0;

        // Scrollable 3-column grid of items (starting with "None")
        let view_h = 400.0 - y_cursor;
        let clip = SkRect::from_xywh(12.0, y_cursor, 338.0, view_h);
        let slot = self.gear_slot;
        let current_val: Option<&str> = match slot {
            GearSlot::Hat => gear.hat.as_deref(),
            GearSlot::Glasses => gear.glasses.as_deref(),
            GearSlot::Collar => gear.collar.as_deref(),
            GearSlot::Prop => gear.prop.as_deref(),
        };

        let mut entries: Vec<(Option<String>, String)> = vec![(None, "None".to_string())];
        for item in &self.gear_items {
            if item.slot == slot.as_str() {
                entries.push((Some(item.id.clone()), item.name.clone()));
            }
        }

        let card_w = 106.0;
        let card_h = 84.0;
        let gap = 8.0;
        let rows = (entries.len() + 2) / 3;
        let content_h = rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap;
        self.max_scroll = (content_h - view_h + 6.0).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        for (i, (item_id, name)) in entries.into_iter().enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let x = 14.0 + col * (card_w + gap);
            let y = y_cursor + row * (card_h + gap) - self.scroll_y;
            if y + card_h < y_cursor || y > 400.0 {
                continue;
            }
            let selected = item_id.as_deref() == current_val;
            let target = HitTarget::GearItem(slot, item_id.clone());
            let hovered = self.hover.as_ref() == Some(&target);
            let bg = if selected {
                C_TILE_ACTIVE
            } else if hovered {
                C_TILE_HOVER
            } else {
                C_TILE
            };
            self.fill_round_rect(x, y, card_w, card_h, 14.0, bg, clip);
            if selected {
                self.stroke_round_rect(x + 0.5, y + 0.5, card_w - 1.0, card_h - 1.0, 14.0, 1.2, C_PINK, clip);
            }

            let mut preview_outfit = gear.clone();
            match slot {
                GearSlot::Hat => preview_outfit.hat = item_id.clone(),
                GearSlot::Glasses => preview_outfit.glasses = item_id.clone(),
                GearSlot::Collar => preview_outfit.collar = item_id.clone(),
                GearSlot::Prop => preview_outfit.prop = item_id.clone(),
            }
            self.draw_cat_thumb(
                &gear_cat.id,
                &preview_outfit,
                snap.settings.desk_skin.as_deref(),
                x + 9.0,
                y + 8.0,
                88.0,
                49.0,
                clip,
            );

            let label = truncate_text(&name, 13);
            let lw = self.measure_text(&label, 12.5, true);
            self.draw_text(
                &label,
                x + (card_w - lw) * 0.5,
                y + 61.0,
                12.5,
                true,
                if selected { C_PINK } else { C_WHITE },
                clip,
            );

            if selected {
                self.draw_check_badge(x + card_w - 20.0, y + 5.0, clip);
            }

            let hy0 = y.max(y_cursor);
            let hy1 = (y + card_h).min(400.0);
            if hy1 > hy0 {
                self.hits.push(HitBox {
                    x,
                    y: hy0,
                    w: card_w,
                    h: hy1 - hy0,
                    target,
                });
            }
        }
    }

    fn render_settings(&mut self, snap: &EngineSnapshot) {
        let s = &snap.settings;

        // Row 1: Cat size (y = 94..148)
        let r1 = 94.0;
        self.draw_text("Cat size", 18.0, r1 + 7.0, 14.0, true, C_WHITE, None);
        self.draw_text("Size on your desktop", 18.0, r1 + 26.0, 12.0, false, C_MUTED, None);
        self.fill_round_rect(236.0, r1 + 10.0, 110.0, 34.0, 12.0, C_TAB_BG, None);
        let scales = [(1.0f32, "S"), (1.25f32, "M"), (1.5f32, "L")];
        for (i, (val, label)) in scales.iter().enumerate() {
            let bx = 239.0 + i as f32 * 35.0;
            let active = (s.scale - val).abs() < 0.08;
            let target = HitTarget::Scale(*val);
            let hovered = self.hover.as_ref() == Some(&target);
            if active {
                self.fill_round_rect(bx, r1 + 13.0, 34.0, 28.0, 9.0, C_LILAC, None);
            } else if hovered {
                self.fill_round_rect(bx, r1 + 13.0, 34.0, 28.0, 9.0, C_RULE, None);
            }
            let lw = self.measure_text(label, 13.0, true);
            self.draw_text_centered_y(
                label,
                bx + (34.0 - lw) * 0.5,
                r1 + 13.0,
                28.0,
                13.0,
                true,
                if active { C_BASE } else { C_WHITE },
                None,
            );
            self.hits.push(HitBox {
                x: bx,
                y: r1 + 13.0,
                w: 34.0,
                h: 28.0,
                target,
            });
        }

        // Row 2: Desk theme (y = 148..224)
        let r2 = 148.0;
        self.fill_rect(14.0, r2, 334.0, 1.0, C_RULE, None);
        self.draw_text("Desk theme", 18.0, r2 + 7.0, 14.0, true, C_WHITE, None);
        self.draw_text("Match each cat or pick one", 18.0, r2 + 25.0, 12.0, false, C_MUTED, None);
        self.fill_round_rect(16.0, r2 + 43.0, 330.0, 34.0, 12.0, C_TAB_BG, None);
        let themes = [
            (None, "Auto"),
            (Some("cream"), "Cream"),
            (Some("pink"), "Pink"),
            (Some("matcha"), "Matcha"),
            (Some("dark"), "Dark"),
        ];
        let current_skin = match s.desk_skin.as_deref() {
            Some("cream" | "pink" | "matcha" | "dark") => s.desk_skin.as_deref(),
            _ => None,
        };
        let bw = (324.0 - 12.0) / 5.0;
        for (i, (skin, label)) in themes.iter().enumerate() {
            let bx = 19.0 + i as f32 * (bw + 3.0);
            let active = *skin == current_skin;
            let target = HitTarget::DeskSkin(skin.map(str::to_string));
            let hovered = self.hover.as_ref() == Some(&target);
            if active {
                self.fill_round_rect(bx, r2 + 46.0, bw, 28.0, 9.0, C_LILAC, None);
            } else if hovered {
                self.fill_round_rect(bx, r2 + 46.0, bw, 28.0, 9.0, C_RULE, None);
            }
            let lw = self.measure_text(label, 12.5, true);
            self.draw_text_centered_y(
                label,
                bx + (bw - lw) * 0.5,
                r2 + 46.0,
                28.0,
                12.5,
                true,
                if active { C_BASE } else { C_WHITE },
                None,
            );
            self.hits.push(HitBox {
                x: bx,
                y: r2 + 46.0,
                w: bw,
                h: 28.0,
                target,
            });
        }

        // Rows 3-7: Toggle switches (5 compact rows)
        let toggles = [
            (
                "App tracking",
                "Save app names and time locally.",
                s.smart_focus_consent == SmartFocusConsent::Granted,
                HitTarget::ToggleSmartFocus,
            ),
            (
                "Click-through",
                "Use the tray to reopen settings.",
                s.ghost_lock,
                HitTarget::ToggleGhostLock,
            ),
            (
                "Follow cursor",
                "Let cats watch your pointer.",
                s.follow_cursor,
                HitTarget::ToggleFollowCursor,
            ),
            (
                "Break reminder",
                "Gentle nudge after 45m focused.",
                s.break_reminder,
                HitTarget::ToggleBreakReminder,
            ),
            (
                "Launch at startup",
                "Show your cats when you sign in.",
                s.auto_start,
                HitTarget::ToggleAutoStart,
            ),
        ];

        for (i, (title, sub, checked, target)) in toggles.into_iter().enumerate() {
            let ry = 228.0 + i as f32 * 35.0;
            self.fill_rect(14.0, ry, 334.0, 1.0, C_RULE, None);
            let hovered = self.hover.as_ref() == Some(&target);
            if hovered {
                self.fill_round_rect(14.0, ry + 2.0, 334.0, 31.0, 8.0, [0x2a, 0x26, 0x36, 255], None);
            }
            self.draw_text(title, 18.0, ry + 3.0, 13.0, true, C_WHITE, None);
            self.draw_text(sub, 18.0, ry + 18.0, 11.5, false, C_MUTED, None);

            // Pill toggle (36x20)
            let tx = 308.0;
            let ty = ry + 7.5;
            self.fill_round_rect(
                tx,
                ty,
                36.0,
                20.0,
                10.0,
                if checked { C_PINK } else { C_TOGGLE_OFF },
                None,
            );
            let kx = if checked { tx + 18.0 } else { tx + 2.5 };
            self.fill_round_rect(
                kx,
                ty + 2.5,
                15.0,
                15.0,
                7.5,
                if checked { C_TOGGLE_KNOB_ON } else { C_WHITE },
                None,
            );

            self.hits.push(HitBox {
                x: 14.0,
                y: ry + 1.0,
                w: 334.0,
                h: 33.0,
                target,
            });
        }
    }

    fn draw_check_badge(&mut self, x: f32, y: f32, clip: Option<SkRect>) {
        self.fill_round_rect(x, y, 16.0, 16.0, 8.0, C_PINK, clip);
        self.draw_icon("check", "#211e2b", x + 2.0, y + 2.0, 12.0, 12.0, clip);
    }

    fn draw_cat_thumb(
        &mut self,
        cat_id: &str,
        outfit: &CatOutfit,
        desk_skin: Option<&str>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        clip: Option<SkRect>,
    ) {
        let pw = (w * self.dpi).round().max(1.0) as u32;
        let ph = (h * self.dpi).round().max(1.0) as u32;
        let key = format!(
            "{cat_id}|{:?}|{:?}|{:?}|{:?}|{:?}|{pw}x{ph}",
            outfit.hat, outfit.glasses, outfit.collar, outfit.prop, desk_skin
        );
        if !self.thumb_cache.contains_key(&key) {
            if self.thumb_cache.len() >= 96 {
                self.thumb_cache.clear();
            }
            let mut painter = Painter::window(pw, ph);
            painter.draw_with_desk(cat_id, outfit, Pose::default(), desk_skin);
            self.thumb_cache.insert(key.clone(), painter.pixels);
        }
        if let Some(pm) = self.thumb_cache.get(&key) {
            let px = (x * self.dpi).round() as i32;
            let py = (y * self.dpi).round() as i32;
            blit_clipped(&mut self.pixels, pm, px, py, clip, self.dpi);
        }
    }

    fn draw_icon(
        &mut self,
        name: &str,
        color_hex: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        clip: Option<SkRect>,
    ) {
        let key = format!("{name}:{color_hex}:{w:.1}x{h:.1}");
        if !self.icon_cache.contains_key(&key) {
            let svg = icon_svg(name, color_hex);
            self.rasterize_svg_into_cache(&key, &svg, w, h);
        }
        if let Some(pm) = self.icon_cache.get(&key) {
            let px = (x * self.dpi).round() as i32;
            let py = (y * self.dpi).round() as i32;
            blit_clipped(&mut self.pixels, pm, px, py, clip, self.dpi);
        }
    }

    fn draw_svg(
        &mut self,
        key: &str,
        svg: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        clip: Option<SkRect>,
    ) {
        let cache_key = format!("svg:{key}:{w:.1}x{h:.1}");
        if !self.icon_cache.contains_key(&cache_key) {
            self.rasterize_svg_into_cache(&cache_key, svg, w, h);
        }
        if let Some(pm) = self.icon_cache.get(&cache_key) {
            let px = (x * self.dpi).round() as i32;
            let py = (y * self.dpi).round() as i32;
            blit_clipped(&mut self.pixels, pm, px, py, clip, self.dpi);
        }
    }

    fn rasterize_svg_into_cache(&mut self, key: &str, svg: &str, w: f32, h: f32) {
        let Ok(tree) = usvg::Tree::from_str(svg, &Default::default()) else {
            return;
        };
        let pw = (w * self.dpi).round().max(1.0) as u32;
        let ph = (h * self.dpi).round().max(1.0) as u32;
        let Some(mut pm) = Pixmap::new(pw, ph) else {
            return;
        };
        let sz = tree.size();
        let sx = pw as f32 / sz.width().max(1.0);
        let sy = ph as f32 / sz.height().max(1.0);
        resvg::render(&tree, Transform::from_scale(sx, sy), &mut pm.as_mut());
        self.icon_cache.insert(key.to_string(), pm);
    }

    fn measure_text(&self, text: &str, size_logical: f32, bold: bool) -> f32 {
        let Some(font) = self.fonts.get(bold) else {
            return text.chars().count() as f32 * size_logical * 0.55;
        };
        let px = size_logical * self.dpi;
        let mut w = 0.0f32;
        for ch in text.chars() {
            w += font.metrics(ch, px).advance_width;
        }
        w / self.dpi
    }

    fn draw_text_centered_y(
        &mut self,
        text: &str,
        x: f32,
        box_y: f32,
        box_h: f32,
        size_logical: f32,
        bold: bool,
        rgba: [u8; 4],
        clip: Option<SkRect>,
    ) {
        let Some(font) = self.fonts.get(bold) else {
            return;
        };
        let px_size = size_logical * self.dpi;
        let cap_h = font.metrics('H', px_size).height as f32;
        let ascent = font
            .horizontal_line_metrics(px_size)
            .map(|m| m.ascent)
            .unwrap_or(px_size * 0.8);
        let baseline_px = (box_y + box_h * 0.5) * self.dpi + cap_h * 0.5;
        let top_y = (baseline_px - ascent) / self.dpi;
        self.draw_text(text, x, top_y, size_logical, bold, rgba, clip);
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size_logical: f32,
        bold: bool,
        rgba: [u8; 4],
        clip: Option<SkRect>,
    ) {
        let Some(font) = self.fonts.get(bold) else {
            return;
        };
        let px_size = size_logical * self.dpi;
        let ascent = font
            .horizontal_line_metrics(px_size)
            .map(|m| m.ascent)
            .unwrap_or(px_size * 0.8);
        let baseline = y * self.dpi + ascent;
        let mut pen_x = x * self.dpi;

        let pw = self.pixels.width() as i32;
        let ph = self.pixels.height() as i32;
        let (cx0, cy0, cx1, cy1) = if let Some(c) = clip {
            (
                (c.left() * self.dpi).floor() as i32,
                (c.top() * self.dpi).floor() as i32,
                (c.right() * self.dpi).ceil() as i32,
                (c.bottom() * self.dpi).ceil() as i32,
            )
        } else {
            (0, 0, pw, ph)
        };
        let data = self.pixels.data_mut();
        let (sr, sg, sb, sa) = (
            rgba[0] as f32 / 255.0,
            rgba[1] as f32 / 255.0,
            rgba[2] as f32 / 255.0,
            rgba[3] as f32 / 255.0,
        );

        for ch in text.chars() {
            let (metrics, bitmap) = font.rasterize(ch, px_size);
            let gx0 = (pen_x + metrics.xmin as f32).round() as i32;
            let gy0 = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i32;
            for row in 0..metrics.height {
                let dy = gy0 + row as i32;
                if dy < cy0 || dy >= cy1 || dy < 0 || dy >= ph {
                    continue;
                }
                for col in 0..metrics.width {
                    let dx = gx0 + col as i32;
                    if dx < cx0 || dx >= cx1 || dx < 0 || dx >= pw {
                        continue;
                    }
                    let cov = bitmap[row * metrics.width + col];
                    if cov == 0 {
                        continue;
                    }
                    let a = (cov as f32 / 255.0) * sa;
                    let inv = 1.0 - a;
                    let idx = ((dy as usize) * (pw as usize) + (dx as usize)) * 4;
                    // tiny-skia Pixmap stores premultiplied RGBA
                    let dr = data[idx] as f32 / 255.0;
                    let dg = data[idx + 1] as f32 / 255.0;
                    let db = data[idx + 2] as f32 / 255.0;
                    let da = data[idx + 3] as f32 / 255.0;
                    data[idx] = ((sr * a + dr * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                    data[idx + 1] = ((sg * a + dg * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                    data[idx + 2] = ((sb * a + db * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                    data[idx + 3] = ((a + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
            pen_x += metrics.advance_width;
        }
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba: [u8; 4], clip: Option<SkRect>) {
        let rect = match clip {
            Some(c) => intersect_rect(x, y, w, h, c),
            None => SkRect::from_xywh(x, y, w, h),
        };
        let Some(r) = rect else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        self.pixels
            .fill_rect(r, &paint, Transform::from_scale(self.dpi, self.dpi), None);
    }

    fn fill_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        rgba: [u8; 4],
        clip: Option<SkRect>,
    ) {
        let Some(path) = round_rect_path(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        let mask = clip.and_then(|c| build_clip_mask(self.pixels.width(), self.pixels.height(), c, self.dpi));
        self.pixels.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_scale(self.dpi, self.dpi),
            mask.as_ref(),
        );
    }

    fn stroke_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        rgba: [u8; 4],
        clip: Option<SkRect>,
    ) {
        let Some(path) = round_rect_path(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let mask = clip.and_then(|c| build_clip_mask(self.pixels.width(), self.pixels.height(), c, self.dpi));
        self.pixels.stroke_path(
            &path,
            &paint,
            &stroke,
            Transform::from_scale(self.dpi, self.dpi),
            mask.as_ref(),
        );
    }

    fn fill_top_round_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        c0: [u8; 4],
        c1: [u8; 4],
    ) {
        let r = r.min(w * 0.5).min(h * 0.5);
        let k = r * 0.5522848;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
        let Some(path) = pb.finish() else { return };
        let Some(grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y + h * 0.4),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(c0[0], c0[1], c0[2], c0[3])),
                GradientStop::new(1.0, Color::from_rgba8(c1[0], c1[1], c1[2], c1[3])),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint {
            shader: grad,
            anti_alias: true,
            ..Default::default()
        };
        paint.anti_alias = true;
        self.pixels.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_scale(self.dpi, self.dpi),
            None,
        );
    }
}

fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.5522848;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn intersect_rect(x: f32, y: f32, w: f32, h: f32, clip: SkRect) -> Option<SkRect> {
    let x0 = x.max(clip.left());
    let y0 = y.max(clip.top());
    let x1 = (x + w).min(clip.right());
    let y1 = (y + h).min(clip.bottom());
    if x1 > x0 && y1 > y0 {
        SkRect::from_ltrb(x0, y0, x1, y1)
    } else {
        None
    }
}

fn build_clip_mask(w: u32, h: u32, clip: SkRect, dpi: f32) -> Option<resvg::tiny_skia::Mask> {
    let mut mask = resvg::tiny_skia::Mask::new(w, h)?;
    let mut pb = PathBuilder::new();
    pb.push_rect(clip);
    let path = pb.finish()?;
    mask.fill_path(&path, FillRule::Winding, false, Transform::from_scale(dpi, dpi));
    Some(mask)
}

fn blit_clipped(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32, clip: Option<SkRect>, dpi: f32) {
    if let Some(c) = clip {
        let cx0 = (c.left() * dpi).floor() as i32;
        let cy0 = (c.top() * dpi).floor() as i32;
        let cx1 = (c.right() * dpi).ceil() as i32;
        let cy1 = (c.bottom() * dpi).ceil() as i32;
        let sx0 = (cx0 - x).max(0);
        let sy0 = (cy0 - y).max(0);
        let sx1 = (cx1 - x).min(src.width() as i32);
        let sy1 = (cy1 - y).min(src.height() as i32);
        if sx1 <= sx0 || sy1 <= sy0 {
            return;
        }
        if let Some(ir) = IntRect::from_xywh(sx0, sy0, (sx1 - sx0) as u32, (sy1 - sy0) as u32) {
            if let Some(cropped) = src.clone_rect(ir) {
                dst.draw_pixmap(
                    x + sx0,
                    y + sy0,
                    cropped.as_ref(),
                    &PixmapPaint {
                        quality: FilterQuality::Nearest,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
    } else {
        dst.draw_pixmap(
            x,
            y,
            src.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Nearest,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }
}

fn outfit_for_cat(snap: &EngineSnapshot, cat_id: &str) -> CatOutfit {
    if let Some(o) = snap.settings.cat_outfits.get(cat_id) {
        return o.clone();
    }
    let primary = snap
        .settings
        .active_cats
        .first()
        .map(String::as_str)
        .unwrap_or("bongo_classic");
    if cat_id == primary {
        CatOutfit {
            hat: snap.settings.hat.clone(),
            glasses: snap.settings.glasses.clone(),
            collar: snap.settings.collar.clone(),
            prop: snap.settings.prop.clone(),
        }
    } else {
        CatOutfit::default()
    }
}

fn format_duration(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m:02}m")
    }
}

fn format_compact(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub const NUDGE_LOGICAL_W: f32 = 224.0;
pub const NUDGE_LOGICAL_H: f32 = 54.0;

/// Renders a matching dark-lavender break-reminder pill popup ("Stretch & drink water!")
/// using the exact same palette, typography, and SVG icon pipeline as the Settings Panel.
pub fn render_break_nudge(dpi: f32) -> Pixmap {
    let dpi = dpi.clamp(1.0, 3.0);
    let w = (NUDGE_LOGICAL_W * dpi).round() as u32;
    let h = (NUDGE_LOGICAL_H * dpi).round() as u32;
    let mut ui = UiPanel {
        pixels: Pixmap::new(w, h).expect("nudge pixmap"),
        dpi,
        tab: Tab::Stats,
        gear_slot: GearSlot::Hat,
        editing_cat: None,
        stats_cat: None,
        undo_outfit: None,
        scroll_y: 0.0,
        max_scroll: 0.0,
        hover: None,
        hits: Vec::new(),
        cats: Vec::new(),
        gear_items: Vec::new(),
        fonts: FontSet::load_embedded(),
        icon_cache: HashMap::new(),
        thumb_cache: HashMap::new(),
        dirty: false,
    };
    ui.fill_round_rect(
        1.0,
        1.0,
        NUDGE_LOGICAL_W - 2.0,
        NUDGE_LOGICAL_H - 2.0,
        16.0,
        C_BASE,
        None,
    );
    ui.stroke_round_rect(
        1.0,
        1.0,
        NUDGE_LOGICAL_W - 2.0,
        NUDGE_LOGICAL_H - 2.0,
        16.0,
        1.5,
        C_PINK,
        None,
    );
    // Mint droplet badge
    ui.fill_round_rect(12.0, 13.0, 28.0, 28.0, 14.0, [0x2c, 0x3b, 0x3c, 255], None);
    ui.draw_icon("drop", "#88dacb", 18.0, 19.0, 16.0, 16.0, None);
    ui.draw_text("Stretch & drink water!", 48.0, 11.0, 12.5, true, C_WHITE, None);
    ui.draw_text("45m focused · Click to dismiss", 48.0, 29.0, 10.5, false, C_MUTED, None);
    let _ = C_MINT;
    ui.pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::engine::CompanionEngine;
    use crate::domain::types::{DailyStats, ProfileState};

    #[test]
    fn renders_all_four_tabs_and_handles_clicks() {
        let engine = CompanionEngine::new(
            ProfileState::default(),
            DailyStats::new("2026-12-29"),
            cats(),
        );
        let snap = engine.snapshot();
        let mut ui = UiPanel::new(1.0);
        for tab in [Tab::Stats, Tab::Cats, Tab::Gear, Tab::Settings] {
            ui.tab = tab;
            ui.render(&snap);
            assert!(ui.pixels.pixels().iter().any(|p| p.alpha() > 0));
        }
        // Click close button at top-right (335, 22)
        assert_eq!(ui.on_click(335.0, 22.0, &snap), PanelAction::Close);
    }

    #[test]
    fn tracks_per_cat_pets_and_naps_and_renders_multi_cat_stats_chips() {
        let mut profile = ProfileState::default();
        profile.settings.active_cats = vec!["bongo_classic".into(), "popcat".into()];
        let mut engine = CompanionEngine::new(profile, DailyStats::new("2026-12-29"), cats());
        engine.record_pet("bongo_classic");
        engine.record_pet("bongo_classic");
        engine.record_pet("popcat");
        engine.record_nap("popcat");

        let snap = engine.snapshot();
        assert_eq!(snap.today.pets, 3);
        assert_eq!(snap.today.naps, 1);
        assert_eq!(snap.today.cat_pets.get("bongo_classic"), Some(&2));
        assert_eq!(snap.today.cat_pets.get("popcat"), Some(&1));
        assert_eq!(snap.today.cat_naps.get("popcat"), Some(&1));

        let mut ui = UiPanel::new(1.0);
        ui.render(&snap);
        // Click 2nd chip ("Mochi") at (~180, 105)
        assert_eq!(ui.on_click(180.0, 105.0, &snap), PanelAction::None);
        assert_eq!(ui.stats_cat.as_deref(), Some("bongo_classic"));
        ui.render(&snap);
    }
}
