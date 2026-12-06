# Architecture

Anchan is an engine-first Rust application. A pure-Rust core owns every behaviour. Thin
surfaces (the desktop UI, the CLI, the MCP server and a local control channel) all reach it
through one function, `Session::execute`. A person in the window, a shell script and an AI
agent can therefore do exactly the same things, and they get the same pixels out.

```text
surfaces   ui (egui, all platforms) · anchan CLI · MCP · control channel
engine     Session, command registry, undo history, keymap, jobs, settings, palette store
core       doc (markup model) · render · canvas (editor behaviour) · color · measure
platform   traits: ScreenSource, Monitors, ColorSampler, Clipboard, Shortcuts, Tray, Notifier,
           Appearance, FileChooser, Instance, Launcher, WindowEffects
backends   linux (portals via ashpd) · windows · macos · fixture (tests, headless)
```

## 1. Workspace

```text
anchan/
  Cargo.toml            workspace, edition 2024, resolver 3, [workspace.dependencies]
  rust-toolchain.toml   pinned stable toolchain
  rustfmt.toml          formatting rules
  clippy.toml           unwrap/expect/panic allowed in tests only
  LICENSE-MIT           MIT
  crates/               each package is named anchan-<folder>, e.g. anchan-core
    core                ids, geometry (f64, physical px + scale factor), color types, errors
    fs                  the only crate that writes files: atomic writes, data/config dirs, trash
    color               conversions (sRGB, HSL, HSV, CMYK, OKLab/OKLCH), parsing, formatting,
                        color names, contrast (WCAG, APCA), palette file formats
    doc                 the Snap document: source image, frame settings, ordered annotations,
                        operations with inverses, serde
    render              CPU renderer: doc -> RGBA. Paths, text, blur, pixelate, frame, shadow.
                        The one renderer for export, clipboard, CLI and thumbnails
    measure             ruler math: tick layout, scale factors, snapping on images
    canvas              toolkit-agnostic editor controller: tool state machines, hit testing,
                        handles, snapping. Takes abstract pointer and key events, emits
                        commands and a display list for overlays
    platform            traits only, plus the Fixture implementation
    platform-linux      ashpd portals (Screenshot, PickColor, Settings, FileChooser, OpenURI),
                        X11 clipboard, D-Bus single instance, the upload command launcher,
                        Wayland window effects (ext-background-effect-v1 blur);
                        later the Background portal and the tray via StatusNotifierItem (ksni)
    platform-windows    later
    platform-macos      later
    engine              Session, registry (cmd/<area>.rs), undo, keymap, settings, palettes
    mcp                 MCP server over the registry
    control             loopback JSON-lines control channel used for single-instance hand-off
    ui-kit              egui tokens and widgets (Adwaita, Fluent and macOS token sets)
    ui                  the egui/eframe frontend for every platform
  apps/
    anchan               the desktop binary and the CLI in one executable
  xtask/                ci, layers, deps, test-layout, flatpak, appimage
  packaging/            flatpak, appimage, later msi and dmg
  docs/                 this spec
  mockups/              FigCraft design file and PNG exports
  notes/                private research, gitignored
```

### Layers

A crate depends only on crates in strictly lower layers (never on one in its own layer).
`cargo xtask layers` enforces this for normal, dev and build dependencies, and a new crate is
registered in `xtask/src/layers.rs` in the same commit. `xtask` sits outside the table: it
depends on no workspace crate.

| Layer | Crates |
|---|---|
| L0 | `core` |
| L1 | `fs`, `color`, `doc`, `render`, `measure` |
| L2 | `canvas`, `platform` |
| L3 | `platform-linux`, `platform-windows`, `platform-macos` |
| L4 | `engine` |
| L5 | `mcp`, `control`, `ui-kit` |
| L6 | `ui` |
| app | `apps/anchan` |

- Only `ui-kit` and `ui` may use egui, eframe, winit or wgpu.
- Only `platform-*` crates may talk to the OS desktop APIs (the `platform` traits crate
  may not).
- Only `fs` writes to disk.
- The engine sees platforms only through the traits in `platform`.

