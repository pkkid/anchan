//! The canvas over the Snap image: selection outlines and handles, guides, the crop dim and the
//! shape being drawn, and the pointer and key input that becomes `canvas` gestures and
//! commands.
//!
//! [`show`] runs right after [`super::stage::show`] in the same stage area, with the
//! [`StageView`] it filled. Each egui event becomes one `shade_canvas` [`Input`] in document
//! coordinates (through [`StageView::map`]); the controller sees a [`Context`] built fresh from
//! the session for that event, and its commands run through [`Cx::run`] before the next event,
//! so a drag sees its own edits. Then the controller's display list is drawn on top.
//!
//! - A press on the stage (not on the OSD or a popover) starts a gesture; its moves and release
//!   go to the canvas wherever the pointer is, until the release.
//! - Keys reach the canvas when no text field has focus and the keymap did not take them
//!   (Delete, Esc, the tool letters). A key the canvas handled is taken out of the input.
//! - The wheel without Ctrl goes to the canvas (tool size); Ctrl+wheel is the stage's zoom.
//! - With the text tool, characters come from egui's text events (shifted by the layout, with
//!   spaces and punctuation), not its key presses; Ctrl shortcuts still come from the keys.
//!
//! For the tools that draw nothing, [`Context::style`] carries their options instead of a
//! style: the crop gets [`CropSetup`] (its target, aspect, the export's box for the image target
//! and window edges), and the eyedropper gets the tool active before it and that tool's style.
//! The renderer draws the text being edited ([`DisplayItem::TextEdit`]) as part of the
//! document; the overlay lays it out again with egui's fonts (the same Adwaita faces and line
//! height) only to place its selection and caret.

use egui::text::{CCursor, LayoutJob};
use egui::{
    Align, Color32, CornerRadius, Event, FontFamily, FontId, ImeEvent, Key as EKey, MouseWheelUnit,
    PointerButton, Pos2, Rect, Shape, Stroke, StrokeKind, TextFormat, Ui, Vec2, pos2,
};
use serde_json::{Value, json};
use shade_canvas::display::{GuideKind, OutlinePath, OutlineRole, TextEdit};
use shade_canvas::{
    Button, Context, Controller, DisplayItem, Input, Key, Modifiers, Output, ToolId, View, tools,
};
use shade_core::{Color, Point};
use shade_doc::style::TextAlign;
use shade_doc::{Aspect, CropTarget, Shape as DocShape};
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::on_fill;

use super::stage::{DocMap, StageView};
use crate::dispatch::Cx;

/// How dark the crop dims what it cuts off (docs/ux-guidelines.md §7, Crop: 65% black).
const CROP_DIM: f32 = 0.65;
/// Handles are 10 screen px across (docs/ux-guidelines.md §5, Handles).
const HANDLE_RADIUS: f32 = 5.0;
/// One wheel line is one canvas step; pixel wheels give this many points per step.
const POINTS_PER_STEP: f32 = 50.0;
/// The text caret's width, in points.
const CARET_WIDTH: f32 = 1.5;
/// The renderer's line height, as a multiple of the font size (`shade_render::text`).
const LINE_HEIGHT: f32 = 1.25;
/// How strongly the accent tints selected text.
const SELECTION_TINT: f32 = 0.4;

/// The crop tool's options (`shade_canvas::tools::CropOptions`), kept by the stage.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CropSetup {
    /// What to crop: the screenshot (`None` or `shot`) or the whole export (`image`).
    pub target: Option<CropTarget>,
    /// An aspect preset; `None` is free.
    pub aspect: Option<Aspect>,
    /// The export's box in document coordinates, for the image target
    /// ([`super::stage::export_area`]).
    pub area: Option<shade_core::Rect>,
    /// Window bounds in document coordinates to snap to.
    pub windows: Vec<shade_core::Rect>,
}

