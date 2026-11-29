//! Hit testing: which annotation, and which part of it, lies under a point.
//!
//! Every kind has a stroke, a fill or both (see [`Part`]):
//!
//! | Kind | Stroke | Fill |
//! |---|---|---|
//! | pen, highlighter, line, arrow | within half the width of the path, and an arrowhead around its tip | none |
//! | rect (corner radius included), oval | within half the width of the outline | inside, only when filled |
//! | text | none | its text box |
//! | number | none | its badge |
//! | hide | none | its area (rect, rounded or ellipse) |
//!
//! An unfilled rectangle or oval is not hit inside, so a click there reaches what lies
//! beneath. Tests run top to bottom and the first hit wins. Distances are in document pixels;
//! callers pass a tolerance (the screen slop over the zoom) that is added to every reach.
//!
//! The paths here (straight, curved and elbow arrows, ovals) are the canvas's definition of
//! each shape's outline: see [`arrow_path`].

use shade_core::geometry::MAX_COORD;
use shade_core::{AnnotationId, Point, Rect};
use shade_doc::style::{ArrowHeads, ArrowPath, HideShape, TextStyle};
use shade_doc::{Annotation, Document, Shape, Text};

use crate::snapping::clamped;

/// How strongly a curved arrow without its own control point bends, as a fraction of its
/// length, to the left of the direction of travel.
pub const DEFAULT_BEND: f64 = 0.2;

/// Segments used to flatten a curved arrow.
pub const CURVE_SEGMENTS: usize = 32;

/// The most segments used to flatten an oval's outline. Below that cap the count grows with
/// the size, keeping the flattened outline within about 1/16 px of the true one.
pub const MAX_ELLIPSE_SEGMENTS: usize = 4096;

/// How far an arrowhead reaches from its tip, in stroke widths.
pub const HEAD_WIDTHS: f64 = 3.0;

/// Which part of an annotation was hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Its line or outline.
    Stroke,
    /// Its interior (filled shapes, text, badges, hides).
    Fill,
}

/// A hit on one annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// The annotation hit.
    pub id: AnnotationId,
    /// Which part.
    pub part: Part,
}

/// Measures text boxes. The canvas does no text layout, so the UI passes a measurer backed by
/// the renderer's fonts; [`Estimate`] is the fallback.
pub trait TextMeasure {
    /// The box a text annotation covers, or `None` to fall back to the estimate.
    fn text_bounds(&self, origin: Point, text: &Text, style: &TextStyle) -> Option<Rect>;
}

/// A font-free estimate of a text box: 0.6 em per character and 1.25 em per line.
#[derive(Debug, Clone, Copy, Default)]
pub struct Estimate;

impl TextMeasure for Estimate {
    fn text_bounds(&self, origin: Point, text: &Text, style: &TextStyle) -> Option<Rect> {
        let size = style.size.get();
        let lines = text.as_str().split('\n');
        let (mut count, mut widest) = (0usize, 0usize);
        for line in lines {
            count += 1;
            widest = widest.max(line.chars().count());
        }
        let width = (widest.max(1) as f64) * size * 0.6;
        let height = (count.max(1) as f64) * size * 1.25;
        Some(rect_of(origin.x(), origin.y(), width, height))
    }
}

/// The topmost annotation under `p`, within `tolerance` document pixels.
pub fn hit_test(
    doc: &Document,
    p: Point,
    tolerance: f64,
    measure: &dyn TextMeasure,
) -> Option<Hit> {
    doc.annotations()
        .iter()
        .rev()
        .find_map(|a| hit_annotation(a, p, tolerance, measure).map(|part| Hit { id: a.id, part }))
}

/// Which part of `annotation` lies under `p`, if any.
pub fn hit_annotation(
    annotation: &Annotation,
    p: Point,
    tolerance: f64,
    measure: &dyn TextMeasure,
) -> Option<Part> {
    let tol = tolerance.max(0.0);
    match &annotation.shape {
        Shape::Pen { points, style } | Shape::Highlighter { points, style } => {
            stroke(dist_to_path(p, points.as_slice()), style.width.get(), tol)
        }
        Shape::Line { start, end, style } => {
            stroke(dist_to_segment(p, *start, *end), style.width.get(), tol)
        }
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => {
            let path = arrow_path(*start, *end, *control, style.path);
            let width = style.line.width.get();
            let tip = |at: Point, from: Point| on_head(p, at, from, width, tol);
            // The nearest distinct point gives each tip its direction (an elbow can repeat one).
            let last = path
                .iter()
                .rev()
                .find(|q| **q != *end)
                .copied()
                .unwrap_or(*start);
            let first = path.iter().find(|q| **q != *start).copied().unwrap_or(*end);
            let on_head = match style.heads {
                ArrowHeads::None => false,
                ArrowHeads::End => tip(*end, last),
                ArrowHeads::Both => tip(*end, last) || tip(*start, first),
            };
            stroke(dist_to_path(p, &path), width, tol).or(on_head.then_some(Part::Stroke))
        }
        Shape::Rect { rect, style } => {
            let d = rounded_rect_distance(p, *rect, style.radius.get());
            stroke(d.abs(), style.width.get(), tol)
                .or_else(|| (style.fill.is_some() && d <= 0.0).then_some(Part::Fill))
        }
        Shape::Oval { rect, style } => {
            let edge = dist_to_ellipse(p, *rect);
            stroke(edge, style.width.get(), tol)
                .or_else(|| (style.fill.is_some() && in_ellipse(p, *rect)).then_some(Part::Fill))
        }
        Shape::Hide { rect, style } => {
            let inside = match style.shape {
                HideShape::Ellipse => in_ellipse(p, *rect) || dist_to_ellipse(p, *rect) <= tol,
                HideShape::Rect | HideShape::Rounded => dist_to_rect(p, *rect) <= tol,
            };
            inside.then_some(Part::Fill)
        }
        Shape::Text { .. } | Shape::Number { .. } => {
            let b = bounds(&annotation.shape, measure);
            (dist_to_rect(p, b) <= tol
                && match &annotation.shape {
                    Shape::Number { center, style } => {
                        distance(p, *center) <= style.size.get() / 2.0 + tol
                    }
                    _ => true,
                })
            .then_some(Part::Fill)
        }
    }
}