## 2. UI toolkit: egui, pure Rust

Decided 2026-11-29: Anchan is **pure Rust**, with one **egui/eframe** frontend for Linux, Windows
and macOS.

- **One UI codebase.** Windows and macOS ship soon after v1 without a second frontend. The look
  per platform comes from `ui-kit` tokens:
  - Adwaita on GNOME, taking the accent color and dark style from the Settings portal
  - Fluent-like on Windows
  - macOS-like on macOS
- **Reuse.** We reuse the Craft apps' approach: an egui `ui-kit` of tokens and widgets, the
  control channel, and full-window screenshot tests rendered on the CPU.
- **Plumbing we build ourselves**, all in pure Rust:
  - single instance over D-Bus with `zbus`
  - portals with `ashpd`
  - file dialogs through the FileChooser portal with `ashpd`
  - the tray with `ksni` on Linux and `tray-icon` elsewhere
  - our own header bar on GNOME, as client-side decorations
- **No C dependencies.** There is no C/C++ build step, no C-linked system UI library, and no
  GPL/LGPL code. `xtask deps` enforces an allow-list. The OS binding crates (`windows-sys`,
  `objc2`) are allowed in `platform-*`, and in `ui` and `ui-kit` because eframe and winit use
  them. The Linux window system and GPU loaders that eframe brings (`wayland-sys`, `x11-dl`,
  `khronos-egl` and friends) load their libraries at run time and compile no C; their entries
  pin the features that keep it so. Crates for targets Anchan never builds (Android, wasm) are
  listed with that reason.
- **The stack.** `eframe` with the wgpu renderer (no glow), Wayland, X11 and AccessKit, and no
  default fonts or system clipboard; `ui-kit` bundles Adwaita Sans and Adwaita Mono instead.
  `egui_kittest` (without its wgpu feature) runs UI tests headless, and `tiny-skia` holds the
  CPU rasterizer that draws their snapshots.
- **Trade-off accepted.** On GNOME the widgets imitate Adwaita closely but are not libadwaita
  itself, and accessibility comes through AccessKit. `docs/ux-guidelines.md` sets the bar for how
  close they must be.

## 3. Commands

Every user action is a command in one registry. [commands.md](commands.md) is the catalogue.

```rust
pub struct CommandSpec {
    pub id: &'static str,               // "snap.annot.add", "pick.copy", "ruler.rotate"
    pub label: &'static str,            // English label, also the i18n key
    pub menu: &'static str,             // menu path, "" if not in a menu
    pub keys: &'static [(Context, &'static str)], // Context: Global, Snap, Pick, Ruler, TextInput
    pub params: ParamsSpec,             // ParamsSpec::of::<P>(): P's schema and a check
    pub effect: Effect,                 // Query | Write | System | Destructive
    pub history: History,               // Doc | Pick | Palette | None
    pub needs: Needs,                   // Headless | Display | Window
    pub enabled: fn(&Session, &Value) -> Result<(), Disabled>,
    pub run: fn(&mut Session, &Value) -> Result<Value, CmdError>,
}
```

- **Ids** are dotted and lowercase: `area.verb` or `area.object.verb`. The areas are `app`,
  `snap`, `pick`, `palette`, `ruler` and `settings`.
- **Params** are one `#[derive(Deserialize, JsonSchema)] #[serde(deny_unknown_fields)]` struct
  per command, wired in with `ParamsSpec::of::<P>()`, which keeps two functions: `schema`
  (the JSON schema) and `check` (does a value deserialize into `P`). The check validates
  input; the schema documents the command, becomes the MCP tool's
  `inputSchema`, and drives the generated-params fuzz test.
- **Effects:**

  | Effect | Meaning | Examples |
  |---|---|---|
  | `Query` | Reads only | |
  | `Write` | Changes the document, settings or palettes, and is undoable or easily reversed | |
  | `System` | Touches the desktop | capture, clipboard, opening windows, portals |
  | `Destructive` | Cannot be undone from the app | deleting a palette, overwriting a file |

  `Destructive` commands fail with `needs_confirm` unless the params include
  `"confirm": true`. The UI shows a dialog first. The CLI needs `--confirm`.
