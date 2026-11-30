//! Hit testing and handles: a synthetic document with one annotation of every kind, probed on
//! each kind's stroke, fill and handles, plus hostile points that must never panic.
#![cfg(test)]

use std::sync::LazyLock;

use proptest::prelude::*;
use shade_canvas::display::DisplayItem;
use shade_canvas::handles::{HandleId, handle_at, handles_of};
use shade_canvas::hit::{Estimate, Part, arrow_path, bounds, hit_annotation, hit_test, in_area};
use shade_canvas::{Context, Controller, ToolId, View};
use shade_core::geometry::MAX_COORD;
use shade_core::testing::proptest_cases;
use shade_core::{AnnotationId, Color, Point, Rect, RgbaImage};
use shade_doc::style::{
    ArrowHeads, ArrowPath, ArrowStyle, HideShape, HideStyle, LineStyle, NumberStyle, Px,
    ShapeStyle, StrokeStyle, StrokeWidth, TextStyle,
};
use shade_doc::{Annotation, Document, Op, Points, Shape, Text};

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

fn id(n: u64) -> AnnotationId {
    AnnotationId::new(n).unwrap()
}

fn filled() -> ShapeStyle {
    ShapeStyle {
        fill: Some(Color::WHITE),
        ..ShapeStyle::default()
    }
}

/// One annotation of every kind, far enough apart that none overlap. Widths are 4 px except
/// the 20 px highlighter.
fn shapes() -> Vec<Shape> {
    vec![
        Shape::Pen {
            points: Points::new(vec![pt(10.0, 10.0), pt(50.0, 10.0), pt(50.0, 40.0)]).unwrap(),
            style: StrokeStyle::pen(),
        },
        Shape::Highlighter {
            points: Points::new(vec![pt(100.0, 20.0), pt(180.0, 20.0)]).unwrap(),
            style: StrokeStyle::highlighter(),
        },
        Shape::Line {
            start: pt(10.0, 100.0),
            end: pt(90.0, 100.0),
            style: LineStyle::default(),
        },
        Shape::Arrow {
            start: pt(110.0, 100.0),
            end: pt(190.0, 100.0),
            control: None,
            style: ArrowStyle::default(),
        },
        Shape::Rect {
            rect: rect(10.0, 150.0, 60.0, 40.0),
            style: ShapeStyle::default(),
        },
        Shape::Oval {
            rect: rect(110.0, 150.0, 60.0, 40.0),
            style: filled(),
        },
        Shape::Text {
            origin: pt(10.0, 220.0),
            text: Text::new("Hello\nworld").unwrap(),
            style: TextStyle::default(),
        },
        Shape::Number {
            center: pt(150.0, 240.0),
            style: NumberStyle::default(),
        },
        Shape::Hide {
            rect: rect(10.0, 300.0, 80.0, 40.0),
            style: HideStyle::default(),
        },
    ]
}

/// The empty 400x400 document every test starts from, made once: making one encodes its image.
static BLANK: LazyLock<Document> =
    LazyLock::new(|| Document::new(RgbaImage::filled(400, 400, Color::BLACK).unwrap()).unwrap());

fn doc_with(shapes: Vec<Shape>) -> Document {
    let mut doc = BLANK.clone();
    for (i, shape) in shapes.into_iter().enumerate() {
        let annotation = Annotation {
            id: id(i as u64 + 1),
            shape,
        };
        doc.apply(Op::Add {
            index: i,
            annotation,
        })
        .unwrap();
    }
    doc
}

fn doc() -> Document {
    doc_with(shapes())
}

fn hit(doc: &Document, x: f64, y: f64) -> Option<(u64, Part)> {
    hit_test(doc, pt(x, y), 0.0, &Estimate).map(|h| (h.id.get(), h.part))
}