impl CropSetup {
    /// The options as the crop tool reads them from [`Context::style`].
    pub fn to_json(&self) -> Value {
        json!({
            "target": self.target,
            "aspect": self.aspect,
            "area": self.area,
            "windows": self.windows,
        })
    }
}

/// The canvas controller and the input state around it.
pub struct Canvas {
    controller: Controller,
    /// A primary press on the stage is held: every move goes to the canvas until its release.
    pressed: bool,
    /// The modifiers the canvas last saw.
    mods: Modifiers,
    /// The active tool the canvas last saw.
    seen: Option<ToolId>,
    /// The tool active before the current one (never the eyedropper): what the eyedropper
    /// picks for and returns to.
    previous: Option<ToolId>,
    /// The crop tool's options.
    pub crop: CropSetup,
    /// A primary press of the Select tool was released on the canvas since the last
    /// [`Canvas::take_released`].
    released: bool,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas {
            controller: Controller::new(tools::factory),
            pressed: false,
            mods: Modifiers::NONE,
            seen: None,
            previous: None,
            crop: CropSetup::default(),
            released: false,
        }
    }
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas")
            .field("tool", &self.controller.tool())
            .field("dragging", &self.controller.dragging())
            .field("pressed", &self.pressed)
            .field("previous", &self.previous)
            .field("crop", &self.crop)
            .finish_non_exhaustive()
    }
}

impl Canvas {
    /// Whether a Select tool click or drag ended since the last call (see [`super::SnapScreen`]).
    pub fn take_released(&mut self) -> bool {
        std::mem::take(&mut self.released)
    }

    /// Sends `input` to the controller against the session as it is now, then runs its
    /// commands. Returns whether the canvas used it.
    pub fn send(&mut self, cx: &mut Cx, map: Option<DocMap>, input: Input) -> bool {
        let view = map.map_or_else(View::default, |m| View::new(m.zoom(), 0.0, 0.0));
        let (tool, style) = self.options(cx);
        let controller = &mut self.controller;
        let Some(out) = with_context(cx, view, tool, style.as_ref(), |ctx| {
            controller.handle(ctx, input)
        }) else {
            return false;
        };
        run(cx, &out);
        out.handled
    }

    /// The crop's Apply: Enter, as the crop tool takes it (docs/ux-guidelines.md §7, Crop).
    pub fn apply_crop(&mut self, cx: &mut Cx, map: Option<DocMap>) {
        let _ = self.send(
            cx,
            map,
            Input::Key {
                key: Key::Enter,
                mods: Modifiers::NONE,
            },
        );
    }
}

impl Canvas {
    /// The active tool and what its [`Context::style`] carries: the style the settings hold
    /// for a drawing tool, the crop's options, or the eyedropper's (the previous tool and its
    /// style). Notes a tool switch from anywhere (the rail, a key, the eyedropper itself).
    fn options(&mut self, cx: &Cx) -> (ToolId, Option<Value>) {
        let tool = active_tool(cx);
        if self.seen != Some(tool) {
            if let Some(old) = self.seen.filter(|t| *t != ToolId::Eyedropper) {
                self.previous = Some(old);
            }
            self.seen = Some(tool);
        }
        let style = match tool {
            ToolId::Crop => Some(self.crop.to_json()),
            ToolId::Eyedropper => self
                .previous
                .map(|p| json!({ "tool": p.as_str(), "style": tool_style(cx, p) })),
            other => tool_style(cx, other),
        };
        (tool, style)
    }
}

/// The active tool (`snap.tool`).
fn active_tool(cx: &Cx) -> ToolId {
    cx.session()
        .settings()
        .get("snap.tool")
        .ok()
        .and_then(|v| v.as_str().and_then(ToolId::from_name))
        .unwrap_or(ToolId::Select)
}

/// The style the settings hold for `tool` (`snap.style.<tool>`), if it has one.
fn tool_style(cx: &Cx, tool: ToolId) -> Option<Value> {
    cx.session()
        .settings()
        .get(&format!("snap.style.{}", tool.as_str()))
        .ok()
}

