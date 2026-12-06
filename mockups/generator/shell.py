"""Shared Anchan shell: header, stage, rail, inspector, tray."""
from kit import *

W, H = 1360, 860
HDR = 48
INS = 340          # inspector width
TRAY = 64
STAGE_W = W - INS

PALETTE = [("Ink", "#1e1e2e"), ("Cloud", "#f5f5f4"), ("Anchan Blue", "#3584e4"), ("Signal Red", "#e01b24"),
           ("Sun", "#f6d32d"), ("Leaf", "#33d17a"), ("Grape", "#9141ac"), ("Tangerine", "#ff7800"),
           ("Sky", "#99c1f1"), ("Rose", "#f66151"), ("Slate", "#5e5c64")]
RECENT = ["#2ec27e", "#c061cb", "#1a5fb4", "#ffbe6f", "#77767b", "#000000"]

def shell(name, x, y, tool="snap", title="", subtitle="", right=None):
    win = window(x, y, W, H, name)
    # stage
    # Snap has no palette tray: its colors are in the inspector, so the stage runs to the bottom.
    stage_h = H - HDR if tool == "snap" else H - HDR - TRAY
    stage = frame(win, INS, HDR, STAGE_W, stage_h, name="Stage", fill=VIEW)
    # header
    hd = frame(win, 0, 0, W, HDR, name="Header", fill=HEAD)
    sep(hd, 0, HDR - 1, W, "#00000066")
    segmented(hd, 10, 7, ["Snap", "Pick", "Ruler"], active={"snap": 0, "pick": 1, "ruler": 2}[tool], h=34, w=264,
              labels_with_icons=["camera", "eyedropper", "ruler"])
    if title:
        text(hd, 0, 7 if subtitle else 15, title, 13, FG, "Bold", w=W, align="center")
    if subtitle:
        text(hd, 0, 25, subtitle, 12, DIM, w=W, align="center")
    win_close(hd, W - 36, 12)
    button(hd, W - 76, 7, 34, 34, ic="menu")
    button(hd, W - 116, 7, 34, 34, ic="collapse")  # swap to the mini window
    # inspector
    ins = frame(win, 0, HDR, INS, H - HDR, name="Inspector", fill=SIDE)
    rect(ins, INS - 1, 0, 1, H - HDR, fill="#00000066")
    # tray (Pick only)
    tray = None
    if tool != "snap":
        tray = frame(win, INS, H - TRAY, STAGE_W, TRAY, name="Palette tray", fill=HEAD)
        rect(tray, 0, 0, STAGE_W, 1, fill="#00000066")
    return win, hd, stage, ins, tray

def colors_dropdown(ins, x, y, label="Basic"):
    """Snap's colors dropdown above the first color row: Basic, Recent colors, the palettes."""
    b = button(ins, x, y, 96, 34, style="raised")
    vtext(b, 12, 0, 34, label, 13, FG, "Medium")
    icon(b, "down", 72, 11, 12, DIM)
    return y + 42

def palette_tray(tray, mode="snap", active=None):
    if tray is None:
        return
    b = button(tray, 12, 14, 168, 36, style="raised")
    icon(b, "palette", 12, 10, 16)
    vtext(b, 36, 0, 36, "Anchan Brand", 13, FG, "Medium")
    icon(b, "down", 142, 12, 12, DIM)
    x = 196
    for i, (nm, c) in enumerate(PALETTE):
        swatch(tray, x, 16, 32, c, r=9, sel=(active == i), ring=True, name=nm)
        x += 40
    rect(tray, x + 2, 18, 1, 28, fill="#ffffff26")
    x += 16
    vtext(tray, x, 0, TRAY, "Recent", 12, DIM)
    x += 52
    for c in RECENT[:4]:
        swatch(tray, x, 20, 24, c, r=12, ring=True); x += 30
    if mode == "snap":
        button(tray, STAGE_W - 52, 14, 36, 36, ic="eyedropper", style="raised")
    else:
        button(tray, STAGE_W - 52, 14, 36, 36, ic="plus", style="raised")

def rail(stage, items, active, y=None, x=16):
    """items: icon names or 'sep'."""
    n = sum(1 for i in items if i != "sep"); s = sum(1 for i in items if i == "sep")
    h = n * 40 + s * 13 + 12
    sh = H - HDR - TRAY
    if y is None: y = (sh - h) / 2
    r = frame(stage, x, y, 52, h, name="Tool rail", fill="#2e2e32f0", r=16, fx=SHADOW, stroke="#ffffff14")
    cy = 6
    for it in items:
        if it == "sep":
            rect(r, 12, cy + 6, 28, 1, fill="#ffffff1f"); cy += 13; continue
        if it == active:
            rect(r, 6, cy, 40, 40, fill=ACC, r=11)
        icon(r, it, 18, cy + 12, 16, FG)
        cy += 40
    return r

GRID_COLS = 6
GRID_TOP = 117     # where the inspector's content starts under Snap's tool grid

def tool_grid(ins, items, active):
    """Snap's tools in rows of six across the top of the inspector, then a rule. Returns the
    inspector's content frame below them. items: icon names ('sep' is dropped)."""
    items = [i for i in items if i != "sep"]
    gap = 4
    cw = (INS - 32 - (GRID_COLS - 1) * gap) / GRID_COLS
    for n, it in enumerate(items):
        x = 16 + (n % GRID_COLS) * (cw + gap)
        y = 16 + (n // GRID_COLS) * (40 + gap)
        if it == active:
            rect(ins, x, y, cw, 40, fill=ACC, r=11, name="Active tool")
        icon(ins, it, x + cw / 2 - 8, y + 12, 16, FG)
    sep(ins, 16, GRID_TOP - 9, INS - 32)
    return frame(ins, 0, GRID_TOP, INS - 1, H - HDR - GRID_TOP, name="Inspector content", fill="#00000000")

def osd(stage, x, y, groups):
    """Floating pill of icon buttons; groups list of lists; strings starting with '%' are labels."""
    w = 8
    for g in groups:
        for it in g: w += 52 if it.startswith("%") else 36
        w += 9
    w -= 9
    p = frame(stage, x - w / 2, y, w, 44, name="OSD", fill="#2e2e32f0", r=14, fx=SHADOW, stroke="#ffffff14")
    cx = 4
    for gi, g in enumerate(groups):
        for it in g:
            if it.startswith("%"):
                ctext(p, cx, 0, 52, 44, it[1:], 12, FG, "Medium"); cx += 52
            else:
                dim = it.startswith("~"); nm = it.lstrip("~")
                icon(p, nm, cx + 10, 14, 16, FAINT if dim else FG); cx += 36
        if gi < len(groups) - 1:
            rect(p, cx + 4, 12, 1, 20, fill="#ffffff26"); cx += 9
    return p

def ins_title(ins, y, ic, title, right=None):
    icon(ins, ic, 20, y + 2, 16, FG)
    text(ins, 44, y, title, 15, FG, "Bold")
    if right: text(ins, 0, y + 2, right, 12, DIM, w=INS - 20, align="right")

def field_label(par, x, y, s):
    text(par, x, y, s, 12, DIM, "Medium")
