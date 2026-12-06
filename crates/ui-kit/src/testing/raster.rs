//! A CPU rasterizer for egui's tessellated output, drawing into a `tiny-skia` pixmap.
//!
//! It does what egui's GPU renderers do, in software: each mesh triangle is filled under its
//! clip rectangle, vertex colors and texture samples are multiplied in gamma space, and the
//! result is blended premultiplied source-over. Shared triangle edges follow a top-left fill
//! rule, so no pixel is drawn twice. It is deterministic on one machine, which is what
//! snapshot baselines need; [`super::compare`] allows a small tolerance for the rest.

use std::collections::{HashMap, HashSet};

use egui::TexturesDelta;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId, Vertex};
use egui::{Color32, Pos2, TextureFilter};
use tiny_skia::Pixmap;

/// Why a frame could not be rasterized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterError {
    /// The pixmap size is zero or too large.
    BadSize([u32; 2]),
    /// A mesh uses a texture that was never uploaded.
    MissingTexture(TextureId),
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RasterError::BadSize([w, h]) => write!(f, "cannot make a {w}x{h} pixmap"),
            RasterError::MissingTexture(id) => write!(f, "texture {id:?} was never uploaded"),
        }
    }
}

impl std::error::Error for RasterError {}

/// One uploaded texture.
#[derive(Debug, Clone)]
struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
    filter: TextureFilter,
}

/// The textures egui has uploaded, kept up to date from each frame's [`TexturesDelta`].
#[derive(Debug, Clone, Default)]
pub struct Textures {
    map: HashMap<TextureId, Texture>,
    /// Freed by the last frame, which may still paint with them.
    freed: HashSet<TextureId>,
}

impl Textures {
    /// Applies one frame's uploads and frees. Like a GPU renderer, a frame's frees take effect
    /// only after that frame is painted, so they are dropped when the next frame arrives.
    pub fn apply(&mut self, delta: &TexturesDelta) {
        for id in self.freed.drain() {
            self.map.remove(&id);
        }
        for (id, image_delta) in delta
            .set
            .iter()
            .flat_map(|(id, deltas)| deltas.iter().map(move |d| (id, d)))
        {
            let ImageData::Color(image) = &image_delta.image;
            let filter = image_delta.options.magnification;
            match image_delta.pos {
                None => {
                    self.map.insert(
                        *id,
                        Texture {
                            size: image.size,
                            pixels: image.pixels.clone(),
                            filter,
                        },
                    );
                }
                Some([x0, y0]) => {
                    let Some(texture) = self.map.get_mut(id) else {
                        continue;
                    };
                    texture.filter = filter;
                    let [w, h] = image.size;
                    for y in 0..h {
                        for x in 0..w {
                            let (tx, ty) = (x0 + x, y0 + y);
                            if tx < texture.size[0] && ty < texture.size[1] {
                                texture.pixels[ty * texture.size[0] + tx] = image.pixels[y * w + x];
                            }
                        }
                    }
                }
            }
        }
        self.freed.extend(delta.free.iter().copied());
    }

    /// The number of live textures.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True when nothing is uploaded.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl Texture {
    /// Samples at `uv` (0..1), returning premultiplied RGBA in 0..1.
    fn sample(&self, uv: Pos2) -> [f32; 4] {
        let [w, h] = self.size;
        if w == 0 || h == 0 {
            return [0.0; 4];
        }
        let at = |x: usize, y: usize| -> [f32; 4] {
            let c = self.pixels[y.min(h - 1) * w + x.min(w - 1)];
            [c.r(), c.g(), c.b(), c.a()].map(|v| f32::from(v) / 255.0)
        };
        let fx = uv.x * w as f32;
        let fy = uv.y * h as f32;
        match self.filter {
            TextureFilter::Nearest => {
                let x = fx.floor().max(0.0) as usize;
                let y = fy.floor().max(0.0) as usize;
                at(x, y)
            }
            TextureFilter::Linear => {
                let fx = (fx - 0.5).max(0.0);
                let fy = (fy - 0.5).max(0.0);
                let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
                let (tx, ty) = (fx.fract(), fy.fract());
                let (a, b) = (at(x0, y0), at(x0 + 1, y0));
                let (c, d) = (at(x0, y0 + 1), at(x0 + 1, y0 + 1));
                std::array::from_fn(|i| {
                    let top = a[i] + (b[i] - a[i]) * tx;
                    let bottom = c[i] + (d[i] - c[i]) * tx;
                    top + (bottom - top) * ty
                })
            }
        }
    }
}

