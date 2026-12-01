//! The round magnifier of the eyedropper loupe and the area selector: a crop of the frozen
//! desktop around one pixel, drawn large with a pixel grid and the two-tone target on the
//! middle pixel (docs/ux-guidelines.md §7).

use egui::epaint::{Mesh, Vertex};
use egui::{
    Color32, ColorImage, CornerRadius, Id, Pos2, Rect, Shape, Stroke, StrokeKind, TextureOptions,
    Ui, Vec2, pos2, vec2,
};
use shade_core::{PixelRect, RgbaImage};
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::checker::{cached_texture, color32, ink, paper};

/// Width of the ring around the magnifier.
pub const RING: f32 = 4.0;
/// Segments of the magnifier's circle.
const SEGMENTS: usize = 96;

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
    /// The circle's diameter in points, without the ring.
    pub diameter: f32,
}

/// Paints `lens` centered at `center`. `id` keys its texture, one per magnifier on screen.
pub fn paint(ui: &Ui, t: &Tokens, id: Id, center: Pos2, lens: Lens<'_>) {
    let Lens {
        image,
        clip,
        pixel,
        cells,
        diameter,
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

    let painter = ui.painter();
    let r = diameter / 2.0;
    let ring = Rect::from_center_size(center, Vec2::splat(diameter + 2.0 * RING));
    painter.add(t.shadows.large.as_shape(ring, CornerRadius::same(u8::MAX)));
    painter.circle_filled(center, r, ink(t));

    // A fan of triangles textured with the crop: the circle inscribed in the grid square.
    let mut mesh = Mesh::with_texture(texture.id());
    mesh.vertices.push(Vertex {
        pos: center,
        uv: pos2(0.5, 0.5),
        color: Color32::WHITE,
    });
    for i in 0..=SEGMENTS {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        mesh.vertices.push(Vertex {
            pos: center + d * r,
            uv: pos2(0.5 + d.x / 2.0, 0.5 + d.y / 2.0),
            color: Color32::WHITE,
        });
    }
    for i in 1..=SEGMENTS as u32 {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));

    // The pixel grid, as chords of the circle.
    let cell = diameter / cells as f32;
    let line = Stroke::new(1.0, ink(t).gamma_multiply(0.35));
    for i in 1..cells {
        let off = -r + i as f32 * cell;
        let half_chord = (r * r - off * off).max(0.0).sqrt();
        painter.line_segment(
            [
                center + vec2(off, -half_chord),
                center + vec2(off, half_chord),
            ],
            line,
        );
        painter.line_segment(
            [
                center + vec2(-half_chord, off),
                center + vec2(half_chord, off),
            ],
            line,
        );
    }

    target_square(
        painter,
        t,
        Rect::from_center_size(center, Vec2::splat(cell)),
    );
    painter.circle_stroke(center, r + RING / 2.0, Stroke::new(RING, paper(t)));
}

/// The two-tone target: a paper square outside an ink one, visible on any color.
pub fn target_square(painter: &egui::Painter, t: &Tokens, rect: Rect) {
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, paper(t)), StrokeKind::Outside);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, ink(t)), StrokeKind::Inside);
}
