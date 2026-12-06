from shell import *

SNAP_TOOLS = ["select", "pen", "highlighter", "line", "arrow", "rect", "oval", "text", "number", "blur", "sep", "crop", "eyedropper"]
GRAD = ["#ff7a59", "#c84bdb", "#4f6bff"]

def fake_app(par, x, y, w, h, blur_email=True):
    """A screenshot of a GNOME settings-like app."""
    a = frame(par, x, y, w, h, name="Screenshot", fill="#242428", r=10, fx=[{"type": "dropShadow", "color": "#00000070", "offset": [0, 10], "radius": 30}])
    rect(a, 0, 0, 190, h, fill="#2e2e32", r=0)
    text(a, 16, 14, "Settings", 12, FG, "Bold")
    items = ["Network", "Bluetooth", "Displays", "Sound", "Power", "Privacy", "Online Accounts", "Sharing"]
    for i, it in enumerate(items):
        yy = 44 + i * 30
        if i == 5: rect(a, 8, yy - 2, 174, 28, fill="#ffffff17", r=6)
        rect(a, 18, yy + 6, 12, 12, fill=["#3584e4", "#1c71d8", "#26a269", "#c64600", "#e5a50a", "#813d9c", "#c01c28", "#5e5c64"][i], r=3)
        text(a, 40, yy + 5, it, 11, FG)
    text(a, 214, 14, "Privacy", 12, FG, "Bold")
    rows = [("Screen Lock", "Automatic lock after 5 min", True), ("Location Services", "Allow apps to use your location", False),
            ("Diagnostics", "Send error reports", False), ("File History", "Remember recently used files", True)]
    cw = w - 214 - 22
    c = frame(a, 214, 44, cw, 4 * 46, name="Rows", fill="#ffffff0f", r=8)
    for i, (t, s, on) in enumerate(rows):
        yy = i * 46
        if i: rect(c, 0, yy, cw, 1, fill="#00000055")
        text(c, 12, yy + 9, t, 11, FG)
        text(c, 12, yy + 25, s, 10, DIM)
        sw = frame(c, cw - 46, yy + 13, 34, 20, fill=ACC if on else "#ffffff26", r=10)
        ell(sw, 16 if on else 2, 2, 16, 16, fill="#ffffff")
    text(a, 214, 248, "Account", 12, FG, "Bold")
    c2 = frame(a, 214, 270, cw, 46, name="Account row", fill="#ffffff0f", r=8)
    text(c2, 12, 9, "Signed in as", 11, FG)
    em = frame(c2, 12, 24, 220, 16, name="Email", clip=False)
    text(em, 0, 0, "m.shepherd@example.com", 10, DIM)
    return a, c, c2, em, cw

def composite(stage, cx, cy, w=744, h=465, pad=44, grad=GRAD, annotate=True, sel="arrow", rounded=14, name="Framed image"):
    x, y = cx - w / 2, cy - h / 2
    comp = frame(stage, x, y, w, h, name=name, fills=lin(grad, frm=[0, 0], to=[1, 1]), r=0, fx=[{"type": "dropShadow", "color": "#0000004d", "offset": [0, 4], "radius": 24}])
    a, c, c2, em, cw = fake_app(comp, pad, pad, w - 2 * pad, h - 2 * pad)
    return comp, a, c, c2, em, cw

def handles(par, x, y, w, h):
    rect(par, x, y, w, h, fill="none", stroke=ACCF, sw=1.5, dashes=[5, 4], name="Selection")
    for hx, hy in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]:
        ell(par, hx - 5, hy - 5, 10, 10, fill="#ffffff", stroke=ACC, sw=2)

