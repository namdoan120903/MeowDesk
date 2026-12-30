//! The last seven days as bars, for the panel and for the shared picture.

use super::{
    canvas::{Area, Canvas},
    format::{compact, rough_duration},
    theme::{Icon, Rgb, LILAC, MINT, PEACH, PINK, ROSE, RULE},
};
use crate::domain::types::DailyStats;

/// A day and the numbers of the chosen cat, or of all of them.
pub struct Day {
    pub date: String,
    pub stats: DailyStats,
    /// Version 0.3 did not count keys, clicks, and time for each cat.
    pub knows_work: bool,
}

/// One kind of number, in the color of its counter.
#[derive(Clone, Copy)]
pub struct Series {
    pub icon: Icon,
    pub color: Rgb,
    pub label: &'static str,
    read: fn(&DailyStats) -> u64,
}

impl Series {
    fn amount(&self, day: &Day) -> Option<u64> {
        let is_work = matches!(self.icon, Icon::Keyboard | Icon::Mouse | Icon::Clock);
        (day.knows_work || !is_work).then(|| (self.read)(&day.stats))
    }

    pub fn text(&self, stats: &DailyStats) -> String {
        let amount = (self.read)(stats);
        if self.icon == Icon::Clock {
            rough_duration(amount as u32)
        } else {
            compact(amount)
        }
    }

    pub fn text_of_day(&self, day: &Day) -> String {
        self.amount(day)
            .map_or("–".to_string(), |_| self.text(&day.stats))
    }
}

const fn series(
    icon: Icon,
    color: Rgb,
    label: &'static str,
    read: fn(&DailyStats) -> u64,
) -> Series {
    Series {
        icon,
        color,
        label,
        read,
    }
}

/// What the user did.
pub const YOU: [Series; 3] = [
    series(Icon::Keyboard, PINK, "keys", |day| day.keys),
    series(Icon::Mouse, LILAC, "clicks", |day| day.clicks),
    series(Icon::Clock, MINT, "working", |day| {
        day.active_seconds as u64
    }),
];

/// What the cats got.
pub const CAT: [Series; 3] = [
    series(Icon::Heart, ROSE, "pets", |day| day.pets),
    series(Icon::Moon, MINT, "naps", |day| day.naps),
    series(Icon::Fish, PEACH, "treats", |day| day.treats),
];

/// Three bars for each day. Keys, clicks, and hours cannot share a scale, so each color has
/// its own.
pub fn draw_bars(
    canvas: &mut Canvas,
    days: &[Day],
    series: &[Series; 3],
    (left, width): (f32, f32),
    (top, base): (f32, f32),
) {
    let w = width / days.len() as f32;
    let middle = |i: usize| left + (i as f32 + 0.5) * w;
    for (n, one) in series.iter().enumerate() {
        let amounts = days.iter().map(|day| one.amount(day));
        let most = amounts.clone().flatten().max().unwrap_or(0);
        for (i, amount) in amounts.enumerate() {
            let (h, color) = match amount {
                // Nothing is known, which is not the same as zero.
                None => continue,
                Some(0) => (3., RULE),
                Some(amount) => {
                    let share = amount as f32 / most as f32;
                    (((base - top) * share).max(5.), one.color)
                }
            };
            let bar = Area::new(middle(i) - 17. + n as f32 * 12., base - h, 10., h);
            canvas.round_rect(bar, 3_f32.min(h * 0.5), color);
        }
    }
}
