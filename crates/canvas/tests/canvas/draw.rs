//! The drawing tools, driven by synthetic events through a `Controller` built with
//! `tools::factory`: the exact commands each tool and modifier sends, and the preview it shows.
#![cfg(test)]

use std::sync::LazyLock;

use proptest::prelude::*;
use serde_json::{Value, json};
use shade_canvas::display::DisplayItem;
use shade_canvas::snapping::{ANGLE_STEP_DEGREES, snap_angle};
use shade_canvas::tools::draw::wheel_width;
use shade_canvas::tools::{self, DrawKind};
use shade_canvas::{
    Button, Command, Context, Controller, DisplayList, Input, Key, Modifiers, Pos, ToolId, View,
};
use shade_core::testing::proptest_cases;
use shade_core::{AnnotationId, Color, Point, Rect, RgbaImage};
use shade_doc::style::{ArrowStyle, LineStyle, ShapeStyle, StrokeStyle, StrokeWidth};
use shade_doc::{Document, Points, Shape};

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

/// The empty 400x300 document every rig starts from, made once: making one encodes its image.
static BLANK: LazyLock<Document> =
    LazyLock::new(|| Document::new(RgbaImage::filled(400, 300, Color::BLACK).unwrap()).unwrap());

/// A session stand-in: the document, the selection, the tool and its style, as the UI would
/// keep them, with `snap.tool.set` and `snap.annot.select` applied as they go by.
struct Rig {
    doc: Document,
    selection: Vec<AnnotationId>,
    tool: ToolId,
    style: Option<Value>,
    view: View,
    ctl: Controller,
}

impl Rig {
    fn new(tool: ToolId) -> Rig {
        Rig {
            doc: BLANK.clone(),
            selection: Vec::new(),
            tool,
            style: None,
            view: View::default(),
            ctl: Controller::new(tools::factory),
        }
    }

    fn ctx(&self) -> Context<'_> {
        context(
            &self.doc,
            &self.selection,
            self.tool,
            self.view,
            self.style.as_ref(),
        )
    }

    fn run(&mut self, input: Input) -> (Vec<Value>, bool) {
        let ctx = context(
            &self.doc,
            &self.selection,
            self.tool,
            self.view,
            self.style.as_ref(),
        );
        let out = self.ctl.handle(&ctx, input);
        for c in &out.commands {
            if c.id == "snap.tool.set" {
                self.tool = ToolId::from_name(c.params["tool"].as_str().unwrap()).unwrap();
            }
        }
        (out.commands.iter().map(as_json).collect(), out.handled)
    }

    fn down(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerDown {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
        .0
    }

    fn mv(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerMove {
            pos: Pos::new(x, y),
            mods,
        })
        .0
    }

    fn up(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerUp {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
        .0
    }

    fn wheel(&mut self, dy: f64, mods: Modifiers) -> (Vec<Value>, bool) {
        self.run(Input::Wheel {
            pos: Pos::new(10.0, 10.0),
            dx: 0.0,
            dy,
            mods,
        })
    }

    fn display(&self) -> DisplayList {
        self.ctl.display(&self.ctx())
    }

    /// The one preview shape in the display list, if any.
    fn preview(&self) -> Option<Shape> {
        let list = self.display();
        let mut previews = list.items.iter().filter_map(|i| match i {
            DisplayItem::Preview(s) => Some((**s).clone()),
            _ => None,
        });
        let first = previews.next();
        assert!(previews.next().is_none(), "at most one preview");
        first
    }
}

fn context<'a>(
    doc: &'a Document,
    selection: &'a [AnnotationId],
    tool: ToolId,
    view: View,
    style: Option<&'a Value>,
) -> Context<'a> {
    let ctx = Context::new(doc, selection, tool).with_view(view);
    match style {
        Some(s) => ctx.with_style(s),
        None => ctx,
    }
}

fn as_json(c: &Command) -> Value {
    json!({ "id": c.id, "params": c.params })
}