def annotations(comp, a, sel="arrow"):
    # rect highlight around Location row in app coords -> comp coords offset by 44
    ox, oy = 44, 44
    rx, ry = ox + 214 - 6, oy + 44 + 46 - 4
    rw, rh = 656 - 214 - 22 + 12, 54
    rect(comp, rx, ry, rw, rh, fill="none", stroke=RED, sw=3, r=8, name="Annot rect")
    # number badges
    for n, (bx, by) in enumerate([(rx - 14, ry - 14), (ox + 214 - 20, oy + 270 - 14)], 1):
        b = frame(comp, bx, by, 28, 28, name=f"Badge {n}", fill=RED, r=14, stroke="#ffffff", sw=2, fx=SOFT)
        ctext(b, 0, 0, 28, 28, str(n), 13, FG, "Bold")
    # text callout
    t = frame(comp, 400, 18, 210, 34, name="Annot text", fill=RED, r=8, fx=SOFT)
    ctext(t, 0, 0, 210, 34, "Turn this on first", 15, FG, "Bold")
    # arrow from callout to rect (curved)
    ax0, ay0, ax1, ay1 = 468, 54, 516, 132
    vec(comp, f"M{ax0} {ay0} C{ax0 - 6} {ay0 + 44} {ax1 - 36} {ay1 - 40} {ax1} {ay1 - 4}", 0, 0, stroke=RED, sw=5, name="Annot arrow")
    vec(comp, f"M{ax1 - 15} {ay1 - 14} L{ax1 + 1} {ay1 + 1} L{ax1 + 8} {ay1 - 19}", 0, 0, stroke=RED, sw=5, name="Arrow head")
    if sel == "arrow":
        handles(comp, ax0 - 28, ay0 - 6, 74, ay1 - ay0 + 14)
        ell(comp, 474 - 5, 93 - 5, 10, 10, fill=ACC, stroke="#ffffff", sw=2, name="Bend handle")
    # blurred email
    bx, by = ox + 214 + 12 - 2, oy + 270 + 22
    bl = frame(comp, bx, by, 160, 18, name="Annot blur", fill="#2a2a2f", r=4, clip=True)
    text(bl, 2, 1, "m.shepherd@example.com", 11, "#ffffffcc", fx=[{"type": "layerBlur", "radius": 5}])
    if sel == "blur":
        handles(comp, bx - 4, by - 4, 168, 26)
    return bl

def snap_main(px, py):
    win, hd, stage, ins, tray = shell("Snap / Annotate (arrow selected)", px, py, "snap",
                                      "Screenshot 2026-11-29 10.42.17", "1920 × 1080  ·  framed 2304 × 1440")
    # header right actions
    button(hd, W - 268, 7, 96, 34, "Copy", "copy", style="accent", drop=False)
    button(hd, W - 168, 7, 34, 34, ic="save", style="raised")
    b = button(hd, 290, 7, 34, 34, ic="camera", style="raised")
    button(hd, 330, 7, 34, 34, ic="folder")
    rail(stage, SNAP_TOOLS, "arrow")
    comp, a, c, c2, em, cw = composite(stage, STAGE_W / 2 + 26, (H - HDR) / 2 - 12)
    annotations(comp, a, "arrow")
    # blur effect on email: draw blurred copy
    osd(stage, STAGE_W / 2 + 26, H - HDR - 60, [["undo", "~redo"], ["zoomout", "%84%", "zoomin", "fit"], ["ocr", "trash"]])
    toast(win, W / 2, H - 24, "Copied", "check")
    palette_tray(tray, "snap", active=3)
    # inspector: tabs
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 0, h=34, w=INS - 32)
    ins_title(ins, 66, "arrow", "Arrow", "1 selected")
    cy = 100
    cy = colors_dropdown(ins, 20, cy)
    field_label(ins, 20, cy, "COLOR"); cy += 22
    cols = ["#e01b24", "#ff7800", "#f6d32d", "#33d17a", "#3584e4", "#ffffff", "#000000"]
    for i, ccol in enumerate(cols):
        swatch(ins, 20 + i * 38, cy, 30, ccol, r=15, sel=(i == 0), ring=True)
    b = button(ins, 20 + 7 * 38, cy, 30, 30, ic="plus", style="raised", r=15)
    cy += 46
    field_label(ins, 20, cy, "WIDTH"); text(ins, 0, cy, "5 px", 12, FG, "Medium", w=INS - 20, align="right"); cy += 20
    slider(ins, 20, cy, INS - 40, 0.28); cy += 36
    field_label(ins, 20, cy, "LINE"); cy += 22
    segmented(ins, 20, cy, ["Solid", "Dashed", "Dotted"], 0, h=32, w=INS - 40); cy += 44
    field_label(ins, 20, cy, "HEADS"); cy += 22
    segmented(ins, 20, cy, ["None", "End", "Both"], 1, h=32, w=INS - 40); cy += 44
    field_label(ins, 20, cy, "PATH"); cy += 22
    segmented(ins, 20, cy, ["Straight", "Curved", "Elbow"], 1, h=32, w=INS - 40); cy += 48
    cd = card(ins, 16, cy, INS - 32, 2 * 46)
    for i, (t, on) in enumerate([("Contrast outline", True), ("Drop shadow", False)]):
        if i: sep(cd, 0, i * 46, INS - 32)
        row(cd, 0, i * 46, INS - 32, t)
        switch(cd, INS - 32 - 54, i * 46 + 11, on)
    cy += 2 * 46 + 12
    button(ins, 16, cy, INS - 32, 34, "Save as default", style="raised")
    cy += 34 + 16
    text(ins, 20, cy, "Hold Shift to snap to 15° steps. Drag the middle handle to bend.", 12, DIM, w=INS - 40)
    return win