/// Runs `f` on a canvas context built from the session (the document and the selection) with
/// the active `tool` and its `style`. `None` with no document.
fn with_context<R>(
    cx: &Cx,
    view: View,
    tool: ToolId,
    style: Option<&Value>,
    f: impl FnOnce(&Context<'_>) -> R,
) -> Option<R> {
    let session = cx.session();
    let doc = session.snap().document()?;
    let selection = session.snap().selection();
    let mut ctx = Context::new(doc, &selection, tool).with_view(view);
    if let Some(style) = style {
        ctx = ctx.with_style(style);
    }
    Some(f(&ctx))
}

/// Runs a canvas output's commands in order. A refused one is a toast, like any command.
fn run(cx: &mut Cx, out: &Output) {
    for command in &out.commands {
        let _ = cx.run(command.id, command.params.clone());
    }
}

/// Draws the canvas overlays and routes their input.
pub fn show(ui: &mut Ui, cx: &mut Cx, view: &mut StageView) {
    let Some(map) = view.map else {
        return;
    };
    let stage = ui.max_rect();
    view.canvas.crop.area = super::stage::export_area(cx);
    route_input(ui, cx, view, map, stage);
    let view_zoom = View::new(map.zoom(), 0.0, 0.0);
    let (tool, style) = view.canvas.options(cx);
    let controller = &view.canvas.controller;
    let list = with_context(cx, view_zoom, tool, style.as_ref(), |ctx| {
        controller.display(ctx)
    });
    if let Some(list) = list {
        let painter = ui.painter_at(stage);
        for item in &list.items {
            draw(&painter, &cx.tokens, &map, item);
        }
    }
}

/// The canvas modifiers of egui's.
fn mods_of(m: egui::Modifiers) -> Modifiers {
    Modifiers {
        shift: m.shift,
        ctrl: m.ctrl || m.mac_cmd,
        alt: m.alt,
    }
}

fn button_of(b: PointerButton) -> Option<Button> {
    match b {
        PointerButton::Primary => Some(Button::Primary),
        PointerButton::Secondary => Some(Button::Secondary),
        PointerButton::Middle => Some(Button::Middle),
        _ => None,
    }
}

fn key_of(key: EKey) -> Option<Key> {
    Some(match key {
        EKey::Escape => Key::Escape,
        EKey::Enter => Key::Enter,
        EKey::Delete => Key::Delete,
        EKey::Backspace => Key::Backspace,
        EKey::Tab => Key::Tab,
        EKey::ArrowLeft => Key::Left,
        EKey::ArrowRight => Key::Right,
        EKey::ArrowUp => Key::Up,
        EKey::ArrowDown => Key::Down,
        other => {
            let name = other.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => Key::Char(c.to_ascii_lowercase()),
                _ => return None,
            }
        }
    })
}

