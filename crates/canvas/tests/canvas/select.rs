//! The select tool, driven by synthetic events through a `Controller` built with
//! `tools::factory`: clicks, Ctrl-clicks, the drag box, moves, handle resizes and Esc, with
//! the exact commands sent and the display list shown.
#![cfg(test)]

use serde_json::{Value, json};
use shade_canvas::display::{DisplayItem, Outline, OutlinePath, OutlineRole};
use shade_canvas::handles::HandleId;
use shade_canvas::snapping::{ANGLE_STEP_DEGREES, snap_angle};
use shade_canvas::tools::{self, select::resize_box};
use shade_canvas::{
    Button, Command, Context, Controller, DisplayList, Input, Key, Modifiers, Pos, ToolId, View,
};
use shade_core::{AnnotationId, Color, Point, Rect, RgbaImage};
use shade_doc::style::{ArrowPath, ArrowStyle, LineStyle, ShapeStyle, StrokeStyle, StrokeWidth};
use shade_doc::{Annotation, Document, Op, Points, Shape};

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

/// 1: a filled rect at (100, 100) 50 x 50. 2: a filled rect at (200, 100) 50 x 50. 3: a line
/// from (50, 250) to (150, 250). 4: a straight arrow from (200, 250) to (300, 250). 5: a pen
/// stroke spanning (20, 20) to (60, 40).
fn doc() -> Document {
    let shapes = vec![
        Shape::Rect {
            rect: rect(100.0, 100.0, 50.0, 50.0),
            style: filled(),
        },
        Shape::Rect {
            rect: rect(200.0, 100.0, 50.0, 50.0),
            style: filled(),
        },
        Shape::Line {
            start: pt(50.0, 250.0),
            end: pt(150.0, 250.0),
            style: LineStyle::default(),
        },
        Shape::Arrow {
            start: pt(200.0, 250.0),
            end: pt(300.0, 250.0),
            control: None,
            style: ArrowStyle::default(),
        },
        Shape::Pen {
            points: Points::new(vec![pt(20.0, 20.0), pt(60.0, 40.0)]).unwrap(),
            style: StrokeStyle::pen(),
        },
    ];
    doc_of(shapes)
}

/// A 400 x 300 document holding `shapes`, ids from 1, bottom to top.
fn doc_of(shapes: Vec<Shape>) -> Document {
    let mut doc = Document::new(RgbaImage::filled(400, 300, Color::BLACK).unwrap()).unwrap();
    for (i, shape) in shapes.into_iter().enumerate() {
        doc.apply(Op::Add {
            index: i,
            annotation: Annotation {
                id: id(i as u64 + 1),
                shape,
            },
        })
        .unwrap();
    }
    doc
}

/// A session stand-in that applies `snap.annot.select` and `snap.annot.move` as they go by,
/// like the engine would (unless `refuse_moves`, as the engine refuses a move off the
/// coordinate space).
struct Rig {
    doc: Document,
    selection: Vec<AnnotationId>,
    view: View,
    refuse_moves: bool,
    ctl: Controller,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            doc: doc(),
            selection: Vec::new(),
            view: View::default(),
            refuse_moves: false,
            ctl: Controller::new(tools::factory),
        }
    }

    fn on(shapes: Vec<Shape>) -> Rig {
        Rig {
            doc: doc_of(shapes),
            ..Rig::new()
        }
    }

    fn with(selection: &[u64]) -> Rig {
        let mut rig = Rig::new();
        rig.selection = selection.iter().map(|&n| id(n)).collect();
        rig
    }

    fn run(&mut self, input: Input) -> Vec<Value> {
        let out = {
            let ctx = Context::new(&self.doc, &self.selection, ToolId::Select).with_view(self.view);
            self.ctl.handle(&ctx, input)
        };
        for c in &out.commands {
            if c.id == "snap.annot.select" {
                self.selection = serde_json::from_value(c.params["ids"].clone()).unwrap();
            }
            if c.id == "snap.annot.move" && !self.refuse_moves {
                self.doc
                    .apply(Op::Move {
                        ids: serde_json::from_value(c.params["ids"].clone()).unwrap(),
                        dx: c.params["dx"].as_f64().unwrap(),
                        dy: c.params["dy"].as_f64().unwrap(),
                    })
                    .unwrap();
            }
        }
        out.commands.iter().map(as_json).collect()
    }

    fn down(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerDown {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
    }

    fn mv(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerMove {
            pos: Pos::new(x, y),
            mods,
        })
    }

    fn up(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerUp {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
    }

    fn key(&mut self, key: Key) -> Vec<Value> {
        self.run(Input::Key {
            key,
            mods: Modifiers::NONE,
        })
    }

    fn display(&self) -> DisplayList {
        let ctx = Context::new(&self.doc, &self.selection, ToolId::Select).with_view(self.view);
        self.ctl.display(&ctx)
    }

    fn outlines(&self, role: OutlineRole) -> Vec<Outline> {
        self.display()
            .items
            .into_iter()
            .filter_map(|i| match i {
                DisplayItem::Outline(o) if o.role == role => Some(o),
                _ => None,
            })
            .collect()
    }

    fn ids(&self) -> Vec<u64> {
        self.selection.iter().map(|i| i.get()).collect()
    }
}