def snap_header(hd):
    button(hd, W - 268, 7, 96, 34, "Copy", "copy", style="accent")
    button(hd, W - 168, 7, 34, 34, ic="save", style="raised")
    button(hd, 290, 7, 34, 34, ic="camera", style="raised")
    button(hd, 330, 7, 34, 34, ic="folder")

def snap_base(name, px, py, tool, sel):
    win, hd, stage, ins, tray = shell(name, px, py, "snap", "Screenshot 2026-11-29 10.42.17", "1920 × 1080  ·  framed 2304 × 1440")
    snap_header(hd)
    rail(stage, SNAP_TOOLS, tool)
    comp, a, c, c2, em, cw = composite(stage, STAGE_W / 2 + 26, (H - HDR) / 2 - 12)
    annotations(comp, a, sel)
    osd(stage, STAGE_W / 2 + 26, H - HDR - 60, [["undo", "~redo"], ["zoomout", "%84%", "zoomin", "fit"], ["ocr", "trash"]])
    return win, hd, stage, ins, tray, comp


def snap_text(px, py):
    win, hd, stage, ins, tray, comp = snap_base("Snap / Text tool (editing)", px, py, "text", None)
    palette_tray(tray, "snap", active=1)
    # a new text annotation being typed
    t = frame(comp, 470, 352, 236, 44, name="Annot text (editing)", fill="#1e1e2ee6", r=10, fx=SOFT)
    text(t, 14, 11, "Blurred automatically", 16, "#f5f5f4", "Bold")
    rect(t, 14 + 176, 10, 2, 24, fill=ACCF, name="Caret")
    handles(comp, 466, 348, 244, 52)
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 0, h=34, w=INS - 32)
    ins_title(ins, 66, "text", "Text", "Editing")
    cy = 100
    field_label(ins, 20, cy, "FONT"); cy += 22
    b = button(ins, 20, cy, INS - 40 - 80, 34, style="raised")
    vtext(b, 12, 0, 34, "Adwaita Sans", 13, FG, "Medium"); icon(b, "down", INS - 40 - 80 - 26, 11, 12, DIM)
    e = entry(ins, INS - 20 - 72, cy, 72, 34, "16 px"); cy += 46
    segmented(ins, 20, cy, ["bold", "italic"], 0, h=32, w=88, icons=True)
    segmented(ins, 120, cy, ["alignl", "alignc", "alignr"], 0, h=32, w=INS - 140, icons=True); cy += 46
    cy = colors_dropdown(ins, 20, cy, "Anchan Brand")
    field_label(ins, 20, cy, "TEXT COLOR"); cy += 22
    cols = ["#f5f5f4", "#1e1e2e", "#e01b24", "#f6d32d", "#33d17a", "#3584e4", "#9141ac"]
    for i, ccol in enumerate(cols):
        swatch(ins, 20 + i * 38, cy, 30, ccol, r=15, sel=(i == 0), ring=True)
    button(ins, 20 + 7 * 38, cy, 30, 30, ic="plus", style="raised", r=15); cy += 46
    field_label(ins, 20, cy, "BACKGROUND"); cy += 22
    segmented(ins, 20, cy, ["None", "Pill", "Box", "Outline"], 2, h=32, w=INS - 40); cy += 42
    cols = ["#1e1e2e", "#f5f5f4", "#e01b24", "#f6d32d", "#3584e4"]
    for i, ccol in enumerate(cols):
        swatch(ins, 20 + i * 38, cy, 30, ccol, r=8, sel=(i == 0), ring=True)
    field_label(ins, 222, cy + 8, "90%"); cy += 44
    field_label(ins, 20, cy, "CORNERS"); text(ins, 0, cy, "10 px", 12, FG, "Medium", w=INS - 20, align="right"); cy += 20
    slider(ins, 20, cy, INS - 40, 0.4); cy += 40
    cd = card(ins, 16, cy, INS - 32, 46)
    row(cd, 0, 0, INS - 32, "Drop shadow"); switch(cd, INS - 32 - 54, 11, True)
    cy += 46 + 12
    button(ins, 16, cy, INS - 32, 34, "Save as default", style="raised")
    cy += 34 + 14
    text(ins, 20, cy, "Enter adds a line. Ctrl+Enter or Esc finishes. Double-click any text to edit it again.", 12, DIM, w=INS - 40)
    return win


