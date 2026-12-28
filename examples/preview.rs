use meodesk::{
    art::{Painter, Pose},
    domain::{catalog::cats, types::CatOutfit},
};
use resvg::tiny_skia::*;
fn main() {
    let mut sheet = Pixmap::new(1332, 744).unwrap();
    sheet.fill(Color::from_rgba8(24, 24, 27, 255));
    let gear = [
        ("tangerine", "bluelight", "bell", "coffee"),
        ("bearears", "", "bowtie", "plant"),
        ("headphones", "pixel", "", "boba"),
        ("wizard", "monocle", "", "book"),
        ("frog", "heart", "", "duck"),
        ("chef", "shades", "", "yarn"),
        ("", "", "bib", ""),
        ("", "", "scarf", "coffee"),
        ("", "", "bowtie", "crt"),
    ];
    for (i, c) in cats().iter().enumerate() {
        let mut painter = Painter::new(2.);
        let (hat, glasses, collar, prop) = gear[i % gear.len()];
        let opt = |s: &str| if s.is_empty() { None } else { Some(s.to_string()) };
        let outfit = CatOutfit {
            hat: opt(hat),
            glasses: opt(glasses),
            collar: opt(collar),
            prop: opt(prop),
        };
        painter.draw(&c.id, &outfit, Pose::default());
        sheet.draw_pixmap(
            (i % 3) as i32 * 444,
            (i / 3) as i32 * 248,
            painter.pixels.as_ref(),
            &Default::default(),
            Transform::identity(),
            None,
        );
    }
    sheet.save_png("target/preview.png").unwrap()
}