/// Turns this frame's egui events into canvas input (see the module docs).
fn route_input(ui: &Ui, cx: &mut Cx, view: &mut StageView, map: DocMap, stage: Rect) {
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
    let on_stage = |p: Pos2| stage.contains(p) && ctx.layer_id_at(p) == Some(layer);
    let doc = |p: Pos2| map.to_doc(p);
    let typing = ctx.text_edit_focused();

    let mods = mods_of(mods);
    if mods != view.canvas.mods {
        view.canvas.mods = mods;
        let _ = view.canvas.send(cx, Some(map), Input::Modifiers(mods));
    }

    let mut taken: Vec<(egui::Modifiers, EKey)> = Vec::new();
    for event in events {
        match event {
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } => {
                let Some(b) = button_of(button) else { continue };
                let mods = mods_of(modifiers);
                // The middle button pans the stage. Only a primary press is captured (the
                // canvas drags with it alone); others reach the canvas on the stage only.
                let primary = button == PointerButton::Primary;
                if button == PointerButton::Middle {
                    continue;
                }
                if pressed {
                    if !on_stage(pos) {
                        continue;
                    }
                    if primary {
                        view.canvas.pressed = true;
                    }
                    let input = Input::PointerDown {
                        pos: doc(pos),
                        button: b,
                        mods,
                    };
                    let _ = view.canvas.send(cx, Some(map), input);
                } else if (primary && view.canvas.pressed) || (!primary && on_stage(pos)) {
                    if primary {
                        view.canvas.pressed = false;
                        view.canvas.released = active_tool(cx) == ToolId::Select;
                    }
                    let input = Input::PointerUp {
                        pos: doc(pos),
                        button: b,
                        mods,
                    };
                    let _ = view.canvas.send(cx, Some(map), input);
                }
            }
            Event::PointerMoved(pos) => {
                if view.canvas.pressed || on_stage(pos) {
                    let input = Input::PointerMove {
                        pos: doc(pos),
                        mods,
                    };
                    let _ = view.canvas.send(cx, Some(map), input);
                } else {
                    let _ = view.canvas.send(cx, Some(map), Input::PointerLeave);
                }
            }
            Event::PointerGone => {
                if !view.canvas.pressed {
                    let _ = view.canvas.send(cx, Some(map), Input::PointerLeave);
                }
            }
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } => {
                let mods = mods_of(modifiers);
                let pointer = ctx.input(|i| i.pointer.hover_pos());
                let Some(pos) = pointer.filter(|p| on_stage(*p)) else {
                    continue;
                };
                if mods.ctrl {
                    continue;
                }
                let steps = match unit {
                    MouseWheelUnit::Point => delta / POINTS_PER_STEP,
                    _ => delta,
                };
                let input = Input::Wheel {
                    pos: doc(pos),
                    dx: f64::from(steps.x),
                    dy: f64::from(steps.y),
                    mods,
                };
                let _ = view.canvas.send(cx, Some(map), input);
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !typing => {
                let Some(k) = key_of(key) else { continue };
                // The text tool takes characters from the text events, shifted, composed and
                // with punctuation; only its Ctrl shortcuts come from the keys (Ctrl+Alt is
                // AltGr on some layouts, which types text).
                if matches!(k, Key::Char(_))
                    && !((modifiers.ctrl || modifiers.mac_cmd) && !modifiers.alt)
                    && active_tool(cx) == ToolId::Text
                {
                    continue;
                }
                let input = Input::Key {
                    key: k,
                    mods: mods_of(modifiers),
                };
                if view.canvas.send(cx, Some(map), input) {
                    taken.push((modifiers, key));
                }
            }
            Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) if !typing => {
                if active_tool(cx) != ToolId::Text {
                    continue;
                }
                // Shift is part of the character; Ctrl shortcuts arrive as keys.
                let mods = Modifiers {
                    shift: mods.shift,
                    ctrl: false,
                    alt: false,
                };
                for c in text.chars().filter(|c| !c.is_control()) {
                    let input = Input::Key {
                        key: Key::Char(c),
                        mods,
                    };
                    let _ = view.canvas.send(cx, Some(map), input);
                }
            }
            _ => {}
        }
    }
    if !taken.is_empty() {
        ctx.input_mut(|i| {
            for (m, k) in taken {
                i.consume_key(m, k);
            }
        });
    }
}

