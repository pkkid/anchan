//! Hit testing: which annotation, and which part of it, lies under a point.
//!
//! Every kind has a stroke, a fill or both (see [`Part`]):
//!
//! | Kind | Stroke | Fill |
//! |---|---|---|
//! | pen, highlighter, line, arrow | within the reach of the path, and an arrowhead around its tip | none |
//! | rect (corner radius included), oval | within the reach of the outline | inside (an unfilled one only after every outline, see below) |
//! | text | none | its text box |
//! | number | none | its badge |
//! | hide | none | its outline: the rect, the rect with [`HIDE_CORNER_RADIUS`] corners, or the ellipse |
//!
//! A stroke's reach is the larger of half its width and the tolerance, so a thin line is as
//! easy to click as a thick one at any zoom. Distances are in document pixels; callers pass a
//! tolerance (the screen slop over the zoom) that is also added around boxes, badges, hides and
//! arrowheads.
//!
//! [`hit_test`] looks twice, top to bottom, and the first hit wins: first for any part of any
//! annotation ([`hit_annotation`]), then for the inside of an unfilled rectangle or oval
//! ([`hit_inside`]). So a click on a shape drawn inside a box picks that shape, and a click on
//! the empty middle of a box picks the box (this reverses the #122 decision, where the inside
//! of an unfilled box let clicks through). A selection box ([`in_area`]) meets a hide only
//! where it meets that outline, and every other kind by its bounds.
//!
//! Arrow paths (straight, curved and elbow) come from `anchan_core::arrow`, so the editor
//! hit-tests the same polyline the renderer strokes: see [`arrow_path`].

use anchan_core::arrow::{self, Route};
use anchan_core::geometry::{HIDE_CORNER_RADIUS, MAX_COORD};
use anchan_core::{AnnotationId, Point, Rect};
use anchan_doc::style::{ArrowHeads, ArrowPath, HideShape, TextStyle};
use anchan_doc::{Annotation, Document, Shape, Text};

use anchan_core::arrow::HEAD_WIDTHS;

use crate::snapping::clamped;

/// The most segments used to flatten an oval's outline. Below that cap the count grows with
/// the size, keeping the flattened outline within about 1/16 px of the true one.
pub const MAX_ELLIPSE_SEGMENTS: usize = 4096;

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

/// The topmost annotation under `p`, within `tolerance` document pixels: the topmost one
/// [`hit_annotation`] finds, else the topmost unfilled rectangle or oval `p` lies inside.
pub fn hit_test(
    doc: &Document,
    p: Point,
    tolerance: f64,
    measure: &dyn TextMeasure,
) -> Option<Hit> {
    let top = || doc.annotations().iter().rev();
    top()
        .find_map(|a| hit_annotation(a, p, tolerance, measure).map(|part| Hit { id: a.id, part }))
        .or_else(|| {
            top().find_map(|a| {
                hit_inside(a, p).then_some(Hit {
                    id: a.id,
                    part: Part::Fill,
                })
            })
        })
}

/// True when `annotation` is an unfilled rectangle or oval with `p` inside its outline. A
/// filled one already counts its inside in [`hit_annotation`].
pub fn hit_inside(annotation: &Annotation, p: Point) -> bool {
    match &annotation.shape {
        Shape::Rect { rect, style } => {
            style.fill.is_none() && rounded_rect_distance(p, *rect, style.radius.get()) <= 0.0
        }
        Shape::Oval { rect, style } => style.fill.is_none() && in_ellipse(p, *rect),
        _ => false,
    }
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
            // The path runs from `start` to `end`, so it always has tip directions.
            let (last, first) = arrow::tip_directions(&path).unwrap_or((*start, *end));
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
                HideShape::Rounded => rounded_rect_distance(p, *rect, HIDE_CORNER_RADIUS) <= tol,
                HideShape::Rect => dist_to_rect(p, *rect) <= tol,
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

/// The ids of every annotation that meets `area` (a selection box), bottom to top: hides by
/// their outline, everything else by its bounds.
pub fn in_area(doc: &Document, area: Rect, measure: &dyn TextMeasure) -> Vec<AnnotationId> {
    doc.annotations()
        .iter()
        .filter(|a| match &a.shape {
            Shape::Hide { rect, style } => hide_meets(*rect, style.shape, area),
            shape => rects_meet(bounds(shape, measure), area),
        })
        .map(|a| a.id)
        .collect()
}

/// True when the rectangles share a point (touching edges count).
fn rects_meet(a: Rect, b: Rect) -> bool {
    a.x() <= b.right() && b.x() <= a.right() && a.y() <= b.bottom() && b.y() <= a.bottom()
}

/// True when the hide outline of `shape` in `r` meets `area`.
fn hide_meets(r: Rect, shape: HideShape, area: Rect) -> bool {
    if !rects_meet(r, area) {
        return false;
    }
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    let (cx, cy) = (r.x() + hw, r.y() + hh);
    // The point of `area` nearest the center, relative to it.
    let near = |c: f64, lo: f64, hi: f64| c.clamp(lo, hi) - c;
    let (nx, ny) = (
        near(cx, area.x(), area.right()),
        near(cy, area.y(), area.bottom()),
    );
    match shape {
        HideShape::Rect => true,
        HideShape::Rounded => {
            // A rounded rect is its inner rect grown by the radius, so the area meets it when
            // it lies within the radius of that inner rect.
            let rad = HIDE_CORNER_RADIUS.min(hw.min(hh)).max(0.0);
            let dx = (nx.abs() - (hw - rad)).max(0.0);
            let dy = (ny.abs() - (hh - rad)).max(0.0);
            dx.hypot(dy) <= rad
        }
        // Scaling each axis keeps the area a box and makes the ellipse a unit circle. A flat
        // ellipse is a segment, which the bounds test above already settles.
        HideShape::Ellipse if hw <= 0.0 || hh <= 0.0 => true,
        HideShape::Ellipse => (nx / hw).hypot(ny / hh) <= 1.0,
    }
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

/// The core route for a document arrow path.
fn route(path: ArrowPath) -> Route {
    match path {
        ArrowPath::Straight => Route::Straight,
        ArrowPath::Curved => Route::Curved,
        ArrowPath::Elbow => Route::Elbow,
    }
}

/// The point a curved or elbow arrow bends through: its control point, or the default bend.
/// See [`anchan_core::arrow::control`].
pub fn arrow_control(start: Point, end: Point, control: Option<Point>, path: ArrowPath) -> Point {
    arrow::control(start, end, control, route(path))
}

/// The polyline an arrow follows, start to end; the renderer strokes the same one. See
/// [`anchan_core::arrow::path`].
pub fn arrow_path(start: Point, end: Point, control: Option<Point>, path: ArrowPath) -> Vec<Point> {
    arrow::path(start, end, control, route(path))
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

/// A stroke of `width` is hit within the larger of half its width and `tol`.
fn stroke(dist: f64, width: f64, tol: f64) -> Option<Part> {
    (dist <= (width / 2.0).max(tol)).then_some(Part::Stroke)
}

/// The box spanned by two corners, in either order.
pub(crate) fn span(a: Point, b: Point) -> Rect {
    rect_of(
        a.x().min(b.x()),
        a.y().min(b.y()),
        (a.x() - b.x()).abs(),
        (a.y() - b.y()).abs(),
    )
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
