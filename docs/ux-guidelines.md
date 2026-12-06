# UX guidelines

How Anchan looks and behaves. The mockups in `mockups/anchan.figcraft` are the visual reference.
This file holds the rules behind them.

## 1. Principles

1. **Fast in, fast out.** A shortcut opens exactly one tool, with focus where the work starts.
   The common path takes one action: capture, then the image is already on the clipboard; pick,
   then the color is copied.
2. **Native first.** On GNOME, Anchan should look like a core GNOME app. Its egui widgets follow
   Adwaita's shapes, spacing, header bars, accent color and dark and light styles, and it uses
   GNOME's portals and dialogs where they exist. On Windows and macOS, follow those platforms' conventions over our own.
3. **One family.** Snap and Pick share one shell and one set of components, so learning one
   teaches the other. The Ruler is the exception, because the ruler is the whole window.
4. **Everything visible is a command.** Every control maps to a command id, so the UI never does
   something an agent cannot.
5. **Nothing is lost.** Every edit is undoable. Closing never discards work without asking
   (unless the user chose that). A pick is never lost, because it is on the clipboard and in
   "Recent colors".
6. **Live, not modal.** Changes preview as you drag. Popovers beat dialogs. Dialogs are only for
   decisions (closing unsaved work, deleting a palette).

## 2. The shared shell (Snap and Pick)

```text
+-----------------------------------------------------------------------------+
| [Snap|Pick|Ruler]  [tool actions]       Title / subtitle     [Primary] [≡][x]|  header 48
+-------------+------+--------------------------------------------------------+
|  Tool grid  | rail |                                                        |
|  (Snap)     | (OSD)|                     Stage                              |
|  Inspector  |      |                                                        |
|  tabs       |      |                [floating OSD pill]                     |
|  sections   +------+--------------------------------------------------------+
|  340 px     | Palette tray (Pick): [palette ▾] swatches ... | Recent ... [+] |  64
+-------------+---------------------------------------------------------------+
```

- **Header bar** (48 px):
  - At the start: the tool switcher, a segmented control with icon and label (Snap, Pick,
    Ruler), then tool-level actions such as New capture and Open.
  - In the center: the title and a subtitle, for example the file name and size, or the color
    name and palette.
  - At the end: the primary action (accent: Copy in Snap, Pick color in Pick), secondary icon
    buttons, the mini-window button (§3), the main menu and the close button.
- **Tools:**
  - Snap's tools sit at the top of the inspector, above its tabs, in two rows of six: 40 px
    tall buttons sharing the inspector's width, 4 px apart, with 16 px icons, then a rule.
    The rows read in rail order, so crop and the eyedropper end the second row.
  - Pick's two views (Editor, Palettes) float as a vertical pill on the left of the stage,
    with 40 px buttons. A narrow window shows Snap's tools that way too, with a separator
    between the drawing tools and the utility tools.
  - The active tool gets an accent fill. Each tool has a tooltip with its name and key.
- **Stage:**
  - The work area, in the view background color. Content is centered with generous margins.
  - Zoom, undo, redo and delete live in a floating OSD pill at the bottom center. With the crop
    tool active it adds the crop target toggle, Apply and Reset (§7).
- **Inspector:** 340 px wide, on the left of the window, in the sidebar color.
  - It opens with a segmented tab row: Snap has Style, Frame and Layers; Pick has Adjust,
    Formats and Mix.
  - Content is grouped under small caps labels or inside cards of rows (title, optional
    subtitle, trailing control).
  - Style follows the active tool, or the selection when there is one, and its title says which
    ("Arrow · 1 selected").
- **Palette tray** (Pick only):
  - A 64 px strip under the stage. It holds the active palette dropdown, its swatches and the
    recent colors. Clicking loads the color and "+" adds the current color.
  - Snap has no tray, so its stage runs to the bottom of the window. Its colors live only in
    the inspector: a dropdown above the first color row (Basic, Recent colors, then every
    palette, remembered in `snap.colors`) chooses what every color row and the fill row
    offer. A swatch recolors the selection or sets the tool color.
- **Narrow windows** (under 900 px): the inspector becomes an overlay sidebar on the left,
  toggled by an "Inspector" button in the header. Snap's tools float as the rail, and the
  tray collapses to the active palette only.
- **Switching tools:** Snap and Pick share the main window, so the switcher swaps the screen in
  place. Ruler opens its own window and the switcher stays on the current tool.
