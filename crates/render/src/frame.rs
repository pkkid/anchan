//! The frame drawn around the screenshot: background (none, solid, gradient or image), padding,
//! corner radius, shadow, border, aspect ratio and auto balance (docs/product.md §2, Frame).
//!
//! [`Frame`] is the renderer's own copy of the frame settings. `render` and `doc` share layer
//! L1, so the renderer cannot read `shade_doc::FrameSettings`; a higher crate maps one onto the
//! other. Values are checked again here ([`Frame::check`]), so a caller that skips `doc`'s
//! checks still gets `bad_params`, never a panic or a huge allocation.
//!
//! [`Layout`] places everything at 1x, in canvas pixels:
//!
//! 1. the shot is the source crop, rotated in quarter turns;
//! 2. auto balance finds the uniform margin on each edge of the shot (rows and columns within
//!    [`BALANCE_TOLERANCE`] of its top-left pixel) and extends the short sides with that color
//!    until every margin matches the largest one. The shot plus that fill is the *content*;
//! 3. padding is a percent of the content's shorter side, added on all four sides;
//! 4. an aspect ratio grows the canvas in one direction to reach the ratio, never shrinking it;
//!    the content stays centered on whole pixels, so a 1x export copies source pixels exactly.
//!
//! Corner radius, shadow and border apply to the content box. The border is drawn inside the
//! content edge, so it never changes the layout. The shadow is black, blurred by our own box
//! blur, and offset downward (upward when negative).

use shade_core::geometry::PixelRect;
use shade_core::image::MAX_PIXELS;
use shade_core::{Color, Error, RgbaImage};
use tiny_skia::{
    FillRule, FilterQuality, Mask, Paint, Path, PathBuilder, Pattern, Pixmap, PremultipliedColorU8,
    Rect, SpreadMode, Stroke, Transform,
};

/// The most stops a gradient may have.
pub const MAX_STOPS: usize = 5;

/// The widest or tallest canvas, at any scale, in pixels.
pub const MAX_SIDE: u32 = 1 << 16;

/// The largest shadow blur buffer, in pixels: room for a full-size render plus its halo.
pub const MAX_SHADOW_PIXELS: u64 = 2 * MAX_PIXELS;

/// Per-channel tolerance (0 to 255) of the auto balance margin search.
pub const BALANCE_TOLERANCE: u8 = 5;

/// Everything drawn around the screenshot. Lengths are in 1x pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame<'a> {
    /// What fills the canvas behind the screenshot.
    pub background: Background<'a>,
    /// Padding on each side, as a percent of the content's shorter side.
    pub padding: f64,
    /// Corner radius of the content box. Clamped to half its shorter side.
    pub radius: f64,
    /// Drop shadow under the content box.
    pub shadow: Shadow,
    /// Border inside the content edge.
    pub border: Border,
    /// Canvas aspect ratio as `(width, height)` terms, or `None` to fit the content.
    pub aspect: Option<(u32, u32)>,
    /// Even out uneven margins.
    pub balance: bool,
}

impl Default for Frame<'_> {
    /// No frame: the render is the cropped, rotated screenshot alone.
    fn default() -> Self {
        Frame {
            background: Background::None,
            padding: 0.0,
            radius: 0.0,
            shadow: Shadow::default(),
            border: Border::default(),
            aspect: None,
            balance: false,
        }
    }
}

/// What fills the canvas behind the screenshot.
#[derive(Debug, Clone, PartialEq)]
pub enum Background<'a> {
    /// Transparent.
    None,
    /// One color.
    Solid(Color),
    /// A gradient over the whole canvas.
    Gradient(Gradient),
    /// An image scaled to cover the canvas, centered.
    Image(&'a RgbaImage),
}

/// The shape of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientKind {
    /// Along a line at the angle.
    Linear,
    /// Outward from the center to the corners.
    Radial,
    /// Around the center, starting at the angle.
    Conic,
}

