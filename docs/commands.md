# Command catalogue

This file is the source of truth for command ids (see architecture.md §3). It is a first draft:
the params are sketched, and the final schemas come from the Rust param structs. When you add,
rename or change a command, update this file in the same change.

Status column: **available** means the command is registered in `anchan-engine` and runs
today; **planned** means it is designed but not built yet. A test in `crates/engine` keeps this
honest: every registered command must appear here as `available` with a matching label, effect
and needs, and every `available` row must be registered. When you build a command, flip its
row to `available` in the same change.

Effect column: **Q** = Query, **W** = Write, **S** = System, **D** = Destructive (needs
`confirm`). Needs column: **H** = works headless, **Dp** = needs a display, **Wn** = needs the
UI.

## app

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `app.open` | Open tool | `{ tool: snap \| pick \| ruler, mode?: full \| mini }` | S | Wn | available |
| `app.mode` | Switch window size | `{ tool: snap \| pick, mode?: full \| mini }` | W | H | available |
| `app.quit` | Quit Anchan | `{}` | S | H | available |
| `app.about` | About | `{}` | Q | H | available |
| `app.commands` | List commands | `{ filter? }` | Q | H | available |
| `app.appearance` | Appearance | `{}` returns `{ style, accent }` | Q | H | available |
| `app.choose_file` | Choose file | `{ mode: open \| save, title, filters?: [{ name, patterns }], suggested_name? }` returns `{ path }` | S | Dp | available |

- `app.open` asks the UI to open the tool's window, or raise it when open, and returns
  `{ tool }`, plus `mode` for Snap and Pick. It pushes an `OpenTool` request onto the
  session's window outbox (`Session::take_window_requests`, which the UI drains each frame);
  without a window it is `unsupported`. Snap and Pick share the main window; a `mode` is saved
  first, as `app.mode` does, and without one the tool opens in the size it was last left in.
- `app.mode` sets the size the main window shows Snap or Pick in (`snap.mode`, `pick.mode`)
  and returns `{ tool, mode, previous }`. `full` is the whole editor, `mini` a small fixed-size
  window with the tool's essentials; without `mode` it switches to the other size. The main
  window follows the setting of the tool it shows, so the change shows at once. The ruler has
  one size: a `mode` for it is `bad_params` (here and in `app.open`).
- `app.appearance` is `{ style: light | dark, accent }`. `style` is `general.style` when that is
  `light` or `dark`; for `system` it follows the desktop's color scheme, and light when the
  desktop states no preference. `accent` is the desktop's accent color (a color as in pick),
  or `null`. A desktop that cannot say reads as no preference and no accent.
