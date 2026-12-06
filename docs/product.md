# Product

Anchan bundles three small desktop tools that people reach for many times a day. Each one opens
on its own, fast, from a keyboard shortcut or the tray. They share one look, one settings store
and one set of palettes.

The name comes from anchan (อัญชัน), the Thai butterfly pea flower. Its tea turns from blue to
purple to pink when lime goes in, and the app icon shows those colours as five petals.

- **Snap**: take a screenshot, mark it up, frame it, and copy or save it.
- **Pick**: pick a color from anywhere on screen, adjust it, copy it in any format, and keep it
  in named palettes.
- **Ruler**: a pixel ruler that floats over everything, horizontal or vertical, in any color.

Every action in every tool is a command. Anything a person can do in a window, a script or an
AI agent can do through the CLI or the MCP server (see [architecture.md](architecture.md)).

## 1. Launch modes

Anchan can run in two ways, chosen in Preferences ▸ General:

| Mode | Behaviour |
|---|---|
| **On demand** (default) | Nothing runs until a command starts Anchan. It opens only the tool that was asked for and exits when its last window closes. |
| **Keep running in the background** | Anchan stays resident, so shortcuts open instantly. A tray icon (top bar on GNOME) offers the same entry points. Optional "Start at login". |

In both modes a CLI call reaches the running instance if there is one (single-instance
forwarding over D-Bus on Linux, or a named pipe or socket elsewhere), so the call is fast and
never starts a second copy.

Entry points:

```text
anchan snap --area | --window | --screen [--delay N] [--pointer]
anchan snap --open FILE
anchan snap                    # open the Snap window
anchan pick                    # loupe straight away; the result is copied
anchan pick --window           # open the Pick editor (full size)
anchan pick --mini             # open the mini picker (Pick, mini size)
anchan ruler [--horizontal | --vertical]   # show the ruler
anchan run <command-id> --params '{...}'
anchan mcp
```

`anchan snap --area` captures straight away: the running Anchan (or a new one) takes the
screenshot first, shows its area selector over it, and opens the editor after, so no Anchan
window is in the shot. `--delay` is
in seconds (fractions allowed, at most an hour), and `--open` takes a path relative to where
the command runs. Mixing a capture mode with another mode or with `--open`, or `--delay` and
`--pointer` without a capture, is a usage error (exit code 2).

`anchan ruler` shows the ruler, or raises it when it is already open. `--horizontal` or
`--vertical` saves that orientation first; with neither, the ruler keeps the orientation it was
last left in. A new Anchan started this way shows only the ruler.

**Global shortcuts.** Anchan does not grab keys itself on GNOME. Users bind GNOME custom
shortcuts (Settings ▸ Keyboard ▸ Custom Shortcuts) to the lines above, which is the same model
people already use with other GNOME screenshot tools. Preferences ▸ Shortcuts lists each command
with a copy button and a suggested key. On Windows and macOS Anchan can register the same keys
itself.

**Tray.** Stock GNOME shows tray icons only with the AppIndicator extension. Without it Anchan
still runs in the background, and shortcuts and the CLI still work. The tray menu offers:

- Capture: Area, Window, Full Screen, Capture in 5 seconds
- Color: Pick a Color, Open Palettes
- Show Ruler
- Preferences
- Quit

## 2. Snap

### Capture

- On GNOME Wayland, capture goes through the desktop's screenshot portal, because Wayland
  does not let apps grab the screen themselves.
- **Screen** captures the current monitor only: the monitor the pointer is on, which is where
  the desktop puts Anchan's full-screen capture window.
- **Area** uses Anchan's own selector: a screenshot is taken at once and frozen full screen on
  the current monitor, and the user drags a rectangle with a thin outline and small square
  handles, a dimmed outside, a live size in pixels and a magnifier beside the pointer. Arrows
  nudge it (Shift for 10 px), Enter or a double-click captures, Esc cancels. The result is cut
  from the frozen screenshot, so it is exactly what was shown.
- **Window** uses GNOME's own screenshot UI, since Wayland gives apps no list of windows.
- Other inputs:
  - open a file
  - paste an image or an image file (Ctrl+V)
  - drop an image on the window
  - `anchan snap --open`
- Options: a delay (0, 3, 5 or 10 s, or any value from the CLI) and whether to include the
  pointer.
- After capture, Snap can copy the result to the clipboard straight away, apply the default
  Look, save it to `~/Pictures/Screenshots`, and open the editor. Each is a preference.

### Annotation tools