fn as_json(c: &Command) -> Value {
    json!({ "id": c.id, "params": c.params })
}

fn select(ids: &[u64]) -> Value {
    json!({ "id": "snap.annot.select", "params": { "ids": ids } })
}

fn moved(ids: &[u64], dx: f64, dy: f64, key: &str) -> Value {
    json!({ "id": "snap.annot.move", "params": { "ids": ids, "dx": dx, "dy": dy, "coalesce": key } })
}

fn update(n: u64, geometry: Value, key: &str) -> Value {
    json!({ "id": "snap.annot.update", "params": { "ids": [n], "geometry": geometry, "coalesce": key } })
}

fn p(x: f64, y: f64) -> Value {
    json!({ "x": x, "y": y })
}

fn r(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({ "x": x, "y": y, "width": w, "height": h })
}

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::CTRL;
const ALT: Modifiers = Modifiers::ALT;

#[test]
fn a_click_selects_one_annotation_and_shows_its_handles() {
    let mut rig = Rig::new();
    assert_eq!(rig.down(120.0, 120.0, NONE), [select(&[1])]);
    assert!(rig.up(120.0, 120.0, NONE).is_empty());
    assert_eq!(rig.ids(), [1]);
    let list = rig.display();
    assert_eq!(rig.outlines(OutlineRole::Selection).len(), 1);
    assert_eq!(list.handles().count(), 8);
    // Clicking another replaces the selection.
    assert_eq!(rig.down(220.0, 120.0, NONE), [select(&[2])]);
    rig.up(220.0, 120.0, NONE);
    assert_eq!(rig.ids(), [2]);
}

#[test]
fn a_click_on_empty_canvas_clears_the_selection() {
    let mut rig = Rig::with(&[1, 2]);
    assert!(rig.down(350.0, 20.0, NONE).is_empty());
    assert_eq!(rig.up(350.0, 20.0, NONE), [select(&[])]);
    // With nothing selected, it sends nothing.
    rig.down(350.0, 20.0, NONE);
    assert!(rig.up(350.0, 20.0, NONE).is_empty());
}

#[test]
fn ctrl_click_adds_to_and_removes_from_the_selection() {
    let mut rig = Rig::with(&[2]);
    assert_eq!(rig.down(120.0, 120.0, CTRL), [select(&[1, 2])]);
    // A Ctrl-click does not move anything.
    assert!(rig.mv(160.0, 160.0, CTRL).is_empty());
    assert!(rig.up(160.0, 160.0, CTRL).is_empty());
    assert_eq!(rig.down(220.0, 120.0, CTRL), [select(&[1])]);
    rig.up(220.0, 120.0, CTRL);
    // A Ctrl-click on empty canvas keeps the selection.
    rig.down(350.0, 20.0, CTRL);
    assert!(rig.up(350.0, 20.0, CTRL).is_empty());
    assert_eq!(rig.ids(), [1]);
}

