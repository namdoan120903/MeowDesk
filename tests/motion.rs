use meodesk::{
    domain::{catalog::cats, types::CatMood},
    motion::{Controls, Motion, View},
    platform::{Rect, TapKind},
};
fn view() -> View {
    View {
        rect: Rect::new(0, 0, 222, 124),
        drag: false,
        buddy: 0,
        follow: false,
        mood: CatMood::ChillVibing,
    }
}
#[test]
fn replay_canvas_input() {
    // Generated from CompanionStore -> MiniDeskStage -> CatCanvasRenderer at 16ms steps.
    let rows: Vec<Vec<serde_json::Value>> =
        serde_json::from_str(include_str!("canvas.json")).unwrap();
    let mut c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 42, 0);
    for row in rows {
        let now = row[0].as_u64().unwrap();
        match row[1].as_str().unwrap() {
            "" => {}
            "move" => c.pointer((1000, 0), Rect::new(0, 0, 1000, 600), now),
            _ => c.event(serde_json::from_value(row[1].clone()).unwrap(), now),
        }
        c.settle(now);
        let a = m.step(&c, now, 0.016, view());
        let actual = [
            a.dx,
            a.dy,
            a.travel,
            a.travel_y,
            a.paw_y[0],
            a.paw_y[1],
            a.rot[0],
            a.rot[1],
            1. + a.squish[0],
            1. + a.squish[1],
            a.mouth,
            a.blep,
            a.key_y[0],
            a.key_y[1],
        ];
        for (i, x) in actual.iter().enumerate() {
            let expected = row[i + 2].as_f64().unwrap() as f32;
            assert!(
                (x - expected).abs() < 0.0001,
                "{now}ms channel {i}: got {x} expected {expected}"
            );
        }
    }
}
#[test]
fn keys_and_scroll_never_trigger_click_or_change_tongue() {
    for cat in cats() {
        let mut control = Controls::default();
        let mut input = Controls::default();
        let mut m = Motion::new(&cat.id, None, 42, 0);
        let mut baseline = Motion::new(&cat.id, None, 42, 0);
        for now in (16..1500).step_by(16) {
            match now {
                32 => input.event(TapKind::LeftPaw, now),
                64 => input.event(TapKind::LeftPawUp, now),
                288 => input.event(TapKind::Scroll, now),
                _ => {}
            }
            input.settle(now);
            control.settle(now);
            let a = m.step(&input, now, 0.016, view());
            let b = baseline.step(&control, now, 0.016, view());
            assert_eq!(
                (a.face, a.mouth, a.blep, a.click),
                (b.face, b.mouth, b.blep, b.click),
                "{}",
                cat.id
            );
        }
    }
}
#[test]
fn right_paw_stays_on_mouse_and_highlight_requires_hold() {
    let mut c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 42, 0);
    c.pointer((1000, 0), Rect::new(0, 0, 1000, 600), 10);
    for now in (16..4096).step_by(16) {
        let a = m.step(&c, now, 0.016, view());
        if now > 800 {
            assert_eq!(a.travel, 49.)
        }
    }
    c.event(TapKind::LeftPaw, 4100);
    assert_eq!(m.step(&c, 4339, 0.016, view()).keys, 0);
    assert_eq!(m.step(&c, 4340, 0.016, view()).keys, 1);
    assert_eq!(m.step(&c, 6600, 0.016, view()).keys, 0);
    assert_eq!(m.step(&c, 6610, 0.016, view()).travel, 49.);
    c.event(TapKind::RightPaw, 6620);
    let a = m.step(&c, 6620, 0.016, view());
    assert!(a.travel > 0. && a.travel < 49.);
}

#[test]
fn counts_petting_and_nap_transitions_once_per_session() {
    let c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 1, 0);
    // Swipe back and forth over the head to trigger petting hearts.
    let xs = [0.30, 0.55, 0.30, 0.55, 0.30, 0.55];
    for (i, &x) in xs.iter().enumerate() {
        m.hover(x, 0.30, 100 + i as u64 * 40);
    }
    let p1 = m.step(&c, 350, 0.016, view());
    assert!(p1.petting);
    let p2 = m.step(&c, 370, 0.016, view());
    assert!(p2.petting);
    assert_eq!(m.take_events(), (1, 0, 0));

    // Jump far forward in idle time so the cat falls asleep.
    let s1 = m.step(&c, 600_000, 0.016, view());
    assert!(s1.asleep);
    let s2 = m.step(&c, 600_020, 0.016, view());
    assert!(s2.asleep);
    assert_eq!(m.take_events(), (0, 1, 0));

    // Dropping fish lands on the right ground; grabbing opens mouth wide with squinting happy eyes;
    // dragging into the mouth feeds the cat and increments treat count.
    m.feed(600_100);
    let landed = m.step(&c, 600_700, 0.05, view());
    assert!(landed.fish_visible);
    assert!(landed.fish_x > 160.0);
    assert!(m.try_grab_fish(landed.fish_x / 222.0, landed.fish_y / 124.0));
    let holding = m.step(&c, 600_800, 0.05, view());
    assert!(holding.mouth > 0.5);
    assert_eq!(holding.face, "grin");
    assert!(m.move_fish(114.0 / 222.0, 76.0 / 124.0, 600_900));
    let chomped = m.step(&c, 600_950, 0.05, view());
    assert!(chomped.eating);
    assert_eq!(m.take_events(), (0, 0, 1));
}

#[test]
fn settled_sleep_is_ambient_and_input_restores_full_frame_rate() {
    let mut c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 1, 0);
    m.step(&c, 600_000, 0.016, view());
    assert!(m.animating && !m.ambient, "easing into sleep stays smooth");
    let mut now = 600_000;
    for _ in 0..200 {
        now += 16;
        m.step(&c, now, 0.016, view());
    }
    assert!(m.animating && m.ambient);
    c.event(TapKind::LeftPaw, now);
    m.step(&c, now, 0.016, view());
    assert!(m.animating && !m.ambient);
}
