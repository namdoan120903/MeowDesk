//! Draws the pictures for the README and the tray icon: cargo run --example preview
//! Or only target/quirks.gif, to check the quirks: cargo run --example preview quirks
//! Or only target/moments.gif and target/sparkle.png, treats and scrolling: cargo run --example preview moments
//! Or only target/reference.png, large cats without text, and target/gear.png, every cat and
//! every piece of gear: cargo run --example preview reference

use fontdue::{Font, FontSettings};
use meodesk::{
    art::{Face, Painter, Pose, ART_H, ART_W},
    domain::{
        catalog::{cats, items, GearSlot, DEFAULT_CAT_ID, MAX_CATS},
        engine::CompanionEngine,
        types::{CatMoments, CatMood, CatOutfit, DailyStats, ProfileState, SmartFocusConsent},
    },
    motion::{Controls, Motion, View},
    platform::{Rect as Area, TapKind},
    ui::UiPanel,
};
use resvg::tiny_skia::*;

const BG: [u8; 4] = [0x1a, 0x17, 0x24, 255];
const CARD: [u8; 4] = [0x2a, 0x26, 0x38, 255];
const BORDER: [u8; 4] = [0x47, 0x40, 0x5c, 255];
const WHITE: [u8; 4] = [0xff, 0xf8, 0xff, 255];
const MUTED: [u8; 4] = [0xc3, 0xbb, 0xd3, 255];
const PINK: [u8; 4] = [0xff, 0xab, 0xc4, 255];

fn load_font(bytes: &[u8]) -> Font {
    Font::from_bytes(bytes, FontSettings::default()).unwrap()
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let k = r * 0.5522848;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn color([r, g, b, a]: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint
}

fn fill_rrect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: [u8; 4]) {
    let path = rounded(x, y, w, h, r);
    let id = Transform::identity();
    pm.fill_path(&path, &color(rgba), FillRule::Winding, id, None);
}

/// A filled rectangle with a thin line just inside its edge.
fn card(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32) {
    fill_rrect(pm, x, y, w, h, r, CARD);
    let stroke = Stroke {
        width: 1.5,
        ..Default::default()
    };
    let path = rounded(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r);
    let id = Transform::identity();
    pm.stroke_path(&path, &color(BORDER), &stroke, id, None);
}

fn paste(pm: &mut Pixmap, picture: &Pixmap, x: f32, y: f32) {
    let paint = PixmapPaint::default();
    let (x, y) = (x.round() as i32, y.round() as i32);
    pm.draw_pixmap(x, y, picture.as_ref(), &paint, Transform::identity(), None);
}

fn measure(font: &Font, text: &str, px: f32) -> f32 {
    text.chars()
        .map(|c| font.metrics(c, px).advance_width)
        .sum()
}

/// An outfit from ids, where an empty one means nothing.
fn outfit([hat, glasses, collar, prop]: [&str; 4]) -> CatOutfit {
    let item = |id: &str| (!id.is_empty()).then(|| id.to_string());
    CatOutfit {
        hat: item(hat),
        glasses: item(glasses),
        collar: item(collar),
        prop: item(prop),
    }
}

