//! Shared fixtures: proptest strategies for every document part, and small helpers.
#![cfg(test)]

use anchan_core::geometry::PixelRect;
use anchan_core::{AnnotationId, Color, Point, Rect, RgbaImage};
use anchan_doc::frame::{Angle, Offset, StopOffset};
use anchan_doc::style::{
    ArrowHeads, ArrowPath, ArrowStyle, Dash, FontFamily, FontSize, HideMode, HideShape, HideStyle,
    LineStyle, NumberStyle, Opacity, Percent, Px, ShapeStyle, StrokeStyle, StrokeWidth, TextAlign,
    TextBackground, TextStyle,
};
use anchan_doc::{
    Annotation, Aspect, Background, Border, CropTarget, Document, EmbeddedImage, FrameField,
    FrameSettings, Gradient, GradientKind, Op, Points, Shadow, Shape, Stop, Stops, Text,
};
use proptest::prelude::*;
use proptest::sample::select;

/// Id `v`, which must be a valid annotation id.
pub fn id(v: u64) -> AnnotationId {
    AnnotationId::new(v).unwrap()
}

/// A default number badge with id `v`, centered on `(x, y)`.
pub fn badge(v: u64, x: f64, y: f64) -> Annotation {
    Annotation {
        id: id(v),
        shape: Shape::Number {
            center: Point::new(x, y).unwrap(),
            style: NumberStyle::default(),
        },
    }
}

/// Coordinates mostly near the image, sometimes far out.
pub fn coord() -> impl Strategy<Value = f64> {
    prop_oneof![4 => -50.0f64..200.0, 1 => -1e8f64..1e8]
}

pub fn point() -> impl Strategy<Value = Point> {
    (coord(), coord()).prop_map(|(x, y)| Point::new(x, y).unwrap())
}

pub fn rect() -> impl Strategy<Value = Rect> {
    (coord(), coord(), 0.0f64..500.0, 0.0f64..500.0)
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h).unwrap())
}

pub fn color() -> impl Strategy<Value = Color> {
    prop_oneof![
        any::<[u8; 4]>().prop_map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a)),
        (0.0f64..=1.0, 0.0f64..=1.0, 0.0f64..=1.0, 0.0f64..=1.0)
            .prop_map(|(r, g, b, a)| Color::new(r, g, b, a).unwrap()),
    ]
}

pub fn width() -> impl Strategy<Value = StrokeWidth> {
    (StrokeWidth::MIN..=StrokeWidth::MAX).prop_map(|v| StrokeWidth::new(v).unwrap())
}

pub fn px() -> impl Strategy<Value = Px> {
    (0.0f64..=200.0).prop_map(|v| Px::new(v).unwrap())
}

pub fn opacity() -> impl Strategy<Value = Opacity> {
    (0.0f64..=1.0).prop_map(|v| Opacity::new(v).unwrap())
}

pub fn percent() -> impl Strategy<Value = Percent> {
    (0.0f64..=100.0).prop_map(|v| Percent::new(v).unwrap())
}

pub fn dash() -> impl Strategy<Value = Dash> {
    select(vec![Dash::Solid, Dash::Dashed, Dash::Dotted])
}

pub fn line_style() -> impl Strategy<Value = LineStyle> {
    (color(), width(), dash(), any::<bool>(), any::<bool>()).prop_map(
        |(color, width, dash, outline, shadow)| LineStyle {
            color,
            width,
            dash,
            outline,
            shadow,
        },
    )
}

pub fn shape_style() -> impl Strategy<Value = ShapeStyle> {
    (color(), width(), dash(), prop::option::of(color()), px()).prop_map(
        |(color, width, dash, fill, radius)| ShapeStyle {
            color,
            width,
            dash,
            fill,
            radius,
        },
    )
}

