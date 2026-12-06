//! The magnifier of the eyedropper loupe and the area selector: a rounded square crop of the
//! frozen desktop around one pixel, drawn large with a pixel grid and the two-tone target on
//! the middle pixel (docs/ux-guidelines.md §7). Its cells are whole screen pixels and its
//! corner sits on a pixel boundary, so every cell is the same size and every grid line is one
//! sharp pixel.

use anchan_core::{PixelRect, RgbaImage};
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::checker::{cached_texture, color32, ink, paper};
use egui::epaint::RectShape;
use egui::{
    Color32, ColorImage, CornerRadius, Id, Pos2, Rect, Stroke, StrokeKind, TextureOptions, Ui,
    Vec2, pos2,
};

/// Width of the frame around the magnifier.
pub const RING: f32 = 4.0;
/// Corner radius of the magnifier, inside its frame.
pub const RADIUS: f32 = 20.0;

/// What one magnifier shows.
#[derive(Debug, Clone, Copy)]
pub struct Lens<'a> {
    /// The frozen desktop.
    pub image: &'a RgbaImage,
    /// Only these pixels are shown (the monitor); the rest is left dark.
    pub clip: PixelRect,
    /// The middle pixel.
    pub pixel: (u32, u32),
    /// Pixels across; odd, so one sits in the middle.
    pub cells: usize,
    /// The square's side in points, without the frame (rounded to whole cells).
    pub size: f32,
}

/// Paints `lens` centered at `center`. `id` keys its texture, one per magnifier on screen.
pub fn paint(ui: &Ui, t: &Tokens, id: Id, center: Pos2, lens: Lens<'_>) {
    let Lens {
        image,
        clip,
        pixel,
        cells,
        size,
    } = lens;
    let cells = cells.max(1);
    let half = i64::try_from(cells / 2).unwrap_or(7);
    let (px, py) = (i64::from(pixel.0), i64::from(pixel.1));
    let (left, top) = (i64::from(clip.x), i64::from(clip.y));
    let (right, bottom) = (left + i64::from(clip.width), top + i64::from(clip.height));
    let mut colors = Vec::with_capacity(cells * cells);
    for dy in -half..=half {
        for dx in -half..=half {
            let (x, y) = (px + dx, py + dy);
            let shown = (left..right).contains(&x) && (top..bottom).contains(&y);
            let c = shown
                .then(|| u32::try_from(x).ok().zip(u32::try_from(y).ok()))
                .flatten()
                .and_then(|(x, y)| image.pixel(x, y))
                .map_or(Color32::TRANSPARENT, color32);
            colors.push(c);
        }
    }
    let crop = ColorImage::new([cells, cells], colors);
    let texture = cached_texture(
        ui.ctx(),
        id.with("magnifier"),
        crop,
        TextureOptions::NEAREST,
    );

    // Whole screen pixels per cell, and the grid's corner on a pixel boundary.
    let ppp = ui.ctx().pixels_per_point();
    let cell_px = (size * ppp / cells as f32).round().max(1.0);
    let cell = cell_px / ppp;
    let side = cell * cells as f32;
    let snap = |v: f32| (v * ppp).round() / ppp;
    let corner = pos2(snap(center.x - side / 2.0), snap(center.y - side / 2.0));
    let rect = Rect::from_min_size(corner, Vec2::splat(side));
    let px = 1.0 / ppp;
    let radius = RADIUS.min(side / 2.0);
    let round = |r: f32| CornerRadius::same(r.round().clamp(0.0, 255.0) as u8);

    let painter = ui.painter();
    painter.add(
        t.shadows
            .large
            .as_shape(rect.expand(RING), round(radius + RING)),
    );
    // Under the crop, for pixels off the monitor; inset so no dark fringe shows at its edge.
    painter.rect_filled(rect.shrink(px), round(radius), ink(t));
    painter.add(
        RectShape::filled(rect, round(radius), Color32::WHITE)
            .with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))),
    );

    // The pixel grid: one screen pixel wide, just inside each cell edge, stopping short of
    // the rounded corners.
    let line = ink(t).gamma_multiply(0.35);
    // How far a line `d` from an edge starts inside the corner's curve.
    let inset = |d: f32| {
        let k = radius - d.min(side - d);
        if k <= 0.0 {
            0.0
        } else {
            snap(radius - (radius * radius - k * k).max(0.0).sqrt())
        }
    };
    for i in 1..cells {
        let d = i as f32 * cell;
        let skip = inset(d);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.min.x + d, rect.min.y + skip),
                pos2(rect.min.x + d + px, rect.max.y - skip),
            ),
            0.0,
            line,
        );
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.min.x + skip, rect.min.y + d),
                pos2(rect.max.x - skip, rect.min.y + d + px),
            ),
            0.0,
            line,
        );
    }

    let half = (cells / 2) as f32;
    target_square(
        painter,
        t,
        Rect::from_min_size(corner + Vec2::splat(half * cell), Vec2::splat(cell)),
    );
    // The frame overlaps the crop by a pixel, so its edge never shows a seam.
    painter.rect_stroke(
        rect.shrink(px),
        round(radius - px),
        Stroke::new(RING + px, paper(t)),
        StrokeKind::Outside,
    );
}

/// The two-tone target: a paper square outside an ink one, visible on any color.
pub fn target_square(painter: &egui::Painter, t: &Tokens, rect: Rect) {
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, paper(t)), StrokeKind::Outside);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, ink(t)), StrokeKind::Inside);
}
