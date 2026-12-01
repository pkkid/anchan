# shade-ui

The egui/eframe frontend for every platform. It is thin: it reads the `Session` and runs
commands, and never touches the platform, files or color math itself (a test greps for it).

| Module | What it holds |
|---|---|
| `app` | `ShadeApp`, the eframe app: owns the `Session`, opens a window per tool from the `app.open` window requests (main window with the shell, mini picker, ruler, loupe while the session has one, the area selector while it has a selection; the last two learn their monitor as `monitor` says), applies the `app.appearance` tokens every frame, and runs `app.quit` when the last window closes. `run` and `native_options` start it. |
| `dispatch` | `Dispatcher` and `Cx`, the only path to `Session::execute`. `Cx::run` runs a command; a failure becomes a toast (not `cancelled`). Commands that can block on the desktop (`System` + `Display`) are queued: the header shows a busy spinner for a frame, then `Dispatcher::pump` runs them, and `Cx::finished(ticket)` hands back the result. `Cx::query` runs `Query` commands for data to show, with no toast. `Cx::run_asking` leaves a `needs_confirm` failure to the caller (it asks, then runs again with `confirm`). `Cx::toast_undo` shows a toast whose Undo button runs the named undo command on the next `pump`. |
| `grab` | `drive`: moves and resizes a window through the compositor (`StartDrag`, `BeginResize`). A move on a window without the focus waits for it while the button is held (egui-winit drops `StartDrag` otherwise), sending a grab stops egui's drag (the compositor never gives the window the release), and `active` says whether the compositor still has the pointer. The main window and the ruler both use it. |
| `keys` | `handle`: each key press becomes an accelerator (`Ctrl+Shift+Z`) and resolves through the engine `Keymap` in the window's context, or `text_input` while a text field has focus. Bound presses run their command and are taken out of the input. |
| `screen` | The `Screen` trait: title, subtitle, header actions, rail, stage, inspector tabs, the close question and tray. |
| `shell` | `show`: the shared Snap and Pick layout: 48 px header bar with the Snap / Pick / Ruler switcher (it runs `app.open`), floating rail, stage, 340 px inspector with its tab row, 64 px palette tray; under 900 px the inspector is an overlay toggled by "Inspector" and the tray is compact. |
| `pick` | `PickScreen`: "Pick color" (`pick.loupe.open`), Undo and Redo in the header, a rail switching the stage between the editor and the palettes library, and the Adjust and Formats tabs (Mix hidden). `stage`: the hero swatch, tints and shades, and harmonies (clicks run `pick.set`). `adjust`: "Was" (`pick.revert`), the value entry (Enter runs `pick.set`, Esc drops the draft), the model dropdown (view state) and the sliders (`pick.adjust` / `pick.alpha.set`, one coalesce key per drag, Shift-drag sets HSV value only). `formats`: the Formats tab, the "Copy as" menu and list (`pick.copy { format }`), stars (`settings.set pick.starred_formats`, at most three). |
| `snap` | `SnapScreen`: with no image, the start screen (`snap/start.rs`: Area, Window and Screen cards run `snap.capture` with the delay and pointer options, hiding the main window until it finished and the area selector it may open has closed; the inspector sets the default Look and `snap.after_capture.*`). With an image: New capture (`snap.new`) and Open (`app.choose_file`, then `snap.open`), the tool rail (`snap.tool.set`), the stage (`snap/stage.rs`: the `snap.render` preview at screen resolution placed by its `transform`, Fit on open, Ctrl+wheel zoom around the pointer, middle-drag pan, the OSD pill with zoom, undo, redo, delete and, while cropping, the screenshot / whole-export target toggle, Apply and Reset), the canvas (`snap/overlay.rs`: egui pointer, wheel and key events become `shade_canvas` input in document coordinates (with the text tool, characters come from text events), each event's commands run before the next, the crop gets its target and the export's box and the eyedropper the previous tool and its style as `Context::style`, and the display list is drawn with the handle look, the selection and caret of the text being edited placed with egui fonts over the rendered text), and the Style, Frame and Layers tabs. Frame (`snap/looks.rs` on top, then `snap/frame.rs`): the Look cards (a click runs `snap.look.apply`; right-click for the default and Delete…, which asks first), Save current (`snap.look.save`, asking before it replaces a Look), the "New screenshots" dropdown (`settings.set snap.default_look`), then the background kind, solid colors, the gradient's type, stop bar (drag a stop, click to add one), angle dial and entry, presets and stop color, an image through `app.choose_file`, and the padding, corner radius, shadow and border sliders, aspect ratio and auto balance, each a `snap.frame.*` command; every drag sends one `coalesce` key, so it previews live and is one undo step. Custom colors are parsed by `pick.parse`. A file dropped on the Snap screen runs `snap.open`; Ctrl+V is `snap.paste` from the keymap. Style (`snap/style.rs`) edits the selection with `snap.annot.update` (one `coalesce` key per slider drag, so a drag is one undo step) or, with nothing selected, the active tool with `snap.tool.style.set`, and "Save as default" runs `snap.tool.style.save`; `style::recolor` is what a tray swatch does in Snap. Layers (`snap/layers.rs`) lists the annotations top first: click and Ctrl-click run `snap.annot.select`, a row drag runs `snap.annot.reorder` with an index, and Bring forward, Send back and Delete act on the selection. `snap/controls.rs` has the captions, value slider and preset color row (with "+" for a custom color) that Style and Frame share. |
| `ruler` | The ruler window: `viewport` (undecorated, transparent, sized from `ruler.*`), and `show`: a primary drag on the body moves the window and a drag on an end resizes it, both through `grab` (neither while `ruler.lock`), a middle-click runs `ruler.rotate`. `size_sync` owns the window size: only a resize drag on an end is saved to `ruler.length`, nothing is asked during one, and any other difference (a rotate, a new length, the open menu, a late or stale answer) asks the window for the size the ruler needs. The app keeps the viewport builder at the size the ruler opened at. Right-click opens `ruler/menu.rs`, double-click `ruler/settings.rs`. `ruler.keep_on_top` shows `WINDOW_MENU_HINT` as a toast. `ruler/blur.rs` has the ruler's shape for the blur and `note`, what the Blur Background tooltip and settings subtitle say (`UNAVAILABLE`, or `ALONE` while the ruler is a child viewport); `ShadeApp::sync_blur` asks for the blur from the root viewport's `Frame` each frame, over the ruler's own rect (`ruler::drawn_rect`), held off while the compositor moves it (`ruler::moving`). |
| `loupe` | The eyedropper loupe: a transparent full-screen window over the live desktop that draws only the 210 px magnifier of the frozen screen's pixels (15 × 15 pixels by default, zoom with the wheel or `+` / `-`), the two-tone target, the value pill, the hint bar and the multi-pick bar. The window maps 1:1 onto its monitor's frozen pixels. Pointer, arrows (Shift for 10 px) and Shift precision move the target (view state in egui memory); click or Enter runs `pick.loupe.commit`, Ctrl+click adds, Enter during a multi-pick runs `pick.loupe.finish`. The magnifier stays centered on the pointer, cut off at the monitor's edges, and the pill slides to stay on screen. |
| `select` | Snap's area selector: the frozen monitor drawn 1:1, dimmed outside the selection, a 1 px accent outline with square handles, a size pill, a small magnifier beside the pointer and the hint bar. Drag to select, drag inside to move, handles to resize, arrows (Shift for 10 px) to move, Enter or a double-click runs `snap.select.commit`; Esc is `snap.select.cancel` from the keymap (`select`). In screen mode it commits the whole monitor at once. |
| `monitor` | Which monitor a capture window is on (`Probe` from the root's native window, or a child viewport's monitor size and scale matched against the layout, a tie moved with `SetMonitor`), `area`, its pixels in the frozen desktop, and `Mapping`, the 1:1 map between window points and those pixels. |
| `magnifier` | The round magnifier the loupe and the selector share. |
| `palette_tray` | The tray under the stage: the active palette dropdown (`palette.activate`), its swatches and the recent picks from "Picked today". A swatch runs `pick.set` in Pick and `snap::style::recolor` in Snap; "+" (Pick only) adds the current color (`palette.color.add`, or `palette.create` "My colors" when there is no palette) with an Undo toast. Compact shows the dropdown only. Also the palette reads (`list`, `active`, `get`, `current_hex`) and `add_color` that the library, the mini picker, the loupe and the ruler settings share. |
| `pick/library.rs` | The palettes library: the list column (search, click to activate, right-click Rename… and Delete…, New and Import through `app.choose_file` then `palette.import`), the active palette's header (Export with an overwrite dialog, the palette menu) and its grid of color cards (click runs `pick.set`, drag onto a card or a list row runs `palette.color.move`, right-click Remove) ending in "Add current". Delete asks first; adds and deletes toast with Undo (`palette.undo`). |
| `mini` | The mini picker window (360 × 556). The header has the Adjust and Palettes tabs, the pin (Always on Top, a `WindowLevel` viewport command) and the menu button. `mini/adjust.rs`: the 150 px swatch with the eyedropper (`pick.loupe.open`) and "Was" (`pick.revert`), the value row (entry in the Color Format, Enter runs `pick.set`; `formats::copy_button`; the model dropdown), the sliders (alpha hidden without Show Opacity) and the active palette strip (`palette.activate`, `pick.set`, `palette.color.add`). `mini/palettes.rs`: search, new palette, the active palette as a grid, the others as strips, Import and Export through `app.choose_file`. `mini/menu.rs`: the context menu (right-click on the window or the menu button) and the swatch menu (right-click on a palette color). View state lives in `MiniState`. |