| Tool | Notes |
|---|---|
| Select | Move, resize and restyle. Click a shape (its outline, or inside a box or oval) to select it and show its style; press and drag moves it in one go. Ctrl-click or a drag box selects several. Delete removes the selection. |
| Pen | Freehand stroke |
| Highlighter | Translucent wide stroke. Shift draws a straight line. |
| Line | Straight line. Shift snaps to 15° steps. |
| Arrow | Width, solid/dashed/dotted, heads (none/end/both), straight/curved/elbow path, contrast outline, shadow |
| Rectangle, Oval | Stroke and optional fill; rectangle corner radius. Shift makes a square or circle. |
| Text | Font, size, bold/italic, alignment, color, background (none/pill/box/outline) with opacity and corner radius. Multi-line. |
| Number | Numbered step badges that renumber themselves when one is removed |
| Hide | Blur, pixelate or redact (solid box). Strength and shape (rectangle, rounded, ellipse). |
| Crop | Crops either the screenshot inside the frame or the whole export. Aspect presets, exact size, snap to window edges. |
| Eyedropper | Picks a color from the screenshot into the active tool or selection |

- Each tool remembers its last style. Editing a selected annotation changes only that
  annotation; "Save as Default" in the Style tab makes its style the tool's default.
- Hides render live from the source pixels. They stay correct when moved or when the frame
  changes, and the hidden pixels never appear in the export.
- A shape looks final while it is being drawn: arrow heads, line caps, the highlighter's
  blending and a hide's effect show during the drag, exactly as they will once it is added.

### Frame

- **Background:** none, solid, gradient or image. Gradients are linear, radial or conic, with up
  to 5 stops, an angle, and presets.
- **Padding, corner radius, shadow and border** (width and color) around the screenshot.
- **Aspect ratio:** auto or a preset. Changing it only adds canvas and never crops.
- **Auto balance margins:** evens out uneven margins.
- **Looks:** saved presets of every frame setting. One Look can apply automatically to new
  captures.

### Output

- Copy the image (Ctrl+C) or copy it as a file.
- Save (Ctrl+S) or Save as.
- Formats are PNG, JPEG and WebP, at 0.5×, 1× or 2× scale.
- Other ways out: drag the image out as a file, "Open with…", or "Upload with command…", which
  runs a user-set shell command and copies its output (for example a URL).
- Closing behaviour is one of Ask, Copy and close, or Close. Ask shows "Keep this
  screenshot?" with Copy and close, Discard and Save as.
- Undo and redo cover every edit, including moves, style changes, deletes, crop and frame
  changes.

### Mini window

For people who only want to grab, copy and go. The main window has a full and a mini size per
tool, swapped in place by one header button (ux-guidelines.md §3). Snap's mini window shows the
screenshot as it will export, its name and size, and Copy, Save and New capture; with nothing
open it offers New capture and Open. A double-click on the preview opens the full editor. Each
tool remembers the size it was left in, so captures keep opening mini once you choose it.

### Later (not v1)

- **Find sensitive text:** on-device OCR finds emails, phone numbers, IPs and keys and hides
  them.
- Text extraction (OCR to the clipboard).
- Pinning a screenshot as a floating window.

## 3. Pick

### Eyedropper

- On Wayland, a screenshot is taken through the portal and kept in memory, and Anchan shows its
  own loupe in a full-screen window on the current monitor. The window shows that screenshot
  1:1, so it looks like the desktop, with the magnifier of the pixels under the pointer over
  it. A click picks the color: it becomes the current color and joins "Recent colors". The same
  design is used on every platform.
- **Show Magnifier** (`pick.magnifier`, on by default, in the mini picker's menu and the Pick
  window's main menu): off, the eyedropper uses GNOME's own picker instead, like other color
  pickers do. It needs no screenshot and no Anchan window, so there is no flash and no
  full-screen window, but no magnifier, nudging or multi-pick either.
- **Loupe:** a rounded square magnifier with a pixel grid, a two-tone center target that is visible on
  any color, and a value pill showing the hex value and coordinates.
- **Keys:**

  | Key | Action |
  |---|---|
  | Click or Enter | Pick |
  | Arrows | Nudge by 1 px |
  | Shift+Arrows | Nudge by 10 px |
  | Shift (hold) | Precision mode |
  | Scroll, or + / - | Zoom |
  | Esc | Cancel, and restore the previous color |

- **Multi-pick:** Ctrl+click adds each color to the active palette. A bar at the top shows what
  has been added, and Enter saves.
- **After a pick:** copy and show, copy only, or show only. `anchan pick` from a shortcut
  defaults to copy and show.

### Editor

- Models: RGB, HSL, HSV, CMYK and OKLCH, plus alpha. Every slider track shows a live gradient
  of that channel against the current color.
- Shift-drag changes brightness and keeps the hue and saturation.
- "Was" shows the color before the current edit, and clicking it restores that color.
- The color is stored in full precision, so values never drift through repeated edits.
- **Text field:** type or paste any supported format. The parser is lenient and accepts hex
  anywhere in a string, a `0x` prefix, and labelled or percentage values. Enter applies the
  value, and Esc reverts it.
- **Copy formats:** hex, rgb in three scales, hsl, hsv, oklch and cmyk. Every format menu
  entry shows the current color already written in that format.
  - Up to three starred formats copy with Ctrl+1, Ctrl+2 and Ctrl+3.
  - Alpha is added automatically when the color isn't opaque.
- The full window also shows tints and shades (11 steps) and harmonies (complement, analogous,
  triadic, split).

### Mini picker

Pick's mini window (the same swap as Snap's, see Snap ▸ Mini window), for people who just want
sliders, keeping everything the earlier Colorpecker app had.

