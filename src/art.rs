use crate::domain::types::CatOutfit;
use resvg::{tiny_skia::*, usvg};
use std::collections::HashMap;
const ART: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));
#[derive(serde::Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub slot: String,
    #[serde(rename = "minLevel")]
    pub level: u32,
    pub motion: Option<String>,
}
pub fn items() -> Vec<Item> {
    serde_json::from_str(include_str!("../assets/gear.json")).unwrap()
}
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub face: &'static str,
    pub keys: u8,
    pub click: bool,
    pub ears: [f32; 2],
    pub blush: f32,
    pub travel: f32,
    pub travel_y: f32,
    pub dx: f32,
    pub dy: f32,
    pub tail: f32,
    pub tail_scale: f32,
    pub lift: f32,
    pub look: f32,
    pub look_y: f32,
    pub rot: [f32; 2],
    pub squish: [f32; 2],
    pub paw_y: [f32; 2],
    pub key_y: [f32; 2],
    pub stretch: f32,
    pub compress: f32,
    pub purr: f32,
    pub mouth: f32,
    pub yawn: f32,
    pub blep: f32,
    pub hat_rot: f32,
    pub hat_scale: f32,
    pub hat_y: f32,
    pub petting: bool,
    pub asleep: bool,
    pub eating: bool,
    pub fish_visible: bool,
    pub fish_x: f32,
    pub fish_y: f32,
    pub fish_rot: f32,
    pub fish_scale: f32,
    pub vfx: f32,
}
// The torso and desk are unchanged across most mouse and typing frames.
struct Background {
    cat: String,
    desk: &'static str,
    gear: CatOutfit,
    pose: Pose,
    pixels: Vec<u8>,
}
pub struct Painter {
    background: Option<Background>,
    scale: f32,
    cache: HashMap<String, (i32, i32, Pixmap, usvg::Tree)>,
    pub pixels: Pixmap,
}
impl Painter {
    pub fn window(w: u32, h: u32) -> Self {
        Self {
            scale: (w as f32 / 222.).min(h as f32 / 124.),
            cache: HashMap::new(),
            background: None,
            pixels: Pixmap::new(w, h).unwrap(),
        }
    }
    pub fn new(scale: f32) -> Self {
        let scale = scale.clamp(0.5, 5.);
        Self {
            scale,
            cache: HashMap::new(),
            background: None,
            pixels: Pixmap::new((222. * scale).ceil() as u32, (124. * scale).ceil() as u32)
                .unwrap(),
        }
    }
    fn layer(&mut self, id: &str, tr: Transform, opacity: f32) {
        let s = self.scale;
        if !self.cache.contains_key(id) {
            let Ok(idx) = ART.binary_search_by_key(&id, |x| x.0) else {
                return;
            };
            let tree = usvg::Tree::from_str(ART[idx].1, &Default::default()).unwrap();
            let mut p = Pixmap::new(self.pixels.width(), self.pixels.height()).unwrap();
            let (ox, oy) = (
                (p.width() as f32 - 222. * s) * 0.5,
                p.height() as f32 - 124. * s,
            );
            resvg::render(
                &tree,
                Transform::from_row(s, 0., 0., s, ox, oy),
                &mut p.as_mut(),
            );
            let w = p.width();
            let (mut l, mut t, mut r, mut b) = (w, p.height(), 0, 0);
            for (i, c) in p.pixels().iter().enumerate() {
                if c.alpha() > 0 {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    l = l.min(x);
                    t = t.min(y);
                    r = r.max(x);
                    b = b.max(y);
                }
            }
            if l > r {
                return;
            }
            l = l.saturating_sub(1);
            t = t.saturating_sub(1);
            r = (r + 1).min(w - 1);
            b = (b + 1).min(p.height() - 1);
            let crop = p
                .clone_rect(IntRect::from_xywh(l as i32, t as i32, r - l + 1, b - t + 1).unwrap())
                .unwrap();
            if self.cache.len() >= 36 {
                self.cache.clear()
            }
            self.cache
                .insert(id.into(), (l as i32, t as i32, crop, tree));
        }
        let (l, t, p, tree) = &self.cache[id];
        // tiny-skia samples translation-only pixmaps at whole pixels. For moving
        // layers rasterize the original paths at their actual fractional offset.
        if opacity == 1. && tr.is_translate() && (tr.tx.fract() != 0. || tr.ty.fract() != 0.) {
            let ox = (self.pixels.width() as f32 - 222. * s) * 0.5;
            let oy = self.pixels.height() as f32 - 124. * s;
            resvg::render(
                tree,
                Transform::from_row(s, 0., 0., s, ox + tr.tx, oy + tr.ty),
                &mut self.pixels.as_mut(),
            );
            return;
        }
        self.pixels.draw_pixmap(
            *l,
            *t,
            p.as_ref(),
            &PixmapPaint {
                opacity,
                quality: if tr == Transform::identity() {
                    FilterQuality::Nearest
                } else {
                    FilterQuality::Bilinear
                },
                ..Default::default()
            },
            tr,
            None,
        );
    }
    pub fn draw(&mut self, cat: &str, o: &CatOutfit, p: Pose) {
        self.draw_with_desk(cat, o, p, None);
    }

