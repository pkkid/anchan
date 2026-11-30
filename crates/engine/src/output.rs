//! A Snap document as pixels: the mapping from `shade_doc::Document` onto the renderer's
//! [`Scene`], and the one render every way out of Snap uses (docs/architecture.md §6).
//!
//! `doc` and `render` share layer L1, so neither knows the other's types; this module is the
//! bridge. Save, export, copy, upload, open with and `snap.render` all call [`render`], so
//! they give the same pixels at the same scale.
//!
//! Annotations: [`items`] maps each annotation onto a render [`Item`], field by field. Strokes
//! and shapes (M3.7) are mapped; text, numbers (M3.8) and hides (M3.9) are skipped until
//! render can draw them, and those stories add them to the `match` in [`item`].

use shade_core::arrow::Route;
use shade_core::{Error, RgbaImage};
use shade_doc::style::{ArrowHeads, ArrowPath, Dash, LineStyle, ShapeStyle};
use shade_doc::{Annotation, Aspect, Background, Document, FrameSettings, GradientKind, Shape};
use shade_render::frame::{self as rframe, Frame};
use shade_render::shapes;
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
    use shade_render::shapes::Shape as R;
    let shape = match &annotation.shape {
        Shape::Pen { points, style } => R::Pen {
            points: points.as_slice().to_vec(),
            color: style.color,
            width: style.width.get(),
        },
        Shape::Highlighter { points, style } => R::Highlighter {
            points: points.as_slice().to_vec(),
            color: style.color,
            width: style.width.get(),
        },
        Shape::Line { start, end, style } => R::Line {
            start: *start,
            end: *end,
            style: line_style(style),
        },
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => R::Arrow {
            start: *start,
            end: *end,
            control: *control,
            style: line_style(&style.line),
            heads: match style.heads {
                ArrowHeads::None => shapes::Heads::None,
                ArrowHeads::End => shapes::Heads::End,
                ArrowHeads::Both => shapes::Heads::Both,
            },
            route: match style.path {
                ArrowPath::Straight => Route::Straight,
                ArrowPath::Curved => Route::Curved,
                ArrowPath::Elbow => Route::Elbow,
            },
        },
        Shape::Rect { rect, style } => R::Rect {
            rect: *rect,
            style: shape_style(style),
            radius: style.radius.get(),
        },
        Shape::Oval { rect, style } => R::Oval {
            rect: *rect,
            style: shape_style(style),
        },
        // Hook for M3.8 (text and numbers) and M3.9 (hides): map them onto their `Item`s here
        // once render can draw them.
        Shape::Text { .. } | Shape::Number { .. } | Shape::Hide { .. } => return None,
    };
    Some(Item::Shape(shape))
}

fn dash(d: Dash) -> shapes::Dash {
    match d {
        Dash::Solid => shapes::Dash::Solid,
        Dash::Dashed => shapes::Dash::Dashed,
        Dash::Dotted => shapes::Dash::Dotted,
    }
}

fn line_style(s: &LineStyle) -> shapes::LineStyle {
    shapes::LineStyle {
        color: s.color,
        width: s.width.get(),
        dash: dash(s.dash),
        outline: s.outline,
        shadow: s.shadow,
    }
}

fn shape_style(s: &ShapeStyle) -> shapes::ShapeStyle {
    shapes::ShapeStyle {
        color: s.color,
        width: s.width.get(),
        dash: dash(s.dash),
        fill: s.fill,
    }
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
    fn shapes_are_drawn_into_the_render() {
        use shade_core::{Point, Rect};
        use shade_doc::Op;
        let mut doc = Document::new(RgbaImage::filled(20, 20, Color::WHITE).unwrap()).unwrap();
        let rect = Shape::Rect {
            rect: Rect::new(4.0, 4.0, 12.0, 12.0).unwrap(),
            style: ShapeStyle {
                fill: Some(Color::from_rgba8(0, 0, 255, 255)),
                ..ShapeStyle::default()
            },
        };
        let id = doc.next_annotation_id().unwrap();
        doc.apply(Op::Add {
            index: 0,
            annotation: Annotation { id, shape: rect },
        })
        .unwrap();
        let line = Shape::Line {
            start: Point::new(0.0, 1.0).unwrap(),
            end: Point::new(20.0, 1.0).unwrap(),
            style: LineStyle::default(),
        };
        assert!(item(&Annotation { id, shape: line }).is_some());
        let out = render(&mut Renderer::new(), &doc, 1.0).unwrap();
        assert_eq!(out.pixel(10, 10), Some(Color::from_rgba8(0, 0, 255, 255)));
        assert_eq!(out.pixel(0, 19), Some(Color::WHITE));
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
