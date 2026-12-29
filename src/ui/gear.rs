//! The Gear tab: what each cat wears, and the theme of the desk.

use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    canvas::{bold, regular, Area},
    cat_name,
    format::truncate,
    theme::{Icon, BASE, CHIP_ACTIVE, LILAC, LILAC_HOVER, MUTED, PINK, RULE, TILE, WHITE},
    HitTarget, PanelAction, UiPanel, LEFT, WIDTH,
};
use crate::domain::{
    catalog::{items_for, DeskTheme, GearSlot},
    types::{CatOutfit, EngineSnapshot},
};

const BOTTOM: f32 = 400.;
const THEMES: [(Option<DeskTheme>, &str); 5] = [
    (None, "Auto"),
    (Some(DeskTheme::Cream), "Cream"),
    (Some(DeskTheme::Pink), "Pink"),
    (Some(DeskTheme::Matcha), "Matcha"),
    (Some(DeskTheme::Dark), "Dark"),
];

fn slot_label(slot: GearSlot) -> &'static str {
    match slot {
        GearSlot::Hat => "Hats",
        GearSlot::Glasses => "Glasses",
        GearSlot::Collar => "Collar",
        GearSlot::Prop => "Desk",
    }
}

impl UiPanel {
    pub(super) fn render_gear(&mut self, snap: &EngineSnapshot) {
        let active = &snap.settings.active_cats;
        let cat = self.dressed_cat(snap);
        let outfit = snap.settings.outfit(&cat);
        self.render_gear_header(snap, &cat, &outfit);

        let mut y = 146.;
        if active.len() > 1 {
            let chips = active
                .iter()
                .map(|id| {
                    let target = HitTarget::GearCat(id.clone());
                    (cat_name(id).to_string(), *id == cat, target)
                })
                .collect();
            self.chips(Area::new(LEFT, y, WIDTH, 26.), 9., 11.5, chips);
            y += 32.;
        }
        self.render_slots(y);
        y += 36.;
        if self.gear_slot == GearSlot::Prop {
            self.render_themes(snap, y);
            y += 42.;
        }
        self.render_items(snap, &cat, outfit, y);
    }

    fn render_gear_header(&mut self, snap: &EngineSnapshot, cat: &str, outfit: &CatOutfit) {
        self.draw_cat(snap, cat, outfit, Area::new(LEFT, 94., 82., 46.));
        self.canvas
            .text("Styling", (104., 100.), regular(12., MUTED));
        self.canvas
            .text(cat_name(cat), (104., 116.), bold(16.5, WHITE));

        if self.undo_outfit.as_ref().is_some_and(|(id, _)| id == cat) {
            let undo = Area::new(224., 102., 28., 28.);
            self.button(undo, 10., [TILE, RULE], HitTarget::GearUndo);
            self.canvas.icon(Icon::Undo, MUTED, (231., 109.), 14.);
        }
        let random = Area::new(258., 102., 90., 28.);
        self.button(random, 10., [LILAC, LILAC_HOVER], HitTarget::GearRandom);
        self.canvas.icon(Icon::Dice, BASE, (267., 109.), 14.);
        let label = Area { x: 285., ..random };
        self.canvas.text_left("Random", label, bold(12.5, BASE));
    }

    fn render_slots(&mut self, y: f32) {
        let w = (WIDTH - 12.) / 4.;
        for (i, slot) in GearSlot::ALL.into_iter().enumerate() {
            let area = Area::new(LEFT + i as f32 * (w + 4.), y, w, 28.);
            let selected = slot == self.gear_slot;
            let hovered = self.hit(area, HitTarget::GearSlot(slot));
            if selected || hovered {
                let color = if selected { CHIP_ACTIVE } else { RULE };
                self.canvas.round_rect(area, 10., color);
            }
            let ink = if selected { PINK } else { MUTED };
            self.canvas.label(slot_label(slot), area, bold(13., ink));
        }
    }

