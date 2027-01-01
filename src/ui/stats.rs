//! The Stats tab: today, or the last seven days.

use std::cmp::Reverse;

use super::{
    canvas::{bold, regular, Area},
    cat_name,
    format::{compact, duration, weekday},
    theme::{
        Icon, BARS, BASE, DIVIDER, LAVENDER, LILAC, LILAC_HOVER, MINT, MUTED, PEACH, PINK,
        PINK_INK, ROSE, RULE, TILE, TRACK, WHITE,
    },
    week::{draw_bars, Day, CAT, YOU},
    HitTarget, UiPanel, LEFT, WIDTH,
};
use crate::domain::types::{CatProgress, DailyStats, EngineSnapshot, SmartFocusConsent};

const CARD_H: f32 = 160.;
const SKY_H: f32 = 108.;
/// The part of the card where the cats can be dragged.
pub(super) const PAGES: Area = Area::new(LEFT, 94., WIDTH, SKY_H);
/// The name, the level, and its bar end before the things beside the cat.
const ROW_W: f32 = 112.;
/// Bottom of the bars in the week view.
const BARS_BASE: f32 = 382.;

impl UiPanel {
    pub fn set_past_days(&mut self, days: Option<Vec<DailyStats>>) {
        self.past_days = days;
        self.share_failed = false;
        self.dirty = true;
    }

    pub fn has_past_days(&self) -> bool {
        self.past_days.is_some()
    }

    /// Counters of the last seven days, including today. `None` while some cannot be read.
    pub(super) fn week_total(&self, today: &DailyStats) -> Option<DailyStats> {
        Some(self.of_chosen(&self.week_of_all(today)?))
    }

    /// The last seven days, including today, as the panel shows them.
    pub(super) fn week_days(&self, today: &DailyStats) -> Vec<Day> {
        let days = self.past_days.iter().flatten().chain([today]);
        days.map(|day| Day {
            date: day.date.clone(),
            stats: self.of_chosen(day),
            knows_work: self.stats_cat.is_none() || day.knows_cats(),
        })
        .collect()
    }

    fn week_of_all(&self, today: &DailyStats) -> Option<DailyStats> {
        let mut sum = DailyStats::new(today.date.clone());
        for day in self.past_days.as_ref()?.iter().chain([today]) {
            sum.add_counts(day);
        }
        Some(sum)
    }

    /// The numbers of the chosen cat, or of all of them.
    fn of_chosen(&self, stats: &DailyStats) -> DailyStats {
        match &self.stats_cat {
            Some(cat) => stats.of_cat(cat),
            None => stats.clone(),
        }
    }

    pub(super) fn render_stats(&mut self, snap: &EngineSnapshot) {
        let active = &snap.settings.active_cats;
        // The chosen cat may have left the desk.
        self.stats_cat.take_if(|id| !active.contains(id));

        let card = Area::new(LEFT, PAGES.y, WIDTH, CARD_H);
        let y = card.y + CARD_H + 12.;
        if self.show_week {
            let week = self.week_total(&snap.today);
            self.render_stats_card(snap, week.as_ref(), card);
            if week.is_some() {
                let cat = self.week_of_cat;
                let choices = [
                    ("You", !cat, HitTarget::WeekOfCat(false)),
                    ("Cat", cat, HitTarget::WeekOfCat(true)),
                ];
                self.switch(Area::new(LEFT, y - 2., 112., 26.), choices);
                self.render_share_button(y);
                self.render_week(&snap.today, y + 30.);
            } else {
                self.render_section_title("Last 7 days", y);
                let text = "Past days can't be read right now.";
                self.canvas.text(text, (17., y + 25.), regular(13., MUTED));
            }
        } else {
            let today = self.of_chosen(&snap.today);
            self.render_stats_card(snap, Some(&today), card);
            // It is what the user did, so it stays the same for every cat.
            self.render_section_title("App activity", y);
            if snap.settings.smart_focus_consent == SmartFocusConsent::Granted {
                self.render_apps(&snap.today, y + 25., 5);
            } else {
                self.render_tracking_offer(y + 25.);
            }
        }
    }