- **Adjust tab:**
  - the swatch on top, with its nearest color name, an eyedropper button and a "Was" chip
  - the value field, a copy button and a model dropdown
  - the sliders
  - a strip showing the active palette or Recent colors; drag to reorder, Delete to remove
- **Palettes tab:**
  - search and a new-palette button
  - "Recent colors" always first, then the palettes in the order you drag them into
  - Recent colors and the active palette expanded as grids, the others as color strips
  - rename a palette by double-clicking its name or from its header's right-click menu (which
    also sets it active or deletes it, with Undo)
  - click a color to use and select it; Delete removes the selected color
  - drag a color to reorder it, or onto another palette to move it there (a color dragged out
    of Recent colors is copied, and nothing drops into Recent colors)
  - Import and Export
- **Right-click menu:** Always on Top (not on Wayland, which ignores it), Show Opacity, Show
  Magnifier, Full Window, Open Snap, Open Ruler,
  Preferences.

### Palettes

- A library of named palettes, each holding named colors. New colors are named automatically
  from the nearest known color name.
- You can add, remove, rename and reorder colors, drag them between palettes, set the active
  palette, and search.
- A "Recent colors" palette fills itself with every pick, newest first (a color picked again
  moves to the front; the oldest go past 100). It is always first and cannot be renamed,
  reordered, made active or added to; its colors can be removed, or copied into a palette.
- Import and export: GIMP `.gpl`, Adobe `.ase`, JSON, CSS/SCSS variables and plain hex lists.
  More formats can come later.
- Kept with the settings in Anchan's one config file, `anchan.json`, which is backed up
  automatically before each session's first change.
- Snap's inspector offers the palettes too: its colors dropdown shows the basic colors,
  Recent colors or any palette.

### Later (not v1, decide)

- Contrast checker (WCAG 2.1 and APCA) with a "fix" suggestion. It is mocked up already.
- The Mix tab (blending two colors).
- A custom format template language.

## 4. Ruler

- The window is the ruler, with no title bar and no border. It is 40 px thick by default, and
  its length is set by dragging an end.
- Pixel units only.
- **Ticks** on both long edges: short every 2 px, medium every 10 px, long every 50 px. Labels
  every 100 px.
- **Cursor readout:** a line and a value box while the pointer is over the ruler.
- **Interactions:**

  | Action | Result |
  |---|---|
  | Drag | Move (works on the first press, even when the ruler was not focused) |
  | Drag an end | Resize (saves the new length) |
  | R or middle-click | Rotate (the length and thickness stay the same) |
  | L | Lock position |
  | Right-click | Menu, at the pointer |
  | Double-click | Settings |
  | Esc | Close |

- **Appearance:** background and tick colors, background opacity (drawn translucent), thickness
  and font. Presets are Paper, Ink, Highlighter and Glass, and palette colors can be used.
- **Blur background** (off by default, in the menu and the settings): the desktop blurs what is
  behind the ruler's shape, so a translucent ruler stays readable over busy content. It needs a
  compositor with the Wayland `ext-background-effect-v1` protocol (GNOME 51, KDE Plasma 6.7);
  elsewhere (X11, older GNOME, Windows and macOS for now) the switch says it is not available.
  The blur shows while the ruler is the window Anchan started with, or the last Anchan window
  open. A ruler beside the main window (full or mini) is not blurred, and the switch says it
  shows when the ruler is Anchan's only window. No preset turns it on. While the ruler is being moved the blur is held off and
  it comes back where the ruler lands: the compositor cannot keep a blur in step with a window
  it is moving, and a stale blur looked worse than none.
