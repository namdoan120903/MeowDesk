use std::path::PathBuf;

use super::*;
use crate::domain::{catalog::cats, engine::CompanionEngine, types::ProfileState};

fn ids() -> impl Iterator<Item = String> {
    cats()
        .iter()
        .map(|cat| cat.id.clone())
        .collect::<Vec<_>>()
        .into_iter()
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
fn nothing_is_drawn_in_the_right_margin() {
    let mut snap = snapshot(4);
    for consent in [SmartFocusConsent::Unset, SmartFocusConsent::Granted] {
        snap.settings.smart_focus_consent = consent;
        for tab in [Tab::Stats, Tab::Cats, Tab::Gear, Tab::Sound, Tab::Settings] {
            let ui = open(tab, &snap);
            let pixels = ui.pixels();
            let empty = pixels.pixel(358, 200);
            // The mark of a list that scrolls stands there.
            let from = if ui.max_scroll > 0. { 357 } else { 351 };
            for (x, y) in (from..359).flat_map(|x| (92..390).map(move |y| (x, y))) {
                assert_eq!(pixels.pixel(x, y), empty, "{tab:?} at {x}, {y}");
            }
        }
    }
}

#[test]
fn buttons_do_not_overlap() {
    let snap = snapshot(4);
    for tab in [Tab::Stats, Tab::Cats, Tab::Gear, Tab::Sound, Tab::Settings] {
        let mut ui = open(tab, &snap);
        ui.gear_slot = Some(GearSlot::Prop);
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

    click(&mut ui, &HitTarget::ShowWeek(true), &snap);
    assert_eq!(
        click(&mut ui, &HitTarget::ShareWeek, &snap),
        PanelAction::ShareWeek
    );
}

#[test]
fn days_from_before_each_cat_was_counted_are_unknown_not_zero() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    let known = |ui: &UiPanel| {
        let days = ui.week_days(&snap.today);
        days.iter().filter(|day| day.knows_work).count()
    };
    assert_eq!(known(&ui), 7);
    ui.stats_cat = Some("popcat".into());
    assert_eq!(known(&ui), 1);

    // Pets were always counted for each cat.
    ui.stats_cat = Some("bongo_classic".into());
    let day = &ui.week_days(&snap.today)[0];
    assert_eq!(week::YOU[0].text_of_day(day), "–");
    assert_eq!(week::CAT[0].text_of_day(day), "1");
    ui.stats_cat = Some("popcat".into());

    let mut day = DailyStats::new("2026-12-28");
    day.keys = 100;
    day.cat_keys.insert("popcat".into(), 40);
    ui.set_past_days(Some(vec![day]));
    assert_eq!(known(&ui), 2);
    assert_eq!(ui.week_total(&snap.today).unwrap().keys, 43);
}

#[test]
fn the_shared_picture_follows_the_chosen_cat() {
    let snap = snapshot(4);
    let mut ui = open(Tab::Stats, &snap);
    let all = ui.draw_week_image(&snap).unwrap();
    assert_eq!((all.width(), all.height()), (1080, 1350));
    ui.stats_cat = Some("popcat".into());
    assert_ne!(ui.draw_week_image(&snap).unwrap(), all);
    ui.set_past_days(None);
    assert!(ui.draw_week_image(&snap).is_none());
}

#[test]
fn the_week_shows_all_counts_of_the_day_under_the_pointer() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Stats, &snap);
    click(&mut ui, &HitTarget::ShowWeek(true), &snap);
    ui.render(&snap);
    let you = ui.pixels().clone();
    let day = HitTarget::WeekDay(0);
    let (area, _) = ui.hits.iter().find(|(_, t)| *t == day).unwrap();
    let (x, y) = (area.x + area.w * 0.5, area.y + area.h * 0.5);
    assert!(ui.on_pointer_move(x, y));
    ui.render(&snap);
    assert_ne!(*ui.pixels(), you);
    ui.on_pointer_leave();
    click(&mut ui, &HitTarget::WeekOfCat(true), &snap);
    ui.render(&snap);
    assert_ne!(*ui.pixels(), you);
    click(&mut ui, &HitTarget::WeekOfCat(false), &snap);
    ui.on_pointer_leave();
    ui.render(&snap);
    assert_eq!(*ui.pixels(), you);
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
fn the_last_cat_stays_and_a_full_desk_takes_no_more() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Cats, &snap);
    let card = |i: usize| HitTarget::CatCard(cats()[i].id.clone());
    assert_eq!(click(&mut ui, &card(0), &snap), PanelAction::None);
    assert!(!ui.desk_is_full);

    let snap = snapshot(4);
    assert_eq!(click(&mut ui, &card(4), &snap), PanelAction::None);
    assert!(ui.desk_is_full, "the panel says why");
    let next = settings(click(&mut ui, &card(1), &snap));
    assert!(!ui.desk_is_full);
    assert_eq!(next.active_cats.len(), 3);
}

