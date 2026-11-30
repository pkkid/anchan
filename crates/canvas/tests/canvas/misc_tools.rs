//! The number, hide and eyedropper tools, driven by synthetic events through a `Controller`
//! built with `tools::factory`, plus the session stand-in the text and crop tests share.
#![cfg(test)]

use serde_json::{Value, json};
use shade_canvas::display::DisplayItem;
use shade_canvas::tools::{self, wheel_size};
use shade_canvas::{
    Button, Command, Context, Controller, DisplayList, Input, Key, Modifiers, Pos, ToolId, View,
};
use shade_core::{AnnotationId, Color, PixelRect, Point, Rect, RgbaImage};
use shade_doc::style::{HideMode, HideStyle, NumberStyle, ShapeStyle, StrokeStyle, TextStyle};
use shade_doc::{Annotation, CropTarget, Document, Op, Shape, Text};

pub(crate) fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

pub(crate) const NONE: Modifiers = Modifiers::NONE;
pub(crate) const SHIFT: Modifiers = Modifiers::SHIFT;
pub(crate) const CTRL: Modifiers = Modifiers::CTRL;

/// A session stand-in: the document, the selection, the tool and its style or options, as
/// the UI keeps them. With `apply` on, it runs the commands the canvas sends the way the
/// engine would (enough of them for these tools), so a test can type and see the document
/// follow.
pub(crate) struct Rig {
    pub doc: Document,
    pub selection: Vec<AnnotationId>,
    pub tool: ToolId,
    pub style: Option<Value>,
    pub view: View,
    pub ctl: Controller,
    pub apply: bool,
    /// Every command sent, as JSON.
    pub sent: Vec<Value>,
}

impl Rig {
    pub fn new(tool: ToolId) -> Rig {
        Rig::with_image(tool, RgbaImage::filled(400, 300, Color::BLACK).unwrap())
    }

    pub fn with_image(tool: ToolId, image: RgbaImage) -> Rig {
        let mut rig = Rig {
            doc: Document::new(image).unwrap(),
            selection: Vec::new(),
            tool,
            style: None,
            view: View::default(),
            ctl: Controller::new(tools::factory),
            apply: true,
            sent: Vec::new(),
        };
        // The controller builds the active tool on its first event.
        rig.run(Input::PointerLeave);
        rig
    }