def snap_blur(px, py):
    win, hd, stage, ins, tray, comp = snap_base("Snap / Blur & redact", px, py, "blur", "blur")
    palette_tray(tray, "snap")
    # a pixelated + redacted example on the screenshot
    pz = frame(comp, 44 + 214 + 12, 44 + 44 + 3 * 46 + 22, 150, 16, name="Annot pixelate", fill="#3a3a40", r=2)
    import random as _r
    rr = _r.Random(4)
    for i in range(15):
        for j in range(2):
            rect(pz, i * 10, j * 8, 10, 8, fill=rr.choice(["#55555c", "#6a6a72", "#46464c", "#77777e", "#3d3d43"]))
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 0, h=34, w=INS - 32)
    ins_title(ins, 66, "blur", "Hide", "1 selected")
    cy = 100
    field_label(ins, 20, cy, "METHOD"); cy += 22
    segmented(ins, 20, cy, ["Blur", "Pixelate", "Redact"], 0, h=34, w=INS - 40); cy += 48
    field_label(ins, 20, cy, "STRENGTH"); text(ins, 0, cy, "12", 12, FG, "Medium", w=INS - 20, align="right"); cy += 20
    slider(ins, 20, cy, INS - 40, 0.55); cy += 36
    field_label(ins, 20, cy, "SHAPE"); cy += 22
    segmented(ins, 20, cy, ["Rectangle", "Rounded", "Ellipse"], 1, h=32, w=INS - 40); cy += 48
    field_label(ins, 20, cy, "REDACT COLOR"); cy += 22
    for i, ccol in enumerate(["#000000", "#1e1e2e", "#ffffff", "#e01b24"]):
        swatch(ins, 20 + i * 38, cy, 30, ccol, r=8, sel=(i == 0), ring=True)
    cy += 48
    # smart redact idea
    cd = card(ins, 16, cy, INS - 32, 150, name="Smart hide (idea)")
    icon(cd, "wand", 14, 16, 16, ACCF)
    text(cd, 40, 14, "Find sensitive text", 13, FG, "Bold")
    text(cd, 14, 40, "Uses on-device text recognition to find emails, phone numbers, IPs and keys, then hides them with the method above.", 12, DIM, w=INS - 60)
    button(cd, 14, 100, 140, 34, "Find & hide", style="raised")
    text(cd, 166, 109, "3 found", 12, DIM)
    cy += 166
    text(ins, 20, cy, "Hides are live: they re-render when you move them or change the frame, and the original pixels never leave the export.", 12, DIM, w=INS - 40)
    return win


def snap_frame(px, py):
    win, hd, stage, ins, tray, comp = snap_base("Snap / Frame (background, border, corners)", px, py, "select", None)
    palette_tray(tray, "snap")
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 1, h=34, w=INS - 32)
    cy = 62
    field_label(ins, 20, cy, "LOOKS"); text(ins, 0, cy, "Save current", 12, ACCF, "Medium", w=INS - 20, align="right"); cy += 22
    looks = [(["#ff7a59", "#c84bdb", "#4f6bff"], "Sunset"), (["#0f2027", "#2c5364"], "Night"), (["#f5f5f4", "#deddda"], "Paper"), (["#33d17a", "#1c71d8"], "Ocean")]
    for i, (g, nm) in enumerate(looks):
        x = 20 + i * 76
        t = frame(ins, x, cy, 68, 48, name=f"Look {nm}", fills=lin(g, frm=[0, 0], to=[1, 1]), r=8, stroke=FG if i == 0 else None, sw=2)
        rect(t, 14, 11, 40, 26, fill="#242428", r=4)
        ctext(ins, x, cy + 52, 68, 16, nm, 11, FG if i == 0 else DIM)
    cy += 80
    field_label(ins, 20, cy, "BACKGROUND"); cy += 22
    segmented(ins, 20, cy, ["none", "solid", "gradient", "image"], 2, h=34, w=INS - 40, icons=True); cy += 46
    # gradient editor
    ge = card(ins, 16, cy, INS - 32, 150, name="Gradient editor")
    segmented(ge, 12, 12, ["Linear", "Radial", "Conic"], 0, h=30, w=INS - 32 - 24)
    bar = frame(ge, 12, 56, INS - 32 - 24, 26, name="Gradient bar", fills=lin(GRAD), r=8)
    for i, (sx, c) in enumerate([(0, GRAD[0]), (0.5, GRAD[1]), (1, GRAD[2])]):
        kx = 12 + sx * (INS - 32 - 24) - 9
        ell(ge, max(6, min(kx, INS - 32 - 26)), 60, 18, 18, fill=c, stroke="#ffffff", sw=3, fx=SOFT)
    dial = ell(ge, 12, 96, 44, 44, fill="#ffffff12", stroke="#ffffff33", sw=1.5)
    vec(ge, "M34 118 L48 104", 0, 0, stroke=FG, sw=2)
    entry(ge, 66, 102, 70, 32, "135°")
    for i, g in enumerate([["#ff7a59", "#c84bdb"], ["#43cea2", "#185a9d"], ["#f7971e", "#ffd200"], ["#8e2de2", "#4a00e0"]]):
        rect(ge, 148 + i * 34, 104, 28, 28, fills=lin(g, frm=[0, 0], to=[1, 1]), r=14)
    cy += 166
    def srow(label, val, v):
        nonlocal cy
        field_label(ins, 20, cy, label); text(ins, 0, cy, val, 12, FG, "Medium", w=INS - 20, align="right"); cy += 20
        slider(ins, 20, cy, INS - 40, v); cy += 34
    srow("PADDING", "6%", 0.12)
    srow("CORNER RADIUS", "14 px", 0.35)
    srow("SHADOW", "Soft · 24", 0.5)
    field_label(ins, 20, cy, "BORDER"); text(ins, 0, cy, "2 px", 12, FG, "Medium", w=INS - 20, align="right"); cy += 20
    slider(ins, 20, cy, INS - 90, 0.15)
    swatch(ins, INS - 52, cy - 5, 30, "#ffffff", r=8, ring=True); cy += 36
    cd = card(ins, 16, cy, INS - 32, 2 * 46)
    row(cd, 0, 0, INS - 32, "Aspect ratio")
    b = button(cd, INS - 32 - 110, 7, 100, 32, "Auto", style="raised", drop=True)
    sep(cd, 0, 46, INS - 32)
    row(cd, 0, 46, INS - 32, "Auto balance margins"); switch(cd, INS - 32 - 54, 46 + 11, False)
    return win


