//! The select tool: pick annotations, move them, and resize one from its handles.
//!
//! - **Click** an annotation to select it alone; click empty canvas to clear the selection.
//!   Clicking one of several selected annotations keeps the group for a drag, and selects
//!   just that one when released without moving.
//! - **Ctrl-click** adds an annotation to the selection, or takes it out.
//! - **Drag a box** from empty canvas to select every annotation whose bounds it meets; with
//!   Ctrl it adds them to the selection.
//! - **Drag** a selected annotation (or the group) to move it: `snap.annot.move` with the
//!   step since the document's last position, coalesced with the drag's key. The UI runs each
//!   event's commands before the next event, so the offset is read back from the document.
//! - **Drag a handle** (one annotation selected) to resize it: `snap.annot.update` with the new
//!   geometry, coalesced. Box handles move their corner or edge against the opposite one;
//!   Shift on a corner makes the box square and Alt resizes from the center. Pen and
//!   highlighter strokes scale their points into the new box. Line and arrow ends follow the
//!   pointer (Shift: 15 degree steps around the other end), and an arrow's bend handle sets
//!   its `control` (a straight arrow turns curved, since a straight path has no bend). The
//!   handle keeps its offset from the pointer, so grabbing it off-center does not jump.
//! - **Esc** mid-drag puts back what the drag changed (a move back by the total, or the
//!   original geometry), inside the drag's undo step. **Delete** is the controller's.
//!
//! Moves and resizes start only once the pointer passes [`DRAG_THRESHOLD_PX`], so a click
//! never nudges anything.

use serde_json::{Value, json};
use shade_core::{AnnotationId, Point, Rect};
use shade_doc::Shape;
use shade_doc::style::ArrowPath;

use crate::display::{DisplayItem, DisplayList, Outline, OutlinePath, OutlineRole};
use crate::handles::HandleId;
use crate::hit::{self, TextMeasure, distance, extent, in_area, rect_of};
use crate::input::{DRAG_THRESHOLD_PX, Modifiers};
use crate::snapping::{ANGLE_STEP_DEGREES, clamped, drag_rect, snap_angle};
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};

/// What the current drag does.
#[derive(Debug, Clone, Default)]
enum State {
    /// No drag, or one that does nothing (a Ctrl-click).
    #[default]
    Idle,
    /// Moving `ids`.
    Move {
        ids: Vec<AnnotationId>,
        start: Point,
        /// Where `clicked`'s [`anchor`] was at the press. The offset already applied is read
        /// back from the document, so a refused move or another step on top cannot skew the
        /// next step or the Esc restore.
        reference: Point,
        moved: bool,
        /// The annotation pressed on.
        clicked: AnnotationId,
        /// A release without moving selects just `clicked`.
        narrow: bool,
    },
    /// Resizing `id` from `handle`.
    Resize {
        id: AnnotationId,
        handle: HandleId,
        start: Point,
        /// From the press to the handle's center, so the handle does not jump to the pointer.
        grab: (f64, f64),
        original: Box<Shape>,
        /// The geometry last sent, if any.
        last: Option<Value>,
    },
    /// Dragging a selection box.
    Marquee {
        start: Point,
        current: Point,
        /// Ctrl: add to `base` rather than replace it.
        add: bool,
        base: Vec<AnnotationId>,
        moved: bool,
    },
}

/// The select tool.
#[derive(Debug, Clone, Default)]
pub struct Select {
    state: State,
    hover: Option<AnnotationId>,
}

/// The selected ids that are in the document, bottom to top.
fn selected(ctx: &Context<'_>) -> Vec<AnnotationId> {
    ctx.doc
        .annotations()
        .iter()
        .filter(|a| ctx.selection.contains(&a.id))
        .map(|a| a.id)
        .collect()
}

/// `ids` in document order, bottom to top, without repeats or ids not in the document.
fn in_doc_order(ctx: &Context<'_>, ids: &[AnnotationId]) -> Vec<AnnotationId> {
    ctx.doc
        .annotations()
        .iter()
        .filter(|a| ids.contains(&a.id))
        .map(|a| a.id)
        .collect()
}

/// The box from `a` to `b`.
fn span(a: Point, b: Point) -> Rect {
    rect_of(
        a.x().min(b.x()),
        a.y().min(b.y()),
        (a.x() - b.x()).abs(),
        (a.y() - b.y()).abs(),
    )
}