#[test]
fn size_is_chosen_with_the_cats_and_the_theme_with_the_gear() {
    let snap = snapshot(1);
    let mut ui = open(Tab::Cats, &snap);
    let next = settings(click(&mut ui, &HitTarget::Scale(1.5), &snap));
    assert_eq!(next.scale, 1.5);

    let mut ui = open(Tab::Gear, &snap);
    click(&mut ui, &HitTarget::GearSlot(None), &snap);
    let pink = Some(DeskTheme::Pink);
    let next = settings(click(&mut ui, &HitTarget::DeskSkin(pink), &snap));
    assert_eq!(next.desk_skin, pink);
}

#[test]
fn small_steps_scroll_too_and_the_card_under_the_pointer_lights_up() {
    let snap = snapshot(4);
    let mut ui = open(Tab::Gear, &snap);
    ui.on_pointer_move(60., 260.);
    let first = ui.hover.clone();
    assert!(matches!(first, Some(HitTarget::GearItem(..))));
    // A touchpad sends steps much smaller than a pixel.
    for _ in 0..300 {
        ui.on_scroll(-0.31);
        ui.glide(0.004);
        ui.render(&snap);
    }
    assert!(ui.scroll > 80., "{}", ui.scroll);
    assert_ne!(ui.hover, first);
    assert_eq!(ui.hover, ui.target_at(60., 260.));

    ui.on_scroll(-9_999.);
    assert!((0..60).any(|_| !ui.glide(1. / 60.)), "it comes to rest");
    assert_eq!(ui.scroll, ui.max_scroll);
    // Without animations it goes there at once.
    ui.on_scroll(9_999.);
    assert!(ui.glide(f32::INFINITY) && !ui.glide(f32::INFINITY));
    assert_eq!(ui.scroll, 0.);
}

#[test]
fn a_scrolled_list_never_draws_outside_its_place() {
    let snap = snapshot(4);
    for (tab, top, bottom) in [(Tab::Gear, 180, 400), (Tab::Cats, 96, 362)] {
        let mut ui = open(tab, &snap);
        let outside = |ui: &UiPanel| {
            let row = PANEL_LOGICAL_W as usize * 4;
            let data = ui.pixels().data();
            [&data[..top * row], &data[bottom * row..]].concat()
        };
        let before = outside(&ui);
        for scroll in 0..=ui.max_scroll as usize {
            (ui.scroll, ui.scroll_to) = (scroll as f32, scroll as f32);
            ui.render(&snap);
            assert!(outside(&ui) == before, "{tab:?} scrolled by {scroll}");
        }
    }
}

