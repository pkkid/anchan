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
//! Before step 1, every source pixel under a redact is painted over in the redact's color
//! ([`crate::hide::redact_source`]), so no draw step can ever read what a redact covers.
//!
//! Preview and full-resolution export share this code; only the scale differs. At 1x the
//! screenshot's pixels are copied exactly. Every size is checked before anything is
//! allocated: an output wider or taller than [`crate::frame::MAX_SIDE`] or with more than
//! [`MAX_PIXELS`] pixels is refused with `bad_params`.
//!
//! A [`Scene`] is the renderer's view of a Snap document. `render` and `doc` share layer L1,
//! so the renderer has its own types and a higher crate maps `shade_doc::Document` onto them.

use std::sync::atomic::{AtomicU64, Ordering};

use shade_core::geometry::PixelRect;
use shade_core::image::MAX_PIXELS;
use shade_core::{Error, RgbaImage};
use tiny_skia::{IntSize, Pixmap, PixmapMut, PixmapRef, Transform};

use crate::annot_text::Text;
use crate::frame::{self, Frame, Layout};
use crate::hide::{Hide, Patches};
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
    /// The content box's corner radius in 1x pixels (already clamped), which the shot is
    /// clipped to and hides are too.
    pub radius: f32,
    /// The shared text engine.
    pub text: &'a mut TextEngine,
    /// The blur and pixelate patches kept from the last render on the same base.
    pub patches: &'a mut Patches,
}

/// The renderer. It owns the text engine, so keep one and reuse it across renders.
#[derive(Debug, Default)]
pub struct Renderer {
    text: TextEngine,
    /// Blur and pixelate patches, kept while renders reuse one [`Base`]: a hide that did not
    /// change is not blurred again (a drag of another annotation redraws every hide).
    patches: Patches,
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
    let mut bytes = pixmap.take();
    demultiply(&mut bytes, w, None);
    RgbaImage::new(w, h, bytes)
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
        straight(out, scene, scale)
    }

    /// Renders `scene` at `scale` into a premultiplied pixmap.
    pub fn render_pixmap(&mut self, scene: &Scene<'_>, scale: f64) -> Result<Pixmap, Error> {
        let mut base = Renderer::base(scene, scale)?;
        // A one-off render takes the base's pixels instead of copying them.
        let empty = Pixmap::new(1, 1).ok_or_else(|| Error::internal("no 1x1 pixmap"))?;
        let mut out = std::mem::replace(&mut base.out, empty);
        self.draw_items(&mut out, &base, scene)?;
        Ok(out)
    }

    /// The part of a render of `scene` at `scale` that its annotations do not draw: the
    /// frame, shadow, shot and border, and the redacted source that hides sample. Only the
    /// scene's redacts change it (they paint over the source first).
    ///
    /// Keep it while those inputs stay the same and pass it to [`Renderer::render_on`] with
    /// each new set of annotations: a drag then redraws only the annotations.
    pub fn base(scene: &Scene<'_>, scale: f64) -> Result<Base, Error> {
        let layout = Renderer::layout(scene)?;
        let (w, h) = output_size(&layout, scale)?;
        frame::shadow_region(scene.frame, &layout, scale, (w, h))?;
        let mut out =
            Pixmap::new(w, h).ok_or_else(|| Error::bad_params("the render size is not valid"))?;
        let mut source = to_pixmap(scene.source)?;
        // Before anything reads the source, so no pixel under a redact reaches the output.
        crate::hide::redact_source(&mut source, scene.items);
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
        frame::draw_shadow(&mut out, scene.frame, &layout, scale)?;
        frame::draw_shot(
            &mut out,
            shot.as_ref().unwrap_or(&source),
            scene.frame,
            &layout,
            scale,
        );
        frame::draw_border(&mut out, scene.frame, &layout, scale);
        let radius = frame::clamped_radius(scene.frame.radius, &layout);
        static NEXT_BASE: AtomicU64 = AtomicU64::new(0);
        Ok(Base {
            id: NEXT_BASE.fetch_add(1, Ordering::Relaxed),
            scale,
            layout,
            source,
            out,
            radius,
        })
    }

    /// Renders `scene` onto `out` from its `base`: the base's pixels, then the annotations.
    /// `out` is reused when it already has the base's size. The pixels are those
    /// [`Renderer::render_pixmap`] gives, as long as `base` was made from the same scene with
    /// the same redacts.
    pub fn render_on(
        &mut self,
        out: &mut Pixmap,
        base: &Base,
        scene: &Scene<'_>,
    ) -> Result<(), Error> {
        if (out.width(), out.height()) == (base.out.width(), base.out.height()) {
            out.data_mut().copy_from_slice(base.out.data());
        } else {
            *out = base.out.clone();
        }
        self.draw_items(out, base, scene)
    }

    /// Draws `scene`'s annotations onto `out`, bottom to top.
    fn draw_items(
        &mut self,
        out: &mut Pixmap,
        base: &Base,
        scene: &Scene<'_>,
    ) -> Result<(), Error> {
        let scale = base.scale;
        let mut ctx = DrawCtx {
            to_output: base
                .layout
                .source_to_canvas()
                .post_concat(base.layout.canvas_to_output(scale)),
            scale: scale as f32,
            source: base.source.as_ref(),
            layout: &base.layout,
            radius: base.radius,
            text: &mut self.text,
            patches: &mut self.patches,
        };
        ctx.patches.begin(base.id);
        let mut target = out.as_mut();
        let drawn = scene
            .items
            .iter()
            .try_for_each(|item| draw_item(&mut target, item, &mut ctx));
        ctx.patches.end();
        drawn
    }
}

