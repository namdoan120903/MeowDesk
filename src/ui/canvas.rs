//! Drawing in logical pixels: shapes, text, icons, and cats.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use resvg::{
    tiny_skia::{
        Color, FillRule, GradientStop, IntRect, LineCap, LineJoin, LinearGradient, Mask, Paint,
        Path, PathBuilder, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Stroke, Transform,
    },
    usvg::Tree,
};

use super::theme::{Icon, Rgb, BASE};
use crate::{
    art::{Painter, Pose},
    domain::{catalog::DeskTheme, types::CatOutfit},
};

const MAX_CACHED_CATS: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// The same area with every side moved inwards.
    pub fn inset(self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2. * by, self.h - 2. * by)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// The shared part of two areas, or `None` when they do not touch.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0. && h > 0.).then_some(Self::new(x, y, w, h))
    }

    fn to_rect(self) -> Option<Rect> {
        Rect::from_xywh(self.x, self.y, self.w, self.h)
    }
}

#[derive(Clone, Copy)]
pub struct TextStyle {
    size: f32,
    bold: bool,
    color: Rgb,
}

pub const fn bold(size: f32, color: Rgb) -> TextStyle {
    TextStyle {
        size,
        bold: true,
        color,
    }
}

pub const fn regular(size: f32, color: Rgb) -> TextStyle {
    TextStyle {
        size,
        bold: false,
        color,
    }
}

/// A cat with everything that decides how it looks.
#[derive(Clone, Copy)]
pub struct Portrait<'a> {
    pub cat: &'a str,
    pub outfit: &'a CatOutfit,
    pub desk: Option<DeskTheme>,
    /// The right paw rests on the mouse instead of the keyboard.
    pub on_mouse: bool,
}

/// The place behind a cat.
#[derive(Clone, Copy)]
pub struct Backdrop {
    pub svg: &'static str,
    pub area: Area,
    pub view: Area,
    pub radius: f32,
    /// Text stands on the left side.
    pub shaded: bool,
}

pub struct Canvas {
    pub pixels: Pixmap,
    dpi: f32,
    clip: Option<Area>,
    regular: Font,
    bold: Font,
    icons: HashMap<(Icon, Rgb, u32, u32), Pixmap>,
    cats: HashMap<String, Pixmap>,
    mod_generation: u64,
    /// The key is the text of the picture, which is part of the program, and its size.
    scenes: HashMap<(*const u8, u32, u32), Pixmap>,
}

fn load_font(bytes: &[u8]) -> Font {
    Font::from_bytes(bytes, FontSettings::default()).expect("the embedded fonts are valid")
}

fn new_pixels((w, h): (f32, f32), dpi: f32) -> Pixmap {
    Pixmap::new((w * dpi).round() as u32, (h * dpi).round() as u32)
        .expect("a canvas is never empty")
}

impl Canvas {
    /// An empty canvas. The size is in logical pixels.
    pub fn new(size: (f32, f32), dpi: f32) -> Self {
        Self {
            pixels: new_pixels(size, dpi),
            dpi,
            clip: None,
            regular: load_font(include_bytes!("../../assets/fonts/Fredoka-Medium.ttf")),
            bold: load_font(include_bytes!("../../assets/fonts/Fredoka-Bold.ttf")),
            icons: HashMap::new(),
            cats: HashMap::new(),
            mod_generation: crate::mods::generation(),
            scenes: HashMap::new(),
        }
    }

    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    /// Clears the canvas and prepares it for another screen scale.
    pub fn reset(&mut self, size: (f32, f32), dpi: f32) {
        self.pixels = new_pixels(size, dpi);
        self.dpi = dpi;
        self.icons.clear();
        self.cats.clear();
        self.scenes.clear();
    }

    /// Limits everything drawn from now on to `area`.
    pub fn set_clip(&mut self, area: Option<Area>) {
        self.clip = area;
    }

    pub fn clip(&self) -> Option<Area> {
        self.clip
    }

    // Shapes

