//! The cats on the Stats card, one page for each. The user drags them sideways,
//! or clicks beside the cat or on a dot.

use super::{
    canvas::{Area, Backdrop, Portrait},
    scenes::scene,
    theme::{Icon, MUTED, PINK, TRACK, WHITE},
    HitTarget, UiPanel,
};
use crate::domain::types::EngineSnapshot;

/// How far the pointer moves for one page.
const PAGE_W: f32 = 150.;
/// A shorter movement is still a click.
const CLICK: f32 = 5.;
/// This part of a page is enough to turn it.
const TURN: f32 = 0.15;
/// How far the first and the last page can be pulled away.
const STRETCH: f32 = 0.2;

#[derive(Clone, Copy)]
struct Drag {
    from_x: f32,
    /// The page that was shown when the cats began to move. `None` while it is still a click.
    from: Option<f32>,
}

#[derive(Default)]
pub(super) struct Pages {
    /// All cats together, and then each one on the desk.
    cats: Vec<Option<String>>,
    /// The page that is shown. Between two pages it is not a whole number.
    at: f32,
    drag: Option<Drag>,
    /// The drag moved the cats since the last frame.
    pulled: bool,
}

impl Pages {
    fn index_of(&self, cat: &Option<String>) -> f32 {
        self.cats.iter().position(|c| c == cat).unwrap_or(0) as f32
    }

    /// The page after the chosen cat, or before it. `None` at the ends.
    pub fn beside(&self, chosen: &Option<String>, next: bool) -> Option<Option<String>> {
        let i = self.index_of(chosen) as usize;
        let i = if next { i + 1 } else { i.checked_sub(1)? };
        self.cats.get(i).cloned()
    }

    pub fn press(&mut self, x: f32) {
        self.drag = Some(Drag {
            from_x: x,
            from: None,
        });
    }

    #[cfg(test)]
    pub fn at(&self) -> f32 {
        self.at
    }

    pub fn is_dragged(&self) -> bool {
        self.drag.is_some_and(|drag| drag.from.is_some())
    }

    /// Follows the pointer. Returns whether the cats are being dragged.
    pub fn follow(&mut self, x: f32) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        if drag.from.is_none() && (x - drag.from_x).abs() > CLICK {
            // The cats may have moved on since the button went down.
            (drag.from_x, drag.from) = (x, Some(self.at));
        }
        let Some(from) = drag.from else {
            return false;
        };
        let last = self.cats.len().saturating_sub(1) as f32;
        let pulled_to = from - (x - drag.from_x) / PAGE_W;
        self.at = pulled_to.clamp(-STRETCH, last + STRETCH);
        self.pulled = true;
        true
    }

    /// Ends a drag. Returns the cat to show, or `None` when it was only a click.
    pub fn release(&mut self, chosen: &Option<String>) -> Option<Option<String>> {
        let from = self.drag.take()?.from?;
        self.pulled = false;
        // Counted from the chosen cat, because the cats may still have been on their way to it.
        let turned = self.at - from;
        let pages = (turned.abs() + 1. - TURN).floor() * turned.signum();
        let last = self.cats.len().saturating_sub(1) as f32;
        let page = (self.index_of(chosen) + pages).clamp(0., last);
        self.cats.get(page as usize).cloned()
    }

    /// Moves closer to the chosen cat. Returns whether something moved since the last frame.
    pub fn glide(&mut self, chosen: &Option<String>, dt: f32) -> bool {
        if self.is_dragged() {
            return std::mem::take(&mut self.pulled);
        }
        let next = super::glide_to(self.at, self.index_of(chosen), dt, 0.005);
        let moves = next != self.at;
        self.at = next;
        moves
    }
}

impl UiPanel {
    /// The place behind the shown cat. While the pages move, the next one appears over it.
    pub(super) fn render_scene(&mut self, snap: &EngineSnapshot, area: Area, radius: f32) {
        let active = &snap.settings.active_cats;
        self.pages.cats.clear();
        self.pages.cats.push(None);
        self.pages.cats.extend(active.iter().cloned().map(Some));

        let at = self.pages.at.clamp(0., active.len() as f32);
        for (page, opacity) in [(at.floor(), 1.), (at.ceil(), at.fract())] {
            if opacity > 0. {
                let svg = scene(self.pages.cats[page as usize].as_deref());
                let backdrop = Backdrop {
                    svg,
                    area,
                    view: area,
                    radius,
                    shaded: true,
                };
                self.canvas.backdrop(backdrop, opacity);
            }
        }
    }

