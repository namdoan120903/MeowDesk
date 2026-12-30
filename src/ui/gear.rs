//! The Gear tab: what each cat wears, and the theme of the desk.

use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    canvas::{bold, Area, Portrait},
    cat_name,
    theme::{Icon, BASE, CHIP_ACTIVE, LILAC, LILAC_HOVER, MUTED, PINK, RULE, TILE, TRACK, WHITE},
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

const PAGES: [(Option<GearSlot>, &str); 5] = [
    (Some(GearSlot::Hat), "Hats"),
    (Some(GearSlot::Glasses), "Glasses"),
    (Some(GearSlot::Collar), "Collar"),
    (Some(GearSlot::Prop), "Desk"),
    (None, "Theme"),
];

/// One card: what it is called, and how the cat looks with it.
struct Choice {
    name: &'static str,
    selected: bool,
    outfit: CatOutfit,
    desk: Option<DeskTheme>,
    target: HitTarget,
}

/// Where the cat goes on a card. It is larger where the difference is small.
/// Hats need the room above it, and things on the desk the room beside it.
fn portrait(slot: Option<GearSlot>, card: Area) -> Area {
    match slot {
        Some(GearSlot::Hat | GearSlot::Prop) | None => {
            Area::new(card.x + 9., card.y + 8., 88., 49.)
        }
        Some(GearSlot::Glasses | GearSlot::Collar) => {
            let (w, h) = (104., 58.);
            Area::new(card.x + card.w * 0.5 - 0.5 * w, card.y + 58. - h, w, h)
        }
    }
}

impl UiPanel {
    pub(super) fn render_gear(&mut self, snap: &EngineSnapshot) {
        let cat = self.dressed_cat(snap);
        let outfit = snap.settings.outfit(&cat);
        self.render_gear_header(snap, &cat, &outfit);

        self.render_slots(144.);
        let choices = self.gear_choices(snap, &outfit);
        self.render_choices(&cat, choices, 180.);
    }

    fn render_gear_header(&mut self, snap: &EngineSnapshot, cat: &str, outfit: &CatOutfit) {
        let active = &snap.settings.active_cats;
        if active.len() > 1 && self.gear_slot.is_none() {
            let line = Area::new(LEFT + 3., 100., WIDTH, 32.);
            let text = "One theme for all your cats";
            self.canvas.text_left(text, line, bold(14., WHITE));
        } else if active.len() > 1 {
            let choices = active
                .iter()
                .map(|id| (id.clone(), id == cat, HitTarget::GearCat(id.clone())))
                .collect();
            self.cat_faces(snap, Area::new(LEFT, 100., 236., 32.), choices);
        } else {
            self.draw_cat(snap, cat, outfit, Area::new(LEFT, 93., 82., 46.));
            let name = Area::new(104., 98., 140., 36.);
            self.canvas
                .text_left(cat_name(cat), name, bold(16.5, WHITE));
        }

        let mut random = Area::new(258., 102., 90., 28.);
        // All cats share one theme, and a random outfit does not change it.
        if self.gear_slot.is_none() {
            return;
        }
        if self.undo_outfit.as_ref().is_some_and(|(id, _)| id == cat) {
            let undo = Area { w: 28., ..random };
            self.button(undo, 10., [TILE, RULE], HitTarget::GearUndo);
            self.canvas.icon(Icon::Undo, MUTED, (265., 109.), 14.);
            (random.x, random.w) = (292., 56.);
        }
        self.button(random, 10., [LILAC, LILAC_HOVER], HitTarget::GearRandom);
        if random.w < 90. {
            let at = (random.x + random.w * 0.5 - 8., random.y + 6.);
            self.canvas.icon(Icon::Dice, BASE, at, 16.);
        } else {
            self.icon_label(Icon::Dice, "Random", BASE, random);
        }
    }