- `app.choose_file` shows the desktop's file chooser and returns `{ path }`, the chosen file;
  it reads and writes nothing, the caller hands `path` to the command that opens or saves. A
  dismissed dialog is `cancelled`, a refused portal `permission_denied`. The title, filter
  names and `suggested_name` are at most 256 characters without control characters;
  `suggested_name` is a plain file name (no `/` or `\`); there are at most 32 filters of 1
  to 32 patterns, each at most 64 characters. Anything else is `bad_params`.

## settings

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `settings.get` | Get setting | `{ key? }` | Q | H | available |
| `settings.set` | Set setting | `{ key, value }` | W | H | available |
| `settings.reset` | Reset setting | `{ key }` | W | H | available |

`settings.get` without a key lists every setting. Each entry is
`{ key, value, default, is_default, accepts }`, where `accepts` describes the type (`bool`,
`choice` with `values`, `text` with `max`, `int` with `min`/`max`, `list` with `values`/`max`,
`color`, `point` with `min`/`max`, `style` with the annotation `kind`). A `color` takes any
text the color parser reads (so a palette color can be pasted) and is stored as uppercase hex,
`#RRGGBB` or `#RRGGBBAA`. A `point` is `[x, y]` or `null`. A `style` is a full style object of
its kind, as `snap.inspect` shows it in an annotation.
`settings.set` and `settings.reset` return `{ key, value, previous }`, so a change is undone by
setting `previous` again; settings have no undo stack of their own. `settings.reset` resets one
key to its default and is not Destructive. An unknown key is `not_found`, a value of the wrong
type is `bad_params`.

Settings live in the `settings` section of `anchan.json` in the config dir, nested by area
(`{"settings": {"general": {"style": "dark"}}}`; see architecture.md §8). Keys Anchan does not
know and their order are kept when it saves; JSON has no comments. A stored value of the wrong
type (including a list naming an unknown format id) reads as the default. A file that is not
valid JSON reads as defaults (`settings.get` reports a `problem`) and is never overwritten, so
changes fail with `io` until it is fixed.

| Key | Values | Default |
|---|---|---|
| `general.background` | bool | false |
| `general.tray` | bool | true |
| `general.autostart` | bool | false |
| `general.style` | system \| light \| dark | system |
| `snap.after_capture.copy` | bool | true |
| `snap.after_capture.save` | bool | false |
| `snap.after_capture.open_editor` | bool | true |
| `snap.close_behaviour` | ask \| copy-close \| close | ask |
| `snap.default_look` | text: a Look name, empty for none | "" |
| `snap.upload_command` | text: a command line, empty for none | "" |
| `snap.colors` | text: the palette the inspector's color rows offer, empty for the basic colors (a palette that is gone shows the basic ones) | "" |
| `pick.after_pick` | copy-show \| copy \| show | copy-show |
| `pick.magnifier` | bool: the eyedropper shows Anchan's magnifier over a frozen screenshot; off, it uses the desktop's own picker (no screenshot, no Anchan window) | true |
| `pick.starred_formats` | list of up to 3 distinct format ids: hex, rgb, rgb_percent, rgb_unit, hsl, hsv, oklch, cmyk | [hex, rgb, hsl] |
| `ruler.orientation` | horizontal \| vertical | horizontal |
| `ruler.length` | int 16 to 16384 (px) | 600 |
| `ruler.thickness` | int 16 to 256 (px) | 40 |
| `ruler.preset` | paper \| ink \| highlighter \| glass: the preset last applied | paper |
| `ruler.background` | color | #FFFFFF |
| `ruler.foreground` | color: ticks and numbers | #000000 |
| `ruler.opacity` | int 0 to 100 (% background opacity) | 85 |
| `ruler.font_size` | int 6 to 48 (pt) | 11 |
| `ruler.lock` | bool: position locked | false |
| `ruler.readout` | bool: show the cursor readout | true |
| `ruler.blur` | bool: blur what is behind the ruler, where the compositor can | false |
| `ruler.position` | point: `[x, y]` px, each -65536 to 65536, or null to let the desktop place it | null |
| `snap.tool` | select \| pen \| highlighter \| line \| arrow \| rect \| oval \| text \| number \| hide \| crop \| eyedropper: the active tool | select |
| `snap.mode` | full \| mini: the size the main window shows Snap in (`app.mode`) | full |
| `pick.mode` | full \| mini: the size the main window shows Pick in (`app.mode`) | full |
| `snap.style.<kind>` | style: one key per drawing tool (pen, highlighter, line, arrow, rect, oval, text, number, hide), a full style object of that kind | the built-in style |

## snap

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `snap.capture` | Take screenshot | `{ mode: area \| window \| screen, delay_ms?, pointer? }` | S | Dp | available |
| `snap.select.commit` | Capture selection | `{ rect }` crops the frozen screen; returns what `snap.capture` does | S | Dp | available |
| `snap.select.cancel` | Cancel capture | `{}` returns `{ selecting: false }` | S | Dp | available |
| `snap.open` | Open image | `{ path }` | W | H | available |
| `snap.paste` | Paste image | `{}` | S | Dp | available |
| `snap.new` | Close current image | `{}` | W | H | available |
| `snap.export` | Save as | `{ path, format?: png \| jpeg \| webp, scale?, quality?, confirm? }` | W (D if overwriting) | H | available |
| `snap.save` | Save | `{}` | W | H | available |
| `snap.copy` | Copy image | `{ as_file?: bool }` | S | Dp | available |
| `snap.upload` | Upload with command | `{}` | S | H | available |
| `snap.open_with` | Open with | `{}` | S | Dp | available |
| `snap.render` | Render preview | `{ scale?, path?, preview?, draft? }` | Q | H | available |
| `snap.inspect` | Describe document | `{}` | Q | H | available |
| `snap.undo` / `snap.redo` | Undo / Redo | `{}` | W | H | available |
| `snap.crop.set` | Crop | `{ target: shot \| image, rect?, aspect? }` | W | H | available |
| `snap.crop.reset` | Reset crop | `{}` (both crops) | W | H | available |
| `snap.rotate` | Rotate | `{ quarter_turns }` | W | H | available |

- The document lives in the session. `snap.capture`, `snap.open`, `snap.paste` and `snap.new`
  replace it and `snap.crop.*` and `snap.rotate` edit it; each is one step on the Doc undo
  stack, so replacing unsaved work is undoable. Each returns the state `snap.inspect`
  describes: `{ open: false }` with no document, else `{ open, width, height, path, format,
  dirty, rotation, crop: { shot, image }, frame, annotations, selection }`. `snap.inspect` adds
  `can_undo` and `can_redo`.
- `snap.capture` waits `delay_ms` (at most 3600000) on the session clock, then captures.
  With a window, `area` and `screen` use Anchan's own selector (Selection, below) and answer
  `{ selecting: true, mode, width, height, scale, monitors }` at once; the document comes
  with `snap.select.commit`. `window`, and every mode without a window (`anchan run`, MCP),
  asks the platform: its own area or window picker (GNOME's screenshot UI), or the whole
  desktop for `screen`, since without a window Anchan cannot tell which monitor is current.
  A cancelled selection answers `cancelled` and changes nothing. Then, per the
  `snap.after_capture.*` settings, it copies the image (best effort: the result's
  `after.copied`, with `copy_error` on failure) and asks the UI to open the Snap window
  (`after.opened`) and saves it as `snap.save` does (`after.saved`, with `save_path`, or
  `save_error` on failure, also best effort). The result adds the
  screen `scale`. A capture or paste starts `dirty`, with no `path`.
- **Selection.** `snap.capture` with a window captures the whole desktop once, without
  interaction (`ScreenSource`), and holds it in the session with the monitor layout
  (`Monitors`), where the UI reads it (`Session::selection`). `width` and `height` are the
  frozen desktop's physical pixels, `scale` its physical pixels per logical pixel (from the
  layout when known), and `monitors` lists each monitor's `name`, logical `x`, `y`, `width`,
  `height` and `scale`, plus `rect`, its pixels in the frozen desktop; the list is empty when
  the platform cannot tell (then the frozen desktop is one monitor). The UI shows the monitor
  its full-screen window lands on, which is the current one. In `area` mode the user drags a
  rectangle there; in `screen` mode the UI takes that monitor's `rect` at once. Either way it
  runs `snap.select.commit { rect }` (frozen-desktop pixels, wholly inside it, else
  `bad_params`), which makes the document from those pixels exactly as a capture does (one
  Doc undo step, the after-capture actions, the same result plus `selecting: false`) and
  closes the selector. `snap.select.cancel` (Esc) closes it and changes nothing. Both are
  `disabled` while no selection is open; a new `snap.capture` replaces an open one.
- `snap.open` reads PNG, JPEG, WebP (first frame) and `.anchan` through `anchan-fs`, by content
  rather than name, which also picks the cap: image files at 256 MiB, `.anchan` files at
  1 GiB, images at 2^28 pixels; over a cap or not one of the formats is `bad_params`, a missing file
  `not_found`. The document starts clean with `path` and `format` set.
- `snap.paste` takes an image from the clipboard, or the first file in it that opens. It never
  keeps the file's path. A clipboard with neither is `not_found`.
- `snap.crop.set` with `aspect` (`"16:9"`) shrinks `rect` to the largest centred fit; a `shot`
  crop with an aspect and no `rect` starts from the whole image. An `image` crop needs a
  `rect`. `snap.crop.reset` is disabled when nothing is cropped. `snap.new`, crops and
  rotation are disabled with no document. A rotation by a multiple of 4 records no step.
- Every way out renders through one renderer, so `snap.export`, `snap.save`, `snap.copy` and
  `snap.render` give the same pixels at the same scale. `scale` is 1/256 to 16 (the UI offers
  0.5, 1 and 2); a render over 65536 px a side or 2^28 px is `bad_params`. None of them record
  an undo step, and all are disabled with no document.
- `snap.render` returns `{ width, height, scale, transform }` plus the PNG as base64 in `png`
  (at most 16 MiB), or, with `path`, writes the PNG to that new file (an existing file is
  `bad_params`) and returns `path` instead. `transform` is `[a, b, c, d, e, f]`, the map from
  source pixels (where annotations live) to render pixels: `x' = a*x + c*y + e`,
  `y' = b*x + d*y + f`. It folds in the crop, rotation and frame, so a UI can place overlays
  on the preview and turn pointer positions back into document coordinates.
- `snap.render` with `preview: true` (for in-process callers such as the stage) keeps the
  pixels on the session instead, premultiplied RGBA in `Session::snap_preview`, and returns
  `{ width, height, scale, transform, changed }`: `changed` is the `{ x, y, width, height }`
  box that differs from the last preview (empty when nothing did), or `null` when that one had
  another size or there was none. It reuses the frame, shadow and screenshot while only the
  annotations (other than redacts) change, so a drag redraws only them. The pixels are those of
  a plain `snap.render`, premultiplied. It cannot take `path`.
- `snap.render` with `draft` (a shape as an annotation's `shape` in `snap.inspect`, such as
  `{ kind: arrow, start, end, style }`) draws it on top of the annotations, exactly as
  `snap.annot.add` would add it, without changing the document, its history or `dirty`. The
  stage passes the shape a drag is drawing, so it looks as it will once added. A draft is
  checked as an annotation is (`bad_params`).
- `snap.export` writes PNG, JPEG or WebP (`format`, else from the extension: `.png`, `.jpg`,
  `.jpeg`, `.webp`). PNG and WebP are lossless with alpha; JPEG (`quality` 1 to 100, default
  90) is laid over white. WebP is at most 16384 px a side, JPEG 65535. Replacing a file
  that exists needs `confirm` (`needs_confirm`). The document then lives in that file: it is
  clean and `snap.save` writes there. The result is the `snap.inspect` state plus
  `saved: { path, format, scale, bytes }`.
- `snap.save` writes the document to its own file at 1x in that file's format (an `.anchan`
  file is written as a document), else as a new PNG named `Screenshot YYYY-MM-DD HH-MM-SS.png`
  (UTC, then ` (2)` and on) in the session's save dir, which the surface sets to
  `~/Pictures/Screenshots` (`anchan-fs` `AppDirs::screenshots_dir`). With no save dir that is
  `unsupported`. It never replaces a file another app changed since Snap opened or last wrote
  it: that is `io` ("changed on disk") and the document stays dirty; Save as still works. It
  returns the state plus `saved: { path, format }`.