/// A gradient. Angles follow CSS: 0 degrees points up and angles grow clockwise, so a linear
/// gradient at 90 runs left to right and a conic one at 0 starts at the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Linear, radial or conic.
    pub kind: GradientKind,
    /// Angle in degrees (linear and conic), `0..=360`.
    pub angle: f64,
    /// 2 to [`MAX_STOPS`] stops with offsets in `0..=1`, non-decreasing.
    pub stops: Vec<Stop>,
}

/// One gradient stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// Position, `0..=1`.
    pub offset: f64,
    /// Color at that position.
    pub color: Color,
}

/// The drop shadow. A size of zero means no shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// How far the blur spreads, in pixels.
    pub size: f64,
    /// Downward offset in pixels (negative is upward).
    pub offset: f64,
    /// Opacity of the black shadow, `0..=1`.
    pub opacity: f64,
}

impl Default for Shadow {
    fn default() -> Self {
        Shadow {
            size: 0.0,
            offset: 0.0,
            opacity: 0.35,
        }
    }
}

/// The border. A width of zero means no border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    /// Width in pixels. Clamped to half the content's shorter side.
    pub width: f64,
    /// Color.
    pub color: Color,
}

impl Default for Border {
    fn default() -> Self {
        Border {
            width: 0.0,
            color: Color::from_rgba8(255, 255, 255, 64),
        }
    }
}

fn length(name: &str, v: f64) -> Result<(), Error> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(Error::bad_params(format!(
            "frame {name} must be a finite length of zero or more"
        )))
    }
}

impl Frame<'_> {
    /// Checks every value: finite, non-negative lengths, an opacity in `0..=1`, aspect terms of
    /// at least 1, and 2 to [`MAX_STOPS`] ordered gradient stops.
    pub fn check(&self) -> Result<(), Error> {
        length("padding", self.padding)?;
        length("radius", self.radius)?;
        length("shadow size", self.shadow.size)?;
        length("border width", self.border.width)?;
        if self.shadow.size > f64::from(MAX_SIDE)
            || self.shadow.offset.is_nan()
            || self.shadow.offset.abs() > f64::from(MAX_SIDE)
        {
            return Err(Error::bad_params(format!(
                "frame shadow size and offset must be within {MAX_SIDE} px"
            )));
        }
        if !(0.0..=1.0).contains(&self.shadow.opacity) {
            return Err(Error::bad_params("frame shadow opacity must be in 0..=1"));
        }
        if let Some((w, h)) = self.aspect
            && (w == 0 || h == 0)
        {
            return Err(Error::bad_params("aspect ratio terms must be at least 1"));
        }
        if let Background::Gradient(g) = &self.background {
            if !(0.0..=360.0).contains(&g.angle) {
                return Err(Error::bad_params("gradient angle must be in 0..=360"));
            }
            if !(2..=MAX_STOPS).contains(&g.stops.len()) {
                return Err(Error::bad_params(format!(
                    "a gradient has 2 to {MAX_STOPS} stops"
                )));
            }
            if g.stops.iter().any(|s| !(0.0..=1.0).contains(&s.offset))
                || g.stops.windows(2).any(|w| w[1].offset < w[0].offset)
            {
                return Err(Error::bad_params(
                    "gradient stop offsets must be in 0..=1 and in order",
                ));
            }
        }
        Ok(())
    }
}

/// Margins on each side, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sides {
    /// Left.
    pub left: u32,
    /// Top.
    pub top: u32,
    /// Right.
    pub right: u32,
    /// Bottom.
    pub bottom: u32,
}

/// Where everything sits at 1x, in canvas pixels. See the module docs for the steps.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The shot crop in source pixels.
    pub crop: PixelRect,
    /// Clockwise quarter turns, `0..=3`.
    pub rotation: u8,
    /// The full framed canvas, `(width, height)`.
    pub canvas: (u32, u32),
    /// The content box: the rotated shot plus the auto balance fill.
    pub content: PixelRect,
    /// The rotated shot.
    pub shot: PixelRect,
    /// The auto balance fill added on each side of the shot.
    pub balance: Sides,
    /// Fill color of the balance margin (the shot's top-left pixel), when any is added.
    pub balance_color: Option<Color>,
    /// Padding on each side of the content, before the aspect ratio.
    pub padding: u32,
    /// The exported part of the canvas (the export crop, clipped to the canvas).
    pub view: PixelRect,
}