/// The outline drawn around `shape` (its path for lines and arrows, else its box).
fn outline_path(shape: &Shape, measure: &dyn TextMeasure) -> OutlinePath {
    match shape {
        Shape::Line { start, end, .. } => OutlinePath::Polyline(vec![*start, *end]),
        Shape::Arrow {
            start,
            end,
            control,
            style,
        } => OutlinePath::Polyline(hit::arrow_path(*start, *end, *control, style.path)),
        shape => OutlinePath::Rect(hit::bounds(shape, measure)),
    }
}

/// `r` resized by dragging `handle` to `p`: corners against the opposite corner (Shift
/// square), edges along their axis; Alt resizes about the center. `None` for line and arrow
/// handles.
pub fn resize_box(r: Rect, handle: HandleId, p: Point, mods: Modifiers) -> Option<Rect> {
    let (x0, y0, x1, y1) = (r.x(), r.y(), r.right(), r.bottom());
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    // One axis: the moved edge at `v`, against `fixed`, or mirrored about `mid` with Alt.
    let axis = |v: f64, fixed: f64, mid: f64| {
        let other = if mods.alt { 2.0 * mid - v } else { fixed };
        (v.min(other), (v - other).abs())
    };
    match handle {
        HandleId::TopLeft | HandleId::TopRight | HandleId::BottomRight | HandleId::BottomLeft => {
            let anchor = if mods.alt {
                clamped(cx, cy)
            } else {
                handle.opposite().on_box(r)?
            };
            Some(drag_rect(anchor, p, mods.shift, mods.alt))
        }
        HandleId::Top | HandleId::Bottom => {
            let fixed = if handle == HandleId::Top { y1 } else { y0 };
            let (y, h) = axis(p.y(), fixed, cy);
            Some(rect_of(x0, y, x1 - x0, h))
        }
        HandleId::Left | HandleId::Right => {
            let fixed = if handle == HandleId::Left { x1 } else { x0 };
            let (x, w) = axis(p.x(), fixed, cx);
            Some(rect_of(x, y0, w, y1 - y0))
        }
        HandleId::Start | HandleId::End | HandleId::Bend => None,
    }
}

/// The geometry (as `snap.annot.update` takes it) of `shape` after dragging `handle` to `p`,
/// or `None` when the shape has no such handle.
pub fn resize(shape: &Shape, handle: HandleId, p: Point, mods: Modifiers) -> Option<Value> {
    match shape {
        Shape::Rect { rect, .. } | Shape::Oval { rect, .. } | Shape::Hide { rect, .. } => {
            resize_box(*rect, handle, p, mods).map(|r| json!({ "rect": r }))
        }
        Shape::Pen { points, .. } | Shape::Highlighter { points, .. } => {
            let r = extent(points.as_slice());
            // Per axis the grabbed side (`moved`) goes to the pointer and every point scales
            // about the opposite side, or the center with Alt, keeping signs so a drag across
            // the opposite side mirrors the stroke. Shift does not square a stroke.
            let (left, right, top, bottom) = match handle {
                HandleId::TopLeft => (true, false, true, false),
                HandleId::Top => (false, false, true, false),
                HandleId::TopRight => (false, true, true, false),
                HandleId::Right => (false, true, false, false),
                HandleId::BottomRight => (false, true, false, true),
                HandleId::Bottom => (false, false, false, true),
                HandleId::BottomLeft => (true, false, false, true),
                HandleId::Left => (true, false, false, false),
                HandleId::Start | HandleId::End | HandleId::Bend => return None,
            };
            let axis = |lo: f64, hi: f64, low: bool, high: bool, to: f64| {
                let (moved, fixed) = match (low, high) {
                    (true, _) => (lo, hi),
                    (_, true) => (hi, lo),
                    _ => return None,
                };
                let pivot = if mods.alt { (lo + hi) / 2.0 } else { fixed };
                Some((pivot, moved, to))
            };
            let map = |v: f64, a: Option<(f64, f64, f64)>| match a {
                Some((pivot, moved, to)) if moved != pivot => {
                    pivot + (v - pivot) * (to - pivot) / (moved - pivot)
                }
                Some((_, moved, to)) => v + to - moved,
                None => v,
            };
            let ax = axis(r.x(), r.right(), left, right, p.x());
            let ay = axis(r.y(), r.bottom(), top, bottom, p.y());
            let scaled: Vec<Point> = points
                .as_slice()
                .iter()
                .map(|q| clamped(map(q.x(), ax), map(q.y(), ay)))
                .collect();
            Some(json!({ "points": scaled }))
        }
        Shape::Line { start, end, .. } | Shape::Arrow { start, end, .. } => {
            let end_at = |other: Point| {
                if mods.shift {
                    snap_angle(other, p, ANGLE_STEP_DEGREES)
                } else {
                    p
                }
            };
            match handle {
                HandleId::Start => Some(json!({ "start": end_at(*end) })),
                HandleId::End => Some(json!({ "end": end_at(*start) })),
                HandleId::Bend if matches!(shape, Shape::Arrow { .. }) => {
                    Some(json!({ "control": p }))
                }
                _ => None,
            }
        }
        Shape::Text { .. } | Shape::Number { .. } => None,
    }
}

