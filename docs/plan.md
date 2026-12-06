# Implementation plan

A short, ordered plan. Each milestone ends with something usable and a clear exit check. Details
live in [product.md](product.md), [architecture.md](architecture.md),
[commands.md](commands.md) and [ux-guidelines.md](ux-guidelines.md).

The stories for each milestone are GitHub issues on the
[project board](https://github.com/users/pkkid/projects/6), grouped by GitHub milestone.

## M0. Decide and scaffold ✅

Done with M1 on one branch; review in [reviews/M0-M1.md](reviews/M0-M1.md).

- Decided: egui, pure Rust, one frontend; tasks tracked as GitHub issues on a project board.
  Remaining open questions are in product.md §7.
- Create the workspace:
  - crates from architecture.md §1 (empty)
  - `apps/anchan`
  - pinned toolchain and clippy config
  - `cargo xtask ci` (fmt, clippy, tests, layers, deps), run locally as the real gate
  - a minimal GitHub Actions job: build and core tests on Windows and macOS only
  - the GitHub project board, with the M1 tasks as issues
- Set the app id and D-Bus name.

**Exit:** `cargo xtask ci` passes on an empty workspace; the layer check rejects a bad
dependency.

## M1. Headless core ✅

Review in [reviews/M0-M1.md](reviews/M0-M1.md).

- `core`, `fs`, `color` (models, parse, format, names), `engine` (Session, registry, execute,
  errors, undo, settings) and the Fixture platform.
- Palette store and `palette.*` commands; `pick.*` commands that don't need a display.
- `anchan commands`, `anchan run` (single command and `.jsonl` scripts) and `anchan mcp`.
- Contract tests over the registry: hostile params, schema fuzzing, unique ids, `needs_confirm`.

**Exit:** an agent can create a palette, add and adjust colors and export a `.gpl` purely
through MCP.
Proven by `apps/anchan/tests/anchan/acceptance.rs`, which drives the real `anchan mcp`.

## M2. Pick on GNOME ✅

Done with M3 and M4 on one branch; review in [reviews/M2-M4.md](reviews/M2-M4.md).

- `ui-kit` (Adwaita tokens and widgets) and `ui`: the shared shell (header switcher, rail,
  stage, inspector, palette tray).
- The Pick editor, formats and palettes library.
- The mini picker (Adjust and Palettes tabs).
- `platform-linux`:
  - the Screenshot portal, used for the frozen-screen loupe
  - clipboard
  - single-instance forwarding, so `anchan pick` from a GNOME shortcut opens the loupe at once

**Exit:** bind `anchan pick` to a key, pick a color from any window, and it is copied and saved
in "Picked today".

Carried from M0-M1 (all done in M2-M4):

- `eframe` and `winit` pull `windows-sys` and `objc2` into `ui`, which `xtask deps` forbids outside `platform-*`. Widen the rule with a written reason, or restructure.
- The real pick command calls `palettes::record_pick` to feed "Picked today".
- The palettes library binds palette undo while it has focus (it has no default key).
- After the Pick undo stack is cleared, a later drag with the same coalesce key keeps a stale "Was". Let the history module say whether the next step joins the current drag.
- The Fixture can script a cancelled capture or pick.
- Review the color name list (pop-culture names such as "Pink Floyd") once the Pick UI shows names.

## M3. Snap ✅

Review in [reviews/M2-M4.md](reviews/M2-M4.md).

- `doc`, `render` (frame, annotations, blur, pixelate, redact, text) and `canvas` (tools,
  handles, snapping, coalesced drags).
- `snap.*` commands; capture through the portal; open, paste and drop.
- The Snap UI: start screen, Style / Frame / Layers tabs, crop, export popover, close dialog,
  Looks.
- Fingerprint tests for `render`, and `canvas` tests driven by synthetic events.

**Exit:** `anchan snap --area` gives a framed, annotated image on the clipboard. `anchan run
snap.export` headless produces the same pixels as Save.

Carried from M0-M1 (both done in M2-M4):

- Move `RgbaImage` out of `anchan-platform` once `render` needs an image type.
- Add the MCP helpers `doc_inspect` and `render_preview` (architecture.md §4).

## M4. Ruler ✅

Review in [reviews/M2-M4.md](reviews/M2-M4.md).

- `measure` and the `ruler.*` commands.
- An undecorated, translucent ruler window with drag-move and resize, rotate, the cursor
  readout and the context menu.
- The settings dialog and presets. "Keep on Top…" explains Alt+Space, because egui cannot open GNOME's window menu.

**Exit:** the ruler works on GNOME Wayland as described in product.md §4, and its settings
survive a restart.

## M5. Background mode and release

- Background mode: an optional tray (StatusNotifierItem), start at login, and the Background
  portal.
- Preferences: General, Snap, Pick and Shortcuts, with copyable commands.
- Packaging: a Flatpak manifest and an AppImage. Also translations scaffolding, accessibility
  checks, a light-style pass and the manual portal checklist.

**Exit:** v1 is published as a Flatpak and an AppImage.

Carried from M0-M1:

- Replace the placeholder icon with real artwork.
- The desktop entry actions (`anchan snap --area`, `anchan pick`, `anchan ruler`) now work (M2-M4); confirm them in the packaged builds.

Carried from M2-M4:

- Run commands that can block on the desktop (portals, captures) on a worker thread, so the window never freezes: `Send` on `history::Change`, then `Dispatcher::pump` (#131).
- Hide Anchan's windows during a capture on Wayland (#137).
- Bind the Snap output keys (Ctrl+C, Ctrl+Shift+C, Ctrl+S, Ctrl+Shift+S, Ctrl+U) and the menu shortcuts the mockups show, then show them in the menus (#156, #162).
- Save a capture as an editable `.anchan` file (#166).
- An `AnchanApp` hook so a forward to a UI primary returns the real result, not `{"queued": id}` (#146).
- An on-accent text token, instead of borrowing the dark `fg` (#124).
- The light-style pass, including `card_bg_raised` and `fg_dim` (#114), and lifting toasts above the palette tray (#155).
- The Palettes library header from the mockup, and reuse the palette widgets in the mini picker (#155, #156).
- Ctrl+V with an empty or undecodable clipboard sends no event in egui-winit, so the key is lost (#131).
- Tick the manual GNOME checks in reviews/M2-M4.md §3 before the portal checklist.

## M6. Windows and macOS

- Pick the frontend approach decided in M0, plus `platform-windows` and `platform-macos`:
  capture, hotkeys, tray and an on-top ruler.
- Packaging: MSI and a notarized dmg.

**Exit:** the same three tools ship on Windows and macOS.

Carried from M0-M1:

- Recycle Bin support in `platform-windows` (trash returns `unsupported` on Windows today).
- Reviewed `xtask/deps-allow.toml` entries for pure Rust `-sys` crates such as `linux-raw-sys`.

## Later

- Contrast checker and the Mix tab.
- Find sensitive text, OCR and pinning.
- Ruler measure mode.
- Custom format templates.
- More palette formats.

Carried from M0-M1:

- A `conflict` error code for files changed on disk (they use `io` today).
- A streaming read in `fs`, so `anchan run` accepts script files over 256 MiB.
- Check the `.ase` Gray and Lab scales against real Adobe files.
- MCP `outputSchema`, resources and tool-list paging.
- Close the two documented race windows in `fs` (version check to rename; trashing a directory or symlink).

Carried from M2-M4:

- Issues: #118 (bounded image reads before the size caps), #119 (airtight control-channel election), #138 (recent screenshots), #144 (layer visibility), #145 (mixed-kind recolor), #158 (image crop on a rotated document).
- Stable palette entry ids, so a pick's undo never removes a later identical entry (#117).
- Restore the clipboard when a pick's config write fails (#117).
- `ruler.show` and `settings.get` re-read settings another process saved (#115).
- Edge snapping while drawing and moving (#129); rounded and ellipse hover and selection outlines (#169).
- Drop coalesced undo steps that change nothing (#122); an undo across a save can show the document as clean (#135).
- One shared slider for the Style and Frame tabs (#161); fold the prefs card into `card.rs` (#160).
- Overlapping gradient stops grab only the later one (#161).
- A loupe backdrop wider than the renderer's max texture size (#141).
- A `TextMeasure` backed by the renderer's text layout (#159).
- Annotations over the antialiased corner of a rounded frame on a transparent background (#163).
- The ui-kit slider can skip one Shift-drag update at an exact value (#142); a 1 px card shadow artifact in the rasterizer (#160).
