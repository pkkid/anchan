"""Tiny DSL that emits a FigCraft command script (JSONL)."""
import json, random, re

STEPS = []
def cmd(c, p):
    STEPS.append({"command": c, "params": p})
    return {"$step": len(STEPS) - 1}

# ---- Adwaita-ish dark tokens ----
WIN = "#222226"; VIEW = "#1b1b1e"; HEAD = "#2e2e32"; SIDE = "#28282c"
CARD = "#ffffff0f"; CARD2 = "#ffffff17"; BORDER = "#ffffff1a"; POP = "#38383d"
FG = "#ffffff"; DIM = "#ffffff99"; FAINT = "#ffffff55"
ACC = "#3584e4"; ACCF = "#78aeed"; RED = "#e01b24"; YEL = "#f6d32d"; GRN = "#33d17a"
FONT = "Adwaita Sans"; MONO = "Adwaita Mono"
SHADOW = [{"type": "dropShadow", "color": "#00000080", "offset": [0, 8], "radius": 28}]
SOFT = [{"type": "dropShadow", "color": "#00000059", "offset": [0, 3], "radius": 10}]

def props(fill=None, r=None, stroke=None, sw=1, fx=None, fills=None, clip=None, opacity=None, align="inside", dashes=None, extra=None):
    p = {}
    if fills is not None: p["fills"] = fills
    elif fill is not None: p["fill"] = fill
    else: p["fill"] = "none"
    if r is not None: p["cornerRadius"] = r
    if stroke: p["stroke"] = stroke; p["strokeWeight"] = sw; p["strokeAlign"] = align
    if dashes: p["dashes"] = dashes
    if fx: p["effects"] = fx
    if clip is not None: p["clip"] = clip
    if opacity is not None: p["opacity"] = opacity
    if extra: p.update(extra)
    return p

def frame(par, x, y, w, h, name="Frame", clip=True, **kw):
    pr = props(clip=clip, **kw)
    if par is None:
        return cmd("frame.create", {"x": x, "y": y, "width": w, "height": h, "name": name, "props": pr, "select": False})
    return cmd("node.create", {"type": "frame", "x": x, "y": y, "width": w, "height": h, "name": name, "parent": par, "props": pr, "select": False})

def rect(par, x, y, w, h, name="Rect", **kw):
    if "fill" not in kw and "fills" not in kw: kw["fill"] = CARD
    return cmd("node.create", {"type": "rectangle", "x": x, "y": y, "width": w, "height": h, "name": name, "parent": par, "props": props(**kw), "select": False})

def ell(par, x, y, w, h, name="Ellipse", **kw):
    return cmd("node.create", {"type": "ellipse", "x": x, "y": y, "width": w, "height": h, "name": name, "parent": par, "props": props(**kw), "select": False})

def text(par, x, y, s, size=13, color=FG, weight="Regular", w=None, align=None, font=FONT, name=None, lh=None, spacing=None, fx=None):
    p = {"fontSize": size, "fill": color, "fontFamily": font, "fontStyle": weight}
    if align: p["textAlign"] = align
    if lh: p["lineHeight"] = lh
    if spacing is not None: p["letterSpacing"] = spacing
    if fx: p["effects"] = fx
    d = {"text": s, "x": x, "y": y, "parent": par, "props": p, "select": False}
    if name: d["name"] = name
    if w: d["width"] = w; p["textAutoResize"] = "height"
    return cmd("text.create", d)

def ctext(par, x, y, w, h, s, size=13, color=FG, weight="Regular", font=FONT):
    """Text centred in a box."""
    return text(par, x, y + (h - size * 1.22) / 2, s, size, color, weight, w=w, align="center", font=font)

def vtext(par, x, y, h, s, size=13, color=FG, weight="Regular", font=FONT, w=None, align=None):
    """Text vertically centred on a row of height h starting at y."""
    return text(par, x, y + (h - size * 1.22) / 2, s, size, color, weight, font=font, w=w, align=align)

