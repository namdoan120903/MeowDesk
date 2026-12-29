//! The picture of the week. It has only counters, never app names.

use std::path::PathBuf;

use resvg::tiny_skia::Pixmap;

use super::{
    canvas::{bold, regular, Area, Canvas, Portrait},
    cat_name,
    format::{compact, duration, grouped},
    theme::{Icon, BASE, LAVENDER, LILAC, MINT, MUTED, ROSE, SKY, TILE, WHITE},
    UiPanel,
};
use crate::{
    domain::types::{DailyStats, EngineSnapshot},
    platform,
};

/// Side of the square picture in logical pixels. It is drawn at triple size: 1080 px.
const SIDE: f32 = 360.;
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
        let cat = self.shown_cat(snap);
        let name = cat_name(&cat);
        let portrait = Portrait {
            cat: &cat,
            outfit: &snap.settings.outfit(&cat),
            desk: snap.settings.desk_skin,
        };
        let picture = render_week_card(&self.week_to_share(&snap.today)?, name, portrait);
        let dir = platform::pictures_dir()?;
        let path = dir.join(format!("MeowDesk {name} {}.png", snap.today.date));
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, picture.encode_png().ok()?).ok()?;
        Some(path)
    }
}

pub(super) fn render_week_card(week: &DailyStats, name: &str, portrait: Portrait) -> Pixmap {
    let mut canvas = Canvas::new((SIDE, SIDE), SCALE);
    canvas.rect(Area::new(0., 0., SIDE, SIDE), BASE);
    let card = Area::new(16., 16., 328., 328.);
    canvas.round_rect(card, 22., TILE);
    canvas.top_gradient(Area { h: 184., ..card }, 22., SKY);
    // Shifted so the moon sits beside the cat, clear of the title.
    canvas.sky(Area::new(-99., 60., 328., 99.4));

    let middle = SIDE * 0.5;
    let title = format!("My week with {name}");
    canvas.text_centered(&title, (middle, 30.), bold(17., LAVENDER));
    // The same shape as the desktop window, so the whole desk fits.
    canvas.cat(portrait, Area::new(58., 59., 244., 138.5));
    canvas.text_centered(&grouped(week.keys), (middle, 206.), bold(42., WHITE));
    let caption = "keys typed together";
    canvas.text_centered(caption, (middle, 252.), regular(13.5, MUTED));

    let pets = week.cat_pets.get(portrait.cat).copied().unwrap_or(0);
    let active = duration(week.active_seconds / 60 * 60);
    let facts = [
        (
            Icon::Mouse,
            LILAC,
            format!("{} clicks", compact(week.clicks)),
        ),
        (Icon::Heart, ROSE, format!("{} pets", compact(pets))),
        (Icon::Clock, MINT, format!("{active} active")),
    ];
    let style = bold(12.5, LAVENDER);
    let widths = facts
        .each_ref()
        .map(|(_, _, text)| 18. + canvas.measure(text, style));
    let gap = (card.w - widths.iter().sum::<f32>()) / (facts.len() + 1) as f32;
    let mut x = card.x + gap;
    for ((icon, color, text), w) in facts.into_iter().zip(widths) {
        canvas.icon(icon, color, (x, 283.), 14.);
        canvas.text_left(&text, Area::new(x + 18., 280., w, 20.), style);
        x += w + gap;
    }
    let footer = "MeowDesk · free on GitHub";
    canvas.text_centered(footer, (middle, 316.), regular(11.5, MUTED));
    canvas.pixels
}