def snap_layers_panel(px, py):
    p = frame(None, px, py, INS, H - HDR, name="Inspector / Layers tab", fill=SIDE, r=14, fx=SHADOW)
    segmented(p, 16, 14, ["Style", "Frame", "Layers"], 2, h=34, w=INS - 32)
    cy = 64
    text(p, 20, cy, "Top of the list draws on top. Drag to reorder. Ctrl-click to select several.", 12, DIM, w=INS - 40)
    cy += 44
    items = [("text", "Turn this on first", "Text", True), ("arrow", "Arrow", "Curved · 5 px", True), ("number", "Step 1", "Badge", False),
             ("number", "Step 2", "Badge", False), ("rect", "Rectangle", "3 px · red", False), ("blur", "Blur", "Strength 12", False),
             ("pixelate", "Pixelate", "Block 10", False), ("image", "Screenshot", "1920 × 1080", False)]
    for i, (ic, t, s, sel) in enumerate(items):
        r = frame(p, 12, cy, INS - 24, 48, name=f"Layer {t}", fill="#3584e433" if sel else None, r=8)
        icon(r, "drag", 6, 16, 16, FAINT)
        b = frame(r, 28, 8, 32, 32, fill="#ffffff12", r=8); icon(b, ic, 8, 8, 16, FG)
        text(r, 72, 7, t, 13, FG, "Medium"); text(r, 72, 26, s, 12, DIM)
        icon(r, "lock" if ic == "image" else "eye", INS - 24 - 30, 16, 16, DIM)
        cy += 52
    sep(p, 16, cy + 4, INS - 32)
    cy += 18
    segmented(p, 16, cy, ["Bring forward", "Send back"], 0, h=32, w=INS - 32 - 44)
    button(p, INS - 54, cy, 38, 32, ic="trash", style="raised")
    return p


def snap_crop(px, py):
    win, hd, stage, ins, tray = shell("Snap / Crop", px, py, "snap", "Screenshot 2026-11-29 10.42.17", "Cropping  ·  1480 × 920")
    snap_header(hd)
    rail(stage, SNAP_TOOLS, "crop")
    comp, a, c, c2, em, cw = composite(stage, STAGE_W / 2 + 26, (H - HDR) / 2 - 12)
    annotations(comp, a, None)
    # dim outside crop
    cx, cy, cw2, ch = 150, 40, 480, 330
    for (x, y, w, h) in [(0, 0, 744, cy), (0, cy + ch, 744, 465 - cy - ch), (0, cy, cx, ch), (cx + cw2, cy, 744 - cx - cw2, ch)]:
        rect(comp, x, y, w, h, fill="#000000a6", name="Crop dim")
    rect(comp, cx, cy, cw2, ch, fill="none", stroke="#ffffff", sw=2, name="Crop box")
    for i in (1, 2):
        rect(comp, cx + cw2 * i / 3, cy, 1, ch, fill="#ffffff55"); rect(comp, cx, cy + ch * i / 3, cw2, 1, fill="#ffffff55")
    for (hx, hy) in [(cx, cy), (cx + cw2, cy), (cx, cy + ch), (cx + cw2, cy + ch)]:
        vec(comp, f"M{hx + (14 if hx == cx else -14)} {hy} L{hx} {hy} L{hx} {hy + (14 if hy == cy else -14)}", 0, 0, stroke="#ffffff", sw=5, cap="square")
    osd(stage, STAGE_W / 2 + 26, H - HDR - 60, [["aspect"], ["rotate"], ["%Reset"]])
    b = button(stage, STAGE_W / 2 + 26 + 120, H - HDR - 58, 96, 40, "Apply", "check", style="accent", r=12)
    palette_tray(tray, "snap")
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 0, h=34, w=INS - 32)
    ins_title(ins, 66, "crop", "Crop")
    cy = 104
    field_label(ins, 20, cy, "CROP WHAT"); cy += 22
    segmented(ins, 20, cy, ["Screenshot", "Whole image"], 0, h=34, w=INS - 40); cy += 44
    text(ins, 20, cy, "Screenshot crops the capture inside the frame, so padding and background stay. Whole image crops the final export.", 12, DIM, w=INS - 40); cy += 60
    field_label(ins, 20, cy, "ASPECT"); cy += 22
    for i, a2 in enumerate(["Free", "16:9", "4:3", "1:1", "9:16"]):
        b = button(ins, 20 + i * 61, cy, 55, 32, a2, style="active" if i == 0 else "raised", size=12)
    cy += 48
    field_label(ins, 20, cy, "SIZE"); cy += 22
    entry(ins, 20, cy, 128, 34, "1480", mono=True); text(ins, 156, cy + 8, "×", 14, DIM); entry(ins, 174, cy, 128, 34, "920", mono=True)
    icon(ins, "link", INS - 32, cy + 9, 16, DIM); cy += 50
    cd = card(ins, 16, cy, INS - 32, 46)
    row(cd, 0, 0, INS - 32, "Snap to window edges"); switch(cd, INS - 32 - 54, 11, True)
    return win