    pub fn draw_with_desk(&mut self, cat: &str, o: &CatOutfit, p: Pose, desk_pref: Option<&str>) {
        let desk = crate::domain::catalog::desk_folder(cat, desk_pref);
        let s = self.scale;
        let width = self.pixels.width();
        let height = self.pixels.height();
        let at = |x: f32, y: f32, dx: f32, dy: f32, angle: f32, sx: f32, sy: f32| {
            let x = x + (width as f32 / s - 222.) * 0.5;
            let y = y + height as f32 / s - 124.;
            let (sn, cs) = angle.to_radians().sin_cos();
            let (a, b, c, d) = (cs * sx, sn * sx, -sn * sy, cs * sy);
            Transform::from_row(
                a,
                b,
                c,
                d,
                (dx + x - a * x - c * y) * s,
                (dy + y - b * x - d * y) * s,
            )
        };
        let shift = |x: f32, y: f32| Transform::from_translate(x * s, y * s);
        let id = Transform::identity();
        let still = Pose {
            dx: 0.,
            dy: 0.,
            travel: 0.,
            travel_y: 0.,
            click: false,
            keys: 0,
            key_y: [0.; 2],
            paw_y: [0.; 2],
            rot: [0.; 2],
            squish: [0.; 2],
            fish_visible: false,
            fish_x: 0.,
            fish_y: 0.,
            fish_rot: 0.,
            fish_scale: 0.,
            vfx: 0.,
            ..p
        };
        if let Some(bg) = self
            .background
            .as_ref()
            .filter(|bg| bg.cat == cat && bg.desk == desk && &bg.gear == o && bg.pose == still)
        {
            self.pixels.data_mut().copy_from_slice(&bg.pixels);
        } else {
            self.pixels.fill(Color::TRANSPARENT);
            let body = at(
                114.,
                106.,
                0.,
                p.lift + p.purr,
                0.,
                1. + p.stretch,
                1. + p.compress,
            );
            self.layer(
                &format!("{cat}/tail"),
                at(171., 91., 0., 0., p.tail, 1., 1. + p.tail_scale),
                1.,
            );
            let left = body.pre_concat(at(70., 45., 0., 0., p.ears[0], 1., 1.));
            let right = body.pre_concat(at(158., 45., 0., 0., p.ears[1], 1., 1.));
            self.layer(&format!("{cat}/ear_base_l"), left, 1.);
            self.layer(&format!("{cat}/ear_base_r"), right, 1.);
            self.layer(&format!("{cat}/coat"), body, 1.);
            self.layer(&format!("{cat}/ear_top_l"), left, 1.);
            self.layer(&format!("{cat}/ear_top_r"), right, 1.);
            self.layer(&format!("{cat}/outline"), body, 1.);
            if let Some(hat) = &o.hat {
                let dy = if cat == "loaf_bread" { 3. } else { 0. };
                self.layer(
                    &format!("hat/{hat}"),
                    body.pre_concat(at(
                        114.,
                        30.,
                        0.,
                        dy + p.hat_y,
                        p.hat_rot,
                        1. + p.hat_scale,
                        1. + p.hat_scale,
                    )),
                    1.,
                );
            }
            if cat != "smudge_table" || p.blush > 0.01 {
                self.layer(
                    &format!("{cat}/blush"),
                    body,
                    if cat == "smudge_table" { p.blush } else { 1. },
                );
            }
            self.layer(&format!("{cat}/whiskers"), body, 1.);
            let eyes = if p.face.is_empty() { "eyes" } else { p.face };
            let (look, look_y) = if matches!(eyes, "eyes" | "sleepy_eyes") {
                (p.look, p.look_y)
            } else {
                (0., 0.)
            };
            self.layer(
                &format!("{cat}/{eyes}"),
                body.pre_concat(shift(look, look_y)),
                1.,
            );
            if let Some(glasses) = &o.glasses {
                self.layer(&format!("glasses/{glasses}"), body, 1.)
            }
            let (mouth, v) = if p.mouth > 0.02 {
                ("open", p.mouth)
            } else if p.yawn > 0.02 {
                ("yawning", p.yawn)
            } else {
                ("tongue", p.blep)
            };
            if v > 0.02 {
                let (y, x0, y0, opacity) = match mouth {
                    "yawning" => (78., 0.7, 0.2, (v * 1.2).min(1.)),
                    "open" => (76., 0.76, 0.12, (v * 1.3).min(1.)),
                    _ => (76., 0.76, 0.12, (v * 1.2).min(0.95)),
                };
                self.layer(
                    &format!("{cat}/{mouth}"),
                    body.pre_concat(at(
                        114.,
                        y,
                        0.,
                        0.,
                        0.,
                        x0 + (1. - x0) * v,
                        y0 + (1. - y0) * v,
                    )),
                    opacity,
                )
            }
            self.layer(
                &format!("{cat}/smile"),
                body,
                if p.yawn > 0.2 {
                    (1. - p.yawn).max(0.25)
                } else {
                    1.
                },
            );
            if let Some(collar) = &o.collar {
                self.layer(&format!("collar/{collar}"), body, 1.);
            }
            self.layer(&format!("{desk}/base"), id, 1.);
            self.layer(&format!("{desk}/middle"), id, 1.);
            let bg = self.background.get_or_insert_with(|| Background {
                cat: cat.to_owned(),
                desk,
                gear: o.clone(),
                pose: still,
                pixels: vec![0; self.pixels.data().len()],
            });
            if bg.cat != cat {
                cat.clone_into(&mut bg.cat)
            }
            bg.desk = desk;
            if &bg.gear != o {
                bg.gear = o.clone()
            }
            bg.pose = still;
            bg.pixels.copy_from_slice(self.pixels.data());
        }
        self.layer(
            &format!("{desk}/{}", if p.keys & 1 != 0 { "left1" } else { "left0" }),
            shift(0., p.key_y[0]),
            1.,
        );
        self.layer(
            &format!("{desk}/{}", if p.keys & 2 != 0 { "right1" } else { "right0" }),
            shift(0., p.key_y[1]),
            1.,
        );
        self.layer(
            &format!("{desk}/{}", if p.click { "mouse1" } else { "mouse0" }),
            shift(p.dx, p.dy),
            1.,
        );
        self.layer(
            &format!("{cat}/paw_l"),
            at(62., 94., 0., p.paw_y[0], p.rot[0], 1., 1. + p.squish[0]),
            1.,
        );
        self.layer(
            &format!("{cat}/paw_r"),
            at(
                132.,
                94.,
                p.travel,
                p.travel_y + p.paw_y[1],
                p.rot[1],
                1.,
                1. + p.squish[1],
            ),
            1.,
        );
        if let Some(prop) = &o.prop {
            self.layer(&format!("prop/{prop}"), id, 1.)
        }
        // Interactive fish treat (falling on right, resting on ground, dragged by cursor, or chomping into mouth).
        // `vfx/fish` is centered at viewBox (114, 24) in 0..222 x 0..124 coordinates.
        if p.fish_visible && p.fish_scale > 0.04 {
            self.layer(
                "vfx/fish",
                at(
                    114.,
                    24.,
                    p.fish_x - 114.,
                    p.fish_y - 24.,
                    p.fish_rot,
                    p.fish_scale,
                    p.fish_scale,
                ),
                1.0,
            );
        }
        // Calm micro-VFX: 2 soft floating hearts on petting or after eating, 2 gentle "z Z" on sleep.
        if p.petting || p.eating {
            let p1 = (p.vfx * 0.45) % 1.0;
            let p2 = (p.vfx * 0.45 + 0.5) % 1.0;
            let a1 = (p1 * std::f32::consts::PI).sin() * 0.92;
            let a2 = (p2 * std::f32::consts::PI).sin() * 0.88;
            if a1 > 0.02 {
                self.layer(
                    "vfx/heart",
                    at(114., 24., 9. + (p1 * 5.).sin() * 1.6, -1. - p1 * 12., 0., 1.1, 1.1),
                    a1,
                );
            }
            if a2 > 0.02 {
                self.layer(
                    "vfx/heart",
                    at(114., 24., 23. + (p2 * 5.).cos() * 1.8, -5. - p2 * 11., 0., 1.35, 1.35),
                    a2,
                );
            }
        } else if p.asleep {
            let p1 = (p.vfx * 0.22) % 1.0;
            let p2 = (p.vfx * 0.22 + 0.48) % 1.0;
            let a1 = (p1 * std::f32::consts::PI).sin() * 0.88;
            let a2 = (p2 * std::f32::consts::PI).sin() * 0.88;
            if a1 > 0.02 {
                self.layer(
                    "vfx/z_pink",
                    at(114., 24., 25. + (p1 * 4.).sin() * 1.4, -3. - p1 * 12., 0., 0.72, 0.72),
                    a1,
                );
            }
            if a2 > 0.02 {
                self.layer(
                    "vfx/z_mint",
                    at(114., 24., 37. + (p2 * 4.).cos() * 1.6, -9. - p2 * 13., 0., 0.95, 0.95),
                    a2,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_mouse_and_paw_motion_changes_coverage() {
        for layer in ["desk/mouse0", "bongo_classic/paw_r", "bongo_classic/eyes"] {
            let mut r = Painter::window(278, 158);
            let mut prev = None;
            for dx in [0., 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.] {
                r.pixels.fill(Color::TRANSPARENT);
                r.layer(layer, Transform::from_translate(dx, 0.), 1.);
                let (mut mass, mut weighted) = (0., 0.);
                for (n, pixel) in r.pixels.pixels().iter().enumerate() {
                    let a = pixel.alpha() as f64;
                    mass += a;
                    weighted += a * (n % 278) as f64;
                }
                let center = weighted / mass;
                if let Some(x) = prev {
                    let step: f64 = center - x;
                    assert!((0.04..0.21).contains(&step), "{layer} {dx} step {step}");
                }
                prev = Some(center);
            }
        }
    }
    #[test]
    fn all_layers_visible() {
        let mut r = Painter::new(1.);
        for &(id, _) in ART {
            r.pixels.fill(Color::TRANSPARENT);
            r.layer(id, Transform::identity(), 1.);
            assert!(r.pixels.pixels().iter().any(|c| c.alpha() > 0), "{id}");
        }
        assert_eq!(items().len(), 34);
    }
    #[test]
    fn cache_matches_fresh_frames() {
        let mut r = Painter::window(278, 158);
        let mut o = CatOutfit::default();
        for (i, cat) in ["popcat", "popcat", "popcat", "popcat", "bongo_classic"]
            .iter()
            .enumerate()
        {
            if i == 2 {
                o.hat = Some("wizard".into())
            }
            let p = Pose {
                travel: i as f32 * 7.5,
                dx: i as f32,
                look: if i > 2 { 1. } else { 0. },
                ..Default::default()
            };
            r.draw(cat, &o, p);
            let mut fresh = Painter::window(278, 158);
            fresh.draw(cat, &o, p);
            assert!(r.pixels.data() == fresh.pixels.data())
        }
    }
    #[test]
    fn render_catalog() {
        for cat in crate::domain::catalog::cats() {
            let mut r = Painter::new(1.5);
            r.draw(&cat.id, &Default::default(), Pose::default());
            assert_eq!(r.pixels.pixels()[0].alpha(), 0);
            let idle = r.pixels.clone();
            r.draw(
                &cat.id,
                &Default::default(),
                Pose {
                    keys: 3,
                    ..Default::default()
                },
            );
            assert_ne!(idle.data(), r.pixels.data());
        }
    }
}
