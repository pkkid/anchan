//! Ops and their inverses: any sequence undone in reverse restores the document exactly, and
//! refused ops leave it untouched. Also holds the document strategies `file.rs` shares.
#![cfg(test)]

use proptest::prelude::*;
use shade_core::geometry::PixelRect;
use shade_core::testing::proptest_cases;
use shade_core::{AnnotationId, Color, ErrorCode, Point, Rect, RgbaImage};
use shade_doc::frame::{Angle, Offset, StopOffset};
use shade_doc::style::{
    ArrowHeads, ArrowPath, ArrowStyle, Dash, FontFamily, FontSize, HideMode, HideShape, HideStyle,
    LineStyle, NumberStyle, Opacity, Percent, Px, ShapeStyle, StrokeStyle, StrokeWidth, TextAlign,
    TextBackground, TextStyle,
};
use shade_doc::{
    Annotation, Aspect, Background, Border, CropTarget, Document, EmbeddedImage, FrameField,
    FrameSettings, Gradient, GradientKind, Op, Points, ReorderTo, Shadow, Shape, Stop, Stops, Text,
};

// ---- Strategies (shared with file.rs) ----

/// Coordinates mostly near the image, sometimes far out.
fn coord() -> impl Strategy<Value = f64> {
    prop_oneof![4 => -50.0f64..200.0, 1 => -1e8f64..1e8]
}

fn point() -> impl Strategy<Value = Point> {
    (coord(), coord()).prop_map(|(x, y)| Point::new(x, y).unwrap())
}

fn rect() -> impl Strategy<Value = Rect> {
    (coord(), coord(), 0.0f64..500.0, 0.0f64..500.0)
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h).unwrap())
}

fn color() -> impl Strategy<Value = Color> {
    prop_oneof![
        any::<[u8; 4]>().prop_map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a)),
        (0.0f64..=1.0, 0.0f64..=1.0, 0.0f64..=1.0, 0.0f64..=1.0)
            .prop_map(|(r, g, b, a)| Color::new(r, g, b, a).unwrap()),
    ]
}

fn width() -> impl Strategy<Value = StrokeWidth> {
    (StrokeWidth::MIN..=StrokeWidth::MAX).prop_map(|v| StrokeWidth::new(v).unwrap())
}

fn px() -> impl Strategy<Value = Px> {
    (0.0f64..=200.0).prop_map(|v| Px::new(v).unwrap())
}

fn opacity() -> impl Strategy<Value = Opacity> {
    (0.0f64..=1.0).prop_map(|v| Opacity::new(v).unwrap())
}

fn percent() -> impl Strategy<Value = Percent> {
    (0.0f64..=100.0).prop_map(|v| Percent::new(v).unwrap())
}

fn dash() -> impl Strategy<Value = Dash> {
    prop_oneof![Just(Dash::Solid), Just(Dash::Dashed), Just(Dash::Dotted)]
}