/// An egui color of a document color.
fn color32(c: Color) -> Color32 {
    let [r, g, b, a] = c.to_rgba8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Draws one display item.
fn draw(painter: &egui::Painter, t: &Tokens, map: &DocMap, item: &DisplayItem) {
    let accent = t.colors.accent_bg;
    match item {
        DisplayItem::Outline(o) => {
            let points: Vec<Pos2> = match &o.path {
                OutlinePath::Rect(r) => {
                    let s = map.rect(*r);
                    vec![
                        s.left_top(),
                        s.right_top(),
                        s.right_bottom(),
                        s.left_bottom(),
                        s.left_top(),
                    ]
                }
                OutlinePath::Polyline(ps) => ps.iter().map(|p| map.to_screen(*p)).collect(),
            };
            match o.role {
                OutlineRole::Selection => {
                    painter.extend(Shape::dashed_line(
                        &points,
                        Stroke::new(1.5, accent),
                        6.0,
                        4.0,
                    ));
                }
                OutlineRole::Hover => {
                    painter.add(Shape::line(points, Stroke::new(1.0, accent)));
                }
                OutlineRole::Marquee => {
                    if let OutlinePath::Rect(r) = &o.path {
                        painter.rect_filled(map.rect(*r), 0.0, accent.gamma_multiply(0.12));
                    }
                    painter.add(Shape::line(points, Stroke::new(1.0, accent)));
                }
            }
        }
        DisplayItem::Handle(h) => {
            let c = map.to_screen(h.pos);
            if h.special {
                painter.circle(c, HANDLE_RADIUS, accent, Stroke::new(1.5, on_fill(t)));
            } else {
                painter.circle(c, HANDLE_RADIUS, on_fill(t), Stroke::new(1.5, accent));
            }
        }
        DisplayItem::Guide(g) => {
            let stroke = match g.kind {
                GuideKind::Snap => Stroke::new(1.0, accent),
                GuideKind::Thirds => Stroke::new(1.0, on_fill(t).gamma_multiply(0.5)),
            };
            painter.line_segment([map.to_screen(g.from), map.to_screen(g.to)], stroke);
        }
        DisplayItem::CropDim { bounds, keep } => crop_dim(painter, t, map, *bounds, *keep),
        DisplayItem::Preview(shape) => preview(painter, t, map, shape),
        DisplayItem::TextEdit(edit) => text_edit(painter, t, map, edit),
    }
}

/// The egui layout of the text being edited, at `zoom` points per document pixel.
pub fn text_layout(edit: &TextEdit, zoom: f32) -> LayoutJob {
    let style = &edit.style;
    let size = (style.size.get() as f32 * zoom).clamp(1.0, 2048.0);
    // The renderer's rule for a monospace face.
    let name = style.font.as_str().trim().to_ascii_lowercase();
    let family = if name == "mono" || name == "monospace" || name == "adwaita mono" {
        FontFamily::Monospace
    } else if style.bold {
        shade_ui_kit::fonts::bold()
    } else {
        FontFamily::Proportional
    };
    let mut job = LayoutJob::single_section(
        edit.text.clone(),
        TextFormat {
            font_id: FontId::new(size, family),
            color: color32(style.color),
            italics: style.italic,
            line_height: Some(size * LINE_HEIGHT),
            ..TextFormat::default()
        },
    );
    job.halign = match style.align {
        TextAlign::Left => Align::LEFT,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::RIGHT,
    };
    job
}

/// The char index of byte offset `byte` in `text` (clamped to a boundary at or before it).
fn char_index(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(i, _)| *i < byte).count()
}

/// Draws the selection and caret of the text being edited; the render shows the text.
fn text_edit(painter: &egui::Painter, t: &Tokens, map: &DocMap, edit: &TextEdit) {
    let galley = painter.layout_job(text_layout(edit, map.zoom() as f32));
    // The galley's left edge sits on the origin, whatever the alignment.
    let pos = map.to_screen(edit.origin) - galley.rect.min.to_vec2();
    let caret = char_index(&edit.text, edit.caret);
    let anchor = char_index(&edit.text, edit.anchor);
    let fill = t.colors.accent_bg.gamma_multiply(SELECTION_TINT);
    for i in caret.min(anchor)..caret.max(anchor) {
        let (a, b) = (
            galley.pos_from_cursor(CCursor::new(i)),
            galley.pos_from_cursor(CCursor::new(i + 1)),
        );
        // A line break moves to the next row; it has no glyph to tint.
        if (a.min.y - b.min.y).abs() < f32::EPSILON && b.min.x > a.min.x {
            let r = Rect::from_min_max(pos2(a.min.x, a.min.y), pos2(b.min.x, a.max.y));
            painter.rect_filled(r.translate(pos.to_vec2()), 0.0, fill);
        }
    }
    let color = color32(edit.style.color);
    let at = galley
        .pos_from_cursor(CCursor::new(caret))
        .translate(pos.to_vec2());
    painter.line_segment(
        [at.center_top(), at.center_bottom()],
        Stroke::new(CARET_WIDTH, color),
    );
}