- **History.** Doc edits, Pick color edits and palette edits each have their own undo stack
  (`History::Doc`, `Pick`, `Palette`). `History::None` commands are not recorded.
  - A recorded command's `run` calls `Session::record` with a `Change` for each change it
    makes. A `Change` holds an inverse or before/after snapshots and knows how to undo and redo
    itself. After `run` succeeds, the engine commits what was recorded as one step on the
    spec's stack. A command that records nothing adds no step.
  - Interactive drags (moving a handle, a slider, a ruler end) send commands with a `coalesce`
    key, a string param. While the key matches the step on top of the stack, and nothing was
    undone or redone since, the changes join that step, so a whole drag is one undo step.
  - An agent can make the same edit in one call.
  - Every new step clears that stack's redo. Each stack keeps at most 200 steps (the cap,
    `Session::undo_mut().set_cap`) and drops the oldest.
  - If `run` fails or panics, the engine undoes what it recorded, newest first, and records
    nothing. If that undo fails too, the command fails with `internal` and says so. If an undo
    or redo fails or panics partway, the part already applied is put back and the step stays
    where it was.
  - `snap.undo`, `pick.undo` and `palette.undo` (and their redo) run one stack each, are
    disabled when it is empty, and return `{ can_undo, can_redo }`.
- **Needs.**
  - `Display` commands (capture, eyedropper, showing a window) need a desktop session.
  - Headless sessions use the Fixture platform, so `snap.capture` with `--screen fixture.png`
    works in CI.
  - `Window` commands need the UI. Headless they answer `unsupported`.
- **Pure view state** stays in the UI and is not a command: zoom, panel sizes, which tab is
  open, hover. The shape a drag is drawing is view state too: the canvas holds it and the
  stage passes it to each `snap.render` as `draft`, so it is never on the session, in the
  document or in history.
- **The UI is thin.** If a screen needs data or an action that no command provides, add the
  command first.

### Execute contract

`Session::execute(id, params) -> Result<Value, CmdError>` is the only way state changes.
`CmdError` is `anchan_core::Error`. It stops at the first failing step:
1. looks up the id (`unknown_command`);
2. validates the params against the params struct, `null` meaning `{}` (`bad_params`);
3. checks the session can serve the command's `needs`, so `Window` commands fail headless
   (`unsupported`);
4. checks `enabled` (`disabled`);
5. enforces confirmation for `Destructive` commands (`needs_confirm`);
6. runs the command, then records history (above). A panic in a command becomes `internal`.

Results are plain JSON-serialisable data from the model, never platform objects. It never
panics to a surface. Every surface prints the same envelope, from `Session::execute_envelope`:
`{"ok": true, "result": ...}` or
`{"ok": false, "error": {"code", "message", "suggestions"?}}`, where `suggestions` lists the
nearest ids for `unknown_command`.

Error codes:

| Code | Meaning |
|---|---|
| `unknown_command` | No such id; nearest ids are suggested |
| `bad_params` | Params fail schema validation |
| `disabled` | The command's `enabled` check failed |
| `needs_confirm` | A `Destructive` command was called without `"confirm": true` |
| `not_found` | |
| `cancelled` | The user dismissed a portal dialog or the loupe |
| `permission_denied` | A portal refused |
| `unsupported` | Not available on this platform or compositor |
| `read_only` | |
| `io` | |
| `internal` | |

## 4. Surfaces