def scale_path(path, k):
    toks = re.findall(r"[A-Za-z]|-?\d*\.?\d+", path)
    out = []; cmdc = None; idx = 0
    for t in toks:
        if t.isalpha():
            cmdc = t; idx = 0; out.append(t); continue
        v = float(t)
        if cmdc in "Aa":
            pos = idx % 7
            if pos in (2, 3, 4): out.append(t)
            else: out.append(f"{v * k:.3f}")
        else:
            out.append(f"{v * k:.3f}")
        idx += 1
    return " ".join(out)

def vec(par, path, x, y, w=None, h=None, stroke=FG, sw=1.5, fill="none", name="Vector", cap="round"):
    """Path coords are local: the path's own origin is placed at x, y (SVG semantics)."""
    p = {"fill": fill}
    if stroke:
        p.update({"stroke": stroke, "strokeWeight": sw, "strokeCap": cap, "strokeJoin": "round"})
    d = {"path": path, "x": x, "y": y, "parent": par, "name": name, "props": p, "select": False}
    if w is not None: d["width"] = w
    if h is not None: d["height"] = h
    return cmd("vector.create", d)

def image(par, path, x, y, w, h, mode="fill", name="Image", r=None):
    t = rect(par, x, y, w, h, name=name, fill="#000000", r=r)
    cmd("image.place", {"path": path, "target": t, "mode": mode})
    return t

def fill_image(target, path, mode="tile"):
    cmd("image.place", {"path": path, "target": target, "mode": mode})

def lin(stops, horizontal=True, frm=None, to=None):
    g = {"type": "linearGradient", "stops": stops}
    if frm: g["from"] = frm; g["to"] = to
    elif horizontal: g["from"] = [0, 0.5]; g["to"] = [1, 0.5]
    return [g]

