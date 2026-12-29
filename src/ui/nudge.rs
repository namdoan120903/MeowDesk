//! The small break reminder.

use resvg::tiny_skia::Pixmap;

use super::{
    canvas::{bold, regular, Area, Canvas},
    theme::{Icon, BASE, MINT, MINT_DARK, MUTED, PINK, WHITE},
};
use crate::breaks::BREAK_EVERY_MINUTES;

pub const NUDGE_LOGICAL_W: f32 = 224.;
pub const NUDGE_LOGICAL_H: f32 = 54.;

pub fn render_break_nudge(dpi: f32) -> Pixmap {
    let size = (NUDGE_LOGICAL_W, NUDGE_LOGICAL_H);
    let mut canvas = Canvas::new(size, dpi.clamp(1., 3.));
    let frame = Area::new(0., 0., size.0, size.1).inset(1.);
    canvas.round_rect(frame, 16., BASE);
    canvas.outline(frame, 16., 1.5, PINK);
    canvas.round_rect(Area::new(12., 13., 28., 28.), 14., MINT_DARK);
    canvas.icon(Icon::Drop, MINT, (18., 19.), 16.);
    canvas.text("Stretch & drink water!", (48., 11.), bold(12.5, WHITE));
    let hint = format!("{BREAK_EVERY_MINUTES}m focused · Click to dismiss");
    canvas.text(&hint, (48., 29.), regular(10.5, MUTED));
    canvas.pixels
}