| Surface | How it reaches `execute` |
|---|---|
| UI | Every button, menu item, key and gesture maps to a command id. `canvas` turns pointer events into commands. |
| CLI | `anchan commands [--filter]` lists the registry with its schemas (it runs `app.commands`). `anchan run <id> --params '{...}' [--confirm]` runs one command and prints its envelope as one JSON line. `anchan run script.jsonl` (or `-` for stdin) runs one `{ "id", "params" }` per line on one session and prints one envelope line each, stopping at the first failure unless `--keep-going`. `--screen <png>` gives the session a Fixture screen. Exit codes: 0 all steps succeeded, 1 a command failed, 2 usage error. Shortcut lines like `anchan snap --area` are sugar for `run`. |
| MCP | `anchan mcp [--screen <png>]` (stdio, one JSON-RPC message per line, logs on stderr), on one session. Speaks MCP 2026-07-28 (`server/discover`, version in each request's `_meta`) and the `initialize` handshake of 2025-11-25 and 2025-06-18. Helpers are `command_list`, `command_run`, `command_batch`, `doc_inspect` (runs `snap.inspect`) and `render_preview` (runs `snap.render` scaled so the longest side is at most `max_size`, default 1024, at most 2048, and returns the PNG as MCP image content), plus one tool per command, named from its id with `.` as `_` (`palette_add`), with its params schema as `inputSchema`. Hints come from `effect`: `Query` is read-only and idempotent, `Destructive` is destructive and its schema requires `confirm`. Each result carries the execute envelope as `structuredContent` and as text (for `render_preview`, without the base64 `png`). See `crates/mcp/README.md`. |
| Control channel | A loopback socket with a token file, used for single-instance hand-off and for driving a running app from tests or agents. |

### Windows

Anchan's windows are the main window (Snap or Pick, in its full or mini size), the ruler, the
loupe and the area selector. They are egui viewports of one eframe app (`crates/ui/src/app.rs`). eframe's root
viewport is always one of these real windows, never a hidden helper: Wayland cannot hide a
window, so a hidden root would still show as an empty toplevel (and in the overview and
Alt+Tab).

- The root hosts the window the process starts with: `anchan pick --mini` makes the main window
  the root in its mini size, `anchan ruler` the ruler, `anchan pick` the loupe.
- Full and mini are sizes of the main window, not windows of their own. The tool's mode setting
  (`snap.mode`, `pick.mode`, set by `app.mode`) picks the size: the main window's viewport
  builder follows it, so a swap goes out as a resize (and the resizable flag) of the same
  toplevel, and the full size the person left is kept for the way back.
- The root hosts the window on top: the loupe or the area selector while one is open (they
  cover the whole monitor), else the main window whenever it is open (it covers the ruler).
  The other windows are immediate viewports drawn from the root's frame, and a compositor
  stops giving frames to a fully covered window, so a covered root would freeze every window.
  While a capture window hosts the root, the other windows are not drawn at all (a new
  toplevel would map above it); they come back when it closes.
- When the root's window closes and others stay open, the root takes one of them over (main,
  ruler order). The root is reshaped into that window (title, flags, then its size
  once the compositor has the root out of the maximized or full screen state) and that
  window's own viewport closes. The window that moved gets a new toplevel, so on Wayland
  the compositor places it again.
- Every move of the root sends the new window's min size, max size and resizability again,
  in that order, even when they match what the root last had. On Wayland, winit pins a
  window that stops being resizable (a capture window) to its current size by overwriting
  its stored limits, so the main window back from a capture would otherwise stay that size.
- A launch that opens no window (a capture that only copies or saves) starts no UI at all.

The remaining limit: when the person covers the root with another app's window, Anchan's other
windows stop updating until it is uncovered (eframe gives them no frames). Fixing that needs
deferred viewports.

`scripts/headless-windows.sh` checks this on a headless mutter: it runs launch steps under
`WAYLAND_DEBUG=client` and asserts which toplevels have a buffer after each step.

### Window grabs

Anchan's windows are undecorated, so they move and resize by handing the pointer to the
compositor: a drag on the header bar or the ruler's body sends `ViewportCommand::StartDrag`, a
press on a resize edge or a drag on a ruler end sends `BeginResize`. Both go through
`crates/ui/src/grab.rs`, never straight to egui:

- egui-winit 0.37 drops `StartDrag` unless the window has the keyboard focus, and on Wayland a
  press on an unfocused window arrives before the focus. A move on an unfocused window waits
  until the window reports the focus while the button is still held, and is dropped on
  release. `BeginResize` has no such check and goes out at once.
- The compositor never gives the window the release that ends its grab, so egui would keep the
  widget dragged and ignore the next press. Sending a grab stops egui's drag.
