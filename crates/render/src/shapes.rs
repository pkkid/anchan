//! Strokes and shapes: pen, highlighter, line, arrow, rectangle and oval.
//!
//! Geometry is in source pixels and goes through [`DrawCtx::to_output`]; widths, dashes, head
//! sizes and shadows scale by [`DrawCtx::scale`]. Every stroke is centered on its path, the
//! same outline the editor hit-tests.
//!
//! | Kind | How it is drawn |
//! |---|---|
//! | pen | one stroke along the points, round caps and joins; a single point is a dot |
//! | highlighter | the same, in its (translucent) color as one path, so overlaps do not darken |
//! | line | a stroke from start to end in a [`LineStyle`] |
//! | arrow | the polyline from [`shade_core::arrow::path`] in a [`LineStyle`], with filled heads |
//! | rectangle | an optional fill, then the outline, corners rounded by its radius |
//! | oval | an optional fill, then the outline of the ellipse inside its rect |
//!
//! Dashes: [`Dash::Dashed`] is `3w` on and `2w` off with butt caps, [`Dash::Dotted`] is round
//! dots `2w` apart (`w` is the width). Arrowheads are always solid.
//!
//! A line or arrow can add, bottom to top: a soft [shadow](SHADOW_OPACITY) below and to the
//! right, then a contrast outline ([`OUTLINE_WIDTHS`] of the width on each side, at least 1 px)
//! in black or white, whichever stands out from the stroke color.
//!
//! An arrowhead is a triangle [`HEAD_LENGTH`] widths long and [`HEAD_HALF_WIDTH`] widths to
//! each side, so it stays within the [`HEAD_WIDTHS`](shade_core::arrow::HEAD_WIDTHS) reach the editor hit-tests. The shaft stops
//! short of the tip so its cap stays under the head.

use shade_core::arrow::{self, Route};
use shade_core::{Color, Error, Point, Rect};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint,
    PremultipliedColorU8, Stroke, StrokeDash, Transform,
};

use crate::frame::{MAX_SHADOW_PIXELS, paint_color, rounded_rect};
use crate::pipeline::DrawCtx;

/// An arrowhead's length from tip to base, in stroke widths.
pub const HEAD_LENGTH: f64 = 2.5;

/// An arrowhead's reach to each side of the shaft at its base, in stroke widths.
pub const HEAD_HALF_WIDTH: f64 = 1.5;

/// The contrast outline's width on each side of the stroke, in stroke widths (at least 1 px).
pub const OUTLINE_WIDTHS: f64 = 0.25;

/// The shadow's opacity.
pub const SHADOW_OPACITY: f64 = 0.4;

/// The largest shadow blur radius, in output pixels.
pub const MAX_SHADOW_BLUR: usize = 256;

/// How a stroke is drawn along its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    /// A continuous stroke.
    #[default]
    Solid,
    /// Dashes `3w` long with `2w` gaps.
    Dashed,
    /// Round dots `2w` apart.
    Dotted,
}

/// Which ends of an arrow carry a head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Heads {
    /// No heads, a plain line.
    None,
    /// A head at the end point.
    #[default]
    End,
    /// Heads at both ends.
    Both,
}

/// The stroke of a line or arrow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineStyle {
    /// Stroke color, alpha included.
    pub color: Color,
    /// Stroke width in source pixels.
    pub width: f64,
    /// Solid, dashed or dotted.
    pub dash: Dash,
    /// Draw a contrasting outline around the stroke (and heads).
    pub outline: bool,
    /// Draw a soft drop shadow under it.
    pub shadow: bool,
}

/// The outline and fill of a rectangle or oval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeStyle {
    /// Stroke color, alpha included.
    pub color: Color,
    /// Stroke width in source pixels; 0 draws no outline.
    pub width: f64,
    /// Solid, dashed or dotted.
    pub dash: Dash,
    /// Fill color, or `None` for no fill.
    pub fill: Option<Color>,
}

