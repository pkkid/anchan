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

use egui::{
    Color32, CornerRadius, Event, Key as EKey, MouseWheelUnit, PointerButton, Pos2, Rect, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2,
};
use shade_canvas::display::{GuideKind, OutlinePath, OutlineRole};
use shade_canvas::{
    Button, Context, Controller, DisplayItem, Input, Key, Modifiers, Output, ToolId, View, tools,
};
use shade_core::{Color, Point};
use shade_doc::Shape as DocShape;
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

/// The canvas controller and the input state around it.
pub struct Canvas {
    controller: Controller,
    /// A primary press on the stage is held: every move goes to the canvas until its release.
    pressed: bool,
    /// The modifiers the canvas last saw.
    mods: Modifiers,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas {
            controller: Controller::new(tools::factory),
            pressed: false,
            mods: Modifiers::NONE,
        }
    }
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas")
            .field("tool", &self.controller.tool())
            .field("dragging", &self.controller.dragging())
            .field("pressed", &self.pressed)
            .finish_non_exhaustive()
    }
}

impl Canvas {
    /// Sends `input` to the controller against the session as it is now, then runs its
    /// commands. Returns whether the canvas used it.
    pub fn send(&mut self, cx: &mut Cx, map: Option<DocMap>, input: Input) -> bool {
        let view = map.map_or_else(View::default, |m| View::new(m.zoom(), 0.0, 0.0));
        let Some(out) = with_context(cx, view, |ctx| self.controller.handle(ctx, input)) else {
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

/// Runs `f` on a canvas context built from the session: the document, the selection, the
/// active tool and its style. `None` with no document.
fn with_context<R>(cx: &Cx, view: View, f: impl FnOnce(&Context<'_>) -> R) -> Option<R> {
    let session = cx.session();
    let doc = session.snap().document()?;
    let selection = session.snap().selection();
    let tool = session
        .settings()
        .get("snap.tool")
        .ok()
        .and_then(|v| v.as_str().and_then(ToolId::from_name))
        .unwrap_or(ToolId::Select);
    let style = session
        .settings()
        .get(&format!("snap.style.{}", tool.as_str()))
        .ok();
    let mut ctx = Context::new(doc, &selection, tool).with_view(view);
    if let Some(style) = &style {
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
    route_input(ui, cx, view, map, stage);
    let view_zoom = View::new(map.zoom(), 0.0, 0.0);
    let canvas = &view.canvas;
    let list = with_context(cx, view_zoom, |ctx| canvas.controller.display(ctx));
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
                let input = Input::Key {
                    key: k,
                    mods: mods_of(modifiers),
                };
                if view.canvas.send(cx, Some(map), input) {
                    taken.push((modifiers, key));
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
        // The text caret and selection need the UI's text layout; not drawn yet.
        DisplayItem::TextEdit(_) => {}
    }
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