#[test]
fn a_drag_box_selects_what_it_meets() {
    let mut rig = Rig::with(&[5]);
    rig.down(90.0, 90.0, NONE);
    rig.mv(1.0 + 90.0, 91.0, NONE);
    // Inside the threshold, no box is drawn yet.
    assert!(rig.outlines(OutlineRole::Marquee).is_empty());
    rig.mv(260.0, 160.0, NONE);
    assert_eq!(
        rig.outlines(OutlineRole::Marquee),
        [Outline {
            path: OutlinePath::Rect(rect(90.0, 90.0, 170.0, 70.0)),
            role: OutlineRole::Marquee,
            id: None,
        }]
    );
    assert_eq!(rig.up(260.0, 160.0, NONE), [select(&[1, 2])]);
    assert!(rig.outlines(OutlineRole::Marquee).is_empty());

    // Dragged up and left, with Ctrl: adds the line to the selection.
    rig.down(160.0, 260.0, CTRL);
    rig.mv(40.0, 240.0, CTRL);
    assert_eq!(rig.up(40.0, 240.0, CTRL), [select(&[1, 2, 3])]);

    // A box over nothing clears the selection; with Ctrl it keeps it.
    rig.down(330.0, 10.0, CTRL);
    assert!(rig.up(390.0, 60.0, CTRL).is_empty());
    rig.down(330.0, 10.0, NONE);
    assert_eq!(rig.up(390.0, 60.0, NONE), [select(&[])]);
}

#[test]
fn a_drag_moves_the_annotation_in_one_coalesced_step() {
    let mut rig = Rig::new();
    assert_eq!(rig.down(120.0, 120.0, NONE), [select(&[1])]);
    // Inside the 3 px threshold nothing moves.
    assert!(rig.mv(122.0, 121.0, NONE).is_empty());
    assert_eq!(
        rig.mv(130.0, 125.0, NONE),
        [moved(&[1], 10.0, 5.0, "canvas-drag-1")]
    );
    assert_eq!(
        rig.mv(132.0, 125.0, NONE),
        [moved(&[1], 2.0, 0.0, "canvas-drag-1")]
    );
    // No step, no command.
    assert!(rig.mv(132.0, 125.0, NONE).is_empty());
    assert_eq!(
        rig.up(131.0, 125.0, NONE),
        [moved(&[1], -1.0, 0.0, "canvas-drag-1")]
    );
    // The next drag has its own key.
    rig.down(120.0, 120.0, NONE);
    assert_eq!(
        rig.mv(120.0, 140.0, NONE),
        [moved(&[1], 0.0, 20.0, "canvas-drag-2")]
    );
}

#[test]
fn a_selected_group_moves_together_and_a_click_narrows_it() {
    let mut rig = Rig::with(&[1, 2]);
    assert!(rig.down(220.0, 120.0, NONE).is_empty());
    assert_eq!(
        rig.mv(230.0, 120.0, NONE),
        [moved(&[1, 2], 10.0, 0.0, "canvas-drag-1")]
    );
    assert!(rig.up(230.0, 120.0, NONE).is_empty());
    assert_eq!(rig.ids(), [1, 2]);
    // A press and release without moving selects just the one clicked.
    assert!(rig.down(220.0, 120.0, NONE).is_empty());
    assert_eq!(rig.up(220.0, 120.0, NONE), [select(&[2])]);
}

#[test]
fn esc_mid_move_moves_back_inside_the_step_then_clears_the_selection() {
    let mut rig = Rig::new();
    rig.down(120.0, 120.0, NONE);
    rig.mv(130.0, 125.0, NONE);
    rig.mv(140.0, 150.0, NONE);
    assert_eq!(
        rig.key(Key::Escape),
        [moved(&[1], -20.0, -30.0, "canvas-drag-1")]
    );
    assert!(rig.up(140.0, 150.0, NONE).is_empty());
    assert_eq!(rig.key(Key::Escape), [select(&[])]);
    // Esc before anything moved sends nothing back.
    rig.down(120.0, 120.0, NONE);
    rig.mv(121.0, 120.0, NONE);
    assert!(rig.key(Key::Escape).is_empty());
}