#[test]
fn each_stroke_kind_is_hit_on_its_stroke_and_missed_beside_it() {
    let d = doc();
    // Pen: on the second segment, then 3 px out (width 4 reaches 2 px).
    assert_eq!(hit(&d, 50.0, 25.0), Some((1, Part::Stroke)));
    assert_eq!(hit(&d, 53.0, 25.0), None);
    // Highlighter: its 20 px width reaches 10 px.
    assert_eq!(hit(&d, 140.0, 29.0), Some((2, Part::Stroke)));
    assert_eq!(hit(&d, 140.0, 31.0), None);
    // Line, then past its end.
    assert_eq!(hit(&d, 50.0, 101.5), Some((3, Part::Stroke)));
    assert_eq!(hit(&d, 93.0, 100.0), None);
    // Straight arrow.
    assert_eq!(hit(&d, 150.0, 99.0), Some((4, Part::Stroke)));
    assert_eq!(hit(&d, 150.0, 104.0), None);
}

#[test]
fn rect_and_oval_have_a_stroke_and_a_fill() {
    let d = doc();
    // Unfilled rect: the edge is stroke, and the inside counts too (it reverses #122).
    assert_eq!(hit(&d, 10.0, 170.0), Some((5, Part::Stroke)));
    assert_eq!(hit(&d, 71.5, 170.0), Some((5, Part::Stroke)));
    assert_eq!(hit(&d, 40.0, 170.0), Some((5, Part::Fill)));
    // Filled oval: the outline is stroke, the middle fill, the box corner outside both.
    assert_eq!(hit(&d, 110.0, 170.0), Some((6, Part::Stroke)));
    assert_eq!(hit(&d, 140.0, 170.0), Some((6, Part::Fill)));
    assert_eq!(hit(&d, 112.0, 152.0), None);
}

#[test]
fn text_number_and_hide_are_hit_as_fill() {
    let d = doc();
    // Text: the estimated box is 5 chars x 0.6 em wide, 2 lines x 1.25 em tall at 24 px.
    assert_eq!(hit(&d, 20.0, 230.0), Some((7, Part::Fill)));
    assert_eq!(hit(&d, 90.0, 230.0), None);
    // Number: a 32 px badge, round, so its box corner misses.
    assert_eq!(hit(&d, 160.0, 240.0), Some((8, Part::Fill)));
    assert_eq!(hit(&d, 135.0, 225.0), None);
    // Hide.
    assert_eq!(hit(&d, 50.0, 320.0), Some((9, Part::Fill)));
    assert_eq!(hit(&d, 50.0, 345.0), None);
}

#[test]
fn rounded_corners_thin_ovals_and_arrowheads_follow_what_is_drawn() {
    // A rect with 30 px corners: its transparent corner misses and its arc hits.
    let d = doc_with(vec![Shape::Rect {
        rect: rect(0.0, 0.0, 100.0, 100.0),
        style: ShapeStyle {
            radius: Px::new(30.0).unwrap(),
            ..ShapeStyle::default()
        },
    }]);
    assert_eq!(hit(&d, 2.0, 2.0), None);
    assert_eq!(hit(&d, 8.79, 8.79), Some((1, Part::Stroke)));
    // A 200 x 20 oval, 70 px right of and 9 px below its center: under 2 px from the outline.
    let d = doc_with(vec![Shape::Oval {
        rect: rect(0.0, 0.0, 200.0, 20.0),
        style: ShapeStyle::default(),
    }]);
    assert_eq!(hit(&d, 170.0, 19.0), Some((1, Part::Stroke)));
    assert_eq!(hit(&d, 100.0, 10.0), Some((1, Part::Fill)));
    assert_eq!(hit(&d, 100.0, 25.0), None);
    // A thin outline on a huge circle still hits on the true curve between flattening points.
    let d = doc_with(vec![Shape::Oval {
        rect: rect(0.0, 0.0, 32_000.0, 32_000.0),
        style: ShapeStyle {
            width: StrokeWidth::new(0.5).unwrap(),
            ..ShapeStyle::default()
        },
    }]);
    let t = std::f64::consts::PI / 128.0;
    let (x, y) = (16_000.0 * (1.0 + t.cos()), 16_000.0 * (1.0 + t.sin()));
    assert_eq!(hit(&d, x, y), Some((1, Part::Stroke)));
    // An arrowhead's wing, off the shaft, hits; without heads it misses.
    let arrow = |heads| Shape::Arrow {
        start: pt(0.0, 100.0),
        end: pt(100.0, 100.0),
        control: None,
        style: ArrowStyle {
            heads,
            ..ArrowStyle::default()
        },
    };
    assert_eq!(
        hit(&doc_with(vec![arrow(ArrowHeads::End)]), 95.0, 108.0),
        Some((1, Part::Stroke))
    );
    assert_eq!(
        hit(&doc_with(vec![arrow(ArrowHeads::End)]), 5.0, 108.0),
        None
    );
    assert_eq!(
        hit(&doc_with(vec![arrow(ArrowHeads::Both)]), 5.0, 108.0),
        Some((1, Part::Stroke))
    );
    assert_eq!(
        hit(&doc_with(vec![arrow(ArrowHeads::None)]), 95.0, 108.0),
        None
    );
}

