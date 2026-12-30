use crate::domain::types::CornerAnchor;
use crate::platform::Rect;

/// Prefer above, then below. Also consider either side and the edges of
/// other cats before accepting any overlap on a crowded desktop.
pub fn panel_origin(cat: Rect, area: Rect, width: i32, height: i32, others: &[Rect]) -> (i32, i32) {
    let x = (cat.left + cat.right - width) / 2;
    let y = (cat.top + cat.bottom - height) / 2;
    let mut xs = vec![x, area.left, area.right - width];
    let mut ys = vec![y, area.top, area.bottom - height];
    let cats = std::iter::once(&cat).chain(others.iter());
    for r in cats.clone() {
        xs.extend([r.right + 6, r.left - width - 6]);
        ys.extend([r.top - height - 6, r.bottom + 6]);
    }
    let preferred = [
        (x, cat.top - height - 6),
        (x, cat.bottom + 6),
        (cat.right + 6, y),
        (cat.left - width - 6, y),
    ];
    let candidates = xs.iter().flat_map(|&px| ys.iter().map(move |&py| (px, py)));
    preferred
        .into_iter()
        .chain(candidates)
        .map(|(px, py)| {
            (
                px.clamp(area.left, (area.right - width).max(area.left)),
                py.clamp(area.top, (area.bottom - height).max(area.top)),
            )
        })
        .min_by_key(|&(px, py)| {
            cats.clone()
                .map(|r| {
                    let w = ((px + width).min(r.right) - px.max(r.left)).max(0);
                    let h = ((py + height).min(r.bottom) - py.max(r.top)).max(0);
                    i64::from(w) * i64::from(h)
                })
                .sum::<i64>()
        })
        .unwrap_or((area.left, area.top))
}

/// Centers the break reminder above a cat, inside the usable area.
pub fn nudge_origin(cat: Rect, area: Rect, width: i32, height: i32) -> (i32, i32) {
    let x = (cat.left + cat.right - width) / 2;
    let y = cat.top - height - 8;
    (
        x.clamp(area.left + 8, (area.right - width - 8).max(area.left + 8)),
        y.clamp(area.top + 8, (area.bottom - height - 8).max(area.top + 8)),
    )
}

/// The direction from a cat to the cursor, up to 5 sideways and 4 up or down. It gets smaller
/// when the cursor is right at the cat.
pub fn eye_offset(cursor: (i32, i32), cat: Rect) -> (i8, i8) {
    let dx = (cursor.0 - (cat.left + cat.right) / 2) as f64;
    let dy = (cursor.1 - (cat.top + cat.bottom) / 2) as f64;
    let radius = dx.hypot(dy).max((cat.right - cat.left) as f64);
    (
        (5.0 * dx / radius).round() as i8,
        (4.0 * dy / radius).round() as i8,
    )
}

/// Where the cat's mouse starts on its pad for a cursor in this area: horizontal `-6..=6`,
/// vertical `-3..=3`. Not rounded, or a slow hand would move the mouse in jerks.
pub fn screen_mouse_offset(cursor: (i32, i32), area: Rect) -> (f32, f32) {
    let w = (area.right - area.left).max(1) as f64;
    let h = (area.bottom - area.top).max(1) as f64;
    let nx = ((cursor.0 - area.left) as f64 / w).clamp(0.0, 1.0) * 2.0 - 1.0;
    let ny = ((cursor.1 - area.top) as f64 / h).clamp(0.0, 1.0) * 2.0 - 1.0;
    ((nx * 6.0) as f32, (ny * 3.0) as f32)
}

/// Moves the cat's mouse as far as the hand moved the real one, up to the edge of the pad. It
/// does not depend on where the cursor is, so it goes on smoothly on the next monitor, and a hand
/// that turns back at the edge is seen at once.
pub fn slide_mouse(offset: (f32, f32), from: (i32, i32), to: (i32, i32), area: Rect) -> (f32, f32) {
    let w = (area.right - area.left).max(1) as f32;
    let h = (area.bottom - area.top).max(1) as f32;
    let dx = to.0.saturating_sub(from.0) as f32 / w * 12.0;
    let dy = to.1.saturating_sub(from.1) as f32 / h * 6.0;
    (
        (offset.0 + dx).clamp(-6.0, 6.0),
        (offset.1 + dy).clamp(-3.0, 3.0),
    )
}

/// Prefer the left side, then the right. Split the row when neither side fits.
pub fn aligned_positions(main: Rect, area: Rect, extras: usize) -> Vec<i32> {
    if extras == 0 {
        return vec![main.left];
    }
    let width = (main.right - main.left).max(1);
    let space = (area.right - area.left - width).max(0);
    let step = (width + 8).min(space / extras as i32);
    if step == 0 {
        return vec![area.left; extras + 1];
    }
    let left = ((main.left - area.left).max(0) / step) as usize;
    let right = ((area.right - main.right).max(0) / step) as usize;
    let before = if left >= extras {
        extras
    } else if right >= extras {
        0
    } else {
        left
    };
    let start = (main.left - before as i32 * step)
        .clamp(area.left, area.left + space - extras as i32 * step);
    (0..=before)
        .rev()
        .chain(before + 1..=extras)
        .map(|i| start + i as i32 * step)
        .collect()
}

