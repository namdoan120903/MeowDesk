//! The settings panel, the break reminder, and the picture of the week.
//!
//! Every tab has its own file, which draws the tab and lists what can be clicked in it.
//! `UiPanel` turns clicks into a `PanelAction` for the app to carry out.

mod canvas;
mod cats;
mod format;
mod gear;
mod nudge;
mod pages;
mod scenes;
mod settings;
mod share;
mod sound;
mod stats;
mod theme;
mod week;

use resvg::tiny_skia::{Color, Pixmap};

use self::{
    canvas::{bold, Area, Canvas, Portrait},
    pages::Pages,
    settings::Switch,
    theme::{
        Icon, Rgb, BASE, BORDER, CHIP_ACTIVE, LILAC, MUTED, PINK, PINK_INK, RULE, SWITCH_OFF, TILE,
        TILE_ACTIVE, TILE_HOVER, TRACK, WHITE,
    },
};
use crate::domain::{
    catalog::{find_cat, DeskTheme, GearSlot},
    types::{
        CatOutfit, DailyStats, EngineSnapshot, SmartFocusConsent, TypingSound, UserSettings, Volume,
    },
};

pub use nudge::{render_break_nudge, NUDGE_LOGICAL_H, NUDGE_LOGICAL_W};

pub const PANEL_LOGICAL_W: f32 = 362.;
pub const PANEL_LOGICAL_H: f32 = 410.;
const PANEL_SIZE: (f32, f32) = (PANEL_LOGICAL_W, PANEL_LOGICAL_H);

/// Left edge and width of the content in every tab.
const LEFT: f32 = 14.;
const WIDTH: f32 = 334.;
/// Cards stand in three columns.
const COLUMNS: usize = 3;
const CARD_W: f32 = 106.;
const CARD_GAP: f32 = 8.;

/// What the app must do after a click.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    None,
    Close,
    HideCats,
    /// Drop a fish for one cat, or for all of them.
    FeedCat(Option<String>),
    UpdateSettings(UserSettings),
    /// The user clicked the sound that is already chosen, to hear it again.
    HearSounds,
    AlignCats,
    ShareWeek,
    /// Open the page with the newest version.
    ShowUpdates,
    /// Create (if needed) and open the user mods folder.
    OpenModsFolder,
    /// Reload user mods from disk without restarting.
    ReloadMods,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Stats,
    Cats,
    Gear,
    Sound,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
enum HitTarget {
    Close,
    HideCats,
    Tab(Tab),
    StatsCat(Option<String>),
    /// The next cat of the Stats card, or the one before.
    TurnPage(bool),
    FeedCat,
    /// Shows the numbers of the progress while the pointer is over it. A click does nothing.
    Level,
    EnableAppTracking,
    /// The last seven days instead of today, or the other way round.
    ShowWeek(bool),
    /// Whether the bars of the week are about the cats instead of the user.
    WeekOfCat(bool),
    /// Shows the numbers of this day while the pointer is on it.
    WeekDay(usize),
    ShareWeek,
    CatCard(String),
    AlignCats,
    Scale(f32),
    GearCat(String),
    GearSlot(Option<GearSlot>),
    GearRandom,
    GearUndo,
    GearItem(GearSlot, Option<String>),
    DeskSkin(Option<DeskTheme>),
    CatSounds,
    TypingSound(TypingSound),
    Volume(Volume),
    Switch(Switch),
    ShowUpdates,
    OpenModsFolder,
    ReloadMods,
}