- The grab is followed until the compositor lets go (on Wayland the pointer leaves the window
  when the grab starts and comes back when it ends). The ruler uses that to save only lengths
  from its own resize drags, to never ask for a window size during one, and to hold its blur
  off while it moves.

The ruler owns its window size: the app opens the ruler's viewport at the settings' size and
keeps that builder size for as long as the ruler is open, and `ruler::size_sync` asks for any
later size. eframe sends a viewport's builder size again whenever it changes, so a builder that
followed `ruler.length` would fight every resize drag with the length saved a frame earlier.

Wayland windows cannot place themselves, so a popup that needs more room than its window
cannot be a window of its own (the compositor would center it). The ruler's menu is drawn in
the ruler's own window, which grows right and down from its fixed top left corner while the
menu is open.

### Single instance and launch

`apps/anchan` is both the GUI and the CLI.
- On Linux, owning the D-Bus name `io.github.pkkid.Anchan` (via `zbus`) gives single instance.
- A second `anchan snap --area` forwards its command to the running instance and exits at once.
  This is what makes GNOME custom shortcuts feel instant.
- With no instance running, Anchan starts only the requested tool.
- It exits when the last window closes, unless background mode is on.
- Background mode uses the Background portal on Flatpak and an optional StatusNotifierItem
  tray icon.

## 5. Platform backends

| Need | Linux (GNOME Wayland) | Windows | macOS |
|---|---|---|---|
| Capture | Non-interactive Screenshot portal capture of the whole desktop, cut to the current monitor (screen) or chosen in Anchan's own area selector (area); the portal's interactive UI for window, and for area without a window | Graphics Capture | ScreenCaptureKit |
| Monitor layout | `xdg-output` on a short Wayland connection | Later | Later |
| Eyedropper source | Non-interactive portal screenshot, frozen, shown under and in the magnifier of Anchan's full-screen loupe; PickColor portal as fallback | Screen capture | ScreenCaptureKit |
| Clipboard | X11 `CLIPBOARD` selection over Xwayland, bridged to Wayland by Mutter (text, image and files) | Win32 | NSPasteboard |
| Global keys | User-bound GNOME shortcuts calling the CLI; GlobalShortcuts portal optional | RegisterHotKey | Carbon or event tap |
| Tray | StatusNotifierItem (needs AppIndicator on GNOME) | Shell notify icon | NSStatusItem |
| Ruler window | Undecorated, translucent; move and resize via compositor drag; on top only through GNOME's window menu (Alt+Space), which the app names in a toast | Topmost layered window | Floating NSWindow |
| Appearance | Settings portal (`color-scheme`, `accent-color`) | Registry and UISettings | NSAppearance |
| File dialogs | FileChooser portal | IFileDialog | NSOpenPanel, NSSavePanel |
| Upload and Open with | Upload command through `/bin/sh`; Open with through the OpenURI portal's app chooser | Later | Later |
| Single instance | D-Bus name ownership | Loopback control channel | Loopback control channel |

On Linux, the portals go through `ashpd` on `zbus` (pure Rust, no tokio) behind a
`PortalBackend` seam, so tests run with a fake portal and no bus
(crates/platform-linux/README.md). `anchan_platform_linux::platform()` builds the Linux
`Platform` from the services built so far and fills the rest with Fixture services.

The traits live in `platform` (crates/platform/README.md has the details):

