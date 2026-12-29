use std::path::PathBuf;

use super::*;
use crate::domain::{catalog::cats, engine::CompanionEngine, types::ProfileState};

fn ids() -> impl Iterator<Item = String> {
    cats().iter().map(|cat| cat.id.clone())
}

fn snapshot(active: usize) -> EngineSnapshot {
    let mut profile = ProfileState::default();
    profile.settings.active_cats = ids().take(active).collect();
    let mut today = DailyStats::new("2026-12-29");
    today.keys = 5;
    today.cat_pets.insert("bongo_classic".into(), 2);
    today.cat_keys.insert("popcat".into(), 3);
    CompanionEngine::new(profile, today).snapshot()
}

fn panel() -> UiPanel {
    let mut ui = UiPanel::new(1.);
    let days = (23..29).map(|d| {
        let mut day = DailyStats::new(format!("2026-12-{d}"));
        day.keys = 100;
        day.cat_pets.insert("bongo_classic".into(), 1);
        day
    });
    ui.set_past_days(Some(days.collect()));
    ui
}

/// Clicks the middle of a target, which must be visible.
fn click(ui: &mut UiPanel, target: &HitTarget, snap: &EngineSnapshot) -> PanelAction {
    ui.render(snap);
    let (area, _) = *ui
        .hits
        .iter()
        .find(|(_, t)| t == target)
        .unwrap_or_else(|| panic!("{target:?} is not on the screen"));
    ui.on_click(area.x + area.w * 0.5, area.y + area.h * 0.5, snap)
}

fn settings(action: PanelAction) -> UserSettings {
    match action {
        PanelAction::UpdateSettings(settings) => settings,
        other => panic!("expected new settings, got {other:?}"),
    }
}

fn open(tab: Tab, snap: &EngineSnapshot) -> UiPanel {
    let mut ui = panel();
    assert_eq!(
        click(&mut ui, &HitTarget::Tab(tab), snap),
        PanelAction::None
    );
    assert_eq!(ui.tab, tab);
    ui.render(snap);
    ui
}

#[test]
fn every_tab_can_be_closed_and_stays_inside_the_panel() {
    let snap = snapshot(4);
    for tab in [Tab::Stats, Tab::Cats, Tab::Gear, Tab::Sound, Tab::Settings] {
        let mut ui = open(tab, &snap);
        for (area, target) in &ui.hits {
            let fits = area.x >= 0. && area.x + area.w <= PANEL_LOGICAL_W;
            assert!(fits && area.y + area.h <= PANEL_LOGICAL_H, "{target:?}");
        }
        assert_eq!(click(&mut ui, &HitTarget::Close, &snap), PanelAction::Close);
    }
}

#[test]
fn buttons_do_not_overlap() {
    let snap = snapshot(4);
    for tab in [Tab::Stats, Tab::Cats, Tab::Gear, Tab::Sound, Tab::Settings] {
        let mut ui = open(tab, &snap);
        ui.gear_slot = GearSlot::Prop;
        ui.show_week = true;
        ui.render(&snap);
        for (i, (a, first)) in ui.hits.iter().enumerate() {
            for (b, second) in &ui.hits[i + 1..] {
                assert_eq!(a.intersect(*b), None, "{first:?} and {second:?}");
            }
        }
    }
}

#[test]
fn stats_can_show_one_cat() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    let cat = Some("popcat".to_string());
    ui.stats_cat = Some("not on the desk".into());
    click(&mut ui, &HitTarget::StatsCat(cat.clone()), &snap);
    assert_eq!(ui.stats_cat, cat);
    assert_eq!(ui.week_total(&snap.today).unwrap().keys, 3);
    assert_eq!(
        click(&mut ui, &HitTarget::FeedCat, &snap),
        PanelAction::FeedCat(cat)
    );
}

#[test]
fn the_level_shows_its_progress_under_the_pointer() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    let level = |ui: &UiPanel| {
        ui.hits
            .iter()
            .find(|(_, t)| *t == HitTarget::Level)
            .cloned()
    };
    assert_eq!(level(&ui), None, "all cats together have no level");
    ui.stats_cat = Some("popcat".into());
    ui.render(&snap);
    let (area, _) = level(&ui).unwrap();
    let before = ui.pixels().clone();
    assert!(ui.on_pointer_move(area.x + 60., area.y + 10.));
    ui.render(&snap);
    assert_ne!(*ui.pixels(), before);
    assert!(ui.on_pointer_leave());
    ui.render(&snap);
    assert_eq!(*ui.pixels(), before);
}

