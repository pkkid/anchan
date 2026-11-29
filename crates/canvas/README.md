# shade-canvas

Toolkit-agnostic editor controller: tool state machines, hit testing, handles and snapping
(docs/architecture.md §1). It depends on `shade-core` and `shade-doc`, knows nothing of egui or
the desktop, and never changes the document itself.

The UI builds a `Context` from session state (the document, the selection, the active tool,
the `View` zoom) for each event, passes abstract `Input` to `Controller::handle`, runs the
returned `{ id, params }` commands through `Session::execute`, and draws
`Controller::display` as overlays.

| Module | What it holds |
|---|---|
| `input` | `Input` (pointer down, move, up, leave, modifier change, key, wheel) in document coordinates, `Pos` (raw, checked by `to_point`), `Modifiers`, `Button`, `Key`, and `View` (zoom and origin, for screen sizes such as the 10 px handle). |
| `tool` | The `Tool` trait, `ToolId` (names and single-key shortcuts), `Command`, `Context` (with hit and handle helpers), `ToolCx` (`emit`, `emit_coalesced`), and the `Idle` tool and factory. |
| `controller` | `Controller`: drags and their coalesce keys, Esc stepping back, shared keys, tool switches, the display list. |
| `hit` | Hit testing for every kind (`Part::Stroke` or `Part::Fill`), bounds, selection boxes, the arrow paths (wrapping `shade_core::arrow`, which the renderer strokes too), and `TextMeasure` with a font-free `Estimate`. |
| `handles` | Handle positions per kind (`HandleId`), `handle_at`, and the selection outlines and handles. |
| `snapping` | Shift to 15 degree steps, squares and circles, Alt from the center, and snapping to the image's edges and center lines with guides. |
| `tools` | The tools themselves and `tools::factory` for `Controller::new`: `select` (click, Ctrl-click, drag box, move, handle resize) and `draw` (pen, highlighter, line, arrow, rect, oval, and the wheel's `wheel_width`). Tools not built yet are `Idle`. |
| `display` | `DisplayList` items: outlines, handles, guides, the crop dim and a preview shape. Roles only, never colors. |

## Behaviour

- **Drags.** A primary press starts a drag with a new coalesce key (`canvas-drag-<n>`); every
  edit a tool sends with `emit_coalesced` during that drag carries it, so the drag is one undo
  step. A press without a release first ends the old drag. Shift pressed or released
  mid-drag re-runs the drag at the same point.
- **Esc** steps back one thing per press: cancel the drag (the tool sends coalesced edits that
  restore what the drag changed, so they join its undo step, and stay correct even when an edit
  was refused or another step landed on top), else the tool's own step back, else clear the
  selection with `snap.annot.select { ids: [] }`. Otherwise it is left to the UI.
- **Shared keys**, when the tool did not take the key: Delete or Backspace sends
  `snap.annot.delete` for the selection, and a tool's letter with no modifiers sends
  `snap.tool.set`. Ctrl+wheel is left to the UI (zoom); other wheel turns go to the tool.
- **Tool switches** follow `Context::tool`: when it changes, the drag is cancelled and the
  factory builds the new tool. `Controller::default()` builds `Idle` tools;
  `Controller::new(tools::factory)` builds the real ones.
- **Select.** A click selects one annotation (`snap.annot.select`), empty canvas clears the
  selection, Ctrl-click toggles one, and a drag box from empty canvas selects what it meets
  (Ctrl adds). Dragging a selected annotation or group sends coalesced `snap.annot.move`
  steps; a handle sends coalesced `snap.annot.update` geometry (Shift squares a corner or
  snaps a line end to 15 degrees, Alt resizes from the center, the bend handle sets an
  arrow's `control`). Moves and resizes wait for the 3 screen px drag threshold.
- **Draw.** Pen, highlighter (Shift: straight from the first point), line and arrow (Shift:
  15 degrees), rect and oval (Shift: square or circle, Alt: from the center) show a `Preview`
  in the context's style and send one `snap.annot.add { kind, geometry }` on release, so a
  shape is one undo step. A pen or highlighter click leaves a dot; a shorter drag with the
  others adds nothing. Esc drops the shape. The wheel sends `snap.tool.style.set { tool,
  style: { width } }`, 15% per step to the half pixel.
- **Hits.** Strokes reach half their width plus a 4 screen px slop, and arrowheads three widths
  around their tip. Rects (with their corner radius) and ovals are hit inside only when filled.
  Text, number badges and hides are hit over their area. The topmost annotation wins.
- **Handles** are 10 screen px across (plus 2 px slop) and show only for a single selection.
  Rect, oval and hide get corners and edge midpoints; pen and highlighter get box corners;
  lines get both ends; arrows add a special bend point, which wins where handles overlap.
- **Arrows.** A curved arrow passes through its control point halfway along; without one it
  bends 20% of its length to the left. An elbow arrow runs across to the control point's x
  (the midpoint by default), down, then across.
- **Hostile input.** Non-finite positions and wheel deltas are dropped; finite ones are
  clamped into core's `MAX_COORD`. Every point, bound and handle the crate produces is valid
  core geometry.

Test it alone with `cargo test -p shade-canvas`. `tests/canvas/hit.rs` probes every kind's
stroke, fill and handles; `tests/canvas/snapping.rs` covers the constraints; `tests/canvas/select.rs` and
`tests/canvas/draw.rs` drive the tools with synthetic events and assert the exact commands
and display list; the controller's
drag, Esc and hostile-event tests sit beside it in `src/controller.rs`, driven by a small
probe tool.