## Slots

Each slot is a function the shell or app calls, so a change to one area stays in its own file
and its snapshot baselines, never the shell. Every function gets a `Cx`:
read with `cx.session()` or `cx.query(id, params)`, change anything with `cx.run(id, params)`,
draw with `cx.tokens`.

| File | Called as | Area it gets |
|---|---|---|
| `pick/stage.rs` | `stage::show(ui, cx)` | The stage inside its margins (top-down), Pick editor view |
| `pick/library.rs` | `library::show(ui, cx)` | The stage, palettes library view (keys in `palettes`) |
| `pick/adjust.rs` | `adjust::show(ui, cx)` | The inspector's scroll area, Adjust tab |
| `pick/formats.rs` | `formats::show(ui, cx)`, `copy_button`, `copy_as` | The Formats tab; the Adjust tab's copy button ("Copy as" menu) and the "Copy as" list under its sliders |
| `palette_tray.rs` | `palette_tray::show(ui, cx, compact, tool)` | The tray strip (left-to-right, padded); `compact` in the narrow layout, `tool` the screen's tool |
| `mini/mod.rs` | `mini::show(ui, rect, cx, state, layout)` returns the window button clicked | The whole mini picker window (`mini::SIZE`, 360 × 556); keys in `pick` |
| `loupe.rs` | `loupe::show(ui, rect, cx, area)` | The whole full-screen loupe window while `session.loupe()` is `Some`; keys in `loupe`; closing it runs `pick.loupe.cancel` |
| `select.rs` | `select::show(ui, rect, cx, area)` | The whole full-screen area selector while `session.selection()` is `Some`; keys in `select`; closing it runs `snap.select.cancel` |
| `snap/stage.rs` | `stage::show(ui, cx, &mut view)` | The stage with an image (margins applied); fills `StageView`; `export_area` for the crop's image target (M3.16) |
| `snap/overlay.rs` | `overlay::show(ui, cx, &mut view)` | The same stage after `stage`: canvas handles, the text caret and input (M3.16) |
| `snap/style.rs` | `style::show(ui, cx)` | The inspector's scroll area, Style tab |
| `snap/looks.rs` | `looks::show(ui, cx)` | The inspector's scroll area, Frame tab: the Looks, on top |
| `snap/frame.rs` | `frame::show(ui, cx)` | The Frame tab, under `looks` |
| `snap/layers.rs` | `layers::show(ui, cx)` | The inspector's scroll area, Layers tab |
| `snap/export.rs` | `export::header(ui, cx, &mut state)` | The header's end (right to left) with an image: the Copy split button and its Export popover; `SaveAs`, the Save as flow |
| `snap/close.rs` | `close::show(ui, cx, &mut state)` | The stage, every frame: the "Keep this screenshot?" dialog while `state.asking`; `close::request` answers the window's close per `snap.close_behaviour` (via `Screen::close_requested`) |
| `ruler/mod.rs` | `ruler::show(ui, rect, cx)` | The whole ruler window; keys in `ruler`. `show_in` takes whether the compositor sizes the window, for tests |
| `ruler/draw.rs` | `draw::paint(painter, rect, style, pointer, tokens)` | The background, ticks and numbers from `shade_measure` in `ruler.foreground`, and the cursor readout in the accent color |
| `ruler/menu.rs` | `menu::open_on(response, origin)`, `menu::show(ui, window, cx, managed)`, `menu::body(ui, cx, fresh)` | The right-click menu: orientation radios, Background (preset swatches, + for settings), Opacity and Length submenus, Keep on Top… (its tooltip names GNOME's window menu), Lock Position, Show Cursor Readout, Settings… and Close, each a `ruler.*` command. It is the ui-kit popover drawn at the pointer in the ruler's own window, which grows right and down for it while it is open (`menu::room`), since a popup cannot leave the 40 px ruler window and a Wayland window cannot place itself. The ruler's keys wait while it is open (`menu::is_open`) |
| `ruler/settings.rs` | `settings::open(ctx)`, `settings::window(ui, cx)`, `settings::body(ui, cx)`, `settings::preview(ctx, style)` | The settings dialog: preset cards, Appearance (colors offering the preset and active palette colors, opacity, thickness, font size), Ruler (orientation, length, lock, readout) and, on GNOME, the Keep on Top note and the menu's Keep on Top… button. Rows run `ruler.*` commands as they change; an opacity drag previews on the ruler and saves once when it ends. The ui-kit `PrefsDialog` in its own undecorated transparent viewport, like the menu |

A screen that needs a rail lists `RailItem`s in `Screen::rail` and handles `rail_clicked`;
inspector tabs are `Screen::tabs` (the shell keeps which one is open).

## Tests

Test it alone with `cargo test -p shade-ui`. The harness tests in `tests/ui/` drive a real
`ShadeApp` on a Fixture session with `shade_ui_kit::testing::TestUi`; other windows are
embedded as egui windows there, so nothing opens on the desktop. `tests/ui/support.rs` has
the helpers, and `tests/ui/snap_support.rs` the ones the Snap tests share (a temporary PNG,
`run`, the commands sent, the document, pointer drags). Snapshot baselines live in `tests/ui/snapshots/`; rewrite them with
`SHADE_UPDATE_SNAPSHOTS=1` (docs/development.md).

## Known limits

- Blocking commands run on the UI thread one frame after the busy state shows. A real worker
  needs `Session: Send`, which needs `shade_engine::history::Change: Send` (one bound; the
  whole workspace compiles with it). `Dispatcher::pump` is the only place to change.
- Real-window behaviour (hidden main window still painting the mini picker, dragging the header
  bar, compositor close, the ruler's transparency, move and resize) is checked by hand on GNOME,
  not in the harness. The harness reads the viewport commands each frame sends.
- The stage re-renders the preview through `snap.render` with `preview` whenever the document
  changes: the engine keeps the frame and screenshot drawn and redraws only the annotations,
  the pixels stay on the session (`Session::snap_preview`, premultiplied, no PNG), and the
  stage uploads only the box that changed. A drag-move frame on a 2560x1440 capture is a few
  ms in release (`crates/engine/tests/engine/snap_preview.rs`). The texture is capped at
  4096 px a side.
- File drop: winit's drag and drop on Wayland is limited, so a drop is checked by hand on
  GNOME; the harness feeds `RawInput::dropped_files`.
- eframe has no window-menu command and only hands out the root viewport's winit window, so
  `ruler.keep_on_top` cannot open GNOME's window menu itself; the ruler names Alt+Space instead.