fn side_limit(name: &str, v: u64) -> Result<u32, Error> {
    match u32::try_from(v) {
        Ok(v) if v <= MAX_SIDE => Ok(v),
        _ => Err(Error::bad_params(format!(
            "the framed {name} would be over {MAX_SIDE} px"
        ))),
    }
}

/// The source crop, checked to lie inside the source.
fn checked_crop(source: &RgbaImage, crop: Option<PixelRect>) -> Result<PixelRect, Error> {
    let full = PixelRect {
        x: 0,
        y: 0,
        width: source.width(),
        height: source.height(),
    };
    let Some(r) = crop else {
        return Ok(full);
    };
    let inside = r.x >= 0
        && r.y >= 0
        && r.width > 0
        && r.height > 0
        && u64::from(r.x.unsigned_abs()) + u64::from(r.width) <= u64::from(source.width())
        && u64::from(r.y.unsigned_abs()) + u64::from(r.height) <= u64::from(source.height());
    if inside {
        Ok(r)
    } else {
        Err(Error::bad_params(
            "the screenshot crop must lie inside the image",
        ))
    }
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| x.abs_diff(y) <= BALANCE_TOLERANCE)
}

/// The uniform margin on each edge of `crop` (unrotated), and its color.
fn margins(source: &RgbaImage, crop: PixelRect) -> Option<(Sides, [u8; 4])> {
    let (w, h) = (crop.width as usize, crop.height as usize);
    let (x0, y0) = (
        crop.x.unsigned_abs() as usize,
        crop.y.unsigned_abs() as usize,
    );
    let stride = source.width() as usize * 4;
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y0 + y) * stride + (x0 + x) * 4;
        match source.pixels().get(i..i + 4) {
            Some(&[r, g, b, a]) => [r, g, b, a],
            _ => [0; 4],
        }
    };
    let reference = px(0, 0);
    let row = |y: usize| (0..w).all(|x| near(px(x, y), reference));
    let col =
        |x: usize, top: usize, bottom: usize| (top..bottom).all(|y| near(px(x, y), reference));
    let top = (0..h).take_while(|&y| row(y)).count();
    if top == h {
        // One flat color: nothing to balance.
        return None;
    }
    let bottom = (0..h).rev().take_while(|&y| row(y)).count();
    let left = (0..w).take_while(|&x| col(x, 0, h)).count();
    let right = (0..w).rev().take_while(|&x| col(x, 0, h)).count();
    let u = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
    Some((
        Sides {
            left: u(left),
            top: u(top),
            right: u(right),
            bottom: u(bottom),
        },
        reference,
    ))
}

/// `sides` after `turns` clockwise quarter turns.
fn rotate_sides(s: Sides, turns: u8) -> Sides {
    match turns % 4 {
        1 => Sides {
            left: s.bottom,
            top: s.left,
            right: s.top,
            bottom: s.right,
        },
        2 => Sides {
            left: s.right,
            top: s.bottom,
            right: s.left,
            bottom: s.top,
        },
        3 => Sides {
            left: s.top,
            top: s.right,
            right: s.bottom,
            bottom: s.left,
        },
        _ => s,
    }
}