| Trait | Does |
|---|---|
| `ScreenSource` | `capture(CaptureRequest { mode: Area \| Window \| Screen, pointer })` returns a `Screenshot` (RGBA image plus scale factor) |
| `Monitors` | `layout()` returns the `MonitorLayout`: each monitor's name, logical rectangle and scale (empty when unknown) |
| `ColorSampler` | `pick()` lets the user pick one pixel and returns its color |
| `Clipboard` | `read()` and `write()` of text, an image or files |
| `Shortcuts` | `bind`, `unbind`, `bindings`, and `take_activations` for pressed shortcuts |
| `Tray` | `show(TrayMenu)`, `hide`, and `take_clicks` for chosen menu entries |
| `Notifier` | `notify(Notification { title, body })` |
| `Appearance` | `color_scheme()` (`Light`, `Dark` or `NoPreference`) and `accent()` (an optional color) |
| `FileChooser` | `open(FileRequest)` and `save(FileRequest)` return the chosen path, or `cancelled` |
| `Instance` | `acquire()` returns `Primary` or `Secondary`; `forward(InstanceRequest)` from a secondary, `take_requests()` in the primary |
| `Launcher` | `run_command(cmdline, file)` runs the upload command and returns its output; `open_with(file)` hands a file to another app |
| `WindowEffects` | `set_background_blur(window, region \| None)` blurs what is behind a region of one of Anchan's windows, or drops it; `unsupported` where the compositor cannot |

The `Session` holds one `Platform`, a boxed service per trait, set with
`Session::with_platform`.

`WindowEffects` takes a window as its native handles (`NativeWindow`: raw-window-handle's
`HasWindowHandle` and `HasDisplayHandle`, which `eframe::Frame` is). eframe hands those out for
the root viewport only, so the ruler is blurred while the root hosts it (the process started
with it, or it is the last window left open), and not as a child viewport beside the main
window. Each frame `AnchanApp::sync_blur` passes the root's `Frame` and the
ruler's shape (or none when the root hosts another window) to `Session::sync_ruler_blur`, which
asks the platform only when the region changes. While the compositor moves the ruler,
`Session::hold_ruler_blur` asks for no blur and the region comes back when the move ends: the
app draws and commits nothing during a compositor move, so the blur behind it could not follow
the window and showed stale and smeared. The Linux backend (`WaylandEffects`) binds
`ext_background_effect_manager_v1` on that `wl_display` with a separate event queue
(libwayland through dlopen, no C build), and reads the display and surface only while their
handles are borrowed. Calls fail with the shared error codes: `unsupported`, `cancelled`,
`permission_denied`.

**Monitors.** A whole-desktop screenshot (the Screenshot portal on GNOME) holds every
monitor in one image, so the loupe and Snap's area selector need to know which pixels are the
monitor their window is on. `MonitorLayout::pixel_rect` (in `platform`, pure and unit-tested)
scales the union of the monitors' logical rectangles to the image: it holds for one monitor,
monitors side by side, mixed and fractional scales and negative origins. The Linux backend
(`WaylandMonitors`) reads the layout from `xdg-output` on a short Wayland connection of its
own. Wayland gives no pointer position, but the compositor puts a new full-screen window on
the current monitor, so "current" is wherever that window lands: the UI asks winit which
monitor the root viewport's window is on, and matches a child viewport by its monitor's size
and scale (a tie moves the window to the chosen monitor with `SetMonitor`). The window then
maps 1:1 onto that monitor's pixels (`anchan_ui::monitor`).

The Fixture backend implements every trait from files and in-memory state, for tests and
headless runs. A new session starts on a fixture with no screen, so capture and pick answer
`unsupported` until a screen is given (`--screen fixture.png`).

## 6. Snap document and rendering

- A document is the source image plus the frame settings and an ordered list of annotations.
- **Annotation coordinates are in source-image pixels.** Frame changes never misalign them, and
  crop is an annotation-independent operation.
- `render` draws:
  1. the frame (background, padding, shadow, border, corner radius);
  2. the source image;
  3. annotations in order.

  Hides (blur, pixelate, redact) sample the source pixels under them at render time, so they are
  always live. Before step 1 the renderer paints every source pixel under a redact in the
  redact's color, so no later step (resampling, a nearby blur) can read what a redact covers.
- The editor shows a preview rendered at screen resolution. Export renders at full resolution
  through the same code. The preview (`snap.render` with `preview`, `engine/src/preview.rs`)
  keeps the render's base (`Renderer::base`: background, shadow, shot and border, and the
  redacted source) on the session while the screenshot, frame, crops, rotation, redacts and
  scale stay the same, and draws only the annotations on a copy of it
  (`Renderer::render_on`) for each edit. Its premultiplied pixels stay on the session for the
  UI (`Session::snap_preview`, no PNG), with the box that changed since the last one, so the
  stage uploads only that part of its texture. The renderer keeps each blur and pixelate
  patch while renders reuse one base, so a hide that did not change is not blurred again.
