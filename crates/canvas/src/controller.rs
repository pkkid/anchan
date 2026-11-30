//! The [`Controller`]: routes input to the active tool, owns the drag and its coalesce key,
//! handles the keys every tool shares, and builds the display list.
//!
//! - **Drags.** A primary press starts a drag with a fresh coalesce key
//!   (`canvas-drag-<n>`), used for every coalesced edit until the release, so one drag is one
//!   undo step. A second press without a release (a lost event) ends the first drag at its
//!   last position before starting the next.
//! - **Esc steps back**, one thing per press: cancel the drag (the tool puts back what it
//!   changed, see [`Tool::cancel`]), else let the tool step back, else clear the selection. Otherwise it is not
//!   handled, so the UI can close a popover.
//! - **Shared keys** (only when the tool did not take the key): Delete and Backspace delete
//!   the selection; a tool shortcut with no modifiers runs `snap.tool.set`.
//! - **Tool switches** follow the session: when the context names another tool, the drag is
//!   cancelled and the factory builds the new tool.
//! - **Hostile input**: positions that are not finite are dropped, the rest are clamped (see
//!   [`Pos::to_point`](crate::input::Pos::to_point)); a non-finite wheel delta is dropped.

use shade_core::{AnnotationId, Point};

use crate::display::DisplayList;
use crate::handles::selection_display;
use crate::input::{Button, Input, Key, Modifiers, Pos};
use crate::tool::{Command, Context, Tool, ToolCx, ToolFactory, ToolId, idle};

/// What one event produced.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// Commands to run, in order.
    pub commands: Vec<Command>,
    /// True when the canvas used the event; false lets the UI act on it (Ctrl+wheel zoom,
    /// Esc closing a popover, a context menu).
    pub handled: bool,
}

#[derive(Debug, Clone)]
struct Drag {
    key: String,
    last: Point,
    mods: Modifiers,
}

/// The editor controller.
pub struct Controller {
    factory: ToolFactory,
    tool: Box<dyn Tool>,
    drag: Option<Drag>,
    drags: u64,
    mods: Modifiers,
}

impl Default for Controller {
    /// A controller whose tools are all [`Idle`](crate::tool::Idle).
    fn default() -> Controller {
        Controller::new(idle)
    }
}

impl Controller {
    /// A controller that builds tools with `factory`, starting on the select tool.
    pub fn new(factory: ToolFactory) -> Controller {
        Controller {
            factory,
            tool: factory(ToolId::Select),
            drag: None,
            drags: 0,
            mods: Modifiers::NONE,
        }
    }

    /// The tool currently built.
    pub fn tool(&self) -> ToolId {
        self.tool.id()
    }

    /// True while a drag is in progress.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The current drag's coalesce key.
    pub fn coalesce_key(&self) -> Option<&str> {
        self.drag.as_ref().map(|d| d.key.as_str())
    }

    /// Handles one event against the session state in `ctx`.
    pub fn handle(&mut self, ctx: &Context<'_>, input: Input) -> Output {
        let mut out = Output::default();
        self.sync_tool(ctx, &mut out.commands);
        out.handled = match input {
            Input::PointerDown { pos, button, mods } => self.down(ctx, pos, button, mods, &mut out),
            Input::PointerMove { pos, mods } => self.moved(ctx, pos, mods, &mut out),
            Input::PointerUp { pos, button, mods } => self.up(ctx, pos, button, mods, &mut out),
            Input::PointerLeave => {
                if self.drag.is_none() {
                    self.tool.hover(ctx, None, self.mods);
                }
                false
            }
            Input::Modifiers(mods) => self.modifiers(ctx, mods, &mut out),
            Input::Key { key, mods } => self.key(ctx, key, mods, &mut out),
            Input::Wheel { pos, dx, dy, mods } => self.wheel(ctx, pos, dx, dy, mods, &mut out),
        };
        out
    }

    /// The overlays to draw: the selection (outlines, and handles for a single selection),
    /// then the active tool's own items.
    pub fn display(&self, ctx: &Context<'_>) -> DisplayList {
        let mut list = DisplayList::default();
        selection_display(ctx.doc, ctx.selection, ctx.measure, &mut list);
        if self.tool.id() == ctx.tool {
            self.tool.display(ctx, &mut list);
        }
        list
    }

    fn sync_tool(&mut self, ctx: &Context<'_>, commands: &mut Vec<Command>) {
        if self.tool.id() != ctx.tool {
            self.cancel_drag(ctx, commands);
            self.tool = (self.factory)(ctx.tool);
        }
    }

