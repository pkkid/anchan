//! The stroke and shape tools: pen, highlighter, line, arrow, rectangle and oval.
//!
//! A drag draws a preview ([`DisplayItem::Preview`]) styled with the tool's style
//! ([`Context::style`], or the built-in style), and the release sends one `snap.annot.add
//! { kind, geometry }`, so a new shape is one undo step. The engine styles it with the tool's
//! style, so the command carries no style. Esc or a tool switch mid-drag drops the preview and
//! sends nothing, since nothing was added yet.
//!
//! | Tool | Drag | Shift | Alt |
//! |---|---|---|---|
//! | pen | freehand | | |
//! | highlighter | freehand | straight from the first point | |
//! | line, arrow | start to end | 15 degree steps | |
//! | rect, oval | corner to corner | square or circle | from the center |
//!
//! A click with the pen or highlighter leaves a dot; a click with the others (a drag shorter
//! than [`DRAG_THRESHOLD_PX`](crate::input::DRAG_THRESHOLD_PX)) adds nothing. The wheel
//! changes the tool's width ([`wheel_width`]) through `snap.tool.style.set`.

use anchan_core::Point;
use anchan_doc::annotation::MAX_POINTS;
use anchan_doc::style::{ArrowStyle, LineStyle, ShapeStyle, StrokeStyle, StrokeWidth};
use anchan_doc::{Points, Shape};
use serde_json::{Value, json};

use crate::display::{DisplayItem, DisplayList};
use crate::input::Modifiers;
use crate::snapping::{ANGLE_STEP_DEGREES, drag_rect, snap_angle};
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};
use crate::tools::{parse_style, wheel_step, wheel_style};

/// How much one wheel step scales the width.
pub const WHEEL_FACTOR: f64 = 1.15;

/// Which drawing tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawKind {
    /// Freehand pen.
    Pen,
    /// Highlighter.
    Highlighter,
    /// Straight line.
    Line,
    /// Arrow.
    Arrow,
    /// Rectangle.
    Rect,
    /// Oval.
    Oval,
}

impl DrawKind {
    /// Every drawing tool.
    pub const ALL: [DrawKind; 6] = [
        DrawKind::Pen,
        DrawKind::Highlighter,
        DrawKind::Line,
        DrawKind::Arrow,
        DrawKind::Rect,
        DrawKind::Oval,
    ];

    /// The drawing tool for `id`, if it is one.
    pub fn of(id: ToolId) -> Option<DrawKind> {
        DrawKind::ALL.into_iter().find(|k| k.tool() == id)
    }

    /// Its tool id.
    pub fn tool(self) -> ToolId {
        match self {
            DrawKind::Pen => ToolId::Pen,
            DrawKind::Highlighter => ToolId::Highlighter,
            DrawKind::Line => ToolId::Line,
            DrawKind::Arrow => ToolId::Arrow,
            DrawKind::Rect => ToolId::Rect,
            DrawKind::Oval => ToolId::Oval,
        }
    }

    /// The annotation kind (and tool) name, as `snap.annot.add` takes it.
    pub fn name(self) -> &'static str {
        self.tool().as_str()
    }

    /// True for the freehand tools, whose click leaves a dot.
    fn freehand(self) -> bool {
        matches!(self, DrawKind::Pen | DrawKind::Highlighter)
    }
}

/// A tool's style, resolved from [`Context::style`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Style {
    Stroke(StrokeStyle),
    Line(LineStyle),
    Arrow(ArrowStyle),
    Shape(ShapeStyle),
}

impl Style {
    /// The style for `kind`: the context's, when it parses as that kind's style, else the
    /// built-in one.
    fn of(kind: DrawKind, ctx: &Context<'_>) -> Style {
        match kind {
            DrawKind::Pen => Style::Stroke(parse_style(ctx).unwrap_or_else(StrokeStyle::pen)),
            DrawKind::Highlighter => {
                Style::Stroke(parse_style(ctx).unwrap_or_else(StrokeStyle::highlighter))
            }
            DrawKind::Line => Style::Line(parse_style(ctx).unwrap_or_default()),
            DrawKind::Arrow => Style::Arrow(parse_style(ctx).unwrap_or_default()),
            DrawKind::Rect | DrawKind::Oval => Style::Shape(parse_style(ctx).unwrap_or_default()),
        }
    }

    fn width(self) -> f64 {
        match self {
            Style::Stroke(s) => s.width.get(),
            Style::Line(s) => s.width.get(),
            Style::Arrow(s) => s.line.width.get(),
            Style::Shape(s) => s.width.get(),
        }
    }
}

/// The width one wheel turn of `dy` steps makes from `width`: scaled by [`WHEEL_FACTOR`] per
/// step (positive `dy` grows it), rounded to half pixels, at least half a pixel of change,
/// and kept within [`StrokeWidth`]'s range.
pub fn wheel_width(width: f64, dy: f64) -> f64 {
    wheel_step(width, dy, WIDTH_UNIT, WIDTH_RANGE)
}

/// Widths step in half pixels.
const WIDTH_UNIT: f64 = 0.5;

const WIDTH_RANGE: (f64, f64) = (StrokeWidth::MIN, StrokeWidth::MAX);