    pub fn rect(&mut self, area: Area, color: Rgb) {
        let visible = match self.clip {
            Some(clip) => area.intersect(clip),
            None => Some(area),
        };
        if let Some(rect) = visible.and_then(Area::to_rect) {
            let scale = self.scale();
            self.pixels.fill_rect(rect, &solid(color), scale, None);
        }
    }

    pub fn round_rect(&mut self, area: Area, radius: f32, color: Rgb) {
        self.fill(round_path(area, radius, radius), &solid(color));
    }

    pub fn outline(&mut self, area: Area, radius: f32, width: f32, color: Rgb) {
        let Some(path) = round_path(area, radius, radius) else {
            return;
        };
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let (scale, mask) = (self.scale(), self.mask());
        self.pixels
            .stroke_path(&path, &solid(color), &stroke, scale, mask.as_ref());
    }

    fn fill(&mut self, path: Option<Path>, paint: &Paint) {
        if let Some(path) = path {
            let (scale, mask) = (self.scale(), self.mask());
            self.pixels
                .fill_path(&path, paint, FillRule::Winding, scale, mask.as_ref());
        }
    }

    fn scale(&self) -> Transform {
        Transform::from_scale(self.dpi, self.dpi)
    }

    fn mask(&self) -> Option<Mask> {
        let path = PathBuilder::from_rect(self.clip?.to_rect()?);
        let mut mask = Mask::new(self.pixels.width(), self.pixels.height())?;
        mask.fill_path(&path, FillRule::Winding, false, self.scale());
        Some(mask)
    }

    // Pictures

    pub fn icon(&mut self, icon: Icon, color: Rgb, (x, y): (f32, f32), size: f32) {
        self.vector(icon, color, Area::new(x, y, size, size));
    }

    /// A picture of a place with round top corners. It fills `area`, and only the part in
    /// `view` is drawn.
    pub fn backdrop(&mut self, backdrop: Backdrop, opacity: f32) {
        let Backdrop {
            svg,
            area,
            view,
            radius,
            shaded,
        } = backdrop;
        let (w, h) = self.device_size(view);
        let (clip, dpi) = (self.clip_bounds(), self.dpi);
        let picture = self.scenes.entry((svg.as_ptr(), w, h)).or_insert_with(|| {
            let size = (area.w * dpi, area.h * dpi);
            let shift = ((area.x - view.x) * dpi, (area.y - view.y) * dpi);
            let mut picture = Pixmap::new(w, h).expect("a scene is never empty");
            draw_svg(svg, size, shift, &mut picture);
            let all = Area::new(0., 0., w as f32, h as f32);
            if shaded {
                shade_left(&mut picture, all);
            }
            if let (Some(path), Some(mut mask)) =
                (round_path(all, radius * dpi, 0.), Mask::new(w, h))
            {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                picture.apply_mask(&mask);
            }
            picture
        });
        let at = origin(view, dpi);
        blit_faded(&mut self.pixels, picture, at, clip, opacity);
    }

    fn vector(&mut self, icon: Icon, color: Rgb, area: Area) {
        let (w, h) = self.device_size(area);
        let clip = self.clip_bounds();
        let picture = self
            .icons
            .entry((icon, color, w, h))
            .or_insert_with(|| rasterize(&icon.svg(color), w, h));
        blit(&mut self.pixels, picture, origin(area, self.dpi), clip);
    }

    pub fn cat(&mut self, portrait: Portrait, area: Area) {
        self.faded_cat(portrait, area, 1.);
    }

    pub fn faded_cat(&mut self, portrait: Portrait, area: Area, opacity: f32) {
        let current = crate::mods::generation();
        if self.mod_generation != current {
            self.cats.clear();
            self.mod_generation = current;
        }
        let Portrait {
            cat,
            outfit,
            desk,
            on_mouse,
        } = portrait;
        let (w, h) = self.device_size(area);
        let clip = self.clip_bounds();
        let key = format!("{cat} {outfit:?} {desk:?} {on_mouse} {w}x{h}");
        if self.cats.len() >= MAX_CACHED_CATS && !self.cats.contains_key(&key) {
            self.cats.clear();
        }
        let picture = self.cats.entry(key).or_insert_with(|| {
            let mut painter = Painter::new(w, h);
            let mut pose = Pose::default();
            if on_mouse {
                (pose.travel, pose.travel_y) = (43., 5.);
            }
            painter.draw(cat, outfit, pose, desk);
            painter.pixels
        });
        let at = origin(area, self.dpi);
        blit_faded(&mut self.pixels, picture, at, clip, opacity);
    }