#[test]
fn a_refused_move_does_not_skew_the_next_step_or_esc() {
    let mut rig = Rig::new();
    rig.down(120.0, 120.0, NONE);
    rig.mv(130.0, 120.0, NONE);
    // The engine refuses the next step; the one after still lands where the pointer is.
    rig.refuse_moves = true;
    assert_eq!(
        rig.mv(140.0, 120.0, NONE),
        [moved(&[1], 10.0, 0.0, "canvas-drag-1")]
    );
    rig.refuse_moves = false;
    assert_eq!(
        rig.mv(150.0, 120.0, NONE),
        [moved(&[1], 20.0, 0.0, "canvas-drag-1")]
    );
    // Esc moves back by what the document shows, not by what was sent.
    assert_eq!(
        rig.key(Key::Escape),
        [moved(&[1], -30.0, 0.0, "canvas-drag-1")]
    );
    assert_eq!(rig.doc.annotations()[0].shape, doc().annotations()[0].shape);
}

#[test]
fn delete_removes_the_selection() {
    let mut rig = Rig::with(&[2, 1]);
    assert_eq!(
        rig.key(Key::Delete),
        [json!({ "id": "snap.annot.delete", "params": { "ids": [1, 2] } })]
    );
    let mut rig = Rig::new();
    assert!(rig.key(Key::Delete).is_empty());
}

#[test]
fn a_corner_handle_resizes_with_shift_square_and_alt_from_the_center() {
    let cases = [
        (NONE, r(100.0, 100.0, 70.0, 80.0)),
        (SHIFT, r(100.0, 100.0, 80.0, 80.0)),
        // About the center (125, 125).
        (ALT, r(80.0, 70.0, 90.0, 110.0)),
    ];
    for (mods, want) in cases {
        let mut rig = Rig::with(&[1]);
        // On the bottom right handle.
        assert!(rig.down(150.0, 150.0, NONE).is_empty());
        assert_eq!(
            rig.mv(170.0, 180.0, mods),
            [update(1, json!({ "rect": want }), "canvas-drag-1")],
            "{mods:?}"
        );
        assert!(rig.up(170.0, 180.0, mods).is_empty());
    }
    // Past the opposite corner the box flips.
    let mut rig = Rig::with(&[1]);
    rig.down(150.0, 150.0, NONE);
    assert_eq!(
        rig.mv(90.0, 80.0, NONE),
        [update(
            1,
            json!({ "rect": r(90.0, 80.0, 10.0, 20.0) }),
            "canvas-drag-1"
        )]
    );
}

#[test]
fn an_edge_handle_moves_one_side() {
    let mut rig = Rig::with(&[1]);
    // The top edge's midpoint.
    rig.down(125.0, 100.0, NONE);
    assert_eq!(
        rig.mv(140.0, 90.0, NONE),
        [update(
            1,
            json!({ "rect": r(100.0, 90.0, 50.0, 60.0) }),
            "canvas-drag-1"
        )]
    );
    rig.up(140.0, 90.0, NONE);
    assert_eq!(
        resize_box(
            rect(100.0, 100.0, 50.0, 50.0),
            HandleId::Right,
            pt(170.0, 0.0),
            ALT
        ),
        Some(rect(80.0, 100.0, 90.0, 50.0))
    );
    assert_eq!(
        resize_box(
            rect(100.0, 100.0, 50.0, 50.0),
            HandleId::Left,
            pt(130.0, 0.0),
            NONE
        ),
        Some(rect(130.0, 100.0, 20.0, 50.0))
    );
    assert_eq!(
        resize_box(
            rect(100.0, 100.0, 50.0, 50.0),
            HandleId::Bottom,
            pt(0.0, 90.0),
            NONE
        ),
        Some(rect(100.0, 90.0, 50.0, 10.0))
    );
}