- **Busy and errors:** while a command waits on a desktop dialog (the file chooser), the header
  shows a spinner with the command's name. Commands that take a screenshot (the eyedropper,
  GNOME's color picker, captures) show none, since the screenshot would catch it. A command
  that fails shows its message as a toast; a dismissed dialog shows nothing.
- **Window chrome:** Anchan draws its own decorations (`ui-kit` `widgets::window`), so it also
  draws the window's shape and edges, as libadwaita does:
  - The window is transparent and painted as a rounded rectangle (the `toplevel` radius, 12)
    with a thin `border` outline. Whatever paints into a corner rounds it too: the header bar
    its top corners, the tray (or Snap's stage) and the inspector the bottom ones.
  - Maximized or full screen, the corners are square and the outline goes. Tiled windows keep
    their rounded corners, since the windowing layer does not report tiling.
  - An invisible 6 px band inside every edge resizes the window, with the matching resize
    cursor. The 16 px nearest each corner resize from the corner. The band sits inside the
    header bar's padding, so it never covers a window button, and the minimum size (360 × 400)
    holds. A maximized or full screen window has no band.
  - A mini window (§3) gets the same rounded shape and outline, but stays a fixed size, with no
    resize band.
- **Closing:** Anchan quits when its last window closes. Closing the main window while the
  ruler is open only hides it.

## 3. Mini windows

Snap and Pick each have two sizes of the one main window: **full** (the shell, §2) and
**mini**, a small fixed-size window with the tool's essentials. One header button swaps them
in place (`app.mode`): collapse (`close_fullscreen`) beside the main menu in the full window,
expand (`open_in_full`) at the start of a mini window's header. Each tool remembers its own
size (`snap.mode`, `pick.mode`), so Snap can stay mini while Pick opens full; a new install
opens both full. The swap keeps the window where it is and the full size the person left. A
mini window has no tool switcher; its header bar is the window's drag handle.

- **Snap mini** (400 × 380), wide enough for the close dialog:
  - **Header:** expand, the title "Snap", close.
  - **With a screenshot:** the preview as it will export (annotations and frame), fit on the
    view background; the file name and size; then Copy (accent), Save and New (an area
    capture). A double-click on the preview opens the full editor.
  - **Without one:** "No screenshot yet", then New capture (accent) and Open.
  - Closing with unsaved work asks "Keep this screenshot?" as the editor does.
- **Mini picker** (360 × 556): a compact Pick for quick work.
  - **Header:** expand, a two-tab segmented control with icons (Adjust, Palettes; their names
    are tooltips), the title, a menu and close.
  - **Adjust tab:**
    - the swatch on top (100 px tall), with the color name (on the line of the "Was" chip),
      round copy and eyedropper buttons (copy writes the color in the entry's format), and a
      "Was" chip;
    - the value row (entry with a format dropdown at its right end, model dropdown);
    - the slider block;
    - the palette strip: the active palette, or "Recent colors" when chosen in its dropdown
      (shown only, never active). In a palette, drag a color to reorder it and Delete removes
      the selected one; Recent colors is read only here.
  - **Palettes tab:** search and new; "Recent colors" first (no add cell, no header menu; elsewhere the add cell is a
    faint tile shaped like a swatch with a "+", as a thin dashed outline does not draw cleanly
    that small),
    then the library in its own order. Recent colors and the active palette start expanded as
    grids, the others as cards with a color strip. A collapsed card is one target and its
    hover covers the whole card; an expanded card's header hovers alone, rounded at the top.
    Double-click a palette's name, or right-click its header, to rename it in place (Rename…,
    Set as Active Palette, Delete Palette with Undo in the toast). Drag a header to reorder:
    an accent line shows where it lands, never above Recent colors. A click on a color selects
    it (its ring) and Delete removes it. Drag a color to move it: an accent bar shows the gap
    it lands in (in front of the color under the pointer, or last on the add cell), and a
    collapsed card outlines to take it at its end; the color rides along under the pointer.
    Out of Recent colors it is copied, and Recent colors takes no drop. Import and Export at the bottom, with the same
    padding under them as above the list.
  - Right-click anywhere, or the header's menu button, opens the context menu (Always on Top,
    Show Opacity, Show Magnifier, Full Window, Open Snap, Open Ruler,
    Preferences). Right-click on
    a palette color opens the swatch menu (Use Color, Rename…, Move to Palette, Set as Active
    Palette, Remove).
  - Always on Top asks the compositor for the window level. GNOME on Wayland ignores that, so
    the menu leaves it out there.
  - The value entry's chevron opens the format popover: radio items with no heading, each the
    current color in that format; the choice is the format the entry writes the color in. The entry
    keeps room for the chevron, so typing, selecting and copying in it work as in any entry.