fn add(kind: &str, geometry: Value) -> Value {
    json!({ "id": "snap.annot.add", "params": { "kind": kind, "geometry": geometry } })
}

fn p(x: f64, y: f64) -> Value {
    json!({ "x": x, "y": y })
}

fn r(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({ "x": x, "y": y, "width": w, "height": h })
}

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const SHIFT_ALT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: true,
};

#[test]
fn the_factory_builds_each_drawing_tool_and_idles_the_rest() {
    for id in ToolId::ALL {
        assert_eq!(tools::factory(id).id(), id);
        assert_eq!(
            DrawKind::of(id).map(|k| k.tool()),
            DrawKind::of(id).map(|_| id)
        );
    }
    let drawing: Vec<ToolId> = DrawKind::ALL.iter().map(|k| k.tool()).collect();
    assert_eq!(
        drawing,
        [
            ToolId::Pen,
            ToolId::Highlighter,
            ToolId::Line,
            ToolId::Arrow,
            ToolId::Rect,
            ToolId::Oval
        ]
    );
    assert_eq!(DrawKind::of(ToolId::Text), None);
}

#[test]
fn a_pen_drag_previews_the_stroke_and_adds_it_once_on_release() {
    let mut rig = Rig::new(ToolId::Pen);
    assert!(rig.down(10.0, 10.0, NONE).is_empty());
    assert!(rig.mv(20.0, 10.0, NONE).is_empty());
    // A repeated point is not recorded twice.
    assert!(rig.mv(20.0, 10.0, NONE).is_empty());
    assert!(rig.mv(30.0, 20.0, NONE).is_empty());
    let points = Points::new(vec![pt(10.0, 10.0), pt(20.0, 10.0), pt(30.0, 20.0)]).unwrap();
    assert_eq!(
        rig.preview(),
        Some(Shape::Pen {
            points,
            style: StrokeStyle::pen()
        })
    );
    assert_eq!(
        rig.up(40.0, 20.0, NONE),
        [add(
            "pen",
            json!({ "points": [p(10.0, 10.0), p(20.0, 10.0), p(30.0, 20.0), p(40.0, 20.0)] })
        )]
    );
    assert_eq!(rig.preview(), None);
}

#[test]
fn a_pen_or_highlighter_click_leaves_a_dot() {
    for (tool, kind) in [(ToolId::Pen, "pen"), (ToolId::Highlighter, "highlighter")] {
        let mut rig = Rig::new(tool);
        rig.down(50.0, 60.0, NONE);
        assert_eq!(
            rig.up(50.0, 60.0, NONE),
            [add(kind, json!({ "points": [p(50.0, 60.0)] }))]
        );
    }
}

#[test]
fn shift_draws_a_straight_highlighter_line_from_the_first_point() {
    let mut rig = Rig::new(ToolId::Highlighter);
    rig.down(10.0, 10.0, NONE);
    rig.mv(15.0, 30.0, NONE);
    rig.mv(40.0, 25.0, SHIFT);
    rig.mv(80.0, 12.0, SHIFT);
    let straight = Points::new(vec![pt(10.0, 10.0), pt(80.0, 12.0)]).unwrap();
    assert_eq!(
        rig.preview(),
        Some(Shape::Highlighter {
            points: straight,
            style: StrokeStyle::highlighter()
        })
    );
    assert_eq!(
        rig.up(90.0, 12.0, SHIFT),
        [add(
            "highlighter",
            json!({ "points": [p(10.0, 10.0), p(90.0, 12.0)] })
        )]
    );

    // Letting Shift go keeps the straight run and carries on freehand.
    rig.down(10.0, 10.0, NONE);
    rig.mv(50.0, 10.0, SHIFT);
    rig.mv(60.0, 30.0, NONE);
    assert_eq!(
        rig.up(60.0, 30.0, NONE),
        [add(
            "highlighter",
            json!({ "points": [p(10.0, 10.0), p(50.0, 10.0), p(60.0, 30.0)] })
        )]
    );
}