/// Dims `bounds` outside `keep` and draws corner brackets on `keep`.
fn crop_dim(
    painter: &egui::Painter,
    t: &Tokens,
    map: &DocMap,
    bounds: shade_core::Rect,
    keep: shade_core::Rect,
) {
    let outer = map.rect(bounds);
    let inner = map.rect(keep).intersect(outer);
    let dim = Color32::BLACK.gamma_multiply(CROP_DIM);
    for r in [
        Rect::from_min_max(outer.min, pos2(outer.max.x, inner.min.y)),
        Rect::from_min_max(pos2(outer.min.x, inner.max.y), outer.max),
        Rect::from_min_max(
            pos2(outer.min.x, inner.min.y),
            pos2(inner.min.x, inner.max.y),
        ),
        Rect::from_min_max(
            pos2(inner.max.x, inner.min.y),
            pos2(outer.max.x, inner.max.y),
        ),
    ] {
        if r.is_positive() {
            painter.rect_filled(r, 0.0, dim);
        }
    }
    let arm = 16.0_f32.min(inner.width() / 2.0).min(inner.height() / 2.0);
    let stroke = Stroke::new(3.0, on_fill(t));
    for (corner, dx, dy) in [
        (inner.left_top(), 1.0, 1.0),
        (inner.right_top(), -1.0, 1.0),
        (inner.left_bottom(), 1.0, -1.0),
        (inner.right_bottom(), -1.0, -1.0),
    ] {
        painter.add(Shape::line(
            vec![
                corner + Vec2::new(dx * arm, 0.0),
                corner,
                corner + Vec2::new(0.0, dy * arm),
            ],
            stroke,
        ));
    }
}