    pub fn ctx(&self) -> Context<'_> {
        context(
            &self.doc,
            &self.selection,
            self.tool,
            self.view,
            self.style.as_ref(),
        )
    }

    pub fn run(&mut self, input: Input) -> (Vec<Value>, bool) {
        let ctx = context(
            &self.doc,
            &self.selection,
            self.tool,
            self.view,
            self.style.as_ref(),
        );
        let out = self.ctl.handle(&ctx, input);
        for c in &out.commands {
            self.exec(c);
        }
        let json: Vec<Value> = out.commands.iter().map(as_json).collect();
        self.sent.extend(json.iter().cloned());
        (json, out.handled)
    }

    /// Runs one command as the engine would, for the commands these tools send.
    fn exec(&mut self, c: &Command) {
        let p = &c.params;
        match c.id {
            "snap.tool.set" => {
                self.tool = ToolId::from_name(p["tool"].as_str().unwrap()).unwrap();
            }
            "snap.annot.select" => {
                self.selection = serde_json::from_value(p["ids"].clone()).unwrap();
            }
            _ if !self.apply => {}
            "snap.annot.add" => {
                let id = self.doc.next_annotation_id().unwrap();
                let g = &p["geometry"];
                let shape = match p["kind"].as_str().unwrap() {
                    "text" => Shape::Text {
                        origin: serde_json::from_value(g["origin"].clone()).unwrap(),
                        text: Text::new(p["text"].as_str().unwrap()).unwrap(),
                        style: TextStyle::default(),
                    },
                    "number" => Shape::Number {
                        center: serde_json::from_value(g["center"].clone()).unwrap(),
                        style: NumberStyle::default(),
                    },
                    "hide" => Shape::Hide {
                        rect: serde_json::from_value(g["rect"].clone()).unwrap(),
                        style: HideStyle::default(),
                    },
                    other => panic!("the rig does not add {other}"),
                };
                let index = self.doc.annotations().len();
                self.doc
                    .apply(Op::Add {
                        index,
                        annotation: Annotation { id, shape },
                    })
                    .unwrap();
            }
            "snap.annot.update" if p.get("text").is_some() => {
                let ids: Vec<AnnotationId> = serde_json::from_value(p["ids"].clone()).unwrap();
                let mut a = self.doc.annotation(ids[0]).unwrap().clone();
                if let Shape::Text { text, .. } = &mut a.shape {
                    *text = Text::new(p["text"].as_str().unwrap()).unwrap();
                }
                self.doc.apply(Op::Update { annotation: a }).unwrap();
            }
            "snap.annot.delete" => {
                let ids: Vec<AnnotationId> = serde_json::from_value(p["ids"].clone()).unwrap();
                self.selection.retain(|s| !ids.contains(s));
                self.doc.apply(Op::Delete { ids }).unwrap();
            }
            "snap.crop.set" => {
                let target: CropTarget = serde_json::from_value(p["target"].clone()).unwrap();
                let rect: PixelRect = serde_json::from_value(p["rect"].clone()).unwrap();
                self.doc
                    .apply(Op::Crop {
                        target,
                        rect: Some(rect),
                    })
                    .unwrap();
            }
            _ => {}
        }
    }

    pub fn down(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerDown {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
        .0
    }

    pub fn mv(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerMove {
            pos: Pos::new(x, y),
            mods,
        })
        .0
    }

    pub fn up(&mut self, x: f64, y: f64, mods: Modifiers) -> Vec<Value> {
        self.run(Input::PointerUp {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods,
        })
        .0
    }

    pub fn click(&mut self, x: f64, y: f64) -> Vec<Value> {
        let mut out = self.down(x, y, NONE);
        out.extend(self.up(x, y, NONE));
        out
    }

    pub fn drag(&mut self, from: (f64, f64), to: (f64, f64), mods: Modifiers) -> Vec<Value> {
        let mut out = self.down(from.0, from.1, mods);
        out.extend(self.mv(to.0, to.1, mods));
        out.extend(self.up(to.0, to.1, mods));
        out
    }

    pub fn key(&mut self, key: Key, mods: Modifiers) -> (Vec<Value>, bool) {
        self.run(Input::Key { key, mods })
    }

    pub fn typed(&mut self, s: &str) -> Vec<Value> {
        let mut out = Vec::new();
        for c in s.chars() {
            let key = if c == '\n' { Key::Enter } else { Key::Char(c) };
            out.extend(self.key(key, NONE).0);
        }
        out
    }

    pub fn wheel(&mut self, dy: f64) -> (Vec<Value>, bool) {
        self.run(Input::Wheel {
            pos: Pos::new(10.0, 10.0),
            dx: 0.0,
            dy,
            mods: NONE,
        })
    }

    pub fn display(&self) -> DisplayList {
        self.ctl.display(&self.ctx())
    }

    /// The one preview shape in the display list, if any.
    pub fn preview(&self) -> Option<Shape> {
        let list = self.display();
        let mut previews = list.items.iter().filter_map(|i| match i {
            DisplayItem::Preview(s) => Some((**s).clone()),
            _ => None,
        });
        let first = previews.next();
        assert!(previews.next().is_none(), "at most one preview");
        first
    }

    pub fn add_shape(&mut self, shape: Shape) -> AnnotationId {
        let id = self.doc.next_annotation_id().unwrap();
        let index = self.doc.annotations().len();
        self.doc
            .apply(Op::Add {
                index,
                annotation: Annotation { id, shape },
            })
            .unwrap();
        id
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

pub(crate) fn as_json(c: &Command) -> Value {
    json!({ "id": c.id, "params": c.params })
}

pub(crate) fn cmd(id: &str, params: Value) -> Value {
    json!({ "id": id, "params": params })
}

pub(crate) fn p(x: f64, y: f64) -> Value {
    json!({ "x": x, "y": y })
}

pub(crate) fn r(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({ "x": x, "y": y, "width": w, "height": h })
}

fn color(c: Color) -> Value {
    serde_json::to_value(c).unwrap()
}

#[test]
fn the_factory_builds_every_tool() {
    for id in ToolId::ALL {
        assert_eq!(tools::factory(id).id(), id);
    }
}

// Number

#[test]
fn a_number_click_adds_the_next_badge_where_it_is_released() {
    let mut rig = Rig::new(ToolId::Number);
    assert!(rig.down(50.0, 60.0, NONE).is_empty());
    assert!(rig.mv(52.0, 61.0, NONE).is_empty());
    assert!(rig.display().is_empty());
    assert_eq!(
        rig.up(52.0, 61.0, NONE),
        [cmd(
            "snap.annot.add",
            json!({ "kind": "number", "geometry": { "center": p(52.0, 61.0) } })
        )]
    );
    // The next click adds the next badge; the document numbers them.
    rig.click(100.0, 100.0);
    let ids: Vec<AnnotationId> = rig.doc.annotations().iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(rig.doc.number_of(ids[0]), Some(1));
    assert_eq!(rig.doc.number_of(ids[1]), Some(2));
}

#[test]
fn esc_mid_press_places_no_number() {
    let mut rig = Rig::new(ToolId::Number);
    rig.down(50.0, 60.0, NONE);
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert!(rig.up(50.0, 60.0, NONE).is_empty());
    assert!(rig.doc.annotations().is_empty());
}

#[test]
fn the_wheel_sizes_the_number_badge() {
    let mut rig = Rig::new(ToolId::Number);
    let (out, handled) = rig.wheel(1.0);
    assert!(handled);
    let next = wheel_size(32.0, 1.0, 1.0, 2048.0);
    assert_eq!(next, 37.0);
    assert_eq!(
        out,
        [cmd(
            "snap.tool.style.set",
            json!({ "tool": "number", "style": { "size": next } })
        )]
    );
    rig.style = Some(
        json!({ "color": color(Color::BLACK), "text_color": color(Color::WHITE), "size": 2048.0 }),
    );
    let (out, handled) = rig.wheel(1.0);
    assert!(
        out.is_empty() && handled,
        "at the largest size nothing changes"
    );
}

#[test]
fn wheel_size_moves_at_least_a_pixel_and_stays_in_range() {
    assert_eq!(wheel_size(2.0, 1.0, 1.0, 100.0), 3.0);
    assert_eq!(wheel_size(2.0, -1.0, 1.0, 100.0), 1.0);
    assert_eq!(wheel_size(1.0, -5.0, 1.0, 100.0), 1.0);
    assert_eq!(wheel_size(90.0, 3.0, 1.0, 100.0), 100.0);
}

// Hide

#[test]
fn a_hide_drag_previews_the_region_and_adds_it_on_release() {
    let mut rig = Rig::new(ToolId::Hide);
    rig.style = Some(
        json!({ "mode": "redact", "strength": 50.0, "shape": "ellipse", "color": color(Color::BLACK) }),
    );
    rig.down(10.0, 20.0, NONE);
    assert_eq!(rig.preview(), None, "no preview before the drag threshold");
    rig.mv(60.0, 50.0, NONE);
    let Some(Shape::Hide { rect: got, style }) = rig.preview() else {
        panic!("a hide preview");
    };
    assert_eq!(got, rect(10.0, 20.0, 50.0, 30.0));
    assert_eq!(style.mode, HideMode::Redact);
    assert_eq!(
        rig.up(60.0, 50.0, NONE),
        [cmd(
            "snap.annot.add",
            json!({ "kind": "hide", "geometry": { "rect": r(10.0, 20.0, 50.0, 30.0) } })
        )]
    );
    assert_eq!(rig.preview(), None);
}

#[test]
fn hide_shift_squares_and_alt_draws_from_the_center() {
    let mut rig = Rig::new(ToolId::Hide);
    let out = rig.drag((100.0, 100.0), (140.0, 120.0), SHIFT);
    assert_eq!(
        out[0]["params"]["geometry"]["rect"],
        r(100.0, 100.0, 40.0, 40.0)
    );
    let out = rig.drag((100.0, 100.0), (140.0, 120.0), Modifiers::ALT);
    assert_eq!(
        out[0]["params"]["geometry"]["rect"],
        r(60.0, 80.0, 80.0, 40.0)
    );
}

#[test]
fn a_hide_click_or_esc_adds_nothing() {
    let mut rig = Rig::new(ToolId::Hide);
    assert!(rig.drag((10.0, 10.0), (11.0, 11.0), NONE).is_empty());
    rig.down(10.0, 10.0, NONE);
    rig.mv(80.0, 80.0, NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.preview(), None);
    assert!(rig.up(80.0, 80.0, NONE).is_empty());
    assert!(rig.doc.annotations().is_empty());
}

// Eyedropper

fn two_tone() -> RgbaImage {
    // Left half red, right half blue.
    let (w, h) = (20u32, 10u32);
    let mut px = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            px.extend(if x < 10 {
                [200, 10, 20, 255]
            } else {
                [5, 6, 250, 255]
            });
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

#[test]
fn the_eyedropper_picks_into_the_previous_tool_keeping_its_alpha_and_returns() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    let hl = StrokeStyle::highlighter();
    rig.style = Some(json!({ "tool": "highlighter", "style": hl }));
    assert!(rig.down(3.5, 4.0, NONE).is_empty());
    let picked = Color::from_rgba8(200, 10, 20, 255)
        .with_alpha(hl.color.a())
        .unwrap();
    assert_eq!(
        rig.up(3.5, 4.0, NONE),
        [
            cmd(
                "snap.tool.style.set",
                json!({ "tool": "highlighter", "style": { "color": color(picked) } })
            ),
            cmd("snap.tool.set", json!({ "tool": "highlighter" })),
        ]
    );
    assert_eq!(rig.tool, ToolId::Highlighter);
}

#[test]
fn the_eyedropper_without_a_style_uses_the_built_in_alpha() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    rig.style = Some(json!({ "tool": "pen" }));
    let out = rig.click(15.0, 2.0);
    assert_eq!(
        out[0],
        cmd(
            "snap.tool.style.set",
            json!({ "tool": "pen", "style": { "color": color(Color::from_rgba8(5, 6, 250, 255)) } })
        )
    );
}