    fn cancel_drag(&mut self, ctx: &Context<'_>, commands: &mut Vec<Command>) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        let mut cx = ToolCx::new(ctx, commands, Some(drag.key.as_str()));
        self.tool.cancel(&mut cx);
        true
    }

    /// Runs `f` on the tool with a cx bound to the current drag (if any).
    fn with_cx<R>(
        &mut self,
        ctx: &Context<'_>,
        commands: &mut Vec<Command>,
        f: impl FnOnce(&mut dyn Tool, &mut ToolCx<'_, '_>) -> R,
    ) -> R {
        let key = self.drag.as_ref().map(|d| d.key.as_str());
        let mut cx = ToolCx::new(ctx, commands, key);
        f(self.tool.as_mut(), &mut cx)
    }

    fn down(
        &mut self,
        ctx: &Context<'_>,
        pos: Pos,
        button: Button,
        mods: Modifiers,
        out: &mut Output,
    ) -> bool {
        self.mods = mods;
        if button != Button::Primary {
            return false;
        }
        let Some(p) = pos.to_point() else {
            return false;
        };
        if let Some(prev) = self.drag.as_ref().map(|d| (d.last, d.mods)) {
            // A lost release: finish the old drag where it last was.
            self.with_cx(ctx, &mut out.commands, |t, cx| {
                t.pointer_up(cx, prev.0, prev.1)
            });
            self.drag = None;
        }
        self.drags = self.drags.wrapping_add(1);
        self.drag = Some(Drag {
            key: format!("canvas-drag-{}", self.drags),
            last: p,
            mods,
        });
        self.with_cx(ctx, &mut out.commands, |t, cx| t.pointer_down(cx, p, mods));
        true
    }

    fn moved(&mut self, ctx: &Context<'_>, pos: Pos, mods: Modifiers, out: &mut Output) -> bool {
        self.mods = mods;
        let Some(p) = pos.to_point() else {
            return false;
        };
        match self.drag.as_mut() {
            Some(d) => {
                d.last = p;
                d.mods = mods;
                self.with_cx(ctx, &mut out.commands, |t, cx| t.drag(cx, p, mods));
                true
            }
            None => {
                self.tool.hover(ctx, Some(p), mods);
                false
            }
        }
    }

    fn up(
        &mut self,
        ctx: &Context<'_>,
        pos: Pos,
        button: Button,
        mods: Modifiers,
        out: &mut Output,
    ) -> bool {
        self.mods = mods;
        if button != Button::Primary || self.drag.is_none() {
            return false;
        }
        // A release at a hostile position ends the drag where it last was.
        let p = pos
            .to_point()
            .or(self.drag.as_ref().map(|d| d.last))
            .unwrap_or(Point::ZERO);
        self.with_cx(ctx, &mut out.commands, |t, cx| t.pointer_up(cx, p, mods));
        self.drag = None;
        true
    }

    fn modifiers(&mut self, ctx: &Context<'_>, mods: Modifiers, out: &mut Output) -> bool {
        if mods == self.mods {
            return false;
        }
        self.mods = mods;
        match self.drag.as_mut() {
            Some(d) => {
                d.mods = mods;
                let p = d.last;
                self.with_cx(ctx, &mut out.commands, |t, cx| t.drag(cx, p, mods));
                true
            }
            None => false,
        }
    }