def snap_export(px, py):
    win, hd, stage, ins, tray, comp = snap_base("Snap / Copy & export menu", px, py, "select", None)
    palette_tray(tray, "snap")
    segmented(ins, 16, 14, ["Style", "Frame", "Layers"], 1, h=34, w=INS - 32)
    # header split button drop
    rect(hd, W - 268 + 96 - 1, 7, 1, 34, fill="#00000040")
    # export popover under Copy
    pop = popover(win, W - 380, 52, 300, 448, name="Popover / Export")
    text(pop, 16, 14, "Export", 15, FG, "Bold")
    field_label(pop, 16, 46, "FORMAT")
    segmented(pop, 16, 66, ["PNG", "JPEG", "WebP"], 0, h=32, w=268)
    field_label(pop, 16, 110, "SCALE")
    segmented(pop, 16, 130, ["0.5×", "1×", "2×"], 1, h=32, w=268)
    sep(pop, 8, 176, 284)
    y = menu_items(pop, [("Copy image", "Ctrl+C", None), ("Copy as file", "Ctrl+Shift+C", None), ("Save", "Ctrl+S", None),
                         ("Save as…", "Ctrl+Shift+S", None), "sep", ("Upload with command…", "Ctrl+U", None), ("Open with…", None, "sub"),
                         ("Drag out as file", None, None)], x=6, y=184, w=288)
    return win


