# anchan-canvas

Toolkit-agnostic editor controller: tool state machines, hit testing, handles and snapping
(docs/architecture.md §1). It depends on `anchan-core` and `anchan-doc`, knows nothing of egui or
the desktop, and never changes the document itself.

The UI builds a `Context` from session state (the document, the selection, the active tool,
the `View` zoom) for each event, passes abstract `Input` to `Controller::handle`, runs the
returned `{ id, params }` commands through `Session::execute`, and draws
`Controller::display` as overlays.

| Module | What it holds |
|---|---|
| `input` | `Input` (pointer down, move, up, leave, modifier change, key, wheel) in document coordinates, `Pos` (raw, checked by `to_point`), `Modifiers`, `Button`, `Key`, and `View` (the zoom, for screen sizes such as the 10 px handle). |
| `tool` | The `Tool` trait, `ToolId` (names and single-key shortcuts), `Command`, `Context` (with hit, handle, selection and drag threshold helpers), `ToolCx` (`emit`, `emit_coalesced`), and the `Idle` tool and factory. |
| `controller` | `Controller`: drags and their coalesce keys, Esc stepping back, shared keys, tool switches, the display list. |
| `hit` | Hit testing for every kind (`Part::Stroke` or `Part::Fill`), bounds, selection boxes, the arrow paths (wrapping `anchan_core::arrow`, which the renderer strokes too), and `TextMeasure` with a font-free `Estimate`. |
| `handles` | Handle positions per kind (`HandleId`), `handle_at`, and the selection outlines and handles. |
| `snapping` | Shift to 15 degree steps, squares and circles, Alt from the center, and snapping to the image's edges and center lines with guides. |
| `tools` | The tools themselves and `tools::factory` for `Controller::new`: `select` (click, Ctrl-click, drag box, move, handle resize), `draw` (pen, highlighter, line, arrow, rect, oval, and the wheel's `wheel_width`, in half pixels), `text` (place and edit in place), `number`, `hide`, `crop` (with `CropOptions`) and `eyedropper` (with `EyedropperOptions`), and `wheel_size` for font and badge sizes, in whole pixels. |
| `display` | `DisplayList` items: outlines, handles, guides, the crop dim, a preview shape and the text being edited (`TextEdit`, caret and selection as byte offsets). Roles only, never colors. |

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
- **Text.** A click on empty canvas places a caret; the first character sends `snap.annot.add
  { kind: text, geometry: { origin }, text }`, and every later change `snap.annot.update { ids,
  text, coalesce }` with one key per editing session, so typing is one undo step and a tool
  switch never loses it. A click on a text selects and edits it. Characters insert (tool
  letters too), Enter adds a line, Backspace and Delete remove, arrows move (Shift selects),
  Ctrl+A selects all, Esc, Ctrl+Enter or a click elsewhere ends editing, and a text left empty
  is deleted. An undo under the editor is adopted, and when the text is not in the document
  (undone, deleted or refused) editing ends. The UI draws the caret from the
  `TextEdit` item, since only it has fonts. The wheel sets the font size.
- **Number.** A click sends `snap.annot.add { kind: number, geometry: { center } }` at the
  release point; the document numbers the badges. The wheel sets the badge size.
- **Hide.** A drag previews the region and sends one `snap.annot.add { kind: hide, geometry:
  { rect } }` on release (Shift square, Alt from the center).
- **Crop.** For tools that draw nothing, `Context::style` carries the tool's options. Crop
  reads `{ target?: shot | image, aspect?, area?, windows? }`: `area` is the export's box in
  canvas coordinates (needed for the image target), `windows` are rects whose edges it snaps
  to, along with the area's edges and center lines. A drag draws a crop (Shift square),
  inside moves it, corners and edges resize it; it stays in the area, keeps the aspect
  (largest fit) and lands on whole pixels. It stays pending, shown by `CropDim` with
  rule-of-thirds and snap guides while dragging, until Enter sends `snap.crop.set { target,
  rect }` (target pixels). Arrows nudge it 1 px (Shift 10). Esc drops the pending
  crop. Window edges outside the area are ignored, and an image crop larger than the
  export is cut to it.
- **Eyedropper.** Options `{ tool?, style? }` name the tool to pick for (the previous tool)
  and its style. A click reads the source pixel; with a selection each annotation gets it
  through `snap.annot.update { ids, style: { color }, coalesce }` (one step, alpha kept), else
  the tool's default through `snap.tool.style.set`, then `snap.tool.set` returns to the tool.
- **Hits.** Strokes reach half their width or 6 screen px, whichever is more, and arrowheads
  three widths around their tip. Rects (with their corner radius) and ovals are hit inside; an
  unfilled one only when no outline or other shape is under the point, so a shape drawn inside
  a box still wins. Text and number badges are hit over their area. Hides are hit, and met by a selection
  box, over their real outline: the rect, the rect with core's `HIDE_CORNER_RADIUS` (10
  source px) corners, or the ellipse, as the renderer draws them. The topmost annotation wins. Hover outlines use the same rule.
- **Handles** are 10 screen px across (plus 2 px slop) and show only for a single selection.
  Rect, oval and hide get corners and edge midpoints; pen and highlighter get box corners;
  lines get both ends; arrows add a special bend point, which wins where handles overlap.
- **Arrows.** A curved arrow passes through its control point halfway along; without one it
  bends 20% of its length to the left. An elbow arrow runs across to the control point's x
  (the midpoint by default), down, then across.
- **Hostile input.** Non-finite positions and wheel deltas are dropped; finite ones are
  clamped into core's `MAX_COORD`. Every point, bound and handle the crate produces is valid
  core geometry.

Test it alone with `cargo test -p anchan-canvas`. `tests/canvas/hit.rs` probes every kind's
stroke, fill and handles; `tests/canvas/snapping.rs` covers the constraints;
`tests/canvas/select.rs`, `draw.rs`, `text.rs`, `crop.rs` and `misc_tools.rs` (number, hide,
eyedropper) drive the tools with synthetic events through the session stand-in in
`support.rs` and assert the exact commands and display list. The controller's drag, Esc and
hostile-event tests sit beside it in `src/controller.rs`, driven by a small probe tool.
