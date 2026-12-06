//! Small raster helpers the draw modules share: paints, rectangles and paths in `tiny-skia`
//! terms, and the alpha box blur behind the frame shadow and annotation shadows.

use anchan_core::geometry::PixelRect;
use anchan_core::{Color, Error};
use tiny_skia::{Paint, Path, PathBuilder, Rect};

use crate::frame::MAX_SHADOW_PIXELS;

/// `c` as a `tiny-skia` color.
pub(crate) fn paint_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(c.r() as f32, c.g() as f32, c.b() as f32, c.a() as f32)
        .unwrap_or(tiny_skia::Color::TRANSPARENT)
}

/// An antialiased paint of one color.
pub(crate) fn solid(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(paint_color(c));
    p.anti_alias = true;
    p
}

/// `r` as a `tiny-skia` rect, or `None` when it is empty.
pub(crate) fn sk_rect(r: anchan_core::Rect) -> Option<Rect> {
    Rect::from_xywh(
        r.x() as f32,
        r.y() as f32,
        r.width() as f32,
        r.height() as f32,
    )
}

/// `r` as a `tiny-skia` rect, or `None` when it is empty.
pub(crate) fn sk_pixel_rect(r: PixelRect) -> Option<Rect> {
    Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
}

/// A rectangle with corner radius `r` (already clamped).
pub(crate) fn rounded_rect(rect: Rect, r: f32) -> Option<Path> {
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(rect));
    }
    // Cubic approximation of a quarter circle.
    let k = r * (1.0 - 0.552_284_8);
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + r, t);
    p.line_to(rt - r, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + r);
    p.line_to(rt, b - r);
    p.cubic_to(rt, b - k, rt - k, b, rt - r, b);
    p.line_to(l + r, b);
    p.cubic_to(l + k, b, l, b - k, l, b - r);
    p.line_to(l, t + r);
    p.cubic_to(l, t + k, l + k, t, l + r, t);
    p.close();
    p.finish()
}

/// The buffer a shadow of `bounds` (`[left, top, right, bottom]` in output pixels) blurred by
/// box radius `blur` needs on an output of `size`: the bounds plus the blur's reach, clipped
/// to the output plus that same halo, so shadow from outside an export crop still bleeds in.
/// `None` when nothing is left. Fails with `bad_params` (naming `what` and suggesting a smaller
/// `fix`) when the buffer would be over [`MAX_SHADOW_PIXELS`]; callers check this before
/// allocating.
pub(crate) fn shadow_buffer(
    [left, top, right, bottom]: [f32; 4],
    blur: usize,
    size: (u32, u32),
    (what, fix): (&str, &str),
) -> Result<Option<[f32; 4]>, Error> {
    let margin = (3 * blur + 2) as f32;
    let (ow, oh) = (size.0 as f32, size.1 as f32);
    let l = (left - margin).floor().max(-margin);
    let t = (top - margin).floor().max(-margin);
    let r = (right + margin).ceil().min(ow + margin);
    let b = (bottom + margin).ceil().min(oh + margin);
    if r <= l || b <= t {
        return Ok(None);
    }
    if f64::from(r - l) * f64::from(b - t) > MAX_SHADOW_PIXELS as f64 {
        return Err(Error::bad_params(format!(
            "{what} would need over {MAX_SHADOW_PIXELS} px; use a smaller {fix}"
        )));
    }
    Ok(Some([l, t, r, b]))
}

/// Blurs the alpha mask `a` (`w` by `h`) with three box blurs of radius `r`, horizontal then
/// vertical; pixels outside count as zero, so the shadow fades out.
pub(crate) fn box_blur(a: &mut [u8], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0u8; a.len()];
    for _ in 0..3 {
        box_pass(a, &mut tmp, w, h, r, true);
        box_pass(&tmp, a, w, h, r, false);
    }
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
    fn box_pass_treats_outside_as_zero() {
        let data = [30, 60, 90];
        let mut tmp = [0u8; 3];
        box_pass(&data, &mut tmp, 3, 1, 1, true);
        // (0+30+60)/3, (30+60+90)/3, (60+90+0)/3.
        assert_eq!(tmp, [30, 60, 50]);
    }
}