fn draw_text(pm: &mut Pixmap, font: &Font, text: &str, x: f32, y: f32, px: f32, rgba: [u8; 4]) {
    let ascent = font.horizontal_line_metrics(px).unwrap().ascent;
    let baseline = y + ascent;
    let mut pen_x = x;
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let data = pm.data_mut();
    let (sr, sg, sb, sa) = (
        rgba[0] as f32 / 255.0,
        rgba[1] as f32 / 255.0,
        rgba[2] as f32 / 255.0,
        rgba[3] as f32 / 255.0,
    );
    for ch in text.chars() {
        let (m, bmp) = font.rasterize(ch, px);
        let gx0 = (pen_x + m.xmin as f32).round() as i32;
        let gy0 = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
        for row in 0..m.height {
            let dy = gy0 + row as i32;
            if dy < 0 || dy >= ph {
                continue;
            }
            for col in 0..m.width {
                let dx = gx0 + col as i32;
                if dx < 0 || dx >= pw {
                    continue;
                }
                let cov = bmp[row * m.width + col];
                if cov == 0 {
                    continue;
                }
                let a = (cov as f32 / 255.0) * sa;
                let inv = 1.0 - a;
                let idx = ((dy as usize) * (pw as usize) + (dx as usize)) * 4;
                let dr = data[idx] as f32 / 255.0;
                let dg = data[idx + 1] as f32 / 255.0;
                let db = data[idx + 2] as f32 / 255.0;
                let da = data[idx + 3] as f32 / 255.0;
                data[idx] = ((sr * a + dr * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                data[idx + 1] = ((sg * a + dg * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                data[idx + 2] = ((sb * a + db * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                data[idx + 3] = ((a + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        pen_x += m.advance_width;
    }
}

fn render_cats_poster(bold: &Font, regular: &Font) {
    let cols = 3;
    let card_w = 276.0f32;
    let card_h = 200.0f32;
    let gap = 18.0f32;
    let pad = 28.0f32;
    let header_h = 56.0f32;
    let all = cats();
    let rows = all.len().div_ceil(cols);
    let w = (pad * 2.0 + cols as f32 * card_w + (cols - 1) as f32 * gap).round() as u32;
    let h = (pad * 2.0 + header_h + rows as f32 * card_h + (rows - 1) as f32 * gap).round() as u32;

    let mut sheet = Pixmap::new(w, h).unwrap();
    fill_rrect(&mut sheet, 0.0, 0.0, w as f32, h as f32, 24.0, BG);

    draw_text(
        &mut sheet,
        bold,
        &format!("Meet the {} Desk Cats", all.len()),
        pad,
        pad,
        26.0,
        WHITE,
    );
    draw_text(
        &mut sheet,
        regular,
        &format!("Pick up to {MAX_CATS} buddies on your desktop at once"),
        pad,
        pad + 32.0,
        15.0,
        MUTED,
    );

    let showcase_gear = [
        ["sprout", "", "", "coffee"],
        ["tangerine", "", "", ""],
        ["wizard", "", "", "book"],
        ["frog", "", "", "boba"],
        ["headphones", "pixel", "", "crt"],
        ["chef", "", "", "yarn"],
        ["bow", "", "bib", "plant"],
        ["beret", "round", "scarf", "coffee"],
        ["crown", "monocle", "bowtie", "duck"],
    ];

    for (i, cat) in all.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = pad + col * (card_w + gap);
        let y = pad + header_h + row * (card_h + gap);
        card(&mut sheet, x, y, card_w, card_h, 18.0);

        let gear = outfit(showcase_gear[i % showcase_gear.len()]);
        let mut painter = Painter::new(ART_W as u32, ART_H as u32);
        painter.draw(&cat.id, &gear, Pose::default(), None);
        paste(
            &mut sheet,
            &painter.pixels,
            x + (card_w - ART_W) * 0.5,
            y + 14.0,
        );

        let nw = measure(bold, &cat.name, 18.0);
        draw_text(
            &mut sheet,
            bold,
            &cat.name,
            x + (card_w - nw) * 0.5,
            y + 142.0,
            18.0,
            PINK,
        );
        let tw = measure(regular, &cat.tagline, 13.5);
        draw_text(
            &mut sheet,
            regular,
            &cat.tagline,
            x + (card_w - tw) * 0.5,
            y + 166.0,
            13.5,
            MUTED,
        );
    }

    sheet.save_png("docs/cats.png").unwrap();
}

fn render_panel_preview() {
    let mut profile = ProfileState::default();
    profile.settings.active_cats = vec!["bongo_classic".into(), "popcat".into()];
    profile.settings.cat_outfits.insert(
        "bongo_classic".into(),
        CatOutfit {
            hat: Some("sprout".into()),
            ..Default::default()
        },
    );
    profile.settings.smart_focus_consent = SmartFocusConsent::Granted;

    let mut today = DailyStats::new("2026-12-29");
    today.active_seconds = 5420;
    today.keys = 4821;
    today.clicks = 1294;
    today.app_seconds.insert("VS Code".into(), 3120);
    today.app_seconds.insert("Terminal".into(), 1240);
    today.app_seconds.insert("Google Chrome".into(), 780);
    today.app_seconds.insert("Spotify".into(), 280);

    let mut engine = CompanionEngine::new(profile, today);
    for (cat, pets, naps, treats) in [("bongo_classic", 12, 3, 6), ("popcat", 5, 0, 2)] {
        engine.record_moments(cat, CatMoments { pets, naps, treats });
    }

    let mut ui = UiPanel::new(2.0);
    ui.render(&engine.snapshot());
    ui.pixels().save_png("docs/panel.png").unwrap();
}

/// Encodes flat-colored art with one shared palette, storing only what changed per frame.
fn save_gif(path: &str, frames: &[Pixmap], delay_cs: u16) {
    use std::collections::HashMap;
    let (w, h) = (frames[0].width() as usize, frames[0].height() as usize);
    let rgb = |c: &PremultipliedColorU8| [c.red(), c.green(), c.blue()];
    let bucket = |c: [u8; 3]| c.map(|v| v >> 3);
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for frame in frames {
        for c in frame.pixels() {
            *counts.entry(rgb(c)).or_default() += 1;
        }
    }
    // Each bucket of similar colors is represented by its most common exact color.
    let mut buckets: HashMap<[u8; 3], (usize, [u8; 3], usize)> = HashMap::new();
    for (&c, &n) in &counts {
        let e = buckets.entry(bucket(c)).or_insert((0, c, 0));
        e.0 += n;
        if (n, c) > (e.2, e.1) {
            (e.1, e.2) = (c, n);
        }
    }
    let mut colors: Vec<_> = buckets.into_values().collect();
    colors.sort_unstable_by(|a, b| b.cmp(a));
    colors.truncate(255);
    let palette: Vec<[u8; 3]> = colors.iter().map(|c| c.1).collect();
    let index: HashMap<[u8; 3], u8> = counts
        .keys()
        .map(|&c| {
            let distance = |p: &[u8; 3]| -> i32 {
                p.iter()
                    .zip(c)
                    .map(|(a, b)| (*a as i32 - b as i32).pow(2))
                    .sum()
            };
            let best = (0..palette.len())
                .min_by_key(|&i| distance(&palette[i]))
                .unwrap();
            (c, best as u8)
        })
        .collect();

    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut gif = gif::Encoder::new(file, w as u16, h as u16, &palette.concat()).unwrap();
    gif.set_repeat(gif::Repeat::Infinite).unwrap();
    const KEEP: u8 = 255;
    let mut shown: Vec<u8> = Vec::new();
    for frame in frames {
        let next: Vec<u8> = frame.pixels().iter().map(|c| index[&rgb(c)]).collect();
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        for i in (0..next.len()).filter(|&i| shown.get(i) != Some(&next[i])) {
            (l, r) = (l.min(i % w), r.max(i % w + 1));
            (t, b) = (t.min(i / w), b.max(i / w + 1));
        }
        if l >= r {
            (l, t, r, b) = (0, 0, 1, 1);
        }
        let buffer: Vec<u8> = (t..b)
            .flat_map(|y| (l..r).map(move |x| y * w + x))
            .map(|i| {
                if shown.get(i) == Some(&next[i]) {
                    KEEP
                } else {
                    next[i]
                }
            })
            .collect();
        gif.write_frame(&gif::Frame {
            delay: delay_cs,
            dispose: gif::DisposalMethod::Keep,
            transparent: Some(KEEP),
            left: l as u16,
            top: t as u16,
            width: (r - l) as u16,
            height: (b - t) as u16,
            buffer: buffer.into(),
            ..Default::default()
        })
        .unwrap();
        shown = next;
    }
}

fn draw_cursor(pm: &mut Pixmap, x: f32, y: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    for (dx, dy) in [
        (0., 20.),
        (4.7, 15.8),
        (8., 23.),
        (11.4, 21.4),
        (8.2, 14.4),
        (14.4, 14.2),
    ] {
        pb.line_to(x + dx, y + dy);
    }
    pb.close();
    let path = pb.finish().unwrap();
    let id = Transform::identity();
    let white = color([255, 255, 255, 255]);
    pm.fill_path(&path, &white, FillRule::Winding, id, None);
    let stroke = Stroke {
        width: 1.6,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pm.stroke_path(&path, &color([20, 16, 28, 255]), &stroke, id, None);
}

/// Plays the real motion engine through a short script: typing, mouse, petting, napping.
fn render_demo(bold: &Font, regular: &Font) {
    const W: f32 = 720.0;
    const H: f32 = 270.0;
    const CAT_Y: f32 = 124.0;
    const STEP: u64 = 10;
    const FRAME: u64 = 50;
    const MOUSE: u64 = 3_200;
    const PET: u64 = 5_600;
    const NAP: u64 = 8_000;
    const END: u64 = 11_000;
    const TEXT: &str = "hello! we live on your desktop now";
    let area = Area::new(0, 0, W as i32, H as i32);
    let mut cast: Vec<_> = [
        ("popcat", ["chef", "", "", ""]),
        ("catjam", ["tangerine", "shades", "", "boba"]),
        ("bongo_classic", ["sprout", "", "", "coffee"]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (cat, gear))| {
        let x = 18.0 + i as f32 * 231.0;
        (
            cat,
            outfit(gear),
            x,
            Painter::new(ART_W as u32, ART_H as u32),
            Motion::new(cat, Some(gear[0]), 7 + i as u64, 0),
        )
    })
    .collect();
    let mut controls = Controls::default();
    let mut frames = Vec::new();
    let mut typed = 0;
    let mut clicked = false;
    for t in (0..END).step_by(STEP as usize) {
        // Skip ahead to when the cats have been left alone long enough to fall asleep.
        let now = if t < NAP { t } else { t + 600_000 };
        let secs = |from: u64| (t - from) as f32 / 1000.0;
        let cursor = if (MOUSE..PET).contains(&t) {
            let a = secs(MOUSE) * 2.6;
            Some((W * 0.5 + a.sin() * 300.0, 128.0 - (a * 1.5).cos() * 92.0))
        } else if (PET..NAP).contains(&t) {
            Some((
                18.0 + 231.0 + 111.0 + (secs(PET) * 9.0).sin() * 46.0,
                CAT_Y + 44.0,
            ))
        } else {
            None
        };
        if (300..MOUSE).contains(&t) && (t - 300) % 80 == 0 && typed < TEXT.len() {
            let left = typed % 2 == 0;
            let (up, down) = if left {
                (TapKind::RightPawUp, TapKind::LeftPaw)
            } else {
                (TapKind::LeftPawUp, TapKind::RightPaw)
            };
            controls.event(up, now);
            controls.event(down, now);
            typed += 1;
        }
        if t == MOUSE {
            controls.event(TapKind::LeftPawUp, now);
            controls.event(TapKind::RightPawUp, now);
        }
        if let Some((x, y)) = cursor {
            controls.pointer((x as i32, y as i32), area, now);
            if !clicked && t >= MOUSE + 1_500 {
                controls.event(TapKind::MouseClick, now);
                clicked = true;
            }
        }
        controls.settle(now);
        let draw = t % FRAME == 0;
        let mut poses = Vec::new();
        for (_, _, x, _, motion) in &mut cast {
            if let (Some((cx, cy)), true) = (cursor, t >= PET) {
                motion.hover((cx - *x) / ART_W, (cy - CAT_Y) / ART_H, now);
            }
            poses.push(motion.step(
                &controls,
                now,
                STEP as f32 / 1000.0,
                View {
                    drag: false,
                    buddy: 0,
                    follow: true,
                    place: Area::new(
                        *x as i32,
                        CAT_Y as i32,
                        (*x + ART_W) as i32,
                        (CAT_Y + ART_H) as i32,
                    ),
                    mood: CatMood::ChillVibing,
                    focused: false,
                },
            ));
        }
        if !draw {
            continue;
        }
        let mut pm = Pixmap::new(W as u32, H as u32).unwrap();
        pm.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
        let caption = match t {
            _ if t < MOUSE => "They type when you type",
            _ if t < PET => "They follow your mouse",
            _ if t < NAP => "They love head pats",
            _ => "They nap when you're away",
        };
        draw_text(&mut pm, bold, caption, 26.0, 18.0, 22.0, PINK);
        card(&mut pm, 24.0, 56.0, W - 48.0, 44.0, 12.0);
        draw_text(&mut pm, regular, &TEXT[..typed], 40.0, 67.0, 18.0, WHITE);
        if t < MOUSE && t / 250 % 2 == 0 {
            let x = 41.0 + measure(regular, &TEXT[..typed], 18.0);
            fill_rrect(&mut pm, x, 67.0, 2.0, 22.0, 1.0, PINK);
        }
        for ((cat, outfit, x, painter, _), pose) in cast.iter_mut().zip(poses) {
            painter.draw(cat, outfit, pose, None);
            paste(&mut pm, &painter.pixels, *x, CAT_Y);
        }
        if let Some((x, y)) = cursor {
            draw_cursor(&mut pm, x, y);
        }
        frames.push(pm);
    }
    // Stills for checking the script without a GIF viewer.
    for (name, t) in [
        ("type", 1_500),
        ("mouse", 4_300),
        ("pet", 7_200),
        ("nap", 10_200),
    ] {
        frames[(t / FRAME) as usize]
            .save_png(format!("target/demo_{name}.png"))
            .unwrap();
    }
    save_gif("docs/demo.gif", &frames, (FRAME / 10) as u16);
}

/// Plays the quirk of each cat side by side, with the input that brings it out. Latte and Butler
/// have none, so they show what every cat does.
fn render_quirks(bold: &Font, regular: &Font) {
    const CELL: (f32, f32) = (240., 190.);
    const COLS: usize = 3;
    const STEP: u64 = 10;
    const FRAME: u64 = 50;
    const END: u64 = 9_000;
    /// Late enough that every quirk is due.
    const START: u64 = 600_000;
    let scripts = [
        ("bongo_classic", "tilts its head"),
        ("popcat", "sleeps with its tongue out"),
        ("smudge_table", "plays cool when petted"),
        ("catjam", "stalks the cursor"),
        ("polite_ollie", "pokes the mouse"),
        ("loaf_bread", "dozes off while typing"),
        ("scottish_fold", "melts when petted"),
        ("siamese", "types along with you"),
        ("tuxedo", "loves head pats"),
    ];
    let area = Area::new(0, 0, 1000, 600);
    let mut cast: Vec<_> = scripts
        .iter()
        .map(|&(cat, note)| {
            let mut controls = Controls::default();
            controls.activity = START;
            if cat == "bongo_classic" {
                // Mochi keeps still during fast typing, so its quirk waits for the pause.
                for _ in 0..6 {
                    controls.event(TapKind::LeftPaw, START);
                }
            }
            let painter = Painter::new(ART_W as u32, ART_H as u32);
            (cat, note, controls, Motion::new(cat, None, 7, 0), painter)
        })
        .collect();
    let rows = cast.len().div_ceil(COLS);
    let mut frames = Vec::new();
    for t in (0..END).step_by(STEP as usize) {
        let mut pm =
            Pixmap::new((CELL.0 * COLS as f32) as u32, (CELL.1 * rows as f32) as u32).unwrap();
        pm.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
        for (i, (cat, note, controls, motion, painter)) in cast.iter_mut().enumerate() {
            // Ginger falls asleep, so skip most of the wait.
            let skipped = if *cat == "popcat" && t >= 1_500 {
                70_000
            } else {
                0
            };
            let now = START + t + skipped;
            let typing = match *cat {
                "loaf_bread" => t >= 2_000,
                "popcat" => !(1_200..6_500).contains(&t),
                "bongo_classic" | "polite_ollie" => t < 1_200,
                "siamese" => (800..7_500).contains(&t),
                _ => false,
            };
            if typing && t % 140 == 0 {
                let left = t / 140 % 2 == 0;
                let (up, down) = if left {
                    (TapKind::RightPawUp, TapKind::LeftPaw)
                } else {
                    (TapKind::LeftPawUp, TapKind::RightPaw)
                };
                controls.event(up, now);
                controls.event(down, now);
            } else if !typing {
                controls.event(TapKind::LeftPawUp, now);
                controls.event(TapKind::RightPawUp, now);
            }
            if *cat == "catjam" && (1_500..4_500).contains(&t) {
                let x = 500 + (t as i32 - 1_500) / 6;
                controls.pointer((x, 300), area, now);
            }
            controls.settle(now);
            let petted = matches!(*cat, "smudge_table" | "scottish_fold" | "tuxedo");
            let stroke = petted && (1_500..5_500).contains(&t);
            let hand = (0.5 + (t as f32 / 110.).sin() * 0.2, 0.4);
            if stroke {
                motion.hover(hand.0, hand.1, now);
            }
            let view = View {
                drag: false,
                buddy: 0,
                follow: true,
                place: Area::new(0, 0, ART_W as i32, ART_H as i32),
                mood: CatMood::BongoTyping,
                focused: false,
            };
            let pose = motion.step(controls, now, STEP as f32 / 1000., view);
            if t % FRAME != 0 {
                continue;
            }
            let x = (i % COLS) as f32 * CELL.0;
            let y = (i / COLS) as f32 * CELL.1;
            painter.draw(cat, &CatOutfit::default(), pose, None);
            paste(&mut pm, &painter.pixels, x + 9., y + 10.);
            let name = cats()
                .iter()
                .find(|c| c.id == *cat)
                .unwrap()
                .name
                .clone();
            let left = |font, text, px| x + (CELL.0 - measure(font, text, px)) * 0.5;
            draw_text(
                &mut pm,
                bold,
                &name,
                left(bold, &name, 17.),
                y + 138.,
                17.,
                PINK,
            );
            draw_text(
                &mut pm,
                regular,
                note,
                left(regular, note, 13.),
                y + 160.,
                13.,
                MUTED,
            );
            if stroke {
                draw_cursor(&mut pm, x + 9. + hand.0 * ART_W, y + 10. + hand.1 * ART_H);
            }
        }
        if t % FRAME == 0 {
            frames.push(pm);
        }
    }
    for t in [1_400, 2_250, 2_600, 2_850, 3_700, 4_800] {
        frames[(t / FRAME) as usize]
            .save_png(format!("target/quirks_{t}.png"))
            .unwrap();
    }
    save_gif("target/quirks.gif", &frames, (FRAME / 10) as u16);
}

/// Offers a fish to the cat on the left, and scrolls next to the one on the right.
fn render_moments() {
    const SCALE: f32 = 2.;
    const STEP: u64 = 10;
    const FRAME: u64 = 40;
    let (w, h) = (ART_W * SCALE, ART_H * SCALE);
    let mut cast = ["bongo_classic", "bongo_classic"].map(|cat| {
        let painter = Painter::new(w as u32, h as u32);
        (
            cat,
            Controls::default(),
            Motion::new(cat, None, 7, 0),
            painter,
        )
    });
    cast[0].2.feed(300);
    let mut frames = Vec::new();
    for now in (300..6_300).step_by(STEP as usize) {
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 + 20).unwrap();
        pm.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
        for (i, (cat, controls, motion, painter)) in cast.iter_mut().enumerate() {
            if i == 0 && now == 1_300 {
                assert!(motion.try_grab_fish(206. / ART_W, 112. / ART_H));
            }
            if i == 0 && (1_300..5_000).contains(&now) {
                // Swings over the head from right to left, then goes to the mouth.
                let t = (now - 1_300) as f32 / 3_700.;
                let (x, y) = if t < 0.8 {
                    let a = t / 0.8 * std::f32::consts::PI;
                    (114. + a.cos() * 88., 100. - a.sin() * 74.)
                } else {
                    let u = (t - 0.8) / 0.2;
                    (26. + u * 88., 100. - u * 24.)
                };
                motion.move_fish(x / ART_W, y / ART_H, now);
            }
            let scrolls = (1_000..2_600).contains(&now) || (3_600..5_000).contains(&now);
            if i == 1 && scrolls && now % 90 == 0 {
                controls.event(TapKind::Scroll, now);
            }
            controls.settle(now);
            let view = View {
                drag: false,
                buddy: 0,
                follow: true,
                place: Area::new(0, 0, ART_W as i32, ART_H as i32),
                mood: CatMood::BongoTyping,
                focused: false,
            };
            let pose = motion.step(controls, now, STEP as f32 / 1000., view);
            if (now - 300) % FRAME == 0 {
                painter.draw(cat, &CatOutfit::default(), pose, None);
                paste(&mut pm, &painter.pixels, i as f32 * w, 10.);
            }
        }
        if (now - 300) % FRAME == 0 {
            frames.push(pm);
        }
    }
    for t in [1_600, 2_800, 4_000] {
        frames[((t - 300) / FRAME) as usize]
            .save_png(format!("target/moments_{t}.png"))
            .unwrap();
    }
    save_gif("target/moments.gif", &frames, (FRAME / 10) as u16);

    // Every cat that sees a treat.
    let mut sheet = Pixmap::new(w as u32 * 3, h as u32 * 3).unwrap();
    sheet.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
    for (i, cat) in cats().iter().enumerate() {
        let pose = Pose {
            face: Face::Sparkle,
            mouth: 1.,
            blush: 0.85,
            ..Default::default()
        };
        let mut painter = Painter::new(w as u32, h as u32);
        painter.draw(&cat.id, &CatOutfit::default(), pose, None);
        let (x, y) = ((i % 3) as f32 * w, (i / 3) as f32 * h);
        paste(&mut sheet, &painter.pixels, x, y);
    }
    sheet.save_png("target/sparkle.png").unwrap();
}

/// Large cats on a plain background, to compare new drawings with.
fn render_reference() {
    const SCALE: f32 = 4.;
    let (w, h) = (ART_W * SCALE, ART_H * SCALE);
    let mut sheet = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
    sheet.fill(Color::from_rgba8(0xf4, 0xf1, 0xf8, 255));
    let shown = ["bongo_classic", "popcat", "smudge_table", "catjam"];
    for (i, cat) in shown.into_iter().enumerate() {
        let mut painter = Painter::new(w as u32, h as u32);
        painter.draw(cat, &CatOutfit::default(), Pose::default(), None);
        let (x, y) = ((i % 2) as f32 * w, (i / 2) as f32 * h);
        paste(&mut sheet, &painter.pixels, x, y);
    }
    sheet.save_png("target/reference.png").unwrap();

    // Every cat, then every piece of gear on the first cat.
    let all_cats = cats();
    let all_items = items();
    let plain = all_cats.iter().map(|c| (c.id.as_str(), CatOutfit::default()));
    let geared = all_items.iter().map(|item| {
        let mut gear = CatOutfit::default();
        let slot = match item.slot {
            GearSlot::Hat => &mut gear.hat,
            GearSlot::Glasses => &mut gear.glasses,
            GearSlot::Collar => &mut gear.collar,
            GearSlot::Prop => &mut gear.prop,
        };
        *slot = Some(item.id.clone());
        (DEFAULT_CAT_ID, gear)
    });
    let all: Vec<_> = plain.chain(geared).collect();
    const COLS: usize = 5;
    let (w, h) = (ART_W * 1.5, ART_H * 1.5);
    let rows = all.len().div_ceil(COLS);
    let mut sheet = Pixmap::new(w as u32 * COLS as u32, h as u32 * rows as u32).unwrap();
    sheet.fill(Color::from_rgba8(0xf4, 0xf1, 0xf8, 255));
    for (i, (cat, gear)) in all.iter().enumerate() {
        let mut painter = Painter::new(w as u32, h as u32);
        painter.draw(cat, gear, Pose::default(), None);
        let (x, y) = ((i % COLS) as f32 * w.floor(), (i / COLS) as f32 * h.floor());
        paste(&mut sheet, &painter.pixels, x, y);
    }
    sheet.save_png("target/gear.png").unwrap();
}

fn render_gamepad_preview(bold: &Font, regular: &Font) {
    const SCALE: f32 = 2.0;
    let cw = ART_W * SCALE;
    let ch = ART_H * SCALE;
    let cols = 4;
    let rows = 3;
    let pad = 24.0f32;
    let gap = 16.0f32;
    let card_w = cw + 24.0;
    let card_h = ch + 46.0;
    let header_h = 54.0f32;
    let w = (pad * 2.0 + cols as f32 * card_w + (cols - 1) as f32 * gap).round() as u32;
    let h = (pad * 2.0 + header_h + rows as f32 * card_h + (rows - 1) as f32 * gap).round() as u32;

    let mut sheet = Pixmap::new(w, h).unwrap();
    fill_rrect(&mut sheet, 0.0, 0.0, w as f32, h as f32, 24.0, BG);
    draw_text(
        &mut sheet,
        bold,
        "Xbox White Gamepad Preview",
        pad,
        pad,
        24.0,
        WHITE,
    );
    draw_text(
        &mut sheet,
        regular,
        "Tilted face-up Xbox controller: 1 analog stick + 4 ABXY buttons + keyboard swap",
        pad,
        pad + 30.0,
        14.0,
        MUTED,
    );

    let gp_idle = Pose {
        gamepad: 1.0,
        ..Default::default()
    };
    let cases: [(&str, &str, CatOutfit, Pose); 12] = [
        // Row 1: Cats holding the white Xbox controller
        (
            "bongo_classic",
            "Mochi (Idle)",
            outfit(["sprout", "", "", ""]),
            gp_idle,
        ),
        (
            "popcat",
            "Ginger (Idle)",
            outfit(["tangerine", "", "", ""]),
            gp_idle,
        ),
        (
            "smudge_table",
            "Shadow (Idle)",
            outfit(["wizard", "", "", ""]),
            gp_idle,
        ),
        (
            "catjam",
            "Oreo (Idle)",
            outfit(["headphones", "", "", ""]),
            gp_idle,
        ),
        // Row 2: Live inputs (Left stick + A/B/X/Y)
        (
            "bongo_classic",
            "Stick Up-Left + Y",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 1.0,
                stick: [-0.85, -0.75],
                buttons: 1 << 3,
                gp_paw_r: [-10.0, 4.0],
                squish: [0.0, -0.09],
                ..Default::default()
            },
        ),
        (
            "bongo_classic",
            "Stick Left + X",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 1.0,
                stick: [-1.0, 0.0],
                buttons: 1 << 2,
                gp_paw_r: [-17.0, 7.0],
                squish: [0.0, -0.09],
                ..Default::default()
            },
        ),
        (
            "bongo_classic",
            "Stick Right + B",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 1.0,
                stick: [1.0, 0.0],
                buttons: 1 << 1,
                gp_paw_r: [-3.5, 7.0],
                squish: [0.0, -0.09],
                ..Default::default()
            },
        ),
        (
            "bongo_classic",
            "Stick Down-Right + A",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 1.0,
                stick: [0.8, 0.8],
                buttons: 1 << 0,
                gp_paw_r: [-10.0, 10.5],
                squish: [0.0, -0.09],
                ..Default::default()
            },
        ),
        // Row 3: Swap transition (Stow keyboard -> Pull out Xbox controller)
        (
            "bongo_classic",
            "Swap 0% (Keyboard)",
            outfit(["sprout", "", "", ""]),
            Pose::default(),
        ),
        (
            "bongo_classic",
            "Swap 28% (Stow KB)",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 0.28,
                ..Default::default()
            },
        ),
        (
            "bongo_classic",
            "Swap 66% (Pull Out)",
            outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 0.66,
                ..Default::default()
            },
        ),
        (
            "bongo_classic",
            "Swap 100% (Ready!)",
            outfit(["sprout", "", "", ""]),
            gp_idle,
        ),
    ];

    for (i, (cat, label, gear, pose)) in cases.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = pad + col * (card_w + gap);
        let y = pad + header_h + row * (card_h + gap);
        card(&mut sheet, x, y, card_w, card_h, 16.0);

        let mut painter = Painter::new(cw as u32, ch as u32);
        painter.draw(cat, gear, *pose, None);
        paste(&mut sheet, &painter.pixels, x + 12.0, y + 6.0);

        let lw = measure(bold, label, 15.0);
        draw_text(
            &mut sheet,
            bold,
            label,
            x + (card_w - lw) * 0.5,
            y + ch + 14.0,
            15.0,
            PINK,
        );
    }

    sheet.save_png("target/gamepad_preview.png").unwrap();

    // Also render a large 4x closeup of Mochi on a light background for crisp pixel QA.
    let (lw, lh) = ((ART_W * 4.0) as u32, (ART_H * 4.0) as u32);
    let mut closeup = Pixmap::new(lw * 2, lh).unwrap();
    closeup.fill(Color::from_rgba8(0xf4, 0xf1, 0xf8, 255));
    for (i, pose) in [
        gp_idle,
        Pose {
            gamepad: 1.0,
            stick: [0.85, -0.6],
            buttons: (1 << 0) | (1 << 3),
            gp_paw_r: [-10.0, 6.5],
            squish: [0.0, -0.09],
            ..Default::default()
        },
    ]
    .into_iter()
    .enumerate()
    {
        let mut painter = Painter::new(lw, lh);
        painter.draw("bongo_classic", &CatOutfit::default(), pose, None);
        paste(&mut closeup, &painter.pixels, i as f32 * lw as f32, 0.0);
    }
    closeup.save_png("target/gamepad_closeup.png").unwrap();

    // 8-direction 360° spin proof sheet (every 45° around the full circle).
    let (sw, sh) = ((ART_W * 2.0) as u32, (ART_H * 2.0) as u32);
    let mut spin_sheet = Pixmap::new(sw * 4, sh * 2).unwrap();
    spin_sheet.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
    let dirs = [
        ("Up (0°)", 0.0f32, -1.0f32),
        ("Up-Right (45°)", 0.707, -0.707),
        ("Right (90°)", 1.0, 0.0),
        ("Down-Right (135°)", 0.707, 0.707),
        ("Down (180°)", 0.0, 1.0),
        ("Down-Left (225°)", -0.707, 0.707),
        ("Left (270°)", -1.0, 0.0),
        ("Up-Left (315°)", -0.707, -0.707),
    ];
    for (i, (label, sx, sy)) in dirs.iter().enumerate() {
        let mut painter = Painter::new(sw, sh);
        painter.draw(
            "bongo_classic",
            &outfit(["sprout", "", "", ""]),
            Pose {
                gamepad: 1.0,
                stick: [*sx, *sy],
                ..Default::default()
            },
            None,
        );
        let x = (i % 4) as f32 * sw as f32;
        let y = (i / 4) as f32 * sh as f32;
        paste(&mut spin_sheet, &painter.pixels, x, y);
        let lw = measure(bold, label, 14.0);
        draw_text(
            &mut spin_sheet,
            bold,
            label,
            x + (sw as f32 - lw) * 0.5,
            y + 10.0,
            14.0,
            PINK,
        );
    }
    spin_sheet.save_png("target/gamepad_360.png").unwrap();

    // Smooth animated GIF: stow KB -> pull out gamepad -> full 360° stick spin + Y/X/B/A taps -> back to KB.
    let (gw, gh) = ((ART_W * 2.0) as u32, (ART_H * 2.0) as u32);
    let mut frames = Vec::new();
    let mut painter = Painter::new(gw, gh);
    let outfit_sprout = outfit(["sprout", "", "", ""]);
    for frame in 0..90 {
        let t = frame as f32;
        let (gp, stick, buttons, gp_paw_r, squish_r) = if frame < 14 {
            // Stow KB -> pull out Xbox controller
            let u = t / 13.0;
            (u, [0., 0.], 0u8, [0., 0.], 0.)
        } else if frame < 68 {
            // Full smooth 360° spin (1.5 circles) while tapping Y -> B -> A -> X
            let u = (t - 14.0) / 54.0;
            let a = u * std::f32::consts::TAU * 1.5;
            let stick = [a.cos(), a.sin()];
            let step = (frame - 14) % 16;
            let (btn, paw, sq) = if step < 6 {
                match ((frame - 14) / 16) % 4 {
                    0 => (1 << 3, [-10.0, 3.5], -0.09),
                    1 => (1 << 1, [-3.5, 6.5], -0.09),
                    2 => (1 << 0, [-10.0, 10.0], -0.09),
                    _ => (1 << 2, [-17.5, 6.5], -0.09),
                }
            } else {
                (0, [0., 0.], 0.)
            };
            (1.0, stick, btn, paw, sq)
        } else if frame < 82 {
            // Stow Xbox controller -> pull KB back out
            let u = 1.0 - (t - 68.0) / 13.0;
            (u.clamp(0., 1.), [0., 0.], 0u8, [0., 0.], 0.)
        } else {
            (0.0, [0., 0.], 0u8, [0., 0.], 0.)
        };
        let pose = Pose {
            gamepad: gp,
            stick,
            buttons,
            gp_paw_r,
            squish: [0., squish_r],
            ..Default::default()
        };
        painter.draw("bongo_classic", &outfit_sprout, pose, None);
        let mut pm = Pixmap::new(gw, gh).unwrap();
        pm.fill(Color::from_rgba8(BG[0], BG[1], BG[2], 255));
        paste(&mut pm, &painter.pixels, 0., 0.);
        frames.push(pm);
    }
    save_gif("target/gamepad_spin.gif", &frames, 4);
}

fn render_app_icons() {
    let svg = include_str!("../assets/icon.svg");
    let tree = resvg::usvg::Tree::from_str(svg, &Default::default()).unwrap();
    for (size, out) in [(64u32, "assets/tray.png"), (256u32, "target/icon_256.png")] {
        let mut pm = Pixmap::new(size, size).unwrap();
        let s = size as f32 / 64.0;
        resvg::render(&tree, Transform::from_scale(s, s), &mut pm.as_mut());
        pm.save_png(out).unwrap();
    }
}

fn main() {
    let bold = load_font(include_bytes!("../assets/fonts/Fredoka-Bold.ttf"));
    let regular = load_font(include_bytes!("../assets/fonts/Fredoka-Medium.ttf"));
    match std::env::args().nth(1).as_deref() {
        Some("quirks") => {
            render_quirks(&bold, &regular);
            println!("Made target/quirks.gif");
            return;
        }
        Some("moments") => {
            render_moments();
            println!("Made target/moments.gif");
            return;
        }
        Some("reference") => {
            render_reference();
            println!("Made target/reference.png and target/gear.png");
            return;
        }
        Some("gamepad") => {
            render_gamepad_preview(&bold, &regular);
            println!(
                "Made target/gamepad_preview.png, target/gamepad_closeup.png, target/gamepad_360.png and target/gamepad_spin.gif"
            );
            return;
        }
        _ => {}
    }
    render_cats_poster(&bold, &regular);
    render_panel_preview();
    render_app_icons();
    render_demo(&bold, &regular);
    println!("Made docs/cats.png, docs/panel.png, docs/demo.gif and assets/tray.png");
}