#[test]
fn shift_snaps_a_line_and_an_arrow_to_fifteen_degrees() {
    for (tool, kind) in [(ToolId::Line, "line"), (ToolId::Arrow, "arrow")] {
        let mut rig = Rig::new(tool);
        rig.down(100.0, 100.0, NONE);
        rig.mv(200.0, 110.0, NONE);
        let free = rig.preview().unwrap();
        match (&free, tool) {
            (Shape::Line { end, .. }, ToolId::Line) | (Shape::Arrow { end, .. }, ToolId::Arrow) => {
                assert_eq!(*end, pt(200.0, 110.0))
            }
            other => panic!("unexpected preview {other:?}"),
        }
        // Shift mid-drag re-runs the drag at the same point, snapped.
        rig.run(Input::Modifiers(SHIFT));
        let snapped = snap_angle(pt(100.0, 100.0), pt(200.0, 110.0), ANGLE_STEP_DEGREES);
        assert_eq!(snapped.y(), 100.0);
        let up = rig.up(200.0, 110.0, SHIFT);
        assert_eq!(
            up,
            [add(
                kind,
                json!({ "start": p(100.0, 100.0), "end": p(snapped.x(), snapped.y()) })
            )]
        );
        // Without Shift the end follows the pointer exactly.
        rig.down(0.0, 0.0, NONE);
        assert_eq!(
            rig.up(30.0, 40.0, NONE),
            [add(
                kind,
                json!({ "start": p(0.0, 0.0), "end": p(30.0, 40.0) })
            )]
        );
    }
}

#[test]
fn a_click_with_a_shape_tool_adds_nothing() {
    for tool in [ToolId::Line, ToolId::Arrow, ToolId::Rect, ToolId::Oval] {
        let mut rig = Rig::new(tool);
        rig.down(50.0, 50.0, NONE);
        // Inside the 3 px drag threshold.
        rig.mv(52.0, 51.0, NONE);
        assert_eq!(rig.preview(), None, "{tool:?}");
        assert!(rig.up(52.0, 51.0, NONE).is_empty(), "{tool:?}");
    }
}

#[test]
fn the_preview_uses_the_tool_style_from_the_context() {
    let mut rig = Rig::new(ToolId::Arrow);
    let style = ArrowStyle {
        line: LineStyle {
            width: StrokeWidth::new(9.0).unwrap(),
            ..LineStyle::default()
        },
        ..ArrowStyle::default()
    };
    rig.style = Some(serde_json::to_value(style).unwrap());
    rig.down(10.0, 10.0, NONE);
    rig.mv(90.0, 10.0, NONE);
    assert_eq!(
        rig.preview(),
        Some(Shape::Arrow {
            start: pt(10.0, 10.0),
            end: pt(90.0, 10.0),
            control: None,
            style
        })
    );
    // A style of the wrong kind falls back to the built-in one.
    rig.style = Some(json!({ "nonsense": true }));
    match rig.preview() {
        Some(Shape::Arrow { style, .. }) => assert_eq!(style, ArrowStyle::default()),
        other => panic!("unexpected preview {other:?}"),
    }
}

