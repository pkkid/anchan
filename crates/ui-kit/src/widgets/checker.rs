//! The checkerboard drawn under translucent colors, the cached textures the color widgets
//! paint with, and the neutral "paper" and "ink" colors derived from the tokens.
//!
//! Widgets that show a user's color (slider tracks, swatches) draw it over a checkerboard so
//! alpha reads at a glance. Knob rings, the checkerboard and OSD-style pills need a neutral
//! white and near-black that stay the same in both schemes; [`paper`] and [`ink`] pick them
//! from the tokens (the lighter and darker of `fg` and `view_bg`), so no widget hard-codes a
//! color.

use egui::epaint::RectShape;
use egui::{
    Color32, ColorImage, Context, CornerRadius, Id, Painter, Pos2, Rect, TextureHandle,
    TextureOptions,
};

use crate::tokens::Tokens;

/// Checkerboard square size in points.
pub const CHECKER_TILE: f32 = 7.0;

/// The opaque, lighter of `fg` and `view_bg`: white in both Adwaita schemes.
pub fn paper(tokens: &Tokens) -> Color32 {
    let (fg, view) = (opaque(tokens.colors.fg), opaque(tokens.colors.view_bg));
    if luma(fg) >= luma(view) { fg } else { view }
}

/// The opaque, darker of `fg` and `view_bg`: near black in both Adwaita schemes.
pub fn ink(tokens: &Tokens) -> Color32 {
    let (fg, view) = (opaque(tokens.colors.fg), opaque(tokens.colors.view_bg));
    if luma(fg) < luma(view) { fg } else { view }
}

/// The two checkerboard colors: paper, and paper mixed a fifth of the way to ink.
pub fn checker_colors(tokens: &Tokens) -> [Color32; 2] {
    let (p, i) = (paper(tokens), ink(tokens));
    [p, mix(p, i, 0.2)]
}

/// Paints a checkerboard of [`CHECKER_TILE`] squares filling `rect` with `radius` corners.
/// `id` names the cached texture; use one per widget.
pub fn paint_checker(painter: &Painter, id: Id, rect: Rect, radius: CornerRadius, tokens: &Tokens) {
    let cols = (rect.width() / CHECKER_TILE).round().max(1.0) as usize;
    let rows = (rect.height() / CHECKER_TILE).round().max(1.0) as usize;
    let [a, b] = checker_colors(tokens);
    let pixels = (0..rows)
        .flat_map(|y| (0..cols).map(move |x| if (x + y) % 2 == 0 { a } else { b }))
        .collect();
    let image = ColorImage::new([cols, rows], pixels);
    let texture = cached_texture(painter.ctx(), id, image, TextureOptions::NEAREST);
    paint_textured(painter, rect, radius, &texture);
}

/// Paints `texture` stretched over `rect` with `radius` corners.
pub fn paint_textured(
    painter: &Painter,
    rect: Rect,
    radius: CornerRadius,
    texture: &TextureHandle,
) {
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
}

/// A texture kept in `ctx`'s memory under `id`, re-uploaded only when `image` changes.
pub fn cached_texture(
    ctx: &Context,
    id: Id,
    image: ColorImage,
    options: TextureOptions,
) -> TextureHandle {
    let key = id.with("shade-texture");
    let cached: Option<(ColorImage, TextureHandle)> = ctx.data(|d| d.get_temp(key));
    if let Some((old, handle)) = cached {
        if old == image {
            return handle;
        }
        let mut handle = handle;
        handle.set(image.clone(), options);
        ctx.data_mut(|d| d.insert_temp(key, (image, handle.clone())));
        return handle;
    }
    let handle = ctx.load_texture(format!("shade-{key:?}"), image.clone(), options);
    ctx.data_mut(|d| d.insert_temp(key, (image, handle.clone())));
    handle
}

/// A Shade color as an egui color (straight alpha in, premultiplied out).
pub fn color32(c: shade_core::Color) -> Color32 {
    let [r, g, b, a] = c.to_rgba8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// `c` with full alpha (straight color kept).
fn opaque(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgb(r, g, b)
}

/// Rough perceived lightness, enough to order two colors.
fn luma(c: Color32) -> u32 {
    299 * u32::from(c.r()) + 587 * u32::from(c.g()) + 114 * u32::from(c.b())
}

/// `a` moved `t` of the way to `b`, per sRGB channel. Both opaque.
pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scheme;
    use crate::tokens::ADWAITA_BLUE;

    #[test]
    fn paper_is_white_and_ink_is_dark_in_both_schemes() {
        for scheme in [Scheme::Dark, Scheme::Light] {
            let t = Tokens::adwaita(scheme, ADWAITA_BLUE);
            assert_eq!(paper(&t), Color32::from_rgb(255, 255, 255), "{scheme:?}");
            let i = ink(&t);
            assert!(i.r() < 40 && i.g() < 40 && i.b() < 40, "{scheme:?} {i:?}");
            let [a, b] = checker_colors(&t);
            assert!(luma(a) > luma(b));
        }
    }

    #[test]
    fn mix_ends_are_exact() {
        let (a, b) = (
            Color32::from_rgb(0, 100, 200),
            Color32::from_rgb(200, 0, 100),
        );
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(100, 50, 150));
    }
}