    /// The cats inside `area`, with a dot for each page below them.
    pub(super) fn render_pages(&mut self, snap: &EngineSnapshot, area: Area) {
        let active = &snap.settings.active_cats;
        let at = self.pages.at;
        // Room for a cat that slides out to the left.
        self.canvas.set_clip(Some(Area {
            x: area.x - 26.,
            w: area.w + 26.,
            ..area
        }));
        for (i, page) in self.pages.cats.iter().enumerate() {
            // They fade away, so none is cut off in the middle of the sky.
            let away = i as f32 - at;
            let opacity = 1. - 1.4 * away.abs();
            if opacity <= 0. {
                continue;
            }
            let cats = page.as_ref().map_or(&active[..], std::slice::from_ref);
            for (cat, place) in cats.iter().zip(places(cats.len())) {
                let portrait = Portrait {
                    cat,
                    outfit: &snap.settings.outfit(cat),
                    desk: snap.settings.desk_skin,
                    on_mouse: false,
                };
                let place = Area {
                    x: area.x + place.x + away * area.w * 0.45,
                    y: area.y + place.y,
                    ..place
                };
                self.canvas.faded_cat(portrait, place, opacity);
            }
        }
        self.canvas.set_clip(None);

        self.render_sides(area);
        const STEP: f32 = 14.;
        let count = self.pages.cats.len() as f32;
        let mut x = area.x + (area.w - count * STEP - 8.) * 0.5;
        for i in 0..self.pages.cats.len() {
            // The dot of the shown page is longer, and it stretches while the pages move.
            let near = (1. - (i as f32 - at).abs()).max(0.);
            let w = STEP + 8. * near;
            let spot = Area::new(x, area.y + area.h - 1., w, 16.);
            let hovered = self.hit(spot, HitTarget::StatsCat(self.pages.cats[i].clone()));
            let color = if near > 0.5 {
                PINK
            } else if hovered {
                WHITE
            } else {
                MUTED
            };
            let dot = Area::new(x + 4., spot.y + 5., w - 8., 6.);
            self.canvas.round_rect(dot, 3., color);
            x += w;
        }
    }

    /// A click left or right of the middle of the cat turns the page. The arrow only shows
    /// under the pointer.
    fn render_sides(&mut self, area: Area) {
        const ARROW: f32 = 20.;
        let middle = area.x + area.w * 0.5;
        // On the left it begins beside the switch.
        let left = area.x - 26.;
        let right = area.x + area.w;
        let h = area.h - 2.;
        for (next, x, w, arrow, icon) in [
            (false, left, middle - left, area.x + 2., Icon::Left),
            (
                true,
                middle,
                right - middle,
                right - ARROW - 4.,
                Icon::Right,
            ),
        ] {
            if self.pages.beside(&self.stats_cat, next).is_none() {
                continue;
            }
            let side = Area::new(x, area.y, w, h);
            if self.hit(side, HitTarget::TurnPage(next)) {
                let y = area.y + (area.h - ARROW) * 0.5;
                let circle = Area::new(arrow, y, ARROW, ARROW);
                self.canvas.round_rect(circle, ARROW * 0.5, TRACK);
                self.canvas.icon(icon, WHITE, (arrow + 3., y + 3.), 14.);
            }
        }
    }
}

/// Where up to four cats sit on a page of 164 x 88.
pub(super) fn places(count: usize) -> Vec<Area> {
    let row = |cats: usize, w: f32, bottom: f32| {
        let h = w * 124. / 222.;
        let left = (164. - cats as f32 * w) * 0.5;
        (0..cats).map(move |i| Area::new(left + i as f32 * w, bottom - h, w, h))
    };
    match count {
        1 => row(1, 147., 86.).collect(),
        2 => row(2, 82., 74.).collect(),
        _ => row(count - 2, 77., 45.).chain(row(2, 77., 87.)).collect(),
    }
}