- **Ruler:** an undecorated window. Its only chrome is its right-click menu and the settings
  dialog.

## 4. Design tokens

Start from libadwaita's named colors and never hard-code a color in a widget. On GNOME, take the
accent color and the dark or light style from the system. These are the dark values used in the
mockups:

| Token | Dark value | Use |
|---|---|---|
| `window_bg` | `#222226` | Window background |
| `view_bg` | `#1b1b1e` | Stage |
| `headerbar_bg` | `#2e2e32` | Header bar, tray, floating rails |
| `sidebar_bg` | `#28282c` | Inspector |
| `card_bg` | `#ffffff0f` | Cards, list rows |
| `card_bg_raised` | `#ffffff17` | Expanded or emphasised cards |
| `popover_bg` | `#38383d` | Popovers, menus, dialogs |
| `segment_track_bg` | `#ffffff14` (light `#0000062a`) | Segmented control track |
| `segment_active_bg` | `#5e5e64` (light `#ffffff`) | Active segment, raised on the track |
| `border` | `#ffffff1a` | Separators, outlines |
| `fg` | `#ffffff` | Primary text |
| `fg_dim` | `#ffffff99` | Secondary text, labels |
| `accent_bg` | `#3584e4` (system) | Primary buttons, active tool, switches |
| `accent_fg` | `#add1ff` (from the accent) | Links, accent text, focus rings |
| `destructive_bg` | `#c01c28` | Discard, Delete |

- **Radius:**

  | Element | Radius |
  |---|---|
  | Window corners (`toplevel`) | 12, square when maximized or full screen |
  | Dialogs, toasts and floating rails (`window`) | 14 |
  | Cards and popovers | 12 |
  | Buttons and entries | 8 |
  | Segmented control items | 7 |
  | Swatches | about 28% of size, or round |

- **Spacing:** a 4 px grid. Panel padding 16 to 20, card rows 46 px (56 with a subtitle),
  controls 32 to 36 px tall.
- **Type:** the system UI font (Adwaita Sans on GNOME) and the system monospace for values
  (hex, numbers, CLI lines).

  | Text | Style |
  |---|---|
  | Titles | 15 to 18 bold |
  | Body | 13 |
  | Labels | 12 medium, small caps style, dim |
  | Captions | 11 to 12 dim |

- **Elevation:** floating rails, OSD pills, popovers and the loupe get the large soft shadow.
  Knobs and swatches get the small one. Never use borders for depth when a shadow will do.
- **Light style:** every token has a light counterpart from libadwaita. Mockups are dark
  first; light must be checked before a screen is approved.

## 5. Components

| Component | Rules |
|---|---|
| Segmented control | For 2 to 5 exclusive choices, in a `segment_track_bg` track. The active item is raised in `segment_active_bg` with a soft shadow and a medium label; the others use dim labels. The raised fill keeps at least 1.4:1 luminance contrast against the track in both styles. Icons only when every icon is unambiguous, otherwise labels. |
| Color slider | 14 px pill track whose fill is the live gradient for that channel. The 20 px knob is filled with the current color and has a white ring. A numeric entry sits to its right, and a mono channel letter to its left. Alpha sits over a checkerboard. Shift-drag locks hue. Double-click the knob to reset to the "Was" value. |
| Swatch | Rounded square or circle with a faint ring. Selected gets a 2 px foreground ring outside a 3 px gap. A tooltip shows the name and hex. Draggable between the tray, palettes and annotations. |
| Card of rows | Adwaita-style boxed list. Title left, optional subtitle, trailing switch, value, button or chevron. |
| Popover menu | Items are 32 px tall, with accelerators right-aligned and dim. Radio and check marks are in a leading column, and submenus get a trailing chevron. Format menus show live values as item labels. |
| OSD pill | Floating, rounded 14, icon buttons in groups with thin separators. |
| Icons | 16 px, in the current text color. Tool, layer, OSD and view icons, Copy (`content_copy`), Save (`download`), New capture (`photo_camera`) and the mini-window swap (`open_in_full`, `close_fullscreen`) come from Google's Material Symbols Rounded (weight 400, fill 0, optical size 20), bundled as a small subset; the window and menu chrome (close, minimize, maximize, menu, chevrons, check, plus) is drawn as strokes. Pick each icon by meaning, never a letter or a Unicode stand-in. |
| Value pill | Dark translucent capsule for readouts over content: loupe value, ruler readout, multi-pick bar, hint bar. |
| Hint bar | Bottom-center pill listing keys as small key caps followed by dim verbs. Shown in full-screen modes (loupe, crop, measure). |
| Handles | Selection: dashed accent outline, 10 px white round handles with an accent ring, plus a filled accent handle for bend or special points. |

