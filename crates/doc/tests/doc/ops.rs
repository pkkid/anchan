//! Ops and their inverses: any sequence undone in reverse restores the document exactly, and
//! refused ops leave it untouched.
#![cfg(test)]

use anchan_core::geometry::PixelRect;
use anchan_core::testing::proptest_cases;
use anchan_core::{AnnotationId, Color, ErrorCode, Point, RgbaImage};
use anchan_doc::style::{NumberStyle, StrokeStyle};
use anchan_doc::{
    Annotation, Aspect, CropTarget, Document, FrameField, Op, Points, ReorderTo, Shape,
};
use proptest::prelude::*;

use crate::support::{badge, crop_rect, document, frame_field, id, shape, target};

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
        .map_or(AnnotationId::new(anchan_core::ids::MAX_ID).unwrap(), |a| {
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
    doc.to_anchan().unwrap()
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

/// A 10 x 10 white document with number badges 1 to 4, bottom to top.
fn sample() -> Document {
    let mut doc = Document::new(RgbaImage::filled(10, 10, Color::WHITE).unwrap()).unwrap();
    let adds = (1..=4)
        .map(|i| Op::Add {
            index: (i - 1) as usize,
            annotation: badge(i, i as f64, 0.0),
        })
        .collect();
    doc.apply(Op::Batch(adds)).unwrap();
    doc
}

fn ids(v: &[u64]) -> Vec<AnnotationId> {
    v.iter().map(|&v| id(v)).collect()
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
    for (picked, to, want) in cases {
        let mut doc = sample();
        let undo = doc
            .apply(Op::Reorder {
                ids: ids(&picked),
                to,
            })
            .unwrap();
        assert_eq!(order(&doc), want, "{picked:?} {to:?}");
        doc.apply(undo).unwrap();
        assert_eq!(doc, sample());
    }
}

#[test]
fn every_kind_of_op_undoes_exactly() {
    let start = sample();
    let ops = [
        Op::Delete {
            ids: ids(&[4, 1, 3]),
        },
        Op::Clear,
        Op::Move {
            ids: ids(&[2, 3]),
            dx: 0.1,
            dy: -0.7,
        },
        Op::Arrange {
            order: ids(&[4, 2, 3, 1]),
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
    let pen = |v| Annotation {
        id: id(v),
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
        (Op::Delete { ids: ids(&[1, 1]) }, ErrorCode::BadParams),
        (Op::Delete { ids: ids(&[1, 50]) }, ErrorCode::NotFound),
        (
            Op::Arrange {
                order: ids(&[1, 2, 3]),
            },
            ErrorCode::BadParams,
        ),
        (
            Op::Arrange {
                order: ids(&[1, 1, 2, 3]),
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
    for _ in 0..anchan_doc::ops::MAX_BATCH_DEPTH {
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
    let max = anchan_doc::document::MAX_ANNOTATIONS;
    let adds = (0..max)
        .map(|i| Op::Add {
            index: i,
            annotation: badge(i as u64 + 1, 0.0, 0.0),
        })
        .collect();
    doc.apply(Op::Batch(adds)).unwrap();
    let next = doc.next_annotation_id().unwrap().get();
    let more = Op::Add {
        index: 0,
        annotation: badge(next, 0.0, 0.0),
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
