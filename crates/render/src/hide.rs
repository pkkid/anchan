//! Hides: blur, pixelate and redact.
//!
//! A hide covers its rect (in source pixels, through [`DrawCtx::to_output`]) in one of three
//! outlines: a rectangle, a rectangle with [`ROUNDED_RADIUS`] corners, or the ellipse inside
//! the rect. It is always clipped to the shot crop, so it never shows pixels the crop removed,
//! and to the frame's rounded corners, like the shot.
//!
//! | Mode | How it is drawn |
//! |---|---|
//! | blur | three box-blur passes over the source pixels, radius from [`blur_radius`] |
//! | pixelate | the average of each [`block_size`] square, the grid anchored at the rect's corner |
//! | redact | a solid box in the hide's color, always opaque; strength is ignored |
//!
//! Blur and pixelate sample [`DrawCtx::source`] at render time and work in source pixels, so a
//! hide looks the same at every scale and stays correct when it moves or the frame changes.
//! Their pixels depend only on that source and the hide, so renders on one base keep them
//! ([`Patches`]): a drag of another annotation does not blur every hide again.
//! Blur reads past the hide's edge (into visible pixels only: never past the crop, where the
//! edge pixels repeat); pixelate averages only pixels under the hide.
//!
//! Redact never lets a pixel it covers out. The renderer calls [`redact_source`] before it
//! draws anything, which paints every source pixel whose center is inside a redact with the
//! redact color. Resampling at other scales, blurs and pixelates next to it, and the exact 1x
//! copy then only ever see the color, never the pixels under it. [`draw`] then paints the
//! redact in its place among the annotations, over anything drawn before it. A rectangle
//! redact snaps to those whole pixels, so it is crisp at 1x.

use shade_core::geometry::PixelRect;
use shade_core::{Color, Error, Rect, RgbaImage};
use tiny_skia::{
    FillRule, FilterQuality, Mask, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapMut, PixmapRef,
    PremultipliedColorU8, SpreadMode, Transform,
};

use crate::frame::{paint_color, rounded_rect};
use crate::pipeline::{DrawCtx, Item};

/// The box-blur radius at full strength, in source pixels. Three passes make it close to a
/// Gaussian with a standard deviation of about this much.
pub const MAX_BLUR_RADIUS: f64 = 20.0;

/// The pixelate block side at strength 0, in source pixels.
pub const MIN_BLOCK: f64 = 4.0;

/// The pixelate block side at full strength, in source pixels.
pub const MAX_BLOCK: f64 = 40.0;

/// The corner radius of a rounded hide, in source pixels (at most half the shorter side).
/// Shared with the canvas hit test through core.
pub const ROUNDED_RADIUS: f64 = shade_core::geometry::HIDE_CORNER_RADIUS;

/// How a hide covers the pixels under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// A blur of the source pixels.
    Blur,
    /// Square blocks of the source pixels.
    #[default]
    Pixelate,
    /// A solid, opaque box.
    Redact,
}

/// The outline of a hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outline {
    /// A plain rectangle.
    #[default]
    Rect,
    /// A rectangle with [`ROUNDED_RADIUS`] corners.
    Rounded,
    /// The ellipse inside the rect.
    Ellipse,
}

/// A blur, pixelate or redact annotation, in source pixels. It maps one to one from the
/// document's hide annotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hide {
    /// The bounds.
    pub rect: Rect,
    /// Blur, pixelate or redact.
    pub mode: Mode,
    /// How strongly blur and pixelate obscure, `0..=100`. Redact ignores it.
    pub strength: f64,
    /// Rectangle, rounded or ellipse.
    pub outline: Outline,
    /// The redact color; its alpha is ignored, a redact is always opaque.
    pub color: Color,
}

/// The box-blur radius for `strength` (`0..=100`), in source pixels: 1 to [`MAX_BLUR_RADIUS`].
pub fn blur_radius(strength: f64) -> usize {
    let s = strength.clamp(0.0, 100.0) / 100.0;
    // Bounded by MAX_BLUR_RADIUS, so the cast cannot truncate.
    (1.0 + s * (MAX_BLUR_RADIUS - 1.0)).round() as usize
}