/// A point every move carries along: the first point, start, origin, center or corner.
fn anchor(shape: &Shape) -> Point {
    match shape {
        Shape::Pen { points, .. } | Shape::Highlighter { points, .. } => {
            points.as_slice().first().copied().unwrap_or(Point::ZERO)
        }
        Shape::Line { start, .. } | Shape::Arrow { start, .. } => *start,
        Shape::Rect { rect, .. } | Shape::Oval { rect, .. } | Shape::Hide { rect, .. } => {
            clamped(rect.x(), rect.y())
        }
        Shape::Text { origin, .. } => *origin,
        Shape::Number { center, .. } => *center,
    }
}

/// How far `clicked` has moved from `reference`, or `None` when it is gone.
fn applied(ctx: &Context<'_>, clicked: AnnotationId, reference: Point) -> Option<(f64, f64)> {
    let now = anchor(&ctx.doc.annotation(clicked)?.shape);
    Some((now.x() - reference.x(), now.y() - reference.y()))
}

/// True when dragging `handle` bends a straight arrow, which turns it curved: a straight
/// path ignores its control point.
fn bends_straight(shape: &Shape, handle: HandleId) -> bool {
    matches!(shape, Shape::Arrow { style, .. } if style.path == ArrowPath::Straight)
        && handle == HandleId::Bend
}

/// The full geometry of `shape`, the keys a resize may have changed, to put it back.
fn geometry_of(shape: &Shape) -> Option<Value> {
    match shape {
        Shape::Rect { rect, .. } | Shape::Oval { rect, .. } | Shape::Hide { rect, .. } => {
            Some(json!({ "rect": rect }))
        }
        Shape::Pen { points, .. } | Shape::Highlighter { points, .. } => {
            Some(json!({ "points": points.as_slice() }))
        }
        Shape::Line { start, end, .. } => Some(json!({ "start": start, "end": end })),
        Shape::Arrow {
            start,
            end,
            control,
            ..
        } => Some(json!({ "start": start, "end": end, "control": control })),
        Shape::Text { .. } | Shape::Number { .. } => None,
    }
}

impl Select {
    fn step(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        let threshold = cx.ctx.view.doc_len(DRAG_THRESHOLD_PX);
        match &mut self.state {
            State::Idle => {}
            State::Move {
                ids,
                start,
                reference,
                moved,
                clicked,
                ..
            } => {
                if !*moved && distance(*start, p) <= threshold {
                    return;
                }
                *moved = true;
                let Some(applied) = applied(cx.ctx, *clicked, *reference) else {
                    return;
                };
                let total = (p.x() - start.x(), p.y() - start.y());
                let (dx, dy) = (total.0 - applied.0, total.1 - applied.1);
                if dx == 0.0 && dy == 0.0 {
                    return;
                }
                cx.emit_coalesced("snap.annot.move", json!({ "ids": ids, "dx": dx, "dy": dy }));
            }
            State::Resize {
                id,
                handle,
                start,
                grab,
                original,
                last,
            } => {
                if last.is_none() && distance(*start, p) <= threshold {
                    return;
                }
                let p = clamped(p.x() + grab.0, p.y() + grab.1);
                let Some(geometry) = resize(original, *handle, p, mods) else {
                    return;
                };
                if last.as_ref() == Some(&geometry) {
                    return;
                }
                let mut params = json!({ "ids": [id], "geometry": geometry });
                if bends_straight(original, *handle) {
                    params["style"] = json!({ "path": ArrowPath::Curved });
                }
                cx.emit_coalesced("snap.annot.update", params);
                *last = Some(geometry);
            }
            State::Marquee {
                start,
                current,
                moved,
                ..
            } => {
                *current = p;
                if distance(*start, p) > threshold {
                    *moved = true;
                }
            }
        }
    }
}

