//! A Snap document as pixels: the mapping from `anchan_doc::Document` onto the renderer's
//! [`Scene`], and the one render every way out of Snap uses (docs/architecture.md §6).
//!
//! `doc` and `render` share layer L1, so neither knows the other's types; this module is the
//! bridge. Save, export, copy, upload, open with and `snap.render` all call [`render`], so
//! they give the same pixels at the same scale.
//!
//! Annotations: [`items`] maps each annotation onto a render [`Item`], field by field: strokes
//! and shapes, text and numbers, and hides. A number badge gets its number here: its position
//! among the document's badges (`Document::number_of`).

use anchan_core::arrow::Route;
use anchan_core::{Error, Point, Rect, RgbaImage};
use anchan_doc::style::{
    ArrowHeads, ArrowPath, Dash, HideMode, HideShape, HideStyle, LineStyle, ShapeStyle, TextAlign,
    TextBackground, TextStyle,
};
use anchan_doc::{Annotation, Aspect, Background, Document, FrameSettings, GradientKind, Shape};
use anchan_render::frame::{self as rframe, Frame};
use anchan_render::{Item, Renderer, Scene};
use anchan_render::{annot_text, hide, shapes, text as rtext};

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
    let mut badges = 0;
    doc.annotations()
        .iter()
        .map(|a| {
            if matches!(a.shape, Shape::Number { .. }) {
                badges += 1;
            }
            item(a, badges)
        })
        .collect()
}

/// One annotation as a render item. `badges` is the number of badges up to and including
/// this one.
fn item(annotation: &Annotation, badges: usize) -> Item {
    use anchan_render::shapes::Shape as R;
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
        Shape::Text {
            origin,
            text,
            style,
        } => return Item::Text(text_item(*origin, text.as_str(), style)),
        Shape::Number { center, style } => {
            return Item::Text(annot_text::Text::Number {
                center: *center,
                number: badges,
                diameter: style.size.get(),
                color: style.color,
                text_color: style.text_color,
            });
        }
        Shape::Hide { rect, style } => return Item::Hide(hide_item(*rect, style)),
    };
    Item::Shape(shape)
}

fn hide_item(rect: Rect, s: &HideStyle) -> hide::Hide {
    hide::Hide {
        rect,
        mode: match s.mode {
            HideMode::Blur => hide::Mode::Blur,
            HideMode::Pixelate => hide::Mode::Pixelate,
            HideMode::Redact => hide::Mode::Redact,
        },
        strength: s.strength.get(),
        outline: match s.shape {
            HideShape::Rect => hide::Outline::Rect,
            HideShape::Rounded => hide::Outline::Rounded,
            HideShape::Ellipse => hide::Outline::Ellipse,
        },
        color: s.color,
    }
}

fn text_item(origin: Point, text: &str, s: &TextStyle) -> annot_text::Text {
    annot_text::Text::Text {
        origin,
        text: text.to_owned(),
        style: rtext::TextStyle {
            family: rtext::Family::from_name(s.font.as_str()),
            size: s.size.get() as f32,
            bold: s.bold,
            italic: s.italic,
            align: match s.align {
                TextAlign::Left => rtext::Align::Left,
                TextAlign::Center => rtext::Align::Center,
                TextAlign::Right => rtext::Align::Right,
            },
            color: s.color,
            line_height: rtext::DEFAULT_LINE_HEIGHT,
        },
        background: match s.background {
            TextBackground::None => annot_text::TextBackground::None,
            TextBackground::Pill => annot_text::TextBackground::Pill,
            TextBackground::Box => annot_text::TextBackground::Box {
                radius: s.radius.get(),
            },
            TextBackground::Outline => annot_text::TextBackground::Outline,
        },
        background_color: s.background_color,
        background_opacity: s.background_opacity.get(),
    }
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

/// Where the source image lands in a render: the output size and the affine map from source
/// pixels (the space annotations live in) to output pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The output size at this scale, as [`render`] makes it.
    pub size: (u32, u32),
    /// `[a, b, c, d, e, f]`: `out_x = a*x + c*y + e`, `out_y = b*x + d*y + f`, with `(x, y)`
    /// in source pixels. It folds in the shot crop, the rotation, the frame and the export
    /// crop.
    pub source_to_output: [f64; 6],
}

