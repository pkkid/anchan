//! Snapping: Shift constraints (15 degree angles, squares and circles), Alt from the center,
//! and edge snapping to the image.
//!
//! Every function returns valid [`Point`]s: results are clamped into core's geometry bounds,
//! so a constraint applied near the edge of the coordinate space never fails.

use shade_core::geometry::MAX_COORD;
use shade_core::{Point, Rect};

use crate::display::{Guide, GuideKind};

/// The angle step Shift snaps lines and arrows to, in degrees.
pub const ANGLE_STEP_DEGREES: f64 = 15.0;

/// How close, in screen pixels, a point must come to an image edge to snap to it.
pub const EDGE_SNAP_PX: f64 = 8.0;

/// The point `(x, y)` clamped into core's bounds; NaN becomes 0.
pub fn clamped(x: f64, y: f64) -> Point {
    let c = |v: f64| {
        if v.is_nan() {
            0.0
        } else {
            v.clamp(-MAX_COORD, MAX_COORD)
        }
    };
    Point::new(c(x), c(y)).unwrap_or(Point::ZERO)
}

/// `to` moved so the line from `from` points along the nearest multiple of `step_degrees`,
/// keeping its length (Shift on a line or arrow end). A zero-length line or a step that is not
/// positive and finite leaves `to` alone.
pub fn snap_angle(from: Point, to: Point, step_degrees: f64) -> Point {
    let (dx, dy) = (to.x() - from.x(), to.y() - from.y());
    let len = dx.hypot(dy);
    if len <= 0.0 || !step_degrees.is_finite() || step_degrees <= 0.0 {
        return to;
    }
    let step = step_degrees.to_radians();
    let angle = (dy.atan2(dx) / step).round() * step;
    let (sin, cos) = angle.sin_cos();
    let (mut x, mut y) = (cos * len, sin * len);
    // Exact axes, so 0, 90, 180 and 270 degrees come out with no float dust.
    if x.abs() < len * 1e-12 {
        x = 0.0;
    }
    if y.abs() < len * 1e-12 {
        y = 0.0;
    }
    clamped(from.x() + x, from.y() + y)
}

/// `to` moved so the box from `anchor` is square (Shift on a rectangle, oval or hide): the
/// longer side wins and each side keeps its direction.
pub fn snap_square(anchor: Point, to: Point) -> Point {
    let (dx, dy) = (to.x() - anchor.x(), to.y() - anchor.y());
    let side = dx.abs().max(dy.abs());
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    clamped(anchor.x() + sign(dx) * side, anchor.y() + sign(dy) * side)
}

/// The box a drag from `anchor` to `to` spans, with Shift (`square`) and Alt (`centered`, so
/// `anchor` is the center) applied.
pub fn drag_rect(anchor: Point, to: Point, square: bool, centered: bool) -> Rect {
    let to = if square { snap_square(anchor, to) } else { to };
    let from = if centered {
        clamped(2.0 * anchor.x() - to.x(), 2.0 * anchor.y() - to.y())
    } else {
        anchor
    };
    crate::hit::rect_of(
        from.x().min(to.x()),
        from.y().min(to.y()),
        (from.x() - to.x()).abs(),
        (from.y() - to.y()).abs(),
    )
}

/// Snaps `p` to the edges and center lines of `image` when within `distance` document pixels,
/// and returns the guides to draw for each axis that snapped.
pub fn snap_point_to_edges(p: Point, image: Rect, distance: f64) -> (Point, Vec<Guide>) {
    let mut guides = Vec::new();
    let x = snap_axis(p.x(), &x_lines(image), distance);
    let y = snap_axis(p.y(), &y_lines(image), distance);
    if let Some(x) = x {
        guides.push(vertical(x, image));
    }
    if let Some(y) = y {
        guides.push(horizontal(y, image));
    }
    (clamped(x.unwrap_or(p.x()), y.unwrap_or(p.y())), guides)
}

/// The offset that snaps a moving box `r` to the edges and center lines of `image`: whichever
/// of its left, center and right (top, middle and bottom) lies closest to a line, within
/// `distance`. Returns `(dx, dy)` and the guides.
pub fn snap_rect_to_edges(r: Rect, image: Rect, distance: f64) -> (f64, f64, Vec<Guide>) {
    let mut guides = Vec::new();
    let xs = [r.x(), r.x() + r.width() / 2.0, r.right()];
    let ys = [r.y(), r.y() + r.height() / 2.0, r.bottom()];
    let dx = best_offset(&xs, &x_lines(image), distance);
    let dy = best_offset(&ys, &y_lines(image), distance);
    if let Some((line, _)) = dx {
        guides.push(vertical(line, image));
    }
    if let Some((line, _)) = dy {
        guides.push(horizontal(line, image));
    }
    (
        dx.map_or(0.0, |(_, d)| d),
        dy.map_or(0.0, |(_, d)| d),
        guides,
    )
}

fn x_lines(r: Rect) -> [f64; 3] {
    [r.x(), r.x() + r.width() / 2.0, r.right()]
}

fn y_lines(r: Rect) -> [f64; 3] {
    [r.y(), r.y() + r.height() / 2.0, r.bottom()]
}

/// The nearest line to `v` within `distance`.
fn snap_axis(v: f64, lines: &[f64], distance: f64) -> Option<f64> {
    best_offset(&[v], lines, distance).map(|(line, _)| line)
}

/// The smallest move that puts one of `values` on one of `lines`, within `distance`:
/// `(line, offset)`.
fn best_offset(values: &[f64], lines: &[f64], distance: f64) -> Option<(f64, f64)> {
    if distance.is_nan() || distance < 0.0 {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    for &line in lines {
        for &v in values {
            let d = line - v;
            if d.abs() <= distance && best.is_none_or(|(_, b)| d.abs() < b.abs()) {
                best = Some((line, d));
            }
        }
    }
    best
}

fn vertical(x: f64, image: Rect) -> Guide {
    Guide {
        from: clamped(x, image.y()),
        to: clamped(x, image.bottom()),
        kind: GuideKind::Snap,
    }
}

fn horizontal(y: f64, image: Rect) -> Guide {
    Guide {
        from: clamped(image.x(), y),
        to: clamped(image.right(), y),
        kind: GuideKind::Snap,
    }
}
