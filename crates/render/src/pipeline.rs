//! The render pipeline: the one renderer for preview, export, clipboard, CLI and thumbnails.
//!
//! [`Renderer::render`] draws a [`Scene`] at a scale, in order (docs/architecture.md §6):
//!
//! 1. the frame background and shadow ([`crate::frame`]);
//! 2. the source image, with its crop and rotation applied, clipped to the frame's corners,
//!    then the border;
//! 3. the annotations, bottom to top, each through the draw function of its kind:
//!    [`crate::shapes`], [`crate::annot_text`] and [`crate::hide`].
//!
//! Preview and full-resolution export share this code; only the scale differs. At 1x the
//! screenshot's pixels are copied exactly. Every size is checked before anything is
//! allocated: an output wider or taller than [`crate::frame::MAX_SIDE`] or with more than
//! [`MAX_PIXELS`] pixels is refused with `bad_params`.
//!
//! A [`Scene`] is the renderer's view of a Snap document. `render` and `doc` share layer L1,
//! so the renderer has its own types and a higher crate maps `shade_doc::Document` onto them.

use shade_core::geometry::PixelRect;
use shade_core::image::MAX_PIXELS;
use shade_core::{Error, RgbaImage};
use tiny_skia::{IntSize, Pixmap, PixmapMut, PixmapRef, Transform};

use crate::annot_text::Text;
use crate::frame::{self, Frame, Layout};
use crate::hide::Hide;
use crate::shapes::Shape;
use crate::text::TextEngine;

/// The largest render scale.
pub const MAX_SCALE: f64 = 16.0;

/// The smallest render scale.
pub const MIN_SCALE: f64 = 1.0 / 256.0;

/// Everything one render draws.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    /// The source screenshot.
    pub source: &'a RgbaImage,
    /// The screenshot crop, in source pixels; `None` for the whole image.
    pub crop: Option<PixelRect>,
    /// Clockwise quarter turns of the cropped screenshot, taken modulo 4.
    pub rotation: u8,
    /// The frame around it.
    pub frame: &'a Frame<'a>,
    /// The crop of the framed result, in canvas pixels at 1x; `None` for all of it.
    pub export_crop: Option<PixelRect>,
    /// The annotations, bottom to top, in source pixels.
    pub items: &'a [Item],
}

/// One annotation, by kind. Each kind is drawn by its own module.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Pen, highlighter, line, arrow, rectangle and oval ([`crate::shapes`]).
    Shape(Shape),
    /// Text and number badges ([`crate::annot_text`]).
    Text(Text),
    /// Blur, pixelate and redact ([`crate::hide`]).
    Hide(Hide),
}

/// What an annotation's draw function gets besides the output pixmap.
pub struct DrawCtx<'a> {
    /// Source pixels to output pixels. Annotation geometry goes through this.
    pub to_output: Transform,
    /// Output pixels per source pixel.
    pub scale: f32,
    /// The whole source image, premultiplied, for hides that sample the pixels under them.
    pub source: PixmapRef<'a>,
    /// The layout at 1x.
    pub layout: &'a Layout,
    /// The shared text engine.
    pub text: &'a mut TextEngine,
}

/// The renderer. It owns the text engine, so keep one and reuse it across renders.
#[derive(Debug, Default)]
pub struct Renderer {
    text: TextEngine,
}

/// The output size for `layout` at `scale`, checked against the limits.
pub fn output_size(layout: &Layout, scale: f64) -> Result<(u32, u32), Error> {
    if !(MIN_SCALE..=MAX_SCALE).contains(&scale) {
        return Err(Error::bad_params(format!(
            "render scale must be in {MIN_SCALE}..={MAX_SCALE}"
        )));
    }
    let side = |v: u32| (f64::from(v) * scale).round().max(1.0);
    let (w, h) = (side(layout.view.width), side(layout.view.height));
    let max = f64::from(frame::MAX_SIDE);
    // MAX_SIDE^2 is exact in f64.
    if w > max || h > max || w * h > MAX_PIXELS as f64 {
        return Err(Error::bad_params(format!(
            "the render would be over {} px a side or {MAX_PIXELS} px in all",
            frame::MAX_SIDE
        )));
    }
    // Checked above, so the casts cannot truncate.
    Ok((w as u32, h as u32))
}

/// `image` as a premultiplied pixmap.
pub(crate) fn to_pixmap(image: &RgbaImage) -> Result<Pixmap, Error> {
    let mut data = image.pixels().to_vec();
    for px in data.as_chunks_mut::<4>().0 {
        *px = premultiply(*px);
    }
    IntSize::from_wh(image.width(), image.height())
        .and_then(|size| Pixmap::from_vec(data, size))
        .ok_or_else(|| Error::bad_params("an image must be at least 1x1 px"))
}

/// `pixmap` as a straight-alpha image.
pub fn to_image(pixmap: Pixmap) -> Result<RgbaImage, Error> {
    let (w, h) = (pixmap.width(), pixmap.height());
    RgbaImage::new(w, h, pixmap.take_demultiplied())
}

impl Renderer {
    /// A renderer with the bundled fonts loaded.
    pub fn new() -> Renderer {
        Renderer::default()
    }

