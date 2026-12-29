//! The Stats tab: today, or the last seven days.

use std::cmp::Reverse;

use super::{
    canvas::{bold, regular, Area},
    cat_name,
    format::{compact, duration, grouped, truncate, weekday},
    theme::{
        Icon, BARS, BASE, DIVIDER, LAVENDER, LILAC, LILAC_HOVER, MINT, MUTED, PEACH, PINK, ROSE,
        RULE, SKY, TILE, WHITE,
    },
    HitTarget, UiPanel, LEFT, WIDTH,
};
use crate::domain::types::{CatProgress, DailyStats, EngineSnapshot, SmartFocusConsent};

const CARD_H: f32 = 150.;
const SKY_H: f32 = 98.;
/// Bottom of the bars in the week view.
const BARS_BASE: f32 = 377.;

impl UiPanel {
    pub fn set_past_days(&mut self, days: Option<Vec<DailyStats>>) {
        self.past_days = days;
        self.share_failed = false;
        self.dirty = true;
    }

    pub fn has_past_days(&self) -> bool {
        self.past_days.is_some()
    }

    /// Whether some of the last days were counted before each cat had its own numbers.
    fn has_unknown_days(&self) -> bool {
        self.past_days.iter().flatten().any(|day| !day.knows_cats())
    }

    /// Counters of the last seven days, including today. `None` while some cannot be read.
    pub(super) fn week_total(&self, today: &DailyStats) -> Option<DailyStats> {
        Some(self.of_chosen(&self.week_of_all(today)?))
    }