    fn device_size(&self, area: Area) -> (u32, u32) {
        let side = |v: f32| (v * self.dpi).round().max(1.) as u32;
        (side(area.w), side(area.h))
    }

    /// The visible part of the canvas in device pixels: left, top, right, bottom.
    fn clip_bounds(&self) -> [i32; 4] {
        let (w, h) = (self.pixels.width() as i32, self.pixels.height() as i32);
        self.clip.map_or([0, 0, w, h], |c| {
            let low = |v: f32| (v * self.dpi).floor().max(0.) as i32;
            let high = |v: f32| (v * self.dpi).ceil() as i32;
            [
                low(c.x),
                low(c.y),
                high(c.x + c.w).min(w),
                high(c.y + c.h).min(h),
            ]
        })
    }

    // Text

    fn font(&self, bold: bool) -> &Font {
        if bold {
            &self.bold
        } else {
            &self.regular
        }
    }

    pub fn measure(&self, text: &str, style: TextStyle) -> f32 {
        let font = self.font(style.bold);
        let size = style.size * self.dpi;
        let width: f32 = text
            .chars()
            .map(|c| font.metrics(c, size).advance_width)
            .sum();
        width / self.dpi
    }

    /// Cuts a text that is wider than `width` and ends it with "…".
    pub fn shorten(&self, text: &str, width: f32, style: TextStyle) -> String {
        if self.measure(text, style) <= width {
            return text.to_string();
        }
        let mut short = text.to_string();
        while short.pop().is_some() {
            let candidate = format!("{}…", short.trim_end());
            if self.measure(&candidate, style) <= width {
                return candidate;
            }
        }
        short
    }

    /// Draws text with its top left corner at `x`, `y`.
    pub fn text(&mut self, text: &str, (x, y): (f32, f32), style: TextStyle) {
        let [left, top, right, bottom] = self.clip_bounds();
        let size = style.size * self.dpi;
        let baseline = y * self.dpi + ascent(self.font(style.bold), size);
        let mut pen = x * self.dpi;

        let stride = self.pixels.width() as usize;
        let font = if style.bold {
            &self.bold
        } else {
            &self.regular
        };
        let data = self.pixels.data_mut();
        let [r, g, b] = style.color.map(|v| f32::from(v) / 255.);
        for c in text.chars() {
            let (metrics, bitmap) = font.rasterize(c, size);
            let x0 = (pen + metrics.xmin as f32).round() as i32;
            let y0 = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i32;
            pen += metrics.advance_width;
            for (i, &coverage) in bitmap.iter().enumerate() {
                let x = x0 + (i % metrics.width) as i32;
                let y = y0 + (i / metrics.width) as i32;
                if coverage == 0 || x < left || x >= right || y < top || y >= bottom {
                    continue;
                }
                let at = (y as usize * stride + x as usize) * 4;
                let alpha = f32::from(coverage) / 255.;
                // Pixels are premultiplied, so all four channels blend alike.
                for (out, ink) in data[at..at + 4].iter_mut().zip([r, g, b, 1.]) {
                    let mixed = ink * alpha + f32::from(*out) / 255. * (1. - alpha);
                    *out = (mixed.clamp(0., 1.) * 255.).round() as u8;
                }
            }
        }
    }

    /// Draws text centered on `x`, with its top at `y`.
    pub fn text_centered(&mut self, text: &str, (x, y): (f32, f32), style: TextStyle) {
        let width = self.measure(text, style);
        self.text(text, (x - width * 0.5, y), style);
    }

    /// Draws text at the left of an area, vertically centered.
    pub fn text_left(&mut self, text: &str, area: Area, style: TextStyle) {
        let size = style.size * self.dpi;
        let font = self.font(style.bold);
        let capital = font.metrics('H', size).height as f32;
        let baseline = (area.y + area.h * 0.5) * self.dpi + capital * 0.5;
        let top = (baseline - ascent(font, size)) / self.dpi;
        self.text(text, (area.x, top), style);
    }