    /// Lays `scene` out at 1x without drawing it.
    pub fn layout(scene: &Scene<'_>) -> Result<Layout, Error> {
        Layout::new(
            scene.source,
            scene.crop,
            scene.rotation,
            scene.frame,
            scene.export_crop,
        )
    }

    /// Renders `scene` at `scale` (1.0 for full resolution) into a straight-alpha image.
    ///
    /// At 1x, screenshot pixels that come out unchanged (not blended with anything) keep their
    /// exact straight-alpha bytes, which a premultiplied round trip would lose when translucent.
    pub fn render(&mut self, scene: &Scene<'_>, scale: f64) -> Result<RgbaImage, Error> {
        let out = self.render_pixmap(scene, scale)?;
        let exact = if scale == 1.0 {
            straight_pixels(&out, scene.source, &Renderer::layout(scene)?)
        } else {
            Vec::new()
        };
        let (w, h) = (out.width(), out.height());
        let mut bytes = out.take_demultiplied();
        for (i, px) in exact {
            if let Some(o) = bytes.get_mut(i..i + 4) {
                o.copy_from_slice(&px);
            }
        }
        RgbaImage::new(w, h, bytes)
    }

    /// Renders `scene` at `scale` into a premultiplied pixmap.
    pub fn render_pixmap(&mut self, scene: &Scene<'_>, scale: f64) -> Result<Pixmap, Error> {
        let layout = Renderer::layout(scene)?;
        let (w, h) = output_size(&layout, scale)?;
        let mut out =
            Pixmap::new(w, h).ok_or_else(|| Error::bad_params("the render size is not valid"))?;
        let source = to_pixmap(scene.source)?;
        let crop = layout.crop;
        let shot = if (crop.width, crop.height) == (source.width(), source.height()) {
            None
        } else {
            let rect = tiny_skia::IntRect::from_xywh(crop.x, crop.y, crop.width, crop.height);
            Some(
                rect.and_then(|r| source.clone_rect(r))
                    .ok_or_else(|| Error::bad_params("the screenshot crop is not valid"))?,
            )
        };

        frame::draw_background(&mut out, scene.frame, &layout, scale)?;
        frame::draw_shadow(&mut out, scene.frame, &layout, scale);
        frame::draw_shot(
            &mut out,
            shot.as_ref().unwrap_or(&source),
            scene.frame,
            &layout,
            scale,
        );
        frame::draw_border(&mut out, scene.frame, &layout, scale);

        let mut ctx = DrawCtx {
            to_output: layout
                .source_to_canvas()
                .post_concat(layout.canvas_to_output(scale)),
            scale: scale as f32,
            source: source.as_ref(),
            layout: &layout,
            text: &mut self.text,
        };
        let mut target = out.as_mut();
        for item in scene.items {
            draw_item(&mut target, item, &mut ctx)?;
        }
        Ok(out)
    }
}

/// The premultiplied form of a straight-alpha pixel, rounded as [`to_pixmap`] rounds it.
fn premultiply([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let m = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    [m(r), m(g), m(b), a]
}

/// The translucent shot pixels of a 1x render whose premultiplied value is the source's own,
/// as (byte index in the output, the source's straight-alpha bytes). Putting these back keeps
/// the exact bytes a premultiplied round trip would lose.
fn straight_pixels(out: &Pixmap, source: &RgbaImage, layout: &Layout) -> Vec<(usize, [u8; 4])> {
    let mut found = Vec::new();
    let Some(to_source) = layout.source_to_canvas().invert() else {
        return found;
    };
    let (vx, vy) = (i64::from(layout.view.x), i64::from(layout.view.y));
    let shot = layout.shot;
    let (sx0, sy0) = (i64::from(shot.x), i64::from(shot.y));
    // The shot clipped to the view, in canvas pixels.
    let x0 = sx0.max(vx);
    let y0 = sy0.max(vy);
    let x1 = (sx0 + i64::from(shot.width)).min(vx + i64::from(layout.view.width));
    let y1 = (sy0 + i64::from(shot.height)).min(vy + i64::from(layout.view.height));
    let stride = i64::from(source.width()) * 4;
    let w = i64::from(out.width());
    for y in y0..y1 {
        for x in x0..x1 {
            let mut p = [tiny_skia::Point::from_xy(x as f32 + 0.5, y as f32 + 0.5)];
            to_source.map_points(&mut p);
            let (px, py) = (p[0].x.floor() as i64, p[0].y.floor() as i64);
            let oi = (y - vy) * w + (x - vx);
            let (Ok(si), Ok(oi)) = (usize::try_from(py * stride + px * 4), usize::try_from(oi))
            else {
                continue;
            };
            let (Some(&[r, g, b, a]), Some(o)) =
                (source.pixels().get(si..si + 4), out.pixels().get(oi))
            else {
                continue;
            };
            if a == 255 {
                continue;
            }
            if premultiply([r, g, b, a]) == [o.red(), o.green(), o.blue(), o.alpha()] {
                found.push((oi * 4, [r, g, b, a]));
            }
        }
    }
    found
}

/// Draws one annotation through the function of its kind.
fn draw_item(out: &mut PixmapMut<'_>, item: &Item, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    match item {
        Item::Shape(s) => crate::shapes::draw(out, s, ctx),
        Item::Text(t) => crate::annot_text::draw(out, t, ctx),
        Item::Hide(h) => crate::hide::draw(out, h, ctx),
    }
}