/// A stroke or shape annotation, in source pixels. Each maps one to one from the document's
/// annotation of the same name.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A freehand stroke through `points`.
    Pen {
        /// The stroke's points, in order.
        points: Vec<Point>,
        /// Stroke color, alpha included.
        color: Color,
        /// Stroke width.
        width: f64,
    },
    /// A translucent wide stroke through `points`.
    Highlighter {
        /// The stroke's points, in order.
        points: Vec<Point>,
        /// Stroke color; its alpha makes it translucent.
        color: Color,
        /// Stroke width.
        width: f64,
    },
    /// A straight line.
    Line {
        /// Where it starts.
        start: Point,
        /// Where it ends.
        end: Point,
        /// Its stroke.
        style: LineStyle,
    },
    /// An arrow from `start` to `end`.
    Arrow {
        /// The tail.
        start: Point,
        /// The tip.
        end: Point,
        /// The point a curved or elbow arrow bends through; `None` for the default bend.
        control: Option<Point>,
        /// Its stroke.
        style: LineStyle,
        /// Which ends carry a head.
        heads: Heads,
        /// Straight, curved or elbow.
        route: Route,
    },
    /// A rectangle.
    Rect {
        /// The rectangle the stroke is centered on.
        rect: Rect,
        /// Outline and fill.
        style: ShapeStyle,
        /// Corner radius, at most half the shorter side.
        radius: f64,
    },
    /// An ellipse inscribed in `rect`.
    Oval {
        /// The ellipse's bounding rectangle, which the stroke is centered on.
        rect: Rect,
        /// Outline and fill.
        style: ShapeStyle,
    },
}

/// Draws `shape` onto `out`. Fails with `bad_params` for a negative or non-finite width.
pub fn draw(out: &mut PixmapMut<'_>, shape: &Shape, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    let to_out = ctx.to_output;
    let scale = f64::from(ctx.scale);
    match shape {
        Shape::Pen {
            points,
            color,
            width,
        }
        | Shape::Highlighter {
            points,
            color,
            width,
        } => {
            let w = checked_width(*width)? * scale;
            if w <= 0.0 {
                return Ok(());
            }
            if let Some(path) = polyline(points, to_out) {
                let stroke = stroke(w, Dash::Solid, LineCap::Round, LineJoin::Round);
                out.stroke_path(&path, &paint(*color), &stroke, Transform::identity(), None);
            } else if let Some(p) = points.first() {
                dot(out, *p, w, *color, to_out);
            }
        }
        Shape::Line { start, end, style } => {
            let w = checked_width(style.width)? * scale;
            let parts = Parts {
                shaft: polyline(&[*start, *end], to_out),
                heads: Vec::new(),
            };
            draw_line(out, &parts, style, w, scale)?;
        }
        Shape::Arrow {
            start,
            end,
            control,
            style,
            heads,
            route,
        } => {
            let w = checked_width(style.width)? * scale;
            let points = arrow::path(*start, *end, *control, *route);
            let elbow = *route == Route::Elbow;
            let parts = arrow_parts(&points, *heads, style.width, elbow, to_out);
            draw_line(out, &parts, style, w, scale)?;
        }
        Shape::Rect {
            rect,
            style,
            radius,
        } => {
            let w = checked_width(style.width)? * scale;
            let r = radius.max(0.0).min(rect.width().min(rect.height()) / 2.0);
            let path = sk_rect(*rect)
                .and_then(|sk| rounded_rect(sk, r as f32))
                .and_then(|p| p.transform(to_out));
            let join = if r > 0.0 {
                LineJoin::Round
            } else {
                LineJoin::Miter
            };
            draw_outline(out, path, style, w, join);
        }
        Shape::Oval { rect, style } => {
            let w = checked_width(style.width)? * scale;
            let path = sk_rect(*rect)
                .and_then(PathBuilder::from_oval)
                .and_then(|p| p.transform(to_out));
            draw_outline(out, path, style, w, LineJoin::Round);
        }
    }
    Ok(())
}

