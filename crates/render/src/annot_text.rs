//! Text annotations and number badges.
//!
//! Geometry is in source pixels and goes through [`DrawCtx::to_output`]; font sizes, padding,
//! radii and badge sizes scale by [`DrawCtx::scale`]. Text is laid out and drawn with the shared
//! [`DrawCtx::text`] engine ([`crate::text`]).
//!
//! Each annotation is drawn upright into its own pixmap at the output scale, then placed with
//! the source-to-output transform, so it turns with the screenshot. That transform is a quarter
//! turn and a uniform scale, so the placement is rounded to whole pixels and copied without
//! resampling: glyphs stay as sharp as the text engine draws them.
//!
//! | Background | How it is drawn |
//! |---|---|
//! | none | the glyphs only |
//! | pill | a capsule around the text box, padded by [`PAD_X`] and [`PAD_Y`] of the size |
//! | box | the same padded box with the style's corner radius |
//! | outline | the glyphs dilated by [`OUTLINE`] of the size (at least 1 px) under them |
//!
//! The background color is drawn at the background opacity; the text keeps its own alpha. The
//! text box (what the editor hit-tests) starts at the origin; a pill or box pads out from it.
//!
//! A number badge is a filled circle of its diameter with its number centered in bold, at
//! [`BADGE_DIGITS`] of the diameter and shrunk to fit when the number is long. The number is
//! given by the caller: the badge's position among the document's badges, so removing one
//! renumbers the rest.

use shade_core::{Color, Error, Point};
use tiny_skia::{
    FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint,
    PremultipliedColorU8, Transform,
};

use crate::frame::{paint_color, rounded_rect};
use crate::pipeline::DrawCtx;
use crate::text::{Align, Family, SIZE_RANGE, TextLayout, TextStyle};

/// Horizontal padding of a pill or box background, as a multiple of the font size.
pub const PAD_X: f32 = 0.4;

/// Vertical padding of a pill or box background, as a multiple of the font size.
pub const PAD_Y: f32 = 0.2;

/// The outline background's reach around each glyph, as a multiple of the font size.
pub const OUTLINE: f32 = 0.08;

/// How far glyph ink may reach past the text box, as a multiple of the font size.
const INK: f32 = 0.5;

/// A badge's digit size, as a multiple of its diameter.
pub const BADGE_DIGITS: f32 = 0.55;

/// The widest a badge's number may be, as a multiple of its diameter.
const BADGE_FIT: f32 = 0.8;

/// What sits behind a text annotation.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TextBackground {
    /// Bare text.
    #[default]
    None,
    /// A fully rounded capsule.
    Pill,
    /// A box with corners rounded by `radius` source pixels.
    Box {
        /// Corner radius, clamped to half the shorter side.
        radius: f64,
    },
    /// An outline around the glyphs.
    Outline,
}

/// A text annotation or number badge, in source pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    /// Text whose box has its top-left at `origin`.
    Text {
        /// Top-left of the text box.
        origin: Point,
        /// The text; `\n` breaks lines.
        text: String,
        /// Face, size (source pixels), weight, slant, alignment and color.
        style: TextStyle,
        /// What sits behind the text.
        background: TextBackground,
        /// The background's color.
        background_color: Color,
        /// The background's opacity, `0.0..=1.0`.
        background_opacity: f64,
    },
    /// A numbered step badge centered on `center`.
    Number {
        /// The badge center.
        center: Point,
        /// The number shown.
        number: usize,
        /// The badge diameter.
        diameter: f64,
        /// The badge fill.
        color: Color,
        /// The digit color.
        text_color: Color,
    },
}

/// Draws `text` onto `out`. Fails with `bad_params` for a size or diameter that is not a finite
/// positive number. Only the part that lands on `out` is drawn.
pub fn draw(out: &mut PixmapMut<'_>, text: &Text, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    match text {
        Text::Text {
            origin,
            text,
            style,
            background,
            background_color,
            background_opacity,
        } => draw_text(
            out,
            ctx,
            *origin,
            text,
            style,
            *background,
            background_color.with_alpha(background_color.a() * background_opacity.clamp(0.0, 1.0)),
        ),
        Text::Number {
            center,
            number,
            diameter,
            color,
            text_color,
        } => draw_badge(out, ctx, *center, *number, *diameter, *color, *text_color),
    }
}

