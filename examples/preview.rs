use fontdue::{Font, FontSettings};
use meodesk::{
    art::{items, Painter, Pose},
    domain::{
        catalog::cats,
        engine::CompanionEngine,
        types::{CatMood, CatOutfit, DailyStats, ProfileState, SmartFocusConsent},
    },
    motion::{Controls, Motion, View},
    platform::{Rect as Area, TapKind},
    ui_panel::UiPanel,
};
use resvg::tiny_skia::*;

const BG: [u8; 4] = [0x1a, 0x17, 0x24, 255];
const CARD: [u8; 4] = [0x2a, 0x26, 0x38, 255];
const BORDER: [u8; 4] = [0x47, 0x40, 0x5c, 255];
const WHITE: [u8; 4] = [0xff, 0xf8, 0xff, 255];
const MUTED: [u8; 4] = [0xc3, 0xbb, 0xd3, 255];
const PINK: [u8; 4] = [0xff, 0xab, 0xc4, 255];
const LILAC: [u8; 4] = [0xc5, 0xb5, 0xff, 255];

fn load_font(bold: bool) -> Option<Font> {
    let bytes: &[u8] = if bold {
        include_bytes!("../assets/fonts/Fredoka-Bold.ttf")
    } else {
        include_bytes!("../assets/fonts/Fredoka-Medium.ttf")
    };
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

fn fill_rrect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: [u8; 4]) {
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
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_rrect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: [u8; 4]) {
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
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.5,
            ..Default::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn measure(font: &Option<Font>, text: &str, px: f32) -> f32 {
    let Some(f) = font else {
        return text.len() as f32 * px * 0.55;
    };
    text.chars().map(|c| f.metrics(c, px).advance_width).sum()
}

fn draw_text(pm: &mut Pixmap, font: &Option<Font>, text: &str, x: f32, y: f32, px: f32, rgba: [u8; 4]) {
    let Some(f) = font else { return };
    let ascent = f
        .horizontal_line_metrics(px)
        .map(|m| m.ascent)
        .unwrap_or(px * 0.8);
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
        let (m, bmp) = f.rasterize(ch, px);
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

fn render_cats_poster(bold: &Option<Font>, regular: &Option<Font>) {
    let cols = 3;
    let card_w = 276.0f32;
    let card_h = 200.0f32;
    let gap = 18.0f32;
    let pad = 28.0f32;
    let header_h = 56.0f32;
    let all = cats();
    let rows = (all.len() + cols - 1) / cols;
    let w = (pad * 2.0 + cols as f32 * card_w + (cols - 1) as f32 * gap).round() as u32;
    let h = (pad * 2.0 + header_h + rows as f32 * card_h + (rows - 1) as f32 * gap).round() as u32;

    let mut sheet = Pixmap::new(w, h).unwrap();
    fill_rrect(&mut sheet, 0.0, 0.0, w as f32, h as f32, 24.0, BG);

    draw_text(&mut sheet, bold, "Meet the 9 Desk Cats", pad, pad, 26.0, WHITE);
    draw_text(
        &mut sheet,
        regular,
        "Pick up to 4 buddies on your desktop at once",
        pad,
        pad + 32.0,
        15.0,
        MUTED,
    );

    let showcase_gear = [
        ("sprout", "", "", "coffee"),
        ("tangerine", "", "", ""),
        ("wizard", "", "", "book"),
        ("frog", "", "", "boba"),
        ("headphones", "pixel", "", "crt"),
        ("chef", "", "", "yarn"),
        ("bow", "", "bib", "plant"),
        ("beret", "round", "scarf", "coffee"),
        ("crown", "monocle", "bowtie", "duck"),
    ];

    for (i, cat) in all.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = pad + col * (card_w + gap);
        let y = pad + header_h + row * (card_h + gap);
        fill_rrect(&mut sheet, x, y, card_w, card_h, 18.0, CARD);
        stroke_rrect(&mut sheet, x + 0.5, y + 0.5, card_w - 1.0, card_h - 1.0, 18.0, BORDER);

        let (hat, glasses, collar, prop) = showcase_gear[i % showcase_gear.len()];
        let opt = |s: &str| if s.is_empty() { None } else { Some(s.to_string()) };
        let outfit = CatOutfit {
            hat: opt(hat),
            glasses: opt(glasses),
            collar: opt(collar),
            prop: opt(prop),
        };
        let mut painter = Painter::window(222, 124);
        painter.draw(&cat.id, &outfit, Pose::default());
        sheet.draw_pixmap(
            (x + (card_w - 222.0) * 0.5).round() as i32,
            (y + 14.0).round() as i32,
            painter.pixels.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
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
    sheet.save_png("target/preview.png").unwrap();
}

fn render_gear_poster(bold: &Option<Font>, regular: &Option<Font>) {
    let all_items = items();
    let cols = 6;
    let card_w = 148.0f32;
    let card_h = 116.0f32;
    let gap = 12.0f32;
    let pad = 26.0f32;
    let header_h = 54.0f32;

    let groups = [
        ("hat", "Hats (14)"),
        ("glasses", "Glasses (8)"),
        ("collar", "Collars (4)"),
        ("prop", "Desk Props (8)"),
    ];

    let mut total_h = pad * 2.0 + header_h;
    for (slot, _) in &groups {
        let count = all_items.iter().filter(|it| it.slot == *slot).count();
        let rows = (count + cols - 1) / cols;
        total_h += 32.0 + rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap + 18.0;
    }

    let w = (pad * 2.0 + cols as f32 * card_w + (cols - 1) as f32 * gap).round() as u32;
    let h = total_h.round() as u32;
    let mut sheet = Pixmap::new(w, h).unwrap();
    fill_rrect(&mut sheet, 0.0, 0.0, w as f32, h as f32, 24.0, BG);

    draw_text(&mut sheet, bold, "34 Mix-and-Match Accessories", pad, pad, 24.0, WHITE);
    draw_text(
        &mut sheet,
        regular,
        "Every item is pure vector SVG — zero external image bloat",
        pad,
        pad + 30.0,
        14.0,
        MUTED,
    );

    let mut y_cur = pad + header_h;
    for (slot, title) in groups {
        draw_text(&mut sheet, bold, title, pad, y_cur, 16.0, LILAC);
        y_cur += 28.0;

        let list: Vec<_> = all_items.iter().filter(|it| it.slot == slot).collect();
        let rows = (list.len() + cols - 1) / cols;
        for (i, item) in list.iter().enumerate() {
            let col = (i % cols) as f32;
            let row = (i / cols) as f32;
            let x = pad + col * (card_w + gap);
            let y = y_cur + row * (card_h + gap);
            fill_rrect(&mut sheet, x, y, card_w, card_h, 14.0, CARD);
            stroke_rrect(&mut sheet, x + 0.5, y + 0.5, card_w - 1.0, card_h - 1.0, 14.0, BORDER);

            let mut outfit = CatOutfit::default();
            match slot {
                "hat" => outfit.hat = Some(item.id.clone()),
                "glasses" => outfit.glasses = Some(item.id.clone()),
                "collar" => outfit.collar = Some(item.id.clone()),
                "prop" => outfit.prop = Some(item.id.clone()),
                _ => {}
            }
            let mut painter = Painter::window(132, 74);
            painter.draw("bongo_classic", &outfit, Pose::default());
            sheet.draw_pixmap(
                (x + (card_w - 132.0) * 0.5).round() as i32,
                (y + 10.0).round() as i32,
                painter.pixels.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );

            let lw = measure(regular, &item.name, 13.0);
            draw_text(
                &mut sheet,
                regular,
                &item.name,
                x + (card_w - lw) * 0.5,
                y + 89.0,
                13.0,
                WHITE,
            );
        }
        y_cur += rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap + 22.0;
    }

    sheet.save_png("docs/gear.png").unwrap();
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

    let mut engine = CompanionEngine::new(profile, today, cats());
    for _ in 0..12 {
        engine.record_pet("bongo_classic");
    }
    for _ in 0..5 {
        engine.record_pet("popcat");
    }
    for _ in 0..3 {
        engine.record_nap("bongo_classic");
    }
    for _ in 0..6 {
        engine.record_treat("bongo_classic");
    }
    for _ in 0..2 {
        engine.record_treat("popcat");
    }

    let mut ui = UiPanel::new(2.0);
    ui.render(&engine.snapshot());
    ui.pixels.save_png("docs/panel.png").unwrap();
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
                p.iter().zip(c).map(|(a, b)| (*a as i32 - b as i32).pow(2)).sum()
            };
            let best = (0..palette.len()).min_by_key(|&i| distance(&palette[i])).unwrap();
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
            .map(|i| if shown.get(i) == Some(&next[i]) { KEEP } else { next[i] })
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
    for (dx, dy) in [(0., 20.), (4.7, 15.8), (8., 23.), (11.4, 21.4), (8.2, 14.4), (14.4, 14.2)] {
        pb.line_to(x + dx, y + dy);
    }
    pb.close();
    let path = pb.finish().unwrap();
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color_rgba8(20, 16, 28, 255);
    let stroke = Stroke { width: 1.6, line_join: LineJoin::Round, ..Default::default() };
    pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Plays the real motion engine through a short script: typing, mouse, petting, napping.
fn render_demo(bold: &Option<Font>, regular: &Option<Font>) {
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
        ("popcat", "chef", "", ""),
        ("catjam", "tangerine", "shades", "boba"),
        ("bongo_classic", "sprout", "", "coffee"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (cat, hat, glasses, prop))| {
        let outfit = CatOutfit {
            hat: Some(hat.to_string()),
            glasses: (!glasses.is_empty()).then(|| glasses.to_string()),
            prop: (!prop.is_empty()).then(|| prop.to_string()),
            ..Default::default()
        };
        let x = 18.0 + i as f32 * 231.0;
        (*cat, outfit, x, Painter::window(222, 124), Motion::new(cat, Some(hat), 7 + i as u64, 0))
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
            Some((18.0 + 231.0 + 111.0 + (secs(PET) * 9.0).sin() * 46.0, CAT_Y + 44.0))
        } else {
            None
        };
        if t >= 300 && t < MOUSE && (t - 300) % 80 == 0 && typed < TEXT.len() {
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
                motion.hover((cx - *x) / 222.0, (cy - CAT_Y) / 124.0, now);
            }
            poses.push(motion.step(
                &controls,
                now,
                STEP as f32 / 1000.0,
                View {
                    rect: Area::new(0, 0, 222, 124),
                    drag: false,
                    buddy: 0,
                    follow: true,
                    mood: CatMood::ChillVibing,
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
        fill_rrect(&mut pm, 24.0, 56.0, W - 48.0, 44.0, 12.0, CARD);
        stroke_rrect(&mut pm, 24.5, 56.5, W - 49.0, 43.0, 12.0, BORDER);
        draw_text(&mut pm, regular, &TEXT[..typed], 40.0, 67.0, 18.0, WHITE);
        if t < MOUSE && t / 250 % 2 == 0 {
            let x = 41.0 + measure(regular, &TEXT[..typed], 18.0);
            fill_rrect(&mut pm, x, 67.0, 2.0, 22.0, 1.0, PINK);
        }
        for ((cat, outfit, x, painter, _), pose) in cast.iter_mut().zip(poses) {
            painter.draw(cat, outfit, pose);
            pm.draw_pixmap(
                *x as i32,
                CAT_Y as i32,
                painter.pixels.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        if let Some((x, y)) = cursor {
            draw_cursor(&mut pm, x, y);
        }
        frames.push(pm);
    }
    // Stills for checking the script without a GIF viewer.
    for (name, t) in [("type", 1_500), ("mouse", 4_300), ("pet", 7_200), ("nap", 10_200)] {
        frames[(t / FRAME) as usize].save_png(format!("target/demo_{name}.png")).unwrap();
    }
    save_gif("docs/demo.gif", &frames, (FRAME / 10) as u16);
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
    let bold = load_font(true);
    let regular = load_font(false);
    render_cats_poster(&bold, &regular);
    render_gear_poster(&bold, &regular);
    render_panel_preview();
    render_app_icons();
    render_demo(&bold, &regular);
    println!("Generated docs/cats.png, docs/gear.png, docs/panel.png, docs/demo.gif, assets/tray.png");
}