impl Placement {
    /// The output position of source pixel position `(x, y)`.
    pub fn to_output(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.source_to_output;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

/// Where `doc`'s source image lands in its render at `scale`, without drawing it.
pub fn placement(doc: &Document, scale: f64) -> Result<Placement, Error> {
    let frame = frame(doc.frame());
    let crop = doc.crop();
    let scene = Scene {
        source: doc.source().image(),
        crop: crop.shot,
        rotation: doc.rotation().quarter_turns(),
        frame: &frame,
        export_crop: crop.image,
        items: &[],
    };
    let layout = Renderer::layout(&scene)?;
    let size = anchan_render::pipeline::output_size(&layout, scale)?;
    let t = layout.source_to_canvas();
    let (vx, vy) = (f64::from(layout.view.x), f64::from(layout.view.y));
    // canvas_to_output is a uniform scale after dropping the view origin.
    let source_to_output = [
        f64::from(t.sx) * scale,
        f64::from(t.ky) * scale,
        f64::from(t.kx) * scale,
        f64::from(t.sy) * scale,
        (f64::from(t.tx) - vx) * scale,
        (f64::from(t.ty) - vy) * scale,
    ];
    Ok(Placement {
        size,
        source_to_output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::Color;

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
        use anchan_core::{Point, Rect};
        use anchan_doc::Op;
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
        assert!(matches!(
            item(&Annotation { id, shape: line }, 0),
            Item::Shape(_)
        ));
        let out = render(&mut Renderer::new(), &doc, 1.0).unwrap();
        assert_eq!(out.pixel(10, 10), Some(Color::from_rgba8(0, 0, 255, 255)));
        assert_eq!(out.pixel(0, 19), Some(Color::WHITE));
    }

    #[test]
    fn hides_map_field_by_field_and_are_drawn_into_the_render() {
        use anchan_core::Rect;
        use anchan_doc::Op;
        use anchan_doc::style::Percent;
        // Distinct pixels, so a redact that let any through would show.
        let mut px = Vec::new();
        for y in 0..20u8 {
            for x in 0..30u8 {
                px.extend_from_slice(&[x * 8, y * 12, 200, 255]);
            }
        }
        let image = RgbaImage::new(30, 20, px).unwrap();
        let mut doc = Document::new(image.clone()).unwrap();
        let rect = Rect::new(2.0, 3.0, 10.0, 8.0).unwrap();
        let style = HideStyle {
            mode: HideMode::Redact,
            strength: Percent::new(70.0).unwrap(),
            shape: HideShape::Ellipse,
            color: Color::from_rgba8(9, 8, 7, 255),
        };
        let mapped = hide_item(rect, &style);
        assert_eq!(
            mapped,
            hide::Hide {
                rect,
                mode: hide::Mode::Redact,
                strength: 70.0,
                outline: hide::Outline::Ellipse,
                color: Color::from_rgba8(9, 8, 7, 255),
            }
        );
        for (mode, want) in [
            (HideMode::Blur, hide::Mode::Blur),
            (HideMode::Pixelate, hide::Mode::Pixelate),
        ] {
            assert_eq!(hide_item(rect, &HideStyle { mode, ..style }).mode, want);
        }
        let shapes = [
            (HideShape::Rect, hide::Outline::Rect),
            (HideShape::Rounded, hide::Outline::Rounded),
        ];
        for (shape, want) in shapes {
            assert_eq!(hide_item(rect, &HideStyle { shape, ..style }).outline, want);
        }

        let id = doc.next_annotation_id().unwrap();
        let shape = Shape::Hide {
            rect,
            style: HideStyle {
                shape: HideShape::Rect,
                ..style
            },
        };
        doc.apply(Op::Add {
            index: 0,
            annotation: Annotation { id, shape },
        })
        .unwrap();
        assert!(matches!(items(&doc)[..], [Item::Hide(_)]));
        let out = render(&mut Renderer::new(), &doc, 1.0).unwrap();
        for y in 0..20 {
            for x in 0..30 {
                let inside = (2..12).contains(&x) && (3..11).contains(&y);
                let want = if inside {
                    Color::from_rgba8(9, 8, 7, 255)
                } else {
                    image.pixel(x, y).unwrap()
                };
                assert_eq!(out.pixel(x, y), Some(want), "({x}, {y})");
            }
        }
    }

    #[test]
    fn text_and_badges_are_drawn_and_badges_renumber() {
        use anchan_core::Point;
        use anchan_doc::Op;
        use anchan_doc::style::NumberStyle;
        let mut doc = Document::new(RgbaImage::filled(80, 40, Color::WHITE).unwrap()).unwrap();
        let mut ids = Vec::new();
        for x in [10.0, 40.0, 70.0] {
            let id = doc.next_annotation_id().unwrap();
            let shape = Shape::Number {
                center: Point::new(x, 10.0).unwrap(),
                style: NumberStyle::default(),
            };
            let index = doc.annotations().len();
            doc.apply(Op::Add {
                index,
                annotation: Annotation { id, shape },
            })
            .unwrap();
            ids.push(id);
        }
        let id = doc.next_annotation_id().unwrap();
        let text = Shape::Text {
            origin: Point::new(4.0, 26.0).unwrap(),
            text: anchan_doc::Text::new("Hi").unwrap(),
            style: TextStyle {
                background: TextBackground::Box,
                background_color: Color::from_rgba8(0, 200, 0, 255),
                ..TextStyle::default()
            },
        };
        doc.apply(Op::Add {
            index: 3,
            annotation: Annotation { id, shape: text },
        })
        .unwrap();
        let numbers = |doc: &Document| {
            items(doc)
                .into_iter()
                .filter_map(|i| match i {
                    Item::Text(annot_text::Text::Number { number, .. }) => Some(number),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers(&doc), [1, 2, 3]);
        let out = render(&mut Renderer::new(), &doc, 1.0).unwrap();
        // The third badge's fill and the text box's green background.
        assert_eq!(out.pixel(70 - 14, 10), Some(TextStyle::default().color));
        assert_eq!(out.pixel(2, 27), Some(Color::from_rgba8(0, 200, 0, 255)));
        doc.apply(Op::Delete { ids: vec![ids[1]] }).unwrap();
        assert_eq!(numbers(&doc), [1, 2]);
        assert_eq!(doc.number_of(ids[2]), Some(2));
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

    #[test]
    fn placement_maps_source_pixels_onto_the_render() {
        use anchan_core::PixelRect;
        use anchan_doc::{CropTarget, FrameField, Op};
        let mut px = Vec::new();
        for y in 0..10u32 {
            for x in 0..20u32 {
                px.extend_from_slice(&[(x * 12) as u8, (y * 25) as u8, 99, 255]);
            }
        }
        let mut doc = Document::new(RgbaImage::new(20, 10, px).unwrap()).unwrap();
        let padding = serde_json::from_str("25").unwrap();
        doc.apply(Op::Batch(vec![
            Op::SetFrame(FrameField::Padding(padding)),
            Op::Crop {
                target: CropTarget::Shot,
                rect: Some(PixelRect {
                    x: 2,
                    y: 1,
                    width: 12,
                    height: 8,
                }),
            },
            Op::Rotate { quarter_turns: 1 },
        ]))
        .unwrap();
        for scale in [1.0, 2.0] {
            let out = render(&mut Renderer::new(), &doc, scale).unwrap();
            let place = placement(&doc, scale).unwrap();
            assert_eq!(place.size, (out.width(), out.height()));
            for (x, y) in [(2u32, 1u32), (13, 8), (7, 4), (3, 7)] {
                let (ox, oy) = place.to_output(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let got = out.pixel(ox.floor() as u32, oy.floor() as u32).unwrap();
                // Scaled renders filter, so a neighbour (12 apart in red, 25 in green) may
                // bleed in a little; a wrong mapping is off by a whole pixel step or more.
                let [r, g, b, _] = got.to_rgba8();
                let (wr, wg) = ((x * 12) as u8, (y * 25) as u8);
                let near = r.abs_diff(wr) <= 6 && g.abs_diff(wg) <= 12 && b == 99;
                assert!(
                    near,
                    "source ({x}, {y}) at {scale}x lands on ({ox}, {oy}): {got:?}"
                );
            }
        }
    }
}