fn draw_text(
    out: &mut PixmapMut<'_>,
    ctx: &mut DrawCtx<'_>,
    origin: Point,
    text: &str,
    style: &TextStyle,
    background: TextBackground,
    bg: Result<Color, shade_core::ValueError>,
) -> Result<(), Error> {
    let s = ctx.scale;
    let size = scaled(style.size, s)?;
    let Some(size) = size else {
        return Ok(());
    };
    let layout = ctx.text.layout(text, &TextStyle { size, ..*style }, None)?;
    let bg = bg.map_err(|e| Error::bad_params(e.to_string()))?;
    let (pad_x, pad_y) = match background {
        TextBackground::None => (0.0, 0.0),
        TextBackground::Pill | TextBackground::Box { .. } => (size * PAD_X, size * PAD_Y),
        TextBackground::Outline => {
            let r = outline_reach(size);
            (r, r)
        }
    };
    // The background box, in output pixels from the top-left of the text box.
    let (bx, by) = (-pad_x, -pad_y);
    let (bw, bh) = (layout.width() + 2.0 * pad_x, layout.height() + 2.0 * pad_y);
    // Glyph ink (an italic slant, a bold overshoot) can reach past the text box.
    let ink = size * INK;
    let Some(mut sheet) = Sheet::new(
        out,
        ctx,
        origin,
        [bx - ink, by - ink, bw + 2.0 * ink, bh + 2.0 * ink],
        // Glyphs just off the output still grow an outline onto it.
        if background == TextBackground::Outline {
            pad_x.round()
        } else {
            0.0
        },
    ) else {
        return Ok(());
    };
    match background {
        TextBackground::None => {}
        TextBackground::Pill => sheet.fill_box([bx, by, bw, bh], bh / 2.0, bg),
        TextBackground::Box { radius } => sheet.fill_box([bx, by, bw, bh], radius as f32 * s, bg),
        TextBackground::Outline => {
            let solid = TextStyle {
                size,
                color: Color::BLACK,
                ..*style
            };
            let solid = ctx.text.layout(text, &solid, None)?;
            sheet.outline(ctx, &solid, pad_x, bg);
        }
    }
    sheet.text(ctx, &layout, 0.0, 0.0);
    sheet.place(out);
    Ok(())
}

fn draw_badge(
    out: &mut PixmapMut<'_>,
    ctx: &mut DrawCtx<'_>,
    center: Point,
    number: usize,
    diameter: f64,
    color: Color,
    text_color: Color,
) -> Result<(), Error> {
    if !diameter.is_finite() || diameter < 0.0 {
        return Err(Error::bad_params(format!(
            "a badge diameter must be a non-negative number of px, got {diameter}"
        )));
    }
    let d = diameter as f32 * ctx.scale;
    let r = d / 2.0;
    let Some(mut sheet) = Sheet::new(out, ctx, center, [-r, -r, d, d], 0.0) else {
        return Ok(());
    };
    if let Some(circle) = PathBuilder::from_circle(0.0, 0.0, r) {
        sheet.fill(&circle, color);
    }
    let digits = number.to_string();
    let mut style = TextStyle {
        family: Family::Sans,
        size: d * BADGE_DIGITS,
        bold: true,
        italic: false,
        align: Align::Center,
        color: text_color,
        line_height: 1.0,
    };
    if style.size >= SIZE_RANGE.0 {
        style.size = style.size.min(SIZE_RANGE.1);
        let mut layout = ctx.text.layout(&digits, &style, None)?;
        if layout.width() > d * BADGE_FIT {
            style.size = (style.size * d * BADGE_FIT / layout.width()).max(SIZE_RANGE.0);
            layout = ctx.text.layout(&digits, &style, None)?;
        }
        sheet.text(ctx, &layout, -layout.width() / 2.0, -layout.height() / 2.0);
    }
    sheet.place(out);
    Ok(())
}

/// A source font size at output scale `s`, clamped to the text engine's range; `None` when it
/// would be under a pixel (a tiny preview), so nothing is drawn.
fn scaled(size: f32, s: f32) -> Result<Option<f32>, Error> {
    if !size.is_finite() || size <= 0.0 {
        return Err(Error::bad_params(format!(
            "font size must be a positive number of px, got {size}"
        )));
    }
    let out = size * s;
    Ok((out >= SIZE_RANGE.0).then_some(out.min(SIZE_RANGE.1)))
}