#[test]
fn rectangles_and_ovals_follow_shift_and_alt() {
    for (tool, kind) in [(ToolId::Rect, "rect"), (ToolId::Oval, "oval")] {
        let cases = [
            (NONE, r(100.0, 100.0, 60.0, 30.0)),
            (SHIFT, r(100.0, 100.0, 60.0, 60.0)),
            (ALT, r(40.0, 70.0, 120.0, 60.0)),
            (SHIFT_ALT, r(40.0, 40.0, 120.0, 120.0)),
        ];
        for (mods, rect) in cases {
            let mut rig = Rig::new(tool);
            rig.down(100.0, 100.0, NONE);
            rig.mv(160.0, 130.0, mods);
            let want: Rect = serde_json::from_value(rect.clone()).unwrap();
            let shown = match rig.preview() {
                Some(Shape::Rect { rect, style }) | Some(Shape::Oval { rect, style }) => {
                    assert_eq!(style, ShapeStyle::default());
                    rect
                }
                other => panic!("unexpected preview {other:?}"),
            };
            assert_eq!(shown, want, "{kind} {mods:?}");
            assert_eq!(
                rig.up(160.0, 130.0, mods),
                [add(kind, json!({ "rect": rect }))],
                "{kind} {mods:?}"
            );
        }
        // Dragging up and left spans the same box.
        let mut rig = Rig::new(tool);
        rig.down(160.0, 130.0, NONE);
        assert_eq!(
            rig.up(100.0, 100.0, NONE),
            [add(kind, json!({ "rect": r(100.0, 100.0, 60.0, 30.0) }))]
        );
        // A flat box adds nothing.
        rig.down(100.0, 100.0, NONE);
        assert!(rig.up(160.0, 100.0, NONE).is_empty());
    }
}

#[test]
fn esc_or_a_tool_switch_mid_drag_drops_the_shape() {
    let mut rig = Rig::new(ToolId::Rect);
    rig.down(10.0, 10.0, NONE);
    rig.mv(80.0, 80.0, NONE);
    assert!(rig.preview().is_some());
    let (cmds, handled) = rig.run(Input::Key {
        key: Key::Escape,
        mods: NONE,
    });
    assert!(cmds.is_empty() && handled);
    assert_eq!(rig.preview(), None);
    // The release that follows belongs to no drag.
    assert!(rig.up(80.0, 80.0, NONE).is_empty());

    rig.down(10.0, 10.0, NONE);
    rig.mv(80.0, 80.0, NONE);
    rig.tool = ToolId::Oval;
    assert!(rig.mv(90.0, 90.0, NONE).is_empty());
    assert_eq!(rig.preview(), None);
    assert!(rig.up(90.0, 90.0, NONE).is_empty());
}

#[test]
fn the_wheel_changes_the_tool_width() {
    let mut rig = Rig::new(ToolId::Pen);
    let set = |tool: &str, width: f64| json!({ "id": "snap.tool.style.set", "params": { "tool": tool, "style": { "width": width } } });
    // 4 px * 1.15 = 4.6, to the half pixel 4.5; 4 / 1.15 = 3.48, to 3.5.
    assert_eq!(rig.wheel(1.0, NONE), (vec![set("pen", 4.5)], true));
    assert_eq!(rig.wheel(-1.0, NONE), (vec![set("pen", 3.5)], true));
    // Ctrl+wheel is the UI's zoom; a horizontal turn is not a size change.
    assert_eq!(rig.wheel(1.0, Modifiers::CTRL), (vec![], false));
    assert_eq!(rig.wheel(0.0, NONE), (vec![], false));
    // It reads the current width from the context, and stops at the limits.
    let mut rig = Rig::new(ToolId::Rect);
    let style = ShapeStyle {
        width: StrokeWidth::new(StrokeWidth::MAX).unwrap(),
        ..ShapeStyle::default()
    };
    rig.style = Some(serde_json::to_value(style).unwrap());
    assert_eq!(rig.wheel(1.0, NONE), (vec![], true));
    assert_eq!(rig.wheel(-1.0, NONE), (vec![set("rect", 445.0)], true));
    // An arrow's width lives in its line; the flat key reaches it.
    let mut rig = Rig::new(ToolId::Arrow);
    assert_eq!(rig.wheel(1.0, NONE), (vec![set("arrow", 4.5)], true));
    let mut rig = Rig::new(ToolId::Highlighter);
    assert_eq!(rig.wheel(1.0, NONE), (vec![set("highlighter", 23.0)], true));
}

