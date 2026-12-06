//! Tools: the [`Tool`] trait each tool implements, the [`ToolId`]s, and what a tool sees
//! ([`Context`], [`ToolCx`]) and sends ([`Command`]).
//!
//! A tool is a small state machine fed by the [`Controller`](crate::Controller). It never
//! changes the document itself: it emits `{ id, params }` commands for the UI to run through
//! `Session::execute`, and describes overlays through [`Tool::display`]. During a drag,
//! [`ToolCx::emit_coalesced`] stamps each command with the drag's coalesce key, so the whole
//! drag is one undo step (docs/architecture.md §3, History).

use anchan_core::{AnnotationId, Point, Rect};
use anchan_doc::Document;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::display::{DisplayList, HandleItem};
use crate::handles;
use crate::hit::{self, Estimate, Hit, TextMeasure};
use crate::input::{DRAG_THRESHOLD_PX, HIT_SLOP_PX, Key, Modifiers, View};
use crate::snapping::EDGE_SNAP_PX;

/// The Snap tools, in toolbar order, as named in `snap.tool.set`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolId {
    /// Select, move and resize.
    Select,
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
    /// Text.
    Text,
    /// Numbered step badge.
    Number,
    /// Blur, pixelate or redact.
    Hide,
    /// Crop.
    Crop,
    /// Eyedropper.
    Eyedropper,
}

impl ToolId {
    /// Every tool, in toolbar order.
    pub const ALL: [ToolId; 12] = [
        ToolId::Select,
        ToolId::Pen,
        ToolId::Highlighter,
        ToolId::Line,
        ToolId::Arrow,
        ToolId::Rect,
        ToolId::Oval,
        ToolId::Text,
        ToolId::Number,
        ToolId::Hide,
        ToolId::Crop,
        ToolId::Eyedropper,
    ];

    /// The name used in commands and settings.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolId::Select => "select",
            ToolId::Pen => "pen",
            ToolId::Highlighter => "highlighter",
            ToolId::Line => "line",
            ToolId::Arrow => "arrow",
            ToolId::Rect => "rect",
            ToolId::Oval => "oval",
            ToolId::Text => "text",
            ToolId::Number => "number",
            ToolId::Hide => "hide",
            ToolId::Crop => "crop",
            ToolId::Eyedropper => "eyedropper",
        }
    }

    /// The tool named `name`.
    pub fn from_name(name: &str) -> Option<ToolId> {
        ToolId::ALL.into_iter().find(|t| t.as_str() == name)
    }

    /// The single-key shortcut (docs/ux-guidelines.md §6), lowercase.
    pub fn shortcut(self) -> char {
        match self {
            ToolId::Select => 'v',
            ToolId::Pen => 'p',
            ToolId::Highlighter => 'h',
            ToolId::Line => 'l',
            ToolId::Arrow => 'a',
            ToolId::Rect => 'r',
            ToolId::Oval => 'o',
            ToolId::Text => 't',
            ToolId::Number => 'n',
            ToolId::Hide => 'b',
            ToolId::Crop => 'c',
            ToolId::Eyedropper => 'i',
        }
    }

    /// The tool whose shortcut is `c`, in either case.
    pub fn from_shortcut(c: char) -> Option<ToolId> {
        let c = c.to_ascii_lowercase();
        ToolId::ALL.into_iter().find(|t| t.shortcut() == c)
    }
}

/// A command for the UI to run through `Session::execute`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Command {
    /// The command id, from docs/commands.md.
    pub id: &'static str,
    /// Its params, a JSON object.
    pub params: Value,
}

impl Command {
    /// A command. Params that are not an object become `{}`.
    pub fn new(id: &'static str, params: Value) -> Command {
        let params = if params.is_object() {
            params
        } else {
            json!({})
        };
        Command { id, params }
    }

    /// `snap.annot.select { ids }`.
    pub fn select(ids: &[AnnotationId]) -> Command {
        Command::new("snap.annot.select", json!({ "ids": ids }))
    }

    /// `snap.annot.delete { ids }`.
    pub fn delete(ids: &[AnnotationId]) -> Command {
        Command::new("snap.annot.delete", json!({ "ids": ids }))
    }