impl Layout {
    /// Places the shot, content and canvas for `frame` at 1x. Fails with `bad_params` when a
    /// value is invalid, the crop lies outside the source, or the canvas would be wider or
    /// taller than [`MAX_SIDE`]; nothing is allocated before these checks.
    pub fn new(
        source: &RgbaImage,
        crop: Option<PixelRect>,
        rotation: u8,
        frame: &Frame<'_>,
        export_crop: Option<PixelRect>,
    ) -> Result<Layout, Error> {
        frame.check()?;
        let crop = checked_crop(source, crop)?;
        let rotation = rotation % 4;
        let (rw, rh) = if rotation % 2 == 1 {
            (crop.height, crop.width)
        } else {
            (crop.width, crop.height)
        };

        let (balance, balance_color) = match frame.balance.then(|| margins(source, crop)) {
            Some(Some((m, color))) => {
                let m = rotate_sides(m, rotation);
                let most = m.left.max(m.top).max(m.right).max(m.bottom);
                let extra = Sides {
                    left: most - m.left,
                    top: most - m.top,
                    right: most - m.right,
                    bottom: most - m.bottom,
                };
                let [r, g, b, a] = color;
                let any = extra != Sides::default();
                (extra, any.then(|| Color::from_rgba8(r, g, b, a)))
            }
            _ => (Sides::default(), None),
        };
        let cw = side_limit(
            "width",
            u64::from(rw) + u64::from(balance.left) + u64::from(balance.right),
        )?;
        let ch = side_limit(
            "height",
            u64::from(rh) + u64::from(balance.top) + u64::from(balance.bottom),
        )?;

        let pad = (frame.padding / 100.0 * f64::from(cw.min(ch))).round();
        if pad.is_nan() || pad > f64::from(MAX_SIDE) {
            return Err(Error::bad_params(format!(
                "the frame padding would be over {MAX_SIDE} px"
            )));
        }
        // In range, checked above.
        let pad = pad as u32;
        let mut w = u64::from(cw) + 2 * u64::from(pad);
        let mut h = u64::from(ch) + 2 * u64::from(pad);
        side_limit("width", w)?;
        side_limit("height", h)?;
        if let Some((aw, ah)) = frame.aspect {
            let (aw, ah) = (u64::from(aw), u64::from(ah));
            if w * ah < h * aw {
                w = (h * aw).div_ceil(ah);
            } else if w * ah > h * aw {
                h = (w * ah).div_ceil(aw);
            }
        }
        let (w, h) = (side_limit("width", w)?, side_limit("height", h)?);
        let cx = (w - cw) / 2;
        let cy = (h - ch) / 2;
        let int = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
        let content = PixelRect {
            x: int(cx),
            y: int(cy),
            width: cw,
            height: ch,
        };
        let shot = PixelRect {
            x: int(cx + balance.left),
            y: int(cy + balance.top),
            width: rw,
            height: rh,
        };
        let view = match export_crop {
            None => PixelRect {
                x: 0,
                y: 0,
                width: w,
                height: h,
            },
            Some(r) => {
                let (l, t) = (i64::from(r.x).max(0), i64::from(r.y).max(0));
                let rgt = (i64::from(r.x) + i64::from(r.width)).min(i64::from(w));
                let btm = (i64::from(r.y) + i64::from(r.height)).min(i64::from(h));
                if rgt <= l || btm <= t {
                    return Err(Error::bad_params(
                        "the export crop must overlap the framed image",
                    ));
                }
                // All within 0..=MAX_SIDE, so the casts cannot truncate.
                PixelRect {
                    x: l as i32,
                    y: t as i32,
                    width: (rgt - l) as u32,
                    height: (btm - t) as u32,
                }
            }
        };
        Ok(Layout {
            crop,
            rotation,
            canvas: (w, h),
            content,
            shot,
            balance,
            balance_color,
            padding: pad,
            view,
        })
    }