#[test]
fn week_view_adds_past_days_to_today_and_can_be_shared() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Stats, &snap);
    let week = ui.week_total(&snap.today).unwrap();
    assert_eq!((week.keys, week.cat_pets["bongo_classic"]), (605, 8));

    click(&mut ui, &HitTarget::ToggleWeek, &snap);
    assert_eq!(
        click(&mut ui, &HitTarget::ShareWeek, &snap),
        PanelAction::ShareWeek
    );
}

#[test]
fn days_from_before_each_cat_was_counted_are_not_shared_as_zero() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    ui.stats_cat = Some("popcat".into());
    let keys = |week: Option<DailyStats>| week.unwrap().keys;
    assert_eq!(keys(ui.week_total(&snap.today)), 3);
    assert_eq!(keys(ui.week_to_share(&snap.today)), 605);

    let mut day = DailyStats::new("2026-12-28");
    day.keys = 100;
    day.cat_keys.insert("popcat".into(), 40);
    ui.set_past_days(Some(vec![day]));
    assert_eq!(keys(ui.week_to_share(&snap.today)), 43);
}

#[test]
fn unreadable_days_are_not_shown_as_empty_ones() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Stats, &snap);
    ui.set_past_days(None);
    ui.show_week = true;
    ui.render(&snap);
    assert_eq!(ui.week_total(&snap.today), None);
    assert!(!ui.hits.iter().any(|(_, t)| *t == HitTarget::ShareWeek));
}

#[test]
fn the_last_cat_stays_and_a_full_desk_swaps_its_last_cat() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Cats, &snap);
    let first = HitTarget::CatCard(cats()[0].id.clone());
    assert_eq!(click(&mut ui, &first, &snap), PanelAction::None);

    let snap = snapshot(4);
    let fifth = cats()[4].id.clone();
    let next = settings(click(&mut ui, &HitTarget::CatCard(fifth.clone()), &snap));
    assert_eq!(next.active_cats[..3], snap.settings.active_cats[..3]);
    assert_eq!(next.active_cats[3], fifth);
}

#[test]
fn size_is_chosen_with_the_cats_and_the_theme_with_the_desk() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Cats, &snap);
    let next = settings(click(&mut ui, &HitTarget::Scale(1.5), &snap));
    assert_eq!(next.scale, 1.5);

    let mut ui = open(Tab::Gear, &snap);
    click(&mut ui, &HitTarget::GearSlot(GearSlot::Prop), &snap);
    let pink = Some(DeskTheme::Pink);
    let next = settings(click(&mut ui, &HitTarget::DeskSkin(pink), &snap));
    assert_eq!(next.desk_skin, pink);
}

#[test]
fn undo_restores_the_outfit_from_before_the_first_random_one() {
    let mut snap = snapshot(2);
    let cat = snap.settings.active_cats[0].clone();
    let worn = CatOutfit {
        hat: Some("sprout".into()),
        ..Default::default()
    };
    snap.settings.cat_outfits.insert(cat.clone(), worn.clone());
    let mut ui = open(Tab::Gear, &snap);
    for _ in 0..3 {
        snap.settings = settings(click(&mut ui, &HitTarget::GearRandom, &snap));
    }
    snap.settings = settings(click(&mut ui, &HitTarget::GearUndo, &snap));
    assert_eq!(snap.settings.cat_outfits[&cat], worn);
}

#[test]
fn every_switch_is_visible_and_changes_only_itself() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Settings, &snap);
    assert_eq!(ui.max_scroll, 0.);
    for switch in Switch::ALL {
        let next = settings(click(&mut ui, &HitTarget::Switch(switch), &snap));
        for other in Switch::ALL {
            let changed = other.is_on(&next) != other.is_on(&snap.settings);
            assert_eq!(changed, other == switch, "{switch:?} and {other:?}");
        }
    }
}

#[test]
fn each_sound_choice_changes_only_itself() {
    let mut snap = snapshot(1);
    let mut ui = open(Tab::Sound, &snap);
    let heard = |s: &UserSettings| (s.hears_cats(), s.heard_typing(), s.volume);
    assert_eq!(
        heard(&snap.settings),
        (true, TypingSound::Off, Volume::Normal)
    );
    for sound in TypingSound::ALL {
        let next = settings(click(&mut ui, &HitTarget::TypingSound(sound), &snap));
        assert_eq!(heard(&next), (true, sound, Volume::Normal));
    }
    let next = settings(click(&mut ui, &HitTarget::Volume(Volume::Quiet), &snap));
    assert_eq!(heard(&next), (true, TypingSound::Off, Volume::Quiet));

    // Muted from the tray: choosing a typing sound must not bring the meows back.
    snap.settings.toggle_sound();
    let creamy = HitTarget::TypingSound(TypingSound::Creamy);
    snap.settings = settings(click(&mut ui, &creamy, &snap));
    assert_eq!(
        heard(&snap.settings),
        (false, TypingSound::Creamy, Volume::Normal)
    );
    snap.settings = settings(click(&mut ui, &HitTarget::CatSounds, &snap));
    assert_eq!(
        heard(&snap.settings),
        (true, TypingSound::Creamy, Volume::Normal)
    );
}