## 6. Interaction rules

- **Keyboard:**
  - Every tool has a single-key shortcut while the canvas has focus (V select, P pen, H
    highlighter, L line, A arrow, R rectangle, O oval, T text, N number, B hide, C crop, I
    eyedropper).
  - Ctrl+Z / Ctrl+Shift+Z undo and redo, Ctrl+C copies the main output, Ctrl+S saves,
    Ctrl+V pastes, and Esc steps back (cancels a drag, clears the selection, closes a popover).
- **Modifiers:**
  - Shift constrains: 15° angles, squares and circles, straight highlighter lines, the hue lock
    on sliders, precision in the loupe.
  - Alt draws from the center.
  - Ctrl adds to the selection, or multi-picks in the loupe.
- **Mouse wheel:**
  - On the stage, Ctrl+wheel zooms.
  - With a size-based tool active, the wheel changes the tool size.
  - In the loupe, the wheel zooms.
- **Drag and drop:**
  - Images onto Snap open them. Swatches onto annotations recolor them.
  - Colors onto the tray or palettes add them. Anchan's image can be dragged out as a file.
- **Feedback:**
  - Toasts for completed background actions ("Copied", "Saved to Pictures/Screenshots",
    "Added to Anchan Brand"), always with Undo when the action changed data.
  - A confirmation with nothing to undo ("Copied", "Saved as default") leads with a check icon
    in the accent color.
  - A toast stays 5 seconds, long enough to read after the action, then fades out over its last
    0.4 seconds. The pointer over it holds it fully shown. One shows at a time; the rest wait.
  - No toasts for things the user can see happen.
- **Confirmation:** only for destructive or unrecoverable actions, using an Adwaita-style alert
  dialog with the safe choice as the default. Never ask "Are you sure?" for undoable edits.
- **Persistence:** remember the last tool, each tool's style, the inspector tab, window sizes,
  the ruler's position, length, orientation and colors, and the active palette.

## 7. Tool specifics

### Snap
- The framed image is always centered and fits the stage on open (Fit). The zoom is shown in the
  OSD.
- **Start screen** (no image): large capture mode cards (Area, Window, Screen), delay and pointer
  options, recent screenshots, and default capture settings in the inspector.
- **Area selector:** full screen on the current monitor over the frozen screenshot, drawn 1:1.
  - Before a selection the whole monitor is dimmed (ink at 50%) under a crosshair. A drag
    draws the selection; the outside stays dimmed and the selection shows the frozen pixels
    undimmed, with a 1 px accent outline and eight 7 px square handles (paper fill, accent
    edge; the side handles hide on a small selection).
  - A value pill reads the size in pixels (`640 × 360`) under the selection, or above it
    when there is no room.
  - There is no magnifier; the crosshair and the size pill are enough to aim.
  - Drag inside moves, handles resize, a click outside clears. Arrows move 1 px and
    Shift+arrows 10 px; Enter or a double-click captures, Esc cancels. The hint bar lists
    these and hides during a drag.
  - Screen captures use the same window but take the whole monitor at once, so nothing is
    seen.
- **Crop:** dims the outside to 65% black, shows a rule-of-thirds grid while dragging, and uses
  corner brackets as handles. Apply and Reset live in the OSD, and Enter applies.
  - While the crop tool is active the OSD also has a "Crop the whole export" toggle: off crops
    the screenshot inside the frame, on crops the whole framed export. Switching it drops a crop
    in progress. On a rotated document the toggle is hidden and crop works on the screenshot.
- **Selecting on the stage:** with the Select tool, a click on a shape (on its outline, within
  about 6 px at any zoom, or inside a box or oval) selects it, the same selection Layers shows.
  A shape inside a box wins over the box. Press and drag moves it at once. If the Frame tab is
  open the inspector switches to Style; Style and Layers stay, and Layers highlights the row.