    /// The map from source pixels to canvas pixels at 1x: crop, rotate, then place the shot.
    /// Annotations, which are in source pixels, are drawn through this.
    pub fn source_to_canvas(&self) -> Transform {
        let (cx, cy) = (f64::from(self.crop.x), f64::from(self.crop.y));
        let (sw, sh) = (f64::from(self.crop.width), f64::from(self.crop.height));
        let (ox, oy) = (f64::from(self.shot.x), f64::from(self.shot.y));
        // x' = a*x + c*y + e, y' = b*x + d*y + f, on crop-relative coordinates.
        let (a, b, c, d, e, f) = match self.rotation {
            1 => (0.0, 1.0, -1.0, 0.0, sh, 0.0),
            2 => (-1.0, 0.0, 0.0, -1.0, sw, sh),
            3 => (0.0, -1.0, 1.0, 0.0, 0.0, sw),
            _ => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        };
        // Fold in the crop origin and the shot placement.
        let e2 = e - a * cx - c * cy + ox;
        let f2 = f - b * cx - d * cy + oy;
        Transform::from_row(a as f32, b as f32, c as f32, d as f32, e2 as f32, f2 as f32)
    }

    /// The map from canvas pixels at 1x to output pixels at `scale`: drop the area outside the
    /// view, then scale.
    pub fn canvas_to_output(&self, scale: f64) -> Transform {
        let s = scale as f32;
        Transform::from_row(
            s,
            0.0,
            0.0,
            s,
            -(self.view.x as f32) * s,
            -(self.view.y as f32) * s,
        )
    }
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

pub(crate) fn paint_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(c.r() as f32, c.g() as f32, c.b() as f32, c.a() as f32)
        .unwrap_or(tiny_skia::Color::TRANSPARENT)
}

/// A rect in output pixels from a 1x canvas rect.
fn out_rect(r: PixelRect, to_out: Transform) -> Option<Rect> {
    Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)?.transform(to_out)
}

/// Fills the whole output with the background.
pub(crate) fn draw_background(
    out: &mut Pixmap,
    frame: &Frame<'_>,
    layout: &Layout,
    scale: f64,
) -> Result<(), Error> {
    match &frame.background {
        Background::None => {}
        Background::Solid(c) => out.fill(paint_color(*c)),
        Background::Gradient(g) => draw_gradient(out, g, layout, scale),
        Background::Image(img) => {
            let pattern_src = crate::pipeline::to_pixmap(img)?;
            let (w, h) = (f64::from(layout.canvas.0), f64::from(layout.canvas.1));
            let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
            let k = (w / iw).max(h / ih);
            let (dx, dy) = ((w - iw * k) / 2.0, (h - ih * k) / 2.0);
            let to_canvas = Transform::from_row(k as f32, 0.0, 0.0, k as f32, dx as f32, dy as f32);
            let to_out = to_canvas.post_concat(layout.canvas_to_output(scale));
            let paint = Paint {
                shader: Pattern::new(
                    pattern_src.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bicubic,
                    1.0,
                    to_out,
                ),
                ..Paint::default()
            };
            if let Some(r) = Rect::from_xywh(0.0, 0.0, out.width() as f32, out.height() as f32) {
                out.fill_rect(r, &paint, Transform::identity(), None);
            }
        }
    }
    Ok(())
}

/// The premultiplied color at `t` along sorted `stops`.
fn stop_color(stops: &[[f64; 4]], offsets: &[f64], t: f64) -> [f64; 4] {
    let t = t.clamp(0.0, 1.0);
    let last = stops.len() - 1;
    if t <= offsets[0] {
        return stops[0];
    }
    for i in 0..last {
        let (a, b) = (offsets[i], offsets[i + 1]);
        if t <= b {
            let u = if b > a { (t - a) / (b - a) } else { 1.0 };
            let (p, q) = (stops[i], stops[i + 1]);
            return [0, 1, 2, 3].map(|c| p[c] + (q[c] - p[c]) * u);
        }
    }
    stops[last]
}