    fn key(&mut self, ctx: &Context<'_>, key: Key, mods: Modifiers, out: &mut Output) -> bool {
        self.mods = mods;
        if key == Key::Escape {
            return self.escape(ctx, out);
        }
        if self.with_cx(ctx, &mut out.commands, |t, cx| t.key(cx, key, mods)) {
            return true;
        }
        if self.drag.is_some() {
            return false;
        }
        match key {
            Key::Delete | Key::Backspace if mods.is_none() => {
                let ids = selected(ctx);
                if ids.is_empty() {
                    return false;
                }
                out.commands.push(Command::delete(&ids));
                true
            }
            Key::Char(c) if mods.is_none() => match ToolId::from_shortcut(c) {
                Some(tool) => {
                    if tool != ctx.tool {
                        out.commands.push(Command::set_tool(tool));
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    fn escape(&mut self, ctx: &Context<'_>, out: &mut Output) -> bool {
        if self.cancel_drag(ctx, &mut out.commands) {
            return true;
        }
        if self.with_cx(ctx, &mut out.commands, |t, cx| t.escape(cx)) {
            return true;
        }
        if !selected(ctx).is_empty() {
            out.commands.push(Command::select(&[]));
            return true;
        }
        false
    }

    fn wheel(
        &mut self,
        ctx: &Context<'_>,
        pos: Pos,
        dx: f64,
        dy: f64,
        mods: Modifiers,
        out: &mut Output,
    ) -> bool {
        self.mods = mods;
        // Ctrl+wheel zooms, which is view state kept by the UI.
        if mods.ctrl || !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        let Some(p) = pos.to_point() else {
            return false;
        };
        self.with_cx(ctx, &mut out.commands, |t, cx| t.wheel(cx, p, dx, dy, mods))
    }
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

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};
    use shade_core::testing::proptest_cases;
    use shade_core::{Color, RgbaImage};
    use shade_doc::style::ShapeStyle;
    use shade_doc::{Annotation, Document, Op, Shape};

    use super::*;
    use crate::display::{DisplayItem, Guide};
    use crate::input::View;
    use crate::snapping::{ANGLE_STEP_DEGREES, snap_angle, snap_point_to_edges};

    /// A line-drawing probe: drags the end of a line from where the press landed, Shift
    /// snapping it to 15 degrees and every point snapping to the image edges. It hit tests on
    /// press so the property test exercises that path too.
    struct Probe {
        anchor: Option<Point>,
        moved: bool,
        guides: Vec<Guide>,
    }

    impl Tool for Probe {
        fn id(&self) -> ToolId {
            ToolId::Line
        }

        fn pointer_down(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, _: Modifiers) {
            let _ = (cx.ctx.hit(p), cx.ctx.handle_at(p));
            self.anchor = Some(p);
        }

        fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
            let Some(a) = self.anchor else { return };
            let p = if mods.shift {
                snap_angle(a, p, ANGLE_STEP_DEGREES)
            } else {
                p
            };
            let (p, guides) = snap_point_to_edges(p, cx.ctx.image_bounds(), cx.ctx.snap_distance());
            self.guides = guides;
            self.moved = true;
            cx.emit_coalesced(
                "snap.annot.update",
                json!({ "ids": [1], "geometry": { "end": { "x": p.x(), "y": p.y() } } }),
            );
        }

        fn pointer_up(&mut self, _: &mut ToolCx<'_, '_>, _: Point, _: Modifiers) {
            self.anchor = None;
            self.moved = false;
            self.guides.clear();
        }

        fn cancel(&mut self, cx: &mut ToolCx<'_, '_>) {
            // Put the end back where the press landed, inside the drag's step.
            if let (Some(a), true) = (self.anchor.take(), self.moved) {
                cx.emit_coalesced(
                    "snap.annot.update",
                    json!({ "ids": [1], "geometry": { "end": { "x": a.x(), "y": a.y() } } }),
                );
            }
            self.moved = false;
            self.guides.clear();
        }

        fn wheel(
            &mut self,
            cx: &mut ToolCx<'_, '_>,
            _: Point,
            _: f64,
            dy: f64,
            _: Modifiers,
        ) -> bool {
            cx.emit(Command::new(
                "snap.tool.style.set",
                json!({ "tool": "line", "style": { "width": dy } }),
            ));
            true
        }

        fn display(&self, _: &Context<'_>, out: &mut DisplayList) {
            for g in &self.guides {
                out.push(DisplayItem::Guide(*g));
            }
        }
    }

    fn probes(id: ToolId) -> Box<dyn Tool> {
        match id {
            ToolId::Line => Box::new(Probe {
                anchor: None,
                moved: false,
                guides: Vec::new(),
            }),
            other => idle(other),
        }
    }

    /// One rect on a 400x300 image, made once: making a document encodes its image.
    static DOC: std::sync::LazyLock<Document> = std::sync::LazyLock::new(make_doc);

    fn doc() -> Document {
        DOC.clone()
    }

    fn make_doc() -> Document {
        let mut doc = Document::new(RgbaImage::filled(400, 300, Color::BLACK).unwrap()).unwrap();
        let rect = shade_core::Rect::new(100.0, 100.0, 50.0, 50.0).unwrap();
        let annotation = Annotation {
            id: AnnotationId::FIRST,
            shape: Shape::Rect {
                rect,
                style: ShapeStyle::default(),
            },
        };
        doc.apply(Op::Add {
            index: 0,
            annotation,
        })
        .unwrap();
        doc
    }

    fn down(x: f64, y: f64) -> Input {
        Input::PointerDown {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods: Modifiers::NONE,
        }
    }

    fn mv(x: f64, y: f64, mods: Modifiers) -> Input {
        Input::PointerMove {
            pos: Pos::new(x, y),
            mods,
        }
    }

    fn up(x: f64, y: f64) -> Input {
        Input::PointerUp {
            pos: Pos::new(x, y),
            button: Button::Primary,
            mods: Modifiers::NONE,
        }
    }

    fn key(key: Key) -> Input {
        Input::Key {
            key,
            mods: Modifiers::NONE,
        }
    }

    /// Runs `inputs` and returns every command.
    fn run(c: &mut Controller, ctx: &Context<'_>, inputs: &[Input]) -> Vec<Command> {
        inputs
            .iter()
            .flat_map(|&i| c.handle(ctx, i).commands)
            .collect()
    }

    fn end_of(cmd: &Command) -> (f64, f64) {
        let e = &cmd.params["geometry"]["end"];
        (e["x"].as_f64().unwrap(), e["y"].as_f64().unwrap())
    }

    #[test]
    fn each_drag_has_one_coalesce_key_and_the_next_drag_a_new_one() {
        let d = doc();
        let ctx = Context::new(&d, &[], ToolId::Line);
        let mut c = Controller::new(probes);
        let first = run(
            &mut c,
            &ctx,
            &[
                down(10.0, 10.0),
                mv(20.0, 20.0, Modifiers::NONE),
                mv(30.0, 25.0, Modifiers::NONE),
                up(30.0, 25.0),
            ],
        );
        let second = run(
            &mut c,
            &ctx,
            &[
                down(10.0, 10.0),
                mv(50.0, 50.0, Modifiers::NONE),
                up(50.0, 50.0),
            ],
        );
        let keys = |cmds: &[Command]| -> Vec<String> {
            cmds.iter()
                .map(|c| c.coalesce().unwrap().to_owned())
                .collect()
        };
        let (a, b) = (keys(&first), keys(&second));
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|k| *k == a[0]));
        assert!(b.iter().all(|k| *k == b[0]));
        assert_ne!(a[0], b[0]);
        assert!(!c.dragging());
        // A move with no button held is a hover: nothing is sent.
        assert!(run(&mut c, &ctx, &[mv(5.0, 5.0, Modifiers::NONE)]).is_empty());
    }

    #[test]
    fn shift_snaps_the_drag_to_fifteen_degrees_even_when_pressed_mid_drag() {
        let d = doc();
        // Zoomed in far enough that edge snapping (8 screen px) cannot interfere.
        let ctx = Context::new(&d, &[], ToolId::Line).with_view(View::new(100.0, 0.0, 0.0));
        let mut c = Controller::new(probes);
        let cmds = run(
            &mut c,
            &ctx,
            &[down(100.0, 100.0), mv(200.0, 110.0, Modifiers::NONE)],
        );
        assert_eq!(end_of(&cmds[0]), (200.0, 110.0));
        // Pressing Shift without moving re-runs the drag, snapped to 0 degrees.
        let out = c.handle(&ctx, Input::Modifiers(Modifiers::SHIFT));
        assert!(out.handled);
        let (x, y) = end_of(&out.commands[0]);
        assert!((y - 100.0).abs() < 1e-9, "{y}");
        assert!(
            (x - 100.0 - (100.0f64.powi(2) + 100.0).sqrt()).abs() < 1e-9,
            "{x}"
        );
        // A 40 degree drag with Shift lands on 45.
        let cmds = run(
            &mut c,
            &ctx,
            &[mv(
                200.0,
                100.0 + 100.0 * 40f64.to_radians().tan(),
                Modifiers::SHIFT,
            )],
        );
        let (x, y) = end_of(&cmds[0]);
        assert!(((y - 100.0) / (x - 100.0) - 1.0).abs() < 1e-9);
        // The key is still the same drag's.
        assert_eq!(cmds[0].coalesce(), out.commands[0].coalesce());
    }

    #[test]
    fn esc_cancels_the_drag_then_clears_the_selection_then_passes() {
        let d = doc();
        let sel = [AnnotationId::FIRST];
        let ctx = Context::new(&d, &sel, ToolId::Line);
        let mut c = Controller::new(probes);
        run(
            &mut c,
            &ctx,
            &[down(10.0, 10.0), mv(20.0, 20.0, Modifiers::NONE)],
        );
        let key_of_drag = c.coalesce_key().map(str::to_owned);
        // The drag changed the document, so Esc puts it back inside the same undo step.
        let out = c.handle(&ctx, key(Key::Escape));
        assert!(out.handled && !c.dragging());
        assert_eq!(out.commands.len(), 1);
        assert_eq!(end_of(&out.commands[0]), (10.0, 10.0));
        assert_eq!(out.commands[0].coalesce(), key_of_drag.as_deref());
        // The release after a cancel is ignored.
        assert!(!c.handle(&ctx, up(20.0, 20.0)).handled);
        let out = c.handle(&ctx, key(Key::Escape));
        assert_eq!(out.commands, vec![Command::select(&[])]);
        let none = Context::new(&d, &[], ToolId::Line);
        let out = c.handle(&none, key(Key::Escape));
        assert!(!out.handled && out.commands.is_empty());
        // A drag that sent nothing is cancelled with nothing to put back.
        run(&mut c, &none, &[down(10.0, 10.0)]);
        let out = c.handle(&none, key(Key::Escape));
        assert!(out.handled && out.commands.is_empty());
    }

    #[test]
    fn a_lost_release_ends_the_old_drag_before_the_next() {
        let d = doc();
        let ctx = Context::new(&d, &[], ToolId::Line);
        let mut c = Controller::new(probes);
        let first = run(
            &mut c,
            &ctx,
            &[down(10.0, 10.0), mv(20.0, 20.0, Modifiers::NONE)],
        );
        let second = run(
            &mut c,
            &ctx,
            &[down(50.0, 50.0), mv(60.0, 60.0, Modifiers::NONE)],
        );
        assert_ne!(first[0].coalesce(), second[0].coalesce());
        assert_eq!(end_of(&second[0]), (60.0, 60.0));
    }

    #[test]
    fn shared_keys_switch_tools_and_delete_the_selection() {
        let d = doc();
        let sel = [AnnotationId::FIRST];
        let ctx = Context::new(&d, &sel, ToolId::Select);
        let mut c = Controller::new(probes);
        let out = c.handle(&ctx, key(Key::Char('A')));
        assert_eq!(out.commands, vec![Command::set_tool(ToolId::Arrow)]);
        assert_eq!(out.commands[0].params, json!({ "tool": "arrow" }));
        let out = c.handle(&ctx, key(Key::Delete));
        assert_eq!(out.commands[0].params, json!({ "ids": [1] }));
        let ctrl_a = Input::Key {
            key: Key::Char('a'),
            mods: Modifiers::CTRL,
        };
        assert!(!c.handle(&ctx, ctrl_a).handled);
        assert!(!c.handle(&ctx, key(Key::Char('z'))).handled);
        // Unknown or missing ids never become a delete.
        let ghost = [AnnotationId::new(42).unwrap()];
        let ctx = Context::new(&d, &ghost, ToolId::Select);
        assert!(!c.handle(&ctx, key(Key::Backspace)).handled);
    }

    #[test]
    fn the_wheel_goes_to_the_tool_unless_ctrl_zooms() {
        let d = doc();
        let ctx = Context::new(&d, &[], ToolId::Line);
        let mut c = Controller::new(probes);
        let wheel = |mods| Input::Wheel {
            pos: Pos::new(1.0, 1.0),
            dx: 0.0,
            dy: 1.0,
            mods,
        };
        assert!(c.handle(&ctx, wheel(Modifiers::NONE)).handled);
        assert!(!c.handle(&ctx, wheel(Modifiers::CTRL)).handled);
    }

    #[test]
    fn switching_tools_mid_drag_cancels_and_restores_it() {
        let d = doc();
        let line = Context::new(&d, &[], ToolId::Line);
        let mut c = Controller::new(probes);
        run(
            &mut c,
            &line,
            &[down(10.0, 10.0), mv(20.0, 20.0, Modifiers::NONE)],
        );
        let select = Context::new(&d, &[], ToolId::Select);
        let out = c.handle(&select, mv(30.0, 30.0, Modifiers::NONE));
        assert_eq!(out.commands.len(), 1);
        assert_eq!(end_of(&out.commands[0]), (10.0, 10.0));
        assert_eq!(c.tool(), ToolId::Select);
        assert!(!c.dragging());
    }

    #[test]
    fn edge_snaps_show_guides_until_the_drag_ends() {
        let d = doc();
        let ctx = Context::new(&d, &[], ToolId::Line);
        let mut c = Controller::new(probes);
        let cmds = run(
            &mut c,
            &ctx,
            &[down(10.0, 10.0), mv(396.0, 150.0, Modifiers::NONE)],
        );
        assert_eq!(end_of(&cmds[0]), (400.0, 150.0));
        let guides = |c: &Controller| {
            c.display(&ctx)
                .items
                .iter()
                .filter(|i| matches!(i, DisplayItem::Guide(_)))
                .count()
        };
        assert_eq!(guides(&c), 2);
        run(&mut c, &ctx, &[up(396.0, 150.0)]);
        assert_eq!(guides(&c), 0);
    }

    fn hostile() -> impl Strategy<Value = f64> {
        prop_oneof![
            4 => -1000.0f64..1000.0,
            1 => Just(f64::NAN),
            1 => Just(f64::INFINITY),
            1 => Just(f64::NEG_INFINITY),
            1 => Just(f64::MAX),
            1 => Just(-f64::MAX),
            1 => Just(f64::MIN_POSITIVE),
        ]
    }

    fn mods() -> impl Strategy<Value = Modifiers> {
        (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(shift, ctrl, alt)| Modifiers {
            shift,
            ctrl,
            alt,
        })
    }

    fn pos() -> impl Strategy<Value = Pos> {
        (hostile(), hostile()).prop_map(|(x, y)| Pos::new(x, y))
    }

    fn input() -> impl Strategy<Value = Input> {
        let button = prop_oneof![
            4 => Just(Button::Primary),
            1 => Just(Button::Secondary),
            1 => Just(Button::Middle)
        ];
        let key = prop_oneof![
            Just(Key::Escape),
            Just(Key::Delete),
            Just(Key::Enter),
            any::<char>().prop_map(Key::Char),
        ];
        prop_oneof![
            1 => (pos(), button.clone(), mods())
                .prop_map(|(pos, button, mods)| Input::PointerDown { pos, button, mods }),
            3 => (pos(), mods()).prop_map(|(pos, mods)| Input::PointerMove { pos, mods }),
            1 => (pos(), button, mods())
                .prop_map(|(pos, button, mods)| Input::PointerUp { pos, button, mods }),
            1 => Just(Input::PointerLeave),
            1 => mods().prop_map(Input::Modifiers),
            1 => (key, mods()).prop_map(|(key, mods)| Input::Key { key, mods }),
            1 => (pos(), hostile(), hostile(), mods())
                .prop_map(|(pos, dx, dy, mods)| Input::Wheel { pos, dx, dy, mods }),
        ]
    }

    /// No number in the params is null (a NaN that leaked into JSON) or non-finite.
    fn finite(v: &Value) -> bool {
        match v {
            Value::Null => false,
            Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
            Value::Array(a) => a.iter().all(finite),
            Value::Object(o) => o.values().all(finite),
            Value::Bool(_) | Value::String(_) => true,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

        /// Hostile coordinates, zooms, deltas and event orders never panic, never leak a
        /// non-finite number into a command, and leave every drag with one key.
        #[test]
        fn hostile_events_never_panic(
            inputs in prop::collection::vec(input(), 1..40),
            zoom in hostile(),
            origin in (hostile(), hostile()),
            tools in prop::collection::vec(prop::sample::select(ToolId::ALL.to_vec()), 1..4),
            selected: bool,
        ) {
            let d = doc();
            let sel = if selected { vec![AnnotationId::FIRST] } else { vec![] };
            let view = View::new(zoom, origin.0, origin.1);
            let mut c = Controller::new(probes);
            for (i, input) in inputs.into_iter().enumerate() {
                let tool = tools.get(i % tools.len()).copied().unwrap_or(ToolId::Line);
                let ctx = Context::new(&d, &sel, tool).with_view(view);
                let key_before = c.coalesce_key().map(str::to_owned);
                let out = c.handle(&ctx, input);
                for cmd in &out.commands {
                    prop_assert!(cmd.params.is_object());
                    prop_assert!(finite(&cmd.params), "{cmd:?}");
                    if let (Some(k), Some(before)) = (cmd.coalesce(), &key_before)
                        && !matches!(input, Input::PointerDown { .. })
                    {
                        prop_assert_eq!(k, before.as_str());
                    }
                }
                let _ = c.display(&ctx);
            }
        }
    }
}