pub struct UiPanel {
    canvas: Canvas,
    hits: Vec<(Area, HitTarget)>,
    hover: Option<HitTarget>,
    dirty: bool,
    tab: Tab,
    /// How far the list is scrolled now, and where it glides to.
    scroll: f32,
    scroll_to: f32,
    max_scroll: f32,
    /// Where the pointer is while it is over the panel.
    pointer: Option<(f32, f32)>,
    /// The cat whose numbers are shown, or `None` for all cats.
    stats_cat: Option<String>,
    pages: Pages,
    /// The pointer left during a drag, so letting the button go is not a click.
    ignore_release: bool,
    show_week: bool,
    week_of_cat: bool,
    /// The six days before today, oldest first. `None` while they cannot be read.
    past_days: Option<Vec<DailyStats>>,
    share_failed: bool,
    /// The kind of gear on the cards, or `None` for the themes of the desk.
    gear_slot: Option<GearSlot>,
    editing_cat: Option<String>,
    /// The last click wanted one cat too many.
    desk_is_full: bool,
    /// The outfit from before the first random one, and the cat that wore it.
    undo_outfit: Option<(String, CatOutfit)>,
}

impl UiPanel {
    pub fn new(dpi: f32) -> Self {
        Self {
            canvas: Canvas::new(PANEL_SIZE, dpi.clamp(1., 3.)),
            hits: Vec::with_capacity(48),
            hover: None,
            dirty: true,
            tab: Tab::Stats,
            scroll: 0.,
            scroll_to: 0.,
            max_scroll: 0.,
            pointer: None,
            stats_cat: None,
            pages: Pages::default(),
            ignore_release: false,
            show_week: false,
            week_of_cat: false,
            past_days: None,
            share_failed: false,
            gear_slot: Some(GearSlot::Hat),
            editing_cat: None,
            desk_is_full: false,
            undo_outfit: None,
        }
    }

    pub fn pixels(&self) -> &Pixmap {
        &self.canvas.pixels
    }

    pub fn dpi(&self) -> f32 {
        self.canvas.dpi()
    }