/// Draws the shape being drawn, before it is in the document. The committed annotation is
/// drawn by the renderer; this is a close sketch of it in its color and width.
fn preview(painter: &egui::Painter, t: &Tokens, map: &DocMap, shape: &DocShape) {
    let z = map.zoom() as f32;
    let poly = |ps: &[Point]| -> Vec<Pos2> { ps.iter().map(|p| map.to_screen(*p)).collect() };
    match shape {
        DocShape::Pen { points, style } => {
            let stroke = Stroke::new(style.width.get() as f32 * z, color32(style.color));
            painter.add(Shape::line(poly(points.as_slice()), stroke));
        }
        DocShape::Highlighter { points, style } => {
            let color = color32(style.color).gamma_multiply(0.5);
            let stroke = Stroke::new(style.width.get() as f32 * z, color);
            painter.add(Shape::line(poly(points.as_slice()), stroke));
        }
        DocShape::Line { start, end, style } => {
            let stroke = Stroke::new(style.width.get() as f32 * z, color32(style.color));
            painter.line_segment([map.to_screen(*start), map.to_screen(*end)], stroke);
        }
        DocShape::Arrow {
            start,
            end,
            control,
            style,
        } => {
            let path = shade_canvas::hit::arrow_path(*start, *end, *control, style.path);
            let width = style.line.width.get() as f32 * z;
            let color = color32(style.line.color);
            let points = poly(&path);
            painter.add(Shape::line(points.clone(), Stroke::new(width, color)));
            if let [.., before, tip] = points.as_slice() {
                let dir = (*tip - *before).normalized();
                let side = dir.rot90();
                let len = (width * 3.0).max(8.0);
                let back = *tip - dir * len;
                painter.add(Shape::convex_polygon(
                    vec![*tip, back + side * len * 0.5, back - side * len * 0.5],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        DocShape::Rect { rect, style } => {
            let r = map.rect(*rect);
            let radius =
                CornerRadius::same((style.radius.get() as f32 * z).clamp(0.0, 255.0) as u8);
            if let Some(fill) = style.fill {
                painter.rect_filled(r, radius, color32(fill));
            }
            let stroke = Stroke::new(style.width.get() as f32 * z, color32(style.color));
            painter.rect_stroke(r, radius, stroke, StrokeKind::Middle);
        }
        DocShape::Oval { rect, style } => {
            let r = map.rect(*rect);
            let fill = style.fill.map_or(Color32::TRANSPARENT, color32);
            let stroke = Stroke::new(style.width.get() as f32 * z, color32(style.color));
            painter.add(Shape::ellipse_filled(r.center(), r.size() / 2.0, fill));
            painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, stroke));
        }
        other => {
            // Text, numbers and hides: their box, until their tools land (M3.14).
            let r = map.rect(shade_canvas::hit::bounds(
                other,
                &shade_canvas::hit::Estimate,
            ));
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, t.colors.accent_bg),
                StrokeKind::Middle,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_editing_keys_map_onto_canvas_keys() {
        assert_eq!(key_of(EKey::V), Some(Key::Char('v')));
        assert_eq!(key_of(EKey::Delete), Some(Key::Delete));
        assert_eq!(key_of(EKey::Escape), Some(Key::Escape));
        assert_eq!(key_of(EKey::F1), None);
    }

    #[test]
    fn byte_offsets_become_char_indices() {
        let text = "aé\nb";
        assert_eq!(char_index(text, 0), 0);
        assert_eq!(char_index(text, 1), 1);
        assert_eq!(char_index(text, 3), 2, "é is two bytes");
        assert_eq!(char_index(text, text.len()), 4);
        assert_eq!(char_index(text, 99), 4);
    }

    #[test]
    fn the_crop_setup_is_what_the_crop_tool_reads() {
        let setup = CropSetup {
            target: Some(CropTarget::Image),
            aspect: Some(Aspect::Ratio {
                width: 16,
                height: 9,
            }),
            area: shade_core::Rect::new(-10.0, -5.0, 340.0, 210.0).ok(),
            windows: vec![shade_core::Rect::new(1.0, 2.0, 3.0, 4.0).unwrap()],
        };
        let back: tools::CropOptions = serde_json::from_value(setup.to_json()).unwrap();
        assert_eq!(back.target, setup.target);
        assert_eq!(back.aspect, setup.aspect);
        assert_eq!(back.area, setup.area);
        assert_eq!(back.windows, setup.windows);
        let none: tools::CropOptions =
            serde_json::from_value(CropSetup::default().to_json()).unwrap();
        assert!(none.target.is_none() && none.area.is_none());
    }

    #[test]
    fn the_map_goes_both_ways_through_a_quarter_turn() {
        // A quarter turn clockwise, 2 points per pixel, moved by (100, 50).
        let map = DocMap([0.0, 2.0, -2.0, 0.0, 100.0, 50.0]);
        let p = Point::new(3.0, 4.0).unwrap();
        let s = map.to_screen(p);
        assert_eq!(s, pos2(92.0, 56.0));
        let back = map.to_doc(s);
        assert!((back.x - 3.0).abs() < 1e-9 && (back.y - 4.0).abs() < 1e-9);
        assert!((map.zoom() - 2.0).abs() < 1e-12);
        let singular = DocMap([0.0; 6]).to_doc(pos2(1.0, 1.0));
        assert!(!singular.x.is_finite(), "the canvas drops it");
    }
}