/// A drag in progress.
#[derive(Debug, Clone)]
struct Stroke {
    anchor: Point,
    /// Freehand points so far.
    points: Vec<Point>,
    /// The highlighter's straight run while Shift is held: its end.
    straight: Option<Point>,
    current: Point,
    mods: Modifiers,
    /// The pointer went past the drag threshold.
    moved: bool,
}

/// A drawing tool.
#[derive(Debug, Clone)]
pub struct Draw {
    kind: DrawKind,
    stroke: Option<Stroke>,
}

impl Draw {
    /// A drawing tool of `kind`.
    pub fn new(kind: DrawKind) -> Draw {
        Draw { kind, stroke: None }
    }

    /// Which drawing tool this is.
    pub fn kind(&self) -> DrawKind {
        self.kind
    }

    fn update(&mut self, ctx: &Context<'_>, p: Point, mods: Modifiers) {
        let kind = self.kind;
        let Some(s) = self.stroke.as_mut() else {
            return;
        };
        if ctx.is_drag(s.anchor, p) {
            s.moved = true;
        }
        s.current = p;
        s.mods = mods;
        if !kind.freehand() {
            return;
        }
        if kind == DrawKind::Highlighter && mods.shift {
            s.straight = Some(p);
            return;
        }
        if let Some(end) = s.straight.take() {
            // Shift let go: keep the straight run and carry on freehand from its end.
            s.points.truncate(1);
            push(&mut s.points, end);
        }
        push(&mut s.points, p);
    }

    /// The shape the drag describes, with its geometry as `snap.annot.add` takes it, or `None`
    /// when it is too small to add.
    fn shape(&self, style: Style) -> Option<(Shape, Value)> {
        let s = self.stroke.as_ref()?;
        if !s.moved && !self.kind.freehand() {
            return None;
        }
        match (self.kind, style) {
            (DrawKind::Pen | DrawKind::Highlighter, Style::Stroke(style)) => {
                let pts = match s.straight {
                    Some(end) => vec![s.points.first().copied().unwrap_or(s.anchor), end],
                    None => s.points.clone(),
                };
                let points = Points::new(pts).ok()?;
                let geometry = json!({ "points": points.as_slice() });
                let shape = if self.kind == DrawKind::Pen {
                    Shape::Pen { points, style }
                } else {
                    Shape::Highlighter { points, style }
                };
                Some((shape, geometry))
            }
            (DrawKind::Line | DrawKind::Arrow, style) => {
                let start = s.anchor;
                let end = if s.mods.shift {
                    snap_angle(start, s.current, ANGLE_STEP_DEGREES)
                } else {
                    s.current
                };
                if start == end {
                    return None;
                }
                let geometry = json!({ "start": start, "end": end });
                let shape = match style {
                    Style::Arrow(style) => Shape::Arrow {
                        start,
                        end,
                        control: None,
                        style,
                    },
                    Style::Line(style) => Shape::Line { start, end, style },
                    _ => return None,
                };
                Some((shape, geometry))
            }
            (DrawKind::Rect | DrawKind::Oval, Style::Shape(style)) => {
                let rect = drag_rect(s.anchor, s.current, s.mods.shift, s.mods.alt);
                if rect.width() <= 0.0 || rect.height() <= 0.0 {
                    return None;
                }
                let geometry = json!({ "rect": rect });
                let shape = if self.kind == DrawKind::Rect {
                    Shape::Rect { rect, style }
                } else {
                    Shape::Oval { rect, style }
                };
                Some((shape, geometry))
            }
            _ => None,
        }
    }
}

/// Appends `p` unless it repeats the last point; at [`MAX_POINTS`] the last point follows the
/// pointer instead.
fn push(points: &mut Vec<Point>, p: Point) {
    if points.last() == Some(&p) {
        return;
    }
    if points.len() >= MAX_POINTS {
        points.pop();
    }
    points.push(p);
}

impl Tool for Draw {
    fn id(&self) -> ToolId {
        self.kind.tool()
    }

    fn pointer_down(&mut self, _: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.stroke = Some(Stroke {
            anchor: p,
            points: vec![p],
            straight: None,
            current: p,
            mods,
            moved: false,
        });
    }

    fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
        let shape = self.shape(Style::of(self.kind, cx.ctx));
        self.stroke = None;
        if let Some((_, geometry)) = shape {
            cx.emit(Command::new(
                "snap.annot.add",
                json!({ "kind": self.kind.name(), "geometry": geometry }),
            ));
        }
    }

    fn cancel(&mut self, _: &mut ToolCx<'_, '_>) {
        self.stroke = None;
    }

    fn wheel(&mut self, cx: &mut ToolCx<'_, '_>, _: Point, _: f64, dy: f64, _: Modifiers) -> bool {
        let width = Style::of(self.kind, cx.ctx).width();
        let tool = self.kind.tool();
        wheel_style(cx, tool, "width", width, dy, WIDTH_UNIT, WIDTH_RANGE)
    }

    fn display(&self, ctx: &Context<'_>, out: &mut DisplayList) {
        if let Some((shape, _)) = self.shape(Style::of(self.kind, ctx)) {
            out.push(DisplayItem::Preview(Box::new(shape)));
        }
    }
}