#[test]
fn ellipse_hides_miss_their_corners() {
    let d = doc_with(vec![Shape::Hide {
        rect: rect(0.0, 0.0, 100.0, 50.0),
        style: HideStyle {
            shape: HideShape::Ellipse,
            ..HideStyle::default()
        },
    }]);
    assert_eq!(hit(&d, 50.0, 25.0), Some((1, Part::Fill)));
    assert_eq!(hit(&d, 3.0, 3.0), None);
}

fn hide(shape: HideShape) -> Document {
    doc_with(vec![Shape::Hide {
        rect: rect(0.0, 0.0, 100.0, 50.0),
        style: HideStyle {
            shape,
            ..HideStyle::default()
        },
    }])
}

#[test]
fn hides_are_hit_by_their_real_outline() {
    // Rounded: the corner arc is centered at (10, 10) with the shared 10 px radius.
    let d = hide(HideShape::Rounded);
    assert_eq!(hit(&d, 4.0, 4.0), Some((1, Part::Fill)));
    assert_eq!(hit(&d, 1.0, 1.0), None);
    assert_eq!(hit(&d, 99.0, 25.0), Some((1, Part::Fill)));
    // Ellipse: (6, 15) lies just inside, (6, 10) just outside.
    let d = hide(HideShape::Ellipse);
    assert_eq!(hit(&d, 6.0, 15.0), Some((1, Part::Fill)));
    assert_eq!(hit(&d, 6.0, 10.0), None);
    // Rect: the corner is hit.
    let d = hide(HideShape::Rect);
    assert_eq!(hit(&d, 1.0, 1.0), Some((1, Part::Fill)));
}

#[test]
fn a_selection_box_meets_hides_by_their_outline() {
    let corner = rect(-5.0, -5.0, 7.0, 7.0);
    let inner = rect(-5.0, -5.0, 9.0, 9.0);
    assert_eq!(
        in_area(&hide(HideShape::Rect), corner, &Estimate),
        vec![id(1)]
    );
    assert!(in_area(&hide(HideShape::Rounded), corner, &Estimate).is_empty());
    assert_eq!(
        in_area(&hide(HideShape::Rounded), inner, &Estimate),
        vec![id(1)]
    );
    assert!(in_area(&hide(HideShape::Ellipse), inner, &Estimate).is_empty());
    let edge = rect(-5.0, 20.0, 6.0, 10.0);
    assert_eq!(
        in_area(&hide(HideShape::Ellipse), edge, &Estimate),
        vec![id(1)]
    );
}

#[test]
fn the_topmost_annotation_wins_and_tolerance_widens_the_reach() {
    let mut shapes = shapes();
    shapes.push(Shape::Rect {
        rect: rect(0.0, 0.0, 200.0, 200.0),
        style: filled(),
    });
    let d = doc_with(shapes);
    assert_eq!(hit(&d, 50.0, 25.0), Some((10, Part::Fill)));
    let plain = doc();
    let line = &plain.annotations()[2];
    assert_eq!(hit_annotation(line, pt(50.0, 105.0), 0.0, &Estimate), None);
    assert_eq!(
        hit_annotation(line, pt(50.0, 105.0), 6.0, &Estimate),
        Some(Part::Stroke)
    );
}

