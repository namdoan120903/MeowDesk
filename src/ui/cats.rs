//! The Cats tab: which cats are on the desk, and how big they are.

use super::{
    canvas::{bold, regular, Area},
    theme::{CHIP_ACTIVE, MUTED, PINK, RULE, WHITE},
    HitTarget, PanelAction, UiPanel,
};
use crate::domain::{
    catalog::{cats, MAX_CATS},
    types::EngineSnapshot,
};

const VIEW: Area = Area::new(12., 96., 338., 266.);
const SIZES: [(f32, &str); 3] = [(1., "S"), (1.25, "M"), (1.5, "L")];

impl UiPanel {
    pub(super) fn render_cats(&mut self, snap: &EngineSnapshot) {
        let active = &snap.settings.active_cats;
        let areas = self.grid(cats().len(), VIEW.y + 2., VIEW.y + VIEW.h - 2., 114.);
        self.canvas.set_clip(Some(VIEW));
        for (cat, area) in cats().iter().zip(areas) {
            if area.intersect(VIEW).is_none() {
                continue;
            }
            let selected = active.contains(&cat.id);
            self.card(area, selected, HitTarget::CatCard(cat.id.clone()));
            let outfit = snap.settings.outfit(&cat.id);
            let portrait = Area::new(area.x + 5., area.y + 12., 96., 54.);
            self.draw_cat(snap, &cat.id, &outfit, portrait);

            // Cats that never sat on the desk have no level to show.
            let progress = snap.cat_progress.get(&cat.id);
            if let Some(progress) = progress.filter(|p| p.total_xp > 0) {
                let level = format!("Lv {}", progress.level);
                let at = (area.x + 9., area.y + 6.);
                self.canvas.text(&level, at, bold(11., MUTED));
            }

            let middle = area.x + area.w * 0.5;
            let ink = if selected { PINK } else { WHITE };
            self.canvas
                .text_centered(&cat.name, (middle, area.y + 70.), bold(14., ink));
            self.canvas
                .text_centered(&cat.tagline, (middle, area.y + 89.), regular(12., MUTED));
            if selected {
                self.check_badge(area);
            }
        }
        self.canvas.set_clip(None);
        self.render_cats_footer(snap, active.len());
    }

    fn render_cats_footer(&mut self, snap: &EngineSnapshot, count: usize) {
        let row = Area::new(16., 368., 80., 34.);
        let note = format!("{count} of {MAX_CATS} cats");
        self.canvas.text_left(&note, row, regular(12.5, MUTED));
        if count > 1 {
            let area = Area::new(98., 371., 58., 28.);
            self.button(area, 10., [CHIP_ACTIVE, RULE], HitTarget::AlignCats);
            self.canvas.label("Align", area, bold(12., PINK));
        }

        let label = Area { x: 206., ..row };
        self.canvas.text_left("Size", label, regular(12.5, MUTED));
        let sizes = SIZES.map(|(scale, label)| {
            let selected = (snap.settings.scale - scale).abs() < 0.08;
            (label, selected, HitTarget::Scale(scale))
        });
        self.segments(Area::new(238., 368., 110., 34.), sizes.into());
    }

    /// Adds a cat to the desk, or takes it away. The last one stays.
    pub(super) fn toggle_cat(&mut self, snap: &EngineSnapshot, cat: String) -> PanelAction {
        let mut settings = snap.settings.clone();
        let active = &mut settings.active_cats;
        if let Some(i) = active.iter().position(|id| *id == cat) {
            if active.len() == 1 {
                return PanelAction::None;
            }
            active.remove(i);
        } else {
            // A new cat takes the last place on a full desk.
            active.truncate(MAX_CATS - 1);
            active.push(cat.clone());
            self.editing_cat = Some(cat);
        }
        PanelAction::UpdateSettings(settings)
    }
}
