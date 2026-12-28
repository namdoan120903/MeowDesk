use fontdue::{Font, FontSettings};
use meodesk::{
    art::{items, Painter, Pose},
    domain::{
        catalog::cats,
        engine::CompanionEngine,
        types::{CatOutfit, DailyStats, ProfileState, SmartFocusConsent},
    },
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
    println!("Generated docs/cats.png, docs/gear.png, docs/panel.png, assets/tray.png");
}