# ---- icons: 16x16 stroke paths ----
ICONS = {
    "select": ("M3.5 2 L3.5 13 L6.3 10.4 L8.4 14.6 L10.2 13.7 L8.1 9.6 L12 9.4 Z", "fill"),
    "pen": ("M10.8 2.6 L13.4 5.2 L5.2 13.4 L2.2 13.8 L2.6 10.8 Z M9.4 4 L12 6.6", "s"),
    "highlighter": ("M9.6 2.2 L13.8 6.4 L8.2 12 L4 7.8 Z M4 7.8 L2.4 12.6 L3.4 13.6 L8.2 12 M2 14.5 H14", "s"),
    "line": ("M3 13 L13 3", "s"),
    "arrow": ("M3 13 L13 3 M7 3 L13 3 L13 9", "s"),
    "rect": ("M2.5 3.5 H13.5 V12.5 H2.5 Z", "s"),
    "oval": ("M8 3 A5.5 5 0 1 1 7.99 3 Z", "s"),
    "text": ("M3 4 V2.8 H13 V4 M8 2.8 V13.2 M6 13.2 H10", "s"),
    "number": ("M8 1.8 A6.2 6.2 0 1 1 7.99 1.8 Z M7 5.6 L8.6 4.6 V11.4", "s"),
    "blur": ("M8 1.8 C8 1.8 3.2 7 3.2 10 A4.8 4.8 0 0 0 12.8 10 C12.8 7 8 1.8 8 1.8 Z", "s"),
    "pixelate": ("M2.5 2.5 H6.2 V6.2 H2.5 Z M9.8 2.5 H13.5 V6.2 H9.8 Z M6.2 6.2 H9.8 V9.8 H6.2 Z M2.5 9.8 H6.2 V13.5 H2.5 Z M9.8 9.8 H13.5 V13.5 H9.8 Z", "fill"),
    "redact": ("M2 5.5 H14 V10.5 H2 Z", "fill"),
    "crop": ("M4.5 1.5 V11.5 H14.5 M1.5 4.5 H11.5 V14.5", "s"),
    "eyedropper": ("M12.9 3.1 C12.1 2.3 10.9 2.3 10.1 3.1 L8.6 4.6 L7.8 3.8 L6.8 4.8 L11.2 9.2 L12.2 8.2 L11.4 7.4 L12.9 5.9 C13.7 5.1 13.7 3.9 12.9 3.1 Z M7.8 5.8 L2.6 11 L2.2 13.8 L5 13.4 L10.2 8.2", "s"),
    "undo": ("M5.5 3.5 L2.5 6.5 L5.5 9.5 M2.5 6.5 H10 C12.2 6.5 13.5 8 13.5 10 C13.5 12 12.2 13.5 10 13.5 H7.5", "s"),
    "redo": ("M10.5 3.5 L13.5 6.5 L10.5 9.5 M13.5 6.5 H6 C3.8 6.5 2.5 8 2.5 10 C2.5 12 3.8 13.5 6 13.5 H8.5", "s"),
    "trash": ("M2.5 4.5 H13.5 M6 4.5 V2.5 H10 V4.5 M4 4.5 L4.8 14 H11.2 L12 4.5", "s"),
    "save": ("M8 2 V10 M4.5 6.8 L8 10.3 L11.5 6.8 M2.5 13.5 H13.5", "s"),
    "copy": ("M6.5 2.5 H12.5 V10.5 H6.5 Z M3.5 5.5 V13.5 H9.5", "s"),
    "share": ("M8 10 V2.2 M4.6 5.4 L8 2 L11.4 5.4 M2.5 9 V13.5 H13.5 V9", "s"),
    "expand": ("M9.5 2.5 H13.5 V6.5 M13.5 2.5 L9 7 M6.5 13.5 H2.5 V9.5 M2.5 13.5 L7 9", "s"),
    "collapse": ("M9 2.5 V7 H13.5 M7 13.5 V9 H2.5 M9 7 L13.5 2.5 M7 9 L2.5 13.5", "s"),
    "menu": ("M2.5 4 H13.5 M2.5 8 H13.5 M2.5 12 H13.5", "s"),
    "folder": ("M1.8 3.2 H6.2 L7.8 5 H14.2 V13.2 H1.8 Z", "s"),
    "camera": ("M1.8 5 H4.8 L6 3.2 H10 L11.2 5 H14.2 V13 H1.8 Z M8 6.8 A2.3 2.3 0 1 1 7.99 6.8 Z", "s"),
    "close": ("M4 4 L12 12 M12 4 L4 12", "s"),
    "down": ("M4 6 L8 10 L12 6", "s"),
    "up": ("M4 10 L8 6 L12 10", "s"),
    "right": ("M6 4 L10 8 L6 12", "s"),
    "plus": ("M8 3 V13 M3 8 H13", "s"),
    "minus": ("M3 8 H13", "s"),
    "zoomin": ("M7 2.5 A4.5 4.5 0 1 1 6.99 2.5 Z M10.3 10.3 L14 14 M5 7 H9 M7 5 V9", "s"),
    "zoomout": ("M7 2.5 A4.5 4.5 0 1 1 6.99 2.5 Z M10.3 10.3 L14 14 M5 7 H9", "s"),
    "search": ("M7 2.5 A4.5 4.5 0 1 1 6.99 2.5 Z M10.3 10.3 L14 14", "s"),
    "fit": ("M2.5 6 V2.5 H6 M10 2.5 H13.5 V6 M13.5 10 V13.5 H10 M6 13.5 H2.5 V10", "s"),
    "rotate": ("M13.2 8 A5.2 5.2 0 1 1 11.6 4.3 M13 1.8 V4.8 H10", "s"),
    "check": ("M3 8.5 L6.5 12 L13 4.5", "s"),
    "ruler": ("M1.5 5 H14.5 V11 H1.5 Z M4 5 V7.5 M6.5 5 V8.5 M9 5 V7.5 M11.5 5 V8.5", "s"),
    "palette": ("M8 1.8 C4.5 1.8 1.8 4.5 1.8 8 C1.8 11.5 4.5 14.2 8 14.2 C9 14.2 9.4 13.5 9 12.7 C8.5 11.7 9.1 10.6 10.2 10.6 H11.8 C13.2 10.6 14.2 9.5 14.2 8 C14.2 4.5 11.5 1.8 8 1.8 Z", "s"),
    "sliders": ("M2 4.5 H14 M2 11.5 H14 M5.5 3 V6 M10.5 10 V13", "s"),
    "contrast": ("M8 2 A6 6 0 1 1 7.99 2 Z M8 2 V14", "s"),
    "grid": ("M2.5 2.5 H6.5 V6.5 H2.5 Z M9.5 2.5 H13.5 V6.5 H9.5 Z M2.5 9.5 H6.5 V13.5 H2.5 Z M9.5 9.5 H13.5 V13.5 H9.5 Z", "s"),
    "list": ("M5.5 4 H13.5 M5.5 8 H13.5 M5.5 12 H13.5 M2.5 4 H2.6 M2.5 8 H2.6 M2.5 12 H2.6", "s"),
    "eye": ("M1.5 8 C3.2 4.8 5.5 3.5 8 3.5 C10.5 3.5 12.8 4.8 14.5 8 C12.8 11.2 10.5 12.5 8 12.5 C5.5 12.5 3.2 11.2 1.5 8 Z M8 6 A2 2 0 1 1 7.99 6 Z", "s"),
    "lock": ("M4 7.5 H12 V13.5 H4 Z M5.8 7.5 V5.5 C5.8 3 10.2 3 10.2 5.5 V7.5", "s"),
    "import": ("M8 2 V10 M4.5 6.8 L8 10.3 L11.5 6.8 M2.5 10.5 V13.5 H13.5 V10.5", "s"),
    "export": ("M8 10.5 V2.2 M4.6 5.4 L8 2 L11.4 5.4 M2.5 10.5 V13.5 H13.5 V10.5", "s"),
    "pin": ("M6 2 H10 M7 2 V7 L4.5 9.5 H11.5 L9 7 V2 M8 9.5 V14", "s"),
    "keyboard": ("M1.5 4 H14.5 V12 H1.5 Z M4 6.5 H4.1 M6.5 6.5 H6.6 M9 6.5 H9.1 M11.5 6.5 H11.6 M5 9.5 H11", "s"),
    "gear": ("M8 5.5 A2.5 2.5 0 1 1 7.99 5.5 Z M8 1.5 V3.2 M8 12.8 V14.5 M1.5 8 H3.2 M12.8 8 H14.5 M3.4 3.4 L4.6 4.6 M11.4 11.4 L12.6 12.6 M3.4 12.6 L4.6 11.4 M11.4 4.6 L12.6 3.4", "s"),
    "info": ("M8 1.8 A6.2 6.2 0 1 1 7.99 1.8 Z M8 7.2 V11.2 M8 4.8 V4.9", "s"),
    "swap": ("M3 5 H12.5 M10 2.5 L12.5 5 L10 7.5 M13 11 H3.5 M6 8.5 L3.5 11 L6 13.5", "s"),
    "shuffle": ("M2 4.5 H5 L11 11.5 H14 M2 11.5 H5 L6.8 9.4 M9.2 6.6 L11 4.5 H14 M12 2.5 L14 4.5 L12 6.5 M12 9.5 L14 11.5 L12 13.5", "s"),
    "drag": ("M6 4 H6.1 M10 4 H10.1 M6 8 H6.1 M10 8 H10.1 M6 12 H6.1 M10 12 H10.1", "s"),
    "heart": ("M8 13.5 C3 10 1.8 7.8 1.8 5.8 C1.8 4 3.2 2.6 5 2.6 C6.3 2.6 7.4 3.4 8 4.5 C8.6 3.4 9.7 2.6 11 2.6 C12.8 2.6 14.2 4 14.2 5.8 C14.2 7.8 13 10 8 13.5 Z", "s"),
    "window": ("M1.8 2.8 H14.2 V13.2 H1.8 Z M1.8 5.5 H14.2", "s"),
    "screen": ("M1.5 2.5 H14.5 V11 H1.5 Z M5.5 14 H10.5 M8 11 V14", "s"),
    "area": ("M2 5 V2 H5 M11 2 H14 V5 M14 11 V14 H11 M5 14 H2 V11", "s"),
    "timer": ("M8 3.5 A5.2 5.2 0 1 1 7.99 3.5 Z M8 6 V8.7 L9.8 10 M6.5 1.5 H9.5", "s"),
    "sidebar": ("M1.8 2.8 H14.2 V13.2 H1.8 Z M10 2.8 V13.2", "s"),
    "wand": ("M2.5 13.5 L10 6 M9 3 V1.5 M12 4 L13 3 M13 7 H14.5 M7 2 L6 1 M12 9.5 L13 10.5", "s"),
    "bold": ("M4.5 2.5 H9 C10.7 2.5 11.8 3.5 11.8 5 C11.8 6.5 10.7 7.6 9 7.6 H4.5 Z M4.5 7.6 H9.8 C11.6 7.6 12.6 8.8 12.6 10.5 C12.6 12.3 11.4 13.5 9.6 13.5 H4.5 Z", "s"),
    "italic": ("M7 2.5 H12 M4 13.5 H9 M9.5 2.5 L6.5 13.5", "s"),
    "alignl": ("M2.5 3.5 H13.5 M2.5 6.5 H9.5 M2.5 9.5 H13.5 M2.5 12.5 H9.5", "s"),
    "alignc": ("M2.5 3.5 H13.5 M4.5 6.5 H11.5 M2.5 9.5 H13.5 M4.5 12.5 H11.5", "s"),
    "alignr": ("M2.5 3.5 H13.5 M6.5 6.5 H13.5 M2.5 9.5 H13.5 M6.5 12.5 H13.5", "s"),
    "dots": ("M3.5 8 H3.6 M8 8 H8.1 M12.5 8 H12.6", "s"),
    "link": ("M6.5 9.5 L9.5 6.5 M7 4.5 L8.6 2.9 C9.9 1.6 12 1.6 13.1 2.9 C14.4 4 14.4 6.1 13.1 7.4 L11.5 9 M9 11.5 L7.4 13.1 C6.1 14.4 4 14.4 2.9 13.1 C1.6 12 1.6 9.9 2.9 8.6 L4.5 7", "s"),
    "aspect": ("M1.5 4 H14.5 V12 H1.5 Z M4 6.5 V9.5 H6.5 M12 9.5 V6.5 H9.5", "s"),
    "shadow": ("M2.5 2.5 H10.5 V10.5 H2.5 Z M12.5 5 V12.5 H5", "s"),
    "corner": ("M2.5 13.5 V8 C2.5 5 5 2.5 8 2.5 H13.5", "s"),
    "border": ("M2.5 2.5 H13.5 V13.5 H2.5 Z M5 5 H11 V11 H5 Z", "s"),
    "padding": ("M2.5 2.5 H13.5 V13.5 H2.5 Z M5.5 5.5 H10.5 V10.5 H5.5 Z", "s"),
    "image": ("M2 2.5 H14 V13.5 H2 Z M2 11 L6 7 L9.5 10.5 L11 9 L14 12 M10.5 5.3 A1.1 1.1 0 1 1 10.49 5.3 Z", "s"),
    "gradient": ("M2.5 2.5 H13.5 V13.5 H2.5 Z M2.5 13.5 L13.5 2.5 M2.5 8 L8 2.5 M8 13.5 L13.5 8", "s"),
    "none": ("M8 2 A6 6 0 1 1 7.99 2 Z M3.8 12.2 L12.2 3.8", "s"),
    "solid": ("M2.5 2.5 H13.5 V13.5 H2.5 Z", "fill"),
    "ocr": ("M2 5 V2 H5 M11 2 H14 V5 M14 11 V14 H11 M5 14 H2 V11 M5 6 H11 M5 8.5 H11 M5 11 H9", "s"),
    "steps": ("M2 13.5 H6 V9.5 H10 V5.5 H14", "s"),
    "power": ("M8 1.8 V7.5 M4.6 4 C2.4 5.4 1.8 8 2.8 10.4 C4 13.2 7.4 14.6 10.2 13.4 C13 12.2 14.4 9 13.2 6.2 C12.8 5.3 12.2 4.6 11.4 4", "s"),
}

