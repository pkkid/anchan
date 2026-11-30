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

use shade_core::image::MAX_PIXELS;
use shade_core::{Color, Error, Point};
use tiny_skia::{
    FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform,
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

/// Draws `text` onto `out`. Fails with `bad_params` for a size that is not finite or a text box
/// too large to draw.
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
    let (w, h) = (layout.width() + 2.0 * pad_x, layout.height() + 2.0 * pad_y);
    let Some(mut sheet) = sheet(w, h)? else {
        return Ok(());
    };
    match background {
        TextBackground::None => {}
        TextBackground::Pill => fill_box(&mut sheet, w, h, h / 2.0, bg),
        TextBackground::Box { radius } => fill_box(&mut sheet, w, h, radius as f32 * s, bg),
        TextBackground::Outline => {
            let solid = TextStyle {
                size,
                color: bg.with_alpha(1.0).unwrap_or(bg),
                ..*style
            };
            let solid = ctx.text.layout(text, &solid, None)?;
            outline(&mut sheet, ctx, &solid, pad_x, pad_y, bg.a());
        }
    }
    ctx.text.draw(&mut sheet.as_mut(), &layout, pad_x, pad_y);
    place(out, ctx, &sheet, origin, -pad_x, -pad_y);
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
    let Some(mut sheet) = sheet(d, d)? else {
        return Ok(());
    };
    let side = sheet.width() as f32;
    if let Some(circle) = PathBuilder::from_circle(side / 2.0, side / 2.0, d / 2.0) {
        sheet.fill_path(
            &circle,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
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
        let mut layout = ctx.text.layout(&digits, &style, None)?;
        if layout.width() > d * BADGE_FIT {
            style.size = (style.size * d * BADGE_FIT / layout.width()).max(SIZE_RANGE.0);
            layout = ctx.text.layout(&digits, &style, None)?;
        }
        let x = (side - layout.width()) / 2.0;
        let y = (side - layout.height()) / 2.0;
        ctx.text.draw(&mut sheet.as_mut(), &layout, x, y);
    }
    place(out, ctx, &sheet, center, -side / 2.0, -side / 2.0);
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

/// A transparent pixmap for a `w` by `h` drawing, or `None` when it is empty. Fails when it
/// would be over [`MAX_PIXELS`].
fn sheet(w: f32, h: f32) -> Result<Option<Pixmap>, Error> {
    let (w, h) = (w.ceil(), h.ceil());
    if !(w >= 1.0 && h >= 1.0) {
        return Ok(None);
    }
    if f64::from(w) * f64::from(h) > MAX_PIXELS as f64 {
        return Err(Error::bad_params(format!(
            "a text annotation would be over {MAX_PIXELS} px"
        )));
    }
    // Checked above, so the casts cannot truncate.
    Ok(Pixmap::new(w as u32, h as u32))
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(paint_color(c));
    p.anti_alias = true;
    p
}

/// Fills a `w` by `h` box at the sheet's origin, corners rounded by `r` (clamped).
fn fill_box(sheet: &mut Pixmap, w: f32, h: f32, r: f32, color: Color) {
    let r = r.max(0.0).min(w.min(h) / 2.0);
    if let Some(path) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h).and_then(|b| rounded_rect(b, r))
    {
        sheet.fill_path(
            &path,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Draws the glyphs of `solid` (laid out in an opaque color) dilated, as one layer at
/// `opacity` so overlaps do not darken.
fn outline(
    sheet: &mut Pixmap,
    ctx: &mut DrawCtx<'_>,
    solid: &TextLayout,
    x: f32,
    y: f32,
    opacity: f64,
) {
    let Some(mut ring) = Pixmap::new(sheet.width(), sheet.height()) else {
        return;
    };
    let r = x.min(y);
    // Sixteen directions around a circle plus two inner rings fill the dilation in solidly.
    for ring_r in [r, r * 2.0 / 3.0, r / 3.0] {
        for i in 0..16 {
            let a = i as f32 * std::f32::consts::TAU / 16.0;
            ctx.text.draw(
                &mut ring.as_mut(),
                solid,
                x + ring_r * a.cos(),
                y + ring_r * a.sin(),
            );
        }
    }
    let paint = PixmapPaint {
        opacity: opacity as f32,
        ..PixmapPaint::default()
    };
    sheet.draw_pixmap(0, 0, ring.as_ref(), &paint, Transform::identity(), None);
}

/// Draws `sheet` with its pixel `(-dx, -dy)` (output scale) at source point `at`.
fn place(out: &mut PixmapMut<'_>, ctx: &DrawCtx<'_>, sheet: &Pixmap, at: Point, dx: f32, dy: f32) {
    let s = ctx.scale;
    let t = ctx
        .to_output
        .pre_translate(at.x() as f32, at.y() as f32)
        .pre_scale(1.0 / s, 1.0 / s)
        .pre_translate(dx, dy);
    // A quarter turn and a uniform scale cancel to an exact quarter turn, so snapping the
    // offset to whole pixels lets the copy skip resampling.
    let t = Transform::from_row(
        t.sx.round(),
        t.ky.round(),
        t.kx.round(),
        t.sy.round(),
        t.tx.round(),
        t.ty.round(),
    );
    let paint = PixmapPaint {
        quality: FilterQuality::Nearest,
        ..PixmapPaint::default()
    };
    out.draw_pixmap(0, 0, sheet.as_ref(), &paint, t, None);
}