def snap_start(px, py):
    win, hd, stage, ins, tray = shell("Snap / Start (no image yet)", px, py, "snap", "Snap", "")
    button(hd, 330, 7, 34, 34, ic="folder")
    sw = STAGE_W
    text(stage, 0, 90, "Take a screenshot", 26, FG, "Bold", w=sw, align="center")
    text(stage, 0, 128, "or drop an image here, or paste with Ctrl+V", 14, DIM, w=sw, align="center")
    modes = [("area", "Area", "Ctrl+Shift+A"), ("window", "Window", "Ctrl+Shift+W"), ("screen", "Screen", "Ctrl+Shift+F")]
    bx = sw / 2 - (3 * 150 + 2 * 16) / 2
    for i, (ic, t, k) in enumerate(modes):
        c = frame(stage, bx + i * 166, 176, 150, 120, name=f"Mode {t}", fill=ACC if i == 0 else CARD2, r=16)
        icon(c, ic, 59, 26, 32, FG, 2)
        ctext(c, 0, 70, 150, 20, t, 15, FG, "Bold")
        ctext(c, 0, 92, 150, 16, k, 11, "#ffffffb3")
    # delay / options
    o = frame(stage, sw / 2 - 230, 316, 460, 44, name="Capture options", fill=CARD, r=12)
    icon(o, "timer", 14, 14, 16, DIM); vtext(o, 40, 0, 44, "Delay", 13, FG)
    segmented(o, 90, 6, ["0s", "3s", "5s", "10s"], 0, h=32, w=190)
    vtext(o, 298, 0, 44, "Include pointer", 13, FG); switch(o, 404, 10, False)
    text(stage, 0, 372, "Uses the GNOME screenshot dialog. Anchan opens with the result already on your clipboard.", 12, DIM, w=sw, align="center")
    # recent
    text(stage, 60, 420, "Recent screenshots", 15, FG, "Bold")
    text(stage, 0, 422, "Open folder", 13, ACCF, "Medium", w=sw - 60, align="right")
    r = rng(7)
    for i in range(5):
        x = 60 + i * 176
        t = frame(stage, x, 452, 164, 104, name="Recent shot", fills=lin([["#ff7a59", "#c84bdb"], ["#2c5364", "#203a43"], ["#f5f5f4", "#deddda"], ["#43cea2", "#185a9d"], ["#8e2de2", "#4a00e0"]][i], frm=[0, 0], to=[1, 1]), r=10)
        inner = rect(t, 16, 14, 132, 76, fill="#242428", r=5)
        for j in range(4):
            rect(t, 26, 26 + j * 14, r.randint(40, 110), 6, fill="#ffffff33", r=3)
        text(stage, x, 562, ["10:42 today", "09:15 today", "Yesterday", "Nov 27", "Nov 26"][i], 12, DIM)
    palette_tray(tray, "snap")
    # inspector: quick settings
    text(ins, 20, 20, "Defaults for new screenshots", 15, FG, "Bold")
    cy = 56
    field_label(ins, 20, cy, "LOOK"); cy += 22
    looks = [(["#ff7a59", "#c84bdb", "#4f6bff"], "Sunset"), (["#0f2027", "#2c5364"], "Night"), (["#f5f5f4", "#deddda"], "Paper"), (["#33d17a", "#1c71d8"], "Ocean")]
    for i, (g, nm) in enumerate(looks):
        x = 20 + i * 76
        t = frame(ins, x, cy, 68, 48, name=f"Look {nm}", fills=lin(g, frm=[0, 0], to=[1, 1]), r=8, stroke=FG if i == 0 else None, sw=2)
        rect(t, 14, 11, 40, 26, fill="#242428", r=4)
        ctext(ins, x, cy + 52, 68, 16, nm, 11, FG if i == 0 else DIM)
    cy += 86
    cd = card(ins, 16, cy, INS - 32, 4 * 46)
    for i, (t2, on) in enumerate([("Apply look automatically", True), ("Copy to clipboard on capture", True), ("Save to Pictures/Screenshots", False), ("Open editor after capture", True)]):
        if i: sep(cd, 0, i * 46, INS - 32)
        row(cd, 0, i * 46, INS - 32, t2); switch(cd, INS - 32 - 54, i * 46 + 11, on)
    return win


def snap_close_dialog(px, py):
    dlg = frame(None, px, py, 380, 260, name="Snap / Close dialog", fill=POP, r=16, fx=SHADOW)
    text(dlg, 0, 28, "Keep this screenshot?", 18, FG, "Bold", w=380, align="center")
    text(dlg, 30, 62, "It is not copied or saved yet. You can change what closing does in Preferences.", 13, DIM, w=320, align="center")
    button(dlg, 24, 120, 332, 38, "Copy and close", style="accent")
    button(dlg, 24, 166, 162, 38, "Discard", style="destr")
    button(dlg, 194, 166, 162, 38, "Save as…", style="raised")
    frame(dlg, 24, 216, 20, 20, fill="#ffffff1a", r=5)
    text(dlg, 52, 218, "Always copy and close", 12, DIM)
    return dlg