pub fn text_style() -> impl Strategy<Value = TextStyle> {
    let enums = (
        select(vec![TextAlign::Left, TextAlign::Center, TextAlign::Right]),
        select(vec![
            TextBackground::None,
            TextBackground::Pill,
            TextBackground::Box,
            TextBackground::Outline,
        ]),
    );
    (
        "[A-Za-z ]{0,12}",
        1.0f64..=300.0,
        any::<(bool, bool)>(),
        enums,
        (color(), color(), opacity(), px()),
    )
        .prop_map(
            |(font, size, (bold, italic), (align, background), (c, bg, op, radius))| TextStyle {
                font: FontFamily::new(font).unwrap(),
                size: FontSize::new(size).unwrap(),
                bold,
                italic,
                align,
                color: c,
                background,
                background_color: bg,
                background_opacity: op,
                radius,
            },
        )
}

pub fn hide_style() -> impl Strategy<Value = HideStyle> {
    (
        select(vec![HideMode::Blur, HideMode::Pixelate, HideMode::Redact]),
        percent(),
        select(vec![
            HideShape::Rect,
            HideShape::Rounded,
            HideShape::Ellipse,
        ]),
        color(),
    )
        .prop_map(|(mode, strength, shape, color)| HideStyle {
            mode,
            strength,
            shape,
            color,
        })
}

pub fn points() -> impl Strategy<Value = Points> {
    prop::collection::vec(point(), 1..6).prop_map(|p| Points::new(p).unwrap())
}

pub fn shape() -> impl Strategy<Value = Shape> {
    let stroke = || (color(), width()).prop_map(|(color, width)| StrokeStyle { color, width });
    prop_oneof![
        (points(), stroke()).prop_map(|(points, style)| Shape::Pen { points, style }),
        (points(), stroke()).prop_map(|(points, style)| Shape::Highlighter { points, style }),
        (point(), point(), line_style()).prop_map(|(start, end, style)| Shape::Line {
            start,
            end,
            style
        }),
        (
            point(),
            point(),
            prop::option::of(point()),
            line_style(),
            select(vec![ArrowHeads::None, ArrowHeads::End, ArrowHeads::Both]),
            select(vec![
                ArrowPath::Straight,
                ArrowPath::Curved,
                ArrowPath::Elbow
            ]),
        )
            .prop_map(|(start, end, control, line, heads, path)| Shape::Arrow {
                start,
                end,
                control,
                style: ArrowStyle { line, heads, path },
            }),
        (rect(), shape_style()).prop_map(|(rect, style)| Shape::Rect { rect, style }),
        (rect(), shape_style()).prop_map(|(rect, style)| Shape::Oval { rect, style }),
        (
            point(),
            "[a-zA-Z0-9 \\n\\t\u{e9}\u{1F600}]{0,40}",
            text_style()
        )
            .prop_filter_map("control chars", |(origin, t, style)| {
                Text::new(t).ok().map(|text| Shape::Text {
                    origin,
                    text,
                    style,
                })
            }),
        (point(), color(), color(), 1.0f64..100.0).prop_map(|(center, c, t, s)| Shape::Number {
            center,
            style: NumberStyle {
                color: c,
                text_color: t,
                size: FontSize::new(s).unwrap(),
            },
        }),
        (rect(), hide_style()).prop_map(|(rect, style)| Shape::Hide { rect, style }),
    ]
}

pub fn image() -> impl Strategy<Value = RgbaImage> {
    (1u32..6, 1u32..6).prop_flat_map(|(w, h)| {
        prop::collection::vec(any::<u8>(), (w * h * 4) as usize)
            .prop_map(move |px| RgbaImage::new(w, h, px).unwrap())
    })
}

pub fn gradient() -> impl Strategy<Value = Gradient> {
    (
        select(vec![
            GradientKind::Linear,
            GradientKind::Radial,
            GradientKind::Conic,
        ]),
        0.0f64..=360.0,
        prop::collection::vec((0.0f64..=1.0, color()), 2..=5),
    )
        .prop_map(|(kind, angle, mut stops)| {
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let stops = stops
                .into_iter()
                .map(|(o, color)| Stop {
                    offset: StopOffset::new(o).unwrap(),
                    color,
                })
                .collect();
            Gradient {
                kind,
                angle: Angle::new(angle).unwrap(),
                stops: Stops::new(stops).unwrap(),
            }
        })
}