- **Copy menu:** a split button. Copy runs on click; the arrow opens the Export popover with
  format, scale, and the other outputs.

### Pick
- **Stage:**
  - The hero swatch fills the top (rounded 24, tinted shadow). It shows the name, hex and rgb,
    and chips for the palette and the white-text contrast.
  - Below it, the tints and shades strip and the harmonies.
- **Copying:**
  - The copy button beside the value entry opens a "Copy as" menu: every format, each entry
    written in the current color, the default (first starred) marked and the starred ones
    showing Ctrl+1..3.
  - Under the sliders, a "Copy as" list repeats hex, rgb, hsl and hsv with a copy button each.
  - The Formats tab lists every format with its value, a star and a copy button. At most three
    are starred; starring a fourth says why in a toast. Every copy shows a "Copied" toast.
- **Loupe:**
  - A full-screen window on the current monitor showing the frozen screenshot 1:1, so it looks
    like the desktop, with a 165 px rounded square magnifier (corner radius 20) of its pixels
    over it: a 15 × 15 pixel grid and a two-tone target square on the middle pixel. Its cells
    are whole screen pixels, so the grid stays sharp. The pointer is hidden.
  - A value pill sits below the loupe, a hint bar at the bottom, and a multi-pick bar at the
    top while Ctrl+clicking.
  - The magnifier always stays centered on the pointer; near an edge it is cut off by the
    monitor. The value pill moves above it when there is no room below and slides sideways to
    stay on screen.
- **Palettes library:**
  - A palette list column, then the selected palette as a grid of named color cards, ending in
    an "Add current" dashed card.
  - The inspector edits the selected color.

### Ruler
- Ticks and labels use the foreground color. The background can be translucent.
- The readout uses the accent color.
- The right-click menu has orientation radios, Background / Opacity / Length submenus, Blur
  Background, Keep on Top…, Lock Position, Show Cursor Readout, Settings… and Close. It opens
  at the pointer: it is drawn in the ruler's own window, which grows right and down while the
  menu is open (Wayland windows cannot place themselves, so a menu window of its own opened in
  the middle of the screen). A click anywhere outside the menu closes it, and Esc closes the
  menu, not the ruler.
- The settings dialog (double-click, Settings… or the Background "+") is a preferences dialog
  in its own window: the four presets as cards with a small ruler in each style, then
  Appearance (background and tick colors offering the preset and active palette colors,
  background opacity, blur background, thickness, font size) and Ruler (orientation, length,
  lock, cursor readout). Every change previews on the ruler and saves at once; an opacity drag saves once,
  when it ends.
- On GNOME, explain platform limits inline: "Keep on Top…" shows a toast saying to press
  Alt+Space on the ruler and choose Always on Top in GNOME's window menu (Anchan cannot open that
  menu itself), and the settings dialog says so in a Window group (no keeping itself on top, no
  placing its window) with the menu's Keep on Top… button. Never fail silently.
- Where the blur cannot show, the Blur background switch keeps working (the choice is saved)
  and says why, as the settings row's subtitle and the menu check's tooltip: "Not available on
  this desktop" when the compositor cannot blur, and "Shows when the ruler is Anchan's only
  window" while it is on beside another Anchan window.

## 8. Platform notes

- **GNOME:**
  - Use the GNOME screenshot UI for area and window capture.
  - `ui-kit` provides Adwaita-style alert dialogs, preferences dialogs, toasts, boxed lists and
    header bars. Match libadwaita's metrics, and compare against real GNOME apps side by side.
  - The header bar is drawn by Anchan (client-side decorations), with GNOME's button layout and
    the switcher at the start.
- **Windows:** Fluent-style spacing and Segoe UI. Primary actions stay on the right. The tray is
  the natural home for background mode.
- **macOS:**
  - The app menu replaces the main menu button.
  - The header becomes a unified toolbar, with traffic lights on the left.
  - Cmd replaces Ctrl in every shortcut.

## 9. Accessibility

- Every icon button has a tooltip and an accessible name equal to its command label.
- All functions are reachable by keyboard, including the loupe (arrows plus Enter) and the
  ruler (keys in §6).
- Text contrast meets WCAG AA in both styles.
- Color is never the only signal. Swatches show names on hover and focus, and pass/fail shows a
  label.
- Respect reduced motion: no animated transitions beyond GNOME's defaults.