impl Tool for Select {
    fn id(&self) -> ToolId {
        ToolId::Select
    }

    fn pointer_down(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        let ctx = cx.ctx;
        self.hover = None;
        self.state = State::Idle;
        if !mods.ctrl
            && let Some(h) = ctx.handle_at(p)
            && let Some(a) = ctx.doc.annotation(h.id)
        {
            self.state = State::Resize {
                id: h.id,
                handle: h.handle,
                start: p,
                grab: (h.pos.x() - p.x(), h.pos.y() - p.y()),
                original: Box::new(a.shape.clone()),
                last: None,
            };
            return;
        }
        let current = selected(ctx);
        match ctx.hit(p) {
            Some(hit) if mods.ctrl => {
                let mut ids = current;
                if let Some(i) = ids.iter().position(|&id| id == hit.id) {
                    ids.remove(i);
                } else {
                    ids.push(hit.id);
                }
                cx.emit(Command::select(&in_doc_order(ctx, &ids)));
            }
            Some(hit) => {
                let was = current.contains(&hit.id);
                let ids = if was {
                    current
                } else {
                    cx.emit(Command::select(&[hit.id]));
                    vec![hit.id]
                };
                self.state = State::Move {
                    narrow: was && ids.len() > 1,
                    ids,
                    start: p,
                    reference: ctx.doc.annotation(hit.id).map_or(p, |a| anchor(&a.shape)),
                    moved: false,
                    clicked: hit.id,
                };
            }
            None => {
                self.state = State::Marquee {
                    start: p,
                    current: p,
                    add: mods.ctrl,
                    base: current,
                    moved: false,
                };
            }
        }
    }

    fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.step(cx, p, mods);
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.step(cx, p, mods);
        match std::mem::take(&mut self.state) {
            State::Move {
                moved: false,
                narrow: true,
                clicked,
                ..
            } => cx.emit(Command::select(&[clicked])),
            State::Marquee {
                start,
                current,
                add,
                base,
                moved,
            } => {
                let ids = if moved {
                    let mut ids = in_area(cx.ctx.doc, span(start, current), cx.ctx.measure);
                    if add {
                        ids.extend(base.iter().copied());
                    }
                    in_doc_order(cx.ctx, &ids)
                } else if add {
                    base.clone()
                } else {
                    Vec::new()
                };
                if ids != base {
                    cx.emit(Command::select(&ids));
                }
            }
            _ => {}
        }
    }

    fn cancel(&mut self, cx: &mut ToolCx<'_, '_>) {
        match std::mem::take(&mut self.state) {
            State::Move {
                ids,
                reference,
                clicked,
                ..
            } => {
                if let Some(applied) = applied(cx.ctx, clicked, reference)
                    && applied != (0.0, 0.0)
                {
                    cx.emit_coalesced(
                        "snap.annot.move",
                        json!({ "ids": ids, "dx": -applied.0, "dy": -applied.1 }),
                    );
                }
            }
            State::Resize {
                id,
                handle,
                original,
                last: Some(_),
                ..
            } => {
                if let Some(geometry) = geometry_of(&original) {
                    let mut params = json!({ "ids": [id], "geometry": geometry });
                    if bends_straight(&original, handle) {
                        params["style"] = json!({ "path": ArrowPath::Straight });
                    }
                    cx.emit_coalesced("snap.annot.update", params);
                }
            }
            _ => {}
        }
    }

    fn hover(&mut self, ctx: &Context<'_>, p: Option<Point>, _: Modifiers) {
        self.hover = p.and_then(|p| ctx.hit(p)).map(|h| h.id);
    }

    fn display(&self, ctx: &Context<'_>, out: &mut DisplayList) {
        match &self.state {
            State::Marquee {
                start,
                current,
                moved: true,
                ..
            } => out.push(DisplayItem::Outline(Outline {
                path: OutlinePath::Rect(span(*start, *current)),
                role: OutlineRole::Marquee,
                id: None,
            })),
            State::Idle => {
                if let Some(id) = self.hover
                    && !ctx.is_selected(id)
                    && let Some(a) = ctx.doc.annotation(id)
                {
                    out.push(DisplayItem::Outline(Outline {
                        path: outline_path(&a.shape, ctx.measure),
                        role: OutlineRole::Hover,
                        id: Some(id),
                    }));
                }
            }
            _ => {}
        }
    }
}