#[test]
fn wheel_widths_step_by_at_least_half_a_pixel_and_stay_in_range() {
    assert_eq!(wheel_width(0.5, -1.0), StrokeWidth::MIN);
    assert_eq!(wheel_width(1.0, 1.0), 1.5);
    assert_eq!(wheel_width(1.0, -1.0), 0.5);
    assert_eq!(wheel_width(20.0, 2.0), 26.5);
    assert_eq!(wheel_width(4.0, 1e9), StrokeWidth::MAX);
    assert_eq!(wheel_width(4.0, -1e9), StrokeWidth::MIN);
}

#[test]
fn drawing_works_at_any_zoom() {
    // At 4x the 3 screen px threshold is 0.75 document px.
    let mut rig = Rig::new(ToolId::Line);
    rig.view = View::new(4.0, 0.0, 0.0);
    rig.down(10.0, 10.0, NONE);
    assert_eq!(
        rig.up(11.0, 10.0, NONE),
        [add(
            "line",
            json!({ "start": p(10.0, 10.0), "end": p(11.0, 10.0) })
        )]
    );
}

fn coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        -500.0..900.0f64,
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(-1e300),
        Just(1e300),
    ]
}

fn mods() -> impl Strategy<Value = Modifiers> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(shift, ctrl, alt)| Modifiers {
        shift,
        ctrl,
        alt,
    })
}

#[derive(Debug, Clone)]
enum Ev {
    Down(f64, f64, Modifiers),
    Move(f64, f64, Modifiers),
    Up(f64, f64, Modifiers),
    Mods(Modifiers),
    Esc,
    Wheel(f64),
}

fn event() -> impl Strategy<Value = Ev> {
    prop_oneof![
        (coord(), coord(), mods()).prop_map(|(x, y, m)| Ev::Down(x, y, m)),
        (coord(), coord(), mods()).prop_map(|(x, y, m)| Ev::Move(x, y, m)),
        (coord(), coord(), mods()).prop_map(|(x, y, m)| Ev::Up(x, y, m)),
        mods().prop_map(Ev::Mods),
        Just(Ev::Esc),
        coord().prop_map(Ev::Wheel),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    /// Any event stream leaves every added shape as valid geometry of its kind.
    #[test]
    fn every_added_shape_is_valid_geometry(
        tool in prop::sample::select(DrawKind::ALL.map(|k| k.tool()).to_vec()),
        events in prop::collection::vec(event(), 1..40),
    ) {
        let mut rig = Rig::new(tool);
        for ev in events {
            let cmds = match ev {
                Ev::Down(x, y, m) => rig.down(x, y, m),
                Ev::Move(x, y, m) => rig.mv(x, y, m),
                Ev::Up(x, y, m) => rig.up(x, y, m),
                Ev::Mods(m) => rig.run(Input::Modifiers(m)).0,
                Ev::Esc => rig.run(Input::Key { key: Key::Escape, mods: Modifiers::NONE }).0,
                Ev::Wheel(dy) => rig.wheel(dy, Modifiers::NONE).0,
            };
            let _ = rig.display();
            for c in cmds {
                let params = &c["params"];
                match c["id"].as_str().unwrap() {
                    "snap.annot.add" => {
                        let g = &params["geometry"];
                        prop_assert_eq!(params["kind"].as_str(), Some(tool.as_str()));
                        match tool {
                            ToolId::Pen | ToolId::Highlighter => {
                                let _: Points = serde_json::from_value(g["points"].clone()).unwrap();
                            }
                            ToolId::Line | ToolId::Arrow => {
                                let _: Point = serde_json::from_value(g["start"].clone()).unwrap();
                                let _: Point = serde_json::from_value(g["end"].clone()).unwrap();
                            }
                            _ => {
                                let _: Rect = serde_json::from_value(g["rect"].clone()).unwrap();
                            }
                        }
                    }
                    "snap.tool.style.set" => {
                        let w = params["style"]["width"].as_f64().unwrap();
                        prop_assert!(StrokeWidth::new(w).is_ok());
                    }
                    other => prop_assert!(false, "unexpected command {}", other),
                }
            }
        }
    }
}