/// The outline's reach for text of `size` output pixels.
fn outline_reach(size: f32) -> f32 {
    (size * OUTLINE).max(1.0)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(paint_color(c));
    p.anti_alias = true;
    p
}

/// One annotation drawn upright at output scale, then placed on the output.
///
/// Drawing coordinates are output pixels from the annotation's anchor (a text box's top-left,
/// a badge's center). Only the part that lands on the output is allocated, so a huge annotation
/// mostly off the render costs no more than the render itself.
struct Sheet {
    pixmap: Pixmap,
    /// The drawing coordinates of the pixmap's top-left.
    left: f32,
    top: f32,
    /// Drawing coordinates to output pixels.
    to_out: Transform,
}

impl Sheet {
    /// A sheet for drawing within `[x, y, w, h]` around the anchor at source point `at`, or
    /// `None` when none of it lands on `out`. The sheet reaches `bleed` pixels past the
    /// output's edges, for drawing that spreads (an outline) from what lies just outside.
    fn new(
        out: &PixmapMut<'_>,
        ctx: &DrawCtx<'_>,
        at: Point,
        [x, y, w, h]: [f32; 4],
        bleed: f32,
    ) -> Option<Sheet> {
        let s = ctx.scale;
        let t = ctx
            .to_output
            .pre_translate(at.x() as f32, at.y() as f32)
            .pre_scale(1.0 / s, 1.0 / s);
        // A quarter turn and a uniform scale cancel to an exact quarter turn, so snapping the
        // offset to whole pixels lets the copy skip resampling.
        let to_out = Transform::from_row(
            t.sx.round(),
            t.ky.round(),
            t.kx.round(),
            t.sy.round(),
            t.tx.round(),
            t.ty.round(),
        );
        // The output in drawing coordinates, met with the drawing's bounds.
        let mut corners = [
            tiny_skia::Point::from_xy(0.0, 0.0),
            tiny_skia::Point::from_xy(out.width() as f32, out.height() as f32),
        ];
        to_out.invert()?.map_points(&mut corners);
        let [a, b] = corners;
        let left = x.max(a.x.min(b.x) - bleed).floor();
        let top = y.max(a.y.min(b.y) - bleed).floor();
        let right = (x + w).min(a.x.max(b.x) + bleed).ceil();
        let bottom = (y + h).min(a.y.max(b.y) + bleed).ceil();
        if !(right > left && bottom > top) {
            return None;
        }
        // At most the output's size (checked against the limits) plus the bleed.
        let pixmap = Pixmap::new((right - left) as u32, (bottom - top) as u32)?;
        Some(Sheet {
            pixmap,
            left,
            top,
            to_out,
        })
    }

    fn shift(&self) -> Transform {
        Transform::from_translate(-self.left, -self.top)
    }

    fn fill(&mut self, path: &tiny_skia::Path, color: Color) {
        let shift = self.shift();
        self.pixmap
            .fill_path(path, &paint(color), FillRule::Winding, shift, None);
    }

    /// Fills the box `[x, y, w, h]`, corners rounded by `r` (clamped).
    fn fill_box(&mut self, [x, y, w, h]: [f32; 4], r: f32, color: Color) {
        let r = r.max(0.0).min(w.min(h) / 2.0);
        if let Some(path) = tiny_skia::Rect::from_xywh(x, y, w, h).and_then(|b| rounded_rect(b, r))
        {
            self.fill(&path, color);
        }
    }

    /// Draws `layout` with the top-left of its text box at `(x, y)`.
    fn text(&mut self, ctx: &mut DrawCtx<'_>, layout: &TextLayout, x: f32, y: f32) {
        ctx.text.draw(
            &mut self.pixmap.as_mut(),
            layout,
            x - self.left,
            y - self.top,
        );
    }