    /// `stats` is `None` when the numbers are not known.
    fn render_stats_card(&mut self, snap: &EngineSnapshot, stats: Option<&DailyStats>, card: Area) {
        self.canvas.round_rect(card, 15., TILE);
        let sky = Area { h: SKY_H, ..card };
        self.render_scene(snap, sky, 15.);

        let x = card.x + 18.;
        // It is on the card because all numbers follow it.
        let week = self.show_week;
        let choices = [
            ("Today", !week, HitTarget::ShowWeek(false)),
            ("7 days", week, HitTarget::ShowWeek(true)),
        ];
        self.switch(Area::new(card.x + 14., card.y + 8., 126., 26.), choices);
        let active = stats.map_or("–".to_string(), |s| duration(s.active_seconds));
        // Weekly totals can be long, so keep them clear of the stars.
        let fits = self.canvas.measure(&active, bold(33., WHITE)) <= 122.;
        let (size, y) = if fits { (33., 38.) } else { (28., 42.) };
        let style = bold(size, WHITE);
        self.canvas.text(&active, (x, card.y + y), style);
        // The row below says what the time is, or how far the chosen cat has come.
        if self.stats_cat.is_none() {
            self.canvas
                .text("working", (x, card.y + 78.), bold(14., LAVENDER));
        }
        let progress = self.stats_cat.as_ref();
        if let Some(progress) = progress.and_then(|id| snap.cat_progress.get(id)) {
            self.render_level(progress, (x, card.y + 79.));
        }

        let cats = Area::new(card.x + card.w - 166., card.y + 4., 164., 88.);
        self.render_pages(snap, cats);
        self.render_counters(
            stats,
            Area::new(card.x, card.y + SKY_H, card.w, CARD_H - SKY_H),
        );
    }

    /// The name, the level, and a bar. Under the pointer, the numbers behind the bar.
    fn render_level(&mut self, progress: &CatProgress, (x, y): (f32, f32)) {
        let style = bold(12.5, WHITE);
        // Larger than the bar, which is hard to hit.
        let row = Area::new(x, y - 1., ROW_W, 20.);
        if self.hit(row, HitTarget::Level) {
            let [done, size] = [progress.current_xp, progress.level_size()].map(compact);
            let text = format!("{done} / {size} to Lv {}", progress.level + 1);
            self.canvas.text(&text, (x, y + 0.5), bold(11.5, WHITE));
            return;
        }
        let name = cat_name(self.stats_cat.as_deref().unwrap_or_default());
        self.canvas.text(&name, (x, y), style);
        let after = x + self.canvas.measure(&name, style) + 6.;
        let style = bold(12.5, PINK);
        let level = format!("Lv {}", progress.level);
        self.canvas.text(&level, (after, y), style);
        let left = after + self.canvas.measure(&level, style) + 7.;
        let bar = Area::new(left, y + 6., x + ROW_W - left, 5.);
        self.canvas.round_rect(bar, 2.5, RULE);
        let done = progress.current_xp as f32 / progress.level_size() as f32;
        let w = (bar.w * done).max(5.);
        self.canvas.round_rect(Area { w, ..bar }, 2.5, PINK);
    }

    fn render_counters(&mut self, stats: Option<&DailyStats>, row: Area) {
        let count = |read: &dyn Fn(&DailyStats) -> u64| {
            stats.map_or("–".to_string(), |s| compact(read(s)))
        };
        let counters = [
            (Icon::Keyboard, PINK, count(&|s| s.keys), "keys"),
            (Icon::Mouse, LILAC, count(&|s| s.clicks), "clicks"),
            (Icon::Heart, ROSE, count(&|s| s.pets), "pets"),
            (Icon::Moon, MINT, count(&|s| s.naps), "naps"),
            (Icon::Fish, PEACH, count(&|s| s.treats), "treats"),
        ];
        let w = row.w / counters.len() as f32;
        for (i, (icon, color, value, label)) in counters.into_iter().enumerate() {
            let x = row.x + i as f32 * w;
            if i > 0 {
                let line = Area::new(x.round(), row.y + 12., 1., 28.);
                self.canvas.rect(line, DIVIDER);
            }
            // The fish is also the button that drops one.
            let mut label = label;
            if icon == Icon::Fish {
                let area = Area::new(x + 4., row.y + 3., w - 7., row.h - 7.);
                if self.hover == Some(HitTarget::FeedCat) {
                    label = "feed";
                }
                self.button(area, 11., [RULE, DIVIDER], HitTarget::FeedCat);
            }
            // Large numbers get smaller, so they stay clear of the lines.
            let fits = self.canvas.measure(&value, bold(16., WHITE)) <= w - 28.;
            let style = bold(if fits { 16. } else { 13.5 }, WHITE);
            let left = x + (w - 20. - self.canvas.measure(&value, style)) * 0.5;
            // Some icons leave more of their box empty. Drawn larger, all look equally big.
            let size = match icon {
                Icon::Heart | Icon::Moon => 21.,
                Icon::Fish => 19.,
                _ => 17.,
            };
            let inset = (17. - size) * 0.5;
            let at = (left + inset, row.y + 6. + inset);
            self.canvas.icon(icon, color, at, size);
            let text = Area::new(left + 20., row.y + 5.5, w, 18.);
            self.canvas.text_left(&value, text, style);
            let below = Area::new(x, row.y + 27., w, 18.);
            self.canvas.label(label, below, regular(13., MUTED));
        }
    }

