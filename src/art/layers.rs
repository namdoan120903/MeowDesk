//! Turns the embedded drawings into pixels and keeps the results.

use std::collections::HashMap;

use resvg::{
    tiny_skia::{FilterQuality, IntRect, Pixmap, PixmapPaint, Transform},
    usvg::Tree,
};

use super::{ART_H, ART_W};

/// The drawings as pairs of id and SVG, sorted by id. The build script writes this list.
pub(super) const ART: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// Moving layers are rasterized at eighth-pixel steps, finer than the eye can follow.
const PHASES: i32 = 8;
const MAX_PHASE_BYTES: usize = 512 * 1024;
/// Enough for one cat with all its gear, faces, effects, desk and gamepad layers.
const MAX_SPRITES: usize = 56;

/// A drawing at its resting place, cropped to its visible part.
struct Sprite {
    index: usize,
    left: i32,
    top: i32,
    picture: Pixmap,
    tree: Tree,
}

/// A turn and stretch around `pivot`, followed by a move by `shift`. All in art units.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub pivot: (f32, f32),
    pub shift: (f32, f32),
    pub angle: f32,
    pub scale: (f32, f32),
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            pivot: (0., 0.),
            shift: (0., 0.),
            angle: 0.,
            scale: (1., 1.),
        }
    }
}

pub(super) struct Layers {
    width: u32,
    height: u32,
    /// Pixels in one art unit.
    scale: f32,
    /// Cached sprites, or `None` when a drawing is missing or empty, so lookups never re-parse.
    sprites: HashMap<String, Option<Sprite>>,
    /// Rasterized moving layers, keyed by art index and subpixel offset.
    phases: HashMap<(usize, i32, i32), Pixmap>,
    phase_bytes: usize,
    /// Generation of `crate::mods` when the current cache was populated.
    mod_generation: u64,
}