- `snap.copy` puts the 1x render on the clipboard, or with `as_file` writes it as a new PNG in
  a folder of its own in Anchan's temp folder (named after the document) and copies that file. It returns `{ copied: image | file, width,
  height }`, plus `path` for a file.
- `snap.upload` writes the 1x render as a PNG, as `snap.copy` with `as_file` does, and runs
  `snap.upload_command` on it through the desktop's launcher (the file is `$1` and
  `$ANCHAN_FILE`; at most 60 s and 1 MiB of output). It returns `{ path, output, copied }`:
  the trimmed output (for example a URL) goes on the clipboard as text, best effort
  (`copy_error` on failure), and empty output copies nothing. A failing, killed or timed-out
  command is `io` with its error output. It is disabled with no document or no command.
- `snap.open_with` writes the same PNG and asks the desktop which app should open it
  (`cancelled` when the chooser is dismissed). It returns `{ path }`.

### snap.annot

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `snap.annot.add` | Add annotation | `{ kind: pen \| highlighter \| line \| arrow \| rect \| oval \| text \| number \| hide, geometry, style?, text? }` | W | H | available |
| `snap.annot.update` | Edit annotation | `{ ids, style?, geometry?, text?, coalesce? }` | W | H | available |
| `snap.annot.move` | Move | `{ ids, dx, dy, coalesce? }` | W | H | available |
| `snap.annot.delete` | Delete | `{ ids }` | W | H | available |
| `snap.annot.reorder` | Reorder | `{ ids, to: front \| back \| forward \| backward \| index }` | W | H | available |
| `snap.annot.select` | Select | `{ ids }` (view state, not recorded in history) | Q | H | available |
| `snap.annot.clear` | Remove all annotations | `{}` | W | H | available |
| `snap.tool.set` | Choose tool | `{ tool }` | W | H | available |
| `snap.tool.style.set` | Set tool default style | `{ tool, style }` | W | H | available |
| `snap.tool.style.save` | Save as default | `{}` | W | H | available |

- Each edit is one step on the Doc undo stack and returns the document state (as
  `snap.inspect`); `add` adds the new `id`. `update` and `move` with the same `coalesce` key in
  a row are one step, so a whole drag undoes at once. An edit that changes nothing (a zero
  move, a reorder that keeps the order, an update to the same values) records no step. `ids`
  are non-empty and unique; an id that is not there is `not_found`. All are disabled with no
  document; `clear` also when there are no annotations.
- `geometry` is in source pixels: `{ points }` for pen and highlighter (1 to 100000 points
  `{ x, y }`), `{ start, end }` for a line, `{ start, end, control? }` for an arrow, `{ rect }`
  (`{ x, y, width, height }`) for rect, oval and hide, `{ origin }` for text and `{ center }`
  for a number. `add` adds on top, styled with the tool's style; `text` is for text only. An
  `update` with `geometry` replaces only the keys given, on one annotation.
- `style` is partial: its keys are laid over the tool's style (`add`, `snap.tool.style.set`)
  or the annotation's own (`update`), and the result must be a valid style of that kind (see
  `anchan_doc::style`), or the edit is `bad_params`. A color may be given as text
  (`"#3584e4"`, `"rgb(53, 132, 228)"`). An arrow's stroke keys (`color`, `width`, `dash`,
  `outline`, `shadow`) may be given flat; they go into its `line`. An `update` of several
  annotations of different kinds (recolor a selection) needs every key to fit each kind.
- An `update` never changes a tool's style. `snap.tool.style.save` (the Style tab's "Save as
  Default") does it once, on request: for each kind in the selection, the style of its first
  selected annotation (bottom to top) becomes that tool's style. It returns
  `{ saved: { <tool>: style } }` with the tools it changed, records no undo step, and is
  disabled with nothing selected or when every selected kind already has its tool's style.
- Number badges are numbered by their order among the badges, so deleting or restacking one
  renumbers the rest, and a new badge is always one more than the badges left (after deleting
  the top badge, the next one takes its number; with none left, it is 1). `reorder` keeps the order of `ids` among themselves: `front` and `back`
  move them to the top or bottom, `forward` and `backward` one step past the next other
  annotation, and an index (0 is the bottom) puts the first of them there among the others,
  clamped to the end.
- `select` sets the selection (empty clears it) and returns `{ selection }`; the state's
  `selection` lists it. It is not on the undo stack and does not mark the document dirty.
  Deleted and undone annotations drop out of it.
- `snap.tool.set` takes select, pen, highlighter, line, arrow, rect, oval, text, number, hide,
  crop or eyedropper, stores it in `snap.tool` and returns `{ tool, previous, style }` (the
  tool's style, or `null` for a tool that draws nothing). A drawing tool clears the selection.
  `snap.tool.style.set` takes a drawing tool (an annotation kind) and returns
  `{ tool, style, previous }`. Tools and their styles are settings, not undo steps, so they
  survive a restart.

### snap.frame

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `snap.frame.background.set` | Background | `{ kind: none \| solid \| gradient \| image, color?, gradient? { type, angle, stops }, image?, path?, coalesce? }` | W | H | available |
| `snap.frame.padding.set` | Padding | `{ percent, coalesce? }` | W | H | available |
| `snap.frame.radius.set` | Corner radius | `{ px, coalesce? }` | W | H | available |
| `snap.frame.shadow.set` | Shadow | `{ size, offset?, opacity?, coalesce? }` | W | H | available |
| `snap.frame.border.set` | Border | `{ width, color?, coalesce? }` | W | H | available |
| `snap.frame.aspect.set` | Aspect ratio | `{ ratio: auto \| "16:9" \| ..., coalesce? }` | W | H | available |
| `snap.frame.balance.set` | Auto balance | `{ on, coalesce? }` | W | H | available |
| `snap.look.list` | List looks | `{}` | Q | H | available |
| `snap.look.apply` | Apply look | `{ name }` | W | H | available |
| `snap.look.save` | Save look | `{ name, confirm? }` | W | H | available |
| `snap.look.delete` | Delete look | `{ name, confirm }` | D | H | available |

- Each `snap.frame.*.set` changes one frame setting of the open document and is one step on
  the Doc undo stack; calls with the same `coalesce` key in a row (a slider drag) are one step,
  and a set that changes nothing records none. Each returns the state `snap.inspect` describes.
  All are disabled with no document. Values are bounded as in the `.anchan` format: `percent`
  0 to 100, `px`, `size` and `width` 0 to 16384, `offset` -16384 to 16384, `opacity` 0 to 1,
  2 to 5 gradient stops in order, an aspect term 1 to 1000.
- `background.set` takes only the fields its `kind` uses: `color` for `solid`, `gradient` for
  `gradient`, and for `image` either `image` (a base64 PNG) or `path` (a PNG, JPEG or WebP
  file, read as `snap.open` reads it). `shadow.set` and `border.set` keep the fields left out.
- Looks are saved sets of every frame setting, kept in the `looks` section of `anchan.json`
  (architecture.md §8), so they last across sessions. Names are unique ignoring case, trimmed,
  1 to 256 characters with no control characters; commands find a Look ignoring case.
- `snap.look.list` returns `{ looks: [{ name, default, frame }], default_look }`, plus
  `problems` when a stored Look cannot be read (it is skipped, and kept in the file).
- `snap.look.apply` sets every frame setting of the open document to the Look's in one Doc
  step and adds `look` (its name) to the state; a missing Look is `not_found`.
- `snap.look.save` saves the open document's frame and returns `{ name, default, frame,
  replaced }`. Looks have no undo, so replacing a Look of the same name fails with
  `needs_confirm` unless `confirm` is true. At most 256 Looks.
- `snap.look.delete` removes a Look for good. It leaves `snap.default_look` alone; a default
  naming no Look applies nothing.
- With `snap.default_look` naming a Look, `snap.capture`, `snap.paste` and `snap.open` of a
  PNG, JPEG or WebP start the new document with that Look's frame, in the same undo step. An
  opened or pasted `.anchan` document keeps its own frame.

## pick

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `pick.eyedropper` | Pick color | `{}` the eyedropper as `pick.magnifier` says: the loupe (`pick.loupe.open`) or one pick through the desktop's picker (`pick.sample`); returns that command's result plus `magnifier` | S | Dp | available |
| `pick.sample` | Pick color | `{ multi?: bool }` picks through the platform eyedropper; returns `{ color, picks, copied }` | S | Dp | available |
| `pick.loupe.open` | Open loupe | `{}` freezes the screen; returns `{ width, height, scale, monitors, picks }` | S | Dp | available |
| `pick.loupe.commit` | Pick pixel | `{ x, y, add?: bool }` returns `{ open, color, picks, copied }` | S | Dp | available |
| `pick.loupe.finish` | Save picks | `{}` ends a multi-pick; returns `{ open, color, picks, copied }` | S | Dp | available |
| `pick.loupe.cancel` | Cancel pick | `{}` returns `{ open, dropped }` | S | Dp | available |
| `pick.get` | Current color | `{}` returns the Pick state | Q | H | available |
| `pick.sample_image` | Sample image | `{ path, x, y, size?: 1 \| 3 \| 5 }` returns a color plus `pixels` | Q | H | available |
| `pick.set` | Set color | `{ value }` (any parsable format) | W | H | available |
| `pick.adjust` | Adjust channel | `{ model: rgb \| hsl \| hsv \| cmyk \| oklch, channel, value, coalesce? }` | W | H | available |
| `pick.alpha.set` | Set opacity | `{ value, coalesce? }` | W | H | available |
| `pick.revert` | Revert to previous | `{}`, disabled when the color is already "Was" | W | H | available |
| `pick.parse` | Parse color | `{ text }` returns a color plus `format` | Q | H | available |
| `pick.format` | Format color | `{ format, color? }` returns `{ format, text }` | Q | H | available |
| `pick.format.list` | List formats | `{}` returns `{ formats: [{ id, label, example }] }` | Q | H | available |
| `pick.copy` | Copy color | `{ format?, starred?: 1 \| 2 \| 3 }` returns `{ format, text }` | S | Dp | available |
| `pick.paste` | Paste color | `{}` returns the Pick state | S | Dp | available |
| `pick.tints` | Tints and shades | `{ steps?, color? }` returns `{ colors }`, lightest first | Q | H | available |
| `pick.harmony` | Harmonies | `{ kind: complement \| analogous \| triadic \| split, color? }` returns `{ kind, colors }` | Q | H | available |
| `pick.contrast` | Contrast | `{ fg, bg }` (later) | Q | H | planned |
| `pick.undo` / `pick.redo` | Undo / Redo | `{}` | W | H | available |

The current color, its model and its "Was" value live in the session. Results:

- **A color** is `{ hex, r, g, b, a, name }`: hex as the `hex` format writes it (with alpha
  when not opaque), the sRGB channels and straight alpha in `0..1` at full precision, and the
  nearest color name.
- **The Pick state** (`pick.get` and every Pick edit) is a color plus `model`, `values` (the
  model's own channels by short name), `in_gamut` and `was` (a color). A new session starts on
  `#3584E4` in `rgb`.