#[test]
fn curved_and_elbow_arrows_are_hit_along_their_path() {
    let arrow = |path, control| Shape::Arrow {
        start: pt(0.0, 100.0),
        end: pt(100.0, 100.0),
        control,
        style: ArrowStyle {
            path,
            ..ArrowStyle::default()
        },
    };
    // A curve through (50, 50) passes there, not along the straight chord.
    let d = doc_with(vec![arrow(ArrowPath::Curved, Some(pt(50.0, 50.0)))]);
    assert_eq!(hit(&d, 50.0, 50.0), Some((1, Part::Stroke)));
    assert_eq!(hit(&d, 50.0, 100.0), None);
    // An elbow bent at x = 30 runs down that column, not through the middle.
    let d = doc_with(vec![Shape::Arrow {
        start: pt(0.0, 0.0),
        end: pt(100.0, 100.0),
        control: Some(pt(30.0, 0.0)),
        style: ArrowStyle {
            path: ArrowPath::Elbow,
            ..ArrowStyle::default()
        },
    }]);
    assert_eq!(hit(&d, 30.0, 50.0), Some((1, Part::Stroke)));
    assert_eq!(hit(&d, 50.0, 50.0), None);
    let path = arrow_path(pt(0.0, 0.0), pt(100.0, 100.0), None, ArrowPath::Elbow);
    assert_eq!(
        path,
        vec![
            pt(0.0, 0.0),
            pt(50.0, 0.0),
            pt(50.0, 100.0),
            pt(100.0, 100.0)
        ]
    );
}

#[test]
fn every_kind_has_its_handles() {
    let d = doc();
    let kinds: Vec<(u64, Vec<HandleId>)> = d
        .annotations()
        .iter()
        .map(|a| (a.id.get(), handles_of(a).iter().map(|h| h.handle).collect()))
        .collect();
    let corners = HandleId::CORNERS.to_vec();
    let boxed = HandleId::BOX.to_vec();
    assert_eq!(
        kinds,
        vec![
            (1, corners.clone()),
            (2, corners),
            (3, vec![HandleId::Start, HandleId::End]),
            (4, vec![HandleId::Start, HandleId::End, HandleId::Bend]),
            (5, boxed.clone()),
            (6, boxed.clone()),
            (7, vec![]),
            (8, vec![]),
            (9, boxed),
        ]
    );
    let bend = handles_of(&d.annotations()[3])[2];
    assert!(bend.special);
    assert_eq!(bend.pos, pt(150.0, 100.0));
}

#[test]
fn handles_are_hit_within_ten_screen_pixels_and_only_for_one_selection() {
    let d = doc();
    let rect_id = [id(5)];
    // 5 px radius plus 2 px slop at 1x: 6 px off the corner still grabs it, 8 px does not.
    let reach = shade_canvas::handles::reach(View::default());
    let h = handle_at(&d, &rect_id, pt(16.0, 150.0), reach).unwrap();
    assert_eq!((h.id, h.handle), (id(5), HandleId::TopLeft));
    assert!(handle_at(&d, &rect_id, pt(18.0, 150.0), reach).is_none());
    // At 4x zoom the same handle reaches only 1.75 document pixels.
    let zoomed = shade_canvas::handles::reach(View::new(4.0, 0.0, 0.0));
    assert!(handle_at(&d, &rect_id, pt(12.0, 150.0), zoomed).is_none());
    assert!(handle_at(&d, &rect_id, pt(11.5, 150.0), zoomed).is_some());
    // Edge midpoints and the arrow's bend point.
    let h = handle_at(&d, &rect_id, pt(40.0, 190.0), reach).unwrap();
    assert_eq!(h.handle, HandleId::Bottom);
    let h = handle_at(&d, &[id(4)], pt(150.0, 100.0), reach).unwrap();
    assert_eq!(h.handle, HandleId::Bend);
    // Two selected, or an unknown id: no handles.
    assert!(handle_at(&d, &[id(5), id(6)], pt(10.0, 150.0), reach).is_none());
    assert!(handle_at(&d, &[id(99)], pt(10.0, 150.0), reach).is_none());
    assert!(handle_at(&d, &[], pt(10.0, 150.0), reach).is_none());
}