    /// Draws text in the middle of an area.
    pub fn label(&mut self, text: &str, area: Area, style: TextStyle) {
        let x = area.x + (area.w - self.measure(text, style)) * 0.5;
        self.text_left(text, Area { x, ..area }, style);
    }
}

fn solid([r, g, b]: Rgb) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

fn ascent(font: &Font, size: f32) -> f32 {
    font.horizontal_line_metrics(size)
        .map_or(size * 0.8, |m| m.ascent)
}

fn round_path(area: Area, top: f32, bottom: f32) -> Option<Path> {
    /// How far the control points of a quarter circle are from its ends.
    const CURVE: f32 = 0.552_284_8;
    let Area { x, y, w, h } = area;
    let (right, low) = (x + w, y + h);
    let limit = (w * 0.5).min(h * 0.5).max(0.);
    let (t, b) = (top.min(limit), bottom.min(limit));
    let (tk, bk) = (t * CURVE, b * CURVE);
    let mut path = PathBuilder::new();
    path.move_to(x + t, y);
    path.line_to(right - t, y);
    path.cubic_to(right - t + tk, y, right, y + t - tk, right, y + t);
    path.line_to(right, low - b);
    path.cubic_to(right, low - b + bk, right - b + bk, low, right - b, low);
    path.line_to(x + b, low);
    path.cubic_to(x + b - bk, low, x, low - b + bk, x, low - b);
    path.line_to(x, y + t);
    path.cubic_to(x, y + t - tk, x + t - tk, y, x + t, y);
    path.close();
    path.finish()
}

fn rasterize(svg: &str, w: u32, h: u32) -> Pixmap {
    let mut picture = Pixmap::new(w, h).expect("an icon is never empty");
    draw_svg(svg, (w as f32, h as f32), (0., 0.), &mut picture);
    picture
}

fn draw_svg(svg: &str, (w, h): (f32, f32), (x, y): (f32, f32), target: &mut Pixmap) {
    let tree = Tree::from_str(svg, &Default::default()).expect("the embedded pictures are valid");
    let size = tree.size();
    let scale = Transform::from_scale(w / size.width(), h / size.height());
    resvg::render(&tree, scale.post_translate(x, y), &mut target.as_mut());
}

/// Makes the left side darker, for the text on it.
fn shade_left(picture: &mut Pixmap, all: Area) {
    let [r, g, b] = BASE;
    let stop = |at, alpha| GradientStop::new(at, Color::from_rgba8(r, g, b, alpha));
    let shader = LinearGradient::new(
        Point::from_xy(0., 0.),
        Point::from_xy(all.w, 0.),
        vec![stop(0., 145), stop(0.3, 115), stop(0.44, 0)],
        SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(shader), Some(rect)) = (shader, all.to_rect()) {
        let paint = Paint {
            shader,
            ..Default::default()
        };
        picture.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn origin(area: Area, dpi: f32) -> (i32, i32) {
    ((area.x * dpi).round() as i32, (area.y * dpi).round() as i32)
}

/// Copies the part of `source` that is inside the clip bounds.
fn blit(target: &mut Pixmap, source: &Pixmap, at: (i32, i32), clip: [i32; 4]) {
    blit_faded(target, source, at, clip, 1.);
}

fn blit_faded(
    target: &mut Pixmap,
    source: &Pixmap,
    (x, y): (i32, i32),
    [left, top, right, bottom]: [i32; 4],
    opacity: f32,
) {
    let (x0, y0) = ((left - x).max(0), (top - y).max(0));
    let w = (right - x).min(source.width() as i32) - x0;
    let h = (bottom - y).min(source.height() as i32) - y0;
    if w <= 0 || h <= 0 {
        return;
    }
    let visible = IntRect::from_xywh(x0, y0, w as u32, h as u32);
    if let Some(part) = visible.and_then(|r| source.clone_rect(r)) {
        target.draw_pixmap(
            x + x0,
            y + y0,
            part.as_ref(),
            &PixmapPaint {
                opacity,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }
}