def icon(par, name, x, y, size=16, color=FG, sw=1.5):
    path, mode = ICONS[name]
    path = scale_path(path, size / 16)
    if mode == "fill":
        return vec(par, path, x, y, stroke=None, fill=color, name=name)
    return vec(par, path, x, y, stroke=color, sw=sw, name=name)

# ---- widgets ----
def button(par, x, y, w, h, label=None, ic=None, style="flat", r=None, size=13, weight="Medium", fg=None, drop=False):
    bg = {"flat": None, "raised": "#ffffff1a", "accent": ACC, "osd": "#00000099", "destr": "#c01c28", "active": "#ffffff26", "pill": "#ffffff1a"}[style]
    if r is None: r = h / 2 if style == "pill" or (label is None and w == h) else 8
    b = frame(par, x, y, w, h, name=f"Button {label or ic}", fill=bg, r=r)
    col = fg or FG
    if label and ic:
        tw = len(label) * size * 0.58
        total = 16 + 8 + tw + (14 if drop else 0)
        sx = (w - total) / 2
        icon(b, ic, sx, (h - 16) / 2, 16, col)
        vtext(b, sx + 24, 0, h, label, size, col, weight)
        if drop: icon(b, "down", sx + 24 + tw + 4, (h - 12) / 2, 12, col)
    elif label:
        if drop:
            tw = len(label) * size * 0.58
            vtext(b, (w - tw - 18) / 2, 0, h, label, size, col, weight)
            icon(b, "down", (w - tw - 18) / 2 + tw + 6, (h - 12) / 2, 12, col)
        else:
            ctext(b, 0, 0, w, h, label, size, col, weight)
    elif ic:
        icon(b, ic, (w - 16) / 2, (h - 16) / 2, 16, col)
    return b