#[test]
fn only_names_that_do_not_fit_are_shortened() {
    let ui = panel();
    let style = bold(14., WHITE);
    assert_eq!(ui.canvas.shorten("Cốc Cốc", 168., style), "Cốc Cốc");
    let short = ui.canvas.shorten(&"Ứng dụng ".repeat(9), 168., style);
    assert!(short.starts_with("Ứng dụng") && short.ends_with('…'));
    assert!(ui.canvas.measure(&short, style) <= 168.);
}

/// Writes pictures of the panel: MEODESK_SHOTS=folder cargo test --lib -- --ignored shots
#[test]
#[ignore = "only for looking at the result"]
fn shots() {
    let dir = PathBuf::from(std::env::var("MEODESK_SHOTS").expect("MEODESK_SHOTS is a folder"));
    let mut ui = UiPanel::new(2.);
    let keys = [8200, 11400, 6100, 0, 2300, 12800];
    let days = keys.into_iter().zip(23..).map(|(keys, date)| {
        let mut day = DailyStats::new(format!("2026-12-{date}"));
        day.keys = keys;
        day.clicks = keys / 5;
        day.active_seconds = keys as u32 * 2;
        day.cat_pets.insert("bongo_classic".into(), 4);
        day
    });
    ui.set_past_days(Some(days.collect()));
    for active in [1, 4] {
        let mut snap = snapshot(active);
        snap.today.keys = 7421;
        snap.today.clicks = 1210;
        snap.today.active_seconds = 14000;
        for (cat, xp) in snap
            .cat_progress
            .values_mut()
            .zip([84_814, 230, 0, 9_000_000])
        {
            cat.gain(xp);
        }
        let mine = &mut snap.today;
        mine.cat_keys.insert("bongo_classic".into(), 5210);
        mine.cat_clicks.insert("bongo_classic".into(), 802);
        mine.cat_seconds.insert("bongo_classic".into(), 9300);
        snap.settings.smart_focus_consent = SmartFocusConsent::Granted;
        for (name, secs) in [
            ("Microsoft Edge", 7_380),
            ("IntelliJ IDEA", 2_440),
            ("Command Prompt", 1_100),
            ("League of Legends (TM) Client", 640),
            ("Zalo", 95),
        ] {
            snap.today.app_seconds.insert(name.into(), secs);
        }
        for (name, tab, week, slot) in [
            ("today", Tab::Stats, false, GearSlot::Hat),
            ("week", Tab::Stats, true, GearSlot::Hat),
            ("cats", Tab::Cats, false, GearSlot::Hat),
            ("hats", Tab::Gear, false, GearSlot::Hat),
            ("desk", Tab::Gear, false, GearSlot::Prop),
            ("sound", Tab::Sound, false, GearSlot::Hat),
            ("settings", Tab::Settings, false, GearSlot::Hat),
        ] {
            (ui.tab, ui.show_week, ui.gear_slot) = (tab, week, slot);
            ui.render(&snap);
            let file = dir.join(format!("{name}-{active}.png"));
            ui.pixels().save_png(file).unwrap();
        }
        for week in [false, true] {
            (ui.tab, ui.show_week) = (Tab::Stats, week);
            ui.stats_cat = Some("bongo_classic".into());
            ui.hover = week.then_some(HitTarget::Level);
            ui.render(&snap);
            let file = dir.join(format!("one-cat-{week}-{active}.png"));
            ui.pixels().save_png(file).unwrap();
        }
        (ui.stats_cat, ui.hover) = (None, None);
        let week = ui.week_total(&snap.today).unwrap();
        for cat in [&cats()[0], cats().last().unwrap()] {
            let portrait = Portrait {
                cat: &cat.id,
                outfit: &snap.settings.outfit(&cat.id),
                desk: None,
            };
            share::render_week_card(&week, &cat.name, portrait)
                .save_png(dir.join(format!("card-{}.png", cat.id)))
                .unwrap();
        }
    }
}