- **Format ids** are `hex`, `rgb`, `rgb_percent`, `rgb_unit`, `hsl`, `hsv`, `oklch` and `cmyk`
  (crates/color/README.md, Formats). `color?` params take any text the parser reads and
  default to the current color.

Behaviour:

- `pick.adjust` moves the current color to `model` first, then changes one channel and keeps
  the model's other values exactly, so a hue survives zero saturation. Channels are `r g b`,
  `h s l`, `h s v`, `c m y k` and `l c h`. Hue is in degrees and wraps; OKLCH chroma runs
  `0..0.4`; everything else `0..1`. Out-of-range values clamp; an unknown channel is
  `bad_params`.
- `pick.set` keeps the current model. An edit that changes nothing records no undo step.
- "Was" is the color before the current edit: each edit sets it to the color it started
  from, but edits that join the step on top of the Pick undo stack (one drag: the same
  `coalesce` key in a row) keep the value from the start of the drag. After the Pick stack is
  undone, redone or cleared, the next edit sets a fresh "Was", even with the old key.
  `pick.revert` sets the color to "Was" in the current model and leaves "Was" as it is. Undo and redo restore the color, model and "Was" together.
- `pick.sample_image` reads a PNG of any color type and changes no state. `(x, y)` must be
  inside the image, else `bad_params`. A square that runs past an edge averages only the
  pixels inside it, and `pixels` says how many. Color is averaged weighted by alpha, so clear
  pixels add no color. A missing file is `not_found`; a file that is not a PNG is
  `bad_params`.
