//! The session stand-in and fixtures the tool tests share.
#![cfg(test)]

use std::sync::LazyLock;

use anchan_canvas::display::{DisplayItem, Outline, OutlineRole};
use anchan_canvas::tools;
use anchan_canvas::{
    Button, Command, Context, Controller, DisplayList, Input, Key, Modifiers, Pos, ToolId, View,
};
use anchan_core::{AnnotationId, Color, PixelRect, Point, Rect, RgbaImage};
use anchan_doc::style::{HideStyle, NumberStyle, ShapeStyle, TextStyle};
use anchan_doc::{Annotation, CropTarget, Document, Op, Shape, Text};
use serde_json::{Value, json};

pub(crate) fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

pub(crate) fn id(n: u64) -> AnnotationId {
    AnnotationId::new(n).unwrap()
}

/// The default rectangle style with a white fill.
pub(crate) fn filled() -> ShapeStyle {
    ShapeStyle {
        fill: Some(Color::WHITE),
        ..ShapeStyle::default()
    }
}

pub(crate) const NONE: Modifiers = Modifiers::NONE;
pub(crate) const SHIFT: Modifiers = Modifiers::SHIFT;
pub(crate) const CTRL: Modifiers = Modifiers::CTRL;
pub(crate) const ALT: Modifiers = Modifiers::ALT;

/// The empty 400 x 300 document a rig starts from, made once: making one encodes its image.
pub(crate) static BLANK: LazyLock<Document> =
    LazyLock::new(|| Document::new(RgbaImage::filled(400, 300, Color::BLACK).unwrap()).unwrap());

/// `doc` with `shapes` added, ids from 1, bottom to top.
pub(crate) fn with_shapes(mut doc: Document, shapes: Vec<Shape>) -> Document {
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

/// A 400 x 300 document holding `shapes`, ids from 1, bottom to top.
pub(crate) fn doc_of(shapes: Vec<Shape>) -> Document {
    with_shapes(BLANK.clone(), shapes)
}

/// A session stand-in: the document, the selection, the tool and its style or options, as
/// the UI keeps them. It always applies `snap.tool.set` and `snap.annot.select`; with `apply`
/// on, it also runs the document edits the canvas sends the way the engine would (enough of
/// them for these tools), so a test can type and see the document follow.
pub(crate) struct Rig {
    pub doc: Document,
    pub selection: Vec<AnnotationId>,
    pub tool: ToolId,
    pub style: Option<Value>,
    pub view: View,
    pub ctl: Controller,
    pub apply: bool,
    /// Refuse `snap.annot.move`, as the engine refuses a move off the coordinate space.
    pub refuse_moves: bool,
}

impl Rig {
    /// A rig on the blank document.
    pub fn new(tool: ToolId) -> Rig {
        Rig::on(tool, BLANK.clone())
    }

    /// A rig on a document of `image`.
    pub fn with_image(tool: ToolId, image: RgbaImage) -> Rig {
        Rig::on(tool, Document::new(image).unwrap())
    }

    /// A rig that applies no document edits, for tools whose adds it cannot build.
    pub fn dry(tool: ToolId) -> Rig {
        Rig {
            apply: false,
            ..Rig::new(tool)
        }
    }

    /// A rig on `doc`.
    pub fn on(tool: ToolId, doc: Document) -> Rig {
        let mut rig = Rig {
            doc,
            selection: Vec::new(),
            tool,
            style: None,
            view: View::default(),
            ctl: Controller::new(tools::factory),
            apply: true,
            refuse_moves: false,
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
        (out.commands.iter().map(as_json).collect(), out.handled)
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
            "snap.annot.move" if !self.refuse_moves => {
                self.doc
                    .apply(Op::Move {
                        ids: serde_json::from_value(p["ids"].clone()).unwrap(),
                        dx: p["dx"].as_f64().unwrap(),
                        dy: p["dy"].as_f64().unwrap(),
                    })
                    .unwrap();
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

    pub fn wheel(&mut self, dy: f64, mods: Modifiers) -> (Vec<Value>, bool) {
        self.run(Input::Wheel {
            pos: Pos::new(10.0, 10.0),
            dx: 0.0,
            dy,
            mods,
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

    /// The outlines in the display list with `role`.
    pub fn outlines(&self, role: OutlineRole) -> Vec<Outline> {
        self.display()
            .items
            .into_iter()
            .filter_map(|i| match i {
                DisplayItem::Outline(o) if o.role == role => Some(o),
                _ => None,
            })
            .collect()
    }

    /// The selected ids, as numbers.
    pub fn ids(&self) -> Vec<u64> {
        self.selection.iter().map(|i| i.get()).collect()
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
