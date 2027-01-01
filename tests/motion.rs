use meodesk::{
    art::{Face, Pose, ART_H, ART_W},
    domain::{
        catalog::cats,
        types::{CatMoments, CatMood},
    },
    motion::{Controls, Motion, View},
    platform::{Rect, TapKind},
};
fn view() -> View {
    View {
        drag: false,
        buddy: 0,
        follow: false,
        place: Rect::new(0, 0, 148, 84),
        mood: CatMood::ChillVibing,
        focused: false,
    }
}
fn tap_named(name: &str) -> TapKind {
    match name {
        "leftPaw" => TapKind::LeftPaw,
        "rightPaw" => TapKind::RightPaw,
        "leftPawUp" => TapKind::LeftPawUp,
        "rightPawUp" => TapKind::RightPawUp,
        "mouseClick" => TapKind::MouseClick,
        "scroll" => TapKind::Scroll,
        other => panic!("unknown tap {other}"),
    }
}

#[test]
fn replay_canvas_input() {
    // Recorded from the first version of this app, in steps of 16 ms.
    let rows: Vec<Vec<serde_json::Value>> =
        serde_json::from_str(include_str!("canvas.json")).unwrap();
    let mut c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 42, 0);
    for row in rows {
        let now = row[0].as_u64().unwrap();
        match row[1].as_str().unwrap() {
            "" => {}
            "move" => c.pointer((1000, 0), Rect::new(0, 0, 1000, 600), now),
            tap => c.event(tap_named(tap), now),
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
    for cat in cats().iter() {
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
fn the_tongue_stays_out_while_the_button_is_held() {
    let (mut m, mut c) = awake_cat("tuxedo");
    let dragged = View {
        drag: true,
        ..view()
    };
    c.event(TapKind::MouseClick, LATE);
    let let_go = LATE + 90_000;
    for now in (LATE..let_go).step_by(16) {
        c.hold_button(true, now);
        // The frame is drawn a little after the input was read.
        let pose = m.step(&c, now + 5, 0.016, dragged);
        assert!(!pose.asleep && pose.click, "{now}");
        assert!(now < LATE + 300 || pose.mouth > 0.9, "{now}");
    }
    c.hold_button(false, let_go);
    let after = run(
        &mut m,
        &mut c,
        (let_go, let_go + 1_500),
        0.016,
        |_, _, _| {},
    );
    assert_eq!(after.last().unwrap().mouth, 0.);
}

#[test]
fn the_eyes_turn_from_the_cat_to_the_cursor() {
    // The cat stands at the bottom right, and the cursor is on its left.
    let screen = Rect::new(0, 0, 1920, 1032);
    let look_at = |cursor| {
        let mut c = Controls::default();
        let mut m = Motion::new("bongo_classic", None, 1, 0);
        c.pointer(cursor, screen, 0);
        let view = View {
            follow: true,
            place: Rect::new(1760, 948, 1908, 1032),
            ..view()
        };
        let pose = (0..60).map(|i| m.step(&c, i * 16, 0.016, view)).last();
        pose.map(|p| (p.look, p.look_y)).unwrap()
    };
    let (x, y) = look_at((1300, 980));
    assert!(x < -2.5 && y.abs() < 0.5, "{x} {y}");
    let (x, y) = look_at((1834, 100));
    assert!(x.abs() < 0.5 && y < -1.4, "{x} {y}");
}

#[test]
fn a_nap_goes_on_when_the_window_is_made_again() {
    let c = Controls::default();
    let mut m = Motion::new("bongo_classic", None, 1, 600_000);
    m.resume_nap(&c, 600_000);
    assert!(m.step(&c, 600_016, 0.016, view()).asleep);
    assert_eq!(m.take_moments(), CatMoments::default());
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
    let once = CatMoments {
        pets: 1,
        ..Default::default()
    };
    assert_eq!(m.take_moments(), once);

    // Jump far forward in idle time so the cat falls asleep.
    let s1 = m.step(&c, 600_000, 0.016, view());
    assert!(s1.asleep);
    let s2 = m.step(&c, 600_020, 0.016, view());
    assert!(s2.asleep);
    let once = CatMoments {
        naps: 1,
        ..Default::default()
    };
    assert_eq!(m.take_moments(), once);

    // Dropping fish lands on the right ground; grabbing opens mouth wide with squinting happy eyes;
    // dragging into the mouth feeds the cat and increments treat count.
    m.feed(600_100);
    let landed = m.step(&c, 600_700, 0.05, view());
    assert!(landed.fish_visible);
    assert!(landed.fish_x > 160.0);
    assert!(m.try_grab_fish(landed.fish_x / ART_W, landed.fish_y / ART_H));
    let holding = m.step(&c, 600_800, 0.05, view());
    assert!(holding.mouth > 0.5);
    assert_eq!(holding.face, Face::Sparkle);
    assert!(holding.look > 0., "looks at the fish on its right");
    assert!(m.move_fish(114.0 / ART_W, 76.0 / ART_H, 600_900));
    let chomped = m.step(&c, 600_950, 0.05, view());
    assert!(chomped.eating);
    let once = CatMoments {
        treats: 1,
        ..Default::default()
    };
    assert_eq!(m.take_moments(), once);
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

/// Runs a cat without gear from `from` to `to` and returns every pose.
fn run(
    m: &mut Motion,
    c: &mut Controls,
    (from, to): (u64, u64),
    dt: f32,
    mut act: impl FnMut(&mut Motion, &mut Controls, u64),
) -> Vec<Pose> {
    let view = View {
        follow: true,
        mood: CatMood::BongoTyping,
        ..view()
    };
    (from..to)
        .step_by(16)
        .map(|now| {
            act(m, c, now);
            c.settle(now);
            m.step(c, now, dt, view)
        })
        .collect()
}

fn stroke(m: &mut Motion, now: u64) {
    m.hover(0.5 + (now as f32 / 110.).sin() * 0.2, 0.4, now);
}

/// Late enough that every quirk is due.
const LATE: u64 = 600_000;

fn awake_cat(id: &str) -> (Motion, Controls) {
    let mut controls = Controls::default();
    controls.activity = LATE;
    (Motion::new(id, None, 7, 0), controls)
}

#[test]
fn mochi_tilts_and_comes_back() {
    let (mut m, mut c) = awake_cat("bongo_classic");
    let poses = run(&mut m, &mut c, (LATE, LATE + 5_000), 0.016, |_, _, _| {});
    assert!(poses.iter().any(|p| p.tilt.abs() > 5.));
    assert_eq!(poses.last().unwrap().tilt, 0.);
}

#[test]
fn less_animation_means_no_sudden_quirks() {
    for cat in cats().iter() {
        let (mut m, mut c) = awake_cat(&cat.id);
        let time = (LATE, LATE + 12_000);
        let poses = run(&mut m, &mut c, time, f32::INFINITY, |_, _, _| {});
        assert!(
            poses.iter().all(|p| p.tilt == 0. && p.travel == 0.),
            "{}",
            cat.id
        );
    }
}

#[test]
fn ginger_sleeps_with_its_tongue_out_and_others_do_not() {
    for (id, tongue) in [("popcat", true), ("bongo_classic", false)] {
        let (mut m, mut c) = awake_cat(id);
        let time = (LATE + 70_000, LATE + 72_000);
        let last = *run(&mut m, &mut c, time, 0.016, |_, _, _| {})
            .last()
            .unwrap();
        assert!(last.asleep);
        assert_eq!(last.blep > 0.5, tongue, "{id}");
    }
}

#[test]
fn shadow_plays_cool_and_then_gives_in() {
    let (mut m, mut c) = awake_cat("smudge_table");
    let time = (LATE, LATE + 5_000);
    let poses = run(&mut m, &mut c, time, 0.016, |m, _, now| stroke(m, now));
    let first = poses.iter().position(|p| p.petting).unwrap();
    assert_eq!(poses[first + 60].face, Face::Open);
    assert!(poses[first + 60].look < -2.);
    assert_eq!(poses.last().unwrap().face, Face::Grin);
}

#[test]
fn calico_stalks_the_cursor_and_hops() {
    let (mut m, mut c) = awake_cat("catjam");
    let time = (LATE, LATE + 4_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, c, now| {
        c.pointer((1000, 300), Rect::new(0, 0, 1000, 600), now);
    });
    let first = |found: &dyn Fn(&Pose) -> bool| poses.iter().position(found).unwrap();
    let crouch = first(&|p| p.lift > 4.5 && p.look > 3.);
    let left = first(&|p| p.tilt < -1.);
    let right = first(&|p| p.tilt > 1.);
    let hop = first(&|p| p.lift < -2.);
    assert!(crouch < left.min(right) && left.max(right) < hop);
    let last = poses.last().unwrap();
    assert_eq!((last.lift, last.tilt), (0., 0.));
}

#[test]
fn scrolling_strokes_the_wheel_and_then_stops() {
    let (mut m, mut c) = awake_cat("tuxedo");
    let poses = run(&mut m, &mut c, (LATE, LATE + 2_000), 0.016, |_, c, now| {
        if now < LATE + 800 && (now - LATE).is_multiple_of(80) {
            c.event(TapKind::Scroll, now);
        }
    });
    assert!(poses.iter().any(|p| p.wheel < -1.5));
    // Slow enough to look relaxed: about two strokes a second.
    let ups = poses
        .windows(2)
        .filter(|p| p[0].wheel > -1. && p[1].wheel <= -1.)
        .count();
    assert!((2..=3).contains(&ups), "{ups}");
    assert!(poses.iter().all(|p| !p.click));
    assert_eq!(poses.last().unwrap().wheel, 0.);
}

#[test]
fn oreo_leaves_the_mouse_alone_as_soon_as_the_user_types() {
    let (mut m, mut c) = awake_cat("polite_ollie");
    let time = (LATE, LATE + 5_440);
    let poses = run(&mut m, &mut c, time, 0.016, |_, _, _| {});
    // Someone who stopped to read must not be startled.
    assert!(poses
        .windows(2)
        .all(|p| (p[1].travel - p[0].travel).abs() < 2.));
    assert!(poses.last().unwrap().travel > 40.);
    assert!(poses.last().unwrap().dx > 3.);
    let now = LATE + 5_440;
    c.event(TapKind::RightPaw, now);
    let poses = run(&mut m, &mut c, (now, now + 500), 0.016, |_, _, _| {});
    assert_eq!(poses.last().unwrap().travel, 0.);
}

#[test]
fn oreo_turns_its_eyes_to_the_mouse_slowly() {
    let (mut m, mut c) = awake_cat("polite_ollie");
    c.pointer((10, 540), Rect::new(0, 0, 1920, 1080), LATE);
    let time = (LATE, LATE + 14_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, _, _| {});
    assert!(poses.iter().any(|p| p.travel > 40.));
    assert!(poses.iter().any(|p| p.look > 2.));
    let most = poses[40..]
        .windows(11)
        .map(|p| (p[10].look - p[0].look).abs())
        .fold(0., f32::max);
    assert!(most < 1.7, "{most}");
}

#[test]
fn brioche_keeps_typing_while_it_dozes_off() {
    let (mut m, mut c) = awake_cat("loaf_bread");
    let time = (LATE, LATE + 4_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, c, now| {
        if (now - LATE).is_multiple_of(160) {
            c.event(TapKind::LeftPaw, now);
        }
    });
    let dozing = |p: &&Pose| p.face == Face::Closed && p.lift > 5.;
    assert!(poses.iter().filter(dozing).any(|p| p.paw_y[0] > 2.));
    assert_eq!(poses.last().unwrap().face, Face::Open);
}

#[test]
fn pudding_glows_a_little_longer_than_it_is_petted() {
    let (mut m, mut c) = awake_cat("scottish_fold");
    let time = (LATE, LATE + 8_000);
    let poses = run(&mut m, &mut c, time, 0.016, |m, _, now| {
        if now < LATE + 3_000 {
            stroke(m, now);
        }
    });
    assert!(poses
        .iter()
        .any(|p| !p.petting && p.ears[0] < -3.5 && p.blush > 0.9));
    assert!(poses.last().unwrap().blush == 0.);
}

fn type_fast(c: &mut Controls, now: u64) {
    if now.is_multiple_of(160) {
        c.event(TapKind::LeftPaw, now);
    }
}

#[test]
fn brioche_does_not_doze_off_right_after_a_nap() {
    let (mut m, mut c) = awake_cat("loaf_bread");
    let woken = LATE + 64_000;
    let poses = run(&mut m, &mut c, (LATE, woken), 0.016, |_, _, _| {});
    assert!(poses.last().unwrap().asleep);
    let time = (woken, woken + 15_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, c, now| type_fast(c, now));
    // The first moments are the end of the nap.
    assert!(poses[100..].iter().all(|p| p.lift < 1.));
}

#[test]
fn calico_ignores_scrolling_and_stops_when_the_user_types() {
    let (mut m, mut c) = awake_cat("catjam");
    let time = (LATE, LATE + 4_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, c, now| {
        if now.is_multiple_of(80) {
            c.event(TapKind::Scroll, now);
        }
    });
    assert!(poses.iter().all(|p| p.lift == 0. && p.tilt == 0.));

    let start = LATE + 4_000;
    let poses = run(
        &mut m,
        &mut c,
        (start, start + 3_000),
        0.016,
        |_, c, now| {
            if now < start + 1_200 {
                c.pointer((now as i32 % 900, 300), Rect::new(0, 0, 1000, 600), now);
            } else {
                type_fast(c, now);
            }
        },
    );
    assert!(poses.iter().any(|p| p.lift > 4.));
    assert!(poses[140..].iter().all(|p| p.lift == 0. && p.tilt == 0.));
}

#[test]
fn shadow_forgets_to_play_cool_when_it_sees_a_fish() {
    let (mut m, mut c) = awake_cat("smudge_table");
    let time = (LATE, LATE + 1_500);
    let poses = run(&mut m, &mut c, time, 0.016, |m, _, now| {
        stroke(m, now);
        if now == LATE {
            m.feed(now);
        }
    });
    assert!(poses.last().unwrap().petting);
    assert!(m.try_grab_fish(206. / ART_W, 112. / ART_H));
    let now = LATE + 1_504;
    let poses = run(&mut m, &mut c, (now, now + 16), 0.016, |_, _, _| {});
    assert_eq!(poses[0].face, Face::Sparkle);
}

#[test]
fn picking_up_a_cat_ends_its_quirk() {
    let (mut m, mut c) = awake_cat("bongo_classic");
    let poses = run(&mut m, &mut c, (LATE, LATE + 1_000), 0.016, |_, _, _| {});
    assert!(poses.last().unwrap().tilt.abs() > 5.);
    let held = View {
        drag: true,
        ..view()
    };
    let last = (LATE + 1_000..LATE + 2_500)
        .step_by(16)
        .map(|now| m.step(&c, now, 0.016, held))
        .last();
    assert_eq!(last.unwrap().tilt, 0.);
    let time = (LATE + 2_500, LATE + 12_500);
    let poses = run(&mut m, &mut c, time, 0.016, |_, _, _| {});
    assert!(poses.iter().all(|p| p.tilt == 0.));
}

#[test]
fn quirks_are_rarer_in_deep_work() {
    let count = |focused| {
        let (mut m, mut c) = awake_cat("bongo_classic");
        let mut tilts = 0;
        let mut was = false;
        for now in (LATE..LATE + 1_800_000).step_by(16) {
            if now.is_multiple_of(4_000) {
                c.event(TapKind::MouseClick, now);
            }
            c.settle(now);
            let tilted = m
                .step(&c, now, 0.016, View { focused, ..view() })
                .tilt
                .abs()
                > 3.;
            tilts += u32::from(tilted && !was);
            was = tilted;
        }
        tilts
    };
    let (usual, focused) = (count(false), count(true));
    assert!(focused >= 1 && focused * 2 < usual, "{focused} and {usual}");
}

#[test]
fn a_fish_on_the_desk_lies_still_until_it_is_picked_up() {
    let (mut m, mut c) = awake_cat("tuxedo");
    m.feed(LATE);
    let time = (LATE, LATE + 1_500);
    let landed = *run(&mut m, &mut c, time, 0.016, |_, _, _| {})
        .last()
        .unwrap();
    assert!(landed.fish_visible);
    let place = |p: &Pose| (p.fish_x, p.fish_y, p.fish_rot);
    let time = (LATE + 1_500, LATE + 6_000);
    let poses = run(&mut m, &mut c, time, 0.016, |_, _, _| {});
    assert!(poses
        .iter()
        .all(|p| p.fish_visible && place(p) == place(&landed)));
    assert!(!m.animating, "nothing moves, so nothing is drawn");
    assert!(m.try_grab_fish(landed.fish_x / ART_W, landed.fish_y / ART_H));
    m.step(&c, LATE + 6_000, 0.016, view());
    assert!(m.animating);
}

#[test]
fn gamepad_gaze_stays_on_controller_when_stick_is_released() {
    use meodesk::platform::GamepadState;

    let (mut m, mut c) = awake_cat("bongo_classic");
    let screen = Rect::new(0, 0, 1000, 600);
    // Park the mouse cursor far to the left so cursor-following would pull the eyes left.
    c.pointer((0, 0), screen, LATE);
    let before = *run(&mut m, &mut c, (LATE, LATE + 600), 0.016, |_, _, _| {})
        .last()
        .unwrap();
    assert!(
        before.look < -0.5,
        "expected cursor look left, got {}",
        before.look
    );

    // Tilt the gamepad stick right -> eyes look right.
    let gp_start = LATE + 600;
    let tilted = *run(
        &mut m,
        &mut c,
        (gp_start, gp_start + 500),
        0.016,
        |_, c, now| {
            c.gamepad(
                GamepadState {
                    stick: [0.9, 0.],
                    active: true,
                    connected: true,
                    revision: 1,
                    ..Default::default()
                },
                now,
            );
        },
    )
    .last()
    .unwrap();
    assert!(
        tilted.look > 0.5,
        "expected stick look right, got {}",
        tilted.look
    );

    // Release the stick while still holding the gamepad -> eyes center on the gamepad instead
    // of snapping back toward the mouse cursor on the left.
    let release = gp_start + 500;
    let centered = *run(
        &mut m,
        &mut c,
        (release, release + 800),
        0.016,
        |_, c, now| {
            c.gamepad(
                GamepadState {
                    stick: [0., 0.],
                    active: false,
                    connected: true,
                    revision: 2,
                    ..Default::default()
                },
                now,
            );
        },
    )
    .last()
    .unwrap();
    assert!(
        centered.look.abs() < 0.1 && centered.look_y.abs() < 0.1,
        "eyes should stay centered on gamepad when stick is released, got ({}, {})",
        centered.look,
        centered.look_y
    );
}