def segmented(par, x, y, items, active=0, h=32, w=None, icons=False, labels_with_icons=None, bg="#ffffff14"):
    """items: list of labels or icon names."""
    n = len(items)
    if w is None: w = n * 72
    seg = frame(par, x, y, w, h, name="Segmented", fill=bg, r=9)
    iw = (w - 4) / n
    for i, it in enumerate(items):
        if i == active:
            rect(seg, 2 + i * iw, 2, iw, h - 4, fill="#5e5e64", r=7, fx=SOFT)
        if icons:
            icon(seg, it, 2 + i * iw + (iw - 16) / 2, (h - 16) / 2, 16, FG if i == active else DIM)
        elif labels_with_icons:
            ic = labels_with_icons[i]
            tw = len(it) * 13 * 0.58
            sx = 2 + i * iw + (iw - tw - 22) / 2
            icon(seg, ic, sx, (h - 16) / 2, 16, FG if i == active else DIM)
            vtext(seg, sx + 22, 0, h, it, 13, FG if i == active else DIM, "Medium" if i == active else "Regular")
        else:
            ctext(seg, 2 + i * iw, 0, iw, h, it, 13, FG if i == active else DIM, "Medium" if i == active else "Regular")
    return seg

def toast(par, cx, bottom, label, ic=None):
    """A toast pill, bottom centered at (cx, bottom): a leading accent icon, the label and Dismiss."""
    tw = len(label) * 13 * 0.58
    w = 32 + (16 + 16 if ic else 0) + tw + 16 + 34 + 12
    t = frame(par, cx - w / 2, bottom - 48, w, 48, name=f"Toast {label}", fill=POP, r=14, fx=SHADOW)
    x = 32
    if ic:
        icon(t, ic, x, 16, 16, ACC); x += 32
    vtext(t, x, 0, 48, label, 13, FG, "Medium")
    icon(t, "close", w - 12 - 34 + 9, 16, 16, FG)
    return t