    /// Two choices beside each other.
    fn switch(&mut self, track: Area, choices: [(&str, bool, HitTarget); 2]) {
        self.canvas.round_rect(track, 13., TRACK);
        let w = track.w * 0.5;
        for (i, (label, selected, target)) in choices.into_iter().enumerate() {
            let area = Area {
                x: track.x + i as f32 * w,
                w,
                ..track
            };
            let hovered = self.hit(area, target);
            if selected || hovered {
                let color = if selected { PINK } else { RULE };
                self.canvas.round_rect(area.inset(2.5), 10.5, color);
            }
            let ink = if selected { PINK_INK } else { MUTED };
            self.canvas.label(label, area, bold(12., ink));
        }
    }

    fn render_section_title(&mut self, title: &str, y: f32) {
        self.canvas.text(title, (17., y), bold(16.5, WHITE));
    }

    fn render_share_button(&mut self, y: f32) {
        let label = if self.share_failed {
            "Try again"
        } else {
            "Save picture"
        };
        let area = Area::new(241., y - 2., 104., 25.);
        self.button(area, 12.5, [LILAC, LILAC_HOVER], HitTarget::ShareWeek);
        self.canvas.label(label, area, bold(12.5, BASE));
    }

    fn render_tracking_offer(&mut self, y: f32) {
        let style = regular(13., MUTED);
        let lines = [
            "See how long you use each app. Only names and",
            "times are saved, and only on this device.",
        ];
        for (i, line) in lines.into_iter().enumerate() {
            self.canvas.text(line, (17., y + i as f32 * 18.), style);
        }
        let area = Area::new(17., y + 41., 152., 34.);
        let colors = [LILAC, LILAC_HOVER];
        self.button(area, 10., colors, HitTarget::EnableAppTracking);
        self.canvas
            .label("Enable app tracking", area, bold(13., BASE));
    }

    fn render_apps(&mut self, today: &DailyStats, top: f32, max_rows: usize) {
        let mut apps: Vec<_> = today
            .app_seconds
            .iter()
            .filter(|(_, &secs)| secs > 0)
            .collect();
        apps.sort_by_key(|&(_, &secs)| Reverse(secs));
        apps.truncate(max_rows);
        if apps.is_empty() {
            let text = "Your most used apps will appear here as you work.";
            self.canvas.text(text, (17., top), regular(13., MUTED));
        }
        let total = apps.iter().map(|&(_, &secs)| secs).sum::<u32>() as f32;
        for (i, (name, &secs)) in apps.into_iter().enumerate() {
            let y = top + i as f32 * 23.;
            let style = regular(14., WHITE);
            let name = self.canvas.shorten(name, 168., style);
            self.canvas.text(&name, (17., y), style);
            let bar = Area::new(194., y + 6., 88., 6.5);
            self.canvas.round_rect(bar, 3.25, RULE);
            let w = (bar.w * (secs as f32 / total).clamp(0.03, 1.)).max(6.);
            self.canvas
                .round_rect(Area { w, ..bar }, 3.25, BARS[i % BARS.len()]);
            let time = duration(secs);
            let style = regular(13., MUTED);
            let x = 345. - self.canvas.measure(&time, style);
            self.canvas.text(&time, (x, y + 0.5), style);
        }
    }

    /// What the user did each day, or what the cats got. The line above the bars has the
    /// numbers of the day under the pointer, or of today.
    fn render_week(&mut self, today: &DailyStats, top: f32) {
        let days = self.week_days(today);
        let series = if self.week_of_cat { &CAT } else { &YOU };
        let last = days.len() - 1;
        let shown = match self.hover {
            Some(HitTarget::WeekDay(day)) => day.min(last),
            _ => last,
        };
        let line = Area::new(17., top, 60., 18.);
        let name = weekday(&days[shown].date);
        self.canvas.text_left(&name, line, bold(13., WHITE));
        for (i, one) in series.iter().enumerate() {
            let x = 76. + i as f32 * 94.;
            self.canvas.icon(one.icon, one.color, (x, top + 1.), 16.);
            let area = Area { x: x + 21., ..line };
            let text = one.text_of_day(&days[shown]);
            self.canvas.text_left(&text, area, bold(13., WHITE));
        }

        let w = WIDTH / days.len() as f32;
        let bars_top = top + 27.;
        for (i, day) in days.iter().enumerate() {
            let column = Area::new(
                LEFT + i as f32 * w + 1.,
                bars_top - 5.,
                w - 2.,
                BARS_BASE + 21. - bars_top,
            );
            if self.hit(column, HitTarget::WeekDay(i)) {
                self.canvas.round_rect(column, 8., TILE);
            }
            let style = if i == shown {
                bold(11.5, WHITE)
            } else {
                regular(11.5, MUTED)
            };
            let below = (column.x + column.w * 0.5, BARS_BASE + 2.);
            self.canvas.text_centered(&weekday(&day.date), below, style);
        }
        let (across, down) = ((LEFT, WIDTH), (bars_top, BARS_BASE));
        draw_bars(&mut self.canvas, &days, series, across, down);
    }
}