impl Layers {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            scale: (width as f32 / ART_W).min(height as f32 / ART_H),
            sprites: HashMap::new(),
            phases: HashMap::new(),
            phase_bytes: 0,
            mod_generation: crate::mods::generation(),
        }
    }

    /// Drops cached sprites and subpixel phases if user mods were reloaded.
    pub fn sync_mods(&mut self) -> bool {
        let current = crate::mods::generation();
        if self.mod_generation == current {
            return false;
        }
        self.sprites.clear();
        self.phases.clear();
        self.phase_bytes = 0;
        self.mod_generation = current;
        true
    }

    /// The top left corner of the art. It stands in the middle, at the bottom.
    fn origin(&self) -> (f32, f32) {
        (
            (self.width as f32 - ART_W * self.scale) * 0.5,
            self.height as f32 - ART_H * self.scale,
        )
    }

    pub fn shift(&self, x: f32, y: f32) -> Transform {
        Transform::from_translate(x * self.scale, y * self.scale)
    }

    pub fn place(&self, placement: Placement) -> Transform {
        let Placement {
            pivot,
            shift,
            angle,
            scale,
        } = placement;
        let s = self.scale;
        let x = pivot.0 + (self.width as f32 / s - ART_W) * 0.5;
        let y = pivot.1 + self.height as f32 / s - ART_H;
        let (sin, cos) = angle.to_radians().sin_cos();
        let (a, b, c, d) = (cos * scale.0, sin * scale.0, -sin * scale.1, cos * scale.1);
        Transform::from_row(
            a,
            b,
            c,
            d,
            (shift.0 + x - a * x - c * y) * s,
            (shift.1 + y - b * x - d * y) * s,
        )
    }

    /// Draws one layer. An unknown id draws nothing, because a save file can name gear that
    /// this version does not have.
    pub fn draw(&mut self, target: &mut Pixmap, id: &str, transform: Transform, opacity: f32) {
        if !self.sprites.contains_key(id) {
            let sprite = self.rasterize(id);
            if self.sprites.len() >= MAX_SPRITES {
                self.sprites.clear();
            }
            self.sprites.insert(id.into(), sprite);
        }
        let Some(sprite) = self.sprites[id].as_ref() else {
            return;
        };
        // tiny-skia moves pictures by whole pixels only, unless it blurs them.
        let is_fractional = transform.tx.fract() != 0. || transform.ty.fract() != 0.;
        if opacity == 1. && transform.is_translate() && is_fractional {
            self.draw_between_pixels(target, id, transform);
            return;
        }
        let paint = PixmapPaint {
            opacity,
            quality: if transform.is_identity() {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            ..Default::default()
        };
        let picture = sprite.picture.as_ref();
        target.draw_pixmap(sprite.left, sprite.top, picture, &paint, transform, None);
    }

    /// Rasterizes the original paths at their fractional offset, and reuses the result.
    fn draw_between_pixels(&mut self, target: &mut Pixmap, id: &str, transform: Transform) {
        let (origin_x, origin_y) = self.origin();
        let Some(sprite) = self.sprites[id].as_ref() else {
            return;
        };
        let steps = |offset: f32| (offset * PHASES as f32).round() as i32;
        let (x, y) = (steps(transform.tx), steps(transform.ty));
        let (phase_x, phase_y) = (x.rem_euclid(PHASES), y.rem_euclid(PHASES));
        let key = (sprite.index, phase_x, phase_y);
        if !self.phases.contains_key(&key) {
            let (w, h) = (sprite.picture.width() + 1, sprite.picture.height() + 1);
            let mut picture = Pixmap::new(w, h).expect("a sprite is never empty");
            let step = 1. / PHASES as f32;
            let at = Transform::from_row(
                self.scale,
                0.,
                0.,
                self.scale,
                origin_x - sprite.left as f32 + phase_x as f32 * step,
                origin_y - sprite.top as f32 + phase_y as f32 * step,
            );
            resvg::render(&sprite.tree, at, &mut picture.as_mut());
            if self.phase_bytes + picture.data().len() > MAX_PHASE_BYTES {
                self.phases.clear();
                self.phase_bytes = 0;
            }
            self.phase_bytes += picture.data().len();
            self.phases.insert(key, picture);
        }
        target.draw_pixmap(
            sprite.left + x.div_euclid(PHASES),
            sprite.top + y.div_euclid(PHASES),
            self.phases[&key].as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    /// Whether an embedded or mod drawing exists for `id`.
    pub fn has(&self, id: &str) -> bool {
        self.sprites
            .get(id)
            .map_or_else(|| has_art(id), Option::is_some)
    }

    /// Returns `None` when there is no such drawing, or when nothing of it is visible.
    fn rasterize(&self, id: &str) -> Option<Sprite> {
        let mods = crate::mods::registry();
        let (index, svg) = if let Some((custom_index, svg)) = mods.art(id) {
            (ART.len() + custom_index, svg)
        } else {
            let index = ART.binary_search_by_key(&id, |art| art.0).ok()?;
            (index, ART[index].1)
        };
        let tree = Tree::from_str(svg, &Default::default()).ok()?;
        let mut full = Pixmap::new(self.width, self.height).expect("a window is never empty");
        let (x, y) = self.origin();
        let at = Transform::from_row(self.scale, 0., 0., self.scale, x, y);
        resvg::render(&tree, at, &mut full.as_mut());
        let bounds = visible_bounds(&full)?;
        let picture = full.clone_rect(bounds).expect("the bounds are inside");
        Some(Sprite {
            index,
            left: bounds.left(),
            top: bounds.top(),
            picture,
            tree,
        })
    }
}

/// Checks whether an SVG exists in user mods or embedded assets.
fn has_art(id: &str) -> bool {
    crate::mods::registry().art(id).is_some()
        || ART.binary_search_by_key(&id, |art| art.0).is_ok()
}

/// The visible part with a margin of one pixel, or `None` when the picture is empty.
fn visible_bounds(picture: &Pixmap) -> Option<IntRect> {
    let (width, height) = (picture.width(), picture.height());
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (i, color) in picture.pixels().iter().enumerate() {
        if color.alpha() > 0 {
            let (x, y) = (i as u32 % width, i as u32 / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }
    if left > right {
        return None;
    }
    let (left, top) = (left.saturating_sub(1), top.saturating_sub(1));
    let (right, bottom) = ((right + 1).min(width - 1), (bottom + 1).min(height - 1));
    IntRect::from_xywh(left as i32, top as i32, right - left + 1, bottom - top + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::tiny_skia::Color;

    #[test]
    fn everything_one_cat_needs_fits_in_the_cache() {
        let count = |dir: &str| ART.iter().filter(|art| art.0.starts_with(dir)).count();
        let gear = 4;
        let needed =
            count("bongo_classic/") + count("desk/") + count("gamepad/") + count("vfx/") + gear;
        assert!(needed <= MAX_SPRITES, "{needed}");
    }

    #[test]
    fn every_drawing_is_visible() {
        let mut layers = Layers::new(222, 124);
        let mut picture = Pixmap::new(222, 124).unwrap();
        for &(id, _) in ART {
            picture.fill(Color::TRANSPARENT);
            layers.draw(&mut picture, id, Transform::identity(), 1.);
            assert!(picture.pixels().iter().any(|c| c.alpha() > 0), "{id}");
        }
    }

    #[test]
    fn small_moves_shift_the_picture_smoothly() {
        for id in ["desk/mouse0", "bongo_classic/paw_r", "bongo_classic/eyes"] {
            let mut layers = Layers::new(278, 158);
            let mut picture = Pixmap::new(278, 158).unwrap();
            let mut previous = None;
            for eighth in 0..=8 {
                let dx = eighth as f32 / 8.;
                picture.fill(Color::TRANSPARENT);
                layers.draw(&mut picture, id, Transform::from_translate(dx, 0.), 1.);
                let (mut mass, mut weighted) = (0., 0.);
                for (n, pixel) in picture.pixels().iter().enumerate() {
                    let alpha = f64::from(pixel.alpha());
                    mass += alpha;
                    weighted += alpha * (n % 278) as f64;
                }
                let center = weighted / mass;
                if let Some(x) = previous.replace(center) {
                    let step: f64 = center - x;
                    assert!((0.04..0.21).contains(&step), "{id} {dx} step {step}");
                }
            }
        }
    }

    #[test]
    fn cached_moving_layers_match_direct_rendering() {
        let (w, h) = (278, 158);
        let mut layers = Layers::new(w, h);
        let mut picture = Pixmap::new(w, h).unwrap();
        let (s, (ox, oy)) = (layers.scale, layers.origin());
        let moving = ["/mouse0", "/mouse1", "/paw_r", "/eyes", "/sleepy_eyes"];
        for (id, svg) in ART {
            if !moving.iter().any(|part| id.ends_with(part)) {
                continue;
            }
            let tree = Tree::from_str(svg, &Default::default()).unwrap();
            for (tx, ty) in [(0.125, 0.), (-6.625, -3.5), (7.875, 2.25), (43.375, 5.625)] {
                picture.fill(Color::TRANSPARENT);
                layers.draw(&mut picture, id, Transform::from_translate(tx, ty), 1.);
                let mut direct = Pixmap::new(w, h).unwrap();
                resvg::render(
                    &tree,
                    Transform::from_row(s, 0., 0., s, ox + tx, oy + ty),
                    &mut direct.as_mut(),
                );
                let pairs = picture.data().iter().zip(direct.data());
                let changed = pairs.filter(|(a, b)| a.abs_diff(**b) > 4).count();
                assert!(
                    changed <= 40,
                    "{id} at {tx},{ty}: {changed} channels differ"
                );
            }
        }
        assert!(layers.phase_bytes <= MAX_PHASE_BYTES);
    }
}
