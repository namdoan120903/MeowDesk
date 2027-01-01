//! The picture of the week. It has the same numbers as the panel, but never app names.

use std::path::PathBuf;

use resvg::tiny_skia::Pixmap;

use super::{
    canvas::{bold, regular, Area, Backdrop, Canvas, Portrait},
    cat_name,
    format::{short_date, weekday},
    pages::places,
    scenes,
    theme::{BASE, MUTED, RULE, TILE, WHITE},
    week::{draw_bars, CAT, YOU},
    UiPanel,
};
use crate::{domain::types::EngineSnapshot, platform};

/// The picture in logical pixels. It is drawn at triple size: 1080 x 1350 px.
const SIZE: (f32, f32) = (360., 450.);
const SCALE: f32 = 3.;

impl UiPanel {
    /// Saves the picture and returns its path. A failure is shown on the button.
    pub fn save_week_image(&mut self, snap: &EngineSnapshot) -> Option<PathBuf> {
        let saved = self.write_week_image(snap);
        self.share_failed = saved.is_none();
        self.dirty = true;
        saved
    }

    fn write_week_image(&self, snap: &EngineSnapshot) -> Option<PathBuf> {
        let picture = self.draw_week_image(snap)?;
        let raw = self
            .stats_cat
            .as_deref()
            .map_or_else(|| "week".to_string(), cat_name);
        let whose: String = raw
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
            .collect();
        let whose = whose.trim();
        let whose = if whose.is_empty() { "cat" } else { whose };
        let dir = platform::pictures_dir()?;
        let path = dir.join(format!("MeowDesk {whose} {}.png", snap.today.date));
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, picture.encode_png().ok()?).ok()?;
        Some(path)
    }

    /// The chosen cat, or all cats on the desk, with what the panel shows about them.
    pub(super) fn draw_week_image(&self, snap: &EngineSnapshot) -> Option<Pixmap> {
        let total = self.week_total(&snap.today)?;
        let days = self.week_days(&snap.today);
        let cats = match &self.stats_cat {
            Some(cat) => std::slice::from_ref(cat),
            None => &snap.settings.active_cats[..],
        };

        let mut canvas = Canvas::new(SIZE, SCALE);
        canvas.rect(Area::new(0., 0., SIZE.0, SIZE.1), BASE);
        let card = Area::new(16., 16., 328., 418.);
        canvas.round_rect(card, 22., TILE);
        // The panel's card, larger and without its left side, where the numbers are.
        const ZOOM: f32 = 1.5;
        let view = Area { h: 162., ..card };
        let scene = Area::new(
            card.x + card.w - 334. * ZOOM,
            card.y,
            334. * ZOOM,
            108. * ZOOM,
        );
        let only = match cats {
            [cat] => Some(cat.as_str()),
            _ => None,
        };
        let backdrop = Backdrop {
            svg: scenes::scene(only),
            area: scene,
            view,
            radius: 22.,
            shaded: false,
        };
        canvas.backdrop(backdrop, 1.);
        for (cat, place) in cats.iter().zip(places(cats.len())) {
            let portrait = Portrait {
                cat,
                outfit: &snap.settings.outfit(cat),
                desk: snap.settings.desk_skin,
                on_mouse: false,
            };
            let area = Area::new(
                scene.x + (168. + place.x) * ZOOM,
                scene.y + (8. + place.y) * ZOOM,
                place.w * ZOOM,
                place.h * ZOOM,
            );
            canvas.cat(portrait, area);
        }

        let middle = SIZE.0 * 0.5;
        let title = match only {
            Some(cat) => format!("My week with {}", cat_name(cat)),
            None => "My week with my cats".to_string(),
        };
        let line = Area::new(card.x + 16., 185., card.w - 32., 24.);
        canvas.text_left(&title, line, bold(17., WHITE));
        let dates = [days.first()?, days.last()?].map(|day| short_date(&day.date));
        let (dates, style) = (dates.join(" – "), regular(12.5, MUTED));
        let x = line.x + line.w - canvas.measure(&dates, style);
        canvas.text_left(&dates, Area { x, ..line }, style);

        // The outer bars end at the margins.
        let across = (card.x + 11., card.w - 22.);
        for (series, y) in [(&YOU, 217.), (&CAT, 312.)] {
            let (large, small) = (bold(14., WHITE), regular(11., MUTED));
            let texts = series.each_ref().map(|one| {
                let value = one.text(&total);
                let width = canvas.measure(&value, large);
                let all = 20. + width + 4. + canvas.measure(one.label, small);
                (value, width, all)
            });
            // From one margin to the other, like the title.
            let free = line.w - texts.iter().map(|text| text.2).sum::<f32>();
            let gap = free / (series.len() - 1) as f32;
            let mut x = line.x;
            for (one, (value, width, all)) in series.iter().zip(texts) {
                canvas.icon(one.icon, one.color, (x, y + 2.), 16.);
                let area = Area::new(x + 20., y, width, 20.);
                canvas.text_left(&value, area, large);
                let after = Area::new(area.x + width + 4., y + 1., all, 20.);
                canvas.text_left(one.label, after, small);
                x += all + gap;
            }
            draw_bars(&mut canvas, &days, series, across, (y + 30., y + 76.));
        }
        canvas.rect(Area::new(card.x + 16., 302., card.w - 32., 1.), RULE);

        let w = across.1 / days.len() as f32;
        for (i, day) in days.iter().enumerate() {
            let at = (across.0 + (i as f32 + 0.5) * w, 391.);
            canvas.text_centered(&weekday(&day.date), at, regular(11.5, MUTED));
        }
        let footer = "MeowDesk · free on GitHub";
        canvas.text_centered(footer, (middle, 414.), regular(11.5, MUTED));
        Some(canvas.pixels)
    }
}