/// The ids of every annotation whose bounds meet `area` (a selection box), bottom to top.
pub fn in_area(doc: &Document, area: Rect, measure: &dyn TextMeasure) -> Vec<AnnotationId> {
    doc.annotations()
        .iter()
        .filter(|a| {
            let b = bounds(&a.shape, measure);
            b.x() <= area.right()
                && area.x() <= b.right()
                && b.y() <= area.bottom()
                && area.y() <= b.bottom()
        })
        .map(|a| a.id)
        .collect()
}

/// The box a shape covers, its stroke included.
pub fn bounds(shape: &Shape, measure: &dyn TextMeasure) -> Rect {
    match shape {
        Shape::Pen { points, style } | Shape::Highlighter { points, style } => {
            grow(extent(points.as_slice()), style.width.get() / 2.0)
        }
        Shape::Line { start, end, style } => grow(extent(&[*start, *end]), style.width.get() / 2.0),
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => {
            let path = arrow_path(*start, *end, *control, style.path);
            let reach = match style.heads {
                ArrowHeads::None => 0.5,
                ArrowHeads::End | ArrowHeads::Both => HEAD_WIDTHS,
            };
            grow(extent(&path), style.line.width.get() * reach)
        }
        Shape::Rect { rect, style } | Shape::Oval { rect, style } => {
            grow(*rect, style.width.get() / 2.0)
        }
        Shape::Hide { rect, .. } => *rect,
        Shape::Text {
            origin,
            text,
            style,
        } => measure
            .text_bounds(*origin, text, style)
            .or_else(|| Estimate.text_bounds(*origin, text, style))
            .unwrap_or_else(|| rect_of(origin.x(), origin.y(), 0.0, 0.0)),
        Shape::Number { center, style } => {
            let r = style.size.get() / 2.0;
            rect_of(center.x() - r, center.y() - r, r * 2.0, r * 2.0)
        }
    }
}

/// The point a curved or elbow arrow bends through: its control point, or the default bend.
///
/// The default for a curved arrow sits [`DEFAULT_BEND`] of the length to the left of the
/// midpoint; for straight and elbow arrows it is the midpoint.
pub fn arrow_control(start: Point, end: Point, control: Option<Point>, path: ArrowPath) -> Point {
    if let Some(c) = control {
        return c;
    }
    let (mx, my) = ((start.x() + end.x()) / 2.0, (start.y() + end.y()) / 2.0);
    match path {
        ArrowPath::Curved => {
            let (dx, dy) = (end.x() - start.x(), end.y() - start.y());
            clamped(mx + dy * DEFAULT_BEND, my - dx * DEFAULT_BEND)
        }
        ArrowPath::Straight | ArrowPath::Elbow => clamped(mx, my),
    }
}

