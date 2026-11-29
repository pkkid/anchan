//! Arrow geometry shared by the editor and the renderer.
//!
//! The editor hit-tests an arrow along the same polyline the renderer strokes, so both call
//! [`path`] here. [`Route`] mirrors the document's arrow path setting; the crates above map
//! their own enums onto it.

use crate::geometry::{MAX_COORD, Point};

/// How strongly a curved arrow without its own control point bends, as a fraction of its
/// length, to the left of the direction of travel.
pub const DEFAULT_BEND: f64 = 0.2;

/// Segments used to flatten a curved arrow.
pub const CURVE_SEGMENTS: usize = 32;

/// How far an arrowhead reaches from its tip, in stroke widths.
pub const HEAD_WIDTHS: f64 = 3.0;

/// The path an arrow follows from start to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Route {
    /// A straight line.
    #[default]
    Straight,
    /// A quadratic curve bent through the control point.
    Curved,
    /// Right-angled segments.
    Elbow,
}

/// The point `(x, y)` clamped into core's bounds; NaN becomes 0.
fn clamped(x: f64, y: f64) -> Point {
    let c = |v: f64| {
        if v.is_nan() {
            0.0
        } else {
            v.clamp(-MAX_COORD, MAX_COORD)
        }
    };
    Point::new(c(x), c(y)).unwrap_or(Point::ZERO)
}

/// The point a curved or elbow arrow bends through: its control point, or the default bend.
///
/// The default for a curved arrow sits [`DEFAULT_BEND`] of the length to the left of the
/// midpoint; for straight and elbow arrows it is the midpoint.
pub fn control(start: Point, end: Point, control: Option<Point>, route: Route) -> Point {
    if let Some(c) = control {
        return c;
    }
    let (mx, my) = ((start.x() + end.x()) / 2.0, (start.y() + end.y()) / 2.0);
    match route {
        Route::Curved => {
            let (dx, dy) = (end.x() - start.x(), end.y() - start.y());
            clamped(mx + dy * DEFAULT_BEND, my - dx * DEFAULT_BEND)
        }
        Route::Straight | Route::Elbow => clamped(mx, my),
    }
}

/// The polyline an arrow follows, start to end.
///
/// - Straight: the segment.
/// - Curved: a quadratic curve that passes through the control point halfway along, flattened
///   into [`CURVE_SEGMENTS`] segments.
/// - Elbow: across to the control point's x, down to the end's y, then across to the end.
pub fn path(start: Point, end: Point, control_point: Option<Point>, route: Route) -> Vec<Point> {
    let c = control(start, end, control_point, route);
    match route {
        Route::Straight => vec![start, end],
        Route::Elbow => vec![
            start,
            clamped(c.x(), start.y()),
            clamped(c.x(), end.y()),
            end,
        ],
        Route::Curved => {
            // The curve's own control point, so the curve meets `c` at t = 0.5.
            let qx = 2.0 * c.x() - (start.x() + end.x()) / 2.0;
            let qy = 2.0 * c.y() - (start.y() + end.y()) / 2.0;
            (0..=CURVE_SEGMENTS)
                .map(|i| {
                    let t = i as f64 / CURVE_SEGMENTS as f64;
                    let u = 1.0 - t;
                    clamped(
                        u * u * start.x() + 2.0 * u * t * qx + t * t * end.x(),
                        u * u * start.y() + 2.0 * u * t * qy + t * t * end.y(),
                    )
                })
                .collect()
        }
    }
}

/// The point each tip's head points away from: the nearest point on `path` distinct from that
/// tip (an elbow can repeat one). Returns `(before_end, after_start)`; a tip with no distinct
/// point gets the other tip.
pub fn tip_directions(path: &[Point]) -> Option<(Point, Point)> {
    let (&start, &end) = (path.first()?, path.last()?);
    let before_end = path
        .iter()
        .rev()
        .find(|q| **q != end)
        .copied()
        .unwrap_or(start);
    let after_start = path.iter().find(|q| **q != start).copied().unwrap_or(end);
    Some((before_end, after_start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Point {
        Point::new(x, y).unwrap()
    }

    #[test]
    fn straight_and_elbow_paths() {
        assert_eq!(
            path(pt(0.0, 0.0), pt(10.0, 0.0), None, Route::Straight),
            vec![pt(0.0, 0.0), pt(10.0, 0.0)]
        );
        assert_eq!(
            path(
                pt(0.0, 0.0),
                pt(100.0, 100.0),
                Some(pt(30.0, 7.0)),
                Route::Elbow
            ),
            vec![
                pt(0.0, 0.0),
                pt(30.0, 0.0),
                pt(30.0, 100.0),
                pt(100.0, 100.0)
            ]
        );
    }

    #[test]
    fn curve_passes_through_its_control_point() {
        let p = path(pt(0.0, 0.0), pt(100.0, 0.0), None, Route::Curved);
        assert_eq!(p.len(), CURVE_SEGMENTS + 1);
        // Default bend: 20 px to the left of travel (up, in y-down pixels).
        assert_eq!(p[CURVE_SEGMENTS / 2], pt(50.0, -20.0));
        assert_eq!(
            control(pt(0.0, 0.0), pt(100.0, 0.0), None, Route::Curved),
            pt(50.0, -20.0)
        );
    }

    #[test]
    fn tips_skip_repeated_points() {
        let p = [
            pt(0.0, 0.0),
            pt(0.0, 0.0),
            pt(5.0, 5.0),
            pt(9.0, 9.0),
            pt(9.0, 9.0),
        ];
        assert_eq!(tip_directions(&p), Some((pt(5.0, 5.0), pt(5.0, 5.0))));
        assert_eq!(
            tip_directions(&[pt(1.0, 1.0)]),
            Some((pt(1.0, 1.0), pt(1.0, 1.0)))
        );
        assert_eq!(tip_directions(&[]), None);
    }
}