- `pick.copy` writes the current color to the clipboard as text: in `format`, in the
  `starred` slot of `pick.starred_formats` (Ctrl+1..3 in the Pick window), or by default in
  the first starred format. Passing both is `bad_params`; an empty slot is `disabled`. With a
  window it also asks for a "Copied <text>" toast.
- `pick.paste` reads text from the clipboard and sets the color from it, as `pick.set` does
  (one undo step). A clipboard without text is `not_found`; text without a color is
  `bad_params`.

Eyedropper:

- Every finished pick runs the same steps, as one step on the Pick undo stack: a multi-pick
  adds its colors to the active palette; then, per `pick.after_pick`, the last color is
  copied in the first starred format (`copy`, `copy-show`) and Pick is asked to open, in the
  size it was left in (`show`, `copy-show`, only with a window); each color is added to "Recent colors"; and
  the last color becomes the current color. Results carry `color` (the Pick state), `picks`
  (every color picked) and `copied` (`{ format, text }`, or `null`).
- `pick.loupe.open` captures the whole desktop without interaction (`ScreenSource`) and holds
  it in the session with the monitor layout (`monitors`, as in Selection under snap), where
  the UI reads it (`Session::loupe`) to draw the loupe over the monitor its window is on.
  `scale` is physical pixels per logical pixel; `x` and `y` in `pick.loupe.commit` are
  physical pixels of the frozen desktop, and a pixel outside it is `bad_params`. Opening an
  open loupe takes a new screenshot and keeps collected colors.