fn draw_gradient(out: &mut Pixmap, g: &Gradient, layout: &Layout, scale: f64) {
    if g.stops.is_empty() {
        return;
    }
    let premul: Vec<[f64; 4]> = g
        .stops
        .iter()
        .map(|s| {
            let a = s.color.a();
            [s.color.r() * a, s.color.g() * a, s.color.b() * a, a]
        })
        .collect();
    let offsets: Vec<f64> = g.stops.iter().map(|s| s.offset).collect();
    let (w, h) = (f64::from(layout.canvas.0), f64::from(layout.canvas.1));
    let (cx, cy) = (w / 2.0, h / 2.0);
    let rad = g.angle.to_radians();
    let (dx, dy) = (rad.sin(), -rad.cos());
    let line = (w * dx).abs() + (h * dy).abs();
    let half_diag = (cx * cx + cy * cy).sqrt();
    let (vx, vy) = (f64::from(layout.view.x), f64::from(layout.view.y));
    let width = out.width() as usize;
    for (i, px) in out.pixels_mut().iter_mut().enumerate() {
        let x = ((i % width) as f64 + 0.5) / scale + vx - cx;
        let y = ((i / width) as f64 + 0.5) / scale + vy - cy;
        let t = match g.kind {
            GradientKind::Linear if line > 0.0 => (x * dx + y * dy) / line + 0.5,
            GradientKind::Linear => 0.0,
            GradientKind::Radial if half_diag > 0.0 => (x * x + y * y).sqrt() / half_diag,
            GradientKind::Radial => 0.0,
            GradientKind::Conic => {
                // 0 at the top, growing clockwise, then turned by the angle.
                let theta = x.atan2(-y).to_degrees();
                (theta - g.angle).rem_euclid(360.0) / 360.0
            }
        };
        let [r, gg, b, a] = stop_color(&premul, &offsets, t);
        let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        let alpha = q(a);
        let c = |v: f64| q(v).min(alpha);
        if let Some(p) = PremultipliedColorU8::from_rgba(c(r), c(gg), c(b), alpha) {
            *px = p;
        }
    }
}

/// One pass of a box blur of radius `r` over rows of `data` (`w` by `h`), into `tmp`.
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
        // Pixels outside are zero (the shadow fades out).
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

/// The shadow's blur region in output pixels for an output of `size`: its rect, box blur
/// radius, and `(left, top, right, bottom)` of the buffer. `None` when there is no shadow.
/// Fails with `bad_params` when the buffer (the shadow's reach, clipped to the output plus a
/// halo) would be over [`MAX_SHADOW_PIXELS`]. The render calls this before allocating.
pub(crate) fn shadow_region(
    frame: &Frame<'_>,
    layout: &Layout,
    scale: f64,
    size: (u32, u32),
) -> Result<Option<(Rect, usize, [f32; 4])>, Error> {
    let s = frame.shadow;
    if s.size <= 0.0 || s.opacity <= 0.0 {
        return Ok(None);
    }
    let to_out = layout.canvas_to_output(scale);
    let Some(rect) = out_rect(layout.content, to_out)
        .and_then(|r| r.transform(Transform::from_translate(0.0, (s.offset * scale) as f32)))
    else {
        return Ok(None);
    };
    let spread = (s.size * scale).max(1.0);
    let box_r = ((spread / 3.0).round() as usize).max(1);
    let margin = (3 * box_r + 2) as f32;
    let (ow, oh) = (size.0 as f32, size.1 as f32);
    // Blur over the output plus a halo, so shadow outside an export crop still bleeds in and a
    // crop matches the same part of the full render.
    let l = (rect.left() - margin).floor().max(-margin);
    let t = (rect.top() - margin).floor().max(-margin);
    let r = (rect.right() + margin).ceil().min(ow + margin);
    let b = (rect.bottom() + margin).ceil().min(oh + margin);
    if r <= l || b <= t {
        return Ok(None);
    }
    if f64::from(r - l) * f64::from(b - t) > MAX_SHADOW_PIXELS as f64 {
        return Err(Error::bad_params(format!(
            "the frame shadow would need over {MAX_SHADOW_PIXELS} px; use a smaller shadow or scale"
        )));
    }
    Ok(Some((rect, box_r, [l, t, r, b])))
}

