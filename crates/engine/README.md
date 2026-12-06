# anchan-engine

Session, command registry, undo history, keymap, jobs, settings and the palette store.
Every surface (UI, CLI, MCP, control channel) changes state only through
`Session::execute(id, params)`, with an id from [docs/commands.md](../../docs/commands.md).

| Module | What it holds |
|---|---|
| `spec` | `CommandSpec` (docs/architecture.md §3) and its builder (`CommandSpec::new` and the `with_*` methods), `Effect`, `History`, `Needs`, `Context`, `Disabled`, `ParamsSpec`, `parse`, `NoParams`. |
| `history` | `Undo` (one stack per `History` target), the `Change` trait, coalescing, the cap. |
| `registry` | `Registry`: specs by id, id validation, nearest-id `suggest`. |
| `session` | `Session` and the execute contract. |
| `pick` | `PickState`: the Pick color (an `anchan_color::ModelColor`), its "Was" value, and `PickChange`, its undo step. |
| `loupe` | `Loupe`: the eyedropper's frozen screen (`Session::loupe`) with its monitor layout, and the colors a multi-pick has collected. |
| `select` | `Selection`: Snap's frozen desktop for its own area selector (`Session::selection`), with the monitor layout and the mode (`SelectMode::Area` or `Screen`), and the crop `snap.select.commit` takes. |
| `snap` | `SnapState`: the Snap document (an `anchan_doc::Document`), the file it came from, its format, dirty flag and annotation selection; `DocChange`, its step on the Doc stack (a whole-state swap, or one `anchan_doc::Op` with its exact inverse); and the PNG, JPEG (zune-jpeg), WebP (image-webp) and `.anchan` readers, capped before any pixels are allocated. |
| `config` | `Config`, the one JSON config file (`anchan.json`): sections, safe saves, backups. |
| `settings` | `Settings` / `SettingsMut`, views of the `settings` section: `KEYS` (typed keys and defaults). |
| `ruler` | The ruler's fields (its `ruler.*` settings), the presets, `RulerDrag`, which groups a resize drag's `ruler.length.set` calls, and `RulerBlur`, `RulerShape` and `blur_region`, the blur request `Session::sync_ruler_blur` last sent and the ruler's rounded shape as rectangles. |
| `palettes` | The palette store in the `palettes` section: `Store` (palettes, ids, the active palette, "Recent colors"), its reversible `Op`s and `PaletteChange`, their undo step. |
| `preview` | `Preview`: the stage's live render (`snap.render` with `preview`, read through `Session::snap_preview`), premultiplied, with the box that changed since the last one; the cache keeps `anchan_render`'s base while only annotations change. |
| `output` | The bridge from `anchan_doc::Document` to `anchan_render::Scene` (frame, crops, rotation, and strokes and shapes; text, numbers and hides join in `item` as render learns to draw them) and `render`, the one render every Snap output uses; `placement` maps source pixels onto a render at any scale (the `transform` of `snap.render`). |
| `looks` | Saved Looks in the `looks` section: read, find, save (replacing needs confirm) and delete by name, keeping unknown keys; `default_frame` for the `snap.default_look` setting. |
| `envelope` | `Envelope`, the JSON every surface prints for one command. |
| `view` | `WindowRequest` (`OpenTool`, `CloseTool`, `ShowWindowMenu`, `Toast`) and `Tool`: the window outbox commands push onto and the UI drains each frame with `Session::take_window_requests`. Without a window, pushes are dropped (there is no UI to act). |
| `keymap` | `Keymap`: resolves `(Context, accel)` to a `Binding { id, params }` from each spec's `keys` plus the `EXTRA` table (bindings with params or in another context), context first, then global. Building fails on two bindings for one accel in one context. docs/commands.md (Keys) lists every binding. |
| `cmd` | The built-in areas, one file each: `cmd/app.rs` (also `app.open`, `app.appearance`, `app.choose_file`), `cmd/settings.rs`, `cmd/pick.rs` (the Pick commands, with `pick.sample`, `pick.copy` and `pick.paste`), `cmd/loupe.rs` (`pick.loupe.*`), `cmd/palette.rs` (the palette library), `cmd/ruler.rs`, `cmd/snap.rs` (the Snap engine core: capture, open, paste, new, inspect, undo, crop, rotate), `cmd/snap_select.rs` (`snap.select.*`, the area selector's commit and cancel), `cmd/snap_annot.rs` (`snap.annot.*` and `snap.tool.*`: annotation edits as `anchan_doc::Op`s, the selection, and the tool, its style as settings and `snap.tool.style.save`), `cmd/snap_frame.rs` (`snap.frame.*` and `snap.look.*`), and `cmd/snap_output.rs` (`snap.render`, `snap.export`, `snap.save`, `snap.copy`, `snap.upload`, `snap.open_with`). |

## The execute contract

`Session::execute` runs these steps in order and stops at the first failure. Errors are the
shared `anchan_core::Error`, so the codes are those of docs/architecture.md §3.

1. Look up the id. Unknown ids fail with `unknown_command`, naming the nearest ids.
2. Validate params by deserializing them into the command's params struct, which uses
   `deny_unknown_fields`. `null` means `{}`; any other non-object fails. Failure: `bad_params`.
3. Check the session provides what the command needs. A `Needs::Window` command in a session
   without a window fails with `unsupported`.
4. Run `enabled(&Session, &params)`. Failure: `disabled`, with its reason as the message.
5. For `Effect::Destructive`, require `"confirm": true` in the params, else `needs_confirm`.
6. Run the command and record its history (below). Its own errors pass through unchanged. A
   panic becomes `internal`.

`execute_envelope` wraps the outcome:

```json
{"ok": true, "result": {"name": "Anchan"}}
{"ok": false, "error": {"code": "unknown_command", "message": "...", "suggestions": ["app.about"]}}
```

`suggestions` appears only for `unknown_command`. The CLI and MCP print this envelope as is.

## Undo history

A command with `history: History::Doc`, `Pick` or `Palette` makes its change undoable like
this:

1. In `run`, change the state, then call `session.record(Box::new(change))`, where `change`
   implements `history::Change` (`undo` and `redo`, each taking `&mut Session`). Record one
   change per thing changed; they are undone newest first.
2. For drags, give the params struct `#[serde(default)] coalesce: Option<String>`. Commands
   sent with the same key in a row merge into one step.

The engine commits the recorded changes as one step after `run` succeeds, clears redo, and
trims the stack to its cap (`Session::undo_mut().set_cap`, default 200). If `run` fails or
panics, the recorded changes are undone. An area gets the functions for its undo and redo
commands from `history::undo_redo_commands!(History::X)`; see `cmd/pick.rs`. Tests:
`src/history.rs` (order, coalescing, redo clearing, cap, rollback).

## Adding a command area

1. Create `src/cmd/<area>.rs` exporting `pub(crate) static COMMANDS: &[CommandSpec]`. Copy the
   shape of `cmd/app.rs`.
2. In `src/cmd/mod.rs`, add its `mod` line and its `COMMANDS` to `AREAS`.
3. In docs/commands.md, flip each row you built from `planned` to `available`. The catalogue
   test fails until registry and doc agree on ids, labels, effects and needs.

Each command has:

- a spec, `CommandSpec::new::<MyParams>(id, label, effect, run)`, which defaults to no keys,
  no history, `Needs::Headless` and always enabled; change those with `with_keys`,
  `with_history`, `with_needs` and `with_enabled`.
- a params struct, `#[derive(Deserialize, JsonSchema)] #[serde(deny_unknown_fields)]` (use
  `NoParams` for `{}`). A `Destructive` command's struct has `#[serde(default)] confirm:
  bool`; a contract test checks for it.
- a `run` function `fn(&mut Session, &Value) -> Result<Value, CmdError>` that starts with
  `let p: MyParams = parse(params)?;`. Return plain JSON data, never platform objects.
- an `enabled` function, or `always`.

## Adding session state

State lives in private fields on `Session` (undo history, settings, the Pick color, the
palette store, the platform handle), each with an accessor, and is set up in `Session::with_registry`. Commands
reach it through `&Session` and `&mut Session`, never globals. The engine sees platforms only
through the traits in `anchan-platform`, never a `platform-*` crate: `session.platform()` returns
the `Platform` handle, and `Session::with_platform` replaces the default fixture (no screen).

A new session holds `Config::in_memory()`. A surface that should keep preferences and palettes
passes `Session::with_config(Config::open_in(&dirs)?)`, which opens `dirs.config_file()`
(`anchan.json`) with rolling backups in `dirs.backups_dir()`. The file is one JSON object: a
`version` number plus one section per owner (`settings`, and `palettes` from the palette
store). An owner reads its section with `Config::section(name)` and changes it with
`Config::edit_section(name, |map| ...)`, which re-reads the file, hands over just that object,
and writes the whole file pretty-printed with `anchan_fs::write` and the version it read. Other
sections and unknown keys are kept in order (serde_json `preserve_order`); comments cannot
be, as JSON has none. The first change of a session backs the file up first. A file that is
not valid JSON, too large, or from a newer Anchan is never written; `Config::problem` says why.
A change that would make the file larger than `MAX_FILE_BYTES` (8 MiB, what `Config::open`
reads) fails with `io` before anything is written or changed in memory, so an undo or redo that
would pass it fails and keeps its step.

Settings are views over the config: `session.settings()` is a `Settings` (get, entry,
problem) and the `settings.*` commands use `SettingsMut` (set, reset). To add a setting, add a
row to `settings::KEYS` and to the key table in docs/commands.md.

The Pick color is `session.pick()`, a `PickState`; only the `pick.*` edits change it, and each
records a `PickChange` with the whole state before and after. `pick.sample_image` reads the
file with `anchan_fs::read` and decodes it with `anchan_platform::RgbaImage::from_png`, the PNG
decoder the Fixture platform already uses, so the engine adds no image dependency.

The Snap document is `session.snap()`, a `SnapState`. Capture, open, paste and new call
`snap::replace`, which swaps the whole state and records the old one, so undo puts back even
an unsaved document. Crop and rotate call `snap::apply` with an `anchan_doc::Op`; the inverse
`Document::apply` returns is what undo applies, so it is exact. Later Snap edits
(annotations, frame) go through `snap::apply` too.

The session has a clock, `session.clock()`. A new session holds a `ManualClock` at the epoch,
so `snap.capture`'s `delay_ms` waits by moving it forward and takes no real time in tests and
headless fixture runs; a real surface passes `Session::with_clock(Arc::new(SystemClock))`.

The palettes are `palettes::Store::read(session.config())`, which also lists any palette it had
to skip. The `palette.*` commands change them with `palettes::edit(session, |store| ...)`: the
closure builds `Op`s (insert, remove, rename, activate, color insert, remove and set), applies
them to the store and returns them with its result; `edit` writes the section once and records
the ops as one `PaletteChange` on the Palette stack. Undo applies the inverse ops in one write,
finding the palette by id and the color by index and value, so a later pick in "Recent colors"
does not throw it off. `palettes::record_picks` adds picks to "Recent colors" without an undo
step; the eyedropper (`pick.sample` and `pick.loupe.*`) calls it. Import and export read and
write files with `anchan-fs` and convert with `anchan_color::palette::{read, write}`.

Test it alone with `cargo test -p anchan-engine`. Unit tests for each execute step live in
`src/session.rs`. Tests over the whole registry live in `tests/engine/`: `contract.rs`
(unique ids and labels, closed schemas, hostile params, schema-driven fuzzing of each command
and of command sequences, and `Destructive` commands answering `needs_confirm` without
changing anything) and `catalogue.rs` (the docs/commands.md check). They loop over the live
registry, so a new command needs no new contract test. They run on a config in a temp dir and
confine every `path` param to it, so name a file param `path`.