pub fn compute_overlay_origin(
    work_area: Rect,
    window_size: (i32, i32),
    corner: CornerAnchor,
    margin_x: i32,
) -> (i32, i32) {
    let (w, h) = window_size;
    let x = match corner {
        CornerAnchor::BottomRight => work_area.right - w - margin_x,
        CornerAnchor::BottomLeft => work_area.left + margin_x,
    };
    let y = work_area.bottom - h;
    (x, y)
}

/// Returns a map of window label -> horizontal direction (-1 = buddy on left, +1 = buddy on right)
/// for any cat windows sitting within `max_gap` pixels of each other on roughly the same row.
pub fn compute_buddy_directions(rects: &[(String, Rect)], max_gap: i32) -> Vec<(String, i8)> {
    let mut out = Vec::with_capacity(rects.len());
    for (label, r) in rects {
        let mut dir: i8 = 0;
        let my_cx = (r.left + r.right) / 2;
        let my_cy = (r.top + r.bottom) / 2;
        let mut best_dist = i32::MAX;
        for (other_label, or) in rects {
            if other_label == label {
                continue;
            }
            let other_cy = (or.top + or.bottom) / 2;
            if (my_cy - other_cy).abs() > 54 {
                continue;
            }
            let gap = if or.left >= r.right {
                or.left - r.right
            } else if r.left >= or.right {
                r.left - or.right
            } else {
                0
            };
            if gap <= max_gap && gap < best_dist {
                best_dist = gap;
                let other_cx = (or.left + or.right) / 2;
                dir = if other_cx >= my_cx { 1 } else { -1 };
            }
        }
        out.push((label.clone(), dir));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_on_both_sides_without_stacking_at_the_screen_edge() {
        let area = Rect::new(-800, 0, 0, 600);
        let main = Rect::new(-450, 400, -302, 484);
        assert_eq!(
            aligned_positions(main, area, 3),
            vec![-450, -606, -762, -294]
        );
        assert_eq!(aligned_positions(main, area, 0), vec![-450]);
        let narrow = Rect::new(0, 0, 620, 600);
        let center = Rect::new(240, 400, 388, 484);
        let mut xs = aligned_positions(center, narrow, 3);
        xs.sort();
        assert_eq!(xs, vec![4, 160, 316, 472]);
    }

    #[test]
    fn gaze_points_in_opposite_directions_across_the_cursor() {
        let cursor = (0, 42);
        assert_eq!(eye_offset(cursor, Rect::new(-300, 0, -152, 84)), (5, 0));
        assert_eq!(eye_offset(cursor, Rect::new(152, 0, 300, 84)), (-5, 0));
    }

    #[test]
    fn panel_fits_beside_a_centered_cat_and_avoids_its_buddy() {
        let area = Rect::new(0, 0, 1366, 720);
        let cat = Rect::new(572, 300, 794, 426);
        let buddy = Rect::new(800, 300, 1022, 426);
        assert_eq!(panel_origin(cat, area, 362, 410, &[]), (800, 158));
        assert_eq!(panel_origin(cat, area, 362, 410, &[buddy]), (204, 158));
    }

    #[test]
    fn anchors_window_flush_above_taskbar_work_area_left_or_right() {
        let work_area = Rect::new(0, 0, 1920, 1032);
        assert_eq!(
            compute_overlay_origin(work_area, (380, 460), CornerAnchor::BottomRight, 12),
            (1528, 572)
        );
        assert_eq!(
            compute_overlay_origin(work_area, (380, 460), CornerAnchor::BottomLeft, 12),
            (12, 572)
        );
    }

    #[test]
    fn panel_stays_on_screen_above_or_below_the_cat() {
        let area = Rect::new(0, 0, 1920, 1040);
        assert_eq!(
            panel_origin(Rect::new(0, 0, 132, 84), area, 362, 410, &[]),
            (0, 90)
        );
    }

    #[test]
    fn maps_cursor_across_full_screen_into_balanced_mouse_offsets() {
        let area = Rect::new(0, 0, 1920, 1080);
        assert_eq!(screen_mouse_offset((0, 0), area), (-6., -3.));
        assert_eq!(screen_mouse_offset((960, 540), area), (0., 0.));
        assert_eq!(screen_mouse_offset((1920, 1080), area), (6., 3.));
    }

    #[test]
    fn detects_nearby_buddy_cats_for_mutual_gaze() {
        let left = Rect::new(100, 900, 248, 984);
        let right = Rect::new(260, 904, 408, 988);
        let far = Rect::new(900, 900, 1048, 984);
        let dirs = compute_buddy_directions(
            &[
                ("main".into(), right),
                ("cat-a".into(), left),
                ("cat-b".into(), far),
            ],
            48,
        );
        assert!(dirs.contains(&("cat-a".into(), 1)));
        assert!(dirs.contains(&("main".into(), -1)));
        assert!(dirs.contains(&("cat-b".into(), 0)));
    }
}
