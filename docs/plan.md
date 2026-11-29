# Implementation plan

A short, ordered plan. Each milestone ends with something usable and a clear exit check. Details
live in [product.md](product.md), [architecture.md](architecture.md),
[commands.md](commands.md) and [ux-guidelines.md](ux-guidelines.md).

The stories for each milestone are GitHub issues on the
[project board](https://github.com/users/pkkid/projects/6), grouped by GitHub milestone.

## M0. Decide and scaffold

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

## M1. Headless core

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

## M3. Snap

- `doc`, `render` (frame, annotations, blur, pixelate, redact, text) and `canvas` (tools,
  handles, snapping, coalesced drags).
- `snap.*` commands; capture through the portal; open, paste and drop.
- The Snap UI: start screen, Style / Frame / Layers tabs, crop, export popover, close dialog,
  Looks.
- Fingerprint tests for `render`, and `canvas` tests driven by synthetic events.

**Exit:** `shade snap --area` gives a framed, annotated image on the clipboard. `shade run
snap.export` headless produces the same pixels as Save.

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

## M6. Windows and macOS

- Pick the frontend approach decided in M0, plus `platform-windows` and `platform-macos`:
  capture, hotkeys, tray and an on-top ruler.
- Packaging: MSI and a notarized dmg.

**Exit:** the same three tools ship on Windows and macOS.

## Later

- Contrast checker and the Mix tab.
- Find sensitive text, OCR and pinning.
- Ruler measure mode.
- Custom format templates.
- More palette formats.