def switch(par, x, y, on=True):
    s = frame(par, x, y, 42, 24, name="Switch", fill=ACC if on else "#ffffff26", r=12)
    ell(s, 21 if on else 3, 3, 18, 18, fill="#ffffff", fx=SOFT)
    return s

def slider(par, x, y, w, value, fills=None, color=ACC, checker=None, knob=None, h=10, name="Slider"):
    """Track with gradient or plain fill, and a knob at value (0..1)."""
    tr = frame(par, x, y + (20 - h) / 2, w, h, name=name, r=h / 2, fill="#ffffff26")
    if checker:
        fill_image(tr, checker)
    if fills:
        rect(tr, 0, 0, w, h, fills=fills, r=h / 2)
    else:
        rect(tr, 0, 0, w * value, h, fill=color, r=h / 2)
    kx = x + w * value - 10
    ell(par, kx, y, 20, 20, fill=knob or "#ffffff", stroke="#ffffff" if knob else None, sw=3, fx=SOFT, name="Knob")
    return tr

def entry(par, x, y, w, h, s, mono=False, color=FG, size=13, placeholder=False, focus=False, ic=None):
    e = frame(par, x, y, w, h, name="Entry", fill="#ffffff12", r=8, stroke=ACC if focus else None, sw=2)
    tx = 10
    if ic:
        icon(e, ic, 10, (h - 16) / 2, 16, DIM); tx = 34
    vtext(e, tx, 0, h, s, size, DIM if placeholder else color, font=MONO if mono else FONT)
    return e