#[test]
fn esc_mid_resize_puts_the_geometry_back_inside_the_step() {
    let mut rig = Rig::with(&[1]);
    rig.down(150.0, 150.0, NONE);
    rig.mv(170.0, 180.0, NONE);
    assert_eq!(
        rig.key(Key::Escape),
        [update(
            1,
            json!({ "rect": r(100.0, 100.0, 50.0, 50.0) }),
            "canvas-drag-1"
        )]
    );
    // An arrow gets its whole geometry back, control included.
    let mut rig = Rig::with(&[4]);
    rig.down(300.0, 250.0, NONE);
    rig.mv(320.0, 260.0, NONE);
    assert_eq!(
        rig.key(Key::Escape),
        [update(
            4,
            json!({ "start": p(200.0, 250.0), "end": p(300.0, 250.0), "control": null }),
            "canvas-drag-1"
        )]
    );
}

#[test]
fn line_ends_follow_the_pointer_and_shift_snaps_them() {
    let mut rig = Rig::with(&[3]);
    rig.down(150.0, 250.0, NONE);
    assert_eq!(
        rig.mv(160.0, 270.0, NONE),
        [update(
            3,
            json!({ "end": p(160.0, 270.0) }),
            "canvas-drag-1"
        )]
    );
    let snapped = snap_angle(pt(50.0, 250.0), pt(160.0, 270.0), ANGLE_STEP_DEGREES);
    assert_eq!(
        rig.run(Input::Modifiers(SHIFT)),
        [update(
            3,
            json!({ "end": p(snapped.x(), snapped.y()) }),
            "canvas-drag-1"
        )]
    );
    rig.up(160.0, 270.0, SHIFT);
    // The start end, against the other end.
    rig.down(50.0, 250.0, NONE);
    assert_eq!(
        rig.mv(40.0, 200.0, NONE),
        [update(
            3,
            json!({ "start": p(40.0, 200.0) }),
            "canvas-drag-2"
        )]
    );
}

fn bend(control: Value, path: Option<&str>, key: &str) -> Value {
    let mut v = update(4, json!({ "control": control }), key);
    if let Some(path) = path {
        v["params"]["style"] = json!({ "path": path });
    }
    v
}

#[test]
fn the_arrow_bend_handle_sets_its_control_point() {
    let mut rig = Rig::with(&[4]);
    // A straight arrow's bend point sits at its midpoint, and wins over the stroke. Bending
    // it turns it curved, since a straight path ignores its control point.
    assert!(rig.down(250.0, 250.0, NONE).is_empty());
    assert_eq!(
        rig.mv(250.0, 220.0, NONE),
        [bend(p(250.0, 220.0), Some("curved"), "canvas-drag-1")]
    );
    assert_eq!(
        rig.mv(255.0, 215.0, NONE),
        [bend(p(255.0, 215.0), Some("curved"), "canvas-drag-1")]
    );
    // Esc puts the straight path back along with the geometry.
    let mut back = update(
        4,
        json!({ "start": p(200.0, 250.0), "end": p(300.0, 250.0), "control": null }),
        "canvas-drag-1",
    );
    back["params"]["style"] = json!({ "path": "straight" });
    assert_eq!(rig.key(Key::Escape), [back]);
    // An arrow that is already curved keeps its path.
    let mut rig = Rig::with(&[4]);
    let curved = match &rig.doc.annotations()[3].shape {
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => Shape::Arrow {
            start: *start,
            end: *end,
            control: *control,
            style: ArrowStyle {
                path: ArrowPath::Curved,
                ..*style
            },
        },
        other => panic!("not an arrow: {other:?}"),
    };
    rig.doc
        .apply(Op::Update {
            annotation: Annotation {
                id: id(4),
                shape: curved,
            },
        })
        .unwrap();
    // The default bend of a curved arrow: 20% of 100 px to the left, (250, 230).
    rig.down(250.0, 230.0, NONE);
    assert_eq!(
        rig.mv(250.0, 210.0, NONE),
        [bend(p(250.0, 210.0), None, "canvas-drag-1")]
    );
    rig.up(255.0, 215.0, NONE);
    // The tip still moves the end.
    rig.down(300.0, 250.0, NONE);
    assert_eq!(
        rig.mv(310.0, 250.0, NONE),
        [update(
            4,
            json!({ "end": p(310.0, 250.0) }),
            "canvas-drag-2"
        )]
    );
}