#[test]
fn dragging_the_card_sideways_turns_to_the_next_cat() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    let cat = |i: usize| Some(snap.settings.active_cats[i].clone());
    let drag = |ui: &mut UiPanel, by: f32| {
        ui.on_press(250., 140.);
        for step in 1..=10 {
            ui.on_pointer_move(250. + by * step as f32 / 10., 140.);
            ui.glide(0.016);
            ui.render(&snap);
        }
        let action = ui.on_click(250. + by, 140., &snap);
        assert_eq!(action, PanelAction::None);
        assert!((0..60).any(|_| !ui.glide(1. / 60.)), "it comes to rest");
        ui.render(&snap);
    };
    drag(&mut ui, -60.);
    assert_eq!(ui.stats_cat, cat(0));
    drag(&mut ui, -60.);
    assert_eq!(ui.stats_cat, cat(1));
    drag(&mut ui, -90.);
    assert_eq!(ui.stats_cat, cat(1), "there is nothing after the last");
    drag(&mut ui, 10.);
    assert_eq!(ui.stats_cat, cat(1), "too short");
    drag(&mut ui, 60.);
    assert_eq!(ui.stats_cat, cat(0));

    // A drag that leaves the panel ends there. Letting go after coming back clicks nothing.
    ui.on_press(250., 140.);
    ui.on_pointer_move(256., 140.);
    ui.on_pointer_move(340., 140.);
    assert!(ui.on_pointer_leave());
    assert_eq!(ui.stats_cat, None);
    ui.render(&snap);
    let hit = |ui: &UiPanel, target| {
        let (area, _) = *ui.hits.iter().find(|(_, t)| *t == target).unwrap();
        (area.x + 5., area.y + 5.)
    };
    let (x, y) = hit(&ui, HitTarget::Close);
    ui.on_pointer_move(x, y);
    assert_eq!(ui.on_click(x, y, &snap), PanelAction::None);
    ui.on_press(x, y);
    assert_eq!(ui.on_click(x, y, &snap), PanelAction::Close);
    assert!((0..60).any(|_| !ui.glide(1. / 60.)));

    // Quick flicks turn one page each, and the cats never jump.
    for _ in 0..2 {
        ui.on_press(250., 140.);
        let before = ui.pages.at();
        ui.on_pointer_move(244., 140.);
        assert_eq!(ui.pages.at(), before);
        ui.on_pointer_move(190., 140.);
        assert!(ui.glide(0.016) && !ui.glide(0.016), "one picture a frame");
        ui.on_click(190., 140., &snap);
        ui.glide(0.016);
    }
    assert_eq!(ui.stats_cat, cat(1));
    for _ in 0..2 {
        drag(&mut ui, 60.);
    }
    assert_eq!(ui.stats_cat, None);

    // A press without a movement is a click on what is below.
    let week = HitTarget::ShowWeek(true);
    ui.render(&snap);
    let (area, _) = *ui.hits.iter().find(|(_, t)| *t == week).unwrap();
    let (x, y) = (area.x + 20., area.y + 10.);
    ui.on_press(x, y);
    ui.on_pointer_move(x + 2., y);
    ui.on_click(x + 2., y, &snap);
    assert!(ui.show_week);
}

#[test]
fn a_click_beside_the_cat_turns_the_page() {
    let snap = snapshot(2);
    let mut ui = open(Tab::Stats, &snap);
    let cat = |i: usize| Some(snap.settings.active_cats[i].clone());
    let (next, back) = (HitTarget::TurnPage(true), HitTarget::TurnPage(false));
    let shown = |ui: &UiPanel, target| ui.hits.iter().any(|(_, t)| t == target);
    assert!(!shown(&ui, &back), "nothing is before the first page");
    for i in 0..2 {
        click(&mut ui, &next, &snap);
        assert_eq!(ui.stats_cat, cat(i));
    }
    ui.render(&snap);
    assert!(!shown(&ui, &next), "nothing is after the last page");
    click(&mut ui, &back, &snap);
    assert_eq!(ui.stats_cat, cat(0));
}

