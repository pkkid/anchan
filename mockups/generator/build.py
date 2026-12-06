import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from kit import *
import snap, pick, ruler, overview

HERE = os.path.dirname(os.path.abspath(__file__))
GAP = 120

def page(name, first=False):
    if first:
        cmd("page.rename", {"name": name})
    else:
        cmd("page.add", {"name": name})


def note(page_name, x, y, t):
    cmd("comment.add", {"x": x, "y": y, "text": t, "author": "Claude"})

def grid(fns, cols=2, cw=1360 + GAP, rh=860 + GAP + 60):
    for i, fn in enumerate(fns):
        fn((i % cols) * cw, (i // cols) * rh)

page("Overview", first=True)
cmd("page.setBackground", {"color": "#0e0e10"})
overview.cover(0, 0)
overview.flow(0, 740)
overview.tray_menu(940, 740)
overview.prefs(1580, 0, "general")
overview.prefs(2340, 0, "shortcuts")
note("Overview", 1300, 40, "Open question: tool names. Snap / Pick / Ruler are placeholders. The binary would be `anchan` with subcommands either way.")
note("Overview", 900, 1000, "The tray icon needs the AppIndicator extension on stock GNOME (Fedora ships it disabled). Without it, Anchan still runs in the background and the shortcuts still work.")
note("Overview", 600, 900, "Hand-off: if Anchan is already running, the CLI forwards the command over D-Bus and exits, so a shortcut opens instantly. If not, it starts just that tool and quits when the window closes (unless 'Keep running' is on).")

page("Snap")
cmd("page.setBackground", {"color": "#0e0e10"})
grid([snap.snap_start, snap.snap_main, snap.snap_text, snap.snap_blur, snap.snap_frame, snap.snap_crop, snap.snap_export])
snap.snap_layers_panel(2 * (1360 + GAP), 0)
snap.snap_close_dialog(1360 + GAP, 3 * (860 + GAP + 60))
snap.snap_area_select(0, 4 * (860 + GAP + 60))
snap.snap_mini(1360 + GAP, 4 * (860 + GAP + 60))
snap.snap_mini(1360 + GAP + 460, 4 * (860 + GAP + 60), empty=True)
note("Snap", 1400, 300, "New layout idea: tool rail floats on the stage, inspector on the right has Style / Frame / Layers tabs. Style follows the active tool or the selected annotation.")
note("Snap", 600, 830, "Palette tray (bottom) is shared with Pick. Clicking a swatch recolors the selection. The eyedropper at the right picks from the screenshot itself.")
note("Snap", 2300, 1500, "'Find sensitive text' is a new idea (OCR-based auto-redact). Could be v1.1. Keep or cut?")
note("Snap", 2200, 2400, "'Looks' = saved frame presets (background + padding + corners + shadow + border). Apply one automatically to every new capture.")
note("Snap", 600, 3400, "Close behaviour: Ask / Copy and close / Close. This dialog is the 'Ask' option.")
note("Snap", 1400, 4720, "Mini window: the same main window at a small fixed size, swapped in place by the header button (collapse in the full editor, expand here). Snap and Pick each remember their own size. Double-click the preview for the full editor.")
note("Snap", 1500, 4200, "Area capture uses Anchan's own selector, not GNOME's: the frozen screen of the current monitor, 1 px accent outline, small square handles, a dimmed outside, the size in pixels and a magnifier beside the pointer. Arrows nudge (Shift 10 px), Enter or double-click captures, Esc cancels. Window capture keeps GNOME's UI.")

page("Pick")
cmd("page.setBackground", {"color": "#0e0e10"})
grid([lambda x, y: pick.pick_editor(x, y, "RGB"), lambda x, y: pick.pick_editor(x, y, "HSL", menu=True),
      pick.pick_palettes, pick.pick_contrast])
pick.pick_loupe(0, 2 * (860 + GAP + 60))
pick.pick_mini(1440 + GAP, 2 * (860 + GAP + 60))
pick.pick_mini_palettes(1440 + GAP + 760, 2 * (860 + GAP + 60))
note("Pick", 2700, 2050, "Mini Palettes tab: the active palette is open (blue dot), others collapse to a color strip. Click a swatch to load it into Adjust; right-click for Copy, Rename, Move, Remove. Drag swatches to reorder or into another palette.")
note("Pick", 400, 120, "Stage shows the color big, with tints/shades and harmonies underneath. Inspector keeps the earlier picker's live gradient sliders, with RGB / HSL / HSV / CMYK / OKLCH tabs.")
note("Pick", 1400, 300, "Copy-as menu keeps the earlier picker's best idea: every entry shows the current color already in that format. Ctrl+1/2/3 copy the starred formats.")
note("Pick", 500, 2200, "Loupe works on a frozen screenshot (portal), so it works on Wayland. Its window covers the current monitor and shows the frozen screenshot 1:1, so it looks like the desktop, with the magnifier (frozen pixels under the pointer) and its pills over it. The magnifier stays on the pointer even at edges. Ctrl+click picks several colors into a palette in one go.")
note("Pick", 1700, 2000, "Mini picker = Pick's mini window: the main window at a small fixed size, swapped in place with the full editor by the header button (expand here, collapse in the full window). The swatch is on top, with two icon tabs (Adjust, Palettes) and a right-click menu (Show Opacity, Show Magnifier, Full Window, Open Snap, Open Ruler). The color format (with live values) is the value entry's own dropdown. No pin: GNOME on Wayland ignores Always on Top from an app, so the menu offers it only elsewhere.")
note("Pick", 1600, 1200, "Contrast checker: v1 or later? Mix tab (blend two colors) is also a placeholder.")

page("Ruler")
cmd("page.setBackground", {"color": "#0e0e10"})
ruler.ruler_desktop(0, 0)
ruler.ruler_menu(1440 + GAP, 0)
ruler.ruler_settings(1440 + GAP, 760)
note("Ruler", 700, 380, "Pixels only, as requested. Ticks every 2 / 10 / 50 px, labels every 100. Cursor readout only works while the pointer is over the ruler on Wayland.")
note("Ruler", 2400, 300, "Arrow-key nudging can't move a window on GNOME Wayland. Option: a 'measure mode' that freezes the screen and lets you place a ruler anywhere with the keyboard.")

dump(os.path.join(HERE, "anchan.jsonl"))
