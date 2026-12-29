//! The Stats tab: today, or the last seven days.

use std::{cmp::Reverse, collections::BTreeMap};

use super::{
    canvas::{bold, regular, Area},
    cat_name,
    format::{compact, duration, truncate, weekday},
    theme::{
        Icon, BARS, BASE, DIVIDER, LAVENDER, LILAC, LILAC_HOVER, MINT, MUTED, PEACH, PINK, ROSE,
        RULE, SKY, TILE, WHITE,
    },
    HitTarget, UiPanel, LEFT, WIDTH,
};
use crate::domain::types::{DailyStats, EngineSnapshot, SmartFocusConsent};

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

    /// Counters of the last seven days, including today. `None` while some cannot be read.
    pub(super) fn week_total(&self, today: &DailyStats) -> Option<DailyStats> {
        let mut sum = DailyStats::new(today.date.clone());
        for day in self.past_days.as_ref()?.iter().chain([today]) {
            sum.add_counts(day);
        }
        Some(sum)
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

        let mut top = 98.;
        let many = active.len() > 1;
        if many {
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
            top = 126.;
        }

        let card = Area::new(LEFT, top, WIDTH, CARD_H);
        let y = top + CARD_H + 12.;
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
            self.render_stats_card(snap, Some(&snap.today), "Active today", card);
            self.render_section_title("App activity", "7 days", y);
            if snap.settings.smart_focus_consent == SmartFocusConsent::Granted {
                self.render_apps(&snap.today, y + 25., if many { 4 } else { 5 });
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
            .text(title, (x, card.y + 18.), bold(14.5, LAVENDER));
        let active = stats.map_or("–".to_string(), |s| duration(s.active_seconds));
        // Weekly totals can be long, so keep them clear of the stars.
        let fits = self.canvas.measure(&active, bold(33., WHITE)) <= 122.;
        let (size, y) = if fits { (33., 42.) } else { (28., 46.) };
        self.canvas
            .text(&active, (x, card.y + y), bold(size, WHITE));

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
    }

    fn render_counters(&mut self, stats: Option<&DailyStats>, row: Area) {
        let count = |read: &dyn Fn(&DailyStats) -> u64| {
            stats.map_or("–".to_string(), |s| compact(read(s)))
        };
        let of = |all: u64, cats: &BTreeMap<String, u64>| match &self.stats_cat {
            Some(id) => cats.get(id).copied().unwrap_or(0),
            None => all,
        };
        let counters = [
            (Icon::Keyboard, PINK, count(&|s| s.keys), "keys"),
            (Icon::Mouse, LILAC, count(&|s| s.clicks), "clicks"),
            (
                Icon::Heart,
                ROSE,
                count(&|s| of(s.pets, &s.cat_pets)),
                "pets",
            ),
            (
                Icon::Moon,
                MINT,
                count(&|s| of(s.naps, &s.cat_naps)),
                "naps",
            ),
            (
                Icon::Fish,
                PEACH,
                count(&|s| of(s.treats, &s.cat_treats)),
                "treats",
            ),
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
            .map(|day| (weekday(&day.date), day.keys))
            .collect();
        let most = days.iter().map(|day| day.1).max().unwrap_or(0).max(1);
        let tallest = BARS_BASE - top - 15.;
        let w = WIDTH / days.len() as f32;
        for (i, (label, keys)) in days.iter().enumerate() {
            let middle = LEFT + (i as f32 + 0.5) * w;
            let is_today = i + 1 == days.len();
            let h = (tallest * *keys as f32 / most as f32).max(3.);
            let color = match (keys, is_today) {
                (0, _) => RULE,
                (_, true) => PINK,
                (_, false) => LILAC,
            };
            let bar = Area::new(middle - 11., BARS_BASE - h, 22., h);
            self.canvas.round_rect(bar, 5., color);
            let above = (middle, bar.y - 14.);
            self.canvas
                .text_centered(&compact(*keys), above, regular(10.5, MUTED));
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