- The shape being drawn (the canvas's `DisplayItem::Preview`) is rendered, not sketched by the
  UI: the stage passes it as the preview's `draft`, which the engine adds on top of a copy of
  the document as `snap.annot.add` would. It looks exactly as it will once added (caps, arrow
  heads, highlighter blending, hides over what is under them), and the changed box covers
  where it was and where it is. The Snap screen routes each frame's input to the canvas
  before the stage renders, so a frame shows its own edits.
- Building blocks:

  | Need | Crate |
  |---|---|
  | Paths and fills | `tiny-skia` |
  | Text shaping and raster | `cosmic-text` (with `swash`), bundled fonts only |
  | Codecs | `image` and `png` |
  | Blur and pixelate | our own code in `render` |

- File format: an `.anchan` JSON document that references or embeds the source image. Exports are
  plain images. Optional: embed the document in a PNG chunk so a saved image can be re-edited.

## 7. Colors and palettes

- `color` stores colors as f64 sRGB with alpha, and converts to other models on demand.
  Editing in a model keeps that model's values, so hue survives zero saturation.
- Formatting and parsing are shared by the UI, the CLI and MCP.
- Palettes live in the `palettes` section of the one config file, `anchan.json` (§8), written
  atomically by `fs`. Import and export use the palette file formats in `color`.
  - The config file keeps rolling local backups (§8).
  - Unknown fields are preserved on save.
- The section is owned by the palette store, `anchan_engine::palettes`:

  ```json
  "palettes": {
    "active": 1,
    "next_id": 3,
    "items": [
      { "id": 1, "name": "Brand", "colors": [{ "name": "Blue", "color": { "r": 0.2, "g": 0.5, "b": 0.9, "a": 1.0 } }] },
      { "id": 2, "auto": "recent", "name": "Recent colors", "colors": [{ "name": "Red", "color": { ... }, "picked_at": 1795000000 }] }
    ]
  }
  ```

  - `items` is the library in order. Each item is an `anchan_color::Palette` (name, colors,
    unknown fields) plus its `PaletteId` (an `anchan-core` id, at most 2^53 - 1). `next_id`
    only grows, so an id is never reused, even after an undone create.
  - `active` is the active palette's id, absent when there is none. `auto: "recent"`
    marks the automatic palette of the last 24 hours of picks (at most 64).
  - An item Anchan cannot read is reported and skipped by reads, and blocks every palette
    edit (`io`) so it is never overwritten.
  - Each edit is a list of reversible ops applied in one write and recorded on the Palette
    undo stack. Ops find palettes by id and colors by index and value.

## 8. Settings

- One JSON config file holds the settings and the palettes: `anchan.json` in the platform config
  dir (`$XDG_CONFIG_HOME/anchan/anchan.json`, so `~/.config/anchan/anchan.json`, on Linux; the
  config dirs in crates/fs/README.md elsewhere). `ANCHAN_CONFIG_DIR` moves it. Settings are
  read and written only through `settings.*` commands, so every preference is scriptable.

  ```json
  {
    "version": 1,
    "settings": { "general": { "style": "dark" }, "pick": { "starred_formats": ["hex"] } },
    "palettes": { "active": 1, "next_id": 2, "items": [ ... ] },
    "looks": { "items": [ { "name": "Ocean", "frame": { ... } } ] }
  }
  ```

  `version` is the file format; a file with a higher one (from a newer Anchan) is read but never
  written. Each other top level key is a section owned by one module (`settings` by
  `anchan_engine::settings`, `palettes` by the palette store, `looks` by
  `anchan_engine::looks`), all going through
  `anchan_engine::config::Config`, which reads a section and edits and saves one. The file is
  pretty-printed with a trailing newline so people can edit it.
- Per-tool defaults (each annotation tool's last style, the default Look, the ruler's colors,
  length and orientation) are settings too.
- A Look is a name and a whole `FrameSettings`. Looks have no undo stack: replacing one needs
  `confirm` and deleting one is destructive. A Look Anchan cannot read is reported and skipped,
  never dropped from the file. `snap.default_look` names the Look a capture, paste or opened
  image starts with; it is part of that document's first undo step, and an opened or pasted `.anchan`
  keeps its own frame.
- Keys are typed, with defaults, in `anchan_engine::settings::KEYS` (listed in commands.md).
  A missing or ill-typed value reads as the default.
- Keys Anchan does not know, at any depth, survive a save with their values and order (serde_json
  with `preserve_order`). JSON has no comments, so a hand-written comment cannot survive;
  whitespace is rewritten, and a number is kept by value (a float round-trips exactly, but an
  integer past the 64-bit range becomes a float). A change that changes nothing writes nothing.
  If a hand edit repeats a key, only the last copy is read and kept. Each change re-reads
  the file and writes it atomically through `anchan-fs` with the version it read, so a hand edit
  is never lost. A file that is not valid JSON, not UTF-8, not an object or over 8 MiB is never
  overwritten: reads fall back to the defaults and `settings.get` reports a `problem`.
- Backups: the first change of each session copies the file as it was into
  `<config dir>/backups/` (`anchan.json.<unix-ms, 20 digits>.bak`, newest 10 kept, skipped when identical
  to the newest copy). A backup is the state a session started from, so one bad session can be
  rolled back; a change whose backup fails is not written.
- Settings have no undo stack. `settings.set` and `settings.reset` return the previous value,
  which is how a change is reversed.

## 9. Robustness rules

- Non-test code never panics: no `unwrap`, `expect`, `panic!` or `todo!`. Errors return through
  `Result`.
- Input numbers are hostile, whether they come from command params, files or image headers:
  checked arithmetic, capped allocations, `get()` instead of indexing.
- Never overwrite a file Anchan did not just read; atomic writes only; deletes go to the trash.

## 10. Testing

- New behaviour comes with a test at the lowest crate that fits. Each behaviour is tested once.
- Each crate has at most one integration test binary, `tests/<crate>.rs`, with one module per
  area. Test files are named after what they test, never after a milestone.
- Property tests take their case count from `anchan_core::testing::proptest_cases()` (small by
  default, 256 under `ANCHAN_FULL_TESTS=1`, 1024 under `ANCHAN_DEEP_TESTS=1`) and never write a
  literal above 32.
  `cargo xtask test-layout` checks all three rules.
- Command contract tests that run over the whole registry (`crates/engine/tests/engine/contract.rs`).
  They iterate the live registry, so a new command is covered with no new test:
  - every command rejects hostile params gracefully: non-object params are `bad_params`, and
    empty, wrong-type, out-of-range, huge and deeply nested values never panic or answer
    `internal`;
  - a fuzz test generates params from each command's schemars schema, alone and in random
    sequences over one session; any outcome but `internal` passes;
  - ids are unique and valid, labels are non-empty, and params schemas are closed objects;
  - every `Destructive` command answers `needs_confirm` without `confirm` and changes neither
    the session nor any file;
  - a CLI `run` returns the same envelope as `execute`.

  They run each session on a config in a temp dir, and rewrite every param named `path` to a
  file inside it, so fuzzing never touches files outside. A command that takes a file must
  call that param `path`; a contract test fails on other file-like names.
- `canvas` is tested with synthetic pointer events, and the resulting `render` output is
  compared against fingerprint images at one size. Updating a baseline needs a reviewed diff.
- Platform code is tested through the Fixture backend. Real portals are covered by a short
  manual checklist per release.

### Where tests run

- **Locally, on the development machine:** almost everything. `cargo xtask ci` is the real gate:
  - fmt, clippy, every test, layers, deps, test-layout
  - the Linux and portal checks
  - screenshot and fingerprint tests
  - heavy and fuzz runs

  Run it before every push.
- **GitHub Actions:** only what cannot run on this Linux machine. That means a bare-minimum build
  and core tests on Windows and macOS, kept as short as possible. Nothing that runs locally is
  repeated in Actions.