def snap_area_select(px, py):
    """Anchan's own area selector over the frozen screen of the current monitor."""
    from pick import desktop, fake_browser, loupe_image
    W, H = 1440, 900
    d = desktop("Snap / Area selector (frozen screen)", px, py, W, H)
    fake_browser(d, 160, 90, 1000, 640)
    # The selection: the browser's hero banner and button, while its corner is dragged.
    sx, sy, sw_, sh = 196, 150, 560, 230
    dim = "#00000080"
    rect(d, 0, 0, W, sy, fill=dim, name="Dim above")
    rect(d, 0, sy + sh, W, H - sy - sh, fill=dim, name="Dim below")
    rect(d, 0, sy, sx, sh, fill=dim, name="Dim left")
    rect(d, sx + sw_, sy, W - sx - sw_, sh, fill=dim, name="Dim right")
    rect(d, sx, sy, sw_, sh, fill="none", stroke=ACC, sw=1, align="outside", name="Selection outline")
    k = 7
    for hx_, hy_ in [(0, 0), (0.5, 0), (1, 0), (1, 0.5), (1, 1), (0.5, 1), (0, 1), (0, 0.5)]:
        rect(d, sx + sw_ * hx_ - k / 2, sy + sh * hy_ - k / 2, k, k, fill="#ffffff", stroke=ACC, sw=1, name="Handle")
    pill = frame(d, sx + sw_ / 2 - 64, sy + sh + 8, 128, 28, name="Size pill", fill="#1e1e22f2", r=14, fx=SOFT)
    ctext(pill, 0, 0, 128, 28, "1120 × 460", 12, FG, "Bold", font=MONO)
    # The magnifier below and right of the pointer (at the dragged corner).
    L = 120
    cx, cy = sx + sw_ + 24 + L / 2 + 4, sy + sh + 24 + L / 2 + 4
    lo = rect(d, cx - L / 2, cy - L / 2, L, L, name="Magnifier", fill="#000000", stroke="#ffffff", sw=4, fx=SHADOW, align="outside", r=20)
    fill_image(lo, loupe_image(), mode="fill")
    z = L / 15
    rect(d, cx - z / 2, cy - z / 2, z, z, fill="none", stroke="#ffffff", sw=2, name="Target outer", align="outside")
    rect(d, cx - z / 2, cy - z / 2, z, z, fill="none", stroke="#000000", sw=1, name="Target inner", align="inside")
    # The hint bar.
    hints = [("Drag", "select"), ("Arrows", "move"), ("Enter", "capture"), ("Esc", "cancel")]
    width = 20 + sum(len(k_) * 7.5 + 24 + len(v) * 6.6 + 22 for k_, v in hints)
    hb = frame(d, W / 2 - width / 2, H - 70, width, 44, name="Hint bar", fill="#1e1e22f2", r=22, fx=SHADOW)
    x = 20
    for k_, v in hints:
        kb = frame(hb, x, 11, len(k_) * 7.5 + 16, 22, fill="#ffffff1f", r=6)
        ctext(kb, 0, 0, len(k_) * 7.5 + 16, 22, k_, 11, FG, "Bold")
        x += len(k_) * 7.5 + 24
        vtext(hb, x, 0, 44, v, 12, DIM); x += len(v) * 6.6 + 22
    return d


SMW, SMH = 400, 380

def snap_mini(px, py, empty=False):
    """Snap's mini window: the screenshot as it exports, its name and size, Copy, Save, New."""
    name = "Snap mini / No screenshot" if empty else "Snap mini / Screenshot"
    win = window(px, py, SMW, SMH, name)
    hd = frame(win, 0, 0, SMW, 48, name="Header", fill=HEAD)
    button(hd, 8, 8, 32, 32, ic="expand")  # swap to the full window
    text(hd, 0, 16, "Snap", 13, FG, "Bold", w=SMW, align="center")
    win_close(hd, SMW - 36, 12)
    sep(hd, 0, 47, SMW, "#00000066")
    pad = 16
    by = SMH - pad - 36
    if empty:
        box = frame(win, pad, 48 + pad, SMW - 2 * pad, by - 12 - 48 - pad, name="Empty", fill=VIEW, r=12)
        ctext(box, 0, 0, SMW - 2 * pad, by - 12 - 48 - pad, "No screenshot yet", 13, DIM, "Medium")
        bw = (SMW - 2 * pad - 8) / 2
        button(win, pad, by, bw, 36, "New capture", "camera", style="accent")
        button(win, pad + bw + 8, by, bw, 36, "Open", style="raised")
        return win
    meta_y = by - 12 - 20
    box_h = meta_y - 12 - 48 - pad
    box = frame(win, pad, 48 + pad, SMW - 2 * pad, box_h, name="Preview", fill=VIEW, r=12)
    tw, th = 300, box_h - 24
    shot = frame(box, (SMW - 2 * pad - tw) / 2, 12, tw, th, name="Framed image", fills=lin(GRAD, frm=[0, 0], to=[1, 1]))
    app = frame(shot, 22, 18, tw - 44, th - 36, name="App", fill="#242428", r=6)
    rect(app, 0, 0, 70, th - 36, fill="#2c2c31")
    for i in range(5):
        rect(app, 10, 12 + i * 16, 46, 6, fill="#ffffff26", r=3)
        rect(app, 84, 14 + i * 22, 150, 14, fill="#ffffff12", r=4)
    rect(app, 80, 54, 160, 22, fill="none", stroke=RED, sw=2, r=4, name="Annot rect")
    b = frame(app, 72, 46, 16, 16, name="Badge", fill=RED, r=8, stroke="#ffffff", sw=1.5)
    ctext(b, 0, 0, 16, 16, "1", 9, FG, "Bold")
    text(win, pad, meta_y, "Screenshot 2026-12-01 10.42.17", 13, FG, "Bold")
    text(win, 0, meta_y, "1920 × 1080", 12, DIM, w=SMW - pad, align="right")
    bw = (SMW - 2 * pad - 16) / 3
    button(win, pad, by, bw, 36, "Copy", "copy", style="accent")
    button(win, pad + bw + 8, by, bw, 36, "Save", "save", style="raised")
    button(win, pad + 2 * (bw + 8), by, bw, 36, "New", "camera", style="raised")
    return win