#[test]
fn each_cat_has_its_own_place() {
    let mut places: Vec<_> = ids().map(|id| scenes::scene(Some(&id))).collect();
    places.push(scenes::scene(None));
    let count = places.len();
    places.sort_unstable();
    places.dedup();
    assert_eq!(places.len(), count);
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
    let action = click(&mut ui, &HitTarget::OpenModsFolder, &snap);
    assert_eq!(action, PanelAction::OpenModsFolder);
    let action = click(&mut ui, &HitTarget::ReloadMods, &snap);
    assert_eq!(action, PanelAction::ReloadMods);
    let action = click(&mut ui, &HitTarget::ShowUpdates, &snap);
    assert_eq!(action, PanelAction::ShowUpdates);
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
fn the_chosen_sound_can_be_heard_again() {
    let mut snap = snapshot(1);
    let mut ui = open(Tab::Sound, &snap);
    let creamy = HitTarget::TypingSound(TypingSound::Creamy);
    snap.settings = settings(click(&mut ui, &creamy, &snap));
    let normal = HitTarget::Volume(Volume::Normal);
    for target in [&creamy, &normal] {
        assert_eq!(click(&mut ui, target, &snap), PanelAction::HearSounds);
    }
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
    for (i, id) in ids().enumerate() {
        let mut snap = snapshot(1);
        snap.settings.active_cats = vec![id.clone()];
        snap.today.active_seconds = 14_000;
        ui.stats_cat = Some(id);
        ui.render(&snap);
        ui.glide(f32::INFINITY);
        ui.render(&snap);
        let picture = ui.draw_week_image(&snap).unwrap();
        picture.save_png(dir.join(format!("post-{i}.png"))).unwrap();
        ui.hover = (i == 4).then_some(HitTarget::TurnPage(false));
        ui.render(&snap);
        ui.hover = None;
        let file = dir.join(format!("scene-{i}.png"));
        ui.pixels().save_png(file).unwrap();
    }
    ui.stats_cat = None;
    ui.glide(f32::INFINITY);
    // As it looks after the first start, and at the end of each list.
    let snap = snapshot(1);
    for (name, tab, slot, scroll) in [
        ("first-start", Tab::Stats, GearSlot::Hat, 0.),
        ("cats-end", Tab::Cats, GearSlot::Hat, 9_999.),
        ("hats-end", Tab::Gear, GearSlot::Hat, 9_999.),
        ("glasses", Tab::Gear, GearSlot::Glasses, 0.),
        ("collars", Tab::Gear, GearSlot::Collar, 0.),
    ] {
        (ui.tab, ui.gear_slot) = (tab, Some(slot));
        (ui.scroll, ui.scroll_to) = (scroll, scroll);
        ui.render(&snap);
        ui.pixels()
            .save_png(dir.join(format!("{name}.png")))
            .unwrap();
    }
    (ui.scroll, ui.scroll_to) = (0., 0.);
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
            (ui.tab, ui.show_week, ui.gear_slot) = (tab, week, Some(slot));
            ui.render(&snap);
            let file = dir.join(format!("{name}-{active}.png"));
            ui.pixels().save_png(file).unwrap();
        }
        (ui.tab, ui.gear_slot) = (Tab::Gear, None);
        ui.render(&snap);
        let file = dir.join(format!("theme-{active}.png"));
        ui.pixels().save_png(file).unwrap();
        ui.gear_slot = Some(GearSlot::Hat);
        for week in [false, true] {
            (ui.tab, ui.show_week) = (Tab::Stats, week);
            ui.stats_cat = Some("bongo_classic".into());
            ui.hover = week.then_some(HitTarget::Level);
            ui.glide(f32::INFINITY);
            ui.render(&snap);
            let file = dir.join(format!("one-cat-{week}-{active}.png"));
            ui.pixels().save_png(file).unwrap();
        }
        ui.on_press(250., 140.);
        ui.on_pointer_move(190., 140.);
        ui.render(&snap);
        ui.pixels().save_png(dir.join("dragged.png")).unwrap();
        ui.on_pointer_leave();
        (ui.stats_cat, ui.hover) = (None, None);
        ui.glide(f32::INFINITY);
        ui.week_of_cat = true;
        ui.hover = Some(HitTarget::WeekDay(5));
        ui.dirty = true;
        let days = ui.past_days.clone();
        for (day, n) in ui.past_days.iter_mut().flatten().zip([4, 9, 0, 0, 6, 12]) {
            (day.pets, day.naps, day.treats) = (n, n / 3, n.min(5));
        }
        ui.render(&snap);
        ui.pixels().save_png(dir.join("week-cat.png")).unwrap();
        for cats in 1..=active {
            let mut snap = snap.clone();
            snap.settings.active_cats.truncate(cats);
            let picture = ui.draw_week_image(&snap).unwrap();
            let file = dir.join(format!("card-{cats}.png"));
            picture.save_png(file).unwrap();
        }
        ui.stats_cat = Some("bongo_classic".into());
        let picture = ui.draw_week_image(&snap).unwrap();
        picture.save_png(dir.join("card-one.png")).unwrap();
        ui.stats_cat = None;
        ui.past_days = days;
        ui.week_of_cat = false;
        ui.hover = Some(HitTarget::FeedCat);
        ui.dirty = true;
        ui.render(&snap);
        ui.pixels().save_png(dir.join("feed.png")).unwrap();
        ui.hover = None;
        if active == 4 {
            let mut snap = snap.clone();
            let hats = ["wizard", "chef", "crown", "headphones"];
            for (id, hat) in snap.settings.active_cats.clone().into_iter().zip(hats) {
                let outfit = CatOutfit {
                    hat: Some(hat.into()),
                    ..Default::default()
                };
                snap.settings.cat_outfits.insert(id, outfit);
            }
            ui.tab = Tab::Gear;
            ui.render(&snap);
            ui.pixels().save_png(dir.join("faces.png")).unwrap();
            let cat = snap.settings.active_cats[0].clone();
            ui.undo_outfit = Some((cat, CatOutfit::default()));
            ui.render(&snap);
            ui.pixels().save_png(dir.join("undo.png")).unwrap();
            ui.undo_outfit = None;
        }
        if active == 4 {
            (ui.tab, ui.desk_is_full) = (Tab::Cats, true);
            ui.render(&snap);
            ui.pixels().save_png(dir.join("desk-full.png")).unwrap();
            ui.desk_is_full = false;
        }
    }
}