/// Rasterizes `primitives` onto a `size` pixel pixmap filled with `background`.
///
/// Positions are in points and scaled by `pixels_per_point`. Paint callbacks are skipped: no
/// Anchan widget uses them.
pub fn rasterize(
    primitives: &[ClippedPrimitive],
    textures: &Textures,
    size: [u32; 2],
    pixels_per_point: f32,
    background: Color32,
) -> Result<Pixmap, RasterError> {
    let mut pixmap = Pixmap::new(size[0], size[1]).ok_or(RasterError::BadSize(size))?;
    let [r, g, b, a] = background.to_array();
    if let Some(bg) = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a) {
        pixmap.pixels_mut().fill(bg);
    }
    let canvas = Canvas {
        width: size[0] as usize,
        height: size[1] as usize,
    };
    for prim in primitives {
        let Primitive::Mesh(mesh) = &prim.primitive else {
            continue;
        };
        let texture = textures
            .map
            .get(&mesh.texture_id)
            .ok_or(RasterError::MissingTexture(mesh.texture_id))?;
        let clip = prim.clip_rect * pixels_per_point;
        let clip = [
            clip.min.x.round().max(0.0) as usize,
            clip.min.y.round().max(0.0) as usize,
            (clip.max.x.round().max(0.0) as usize).min(canvas.width),
            (clip.max.y.round().max(0.0) as usize).min(canvas.height),
        ];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let vertex = |i: u32| mesh.vertices.get(i as usize).copied();
            let (Some(v0), Some(v1), Some(v2)) = (vertex(tri[0]), vertex(tri[1]), vertex(tri[2]))
            else {
                continue;
            };
            canvas.triangle(
                pixmap.data_mut(),
                [v0, v1, v2],
                pixels_per_point,
                clip,
                texture,
            );
        }
    }
    Ok(pixmap)
}

struct Canvas {
    width: usize,
    height: usize,
}

/// Twice the signed area of (a, b, p): positive when p is on the inner side of a to b.
fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Whether a pixel centre exactly on the edge a to b belongs to this triangle. Exactly one of
/// the two triangles sharing an edge (which see it in opposite directions) owns it.
fn owns(a: Pos2, b: Pos2) -> bool {
    let d = b - a;
    d.y > 0.0 || (d.y == 0.0 && d.x < 0.0)
}