/// The polyline an arrow follows, start to end.
///
/// - Straight: the segment.
/// - Curved: a quadratic curve that passes through the control point halfway along, flattened
///   into [`CURVE_SEGMENTS`] segments.
/// - Elbow: across to the control point's x, down to the end's y, then across to the end.
pub fn arrow_path(start: Point, end: Point, control: Option<Point>, path: ArrowPath) -> Vec<Point> {
    let c = arrow_control(start, end, control, path);
    match path {
        ArrowPath::Straight => vec![start, end],
        ArrowPath::Elbow => vec![
            start,
            clamped(c.x(), start.y()),
            clamped(c.x(), end.y()),
            end,
        ],
        ArrowPath::Curved => {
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

/// Distance between two points.
pub fn distance(a: Point, b: Point) -> f64 {
    (a.x() - b.x()).hypot(a.y() - b.y())
}

/// Distance from `p` to the segment `a`-`b`.
pub fn dist_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x() - a.x(), b.y() - a.y());
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 || !len2.is_finite() {
        return distance(p, a).min(distance(p, b));
    }
    let t = (((p.x() - a.x()) * dx + (p.y() - a.y()) * dy) / len2).clamp(0.0, 1.0);
    (p.x() - (a.x() + t * dx)).hypot(p.y() - (a.y() + t * dy))
}

/// Distance from `p` to a polyline (a single point counts as a dot).
pub fn dist_to_path(p: Point, path: &[Point]) -> f64 {
    match path {
        [] => f64::INFINITY,
        [only] => distance(p, *only),
        _ => path
            .windows(2)
            .map(|w| dist_to_segment(p, w[0], w[1]))
            .fold(f64::INFINITY, f64::min),
    }
}

/// Distance from `p` to the filled rectangle `r` (0 inside).
pub fn dist_to_rect(p: Point, r: Rect) -> f64 {
    let dx = (r.x() - p.x()).max(p.x() - r.right()).max(0.0);
    let dy = (r.y() - p.y()).max(p.y() - r.bottom()).max(0.0);
    dx.hypot(dy)
}

/// Signed distance from `p` to the outline of `r` with corners rounded by `radius` (clamped
/// to half the shorter side): negative inside, positive outside.
pub fn rounded_rect_distance(p: Point, r: Rect, radius: f64) -> f64 {
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    let radius = if radius.is_finite() {
        radius.clamp(0.0, hw.min(hh))
    } else {
        0.0
    };
    let qx = (p.x() - (r.x() + hw)).abs() - (hw - radius);
    let qy = (p.y() - (r.y() + hh)).abs() - (hh - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// True when `p` lies inside the ellipse inscribed in `r`.
pub fn in_ellipse(p: Point, r: Rect) -> bool {
    let (a, b) = (r.width() / 2.0, r.height() / 2.0);
    if a <= 0.0 || b <= 0.0 {
        return false;
    }
    let (x, y) = ((p.x() - (r.x() + a)) / a, (p.y() - (r.y() + b)) / b);
    x * x + y * y <= 1.0
}

/// Distance from `p` to the outline of the ellipse inscribed in `r`, measured to the outline
/// flattened finely enough to stray about 1/16 px at most (up to [`MAX_ELLIPSE_SEGMENTS`]).
pub fn dist_to_ellipse(p: Point, r: Rect) -> f64 {
    let (a, b) = (r.width() / 2.0, r.height() / 2.0);
    let (cx, cy) = (r.x() + a, r.y() + b);
    // A chord of a radius-R arc over angle 2pi/n strays about R pi^2 / (2 n^2), so
    // n = pi sqrt(8 R) keeps that near 1/16 px.
    let wanted = (std::f64::consts::PI * (8.0 * a.max(b)).sqrt()).ceil();
    let n = if wanted.is_finite() {
        (wanted as usize).clamp(64, MAX_ELLIPSE_SEGMENTS)
    } else {
        MAX_ELLIPSE_SEGMENTS
    };
    let outline: Vec<Point> = (0..=n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            clamped(cx + a * t.cos(), cy + b * t.sin())
        })
        .collect();
    dist_to_path(p, &outline)
}

/// True when `p` lies on the head at `tip`, which points away from `from`: within
/// [`HEAD_WIDTHS`] widths of the tip and not beyond it.
fn on_head(p: Point, tip: Point, from: Point, width: f64, tol: f64) -> bool {
    if distance(p, tip) > width * HEAD_WIDTHS + tol {
        return false;
    }
    let (dx, dy) = (tip.x() - from.x(), tip.y() - from.y());
    let len = dx.hypot(dy);
    if len <= 0.0 || !len.is_finite() {
        return true;
    }
    // How far past the tip `p` lies, along the arrow's direction there.
    ((p.x() - tip.x()) * dx + (p.y() - tip.y()) * dy) / len <= width / 2.0 + tol
}

fn stroke(dist: f64, width: f64, tol: f64) -> Option<Part> {
    (dist <= width / 2.0 + tol).then_some(Part::Stroke)
}

/// The smallest rectangle holding every point.
pub(crate) fn extent(points: &[Point]) -> Rect {
    let mut it = points.iter();
    let Some(first) = it.next() else {
        return rect_of(0.0, 0.0, 0.0, 0.0);
    };
    let (mut x0, mut y0, mut x1, mut y1) = (first.x(), first.y(), first.x(), first.y());
    for p in it {
        x0 = x0.min(p.x());
        y0 = y0.min(p.y());
        x1 = x1.max(p.x());
        y1 = y1.max(p.y());
    }
    rect_of(x0, y0, x1 - x0, y1 - y0)
}

/// `r` grown by `by` on every side.
pub(crate) fn grow(r: Rect, by: f64) -> Rect {
    rect_of(
        r.x() - by,
        r.y() - by,
        r.width() + 2.0 * by,
        r.height() + 2.0 * by,
    )
}

/// A rectangle clamped into core's bounds (origin within `±MAX_COORD`, each length at most
/// `MAX_COORD`): never fails, and a NaN length counts as zero.
pub(crate) fn rect_of(x: f64, y: f64, w: f64, h: f64) -> Rect {
    let a = clamped(x, y);
    let len = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, MAX_COORD)
        } else {
            0.0
        }
    };
    Rect::new(a.x(), a.y(), len(w), len(h)).unwrap_or_default()
}