- `pick.loupe.commit` without `add` picks the pixel and closes the loupe. With `add`
  (Ctrl+click) it only collects the color and keeps the loupe open; that needs an active
  palette (`not_found`), and at most 64 colors are collected. `pick.loupe.finish` (Enter)
  saves what was collected and closes the loupe; a plain commit during a multi-pick saves the
  collection plus its own color. `pick.loupe.cancel` (Esc) closes the loupe and drops what was
  collected: the color, palettes and clipboard stay as before the loupe opened, and nothing
  is recorded. `commit`, `finish` and `cancel` are `disabled` while the loupe is closed.
- `pick.sample` picks through the platform eyedropper (`ColorSampler`) for the CLI and
  agents. With `multi` it keeps picking until the user cancels (at most 64 colors) and adds
  each color to the active palette (`not_found` without one).
- A capture or pick the user dismisses is `cancelled`, and one the portal refuses is
  `permission_denied`; either changes nothing. Without a screen the command is
  `unsupported`.

## palette

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `palette.list` | List palettes | `{ query? }` | Q | H | available |
| `palette.get` | Get palette | `{ name }` | Q | H | available |
| `palette.create` | New palette | `{ name, colors?: [color \| { color, name? }] }` | W | H | available |
| `palette.rename` | Rename palette | `{ name, to }` | W | H | available |
| `palette.delete` | Delete palette | `{ name, confirm }` | D | H | available |
| `palette.activate` | Set active palette | `{ name }` | W | H | available |
| `palette.move` | Move palette | `{ name, to_index }` puts a palette at `to_index` in library order; "Recent colors" stays first | W | H | available |
| `palette.color.add` | Add color | `{ palette?, color, name?, index? }` (the end without `index`) | W | H | available |
| `palette.color.remove` | Remove color | `{ palette?, index }` | W | H | available |
| `palette.color.rename` | Rename color | `{ palette?, index, name }` | W | H | available |
| `palette.color.set` | Change color | `{ palette?, index, color, coalesce? }` | W | H | available |
| `palette.color.move` | Move color | `{ palette?, index, to_index?, to_palette? }` | W | H | available |
| `palette.import` | Import | `{ path, format?: gpl \| ase \| json \| hex, name? }` (default: from the extension, else sniffed from the content) | W | H | available |
| `palette.export` | Export | `{ name, path, format?: gpl \| ase \| json \| css \| scss \| hex, confirm? }` (default: from the extension) | W (D if overwriting) | H | available |
| `palette.undo` / `palette.redo` | Undo / Redo | `{}` | W | H | available |