fn checked_width(w: f64) -> Result<f64, Error> {
    if w.is_finite() && w >= 0.0 {
        Ok(w)
    } else {
        Err(Error::bad_params(
            "a stroke width must be finite and not negative",
        ))
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(paint_color(c));
    p.anti_alias = true;
    p
}

/// A stroke of width `w` (output pixels) with `dash`. Dashes and dots override `cap`.
fn stroke(w: f64, dash: Dash, cap: LineCap, join: LineJoin) -> Stroke {
    let wf = w as f32;
    let (cap, dash) = match dash {
        Dash::Solid => (cap, None),
        Dash::Dashed => (
            LineCap::Butt,
            StrokeDash::new(vec![3.0 * wf, 2.0 * wf], 0.0),
        ),
        Dash::Dotted => (LineCap::Round, StrokeDash::new(vec![0.0, 2.0 * wf], 0.0)),
    };
    Stroke {
        width: wf,
        line_cap: cap,
        line_join: join,
        dash,
        ..Stroke::default()
    }
}

/// The polyline through `points` in output pixels, or `None` with fewer than two distinct
/// points.
fn polyline(points: &[Point], to_out: Transform) -> Option<Path> {
    let first = points.first()?;
    if points.iter().all(|p| p == first) {
        return None;
    }
    let mut b = PathBuilder::new();
    b.move_to(first.x() as f32, first.y() as f32);
    for p in &points[1..] {
        b.line_to(p.x() as f32, p.y() as f32);
    }
    b.finish()?.transform(to_out)
}

/// A filled dot of diameter `w` (output pixels) at `p` (source pixels).
fn dot(out: &mut PixmapMut<'_>, p: Point, w: f64, color: Color, to_out: Transform) {
    let mut c = [tiny_skia::Point::from_xy(p.x() as f32, p.y() as f32)];
    to_out.map_points(&mut c);
    if let Some(circle) = PathBuilder::from_circle(c[0].x, c[0].y, (w / 2.0) as f32) {
        out.fill_path(
            &circle,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn sk_rect(r: Rect) -> Option<tiny_skia::Rect> {
    tiny_skia::Rect::from_xywh(
        r.x() as f32,
        r.y() as f32,
        r.width() as f32,
        r.height() as f32,
    )
}

/// A line or arrow in output pixels: the shaft and the filled heads.
struct Parts {
    shaft: Option<Path>,
    heads: Vec<Path>,
}

/// The shaft and heads of the arrow along `points` (source pixels), stroked `width` wide. On
/// an `elbow` the shaft is never trimmed past the bend next to a head, so the head stays on it.
fn arrow_parts(
    points: &[Point],
    heads: Heads,
    width: f64,
    elbow: bool,
    to_out: Transform,
) -> Parts {
    let Some((before_end, after_start)) = arrow::tip_directions(points) else {
        return Parts {
            shaft: None,
            heads: Vec::new(),
        };
    };
    let (Some(&start), Some(&end)) = (points.first(), points.last()) else {
        return Parts {
            shaft: None,
            heads: Vec::new(),
        };
    };
    // The shaft stops this far before a tip with a head, so its cap stays under the head.
    let trim = width * HEAD_LENGTH * 0.7;
    let trim_at = |tip: Point, next: Point| {
        if elbow {
            trim.min((tip.x() - next.x()).hypot(tip.y() - next.y()))
        } else {
            trim
        }
    };
    let mut shaft: Vec<(f64, f64)> = points.iter().map(|p| (p.x(), p.y())).collect();
    let mut out = Vec::new();
    let head =
        |tip: Point, from: Point| head_path(tip, from, width).and_then(|p| p.transform(to_out));
    if matches!(heads, Heads::End | Heads::Both) {
        trim_end(&mut shaft, trim_at(end, before_end));
        out.extend(head(end, before_end));
    }
    if heads == Heads::Both {
        shaft.reverse();
        trim_end(&mut shaft, trim_at(start, after_start));
        shaft.reverse();
        out.extend(head(start, after_start));
    }
    let shaft = (shaft.len() >= 2 && shaft.iter().any(|p| *p != shaft[0]))
        .then(|| {
            let mut b = PathBuilder::new();
            b.move_to(shaft[0].0 as f32, shaft[0].1 as f32);
            for p in &shaft[1..] {
                b.line_to(p.0 as f32, p.1 as f32);
            }
            b.finish().and_then(|p| p.transform(to_out))
        })
        .flatten();
    Parts { shaft, heads: out }
}

/// Shortens the polyline `pts` by `by` from its last point, keeping at least its first point.
fn trim_end(pts: &mut Vec<(f64, f64)>, by: f64) {
    let mut left = by;
    while left > 0.0 && pts.len() >= 2 {
        let n = pts.len();
        let (a, b) = (pts[n - 2], pts[n - 1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len > left {
            let t = (len - left) / len;
            pts[n - 1] = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            return;
        }
        left -= len;
        pts.pop();
    }
}

/// The head at `tip`, pointing away from `from`, for a stroke `width` wide (source pixels).
fn head_path(tip: Point, from: Point, width: f64) -> Option<Path> {
    let (dx, dy) = (tip.x() - from.x(), tip.y() - from.y());
    let len = dx.hypot(dy);
    if len <= 0.0 || !len.is_finite() {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (l, h) = (width * HEAD_LENGTH, width * HEAD_HALF_WIDTH);
    let (bx, by) = (tip.x() - ux * l, tip.y() - uy * l);
    let mut b = PathBuilder::new();
    b.move_to(tip.x() as f32, tip.y() as f32);
    b.line_to((bx - uy * h) as f32, (by + ux * h) as f32);
    b.line_to((bx + uy * h) as f32, (by - ux * h) as f32);
    b.close();
    b.finish()
}

/// Black or white, whichever stands out from `c`, at `c`'s alpha.
fn contrast(c: Color) -> Color {
    let luma = 0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b();
    let v = if luma > 0.5 { 0.0 } else { 1.0 };
    Color::new(v, v, v, c.a()).unwrap_or(Color::from_rgba8(0, 0, 0, 255))
}

/// Draws a line or arrow: shadow, contrast outline, then the stroke and heads.
fn draw_line(
    out: &mut PixmapMut<'_>,
    parts: &Parts,
    style: &LineStyle,
    w: f64,
    scale: f64,
) -> Result<(), Error> {
    if w <= 0.0 {
        return Ok(());
    }
    let body = stroke(w, style.dash, LineCap::Round, LineJoin::Round);
    if style.shadow {
        draw_shadow(out, parts, &body, w, scale)?;
    }
    if style.outline {
        let o = (style.width * OUTLINE_WIDTHS).max(1.0) * scale;
        let p = paint(contrast(style.color));
        let mut wide = stroke(w + 2.0 * o, style.dash, LineCap::Round, LineJoin::Round);
        if style.dash == Dash::Dashed {
            // Keep the outline's dashes on the body's: same intervals, an `o` longer each end.
            let wf = w as f32;
            let of = o as f32;
            wide.dash = StrokeDash::new(
                vec![3.0 * wf + 2.0 * of, (2.0 * wf - 2.0 * of).max(0.0)],
                of,
            );
        } else if style.dash == Dash::Dotted {
            wide.dash = StrokeDash::new(vec![0.0, 2.0 * w as f32], 0.0);
        }
        if let Some(shaft) = &parts.shaft {
            out.stroke_path(shaft, &p, &wide, Transform::identity(), None);
        }
        let ring = stroke(2.0 * o, Dash::Solid, LineCap::Round, LineJoin::Round);
        for h in &parts.heads {
            out.stroke_path(h, &p, &ring, Transform::identity(), None);
        }
    }
    let p = paint(style.color);
    if let Some(shaft) = &parts.shaft {
        out.stroke_path(shaft, &p, &body, Transform::identity(), None);
    }
    for h in &parts.heads {
        out.fill_path(h, &p, FillRule::Winding, Transform::identity(), None);
    }
    Ok(())
}

/// Draws an optional fill, then the outline of `path` (output pixels).
fn draw_outline(
    out: &mut PixmapMut<'_>,
    path: Option<Path>,
    style: &ShapeStyle,
    w: f64,
    join: LineJoin,
) {
    let Some(path) = path else { return };
    if let Some(fill) = style.fill {
        out.fill_path(
            &path,
            &paint(fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if w > 0.0 {
        let s = stroke(w, style.dash, LineCap::Butt, join);
        out.stroke_path(&path, &paint(style.color), &s, Transform::identity(), None);
    }
}

/// Draws a soft black shadow of `parts`, offset down and right by half the width (at least
/// 1 px at 1x) and blurred by about the width (at most [`MAX_SHADOW_BLUR`] px). It is computed
/// over the output plus a halo, so a shape outside an export crop still casts into it. Fails
/// with `bad_params` when that buffer would be over [`MAX_SHADOW_PIXELS`].
fn draw_shadow(
    out: &mut PixmapMut<'_>,
    parts: &Parts,
    body: &Stroke,
    w: f64,
    scale: f64,
) -> Result<(), Error> {
    let offset = (w / 2.0).max(scale) as f32;
    let blur = ((w / 3.0).round() as usize).clamp(1, MAX_SHADOW_BLUR);
    // `Path::stroke` ignores dashes, so dash the shaft first.
    let solid = Stroke {
        dash: None,
        ..body.clone()
    };
    let shaft = parts
        .shaft
        .as_ref()
        .and_then(|p| match &body.dash {
            Some(d) => p.dash(d, 1.0),
            None => Some(p.clone()),
        })
        .and_then(|p| p.stroke(&solid, 1.0));
    let shapes: Vec<&Path> = shaft.iter().chain(parts.heads.iter()).collect();
    let Some(bounds) = shapes.iter().map(|p| p.bounds()).reduce(|a, b| {
        tiny_skia::Rect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        )
        .unwrap_or(a)
    }) else {
        return Ok(());
    };
    let margin = (3 * blur + 2) as f32;
    let l = (bounds.left() + offset - margin).floor().max(-margin);
    let t = (bounds.top() + offset - margin).floor().max(-margin);
    let r = (bounds.right() + offset + margin)
        .ceil()
        .min(out.width() as f32 + margin);
    let b = (bounds.bottom() + offset + margin)
        .ceil()
        .min(out.height() as f32 + margin);
    if r <= l || b <= t {
        return Ok(());
    }
    if f64::from(r - l) * f64::from(b - t) > MAX_SHADOW_PIXELS as f64 {
        return Err(Error::bad_params(format!(
            "an annotation shadow would need over {MAX_SHADOW_PIXELS} px; use a smaller scale"
        )));
    }
    // Checked above, so the casts cannot truncate.
    let (bw, bh) = ((r - l) as u32, (b - t) as u32);
    let Some(mut buf) = Pixmap::new(bw, bh) else {
        return Ok(());
    };
    let shift = Transform::from_translate(offset - l, offset - t);
    let black = paint(Color::from_rgba8(0, 0, 0, 255));
    for p in shapes {
        buf.fill_path(p, &black, FillRule::Winding, shift, None);
    }
    let (wu, hu) = (bw as usize, bh as usize);
    let mut a: Vec<u8> = buf.pixels().iter().map(|p| p.alpha()).collect();
    let mut tmp = vec![0u8; a.len()];
    for _ in 0..3 {
        box_pass(&a, &mut tmp, wu, hu, blur, true);
        box_pass(&tmp, &mut a, wu, hu, blur, false);
    }
    for (px, v) in buf.pixels_mut().iter_mut().zip(&a) {
        let alpha = (f64::from(*v) * SHADOW_OPACITY).round() as u8;
        *px = PremultipliedColorU8::from_rgba(0, 0, 0, alpha)
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }
    out.draw_pixmap(
        l as i32,
        t as i32,
        buf.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Ok(())
}

/// One pass of a box blur of radius `r` over `data` (`w` by `h`) into `tmp`; outside is zero.
fn box_pass(data: &[u8], tmp: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| {
        if horizontal {
            line * w + i
        } else {
            i * w + line
        }
    };
    let span = (2 * r + 1) as u32;
    for line in 0..lines {
        let mut sum: u32 = 0;
        for i in 0..=r.min(len.saturating_sub(1)) {
            sum += u32::from(data[idx(line, i)]);
        }
        for i in 0..len {
            tmp[idx(line, i)] = ((sum + span / 2) / span) as u8;
            if i + r + 1 < len {
                sum += u32::from(data[idx(line, i + r + 1)]);
            }
            if i >= r {
                sum -= u32::from(data[idx(line, i - r)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_walks_back_across_segments() {
        let mut p = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 4.0)];
        trim_end(&mut p, 6.0);
        assert_eq!(p, vec![(0.0, 0.0), (8.0, 0.0)]);
        let mut p = vec![(0.0, 0.0), (1.0, 0.0)];
        trim_end(&mut p, 5.0);
        assert_eq!(p, vec![(0.0, 0.0)]);
    }

    #[test]
    fn head_stays_within_the_hit_reach() {
        let reach = (HEAD_LENGTH.powi(2) + HEAD_HALF_WIDTH.powi(2)).sqrt();
        assert!(reach <= shade_core::arrow::HEAD_WIDTHS);
    }

    #[test]
    fn contrast_picks_the_far_end() {
        assert_eq!(
            contrast(Color::from_rgba8(255, 255, 0, 255)).to_rgba8(),
            [0, 0, 0, 255]
        );
        assert_eq!(
            contrast(Color::from_rgba8(200, 0, 0, 128)).to_rgba8(),
            [255, 255, 255, 128]
        );
    }
}