#[test]
fn dragging_a_stroke_side_across_the_other_mirrors_it() {
    // The pen runs (20, 20) to (60, 40); its right side (the bottom right corner's x) is
    // dragged to x = 0, past the left side at 20: the stroke mirrors about x = 20.
    let mut rig = Rig::with(&[5]);
    rig.down(60.0, 40.0, NONE);
    assert_eq!(
        rig.mv(0.0, 40.0, NONE),
        [update(
            5,
            json!({ "points": [p(20.0, 20.0), p(0.0, 40.0)] }),
            "canvas-drag-1"
        )]
    );
    rig.up(0.0, 40.0, NONE);
    // With Alt it scales about the center (40, 30).
    rig.down(60.0, 40.0, NONE);
    assert_eq!(
        rig.mv(80.0, 50.0, ALT),
        [update(
            5,
            json!({ "points": [p(0.0, 10.0), p(80.0, 50.0)] }),
            "canvas-drag-2"
        )]
    );
}

#[test]
fn a_stroke_corner_scales_its_points() {
    // The pen's box is (20, 20) to (60, 40); drag its bottom right to (100, 60).
    let mut rig = Rig::with(&[5]);
    rig.down(60.0, 40.0, NONE);
    assert_eq!(
        rig.mv(100.0, 60.0, SHIFT),
        [update(
            5,
            json!({ "points": [p(20.0, 20.0), p(100.0, 60.0)] }),
            "canvas-drag-1"
        )]
    );
    rig.up(100.0, 60.0, NONE);
    // The top left corner against the bottom right one.
    rig.down(20.0, 20.0, NONE);
    assert_eq!(
        rig.mv(40.0, 30.0, NONE),
        [update(
            5,
            json!({ "points": [p(40.0, 30.0), p(60.0, 40.0)] }),
            "canvas-drag-2"
        )]
    );
}

#[test]
fn hovering_outlines_the_annotation_under_the_pointer() {
    let mut rig = Rig::with(&[2]);
    rig.mv(120.0, 120.0, NONE);
    assert_eq!(
        rig.outlines(OutlineRole::Hover),
        [Outline {
            path: OutlinePath::Rect(rect(98.0, 98.0, 54.0, 54.0)),
            role: OutlineRole::Hover,
            id: Some(id(1)),
        }]
    );
    // A line's hover outline is its path.
    rig.mv(100.0, 251.0, NONE);
    assert_eq!(
        rig.outlines(OutlineRole::Hover)[0].path,
        OutlinePath::Polyline(vec![pt(50.0, 250.0), pt(150.0, 250.0)])
    );
    // A selected annotation shows only its selection.
    rig.mv(220.0, 120.0, NONE);
    assert!(rig.outlines(OutlineRole::Hover).is_empty());
    rig.run(Input::PointerLeave);
    assert!(rig.outlines(OutlineRole::Hover).is_empty());
    // Empty canvas.
    rig.mv(350.0, 20.0, NONE);
    assert!(rig.outlines(OutlineRole::Hover).is_empty());
}

#[test]
fn resizing_works_at_any_zoom_and_keeps_the_grab_offset() {
    // At 2x the handle reach is 3.5 document px. Grabbed 3 px right of its center, the
    // handle stays 3 px left of the pointer.
    let mut rig = Rig::with(&[1]);
    rig.view = View::new(2.0, 0.0, 0.0);
    rig.down(153.0, 150.0, NONE);
    assert_eq!(
        rig.mv(160.0, 150.0, NONE),
        [update(
            1,
            json!({ "rect": r(100.0, 100.0, 57.0, 50.0) }),
            "canvas-drag-1"
        )]
    );
    // At 1/4, 3 screen px is 12 document px, so a 10 px move is still a click.
    let mut rig = Rig::new();
    rig.view = View::new(0.25, 0.0, 0.0);
    rig.down(120.0, 120.0, NONE);
    assert!(rig.mv(130.0, 120.0, NONE).is_empty());
}

/// An unfilled 200 x 200 box at (100, 50), 4 px wide.
fn open_box() -> Shape {
    Shape::Rect {
        rect: rect(100.0, 50.0, 200.0, 200.0),
        style: ShapeStyle::default(),
    }
}