Palettes live in the `palettes` section of `anchan.json` (architecture.md §7). Results:

- **A palette** (`palette.get`, `palette.create`, `palette.rename`, `palette.activate`,
  `palette.import`) is `{ id, name, active, auto, colors: [{ index, name, color }] }`, where
  `color` is a color as in pick (`{ hex, r, g, b, a, name }`, `name` being the nearest known
  name) and `auto` is `"recent"` for the automatic palette, else `null`.
  `palette.import` adds `format`, the format it read.
- `palette.list` is `{ active, palettes: [{ id, name, active, auto, count, colors: [hex] }] }`,
  plus `problem` when a palette in the file cannot be read. `query` keeps palettes whose name,
  or a color's name or hex, contains it, ignoring case.
- Color edits (`palette.color.*`) return `{ palette, index }`: the palette after the edit and
  the color's position. A move between palettes adds `from`, the source palette.
- `palette.delete` returns `{ deleted: { id, name }, active }`; `palette.export` returns
  `{ path, format, colors, bytes }`.

Behaviour:

- Palettes are named in params, ignoring case. Names are trimmed, unique ignoring case, 1 to
  256 characters, without control characters, and never "Recent colors". Ids are never reused.
- `palette?` defaults to the active palette; without one it is `not_found`. The first palette
  created or imported becomes active. Deleting the active palette makes the next one active
  (else the one before, else none).
- `color` params take any text the parser reads. A color added without a `name` gets the
  nearest known color name, and so do imported colors without a name. `palette.color.set`
  keeps a chosen name; a color still carrying its default name gets the new color's.
- `palette.color.move` counts `to_index` after the color is taken out; it defaults to the end.
  An index past the end is `bad_params`.
- Every edit, `palette.delete` included, is one step on the Palette undo stack;
  `palette.color.set` sent with the same `coalesce` key in a row (one drag) is one step. An edit
  that changes nothing records nothing. Ctrl+Z belongs to the Pick color; the palettes
  library binds it to `palette.undo` (and Ctrl+Shift+Z to `palette.redo`) while it has focus
  (see Keys).
- **"Recent colors"** (`auto: "recent"`) fills itself: each eyedropper pick
  (`pick.sample`, `pick.loupe.commit`, `pick.loupe.finish`) goes first, and a color picked
  again moves to the front instead of showing twice. At most 100 are kept, oldest dropped
  first; nothing ages out. Each pick is stamped with `picked_at` (Unix seconds). Picks are not
  undo steps. It is always first in the library and never the active palette. It cannot be
  renamed, deleted, moved or activated, and takes no colors from commands: its colors can only
  be removed or moved out to another palette. Config files that call it `picked_today` (its old
  name, "Picked today") are read as it.
- `palette.import` reads at most 16 MiB through `anchan-fs`. `css` and `scss` are export only
  (`bad_params`), as is a file that does not parse. A missing file is `not_found`. Without
  `name`, the palette takes the file's palette name, else the file name, with a number added
  when that is taken; an explicit `name` must be free.
- `palette.export` writes atomically through `anchan-fs`, into a folder that must exist. The
  bytes are the same for the same palette every time. Replacing a file that exists fails with
  `needs_confirm` unless `"confirm": true`. An unknown extension without `format` is
  `bad_params`. An export is not an undo step.
- The palettes may take at most 6 MiB of `anchan.json` (three quarters of the 8 MiB it can hold);
  an edit or import past that is `bad_params` and changes nothing.

## ruler

| Id | Label | Params | Effect | Needs | Status |
|---|---|---|---|---|---|
| `ruler.show` | Show ruler | `{ orientation?, length? }` | S | Wn | available |
| `ruler.hide` | Close ruler | `{}` | S | Wn | available |
| `ruler.rotate` | Rotate | `{}` | W | H | available |
| `ruler.orientation.set` | Orientation | `{ value: horizontal \| vertical }` | W | H | available |
| `ruler.length.set` | Length | `{ px, coalesce? }` | W | H | available |
| `ruler.style.set` | Appearance | `{ background?, foreground?, opacity?, thickness?, font_size? }` | W | H | available |
| `ruler.preset.apply` | Apply preset | `{ name: paper \| ink \| highlighter \| glass }` | W | H | available |
| `ruler.lock.set` | Lock position | `{ on? }` | W | H | available |
| `ruler.keep_on_top` | Keep on top | `{}` (opens the window menu on GNOME) | S | Wn | available |
| `ruler.readout.set` | Cursor readout | `{ on? }` | W | H | available |
| `ruler.blur.set` | Blur background | `{ on? }` | W | H | available |