/// The pixelate block side for `strength` (`0..=100`), in source pixels: [`MIN_BLOCK`] to
/// [`MAX_BLOCK`].
pub fn block_size(strength: f64) -> u32 {
    let s = strength.clamp(0.0, 100.0) / 100.0;
    // Bounded by MAX_BLOCK, so the cast cannot truncate.
    (MIN_BLOCK + s * (MAX_BLOCK - MIN_BLOCK)).round() as u32
}

/// Draws `hide` onto `out`. Fails with `bad_params` when a blur or pixelate strength is not in
/// `0..=100`.
pub fn draw(out: &mut PixmapMut<'_>, hide: &Hide, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    if hide.mode != Mode::Redact && !(0.0..=100.0).contains(&hide.strength) {
        return Err(Error::bad_params("a hide strength must be in 0..=100"));
    }
    let crop = ctx.layout.crop;
    let Some(region) = region(hide.rect, crop) else {
        return Ok(());
    };
    let to_out = ctx.to_output;
    let shape = match hide.mode {
        Mode::Redact if hide.outline == Outline::Rect => {
            snapped(hide.rect).and_then(pixel_rect_path)
        }
        _ => outline_path(hide),
    };
    let Some(shape) = shape.and_then(|p| p.transform(to_out)) else {
        return Ok(());
    };
    // Clip to the crop, and the frame's rounded corners, only when the hide reaches them.
    let mask = if within(hide.rect, crop) && ctx.radius <= 0.0 {
        None
    } else {
        let Some(m) = clip_mask(out, crop, ctx) else {
            return Ok(());
        };
        Some(m)
    };
    let scale = ctx.scale;
    let source = ctx.source;
    let (pixels, quality) = match hide.mode {
        Mode::Redact => {
            let mut paint = Paint::default();
            paint.set_color(paint_color(opaque(hide.color)));
            paint.anti_alias = true;
            out.fill_path(
                &shape,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                mask.as_ref(),
            );
            return Ok(());
        }
        Mode::Pixelate => {
            let block = block_size(hide.strength);
            let key = PatchKey::Pixelate {
                region,
                hide: *hide,
                block,
            };
            (
                ctx.patches
                    .get(key, || pixelate(source, region, hide, block)),
                FilterQuality::Nearest,
            )
        }
        Mode::Blur => (
            {
                let radius = blur_radius(hide.strength);
                let key = PatchKey::Blur {
                    region,
                    crop,
                    radius,
                };
                ctx.patches.get(key, || blur(source, region, crop, radius))
            },
            if scale == 1.0 {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
        ),
    };
    let Some(pixels) = pixels else {
        return Ok(());
    };
    let paint = Paint {
        shader: Pattern::new(
            pixels.as_ref(),
            SpreadMode::Pad,
            quality,
            1.0,
            Transform::from_translate(region.x as f32, region.y as f32).post_concat(to_out),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    out.fill_path(
        &shape,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        mask.as_ref(),
    );
    Ok(())
}

/// What a blur or pixelate patch was made from, besides the base's source.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PatchKey {
    Blur {
        region: PixelRect,
        crop: PixelRect,
        radius: usize,
    },
    Pixelate {
        region: PixelRect,
        hide: Hide,
        block: u32,
    },
}

#[derive(Debug)]
struct Patch {
    key: PatchKey,
    pixels: Pixmap,
    used: bool,
}

/// The blur and pixelate patches of the last render on one [`crate::pipeline::Base`].
///
/// A patch depends only on the base's redacted source and its [`PatchKey`], so a render on
/// the same base reuses the patch of every hide that did not change; the pixels are the same
/// as drawing it again. A render keeps only the patches it used.
#[derive(Debug, Default)]
pub struct Patches {
    base: Option<u64>,
    entries: Vec<Patch>,
}

impl Patches {
    /// Starts a render on the base numbered `base`. Another base drops every patch.
    pub(crate) fn begin(&mut self, base: u64) {
        if self.base != Some(base) {
            self.entries.clear();
            self.base = Some(base);
        }
        for p in &mut self.entries {
            p.used = false;
        }
    }

    /// Ends the render: drops the patches it did not use.
    pub(crate) fn end(&mut self) {
        self.entries.retain(|p| p.used);
    }

    /// The patch for `key`, made by `make` unless kept from the last render.
    fn get(&mut self, key: PatchKey, make: impl FnOnce() -> Option<Pixmap>) -> Option<&Pixmap> {
        let i = match self.entries.iter().position(|p| p.key == key) {
            Some(i) => i,
            None => {
                self.entries.push(Patch {
                    key,
                    pixels: make()?,
                    used: false,
                });
                self.entries.len() - 1
            }
        };
        let patch = self.entries.get_mut(i)?;
        patch.used = true;
        Some(&patch.pixels)
    }

    /// How many patches are kept.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Calls `paint(index, rgb)` for every pixel of a `w` by `h` image whose center is inside a
/// redact in `items`, with that redact's color. Later redacts come later.
fn each_redacted(items: &[Item], w: u32, h: u32, mut paint: impl FnMut(usize, [u8; 3])) {
    let (w, h) = (i64::from(w), i64::from(h));
    for item in items {
        let Item::Hide(hide) = item else {
            continue;
        };
        if hide.mode != Mode::Redact {
            continue;
        }
        let Some(bounds) = snapped_bounds(hide.rect) else {
            continue;
        };
        let (l, t) = (bounds.0.max(0), bounds.1.max(0));
        let (r, b) = (bounds.2.min(w), bounds.3.min(h));
        let [cr, cg, cb, _] = hide.color.to_rgba8();
        for y in t..b {
            for x in l..r {
                if covers(hide, x as f64 + 0.5, y as f64 + 0.5) {
                    // In bounds: 0 <= x < w and 0 <= y < h.
                    paint((y * w + x) as usize, [cr, cg, cb]);
                }
            }
        }
    }
}

/// A mask of the crop in output pixels, rounded at the content box's corners.
fn clip_mask(out: &PixmapMut<'_>, crop: PixelRect, ctx: &DrawCtx<'_>) -> Option<Mask> {
    let mut m = Mask::new(out.width(), out.height())?;
    m.fill_path(
        &pixel_rect_path(crop)?,
        FillRule::Winding,
        true,
        ctx.to_output,
    );
    if ctx.radius > 0.0 {
        let c = ctx.layout.content;
        let content =
            tiny_skia::Rect::from_xywh(c.x as f32, c.y as f32, c.width as f32, c.height as f32)?;
        let rounded = rounded_rect(content, ctx.radius)?;
        let to_out = ctx.layout.canvas_to_output(f64::from(ctx.scale));
        m.intersect_path(&rounded, FillRule::Winding, true, to_out);
    }
    Some(m)
}

/// Paints every pixel of `source` (premultiplied) whose center is inside a redact in `items`
/// with that redact's opaque color, so nothing drawn from the source can show what it covers.
pub(crate) fn redact_source(source: &mut Pixmap, items: &[Item]) {
    let (w, h) = (source.width(), source.height());
    let pixels = source.pixels_mut();
    each_redacted(items, w, h, |i, [r, g, b]| {
        if let (Some(px), Some(c)) = (
            pixels.get_mut(i),
            PremultipliedColorU8::from_rgba(r, g, b, 255),
        ) {
            *px = c;
        }
    });
}

/// `image` with [`redact_source`] applied, in straight alpha, or `None` when `items` has no
/// redact. The 1x export recovers exact source bytes from this, never from the original.
pub(crate) fn redact_image(image: &RgbaImage, items: &[Item]) -> Result<Option<RgbaImage>, Error> {
    let any = items
        .iter()
        .any(|i| matches!(i, Item::Hide(h) if h.mode == Mode::Redact));
    if !any {
        return Ok(None);
    }
    let mut bytes = image.pixels().to_vec();
    each_redacted(items, image.width(), image.height(), |i, [r, g, b]| {
        if let Some(px) = bytes.get_mut(i * 4..i * 4 + 4) {
            px.copy_from_slice(&[r, g, b, 255]);
        }
    });
    RgbaImage::new(image.width(), image.height(), bytes).map(Some)
}

/// `c` with full alpha.
fn opaque(c: Color) -> Color {
    let [r, g, b, _] = c.to_rgba8();
    Color::from_rgba8(r, g, b, 255)
}

/// Whether the pixel center `(x, y)` is inside `hide`'s outline. For a rectangle the edges are
/// inclusive, which is the set of whole pixels [`snapped`] gives.
fn covers(hide: &Hide, x: f64, y: f64) -> bool {
    let r = hide.rect;
    if x < r.x() || x > r.right() || y < r.y() || y > r.bottom() {
        return false;
    }
    match hide.outline {
        Outline::Rect => true,
        Outline::Rounded => {
            let rad = corner_radius(r);
            let dx = (r.x() + rad - x).max(x - (r.right() - rad)).max(0.0);
            let dy = (r.y() + rad - y).max(y - (r.bottom() - rad)).max(0.0);
            dx * dx + dy * dy <= rad * rad
        }
        Outline::Ellipse => {
            let (a, b) = (r.width() / 2.0, r.height() / 2.0);
            if a <= 0.0 || b <= 0.0 {
                return false;
            }
            let dx = (x - (r.x() + a)) / a;
            let dy = (y - (r.y() + b)) / b;
            dx * dx + dy * dy <= 1.0
        }
    }
}

fn corner_radius(r: Rect) -> f64 {
    ROUNDED_RADIUS.min(r.width().min(r.height()) / 2.0).max(0.0)
}

/// The whole pixels whose centers lie inside `r` (edges inclusive), as `(l, t, r, b)`, or
/// `None` when there are none.
fn snapped_bounds(r: Rect) -> Option<(i64, i64, i64, i64)> {
    // Pixel i's center i + 0.5 is in [lo, hi] when ceil(lo - 0.5) <= i <= floor(hi - 0.5).
    let lo = |v: f64| (v - 0.5).ceil();
    let hi = |v: f64| (v - 0.5).floor() + 1.0;
    let (l, t, rr, b) = (lo(r.x()), lo(r.y()), hi(r.right()), hi(r.bottom()));
    let lim = f64::from(i32::MAX);
    if !(l < rr && t < b) || [l, t, rr, b].iter().any(|v| v.abs() > lim) {
        return None;
    }
    // Checked against i32 above, so the casts cannot truncate.
    Some((l as i64, t as i64, rr as i64, b as i64))
}

/// [`snapped_bounds`] as a pixel rect.
fn snapped(r: Rect) -> Option<PixelRect> {
    let (l, t, rr, b) = snapped_bounds(r)?;
    Some(PixelRect {
        x: i32::try_from(l).ok()?,
        y: i32::try_from(t).ok()?,
        width: u32::try_from(rr - l).ok()?,
        height: u32::try_from(b - t).ok()?,
    })
}

fn pixel_rect_path(r: PixelRect) -> Option<Path> {
    tiny_skia::Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
        .map(PathBuilder::from_rect)
}

/// `hide`'s outline in source pixels.
fn outline_path(hide: &Hide) -> Option<Path> {
    let r = hide.rect;
    let sk = tiny_skia::Rect::from_xywh(
        r.x() as f32,
        r.y() as f32,
        r.width() as f32,
        r.height() as f32,
    )?;
    match hide.outline {
        Outline::Rect => Some(PathBuilder::from_rect(sk)),
        Outline::Rounded => rounded_rect(sk, corner_radius(r) as f32),
        Outline::Ellipse => PathBuilder::from_oval(sk),
    }
}

/// Whether `r` lies inside `crop`.
fn within(r: Rect, crop: PixelRect) -> bool {
    r.x() >= f64::from(crop.x)
        && r.y() >= f64::from(crop.y)
        && r.right() <= f64::from(crop.x) + f64::from(crop.width)
        && r.bottom() <= f64::from(crop.y) + f64::from(crop.height)
}

/// The whole source pixels `r` touches, within `crop`; `None` when it misses the crop.
fn region(r: Rect, crop: PixelRect) -> Option<PixelRect> {
    let (cl, ct) = (i64::from(crop.x), i64::from(crop.y));
    let (cr, cb) = (cl + i64::from(crop.width), ct + i64::from(crop.height));
    let clamp = |v: f64, lo: i64, hi: i64| -> i64 {
        // Clamped into the crop first, so the cast cannot truncate.
        v.clamp(lo as f64, hi as f64) as i64
    };
    let l = clamp(r.x().floor(), cl, cr);
    let t = clamp(r.y().floor(), ct, cb);
    let rr = clamp(r.right().ceil(), cl, cr);
    let b = clamp(r.bottom().ceil(), ct, cb);
    if l >= rr || t >= b {
        return None;
    }
    Some(PixelRect {
        x: i32::try_from(l).ok()?,
        y: i32::try_from(t).ok()?,
        width: u32::try_from(rr - l).ok()?,
        height: u32::try_from(b - t).ok()?,
    })
}

/// The premultiplied pixels of `src` inside `r` (which lies within it), row by row.
fn read(src: PixmapRef<'_>, r: PixelRect) -> Vec<[u8; 4]> {
    let sw = src.width() as usize;
    let data = src.data().as_chunks::<4>().0;
    let (x0, y0) = (r.x.max(0) as usize, r.y.max(0) as usize);
    let (w, h) = (r.width as usize, r.height as usize);
    let mut out = Vec::with_capacity(w * h);
    for y in y0..y0 + h {
        let row = y * sw;
        match data.get(row + x0..row + x0 + w) {
            Some(px) => out.extend_from_slice(px),
            None => out.extend(std::iter::repeat_n([0; 4], w)),
        }
    }
    out
}

/// `px` (`w` by `h`, premultiplied) as a pixmap.
fn to_pixmap(px: Vec<[u8; 4]>, w: u32, h: u32) -> Option<Pixmap> {
    let size = tiny_skia::IntSize::from_wh(w, h)?;
    Pixmap::from_vec(px.into_flattened(), size)
}

/// The pixelated pixels of `region`: blocks of `block` px anchored at the hide's corner, each
/// the average of its pixels under the hide's outline (or of the whole block, for one that
/// only an antialiased edge touches).
fn pixelate(src: PixmapRef<'_>, region: PixelRect, hide: &Hide, block: u32) -> Option<Pixmap> {
    let rect = hide.rect;
    let (w, h) = (region.width as usize, region.height as usize);
    let mut px = read(src, region);
    let b = i64::from(block.max(1));
    // The grid origin, relative to the region (at most one block before it).
    let off = |anchor: f64, start: i32| {
        // A finite source coordinate; the remainder keeps it small.
        let a = anchor.floor().clamp(i64::MIN as f64, i64::MAX as f64) as i64;
        (a - i64::from(start)).rem_euclid(b)
    };
    let (ox, oy) = (off(rect.x(), region.x), off(rect.y(), region.y));
    let starts = |offset: i64, len: usize| {
        let first = if offset == 0 { 0 } else { offset - b };
        (0..)
            .map(move |k| first + k * b)
            .take_while(move |s| *s < len as i64)
            .map(move |s| (s.max(0) as usize, ((s + b) as usize).min(len)))
    };
    for (y0, y1) in starts(oy, h) {
        for (x0, x1) in starts(ox, w) {
            // (sum, count) over the pixels under the outline, then over the whole block.
            let mut inner = ([0u64; 4], 0u64);
            let mut all = ([0u64; 4], 0u64);
            for y in y0..y1 {
                let cy = f64::from(region.y) + y as f64 + 0.5;
                for (x, p) in (x0..x1).zip(&px[y * w + x0..y * w + x1]) {
                    let cx = f64::from(region.x) + x as f64 + 0.5;
                    let under = covers(hide, cx, cy);
                    for acc in [Some(&mut all), under.then_some(&mut inner)]
                        .into_iter()
                        .flatten()
                    {
                        for (s, c) in acc.0.iter_mut().zip(p) {
                            *s += u64::from(*c);
                        }
                        acc.1 += 1;
                    }
                }
            }
            let (sum, n) = if inner.1 > 0 { inner } else { all };
            // Each average is at most 255, and each channel stays at most its alpha.
            let avg = sum.map(|s| ((s + n / 2) / n) as u8);
            for y in y0..y1 {
                px[y * w + x0..y * w + x1].fill(avg);
            }
        }
    }
    to_pixmap(px, region.width, region.height)
}

/// The blurred pixels of `region`: three box blurs of radius `r`, reading up to `3r` pixels
/// past the region but never past `crop`, where the edge pixels repeat.
fn blur(src: PixmapRef<'_>, region: PixelRect, crop: PixelRect, r: usize) -> Option<Pixmap> {
    let reach = i64::try_from(3 * r).ok()?;
    let (cl, ct) = (i64::from(crop.x), i64::from(crop.y));
    let (cr, cb) = (cl + i64::from(crop.width), ct + i64::from(crop.height));
    let l = (i64::from(region.x) - reach).max(cl);
    let t = (i64::from(region.y) - reach).max(ct);
    let rr = (i64::from(region.x) + i64::from(region.width) + reach).min(cr);
    let b = (i64::from(region.y) + i64::from(region.height) + reach).min(cb);
    let input = PixelRect {
        x: i32::try_from(l).ok()?,
        y: i32::try_from(t).ok()?,
        width: u32::try_from(rr - l).ok()?,
        height: u32::try_from(b - t).ok()?,
    };
    let (w, h) = (input.width as usize, input.height as usize);
    let mut px = read(src, input);
    let mut tmp = vec![[0u8; 4]; px.len()];
    for _ in 0..3 {
        box_pass(&px, &mut tmp, w, h, r, true);
        box_pass(&tmp, &mut px, w, h, r, false);
    }
    // Cut the region back out.
    let (dx, dy) = (
        (i64::from(region.x) - l) as usize,
        (i64::from(region.y) - t) as usize,
    );
    let (rw, rh) = (region.width as usize, region.height as usize);
    let mut cut = Vec::with_capacity(rw * rh);
    for y in dy..dy + rh {
        cut.extend_from_slice(px.get(y * w + dx..y * w + dx + rw)?);
    }
    to_pixmap(cut, region.width, region.height)
}

/// One box-blur pass of radius `r` over `data` (`w` by `h`) into `tmp`, horizontally or
/// vertically. Past the edges the edge pixel repeats.
fn box_pass(data: &[[u8; 4]], tmp: &mut [[u8; 4]], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    if len == 0 {
        return;
    }
    let idx = |line: usize, i: usize| {
        if horizontal {
            line * w + i
        } else {
            i * w + line
        }
    };
    let span = (2 * r + 1) as u32;
    let at = |line: usize, i: usize| data[idx(line, i.min(len - 1))];
    for line in 0..lines {
        let mut sum = [0u32; 4];
        let first = at(line, 0);
        for (s, c) in sum.iter_mut().zip(first) {
            *s = u32::from(c) * (r as u32 + 1);
        }
        for i in 1..=r {
            for (s, c) in sum.iter_mut().zip(at(line, i)) {
                *s += u32::from(c);
            }
        }
        for i in 0..len {
            // An average of valid premultiplied pixels keeps each channel at most its alpha.
            tmp[idx(line, i)] = sum.map(|s| ((s + span / 2) / span) as u8);
            let add = at(line, i + r + 1);
            let sub = at(line, i.saturating_sub(r));
            for k in 0..4 {
                sum[k] = sum[k] + u32::from(add[k]) - u32::from(sub[k]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(x, y, w, h).unwrap()
    }

    fn hide(r: Rect, outline: Outline) -> Hide {
        Hide {
            rect: r,
            mode: Mode::Redact,
            strength: 50.0,
            outline,
            color: Color::BLACK,
        }
    }

    #[test]
    fn patches_are_kept_while_used_on_the_same_base() {
        let key = |x: i32| PatchKey::Blur {
            region: PixelRect {
                x,
                y: 0,
                width: 2,
                height: 2,
            },
            crop: PixelRect::default(),
            radius: 3,
        };
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Pixmap::new(2, 2)
        };
        let mut p = Patches::default();
        p.begin(1);
        assert!(p.get(key(0), make).is_some());
        assert!(p.get(key(5), make).is_some());
        p.end();
        assert_eq!((made.get(), p.len()), (2, 2));
        // The next render uses one of them again and drops the other.
        p.begin(1);
        assert!(p.get(key(0), make).is_some());
        p.end();
        assert_eq!((made.get(), p.len()), (2, 1));
        // Another base makes it again.
        p.begin(2);
        assert!(p.get(key(0), make).is_some());
        p.end();
        assert_eq!((made.get(), p.len()), (3, 1));
        // A failed patch keeps nothing.
        p.begin(2);
        assert!(p.get(key(9), || None).is_none());
        p.end();
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn strength_maps_onto_its_range() {
        assert_eq!(blur_radius(0.0), 1);
        assert_eq!(blur_radius(100.0), MAX_BLUR_RADIUS as usize);
        assert_eq!(block_size(0.0), MIN_BLOCK as u32);
        assert_eq!(block_size(100.0), MAX_BLOCK as u32);
        assert!(block_size(50.0) > block_size(25.0));
    }

    #[test]
    fn snapping_takes_pixels_whose_centers_are_inside() {
        assert_eq!(snapped_bounds(rect(2.0, 3.0, 4.0, 5.0)), Some((2, 3, 6, 8)));
        // 2.6..6.4 holds the centers 3.5, 4.5 and 5.5.
        assert_eq!(snapped_bounds(rect(2.6, 2.6, 3.8, 3.8)), Some((3, 3, 6, 6)));
        // Inclusive edges: a center on the edge counts.
        assert_eq!(snapped_bounds(rect(2.5, 2.5, 1.0, 1.0)), Some((2, 2, 4, 4)));
        assert_eq!(snapped_bounds(rect(2.6, 2.6, 0.5, 0.5)), None);
        let r = rect(2.6, 2.6, 3.8, 3.8);
        let h = hide(r, Outline::Rect);
        for i in 0..10 {
            let c = f64::from(i) + 0.5;
            assert_eq!(covers(&h, c, c), (3..6).contains(&i), "{i}");
        }
    }

    #[test]
    fn rounded_and_ellipse_leave_the_corners() {
        let r = rect(0.0, 0.0, 40.0, 20.0);
        for o in [Outline::Rounded, Outline::Ellipse] {
            let h = hide(r, o);
            assert!(covers(&h, 20.0, 10.0));
            assert!(!covers(&h, 0.5, 0.5), "{o:?}");
            assert!(!covers(&h, 39.5, 19.5), "{o:?}");
        }
        assert!(covers(&hide(r, Outline::Rounded), 20.0, 0.5));
    }

    #[test]
    fn box_pass_repeats_the_edges() {
        let data = [[10, 10, 10, 10], [40, 40, 40, 40], [70, 70, 70, 70]];
        let mut tmp = [[0u8; 4]; 3];
        box_pass(&data, &mut tmp, 3, 1, 1, true);
        // (10+10+40)/3, (10+40+70)/3, (40+70+70)/3.
        assert_eq!(tmp.map(|p| p[0]), [20, 40, 60]);
    }
}