    /// Draws the glyphs of `solid` (laid out in `color` made opaque, text box at the anchor)
    /// dilated by a disk of radius `r`, as one layer at `color`'s alpha so overlaps do not
    /// darken.
    fn outline(&mut self, ctx: &mut DrawCtx<'_>, solid: &TextLayout, r: f32, color: Color) {
        let (w, h) = (self.pixmap.width() as usize, self.pixmap.height() as usize);
        let Some(mut ring) = Pixmap::new(self.pixmap.width(), self.pixmap.height()) else {
            return;
        };
        ctx.text
            .draw(&mut ring.as_mut(), solid, -self.left, -self.top);
        let mask: Vec<u8> = ring.pixels().iter().map(|p| p.alpha()).collect();
        // Whole pixels: the glyph mask keeps the edge antialiased.
        let grown = dilate(&mask, w, h, r.round());
        let [cr, cg, cb, _] = color.to_rgba8();
        let m = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        for (px, &a) in ring.pixels_mut().iter_mut().zip(&grown) {
            *px = PremultipliedColorU8::from_rgba(m(cr, a), m(cg, a), m(cb, a), a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
        let paint = PixmapPaint {
            opacity: color.a() as f32,
            ..PixmapPaint::default()
        };
        self.pixmap
            .draw_pixmap(0, 0, ring.as_ref(), &paint, Transform::identity(), None);
    }

    /// Copies the sheet onto `out`.
    fn place(self, out: &mut PixmapMut<'_>) {
        let paint = PixmapPaint {
            quality: FilterQuality::Nearest,
            ..PixmapPaint::default()
        };
        let t = self.to_out.pre_translate(self.left, self.top);
        out.draw_pixmap(0, 0, self.pixmap.as_ref(), &paint, t, None);
    }
}

/// The grey `mask` (`w` by `h`) dilated by a disk of radius `r`: each pixel takes the largest
/// value within `r` of it. A sliding window maximum per row offset keeps it `O(w h r)`.
fn dilate(mask: &[u8], w: usize, h: usize, r: f32) -> Vec<u8> {
    let mut out = vec![0u8; mask.len()];
    let reach = r.max(0.0).floor() as usize;
    let mut window = std::collections::VecDeque::new();
    for dy in 0..=reach {
        let half = (r * r - (dy * dy) as f32).max(0.0).sqrt().floor() as usize;
        for src_y in 0..h {
            let Some(row) = mask.get(src_y * w..(src_y + 1) * w) else {
                continue;
            };
            if row.iter().all(|&a| a == 0) {
                continue;
            }
            // The row's maximum over [x - half, x + half] for every x.
            window.clear();
            let mut maxes = vec![0u8; w];
            for x in 0..w + half {
                if x < w {
                    while window.back().is_some_and(|&j: &usize| row[j] <= row[x]) {
                        window.pop_back();
                    }
                    window.push_back(x);
                }
                if x >= half {
                    let c = x - half;
                    while window.front().is_some_and(|&j| j + half < c) {
                        window.pop_front();
                    }
                    if let (Some(&j), Some(m)) = (window.front(), maxes.get_mut(c)) {
                        *m = row[j];
                    }
                }
            }
            let targets = [src_y.checked_sub(dy), src_y.checked_add(dy)];
            for y in targets.into_iter().flatten().filter(|&y| y < h) {
                for (o, &m) in out[y * w..(y + 1) * w].iter_mut().zip(&maxes) {
                    *o = (*o).max(m);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dilate_grows_a_dot_into_a_solid_disk() {
        // A large radius, where shifted copies would leave scallops: every pixel within the
        // radius is filled and none outside it.
        let (w, h, r) = (101usize, 91usize, 40.0f32);
        let mut mask = vec![0u8; w * h];
        mask[45 * w + 50] = 200;
        let out = dilate(&mask, w, h, r);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - 50.0, y as f32 - 45.0);
                let inside = dy.abs() <= r && dx.abs() <= (r * r - dy * dy).sqrt().floor();
                assert_eq!(out[y * w + x], if inside { 200 } else { 0 }, "({x}, {y})");
            }
        }
    }

    #[test]
    fn dilate_keeps_the_largest_value_and_a_zero_radius_is_identity() {
        let mask = [0, 10, 0, 0, 90, 0];
        assert_eq!(dilate(&mask, 6, 1, 1.0), [10, 10, 10, 90, 90, 90]);
        assert_eq!(dilate(&mask, 3, 2, 0.0), mask);
    }
}