def swatch(par, x, y, s, color, r=None, sel=False, name="Swatch", ring=False):
    if r is None: r = s * 0.28
    if sel:
        rect(par, x - 3, y - 3, s + 6, s + 6, fill="none", r=r + 3, stroke=FG, sw=2, name="Selected ring")
    return rect(par, x, y, s, s, fill=color, r=r, name=name, stroke="#ffffff26" if ring else None)

def popover(par, x, y, w, h, name="Popover"):
    return frame(par, x, y, w, h, name=name, fill=POP, r=12, fx=SHADOW, stroke="#ffffff14")

def menu_items(pop, items, x=6, y=6, w=None, ih=32):
    """items: (label, accel, kind) kind in None|'check'|'checked'|'sub'|'sep'|'radio'|'radioed'|'header'"""
    if w is None: w = 220
    cy = y
    for it in items:
        if it == "sep":
            rect(pop, x + 6, cy + 5, w - 12, 1, fill="#ffffff1a"); cy += 11; continue
        lab, acc, kind = (it + (None, None))[:3] if isinstance(it, tuple) else (it, None, None)
        if kind == "header":
            vtext(pop, x + 12, cy, ih - 6, lab, 12, DIM, "Bold"); cy += ih - 6; continue
        if kind == "hover":
            rect(pop, x, cy, w, ih, fill="#ffffff17", r=6)
        lx = x + 12
        if kind in ("check", "checked", "radio", "radioed"):
            if kind == "checked": icon(pop, "check", x + 10, cy + (ih - 16) / 2, 16, FG)
            if kind == "radioed": ell(pop, x + 14, cy + ih / 2 - 4, 8, 8, fill=FG)
            lx = x + 36
        vtext(pop, lx, cy, ih, lab, 13, FG)
        if acc:
            vtext(pop, x, cy, ih, acc, 12, DIM, w=w - 12, align="right")
        if kind == "sub":
            icon(pop, "right", x + w - 26, cy + (ih - 14) / 2, 14, DIM)
        cy += ih
    return cy

def card(par, x, y, w, h, name="Card", fill=CARD):
    return frame(par, x, y, w, h, name=name, fill=fill, r=12)

def row(par, x, y, w, title, sub=None, h=None, name=None):
    """An action row inside a card: returns y of row; caller adds suffix."""
    if h is None: h = 56 if sub else 46
    if sub:
        text(par, x + 14, y + h / 2 - 18, title, 13, FG)
        text(par, x + 14, y + h / 2 + 1, sub, 12, DIM)
    else:
        vtext(par, x + 14, y, h, title, 13, FG)
    return h

def sep(par, x, y, w, color="#ffffff14"):
    return rect(par, x, y, w, 1, fill=color, name="Separator")

def label(par, x, y, s, w=None):
    """Section heading (Adw style)."""
    return text(par, x, y, s, 13, FG, "Bold", w=w)

def window(page_x, page_y, w, h, name, bg=WIN):
    return frame(None, page_x, page_y, w, h, name=name, fill=bg, r=14, fx=SHADOW, stroke="#ffffff1f", sw=1)

def win_close(par, x, y):
    b = frame(par, x, y, 24, 24, name="Close", fill="#ffffff1a", r=12)
    icon(b, "close", 6, 6, 12, FG, 1.8)

def rng(seed):
    return random.Random(seed)

def dump(path):
    with open(path, "w") as f:
        for s in STEPS:
            f.write(json.dumps(s) + "\n")
    STEPS.clear()