pub fn background() -> impl Strategy<Value = Background> {
    prop_oneof![
        Just(Background::None),
        color().prop_map(|color| Background::Solid { color }),
        gradient().prop_map(|gradient| Background::Gradient { gradient }),
        image().prop_map(|i| Background::Image {
            image: EmbeddedImage::from_image(i).unwrap()
        }),
    ]
}

pub fn shadow() -> impl Strategy<Value = Shadow> {
    (px(), -100.0f64..100.0, opacity()).prop_map(|(size, o, opacity)| Shadow {
        size,
        offset: Offset::new(o).unwrap(),
        opacity,
    })
}

pub fn border() -> impl Strategy<Value = Border> {
    (px(), color()).prop_map(|(width, color)| Border { width, color })
}

pub fn aspect() -> impl Strategy<Value = Aspect> {
    prop_oneof![
        Just(Aspect::Auto),
        (1u32..=1000, 1u32..=1000).prop_map(|(w, h)| Aspect::ratio(w, h).unwrap()),
    ]
}

pub fn frame_field() -> impl Strategy<Value = FrameField> {
    prop_oneof![
        background().prop_map(FrameField::Background),
        percent().prop_map(FrameField::Padding),
        px().prop_map(FrameField::Radius),
        shadow().prop_map(FrameField::Shadow),
        border().prop_map(FrameField::Border),
        aspect().prop_map(FrameField::Aspect),
        any::<bool>().prop_map(FrameField::Balance),
    ]
}

pub fn frame() -> impl Strategy<Value = FrameSettings> {
    (
        background(),
        percent(),
        px(),
        shadow(),
        border(),
        aspect(),
        any::<bool>(),
    )
        .prop_map(
            |(background, padding, radius, shadow, border, aspect, balance)| FrameSettings {
                background,
                padding,
                radius,
                shadow,
                border,
                aspect,
                balance,
            },
        )
}

pub fn crop_rect() -> impl Strategy<Value = Option<PixelRect>> {
    prop::option::of(
        (-2i32..8, -2i32..8, 0u32..8, 0u32..8).prop_map(|(x, y, width, height)| PixelRect {
            x,
            y,
            width,
            height,
        }),
    )
}

pub fn target() -> impl Strategy<Value = CropTarget> {
    select(vec![CropTarget::Shot, CropTarget::Image])
}

/// A valid document with up to 8 annotations, ids unique but with gaps.
pub fn document() -> impl Strategy<Value = Document> {
    (
        image(),
        frame(),
        prop::collection::vec((1u64..5, shape()), 0..8),
        any::<i32>(),
        prop::collection::vec((target(), crop_rect()), 0..3),
    )
        .prop_map(|(img, frame, shapes, turns, crops)| {
            let mut doc = Document::new(img).unwrap();
            let fields = [
                FrameField::Background(frame.background),
                FrameField::Padding(frame.padding),
                FrameField::Radius(frame.radius),
                FrameField::Shadow(frame.shadow),
                FrameField::Border(frame.border),
                FrameField::Aspect(frame.aspect),
                FrameField::Balance(frame.balance),
            ];
            doc.apply(Op::Batch(fields.into_iter().map(Op::SetFrame).collect()))
                .unwrap();
            let mut next = 0;
            for (index, (gap, shape)) in shapes.into_iter().enumerate() {
                next += gap;
                let annotation = Annotation {
                    id: id(next),
                    shape,
                };
                doc.apply(Op::Add { index, annotation }).unwrap();
            }
            doc.apply(Op::Rotate {
                quarter_turns: turns,
            })
            .unwrap();
            for (target, rect) in crops {
                // Invalid crops are refused; that is fine here.
                let _ = doc.apply(Op::Crop { target, rect });
            }
            doc
        })
}