impl Canvas {
    fn triangle(
        &self,
        data: &mut [u8],
        verts: [Vertex; 3],
        ppp: f32,
        clip: [usize; 4],
        texture: &Texture,
    ) {
        let mut v = verts;
        let mut p = v.map(|v| Pos2::new(v.pos.x * ppp, v.pos.y * ppp));
        let mut area = edge(p[0], p[1], p[2]);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        if area < 0.0 {
            v.swap(1, 2);
            p.swap(1, 2);
            area = -area;
        }
        let min_x = p.iter().map(|q| q.x).fold(f32::INFINITY, f32::min);
        let max_x = p.iter().map(|q| q.x).fold(f32::NEG_INFINITY, f32::max);
        let min_y = p.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
        let max_y = p.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
        let x0 = (min_x.floor().max(0.0) as usize).max(clip[0]);
        let y0 = (min_y.floor().max(0.0) as usize).max(clip[1]);
        let x1 = (max_x.ceil().max(0.0) as usize).min(clip[2]);
        let y1 = (max_y.ceil().max(0.0) as usize).min(clip[3]);
        let edges = [(1, 2), (2, 0), (0, 1)];
        let owned = edges.map(|(a, b)| owns(p[a], p[b]));
        let colors = v.map(|v| {
            let c = v.color;
            [c.r(), c.g(), c.b(), c.a()].map(|x| f32::from(x) / 255.0)
        });
        for y in y0..y1 {
            for x in x0..x1 {
                let centre = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w = edges.map(|(a, b)| edge(p[a], p[b], centre));
                if !(0..3).all(|i| w[i] > 0.0 || (w[i] == 0.0 && owned[i])) {
                    continue;
                }
                let l = w.map(|w| w / area);
                let uv = Pos2::new(
                    l[0] * v[0].uv.x + l[1] * v[1].uv.x + l[2] * v[2].uv.x,
                    l[0] * v[0].uv.y + l[1] * v[1].uv.y + l[2] * v[2].uv.y,
                );
                let tex = texture.sample(uv);
                let src: [f32; 4] = std::array::from_fn(|i| {
                    (l[0] * colors[0][i] + l[1] * colors[1][i] + l[2] * colors[2][i]) * tex[i]
                });
                let at = (y * self.width + x) * 4;
                let Some(px) = data.get_mut(at..at + 4) else {
                    continue;
                };
                let keep = 1.0 - src[3].clamp(0.0, 1.0);
                for i in 0..4 {
                    let dst = f32::from(px[i]) / 255.0;
                    let out = (src[i] + dst * keep).clamp(0.0, 1.0);
                    px[i] = (out * 255.0).round() as u8;
                }
                // Premultiplied channels never exceed alpha.
                let alpha = px[3];
                for c in px.iter_mut().take(3) {
                    *c = (*c).min(alpha);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{ImageDelta, Mesh};
    use egui::{ColorImage, Rect, TextureOptions};

    use crate::tokens::{ADWAITA_BLUE, Colors, Scheme, Tokens};

    fn colors() -> Colors {
        Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE).colors
    }

    /// The opaque background and fill the tests draw with.
    fn bg() -> Color32 {
        colors().window_bg
    }
    fn fill() -> Color32 {
        colors().destructive_bg
    }

    /// A one-texel white texture, like egui's font atlas white pixel: the identity a vertex
    /// color is multiplied by, not a UI color.
    fn white() -> (Textures, TextureId) {
        let id = TextureId::Managed(0);
        let mut delta = TexturesDelta::default();
        let image = ColorImage::new([1, 1], vec![Color32::WHITE]);
        delta
            .set
            .entry(id)
            .or_default()
            .push(ImageDelta::full(image, TextureOptions::NEAREST));
        let mut textures = Textures::default();
        textures.apply(&delta);
        delta.clear();
        (textures, id)
    }

    fn rect_mesh(rect: Rect, color: Color32, id: TextureId) -> ClippedPrimitive {
        let mut mesh = Mesh::with_texture(id);
        mesh.add_colored_rect(rect, color);
        ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive: Primitive::Mesh(mesh),
        }
    }

    fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn fills_exactly_the_rect() {
        let (textures, id) = white();
        let rect = Rect::from_min_max(Pos2::new(2.0, 3.0), Pos2::new(6.0, 5.0));
        let image =
            rasterize(&[rect_mesh(rect, fill(), id)], &textures, [8, 8], 1.0, bg()).unwrap();
        let mut filled = 0;
        for y in 0..8 {
            for x in 0..8 {
                let inside = (2..6).contains(&x) && (3..5).contains(&y);
                let want = if inside { fill() } else { bg() };
                assert_eq!(px(&image, x, y), want.to_array(), "({x}, {y})");
                filled += usize::from(inside);
            }
        }
        assert_eq!(filled, 8);
    }

    #[test]
    fn shared_diagonal_is_drawn_once() {
        let (textures, id) = white();
        let half = colors().fg.gamma_multiply(0.5);
        let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(8.0, 8.0));
        let image = rasterize(&[rect_mesh(rect, half, id)], &textures, [8, 8], 1.0, bg()).unwrap();
        let first = px(&image, 0, 0);
        for i in 0..8 {
            assert_eq!(px(&image, i, i), first, "diagonal ({i}, {i})");
            assert_eq!(px(&image, 7 - i, i), first);
        }
    }

    #[test]
    fn clip_rect_and_scale_apply() {
        let (textures, id) = white();
        let mut prim = rect_mesh(
            Rect::from_min_max(Pos2::ZERO, Pos2::new(4.0, 4.0)),
            fill(),
            id,
        );
        prim.clip_rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 4.0));
        let image = rasterize(&[prim], &textures, [8, 8], 2.0, bg()).unwrap();
        assert_eq!(px(&image, 1, 7), fill().to_array());
        assert_eq!(px(&image, 2, 0), bg().to_array());
        assert_eq!(px(&image, 7, 7), bg().to_array());
    }

    #[test]
    fn missing_texture_and_bad_size_are_errors() {
        let (textures, id) = white();
        let other = TextureId::Managed(9);
        let mut prim = rect_mesh(
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            fill(),
            id,
        );
        if let Primitive::Mesh(mesh) = &mut prim.primitive {
            mesh.texture_id = other;
        }
        assert_eq!(
            rasterize(&[prim], &textures, [4, 4], 1.0, bg()).unwrap_err(),
            RasterError::MissingTexture(other)
        );
        assert_eq!(
            rasterize(&[], &textures, [0, 4], 1.0, bg()).unwrap_err(),
            RasterError::BadSize([0, 4])
        );
    }

    #[test]
    fn partial_updates_and_frees_apply() {
        let id = TextureId::Managed(1);
        let mut textures = Textures::default();
        let mut delta = TexturesDelta::default();
        let (old, new) = (colors().view_bg, colors().fg);
        let image = ColorImage::new([2, 2], vec![old; 4]);
        delta
            .set
            .entry(id)
            .or_default()
            .push(ImageDelta::full(image, TextureOptions::NEAREST));
        textures.apply(&delta);
        delta.clear();
        let patch = ColorImage::new([1, 1], vec![new]);
        delta.set.entry(id).or_default().push(ImageDelta::partial(
            [1, 1],
            patch,
            TextureOptions::NEAREST,
        ));
        textures.apply(&delta);
        delta.clear();
        let tex = &textures.map[&id];
        assert_eq!(tex.pixels, [old, old, old, new]);
        delta.free.insert(id);
        textures.apply(&delta);
        delta.clear();
        // The frame that freed it may still paint with it; the next frame drops it.
        assert_eq!(textures.len(), 1);
        textures.apply(&delta);
        assert!(textures.is_empty());
    }
}