    fn render_themes(&mut self, snap: &EngineSnapshot, y: f32) {
        let current = snap.settings.desk_skin;
        let themes =
            THEMES.map(|(theme, label)| (label, theme == current, HitTarget::DeskSkin(theme)));
        self.segments(Area::new(LEFT, y, WIDTH, 34.), themes.into());
    }

    fn render_items(&mut self, snap: &EngineSnapshot, cat: &str, outfit: CatOutfit, top: f32) {
        let slot = self.gear_slot;
        let mut choices = vec![(None, "None")];
        choices.extend(items_for(slot).map(|item| (Some(item.id.clone()), item.name.as_str())));
        let areas = self.grid(choices.len(), top, BOTTOM - 6., 84.);
        let view = Area::new(12., top, 338., BOTTOM - top);
        self.canvas.set_clip(Some(view));
        let mut preview = outfit.clone();
        let mut worn = outfit;
        let worn = worn.slot_mut(slot);
        for ((item, name), area) in choices.into_iter().zip(areas) {
            if area.intersect(view).is_none() {
                continue;
            }
            let selected = item == *worn;
            self.card(area, selected, HitTarget::GearItem(slot, item.clone()));
            *preview.slot_mut(slot) = item;
            let portrait = Area::new(area.x + 9., area.y + 8., 88., 49.);
            self.draw_cat(snap, cat, &preview, portrait);

            let ink = if selected { PINK } else { WHITE };
            let at = (area.x + area.w * 0.5, area.y + 61.);
            self.canvas
                .text_centered(&truncate(name, 13), at, bold(12.5, ink));
            if selected {
                self.check_badge(area);
            }
        }
        self.canvas.set_clip(None);
    }

    /// The cat that gets new gear: the chosen one, or the first one on the desk.
    fn dressed_cat(&self, snap: &EngineSnapshot) -> String {
        let active = &snap.settings.active_cats;
        self.editing_cat
            .clone()
            .filter(|id| active.contains(id))
            .unwrap_or_else(|| active[0].clone())
    }

    fn dress(snap: &EngineSnapshot, cat: String, outfit: CatOutfit) -> PanelAction {
        let mut settings = snap.settings.clone();
        settings.cat_outfits.insert(cat, outfit);
        PanelAction::UpdateSettings(settings)
    }

    pub(super) fn wear(
        &self,
        snap: &EngineSnapshot,
        slot: GearSlot,
        item: Option<String>,
    ) -> PanelAction {
        let cat = self.dressed_cat(snap);
        let mut outfit = snap.settings.outfit(&cat);
        *outfit.slot_mut(slot) = item;
        Self::dress(snap, cat, outfit)
    }

    pub(super) fn wear_random(&mut self, snap: &EngineSnapshot) -> PanelAction {
        let cat = self.dressed_cat(snap);
        // Undo goes back to what the cat wore before the first random outfit.
        if self.undo_outfit.as_ref().is_none_or(|(id, _)| *id != cat) {
            self.undo_outfit = Some((cat.clone(), snap.settings.outfit(&cat)));
        }
        Self::dress(snap, cat, random_outfit())
    }

    pub(super) fn undo_random(&mut self, snap: &EngineSnapshot) -> PanelAction {
        let cat = self.dressed_cat(snap);
        match self.undo_outfit.take_if(|(id, _)| *id == cat) {
            Some((_, outfit)) => Self::dress(snap, cat, outfit),
            None => PanelAction::None,
        }
    }
}

fn random_outfit() -> CatOutfit {
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |t| t.as_nanos() as u64);
    let mut random = |below: usize| {
        // One step of a linear congruential generator. Its high bits are the good ones.
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 32) as usize % below
    };
    let mut outfit = CatOutfit::default();
    for (slot, percent) in GearSlot::ALL.into_iter().zip([90, 50, 60, 75]) {
        let fitting: Vec<_> = items_for(slot).collect();
        if random(100) < percent && !fitting.is_empty() {
            *outfit.slot_mut(slot) = Some(fitting[random(fitting.len())].id.clone());
        }
    }
    outfit
}
