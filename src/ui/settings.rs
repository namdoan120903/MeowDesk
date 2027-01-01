//! The Settings tab: a list of switches, and the version of the app.

use super::{
    canvas::{bold, regular, Area},
    theme::{MUTED, PINK, ROW_HOVER, RULE, SWITCH_KNOB_ON, SWITCH_OFF, TILE, TILE_HOVER, WHITE},
    HitTarget, UiPanel, LEFT, WIDTH,
};
use crate::domain::types::{EngineSnapshot, SmartFocusConsent, UserSettings};

const TOP: f32 = 93.;
const BOTTOM: f32 = 402.;
const ROW: f32 = 39.;
const FOOTER: f32 = 36.;
const VIEW: Area = Area::new(12., TOP, 338., BOTTOM - TOP);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    HideInFullscreen,
    PeekWithCtrl,
    AppTracking,
    ClickThrough,
    FollowCursor,
    BreakReminder,
    AutoStart,
}

impl Switch {
    pub(super) const ALL: [Self; 7] = [
        Self::HideInFullscreen,
        Self::PeekWithCtrl,
        Self::AppTracking,
        Self::ClickThrough,
        Self::FollowCursor,
        Self::BreakReminder,
        Self::AutoStart,
    ];

    fn texts(self) -> (&'static str, &'static str) {
        match self {
            Self::HideInFullscreen => ("Hide in full screen", "Step aside for games and videos."),
            Self::PeekWithCtrl => ("See through with Ctrl", "Point at a cat and hold Ctrl."),
            Self::AppTracking => ("App tracking", "Save app names and time locally."),
            Self::ClickThrough => ("Click-through", "Use the tray to reopen settings."),
            Self::FollowCursor => ("Follow cursor", "Let cats watch your pointer."),
            Self::BreakReminder => ("Break reminder", "Gentle nudge after 45m focused."),
            Self::AutoStart => ("Launch at startup", "Show your cats when you sign in."),
        }
    }

    pub(super) fn is_on(self, settings: &UserSettings) -> bool {
        match self {
            Self::HideInFullscreen => settings.hide_in_fullscreen,
            Self::PeekWithCtrl => settings.peek_with_ctrl,
            Self::AppTracking => settings.smart_focus_consent == SmartFocusConsent::Granted,
            Self::ClickThrough => settings.ghost_lock,
            Self::FollowCursor => settings.follow_cursor,
            Self::BreakReminder => settings.break_reminder,
            Self::AutoStart => settings.auto_start,
        }
    }

    pub(super) fn flip(self, settings: &mut UserSettings) {
        let on = !self.is_on(settings);
        match self {
            Self::HideInFullscreen => settings.hide_in_fullscreen = on,
            Self::PeekWithCtrl => settings.peek_with_ctrl = on,
            Self::AppTracking => {
                settings.smart_focus_consent = if on {
                    SmartFocusConsent::Granted
                } else {
                    SmartFocusConsent::Denied
                };
            }
            Self::ClickThrough => settings.ghost_lock = on,
            Self::FollowCursor => settings.follow_cursor = on,
            Self::BreakReminder => settings.break_reminder = on,
            Self::AutoStart => settings.auto_start = on,
        }
    }
}

impl UiPanel {
    pub(super) fn render_settings(&mut self, snap: &EngineSnapshot) {
        let total = Switch::ALL.len() as f32 * ROW + FOOTER;
        self.max_scroll = (total - VIEW.h).max(0.);
        self.scroll = self.scroll.clamp(0., self.max_scroll);
        self.scroll_to = self.scroll_to.clamp(0., self.max_scroll);

        self.canvas.set_clip(Some(VIEW));
        for (i, switch) in Switch::ALL.into_iter().enumerate() {
            let y = TOP + i as f32 * ROW - self.scroll;
            let row = Area::new(LEFT, y, WIDTH, ROW);
            if row.intersect(VIEW).is_none() {
                continue;
            }
            if i > 0 {
                self.canvas.rect(Area::new(LEFT, y, WIDTH, 1.), RULE);
            }
            let on = switch.is_on(&snap.settings);
            self.switch_row(y, switch.texts(), on, HitTarget::Switch(switch));
        }

        let y = TOP + Switch::ALL.len() as f32 * ROW - self.scroll;
        if Area::new(LEFT, y, WIDTH, FOOTER).intersect(VIEW).is_some() {
            self.canvas.rect(Area::new(LEFT, y, WIDTH, 1.), RULE);
            let version = concat!("v", env!("CARGO_PKG_VERSION"));
            let line = Area::new(18., y + 6., 52., 28.);
            self.canvas.text_left(version, line, regular(12., MUTED));

            let mod_count = crate::mods::registry().mods().len();
            let mods_label = if mod_count == 0 {
                "Mods".to_string()
            } else {
                format!("Mods ({mod_count})")
            };
            let mods_btn = Area::new(72., y + 6., 70., 28.);
            self.button(mods_btn, 14., [TILE, TILE_HOVER], HitTarget::OpenModsFolder);
            self.canvas
                .label(&mods_label, mods_btn, bold(12., WHITE));

            let reload_btn = Area::new(146., y + 6., 54., 28.);
            self.button(reload_btn, 14., [TILE, TILE_HOVER], HitTarget::ReloadMods);
            self.canvas.label("Reload", reload_btn, bold(12., WHITE));

            let button = Area::new(204., y + 6., 136., 28.);
            self.button(button, 14., [TILE, TILE_HOVER], HitTarget::ShowUpdates);
            self.canvas
                .label("Check for updates", button, bold(12., WHITE));
        }
        self.canvas.set_clip(None);
        self.scroll_mark(TOP, BOTTOM);
    }

    pub(super) fn switch_row(
        &mut self,
        y: f32,
        (title, hint): (&str, &str),
        on: bool,
        target: HitTarget,
    ) {
        let row = Area::new(LEFT, y + 2., WIDTH, ROW - 3.);
        if self.hit(row, target) {
            self.canvas.round_rect(row, 10., ROW_HOVER);
        }
        self.canvas.text(title, (20., y + 4.), bold(13.5, WHITE));
        self.canvas.text(hint, (20., y + 20.), regular(12., MUTED));

        let (track, knob, knob_x) = if on {
            (PINK, SWITCH_KNOB_ON, 322.)
        } else {
            (SWITCH_OFF, WHITE, 306.5)
        };
        self.canvas
            .round_rect(Area::new(304., y + 9.5, 36., 20.), 10., track);
        self.canvas
            .round_rect(Area::new(knob_x, y + 12., 15., 15.), 7.5, knob);
    }
}