#[test]
fn the_display_list_outlines_the_selection_and_shows_its_handles() {
    let d = doc();
    let sel = [id(4)];
    let ctx = Context::new(&d, &sel, ToolId::Select);
    let list = Controller::default().display(&ctx);
    let outlines = list
        .items
        .iter()
        .filter(|i| matches!(i, DisplayItem::Outline(_)))
        .count();
    assert_eq!(outlines, 1);
    assert_eq!(list.handles().count(), 3);
    let both = [id(4), id(5)];
    let list = Controller::default().display(&Context::new(&d, &both, ToolId::Select));
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.handles().count(), 0);
}

#[test]
fn a_selection_box_finds_what_it_touches() {
    let d = doc();
    let found = in_area(&d, rect(0.0, 90.0, 200.0, 20.0), &Estimate);
    assert_eq!(found, vec![id(3), id(4)]);
    assert!(in_area(&d, rect(350.0, 350.0, 10.0, 10.0), &Estimate).is_empty());
}

/// A coordinate that is usually ordinary and sometimes at the edge of core's range.
fn coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => -500.0f64..500.0,
        1 => Just(MAX_COORD),
        1 => Just(-MAX_COORD),
        1 => -MAX_COORD..MAX_COORD,
    ]
}

fn point() -> impl Strategy<Value = Point> {
    (coord(), coord()).prop_map(|(x, y)| pt(x, y))
}

fn shape() -> impl Strategy<Value = Shape> {
    let path = prop_oneof![
        Just(ArrowPath::Straight),
        Just(ArrowPath::Curved),
        Just(ArrowPath::Elbow)
    ];
    let side = prop_oneof![3 => 0.0f64..300.0, 1 => Just(MAX_COORD), 1 => Just(0.0)];
    prop_oneof![
        prop::collection::vec(point(), 1..6).prop_map(|p| Shape::Pen {
            points: Points::new(p).unwrap(),
            style: StrokeStyle::pen(),
        }),
        (point(), point()).prop_map(|(start, end)| Shape::Line {
            start,
            end,
            style: LineStyle::default(),
        }),
        (point(), point(), prop::option::of(point()), path).prop_map(
            |(start, end, control, path)| Shape::Arrow {
                start,
                end,
                control,
                style: ArrowStyle {
                    path,
                    ..ArrowStyle::default()
                },
            }
        ),
        (point(), side.clone(), side).prop_map(|(o, w, h)| Shape::Oval {
            rect: Rect::new(o.x(), o.y(), w, h).unwrap(),
            style: filled(),
        }),
        point().prop_map(|origin| Shape::Text {
            origin,
            text: Text::new("x".repeat(40)).unwrap(),
            style: TextStyle::default(),
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    /// Extreme shapes and points never panic, and every bound and handle stays inside core's
    /// geometry, so it can go straight back into a command.
    #[test]
    fn hostile_geometry_never_panics(
        shapes in prop::collection::vec(shape(), 1..5),
        p in point(),
        tol in prop_oneof![Just(0.0), Just(f64::NAN), Just(f64::INFINITY), 0.0f64..1e9],
    ) {
        let d = doc_with(shapes);
        let _ = hit_test(&d, p, tol, &Estimate);
        let _ = in_area(&d, Rect::new(p.x(), p.y(), 10.0, 10.0).unwrap(), &Estimate);
        for a in d.annotations() {
            let b = bounds(&a.shape, &Estimate);
            prop_assert!(b.x().abs() <= MAX_COORD && b.width() <= MAX_COORD);
            for h in handles_of(a) {
                prop_assert!(Point::new(h.pos.x(), h.pos.y()).is_ok());
            }
            let _ = handle_at(&d, &[a.id], p, tol);
        }
    }
}