fn line_style() -> impl Strategy<Value = LineStyle> {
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

fn shape_style() -> impl Strategy<Value = ShapeStyle> {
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

fn text_style() -> impl Strategy<Value = TextStyle> {
    let enums = (
        prop_oneof![
            Just(TextAlign::Left),
            Just(TextAlign::Center),
            Just(TextAlign::Right)
        ],
        prop_oneof![
            Just(TextBackground::None),
            Just(TextBackground::Pill),
            Just(TextBackground::Box),
            Just(TextBackground::Outline),
        ],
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

fn hide_style() -> impl Strategy<Value = HideStyle> {
    (
        prop_oneof![
            Just(HideMode::Blur),
            Just(HideMode::Pixelate),
            Just(HideMode::Redact)
        ],
        percent(),
        prop_oneof![
            Just(HideShape::Rect),
            Just(HideShape::Rounded),
            Just(HideShape::Ellipse)
        ],
        color(),
    )
        .prop_map(|(mode, strength, shape, color)| HideStyle {
            mode,
            strength,
            shape,
            color,
        })
}

fn points() -> impl Strategy<Value = Points> {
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
            prop_oneof![
                Just(ArrowHeads::None),
                Just(ArrowHeads::End),
                Just(ArrowHeads::Both)
            ],
            prop_oneof![
                Just(ArrowPath::Straight),
                Just(ArrowPath::Curved),
                Just(ArrowPath::Elbow)
            ],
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

fn image() -> impl Strategy<Value = RgbaImage> {
    (1u32..6, 1u32..6).prop_flat_map(|(w, h)| {
        prop::collection::vec(any::<u8>(), (w * h * 4) as usize)
            .prop_map(move |px| RgbaImage::new(w, h, px).unwrap())
    })
}

fn gradient() -> impl Strategy<Value = Gradient> {
    (
        prop_oneof![
            Just(GradientKind::Linear),
            Just(GradientKind::Radial),
            Just(GradientKind::Conic)
        ],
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

fn background() -> impl Strategy<Value = Background> {
    prop_oneof![
        Just(Background::None),
        color().prop_map(|color| Background::Solid { color }),
        gradient().prop_map(|gradient| Background::Gradient { gradient }),
        image().prop_map(|i| Background::Image {
            image: EmbeddedImage::from_image(i).unwrap()
        }),
    ]
}

fn shadow() -> impl Strategy<Value = Shadow> {
    (px(), -100.0f64..100.0, opacity()).prop_map(|(size, o, opacity)| Shadow {
        size,
        offset: Offset::new(o).unwrap(),
        opacity,
    })
}

fn border() -> impl Strategy<Value = Border> {
    (px(), color()).prop_map(|(width, color)| Border { width, color })
}

fn aspect() -> impl Strategy<Value = Aspect> {
    prop_oneof![
        Just(Aspect::Auto),
        (1u32..=1000, 1u32..=1000).prop_map(|(w, h)| Aspect::ratio(w, h).unwrap()),
    ]
}

fn frame_field() -> impl Strategy<Value = FrameField> {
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

fn frame() -> impl Strategy<Value = FrameSettings> {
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

fn crop_rect() -> impl Strategy<Value = Option<PixelRect>> {
    prop::option::of(
        (-2i32..8, -2i32..8, 0u32..8, 0u32..8).prop_map(|(x, y, width, height)| PixelRect {
            x,
            y,
            width,
            height,
        }),
    )
}

fn target() -> impl Strategy<Value = CropTarget> {
    prop_oneof![Just(CropTarget::Shot), Just(CropTarget::Image)]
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
            doc.apply(Op::Batch(
                [
                    FrameField::Background(frame.background),
                    FrameField::Padding(frame.padding),
                ]
                .into_iter()
                .chain([
                    FrameField::Radius(frame.radius),
                    FrameField::Shadow(frame.shadow),
                    FrameField::Border(frame.border),
                    FrameField::Aspect(frame.aspect),
                    FrameField::Balance(frame.balance),
                ])
                .map(Op::SetFrame)
                .collect(),
            ))
            .unwrap();
            let mut id = 0;
            for (i, (gap, shape)) in shapes.into_iter().enumerate() {
                id += gap;
                let annotation = Annotation {
                    id: AnnotationId::new(id).unwrap(),
                    shape,
                };
                doc.apply(Op::Add {
                    index: i,
                    annotation,
                })
                .unwrap();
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

// ---- Op seeds: turned into ops against the document they are applied to ----

/// An index into the current annotations; past the end it names a missing id.
type Pick = usize;

#[derive(Debug, Clone)]
enum Seed {
    Add(Pick, Shape, bool),
    Replace(Pick, Shape),
    Nudge(Pick, f64, f64),
    Move(Vec<Pick>, f64, f64),
    Delete(Vec<Pick>),
    Reorder(Vec<Pick>, ReorderTo),
    Shuffle(Vec<Pick>),
    Clear,
    Frame(FrameField),
    Crop(CropTarget, Option<PixelRect>),
    Rotate(i32),
    Batch(Vec<Seed>),
}

fn offset() -> impl Strategy<Value = f64> {
    prop_oneof![8 => -100.0f64..100.0, 1 => Just(2e9), 1 => Just(f64::NAN), 1 => Just(-0.0)]
}

fn picks() -> impl Strategy<Value = Vec<Pick>> {
    prop::collection::vec(0usize..10, 0..4)
}

fn reorder_to() -> impl Strategy<Value = ReorderTo> {
    prop_oneof![
        Just(ReorderTo::Front),
        Just(ReorderTo::Back),
        Just(ReorderTo::Forward),
        Just(ReorderTo::Backward),
        (0usize..12).prop_map(ReorderTo::Index),
    ]
}

fn leaf_seed() -> impl Strategy<Value = Seed> {
    prop_oneof![
        3 => (0usize..10, shape(), any::<bool>()).prop_map(|(p, s, dup)| Seed::Add(p, s, dup)),
        2 => (0usize..10, shape()).prop_map(|(p, s)| Seed::Replace(p, s)),
        2 => (0usize..10, offset(), offset()).prop_map(|(p, x, y)| Seed::Nudge(p, x, y)),
        2 => (picks(), offset(), offset()).prop_map(|(p, x, y)| Seed::Move(p, x, y)),
        2 => picks().prop_map(Seed::Delete),
        2 => (picks(), reorder_to()).prop_map(|(p, t)| Seed::Reorder(p, t)),
        1 => prop::collection::vec(0usize..10, 0..10).prop_map(Seed::Shuffle),
        1 => Just(Seed::Clear),
        2 => frame_field().prop_map(Seed::Frame),
        2 => (target(), crop_rect()).prop_map(|(t, r)| Seed::Crop(t, r)),
        1 => any::<i32>().prop_map(Seed::Rotate),
    ]
}

fn seed() -> impl Strategy<Value = Seed> {
    leaf_seed().prop_recursive(2, 12, 4, |inner| {
        prop::collection::vec(inner, 0..4).prop_map(Seed::Batch)
    })
}

fn id_at(doc: &Document, pick: Pick) -> AnnotationId {
    doc.annotations()
        .get(pick)
        .map_or(AnnotationId::new(shade_core::ids::MAX_ID).unwrap(), |a| {
            a.id
        })
}

fn resolve(seed: &Seed, doc: &Document) -> Op {
    let ids = |p: &[Pick]| p.iter().map(|&i| id_at(doc, i)).collect::<Vec<_>>();
    match seed {
        Seed::Add(index, shape, dup) => {
            let id = if *dup {
                Some(id_at(doc, 0))
            } else {
                doc.next_annotation_id()
            };
            Op::Add {
                index: *index,
                annotation: Annotation {
                    id: id.unwrap_or(AnnotationId::FIRST),
                    shape: shape.clone(),
                },
            }
        }
        Seed::Replace(p, shape) => Op::Update {
            annotation: Annotation {
                id: id_at(doc, *p),
                shape: shape.clone(),
            },
        },
        Seed::Nudge(p, dx, dy) => {
            let id = id_at(doc, *p);
            let shape = doc
                .annotation(id)
                .and_then(|a| a.shape.translated(*dx, *dy).ok())
                .unwrap_or(Shape::Number {
                    center: Point::ZERO,
                    style: NumberStyle::default(),
                });
            Op::Update {
                annotation: Annotation { id, shape },
            }
        }
        Seed::Move(p, dx, dy) => Op::Move {
            ids: ids(p),
            dx: *dx,
            dy: *dy,
        },
        Seed::Delete(p) => Op::Delete { ids: ids(p) },
        Seed::Reorder(p, to) => Op::Reorder {
            ids: ids(p),
            to: *to,
        },
        Seed::Shuffle(p) => {
            // A rotation of the current order, or a hostile list when the picks say so.
            let mut order: Vec<_> = doc.annotations().iter().map(|a| a.id).collect();
            if let Some(&k) = p.first()
                && !order.is_empty()
            {
                let k = k % order.len();
                order.rotate_left(k);
            }
            if p.len() > 6 {
                order = ids(p);
            }
            Op::Arrange { order }
        }
        Seed::Clear => Op::Clear,
        Seed::Frame(f) => Op::SetFrame(f.clone()),
        Seed::Crop(target, rect) => Op::Crop {
            target: *target,
            rect: *rect,
        },
        Seed::Rotate(q) => Op::Rotate { quarter_turns: *q },
        Seed::Batch(seeds) => {
            // Resolve against a scratch copy so later seeds see earlier ones' effects.
            let mut scratch = doc.clone();
            let ops = seeds
                .iter()
                .map(|s| {
                    let op = resolve(s, &scratch);
                    let _ = scratch.apply(op.clone());
                    op
                })
                .collect();
            Op::Batch(ops)
        }
    }
}

fn bytes(doc: &Document) -> Vec<u8> {
    doc.to_shade().unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn ops_undone_in_reverse_restore_the_document(
        start in document(),
        seeds in prop::collection::vec(seed(), 4..40),
    ) {
        let mut doc = start.clone();
        let mut undo = Vec::new();
        for seed in &seeds {
            let op = resolve(seed, &doc);
            let before = doc.clone();
            match doc.apply(op) {
                Ok(inverse) => {
                    undo.push(inverse);
                }
                Err(e) => {
                    prop_assert!(matches!(e.code, ErrorCode::BadParams | ErrorCode::NotFound), "{e}");
                    prop_assert_eq!(&doc, &before, "a refused op changed the document");
                }
            }
        }
        let end = doc.clone();
        let mut redo = Vec::new();
        while let Some(inverse) = undo.pop() {
            let again = doc.apply(inverse);
            prop_assert!(again.is_ok(), "an inverse was refused: {:?}", again);
            if let Ok(op) = again {
                redo.push(op);
            }
        }
        prop_assert_eq!(&doc, &start);
        prop_assert_eq!(bytes(&doc), bytes(&start));
        // The inverses of the inverses redo everything.
        while let Some(op) = redo.pop() {
            prop_assert!(doc.apply(op).is_ok());
        }
        prop_assert_eq!(&doc, &end);
        prop_assert_eq!(bytes(&doc), bytes(&end));
    }
}

// ---- Examples ----

fn sample() -> Document {
    let mut doc = Document::new(RgbaImage::filled(10, 10, Color::WHITE).unwrap()).unwrap();
    for i in 1..=4 {
        let annotation = Annotation {
            id: AnnotationId::new(i).unwrap(),
            shape: Shape::Number {
                center: Point::new(i as f64, 0.0).unwrap(),
                style: NumberStyle::default(),
            },
        };
        doc.apply(Op::Add {
            index: doc.annotations().len(),
            annotation,
        })
        .unwrap();
    }
    doc
}

fn id(v: u64) -> AnnotationId {
    AnnotationId::new(v).unwrap()
}

fn order(doc: &Document) -> Vec<u64> {
    doc.annotations().iter().map(|a| a.id.get()).collect()
}

#[test]
fn reorder_moves_a_selection_and_keeps_its_order() {
    let cases = [
        (vec![1, 3], ReorderTo::Front, vec![2, 4, 1, 3]),
        (vec![2, 4], ReorderTo::Back, vec![2, 4, 1, 3]),
        (vec![1, 2], ReorderTo::Forward, vec![3, 1, 2, 4]),
        (vec![4], ReorderTo::Forward, vec![1, 2, 3, 4]),
        (vec![3, 4], ReorderTo::Backward, vec![1, 3, 4, 2]),
        (vec![2], ReorderTo::Index(2), vec![1, 3, 2, 4]),
        (vec![2], ReorderTo::Index(99), vec![1, 3, 4, 2]),
    ];
    for (ids, to, want) in cases {
        let mut doc = sample();
        let undo = doc
            .apply(Op::Reorder {
                ids: ids.iter().map(|&v| id(v)).collect(),
                to,
            })
            .unwrap();
        assert_eq!(order(&doc), want, "{ids:?} {to:?}");
        doc.apply(undo).unwrap();
        assert_eq!(doc, sample());
    }
}

#[test]
fn every_kind_of_op_undoes_exactly() {
    let start = sample();
    let ops = [
        Op::Delete {
            ids: vec![id(4), id(1), id(3)],
        },
        Op::Clear,
        Op::Move {
            ids: vec![id(2), id(3)],
            dx: 0.1,
            dy: -0.7,
        },
        Op::Arrange {
            order: vec![id(4), id(2), id(3), id(1)],
        },
        Op::Rotate { quarter_turns: 3 },
        Op::Crop {
            target: CropTarget::Shot,
            rect: Some(PixelRect {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            }),
        },
        Op::SetFrame(FrameField::Aspect(Aspect::ratio(16, 9).unwrap())),
        Op::Batch(vec![
            Op::Rotate { quarter_turns: 1 },
            Op::Delete { ids: vec![id(2)] },
        ]),
    ];
    for op in ops {
        let mut doc = start.clone();
        let undo = doc.apply(op.clone()).unwrap();
        assert_ne!(doc, start, "{op:?} changed nothing");
        let redo = doc.apply(undo).unwrap();
        assert_eq!(doc, start, "{op:?}");
        doc.apply(redo).unwrap();
        let mut again = start.clone();
        again.apply(op.clone()).unwrap();
        assert_eq!(doc, again, "{op:?} redo");
    }
}

#[test]
fn numbers_renumber_when_one_is_deleted() {
    let mut doc = sample();
    assert_eq!(doc.number_of(id(3)), Some(3));
    let undo = doc.apply(Op::Delete { ids: vec![id(2)] }).unwrap();
    assert_eq!(doc.number_of(id(3)), Some(2));
    assert_eq!(doc.number_of(id(2)), None);
    doc.apply(undo).unwrap();
    assert_eq!(doc.number_of(id(3)), Some(3));
}

#[test]
fn hostile_ops_are_refused_and_change_nothing() {
    let start = sample();
    let pen = |id| Annotation {
        id: AnnotationId::new(id).unwrap(),
        shape: Shape::Pen {
            points: Points::new(vec![Point::ZERO]).unwrap(),
            style: StrokeStyle::pen(),
        },
    };
    let bad = [
        (
            Op::Add {
                index: 9,
                annotation: pen(9),
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Add {
                index: 0,
                annotation: pen(1),
            },
            ErrorCode::BadParams,
        ),
        (Op::Update { annotation: pen(1) }, ErrorCode::BadParams),
        (
            Op::Update {
                annotation: pen(77),
            },
            ErrorCode::NotFound,
        ),
        (
            Op::Move {
                ids: vec![id(1)],
                dx: f64::NAN,
                dy: 0.0,
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Move {
                ids: vec![id(1)],
                dx: f64::INFINITY,
                dy: 0.0,
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Move {
                ids: vec![id(1)],
                dx: 0.0,
                dy: 2e9,
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Move {
                ids: vec![],
                dx: 1.0,
                dy: 0.0,
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Delete {
                ids: vec![id(1), id(1)],
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Delete {
                ids: vec![id(1), id(50)],
            },
            ErrorCode::NotFound,
        ),
        (
            Op::Arrange {
                order: vec![id(1), id(2), id(3)],
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Arrange {
                order: vec![id(1), id(1), id(2), id(3)],
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Crop {
                target: CropTarget::Shot,
                rect: Some(PixelRect {
                    x: 5,
                    y: 5,
                    width: 6,
                    height: 1,
                }),
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Batch(vec![Op::Clear, Op::Delete { ids: vec![id(1)] }]),
            ErrorCode::NotFound,
        ),
    ];
    for (op, code) in bad {
        let mut doc = start.clone();
        let err = doc.apply(op.clone()).unwrap_err();
        assert_eq!(err.code, code, "{op:?}: {err}");
        assert_eq!(doc, start, "{op:?}");
    }
}

#[test]
fn batches_nest_only_so_deep() {
    let mut op = Op::Clear;
    for _ in 0..shade_doc::ops::MAX_BATCH_DEPTH {
        op = Op::Batch(vec![op]);
    }
    // At the limit the op applies, and its inverse and the redo are flat, so both apply too.
    let mut doc = sample();
    let undo = doc.apply(op.clone()).unwrap();
    assert!(matches!(&undo, Op::Batch(ops) if ops.iter().all(|o| matches!(o, Op::Add { .. }))));
    let redo = doc.apply(undo).unwrap();
    assert_eq!(doc, sample());
    doc.apply(redo).unwrap();
    assert!(doc.annotations().is_empty());
    let mut doc = sample();
    assert!(doc.apply(Op::Batch(vec![op])).is_err());
    assert_eq!(doc, sample());
}

#[test]
fn the_annotation_cap_holds() {
    let mut doc = Document::new(RgbaImage::filled(1, 1, Color::WHITE).unwrap()).unwrap();
    let max = shade_doc::document::MAX_ANNOTATIONS;
    let adds = (0..max)
        .map(|i| Op::Add {
            index: i,
            annotation: Annotation {
                id: AnnotationId::new(i as u64 + 1).unwrap(),
                shape: Shape::Number {
                    center: Point::ZERO,
                    style: NumberStyle::default(),
                },
            },
        })
        .collect();
    doc.apply(Op::Batch(adds)).unwrap();
    let next = doc.next_annotation_id().unwrap();
    let more = Op::Add {
        index: 0,
        annotation: Annotation {
            id: next,
            shape: Shape::Number {
                center: Point::ZERO,
                style: NumberStyle::default(),
            },
        },
    };
    assert_eq!(doc.apply(more).unwrap_err().code, ErrorCode::BadParams);
}

#[test]
fn rotate_and_frame_ops_invert() {
    let mut doc = sample();
    let undo = doc.apply(Op::Rotate { quarter_turns: -1 }).unwrap();
    assert_eq!(doc.rotation().degrees(), 270);
    assert_eq!(undo, Op::Rotate { quarter_turns: 1 });
    doc.apply(undo).unwrap();
    let undo = doc.apply(Op::SetFrame(FrameField::Balance(true))).unwrap();
    assert!(doc.frame().balance);
    assert_eq!(undo, Op::SetFrame(FrameField::Balance(false)));
}