/// Draws the blurred shadow of the content box. See [`shadow_region`] for its limit.
pub(crate) fn draw_shadow(
    out: &mut Pixmap,
    frame: &Frame<'_>,
    layout: &Layout,
    scale: f64,
) -> Result<(), Error> {
    let s = frame.shadow;
    let Some((rect, box_r, [l, t, r, b])) =
        shadow_region(frame, layout, scale, (out.width(), out.height()))?
    else {
        return Ok(());
    };
    let (rw, rh) = ((r - l) as u32, (b - t) as u32);
    let Some(mut mask) = Mask::new(rw, rh) else {
        return Ok(());
    };
    let radius = clamped_radius(frame.radius, layout) * scale as f32;
    let Some(path) = rounded_rect(rect, radius) else {
        return Ok(());
    };
    mask.fill_path(
        &path,
        FillRule::Winding,
        true,
        Transform::from_translate(-l, -t),
    );
    let (w, h) = (rw as usize, rh as usize);
    let mut a = mask.take();
    let mut tmp = vec![0u8; a.len()];
    for _ in 0..3 {
        box_pass(&a, &mut tmp, w, h, box_r, true);
        box_pass(&tmp, &mut a, w, h, box_r, false);
    }
    let (width, height) = (out.width() as i64, out.height() as i64);
    let (l, t) = (l as i64, t as i64);
    let pixels = out.pixels_mut();
    for y in 0..h {
        let oy = t + y as i64;
        if !(0..height).contains(&oy) {
            continue;
        }
        for x in 0..w {
            let ox = l + x as i64;
            if !(0..width).contains(&ox) {
                continue;
            }
            let m = f64::from(a[y * w + x]) / 255.0 * s.opacity;
            if m <= 0.0 {
                continue;
            }
            // In bounds, checked above.
            let Some(px) = pixels.get_mut((oy * width + ox) as usize) else {
                continue;
            };
            let keep = 1.0 - m;
            let ch = |v: u8| (f64::from(v) * keep).round() as u8;
            let alpha = (f64::from(px.alpha()) * keep + m * 255.0)
                .round()
                .min(255.0) as u8;
            if let Some(p) =
                PremultipliedColorU8::from_rgba(ch(px.red()), ch(px.green()), ch(px.blue()), alpha)
            {
                *px = p;
            }
        }
    }
    Ok(())
}

/// The corner radius in 1x pixels, at most half the content's shorter side.
pub(crate) fn clamped_radius(radius: f64, layout: &Layout) -> f32 {
    let most = f64::from(layout.content.width.min(layout.content.height)) / 2.0;
    radius.min(most) as f32
}