    pub fn set_dpi(&mut self, dpi: f32) {
        let dpi = dpi.clamp(1., 3.);
        if (self.dpi() - dpi).abs() > 0.01 {
            self.canvas.reset(PANEL_SIZE, dpi);
            self.dirty = true;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether something changed since the last `render`.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    // Events. Positions are in logical pixels, and the ones that return a `bool` tell
    // whether the panel must be drawn again.

    pub fn on_pointer_move(&mut self, x: f32, y: f32) -> bool {
        self.pointer = Some((x, y));
        if self.pages.follow(x) {
            // `glide` asks for the next picture. A mouse can move much more often than that.
            self.hover = None;
            return false;
        }
        let target = self.target_at(x, y);
        self.set_hover(target)
    }

    pub fn on_pointer_leave(&mut self) -> bool {
        self.pointer = None;
        // The button may be let go where this window does not hear it.
        let turned = self.end_drag();
        self.ignore_release |= turned;
        self.set_hover(None) || turned
    }

    /// The left button went down.
    pub fn on_press(&mut self, x: f32, y: f32) {
        self.ignore_release = false;
        if self.tab == Tab::Stats && stats::PAGES.contains(x, y) {
            self.pages.press(x);
        }
    }

    /// Returns whether the user was dragging the cats of the Stats card.
    fn end_drag(&mut self) -> bool {
        let Some(cat) = self.pages.release(&self.stats_cat) else {
            return false;
        };
        self.stats_cat = cat;
        self.dirty = true;
        true
    }

    /// Chooses where the list goes. `glide` moves it there.
    pub fn on_scroll(&mut self, distance: f32) {
        // Touchpads send many steps smaller than a pixel, and all of them count.
        self.scroll_to = (self.scroll_to - distance).clamp(0., self.max_scroll);
    }

    /// Moves the list and the cats closer to where they go. Returns whether they moved, and then
    /// the panel must be drawn again.
    pub fn glide(&mut self, dt: f32) -> bool {
        // After a pause the first step would be a jump.
        let dt = if dt.is_finite() { dt.min(0.034) } else { dt };
        let scroll = glide_to(self.scroll, self.scroll_to, dt, 0.5);
        let scrolls = scroll != self.scroll;
        self.scroll = scroll;
        let turns = self.tab == Tab::Stats && self.pages.glide(&self.stats_cat, dt);
        self.dirty |= scrolls || turns;
        scrolls || turns
    }

    pub fn on_click(&mut self, x: f32, y: f32, snap: &EngineSnapshot) -> PanelAction {
        if self.end_drag() || std::mem::take(&mut self.ignore_release) {
            return PanelAction::None;
        }
        let Some(target) = self.target_at(x, y) else {
            return PanelAction::None;
        };
        self.dirty = true;
        self.desk_is_full = false;
        let update = |change: &dyn Fn(&mut UserSettings)| {
            let mut settings = snap.settings.clone();
            change(&mut settings);
            PanelAction::UpdateSettings(settings)
        };
        match target {
            HitTarget::Close => return PanelAction::Close,
            HitTarget::HideCats => return PanelAction::HideCats,
            HitTarget::Tab(tab) => {
                if self.tab != tab {
                    self.tab = tab;
                    (self.scroll, self.scroll_to) = (0., 0.);
                }
            }

            HitTarget::StatsCat(cat) => self.stats_cat = cat,
            HitTarget::TurnPage(next) => {
                if let Some(cat) = self.pages.beside(&self.stats_cat, next) {
                    self.stats_cat = cat;
                }
            }
            HitTarget::FeedCat => return PanelAction::FeedCat(self.stats_cat.clone()),
            HitTarget::Level => {}
            HitTarget::WeekOfCat(cat) => self.week_of_cat = cat,
            HitTarget::WeekDay(_) => {}
            HitTarget::ShowWeek(week) => {
                self.show_week = week;
                self.share_failed = false;
            }
            HitTarget::ShareWeek => return PanelAction::ShareWeek,
            HitTarget::EnableAppTracking => {
                return update(&|s| s.smart_focus_consent = SmartFocusConsent::Granted);
            }

            HitTarget::CatCard(cat) => return self.toggle_cat(snap, cat),
            HitTarget::AlignCats => return PanelAction::AlignCats,
            HitTarget::Scale(scale) => return update(&|s| s.scale = scale),

            HitTarget::GearCat(cat) => self.editing_cat = Some(cat),
            HitTarget::GearSlot(slot) => {
                if self.gear_slot != slot {
                    self.gear_slot = slot;
                    (self.scroll, self.scroll_to) = (0., 0.);
                }
            }
            HitTarget::GearRandom => return self.wear_random(snap),
            HitTarget::GearUndo => return self.undo_random(snap),
            HitTarget::GearItem(slot, item) => return self.wear(snap, slot, item),
            HitTarget::DeskSkin(skin) => return update(&|s| s.desk_skin = skin),

            HitTarget::CatSounds => {
                return update(&|s| s.set_sounds(!s.hears_cats(), s.heard_typing()));
            }
            HitTarget::TypingSound(sound) => {
                if sound != TypingSound::Off && sound == snap.settings.heard_typing() {
                    return PanelAction::HearSounds;
                }
                return update(&|s| s.set_sounds(s.hears_cats(), sound));
            }
            HitTarget::Volume(volume) if volume == snap.settings.volume => {
                return PanelAction::HearSounds;
            }
            HitTarget::Volume(volume) => return update(&|s| s.volume = volume),

            HitTarget::Switch(switch) => return update(&|s| switch.flip(s)),
            HitTarget::ShowUpdates => return PanelAction::ShowUpdates,
            HitTarget::OpenModsFolder => return PanelAction::OpenModsFolder,
            HitTarget::ReloadMods => return PanelAction::ReloadMods,
        }
        PanelAction::None
    }

    fn target_at(&self, x: f32, y: f32) -> Option<HitTarget> {
        self.hits
            .iter()
            .rev()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, target)| target.clone())
    }

    fn set_hover(&mut self, target: Option<HitTarget>) -> bool {
        let changed = self.hover != target;
        self.hover = target;
        self.dirty |= changed;
        changed
    }

    // Drawing

    pub fn render(&mut self, snap: &EngineSnapshot) {
        self.draw(snap);
        // Something else can be under a resting pointer now, such as after scrolling.
        if let Some((x, y)) = self.pointer.filter(|_| !self.pages.is_dragged()) {
            let target = self.target_at(x, y);
            if self.set_hover(target) {
                self.draw(snap);
            }
        }
    }