- Settings are saved on every change, including orientation, length and position where the
  platform allows it.
- **GNOME Wayland limits:** an app cannot keep itself on top, place its own window, or read the
  pointer outside its window.
  - "Keep on Top…" shows a toast naming Alt+Space, the GNOME shortcut that opens the window
    menu, where Always on Top works (Anchan cannot open that menu for the ruler itself yet).
  - Arrow-key nudging of the window is not possible.
  - A later "measure mode" over a frozen screenshot can bring back keyboard placement and
    pointer tracking.
  - Windows and macOS have none of these limits.

## 5. Platforms and packaging

| Platform | When | Notes |
|---|---|---|
| Linux (GNOME, Wayland first) | v1 | Primary. Fedora is the reference system. X11 sessions are supported where portals work. |
| Windows | Shortly after v1 | Native capture, hotkeys and tray |
| macOS | Shortly after v1 | Screen Recording permission flow needed |

Packaging:
- **Linux:** Flatpak (Flathub) and AppImage. Flatpak is the reference build because it gives the
  portals a stable app identity.
- **Windows:** MSI plus a portable zip.
- **macOS:** a notarized dmg.

App id: `io.github.pkkid.Anchan`. The same string is the D-Bus name (object path
`/io/github/pkkid/Anchan`), the desktop entry and AppStream id, the Flatpak id and the icon name.
It lives in `anchan_core::app`, and the Linux desktop entry, AppStream metainfo and icon are in
`packaging/linux/`. The desktop entry offers Capture Area, Pick a Color and Show Ruler as
actions that run `anchan snap --area`, `anchan pick` and `anchan ruler`.

## 6. Decisions so far

| Date | Decision |
|---|---|
| 2026-11-29 | One app, three tools (Snap, Pick, Ruler), each opening on its own |
| 2026-11-29 | Everything is a command; UI, CLI and MCP share one registry |
| 2026-11-29 | GNOME is the primary platform and must look native; Windows and macOS soon after v1 |
| 2026-11-29 | Background mode with a tray icon is optional; on-demand is the alternative |
| 2026-11-29 | Capture uses GNOME's screenshot portal UI on Wayland |
| 2026-12-01 | Area capture uses Anchan's own selector over a frozen screenshot (GNOME's UI is hard to be precise with and cannot be restyled); window capture keeps GNOME's UI. Screen captures and the loupe cover only the current monitor, and the loupe draws only its magnifier over the live desktop |
| 2026-12-01 | The loupe is a full-screen window drawing the frozen screenshot under its magnifier, not a transparent window over the live desktop: GNOME draws black behind a full-screen window even when it is transparent, and a transparent maximized window cannot cover the top bar (and Wayland does not tell Anchan where it sits, so the pixels could be misaligned). Picking from the top bar is required |
| 2026-12-01 | The mini picker drops its pin and Paste Color: GNOME on Wayland ignores Always on Top from an app, so the menu offers it only elsewhere |
| 2026-11-29 | Global shortcuts are CLI lines bound by the user in GNOME Settings |
| 2026-11-29 | Ship Flatpak and AppImage on Linux |
| 2026-11-29 | Pick v1 includes the zoom loupe, the slider editor and everything Colorpecker had, plus palettes |
| 2026-11-29 | Snap and Pick share one window layout and the palette tray (see ux-guidelines.md) |
| 2026-11-29 | Mini picker: swatch on top, Adjust and Palettes tabs |
| 2026-12-01 | Mini is a size of the main window, not a second window: one header button swaps full and mini in place, per tool (`snap.mode`, `pick.mode`), and Snap gets a mini window too (preview, Copy, Save, New capture) |
| 2026-11-29 | UI is egui on every platform; the whole product stays pure Rust |
| 2026-11-29 | The app is Anchan; Snap, Pick and Ruler are its tools |
| 2026-11-29 | Tasks are tracked as GitHub issues on a project board |
| 2026-11-29 | Tests run locally; GitHub Actions only runs minimal Windows and macOS checks |
| 2026-11-29 | App id and D-Bus name are `io.github.pkkid.Anchan` |
| 2026-11-29 | Settings and palettes share one JSON file, `~/.config/anchan/anchan.json` (the platform config dir elsewhere), with rolling backups beside it |

## 7. Open questions

1. **Default `anchan pick`:** loupe then the mini picker, loupe then the full editor, or loupe
   then just copy?
2. **Ruler:** add a frozen-screen measure mode in v1, or later?
3. **Pick v1 extras:** contrast checker and the Mix tab, in or out?
4. **Snap v1 extras:** Find sensitive text, OCR and pinning, in or out?