#[test]
fn the_eyedropper_recolors_the_selection_as_one_step() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    let hl = StrokeStyle::highlighter();
    let a = rig.add_shape(Shape::Highlighter {
        points: shade_doc::Points::new(vec![pt(1.0, 1.0)]).unwrap(),
        style: hl,
    });
    let b = rig.add_shape(Shape::Rect {
        rect: rect(1.0, 1.0, 5.0, 5.0),
        style: ShapeStyle::default(),
    });
    rig.selection = vec![a, b];
    rig.style = Some(json!({ "tool": "select" }));
    let out = rig.click(12.0, 5.0);
    assert_eq!(out.len(), 3);
    let blue = Color::from_rgba8(5, 6, 250, 255);
    let key = out[0]["params"]["coalesce"].clone();
    assert!(key.as_str().unwrap().starts_with("canvas-pick-"));
    assert_eq!(
        out[0],
        cmd(
            "snap.annot.update",
            json!({ "ids": [a], "style": { "color": color(blue.with_alpha(hl.color.a()).unwrap()) }, "coalesce": key })
        )
    );
    assert_eq!(
        out[1],
        cmd(
            "snap.annot.update",
            json!({ "ids": [b], "style": { "color": color(blue) }, "coalesce": key })
        )
    );
    assert_eq!(out[2], cmd("snap.tool.set", json!({ "tool": "select" })));
    // The next pick is its own step.
    rig.tool = ToolId::Eyedropper;
    let again = rig.click(12.0, 5.0);
    assert_ne!(again[0]["params"]["coalesce"], key);
}

#[test]
fn the_eyedropper_off_the_image_or_without_a_target_changes_no_style() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    rig.style = Some(json!({ "tool": "pen" }));
    assert!(rig.click(-1.0, 2.0).is_empty());
    assert!(rig.click(20.0, 2.0).is_empty());
    assert!(rig.click(3.0, 10.0).is_empty());
    // No target: nothing to pick into, and it stays the eyedropper.
    rig.style = None;
    assert!(rig.click(3.0, 3.0).is_empty());
    // A target that draws nothing: only the switch back.
    rig.style = Some(json!({ "tool": "crop" }));
    assert_eq!(
        rig.click(3.0, 3.0),
        [cmd("snap.tool.set", json!({ "tool": "crop" }))]
    );
    // Esc during the press picks nothing.
    rig.tool = ToolId::Eyedropper;
    rig.style = Some(json!({ "tool": "pen" }));
    rig.down(3.0, 3.0, NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.up(3.0, 3.0, NONE).is_empty());
}

#[test]
fn ctrl_is_left_to_the_ui() {
    let mut rig = Rig::new(ToolId::Number);
    let (out, handled) = rig.key(Key::Char('z'), CTRL);
    assert!(out.is_empty() && !handled);
}