    fn draw(&mut self, snap: &EngineSnapshot) {
        self.dirty = false;
        self.hits.clear();
        self.max_scroll = 0.;
        self.canvas.pixels.fill(Color::TRANSPARENT);

        let frame = Area::new(0., 0., PANEL_LOGICAL_W, PANEL_LOGICAL_H).inset(0.5);
        self.canvas.round_rect(frame, 18., BASE);
        self.canvas.outline(frame, 18., 1., BORDER);
        self.render_header();
        self.render_tabs();
        match self.tab {
            Tab::Stats => self.render_stats(snap),
            Tab::Cats => self.render_cats(snap),
            Tab::Gear => self.render_gear(snap),
            Tab::Sound => self.render_sound(snap),
            Tab::Settings => self.render_settings(snap),
        }
    }

    fn render_header(&mut self) {
        self.canvas.icon(Icon::Paw, PINK, (16., 11.), 23.);
        let title = Area::new(47., 10., 190., 26.);
        self.canvas.text_left("MeowDesk", title, bold(20., WHITE));

        let hide = Area::new(246., 10., 66., 26.);
        self.button(hide, 13., [CHIP_ACTIVE, RULE], HitTarget::HideCats);
        self.canvas.outline(hide.inset(0.5), 13., 1., PINK);
        self.icon_label(Icon::Hide, "Hide", PINK, hide);

        let close = Area::new(320., 8., 30., 30.);
        if self.hit(close, HitTarget::Close) {
            self.canvas.round_rect(close, 15., RULE);
        }
        self.canvas.icon(Icon::Close, MUTED, (325.5, 13.5), 19.);
    }

    fn render_tabs(&mut self) {
        self.canvas
            .round_rect(Area::new(12., 46., 338., 40.), 20., TRACK);
        let mut x = 16.;
        for (tab, icon, label, w) in [
            (Tab::Stats, Icon::Stats, "Stats", 62.),
            (Tab::Cats, Icon::Cats, "Cats", 58.),
            (Tab::Gear, Icon::Hat, "Gear", 60.),
            (Tab::Sound, Icon::Sound, "Sound", 66.),
            (Tab::Settings, Icon::Settings, "Settings", 76.),
        ] {
            let area = Area::new(x, 50., w, 32.);
            let selected = self.tab == tab;
            let hovered = self.hit(area, HitTarget::Tab(tab));
            if selected || hovered {
                let color = if selected { PINK } else { RULE };
                self.canvas.round_rect(area, 16., color);
            }
            let ink = if selected { PINK_INK } else { MUTED };
            self.icon_label(icon, label, ink, area);
            x += w + 2.;
        }
    }

    // Building blocks for the tabs

    /// Makes the visible part of an area clickable. Returns whether the pointer is over it.
    fn hit(&mut self, area: Area, target: HitTarget) -> bool {
        let hovered = self.hover.as_ref() == Some(&target);
        let visible = match self.canvas.clip() {
            Some(clip) => area.intersect(clip),
            None => Some(area),
        };
        self.hits.extend(visible.map(|area| (area, target)));
        hovered
    }

    /// A clickable background that changes its color under the pointer.
    fn button(&mut self, area: Area, radius: f32, [idle, hover]: [Rgb; 2], target: HitTarget) {
        let color = if self.hit(area, target) { hover } else { idle };
        self.canvas.round_rect(area, radius, color);
    }

    /// An icon with its label, both in the middle of an area.
    fn icon_label(&mut self, icon: Icon, label: &str, ink: Rgb, area: Area) {
        const ICON: f32 = 14.;
        const ICON_SPACE: f32 = 17.;
        let style = bold(12.5, ink);
        let content = ICON_SPACE + self.canvas.measure(label, style);
        let x = area.x + (area.w - content) * 0.5;
        let y = area.y + (area.h - ICON) * 0.5;
        self.canvas.icon(icon, ink, (x, y), ICON);
        let text = Area {
            x: x + ICON_SPACE,
            ..area
        };
        self.canvas.text_left(label, text, style);
    }