/// What [`Renderer::base`] draws once for many renders of the same frame and screenshot.
#[derive(Debug, Clone)]
pub struct Base {
    /// Unique to this base (its clones share it: they hold the same source), so cached
    /// patches never outlive the source they were made from.
    id: u64,
    scale: f64,
    layout: Layout,
    /// The source, premultiplied and redacted.
    source: Pixmap,
    /// The frame, shadow, shot and border.
    out: Pixmap,
    radius: f32,
}

impl Base {
    /// The scale it was drawn at.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The output size.
    pub fn size(&self) -> (u32, u32) {
        (self.out.width(), self.out.height())
    }
}

/// `out`, a premultiplied render of `scene` at `scale`, in straight alpha, as
/// [`Renderer::render`] gives it.
pub fn straight(out: Pixmap, scene: &Scene<'_>, scale: f64) -> Result<RgbaImage, Error> {
    let layout = Renderer::layout(scene)?;
    let (w, h) = (out.width(), out.height());
    let mut bytes = out.take();
    // Recover exact bytes from the redacted source, never from what a redact covers.
    let redacted = if scale == 1.0 {
        crate::hide::redact_image(scene.source, scene.items)?
    } else {
        None
    };
    let source = redacted.as_ref().unwrap_or(scene.source);
    demultiply(&mut bytes, w, (scale == 1.0).then_some((source, &layout)));
    RgbaImage::new(w, h, bytes)
}

/// The premultiplied form of a straight-alpha pixel, rounded as [`to_pixmap`] rounds it.
fn premultiply([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let m = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    [m(r), m(g), m(b), a]
}

/// Turns premultiplied `bytes` (`w` wide) into straight alpha in place. With `exact` (a 1x
/// render), a shot pixel whose value is the source's own premultiplied value gets the source's
/// straight bytes back, which demultiplying would lose when translucent.
fn demultiply(bytes: &mut [u8], w: u32, exact: Option<(&RgbaImage, &Layout)>) {
    let w = i64::from(w);
    let exact = exact.and_then(|(source, layout)| {
        let to_source = layout.source_to_canvas().invert()?;
        let v = layout.view;
        let shot = layout.shot;
        // The shot in output pixels (the view's origin is the output's).
        let x0 = i64::from(shot.x) - i64::from(v.x);
        let y0 = i64::from(shot.y) - i64::from(v.y);
        let bounds = (
            x0,
            y0,
            x0 + i64::from(shot.width),
            y0 + i64::from(shot.height),
        );
        Some((source, to_source, i64::from(v.x), i64::from(v.y), bounds))
    });
    for (i, px) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = px[3];
        if a == 255 {
            continue;
        }
        if let Some((source, to_source, vx, vy, (x0, y0, x1, y1))) = exact {
            let (x, y) = (i as i64 % w, i as i64 / w);
            if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                let mut p = [tiny_skia::Point::from_xy(
                    (x + vx) as f32 + 0.5,
                    (y + vy) as f32 + 0.5,
                )];
                to_source.map_points(&mut p);
                let (sx, sy) = (p[0].x.floor(), p[0].y.floor());
                if sx >= 0.0 && sy >= 0.0 {
                    // Non-negative and within the source when inside the shot.
                    let si = (sy as usize * source.width() as usize + sx as usize) * 4;
                    if let Some(&[r, g, b, sa]) = source.pixels().get(si..si + 4)
                        && premultiply([r, g, b, sa]) == *px
                    {
                        *px = [r, g, b, sa];
                        continue;
                    }
                }
            }
        }
        if a == 0 {
            *px = [0; 4];
        } else {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            }
        }
    }
}

/// Draws one annotation through the function of its kind.
fn draw_item(out: &mut PixmapMut<'_>, item: &Item, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    match item {
        Item::Shape(s) => crate::shapes::draw(out, s, ctx),
        Item::Text(t) => crate::annot_text::draw(out, t, ctx),
        Item::Hide(h) => crate::hide::draw(out, h, ctx),
    }
}