/// A 2 px line from (20, 150) to (80, 150).
fn thin_line() -> Shape {
    Shape::Line {
        start: pt(20.0, 150.0),
        end: pt(80.0, 150.0),
        style: LineStyle {
            width: StrokeWidth::new(2.0).unwrap(),
            ..LineStyle::default()
        },
    }
}

#[test]
fn a_click_5_screen_px_from_a_thin_line_selects_it_at_any_zoom() {
    for zoom in [0.5, 1.0, 2.0] {
        let mut rig = Rig::on(vec![thin_line()]);
        rig.view = View::new(zoom, 0.0, 0.0);
        let off = 5.0 / zoom;
        // Hover uses the same reach.
        rig.mv(50.0, 150.0 - off, NONE);
        assert_eq!(rig.outlines(OutlineRole::Hover).len(), 1, "zoom {zoom}");
        assert_eq!(
            rig.down(50.0, 150.0 + off, NONE),
            [select(&[1])],
            "zoom {zoom}"
        );
        rig.up(50.0, 150.0 + off, NONE);
        // Well past it, the click falls on empty canvas.
        let far = 9.0 / zoom;
        assert!(rig.down(50.0, 150.0 + far, NONE).is_empty(), "zoom {zoom}");
        assert_eq!(
            rig.up(50.0, 150.0 + far, NONE),
            [select(&[])],
            "zoom {zoom}"
        );
    }
}

#[test]
fn a_click_inside_an_unfilled_box_selects_it() {
    let mut rig = Rig::on(vec![open_box()]);
    assert_eq!(rig.down(200.0, 150.0, NONE), [select(&[1])]);
    rig.up(200.0, 150.0, NONE);
    assert_eq!(rig.ids(), [1]);
    // Outside it, the selection clears.
    assert!(rig.down(350.0, 280.0, NONE).is_empty());
    assert_eq!(rig.up(350.0, 280.0, NONE), [select(&[])]);
}

#[test]
fn a_shape_inside_a_box_beats_the_box() {
    // The line lies inside the big box, under it in the stack, and still wins where it is
    // drawn; a small unfilled box nested in the big one wins over the big one's inside.
    let inner_line = Shape::Line {
        start: pt(150.0, 100.0),
        end: pt(250.0, 100.0),
        style: LineStyle::default(),
    };
    let small = Shape::Rect {
        rect: rect(150.0, 150.0, 40.0, 40.0),
        style: ShapeStyle::default(),
    };
    let mut rig = Rig::on(vec![inner_line, open_box(), small]);
    assert_eq!(rig.down(200.0, 103.0, NONE), [select(&[1])]);
    rig.up(200.0, 103.0, NONE);
    // Inside the small box (nested in the big one) picks the small box.
    assert_eq!(rig.down(170.0, 170.0, NONE), [select(&[3])]);
    rig.up(170.0, 170.0, NONE);
    // Elsewhere inside the big box picks it.
    assert_eq!(rig.down(250.0, 220.0, NONE), [select(&[2])]);
    rig.up(250.0, 220.0, NONE);
}

#[test]
fn a_press_drag_on_an_unselected_box_moves_it_in_one_step() {
    let mut rig = Rig::on(vec![thin_line(), open_box()]);
    assert!(rig.ids().is_empty());
    // One press selects the box (view state, not history) and the drag moves it at once.
    assert_eq!(rig.down(200.0, 150.0, NONE), [select(&[2])]);
    assert_eq!(
        rig.mv(210.0, 160.0, NONE),
        [moved(&[2], 10.0, 10.0, "canvas-drag-1")]
    );
    assert_eq!(
        rig.mv(230.0, 150.0, NONE),
        [moved(&[2], 20.0, -10.0, "canvas-drag-1")]
    );
    assert!(rig.up(230.0, 150.0, NONE).is_empty());
    assert_eq!(
        rig.doc.annotation(id(2)).unwrap().shape,
        Shape::Rect {
            rect: rect(130.0, 50.0, 200.0, 200.0),
            style: ShapeStyle::default(),
        }
    );
    // The line is untouched.
    assert_eq!(rig.doc.annotation(id(1)).unwrap().shape, thin_line());
}
