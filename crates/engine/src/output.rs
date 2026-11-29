//! A Snap document as pixels: the mapping from `shade_doc::Document` onto the renderer's
//! [`Scene`], and the one render every way out of Snap uses (docs/architecture.md §6).
//!
//! `doc` and `render` share layer L1, so neither knows the other's types; this module is the
//! bridge. Save, export, copy, upload, open with and `snap.render` all call [`render`], so
//! they give the same pixels at the same scale.
//!
//! Annotations: [`items`] maps each annotation onto a render [`Item`]. Render's annotation
//! kinds are still empty until M3.7 to M3.9 fill `shapes`, `annot_text` and `hide`; each of
//! those stories adds its kinds to the `match` in [`item`].

use shade_core::{Error, RgbaImage};
use shade_doc::{Annotation, Aspect, Background, Document, FrameSettings, GradientKind};
use shade_render::frame::{self as rframe, Frame};
use shade_render::{Item, Renderer, Scene};

/// The renderer's frame for `settings`. Borrows the background image, if any.
pub fn frame(settings: &FrameSettings) -> Frame<'_> {
    Frame {
        background: match &settings.background {
            Background::None => rframe::Background::None,
            Background::Solid { color } => rframe::Background::Solid(*color),
            Background::Gradient { gradient } => rframe::Background::Gradient(rframe::Gradient {
                kind: match gradient.kind {
                    GradientKind::Linear => rframe::GradientKind::Linear,
                    GradientKind::Radial => rframe::GradientKind::Radial,
                    GradientKind::Conic => rframe::GradientKind::Conic,
                },
                angle: gradient.angle.get(),
                stops: gradient
                    .stops
                    .as_slice()
                    .iter()
                    .map(|s| rframe::Stop {
                        offset: s.offset.get(),
                        color: s.color,
                    })
                    .collect(),
            }),
            Background::Image { image } => rframe::Background::Image(image.image()),
        },
        padding: settings.padding.get(),
        radius: settings.radius.get(),
        shadow: rframe::Shadow {
            size: settings.shadow.size.get(),
            offset: settings.shadow.offset.get(),
            opacity: settings.shadow.opacity.get(),
        },
        border: rframe::Border {
            width: settings.border.width.get(),
            color: settings.border.color,
        },
        aspect: match settings.aspect {
            Aspect::Auto => None,
            Aspect::Ratio { width, height } => Some((width, height)),
        },
        balance: settings.balance,
    }
}

/// The document's annotations as render items, bottom to top.
pub fn items(doc: &Document) -> Vec<Item> {
    doc.annotations().iter().filter_map(item).collect()
}

/// One annotation as a render item, or `None` while its kind has no draw function yet.
fn item(annotation: &Annotation) -> Option<Item> {
    // Hook for M3.7 (shapes), M3.8 (text and numbers) and M3.9 (hides): map each
    // `shade_doc::Shape` variant onto its `Item` here.
    let _ = annotation;
    None
}

/// Renders `doc` at `scale` (1.0 for full resolution) with `renderer`.
pub fn render(renderer: &mut Renderer, doc: &Document, scale: f64) -> Result<RgbaImage, Error> {
    let frame = frame(doc.frame());
    let items = items(doc);
    let crop = doc.crop();
    let scene = Scene {
        source: doc.source().image(),
        crop: crop.shot,
        rotation: doc.rotation().quarter_turns(),
        frame: &frame,
        export_crop: crop.image,
        items: &items,
    };
    renderer.render(&scene, scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::Color;

    #[test]
    fn a_plain_document_renders_its_source_exactly() {
        let mut px = Vec::new();
        for i in 0..12u8 {
            px.extend_from_slice(&[i * 20, 255 - i * 20, 7, 255 - i]);
        }
        let image = RgbaImage::new(4, 3, px).unwrap();
        let doc = Document::new(image.clone()).unwrap();
        let out = render(&mut Renderer::new(), &doc, 1.0).unwrap();
        assert_eq!(out, image);
    }

    #[test]
    fn frame_settings_map_onto_the_render_frame() {
        let mut doc = Document::new(RgbaImage::filled(4, 4, Color::WHITE).unwrap()).unwrap();
        let mut settings = doc.frame().clone();
        settings.background = Background::Solid {
            color: Color::from_rgba8(1, 2, 3, 255),
        };
        settings.balance = true;
        settings.aspect = Aspect::ratio(16, 9).unwrap();
        doc.apply(crate::looks::frame_op(settings)).unwrap();
        let f = frame(doc.frame());
        assert_eq!(
            f.background,
            rframe::Background::Solid(Color::from_rgba8(1, 2, 3, 255))
        );
        assert!(f.balance);
        assert_eq!(f.aspect, Some((16, 9)));
    }
}