    /// One dark track with a few choices in it, one of which is selected.
    fn segments(&mut self, track: Area, choices: Vec<(&str, bool, HitTarget)>) {
        const GAP: f32 = 2.;
        self.canvas.round_rect(track, 12., TRACK);
        let inner = track.inset(3.);
        let count = choices.len() as f32;
        let w = (inner.w - GAP * (count - 1.)) / count;
        for (i, (label, selected, target)) in choices.into_iter().enumerate() {
            let area = Area {
                x: inner.x + i as f32 * (w + GAP),
                w,
                ..inner
            };
            let hovered = self.hit(area, target);
            if selected || hovered {
                let color = if selected { LILAC } else { RULE };
                self.canvas.round_rect(area, 9., color);
            }
            let ink = if selected { BASE } else { WHITE };
            self.canvas.label(label, area, bold(12.5, ink));
        }
    }

    /// Lets a grid of cards scroll as far as its last row, and returns where each card goes.
    fn grid(&mut self, count: usize, top: f32, bottom: f32, card_h: f32) -> Vec<Area> {
        let rows = count.div_ceil(COLUMNS) as f32;
        let content = rows * (card_h + CARD_GAP) - CARD_GAP;
        self.max_scroll = (content - (bottom - top)).max(0.);
        self.scroll = self.scroll.clamp(0., self.max_scroll);
        self.scroll_to = self.scroll_to.clamp(0., self.max_scroll);
        (0..count)
            .map(|i| {
                let column = (i % COLUMNS) as f32;
                let row = (i / COLUMNS) as f32;
                Area::new(
                    LEFT + column * (CARD_W + CARD_GAP),
                    top + row * (card_h + CARD_GAP) - self.scroll,
                    CARD_W,
                    card_h,
                )
            })
            .collect()
    }

    /// Shows beside a list which part of it is visible, when that is not all of it.
    fn scroll_mark(&mut self, top: f32, bottom: f32) {
        if self.max_scroll <= 0. {
            return;
        }
        let track = bottom - top;
        let h = track * track / (track + self.max_scroll);
        let y = top + (track - h) * self.scroll / self.max_scroll;
        self.canvas
            .round_rect(Area::new(352., y, 3.5, h), 1.75, SWITCH_OFF);
    }

    /// The background of a card that shows a cat.
    fn card(&mut self, area: Area, selected: bool, target: HitTarget) {
        let colors = if selected {
            [TILE_ACTIVE; 2]
        } else {
            [TILE, TILE_HOVER]
        };
        self.button(area, 14., colors, target);
        if selected {
            self.canvas.outline(area.inset(0.5), 14., 1.2, PINK);
        }
    }

    fn check_badge(&mut self, card: Area) {
        let (x, y) = (card.x + card.w - 20., card.y + 5.);
        self.canvas.round_rect(Area::new(x, y, 16., 16.), 8., PINK);
        self.canvas.icon(Icon::Check, BASE, (x + 2., y + 2.), 12.);
    }

    fn draw_cat(&mut self, snap: &EngineSnapshot, cat: &str, outfit: &CatOutfit, area: Area) {
        let desk = snap.settings.desk_skin;
        let portrait = Portrait {
            cat,
            outfit,
            desk,
            on_mouse: false,
        };
        self.canvas.cat(portrait, area);
    }
}

/// One step of a movement that gets slower near its end. It arrives when less than `close` is left.
fn glide_to(from: f32, to: f32, dt: f32, close: f32) -> f32 {
    const TIME: f32 = 0.055;
    let left = (to - from) * (-dt / TIME).exp();
    if left.abs() < close {
        to
    } else {
        to - left
    }
}

fn cat_name(id: &str) -> String {
    find_cat(id).map_or_else(|| "my cat".to_string(), |cat| cat.name)
}

#[cfg(test)]
mod tests;