    /// The same for the shared picture, which cannot explain that some days are not known for
    /// the chosen cat. It shows the numbers of all cats then.
    pub(super) fn week_to_share(&self, today: &DailyStats) -> Option<DailyStats> {
        if self.has_unknown_days() {
            self.week_of_all(today)
        } else {
            self.week_total(today)
        }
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

    /// The chosen cat, or the first one while the numbers of all cats are shown.
    pub(super) fn shown_cat(&self, snap: &EngineSnapshot) -> String {
        self.stats_cat
            .clone()
            .unwrap_or_else(|| snap.settings.active_cats[0].clone())
    }

    pub(super) fn render_stats(&mut self, snap: &EngineSnapshot) {
        let active = &snap.settings.active_cats;
        // The chosen cat may have left the desk.
        self.stats_cat.take_if(|id| !active.contains(id));

        let mut chips = vec![("All".to_string(), None)];
        chips.extend(
            active
                .iter()
                .map(|id| (truncate(cat_name(id), 9), Some(id.clone()))),
        );
        let chips = chips
            .into_iter()
            .map(|(name, id)| (name, self.stats_cat == id, HitTarget::StatsCat(id)))
            .collect();
        self.chips(Area::new(LEFT, 93., WIDTH, 27.), 10., 12.5, chips);

        let card = Area::new(LEFT, 126., WIDTH, CARD_H);
        let y = card.y + CARD_H + 12.;
        if self.show_week {
            let week = self.week_total(&snap.today);
            self.render_stats_card(snap, week.as_ref(), "Active in 7 days", card);
            self.render_section_title("Last 7 days", "Today", y);
            if week.is_some() {
                self.render_share_button(y);
                self.render_week(&snap.today, y + 28.);
            } else {
                let text = "Past days can't be read right now.";
                self.canvas.text(text, (17., y + 25.), regular(13., MUTED));
            }
        } else {
            let today = self.of_chosen(&snap.today);
            self.render_stats_card(snap, Some(&today), "Active today", card);
            // Apps are not counted for each cat.
            let title = match self.stats_cat {
                Some(_) => "App activity · all cats",
                None => "App activity",
            };
            self.render_section_title(title, "7 days", y);
            if snap.settings.smart_focus_consent == SmartFocusConsent::Granted {
                self.render_apps(&snap.today, y + 25., 4);
            } else {
                self.render_tracking_offer(y + 25.);
            }
        }
    }

    /// `stats` is `None` when the numbers are not known.
    fn render_stats_card(
        &mut self,
        snap: &EngineSnapshot,
        stats: Option<&DailyStats>,
        title: &str,
        card: Area,
    ) {
        self.canvas.round_rect(card, 15., TILE);
        let sky = Area { h: SKY_H, ..card };
        self.canvas.top_gradient(sky, 15., SKY);
        self.canvas.sky(sky);

        let x = card.x + 18.;
        self.canvas
            .text(title, (x, card.y + 10.), bold(14.5, LAVENDER));
        let active = stats.map_or("–".to_string(), |s| duration(s.active_seconds));
        // Weekly totals can be long, so keep them clear of the stars.
        let fits = self.canvas.measure(&active, bold(33., WHITE)) <= 122.;
        let (size, y) = if fits { (33., 34.) } else { (28., 38.) };
        self.canvas
            .text(&active, (x, card.y + y), bold(size, WHITE));
        // This row stays empty for all cats, so that nothing jumps when one is chosen.
        let progress = self.stats_cat.as_ref();
        let progress = progress.and_then(|id| snap.cat_progress.get(id));
        let mut show_progress = false;
        if let Some(progress) = progress {
            let level = format!("Lv {}", progress.level);
            let style = bold(12.5, PINK);
            self.canvas.text(&level, (x, card.y + 74.), style);
            let left = x + self.canvas.measure(&level, style) + 8.;
            let bar = Area::new(left, card.y + 80., x + 122. - left, 5.);
            self.canvas.round_rect(bar, 2.5, RULE);
            let done = progress.current_xp as f32 / progress.level_size() as f32;
            let w = (bar.w * done).max(5.);
            self.canvas.round_rect(Area { w, ..bar }, 2.5, PINK);
            // Larger than the bar, which is hard to hit.
            let row = Area::new(x, card.y + 73., 122., 20.);
            show_progress = self.hit(row, HitTarget::Level);
        }

        // A click on the cat drops a fish for it.
        let mut portrait = Area::new(card.x + card.w - 153., card.y + 9., 147., 82.);
        if self.hit(portrait, HitTarget::FeedCat) {
            portrait.y -= 2.;
        }
        let cat = self.shown_cat(snap);
        let outfit = snap.settings.outfit(&cat);
        self.draw_cat(snap, &cat, &outfit, portrait);
        self.render_counters(
            stats,
            Area::new(card.x, card.y + SKY_H, card.w, CARD_H - SKY_H),
        );
        if let Some(progress) = progress.filter(|_| show_progress) {
            self.render_level_tip(progress, (x - 6., card.y + 94.));
        }
    }

    /// A bubble with the exact progress. It lies over whatever is below the bar.
    fn render_level_tip(&mut self, progress: &CatProgress, (x, y): (f32, f32)) {
        let (done, size) = (progress.current_xp, progress.level_size());
        let next = progress.level + 1;
        let text = format!("{} / {} to Lv {next}", grouped(done), grouped(size));
        let style = bold(12.5, WHITE);
        let bubble = Area::new(x, y, self.canvas.measure(&text, style) + 20., 26.);
        self.canvas.round_rect(bubble, 9., BASE);
        self.canvas.outline(bubble, 9., 1.5, PINK);
        self.canvas.label(&text, bubble, style);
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

    /// A heading, and the button that switches between today and the week.
    fn render_section_title(&mut self, title: &str, other_view: &str, y: f32) {
        self.canvas.text(title, (17., y), bold(16.5, WHITE));
        let area = Area::new(279., y - 2., 66., 25.);
        self.button(area, 12.5, [TILE, RULE], HitTarget::ToggleWeek);
        self.canvas.label(other_view, area, bold(12.5, PINK));
    }

    fn render_share_button(&mut self, y: f32) {
        let label = if self.share_failed {
            "Try again"
        } else {
            "Save picture"
        };
        let area = Area::new(169., y - 2., 104., 25.);
        self.button(area, 12.5, [LILAC, LILAC_HOVER], HitTarget::ShareWeek);
        self.canvas.label(label, area, bold(12.5, BASE));
    }

    fn render_tracking_offer(&mut self, y: f32) {
        let style = regular(13., MUTED);
        let lines = [
            "See time spent in each app. Only app names and durations",
            "are saved on this device.",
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

    /// Keys per day as bars.
    fn render_week(&mut self, today: &DailyStats, top: f32) {
        let days: Vec<_> = self
            .past_days
            .iter()
            .flatten()
            .chain([today])
            .map(|day| {
                let known = self.stats_cat.is_none() || day.knows_cats();
                (weekday(&day.date), known.then(|| self.of_chosen(day).keys))
            })
            .collect();
        let most = days
            .iter()
            .filter_map(|day| day.1)
            .max()
            .unwrap_or(0)
            .max(1);
        let tallest = BARS_BASE - top - 15.;
        let w = WIDTH / days.len() as f32;
        for (i, (label, keys)) in days.iter().enumerate() {
            let middle = LEFT + (i as f32 + 0.5) * w;
            let is_today = i + 1 == days.len();
            let count = keys.map_or("–".to_string(), compact);
            let keys = keys.unwrap_or(0);
            let h = (tallest * keys as f32 / most as f32).max(3.);
            let color = match (keys, is_today) {
                (0, _) => RULE,
                (_, true) => PINK,
                (_, false) => LILAC,
            };
            let bar = Area::new(middle - 11., BARS_BASE - h, 22., h);
            self.canvas.round_rect(bar, 5., color);
            let above = (middle, bar.y - 14.);
            self.canvas
                .text_centered(&count, above, regular(10.5, MUTED));
            let style = if is_today {
                bold(11.5, WHITE)
            } else {
                regular(11.5, MUTED)
            };
            self.canvas
                .text_centered(label, (middle, BARS_BASE + 4.), style);
        }
    }
}