/// Draws the screenshot (and the balance fill) inside the content box, clipped to its corners.
/// `shot` holds the source pixels of the crop only, so resampling never reads past its edges.
pub(crate) fn draw_shot(
    out: &mut Pixmap,
    shot_pixels: &Pixmap,
    frame: &Frame<'_>,
    layout: &Layout,
    scale: f64,
) {
    let to_out = layout.canvas_to_output(scale);
    let (Some(content), Some(shot)) = (
        out_rect(layout.content, to_out),
        out_rect(layout.shot, to_out),
    ) else {
        return;
    };
    let radius = clamped_radius(frame.radius, layout) * scale as f32;
    let Some(content_path) = rounded_rect(content, radius) else {
        return;
    };
    // Whole-pixel copies at 1x; smooth resampling at any other scale.
    let quality = if scale == 1.0 {
        FilterQuality::Nearest
    } else {
        FilterQuality::Bicubic
    };
    let paint = Paint {
        shader: Pattern::new(
            shot_pixels.as_ref(),
            SpreadMode::Pad,
            quality,
            1.0,
            Transform::from_translate(layout.crop.x as f32, layout.crop.y as f32)
                .post_concat(layout.source_to_canvas())
                .post_concat(to_out),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    match layout.balance_color {
        None => out.fill_path(
            &content_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        ),
        Some(fill) => {
            let mut solid = Paint::default();
            solid.set_color(paint_color(fill));
            solid.anti_alias = true;
            out.fill_path(
                &content_path,
                &solid,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            let mask = if radius > 0.0 {
                let Some(mut m) = Mask::new(out.width(), out.height()) else {
                    return;
                };
                m.fill_path(
                    &content_path,
                    FillRule::Winding,
                    true,
                    Transform::identity(),
                );
                Some(m)
            } else {
                None
            };
            out.fill_rect(shot, &paint, Transform::identity(), mask.as_ref());
        }
    }
}

/// Draws the border inside the content edge.
pub(crate) fn draw_border(out: &mut Pixmap, frame: &Frame<'_>, layout: &Layout, scale: f64) {
    let b = frame.border;
    if b.width <= 0.0 || b.color.a() <= 0.0 {
        return;
    }
    let to_out = layout.canvas_to_output(scale);
    let Some(content) = out_rect(layout.content, to_out) else {
        return;
    };
    let most = f64::from(layout.content.width.min(layout.content.height)) / 2.0;
    let width = (b.width.min(most) * scale) as f32;
    let half = width / 2.0;
    let Some(inner) = content.inset(half, half) else {
        return;
    };
    let radius = (clamped_radius(frame.radius, layout) * scale as f32 - half).max(0.0);
    let Some(path) = rounded_rect(inner, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(paint_color(b.color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    out.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32) -> RgbaImage {
        RgbaImage::filled(w, h, Color::WHITE).unwrap()
    }

    #[test]
    fn sides_rotate_clockwise() {
        let s = Sides {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        };
        let one = rotate_sides(s, 1);
        assert_eq!((one.left, one.top, one.right, one.bottom), (4, 1, 2, 3));
        assert_eq!(rotate_sides(rotate_sides(s, 2), 2), s);
        assert_eq!(rotate_sides(rotate_sides(s, 1), 3), s);
    }

    #[test]
    fn padding_and_aspect_only_add_canvas() {
        let frame = Frame {
            padding: 10.0,
            aspect: Some((2, 1)),
            ..Frame::default()
        };
        let l = Layout::new(&img(100, 50), None, 0, &frame, None).unwrap();
        assert_eq!(l.padding, 5);
        // 110 x 60, grown to 2:1.
        assert_eq!(l.canvas, (120, 60));
        assert_eq!((l.shot.x, l.shot.y), (10, 5));
        let tall = Frame {
            aspect: Some((1, 2)),
            ..Frame::default()
        };
        assert_eq!(
            Layout::new(&img(100, 50), None, 0, &tall, None)
                .unwrap()
                .canvas,
            (100, 200)
        );
    }

    #[test]
    fn rotation_swaps_the_shot() {
        let l = Layout::new(&img(30, 10), None, 1, &Frame::default(), None).unwrap();
        assert_eq!(l.canvas, (10, 30));
        let t = l.source_to_canvas();
        // Source top-left lands top-right after a clockwise turn.
        let mut p = [tiny_skia::Point::from_xy(0.0, 0.0)];
        t.map_points(&mut p);
        assert_eq!((p[0].x, p[0].y), (10.0, 0.0));
    }

    #[test]
    fn bad_values_are_refused() {
        let i = img(4, 4);
        let bad = [
            Frame {
                padding: f64::NAN,
                ..Frame::default()
            },
            Frame {
                radius: -1.0,
                ..Frame::default()
            },
            Frame {
                aspect: Some((0, 1)),
                ..Frame::default()
            },
            Frame {
                shadow: Shadow {
                    opacity: 2.0,
                    ..Shadow::default()
                },
                ..Frame::default()
            },
            Frame {
                background: Background::Gradient(Gradient {
                    kind: GradientKind::Linear,
                    angle: 0.0,
                    stops: vec![],
                }),
                ..Frame::default()
            },
        ];
        for f in bad {
            assert!(Layout::new(&i, None, 0, &f, None).is_err(), "{f:?}");
        }
    }
}