    /// Chooses one of the cats. Their faces peek out of the
    /// row, dressed as on the desk.
    fn cat_faces(
        &mut self,
        snap: &EngineSnapshot,
        track: Area,
        choices: Vec<(String, bool, HitTarget)>,
    ) {
        self.canvas.round_rect(track, 12., TRACK);
        let w = track.w / choices.len() as f32;
        for (i, (id, selected, target)) in choices.into_iter().enumerate() {
            let area = Area {
                x: track.x + i as f32 * w,
                w,
                ..track
            };
            let area = area.inset(2.);
            let hovered = self.hit(area, target);
            if selected || hovered {
                let color = if selected { CHIP_ACTIVE } else { TILE };
                self.canvas.round_rect(area, 10., color);
            }
            // The desk is below the edge and the tail is cut off, so only the head shows.
            let middle = area.x + area.w * 0.5;
            let head = Area::new(middle - 40.5, area.y - 2., 76., 42.5);
            let window = Area::new(middle - 25., area.y, 47.5, area.h);
            self.canvas.set_clip(Some(window));
            self.draw_cat(snap, &id, &snap.settings.outfit(&id), head);
            self.canvas.set_clip(None);
            if selected {
                self.canvas.outline(area, 10., 1.5, PINK);
            }
        }
    }

    fn render_slots(&mut self, y: f32) {
        let w = (WIDTH - 16.) / 5.;
        for (i, (slot, label)) in PAGES.into_iter().enumerate() {
            let area = Area::new(LEFT + i as f32 * (w + 4.), y, w, 28.);
            let selected = slot == self.gear_slot;
            let hovered = self.hit(area, HitTarget::GearSlot(slot));
            if selected || hovered {
                let color = if selected { CHIP_ACTIVE } else { RULE };
                self.canvas.round_rect(area, 10., color);
            }
            let ink = if selected { PINK } else { MUTED };
            self.canvas.label(label, area, bold(13., ink));
        }
    }

    fn gear_choices(&self, snap: &EngineSnapshot, outfit: &CatOutfit) -> Vec<Choice> {
        let desk = snap.settings.desk_skin;
        let Some(slot) = self.gear_slot else {
            let theme = |(theme, name)| Choice {
                name,
                selected: theme == desk,
                outfit: outfit.clone(),
                desk: theme,
                target: HitTarget::DeskSkin(theme),
            };
            return THEMES.map(theme).into();
        };
        let worn = outfit.clone().slot_mut(slot).clone();
        let items = items_for(slot).map(|item| (Some(item.id.clone()), item.name.as_str()));
        std::iter::once((None, "None"))
            .chain(items)
            .map(|(item, name)| {
                let mut outfit = outfit.clone();
                *outfit.slot_mut(slot) = item.clone();
                Choice {
                    name,
                    selected: item == worn,
                    outfit,
                    desk,
                    target: HitTarget::GearItem(slot, item),
                }
            })
            .collect()
    }

    fn render_choices(&mut self, cat: &str, choices: Vec<Choice>, top: f32) {
        let areas = self.grid(choices.len(), top, BOTTOM - 4., 84.);
        let view = Area::new(12., top, 338., BOTTOM - top);
        self.canvas.set_clip(Some(view));
        for (choice, area) in choices.into_iter().zip(areas) {
            if area.intersect(view).is_none() {
                continue;
            }
            self.card(area, choice.selected, choice.target);
            let window = Area::new(area.x + 1., area.y + 2., area.w - 2., 57.);
            // Without this check a picture that is scrolled away would have no clip at all.
            if let Some(window) = window.intersect(view) {
                self.canvas.set_clip(Some(window));
                let picture = Portrait {
                    cat,
                    outfit: &choice.outfit,
                    desk: choice.desk,
                    // A paw would cover half of the collar.
                    on_mouse: self.gear_slot == Some(GearSlot::Collar),
                };
                self.canvas.cat(picture, portrait(self.gear_slot, area));
            }
            self.canvas.set_clip(Some(view));

            let ink = if choice.selected { PINK } else { WHITE };
            let at = (area.x + area.w * 0.5, area.y + 61.);
            let style = bold(12.5, ink);
            let name = self.canvas.shorten(choice.name, area.w - 8., style);
            self.canvas.text_centered(&name, at, style);
            if choice.selected {
                self.check_badge(area);
            }
        }
        self.canvas.set_clip(None);
        self.scroll_mark(top, BOTTOM - 4.);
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