    /// `snap.tool.set { tool }`.
    pub fn set_tool(tool: ToolId) -> Command {
        Command::new("snap.tool.set", json!({ "tool": tool.as_str() }))
    }

    /// The `coalesce` param, if any.
    pub fn coalesce(&self) -> Option<&str> {
        self.params.get("coalesce").and_then(Value::as_str)
    }
}

/// What the canvas sees of the session: the document, the selection, the active tool and the
/// view. The UI builds one per event from session state, so the session stays the one source
/// of truth.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// The document.
    pub doc: &'a Document,
    /// The selected annotation ids (from `snap.annot.select`). Unknown ids are ignored.
    pub selection: &'a [AnnotationId],
    /// The active tool (from `snap.tool.set`).
    pub tool: ToolId,
    /// The view zoom.
    pub view: View,
    /// Text box measurement; [`Estimate`] when the UI has no fonts.
    pub measure: &'a dyn TextMeasure,
    /// The active tool's style as the settings hold it (`snap.style.<kind>`, also returned by
    /// `snap.tool.set`), for previews and wheel sizing; `None` uses the built-in style.
    pub style: Option<&'a Value>,
}

impl<'a> Context<'a> {
    /// A context with the default view and estimated text boxes.
    pub fn new(doc: &'a Document, selection: &'a [AnnotationId], tool: ToolId) -> Context<'a> {
        Context {
            doc,
            selection,
            tool,
            view: View::default(),
            measure: &Estimate,
            style: None,
        }
    }

    /// The same context with the active tool's `style`.
    pub fn with_style(self, style: &'a Value) -> Context<'a> {
        Context {
            style: Some(style),
            ..self
        }
    }

    /// The same context with `view`.
    pub fn with_view(self, view: View) -> Context<'a> {
        Context { view, ..self }
    }

    /// Hit slop in document pixels.
    pub fn tolerance(&self) -> f64 {
        self.view.doc_len(HIT_SLOP_PX)
    }

    /// Edge snap distance in document pixels.
    pub fn snap_distance(&self) -> f64 {
        self.view.doc_len(EDGE_SNAP_PX)
    }

    /// True when a press at `from` has moved far enough to `to` to count as a drag
    /// ([`DRAG_THRESHOLD_PX`] screen pixels).
    pub fn is_drag(&self, from: Point, to: Point) -> bool {
        hit::distance(from, to) > self.view.doc_len(DRAG_THRESHOLD_PX)
    }

    /// The source image's bounds in document pixels.
    pub fn image_bounds(&self) -> Rect {
        let img = self.doc.source().image();
        hit::rect_of(0.0, 0.0, f64::from(img.width()), f64::from(img.height()))
    }

    /// The topmost annotation under `p`.
    pub fn hit(&self, p: Point) -> Option<Hit> {
        hit::hit_test(self.doc, p, self.tolerance(), self.measure)
    }

    /// The selection handle under `p`.
    pub fn handle_at(&self, p: Point) -> Option<HandleItem> {
        handles::handle_at(self.doc, self.selection, p, handles::reach(self.view))
    }

    /// True when `id` is selected.
    pub fn is_selected(&self, id: AnnotationId) -> bool {
        self.selection.contains(&id)
    }

    /// The selected ids that are in the document, bottom to top.
    pub fn selected(&self) -> Vec<AnnotationId> {
        self.in_doc_order(self.selection)
    }

    /// `ids` in document order, bottom to top, without repeats or ids not in the document.
    pub fn in_doc_order(&self, ids: &[AnnotationId]) -> Vec<AnnotationId> {
        self.doc
            .annotations()
            .iter()
            .filter(|a| ids.contains(&a.id))
            .map(|a| a.id)
            .collect()
    }
}

/// What a tool gets while handling one event: the context and a place to send commands.
pub struct ToolCx<'c, 'a> {
    /// The session state.
    pub ctx: &'c Context<'a>,
    commands: &'c mut Vec<Command>,
    coalesce: Option<&'c str>,
}

impl<'c, 'a> ToolCx<'c, 'a> {
    pub(crate) fn new(
        ctx: &'c Context<'a>,
        commands: &'c mut Vec<Command>,
        coalesce: Option<&'c str>,
    ) -> ToolCx<'c, 'a> {
        ToolCx {
            ctx,
            commands,
            coalesce,
        }
    }

