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
  - `apps/shade`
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
- `shade commands`, `shade run` (single command and `.jsonl` scripts) and `shade mcp`.
- Contract tests over the registry: hostile params, schema fuzzing, unique ids, `needs_confirm`.

**Exit:** an agent can create a palette, add and adjust colors and export a `.gpl` purely
through MCP.
Proven by `apps/shade/tests/shade/acceptance.rs`, which drives the real `shade mcp`.

## M2. Pick on GNOME

- `ui-kit` (Adwaita tokens and widgets) and `ui`: the shared shell (header switcher, rail,
  stage, inspector, palette tray).
- The Pick editor, formats and palettes library.
- The mini picker (Adjust and Palettes tabs).
- `platform-linux`:
  - the Screenshot portal, used for the frozen-screen loupe
  - clipboard
  - single-instance forwarding, so `shade pick` from a GNOME shortcut opens the loupe at once

**Exit:** bind `shade pick` to a key, pick a color from any window, and it is copied and saved
in "Picked today".

Carried from M0-M1:

- `eframe` and `winit` pull `windows-sys` and `objc2` into `ui`, which `xtask deps` forbids outside `platform-*`. Widen the rule with a written reason, or restructure.
- The real pick command calls `palettes::record_pick` to feed "Picked today".
- The palettes library binds palette undo while it has focus (it has no default key).
- After the Pick undo stack is cleared, a later drag with the same coalesce key keeps a stale "Was". Let the history module say whether the next step joins the current drag.
- The Fixture can script a cancelled capture or pick.
- Review the color name list (pop-culture names such as "Pink Floyd") once the Pick UI shows names.

## M3. Snap

- `doc`, `render` (frame, annotations, blur, pixelate, redact, text) and `canvas` (tools,
  handles, snapping, coalesced drags).
- `snap.*` commands; capture through the portal; open, paste and drop.
- The Snap UI: start screen, Style / Frame / Layers tabs, crop, export popover, close dialog,
  Looks.
- Fingerprint tests for `render`, and `canvas` tests driven by synthetic events.

**Exit:** `shade snap --area` gives a framed, annotated image on the clipboard. `shade run
snap.export` headless produces the same pixels as Save.

Carried from M0-M1:

- Move `RgbaImage` out of `shade-platform` once `render` needs an image type.
- Add the MCP helpers `doc_inspect` and `render_preview` (architecture.md §4).

## M4. Ruler

- `measure` and the `ruler.*` commands.
- An undecorated, translucent ruler window with drag-move and resize, rotate, the cursor
  readout and the context menu.
- The settings dialog and presets. "Keep on Top…" opens GNOME's window menu.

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
- The desktop entry actions (`shade snap --area`, `shade pick`, `shade ruler`) work once their milestones land.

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
- A streaming read in `fs`, so `shade run` accepts script files over 256 MiB.
- Check the `.ase` Gray and Lab scales against real Adobe files.
- MCP `outputSchema`, resources and tool-list paging.
- Close the two documented race windows in `fs` (version check to rename; trashing a directory or symlink).