- The ruler's state is its `ruler.*` settings, so every change is saved to `anchan.json` at once
  and a new session reads the same ruler back. Like `settings.set`, the ruler commands have no
  undo stack. `ruler.show` and the commands that change settings return `{ ruler, previous }`: `ruler` holds every ruler setting by its
  short name (`orientation`, `length`, `thickness`, `preset`, `background`, `foreground`,
  `opacity`, `font_size`, `lock`, `readout`, `blur`, `position`), and `previous` holds the fields the
  command set, with the values they had. Setting `previous` again restores them.
- `ruler.show` saves the `orientation` and `length` given, then asks the UI to open or raise
  the ruler (an `open_tool` window request), and returns `{ ruler, previous }`. `ruler.hide`
  (Esc) asks it to close the ruler (`close_tool`) and ends any resize drag, and
  `ruler.keep_on_top` asks it to show the compositor's window menu for it (`show_window_menu`),
  where GNOME offers Always on Top (the egui UI cannot open that menu for a child window yet,
  so it shows a toast naming Alt+Space, the GNOME shortcut that does). Both return `{ tool: "ruler" }`. These
  three need the UI and answer `unsupported` headless, changing nothing.
- `ruler.rotate` (R, or a middle-click on the ruler) swaps horizontal and vertical and keeps
  the length.
- `ruler.length.set` calls sent with the same `coalesce` key in a row (one resize drag) are one
  change: each is saved, and `previous` is the length from before the drag. Any other ruler
  change ends the drag, and so does a length set some other way (`settings.set`, another
  process) between two steps.
- `ruler.rotate` and the flips read the current value from `anchan.json` in the same save, so
  they act on what another process saved meanwhile.
- A command given nothing to change (`ruler.show {}`, `ruler.style.set {}`) saves nothing and
  returns an empty `previous`, so it works even when `anchan.json` cannot be written.
- `ruler.style.set` changes only the fields given, all or none: a bad value is `bad_params` and
  changes nothing. It does not change `ruler.preset`.
- `ruler.preset.apply` sets every style field (background, foreground, opacity, thickness and
  font size) and `ruler.preset`. Paper is a #FFFFFF background with #000000 ticks at 85%, Ink #1E1E1E with
  #FFFFFF at 85%, Highlighter #F6D32D with #1E1E1E at 85%, and Glass #FFFFFF with #FFFFFF at
  25%. All four are 40 px thick with 11 pt numbers. Paper matches the defaults.
- `ruler.lock.set` (L), `ruler.readout.set` and `ruler.blur.set` without `on` flip the current
  value. While `ruler.lock` is on, the ruler refuses both drag-moves and end resizes.
- `ruler.blur` only saves the choice. While it is on, the ruler window asks the compositor to
  blur what is behind its shape (Wayland `ext-background-effect-v1`, GNOME 51 and Plasma 6.7)
  and drops the request when it is turned off. The UI asks through
  `Session::sync_ruler_blur`, window plumbing rather than a command, since it takes the
  window's native handle. Only a ruler in Anchan's root window is blurred (the window the
  process started with, or the last one left open); a ruler opened beside the main window
  (full or mini) is not, and its switch says so. Where the compositor lacks the protocol (X11,
  older GNOME, Windows and macOS for now) the setting stays on but has no effect, and the
  ruler's menu and settings say the blur is unavailable. No preset changes it.

## Keys

The keymap (`anchan_engine::Keymap`) maps a key in a context to a command and its params. It
is built from each command's `keys` plus a small table in `crates/engine/src/keymap.rs` for
bindings that carry params or belong to another context. A key press looks in its context
first, then in `global`, so a context binding shadows a global one. Two bindings for one key
in one context fail the build. Modifiers (`Ctrl`, `Alt`, `Shift`, `Super`) match in any order
and case. A test keeps this table and the keymap in step: every row resolves, and every
binding has a row.

Contexts: `global`, `snap`, `pick`, `ruler`, `palettes` (the palettes library has focus),
`loupe` (the eyedropper's frozen screen), `select` (Snap's area selector) and `text_input`.

| Context | Key | Command | Params |
|---|---|---|---|
| global | Ctrl+Q | `app.quit` | `{}` |
| pick | Ctrl+Z | `pick.undo` | `{}` |
| pick | Ctrl+Shift+Z | `pick.redo` | `{}` |
| pick | Ctrl+1 | `pick.copy` | `{ "starred": 1 }` |
| pick | Ctrl+2 | `pick.copy` | `{ "starred": 2 }` |
| pick | Ctrl+3 | `pick.copy` | `{ "starred": 3 }` |
| loupe | Escape | `pick.loupe.cancel` | `{}` |
| select | Escape | `snap.select.cancel` | `{}` |
| palettes | Ctrl+Z | `palette.undo` | `{}` |
| palettes | Ctrl+Shift+Z | `palette.redo` | `{}` |
| ruler | Escape | `ruler.hide` | `{}` |
| ruler | R | `ruler.rotate` | `{}` |
| ruler | L | `ruler.lock.set` | `{}` |
| snap | Ctrl+Z | `snap.undo` | `{}` |
| snap | Ctrl+Shift+Z | `snap.redo` | `{}` |
| snap | Ctrl+V | `snap.paste` | `{}` |