    /// Sends a command as is.
    pub fn emit(&mut self, command: Command) {
        self.commands.push(command);
    }

    /// Sends a document edit that belongs to the current drag (`snap.annot.update`,
    /// `snap.annot.move`, ...), stamped with the drag's coalesce key so the drag is one undo
    /// step. Outside a drag it goes out without a key.
    pub fn emit_coalesced(&mut self, id: &'static str, params: Value) {
        let mut map = match params {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        if let Some(key) = self.coalesce {
            map.insert("coalesce".to_owned(), Value::String(key.to_owned()));
        }
        self.commands.push(Command {
            id,
            params: Value::Object(map),
        });
    }

    /// The current drag's coalesce key, if a drag is in progress.
    pub fn coalesce(&self) -> Option<&str> {
        self.coalesce
    }
}

/// One Snap tool. Every method has a default that does nothing, so a tool implements only
/// the events it cares about.
///
/// The controller calls [`pointer_down`](Tool::pointer_down), then
/// [`drag`](Tool::drag) for each move while the primary button is held, then exactly one of
/// [`pointer_up`](Tool::pointer_up) or [`cancel`](Tool::cancel). Moves with no button held go
/// to [`hover`](Tool::hover).
pub trait Tool {
    /// Which tool this is.
    fn id(&self) -> ToolId;

    /// The primary button went down at `p`; a drag starts.
    fn pointer_down(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        let _ = (cx, p, mods);
    }

    /// The pointer moved to `p` during a drag (or the modifiers changed).
    fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        let _ = (cx, p, mods);
    }

    /// The primary button went up at `p`; the drag ends.
    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        let _ = (cx, p, mods);
    }

    /// The pointer moved with no button held; `None` when it left the canvas.
    fn hover(&mut self, ctx: &Context<'_>, p: Option<Point>, mods: Modifiers) {
        let _ = (ctx, p, mods);
    }

    /// The drag was cancelled (Esc, a tool switch). Drop any in-progress state, and put back
    /// what the drag changed by sending coalesced edits that restore the original geometry.
    /// They join the drag's undo step, and still restore the document when some other step
    /// landed on top or an edit was refused, which a blind `snap.undo` could not promise.
    fn cancel(&mut self, cx: &mut ToolCx<'_, '_>) {
        let _ = cx;
    }

    /// A key, before the controller's own keys (shortcuts, Delete). Return true when handled.
    fn key(&mut self, cx: &mut ToolCx<'_, '_>, key: Key, mods: Modifiers) -> bool {
        let _ = (cx, key, mods);
        false
    }

    /// Esc when no drag is in progress: step back inside the tool (end text editing, drop a
    /// pending point). Return true when it did, so the selection is kept.
    fn escape(&mut self, cx: &mut ToolCx<'_, '_>) -> bool {
        let _ = cx;
        false
    }

    /// The wheel turned. Return true when handled (a size-based tool changes its size).
    fn wheel(
        &mut self,
        cx: &mut ToolCx<'_, '_>,
        p: Point,
        dx: f64,
        dy: f64,
        mods: Modifiers,
    ) -> bool {
        let _ = (cx, p, dx, dy, mods);
        false
    }

    /// Appends the tool's own overlays (guides, a marquee, a preview, the crop) to `out`.
    fn display(&self, ctx: &Context<'_>, out: &mut DisplayList) {
        let _ = (ctx, out);
    }
}

/// A tool that does nothing: what [`Controller::default`](crate::Controller) builds for every
/// id, and what [`tools::factory`](crate::tools::factory) falls back to.
#[derive(Debug, Clone, Copy)]
pub struct Idle(pub ToolId);

impl Tool for Idle {
    fn id(&self) -> ToolId {
        self.0
    }
}

/// Builds the tool for an id. The default builds [`Idle`] tools.
pub type ToolFactory = fn(ToolId) -> Box<dyn Tool>;

/// The default factory: an [`Idle`] tool for every id.
pub fn idle(id: ToolId) -> Box<dyn Tool> {
    Box::new(Idle(id))
}
