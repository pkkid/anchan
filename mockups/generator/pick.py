from shell import *
import colorsys, os
HERE = os.path.dirname(os.path.abspath(__file__))
CHECK = os.path.join(HERE, "checker.png")

def hx(r, g, b):
    return "#%02x%02x%02x" % tuple(max(0, min(255, round(v * 255))) for v in (r, g, b))

CUR = (53 / 255, 132 / 255, 228 / 255)
PICK_TOOLS = ["eyedropper", "sliders", "palette", "contrast", "sep", "shuffle"]

def channel_stops(model, ch, rgb=CUR):
    r, g, b = rgb
    if model == "RGB":
        lo = list(rgb); hi = list(rgb); lo[ch] = 0; hi[ch] = 1
        return [hx(*lo), hx(*hi)]
    if model == "HSL":
        h, l, s = colorsys.rgb_to_hls(r, g, b)
        if ch == 0: return [hx(*colorsys.hls_to_rgb(i / 6, l, s)) for i in range(7)]
        if ch == 1: return [hx(*colorsys.hls_to_rgb(h, l, 0)), hx(*colorsys.hls_to_rgb(h, l, 1))]
        return ["#000000", hx(*colorsys.hls_to_rgb(h, 0.5, s)), "#ffffff"]
    if model == "HSV":
        h, s, v = colorsys.rgb_to_hsv(r, g, b)
        if ch == 0: return [hx(*colorsys.hsv_to_rgb(i / 6, s, v)) for i in range(7)]
        if ch == 1: return [hx(*colorsys.hsv_to_rgb(h, 0, v)), hx(*colorsys.hsv_to_rgb(h, 1, v))]
        return ["#000000", hx(*colorsys.hsv_to_rgb(h, s, 1))]

def model_rows(model, rgb=CUR):
    r, g, b = rgb
    if model == "RGB":
        return [("R", r, str(round(r * 255))), ("G", g, str(round(g * 255))), ("B", b, str(round(b * 255)))]
    if model == "HSL":
        h, l, s = colorsys.rgb_to_hls(r, g, b)
        return [("H", h, f"{round(h * 360)}°"), ("S", s, f"{round(s * 100)}%"), ("L", l, f"{round(l * 100)}%")]
    if model == "HSV":
        h, s, v = colorsys.rgb_to_hsv(r, g, b)
        return [("H", h, f"{round(h * 360)}°"), ("S", s, f"{round(s * 100)}%"), ("V", v, f"{round(v * 100)}%")]

def sliders_block(par, x, y, w, model="RGB", rgb=CUR, alpha=1.0, label_w=22, value_w=64):
    rows = model_rows(model, rgb)
    cur = hx(*rgb)
    for i, (lab, v, val) in enumerate(rows):
        yy = y + i * 44
        text(par, x, yy + 2, lab, 13, DIM, "Bold", font=MONO)
        slider(par, x + label_w, yy, w - label_w - value_w - 10, v, fills=lin(channel_stops(model, i, rgb)), knob=cur, h=14, name=f"Slider {lab}")
        entry(par, x + w - value_w, yy - 6, value_w, 32, val, mono=True)
    yy = y + len(rows) * 44
    text(par, x, yy + 2, "A", 13, DIM, "Bold", font=MONO)
    slider(par, x + label_w, yy, w - label_w - value_w - 10, alpha, fills=lin([cur + "00", cur]), checker=CHECK, knob=cur, h=14, name="Slider alpha")
    entry(par, x + w - value_w, yy - 6, value_w, 32, f"{round(alpha * 100)}%", mono=True)
    return yy + 44

def formats_card(par, x, y, w, rgb=CUR, starred=0, n=6):
    r, g, b = rgb
    h, l, s = colorsys.rgb_to_hls(r, g, b)
    hh, ss, vv = colorsys.rgb_to_hsv(r, g, b)
    fm = [("HEX", hx(*rgb).upper()), ("RGB", f"rgb({round(r*255)}, {round(g*255)}, {round(b*255)})"),
          ("HSL", f"hsl({round(h*360)}, {round(s*100)}%, {round(l*100)}%)"), ("HSV", f"hsv({round(hh*360)}, {round(ss*100)}%, {round(vv*100)}%)"),
          ("OKLCH", "oklch(61.3% 0.159 254.6)"), ("CMYK", "cmyk(77%, 42%, 0%, 11%)")][:n]
    c = card(par, x, y, w, len(fm) * 42, name="Formats")
    for i, (k, v) in enumerate(fm):
        if i: sep(c, 0, i * 42, w)
        vtext(c, 14, i * 42, 42, k, 11, DIM, "Bold")
        vtext(c, 70, i * 42, 42, v, 13, FG, font=MONO)
        if i == starred:
            text(c, 0, i * 42 + 13, "★", 12, YEL, w=w - 44, align="right")
        icon(c, "copy", w - 32, i * 42 + 13, 16, DIM)
    return y + len(fm) * 42

def pick_inspector(ins, model="RGB", tab=0):
    segmented(ins, 16, 14, ["Adjust", "Formats", "Mix"], tab, h=34, w=INS - 32)
    cy = 64
    # compare chip: original vs new
    cmpb = frame(ins, 16, cy, INS - 32, 44, name="Before / after", r=10, fill="#ffffff12")
    rect(cmpb, 0, 0, 60, 44, fill="#2a6fc9")
    rect(cmpb, 60, 0, INS - 32 - 60, 44, fill=hx(*CUR))
    text(cmpb, 10, 14, "Was", 11, "#ffffffcc", "Bold")
    text(cmpb, 72, 13, "Anchan Blue", 13, FG, "Bold")
    icon(cmpb, "undo", INS - 32 - 28, 14, 16, FG)
    cy += 58
    entry(ins, 16, cy, INS - 32 - 44, 38, "#3584E4", mono=True, size=15)
    button(ins, INS - 54, cy, 38, 38, ic="copy", style="accent")
    cy += 52
    segmented(ins, 16, cy, ["RGB", "HSL", "HSV", "CMYK", "OKLCH"], ["RGB", "HSL", "HSV", "CMYK", "OKLCH"].index(model), h=30, w=INS - 32)
    cy += 50
    cy = sliders_block(ins, 20, cy, INS - 40, model)
    text(ins, 20, cy - 6, "Hold Shift while dragging to keep the hue and change only brightness.", 12, DIM, w=INS - 40)
    cy += 36
    field_label(ins, 20, cy, "COPY AS"); cy += 22
    formats_card(ins, 16, cy, INS - 32, n=4)

def stage_hero(stage, rgb=CUR, name="Anchan Blue"):
    sw = STAGE_W; c = hx(*rgb)
    hero = frame(stage, 100, 40, sw - 160, 300, name="Hero swatch", fill=c, r=24, fx=[{"type": "dropShadow", "color": c + "55", "offset": [0, 18], "radius": 40}])
    text(hero, 32, 28, name, 30, FG, "Bold")
    text(hero, 32, 70, "#3584E4  ·  rgb(53, 132, 228)", 15, "#ffffffd9", font=MONO)
    pill = frame(hero, 32, 236, 196, 36, fill="#00000033", r=18)
    icon(pill, "palette", 12, 10, 16, FG); vtext(pill, 36, 0, 36, "In Anchan Brand", 13, FG, "Medium")
    pill2 = frame(hero, 238, 236, 186, 36, fill="#00000033", r=18)
    icon(pill2, "contrast", 12, 10, 16, FG); vtext(pill2, 36, 0, 36, "White text 3.8 : 1", 13, FG, "Medium")
    b = button(hero, sw - 160 - 32 - 140, 236, 140, 36, "Add to palette", "plus", style="pill", size=13)
    # tints and shades
    y = 370
    text(stage, 100, y, "Tints and shades", 14, FG, "Bold")
    text(stage, 0, y + 2, "Click to use, drag to the tray to save", 12, DIM, w=sw - 60, align="right")
    h, l, s = colorsys.rgb_to_hls(*rgb)
    n = 11; tw = (sw - 160) / n
    strip = frame(stage, 100, y + 28, sw - 160, 56, name="Tints strip", r=14)
    for i in range(n):
        li = 0.95 - i * 0.085
        rect(strip, i * tw, 0, tw + 1, 56, fill=hx(*colorsys.hls_to_rgb(h, li, s)), r=0)
    mid = 5
    rect(stage, 100 + mid * tw + 4, y + 32, tw - 8, 48, fill="none", stroke="#ffffff", sw=2, r=6)
    # harmonies
    y += 110
    text(stage, 100, y, "Harmonies", 14, FG, "Bold")
    segmented(stage, sw - 60 - 360, y - 6, ["Complement", "Analogous", "Triadic", "Split"], 2, h=30, w=360)
    hues = [0, 1 / 3, 2 / 3]
    for i, dh in enumerate(hues):
        cc = colorsys.hls_to_rgb((h + dh) % 1, l, s)
        x = 100 + i * ((sw - 160) / 3)
        f = frame(stage, x, y + 30, (sw - 160) / 3 - 12, 92, name="Harmony", fill=hx(*cc), r=16)
        text(f, 16, 58, hx(*cc).upper(), 13, "#ffffffe6", "Medium", font=MONO)

def pick_editor(px, py, model="RGB", menu=False):
    win, hd, stage, ins, tray = shell(f"Pick / Editor ({model})" + (" + copy menu" if menu else ""), px, py, "pick", "Anchan Blue", "Anchan Brand palette")
    button(hd, 290, 7, 130, 34, "Pick color", "eyedropper", style="accent")
    button(hd, W - 156, 7, 34, 34, ic="pin")
    rail(stage, PICK_TOOLS, "sliders")
    stage_hero(stage)
    palette_tray(tray, "pick", active=2)
    pick_inspector(ins, model)
    if menu:
        pop = popover(win, STAGE_W + 12, HDR + 64 + 58 + 42, 320, 330, name="Popover / Copy as (live values)")
        menu_items(pop, [("Copy as", None, "header"), ("#3584E4", "Ctrl+1", "radioed"), ("rgb(53, 132, 228)", "Ctrl+2", "radio"),
                         ("rgb(21%, 52%, 89%)", None, "radio"), ("rgb(0.21, 0.52, 0.89)", None, "radio"), ("hsl(213, 76%, 55%)", "Ctrl+3", "hover"),
                         ("hsv(213, 77%, 89%)", None, "radio"), ("oklch(61.3% 0.159 254.6)", None, "radio"), "sep", ("Edit formats…", None, None)], w=308)
    return win

def loupe_image():
    from PIL import Image, ImageDraw
    import random
    rnd = random.Random(3)
    n = 15; z = 14
    im = Image.new("RGB", (n * z, n * z))
    d = ImageDraw.Draw(im)
    for yy in range(n):
        for xx in range(n):
            # an edge between a magenta button and a dark background, anti-aliased
            t = max(0, min(1, (xx - 6 + (yy - 7) * 0.35) / 2.2))
            a = (36, 36, 40); b = (192, 97, 203)
            c = tuple(int(a[k] + (b[k] - a[k]) * t + rnd.randint(-3, 3)) for k in range(3))
            d.rectangle([xx * z, yy * z, xx * z + z - 1, yy * z + z - 1], fill=c)
    for i in range(n + 1):
        d.line([(i * z, 0), (i * z, n * z)], fill=(0, 0, 0), width=1)
        d.line([(0, i * z), (n * z, i * z)], fill=(0, 0, 0), width=1)
    p = os.path.join(HERE, "loupe.png"); im.save(p); return p

def desktop(name, px, py, w=1440, h=900, dim=False):
    d = frame(None, px, py, w, h, name=name, fills=lin(["#1c3b6e", "#5a3a8c", "#c0573e"], frm=[0, 0], to=[1, 1]), r=0)
    top = frame(d, 0, 0, w, 32, name="GNOME top bar", fill="#000000")
    a = frame(top, 8, 6, 36, 20, fill="#ffffff26", r=10)
    ctext(top, 0, 0, w, 32, "Sun Nov 29  10:42", 13, FG, "Bold")
    icon(top, "eyedropper", w - 120, 8, 16, FG)
    icon(top, "power", w - 30, 8, 16, FG)
    rect(top, w - 96, 12, 60, 8, fill="#ffffff55", r=4)
    return d

def fake_browser(par, x, y, w, h):
    b = frame(par, x, y, w, h, name="Window: browser", fill="#f6f5f4", r=12, fx=SHADOW)
    rect(b, 0, 0, w, 44, fill="#ebebed")
    for i in range(3): rect(b, 16 + i * 150, 8, 140, 28, fill="#ffffff" if i == 0 else "#ebebed", r=8)
    rect(b, 40, 64, w - 80, 220, fills=lin(["#c061cb", "#3584e4"], frm=[0, 0], to=[1, 1]), r=16)
    text(b, 72, 110, "Design without limits", 34, "#ffffff", "Bold")
    text(b, 72, 160, "Colors that work everywhere.", 18, "#ffffffd0")
    rect(b, 72, 210, 150, 44, fill="#ffffff", r=22)
    text(b, 100, 222, "Get started", 15, "#9141ac", "Bold")
    for i in range(3):
        c = frame(b, 40 + i * ((w - 80) / 3), 310, (w - 80) / 3 - 16, 180, fill="#ffffff", r=14, stroke="#00000014")
        rect(c, 16, 16, 40, 40, fill=["#c061cb", "#33d17a", "#ff7800"][i], r=12)
        rect(c, 16, 74, 140, 12, fill="#3d3846", r=6); rect(c, 16, 96, 190, 8, fill="#9a9996", r=4); rect(c, 16, 112, 160, 8, fill="#9a9996", r=4)
    return b

def pick_loupe(px, py):
    d = desktop("Pick / Eyedropper loupe (frozen desktop)", px, py)
    fake_browser(d, 160, 90, 1000, 640)
    # loupe at the edge of the "Get started" button (approx)
    cx, cy = 260 + 120, 90 + 222 + 10
    img = loupe_image()
    L = 165
    lo = rect(d, cx - L / 2, cy - L / 2, L, L, name="Loupe", fill="#000000", stroke="#ffffff", sw=4, fx=SHADOW, align="outside", r=20)
    fill_image(lo, img, mode="fill")
    z = L / 15
    rect(d, cx - z / 2, cy - z / 2, z, z, fill="none", stroke="#ffffff", sw=2, name="Target outer", align="outside")
    rect(d, cx - z / 2, cy - z / 2, z, z, fill="none", stroke="#000000", sw=1.5, name="Target inner", align="inside")
    pill = frame(d, cx - 120, cy + L / 2 + 12, 240, 40, name="Value pill", fill="#1e1e22f2", r=20, fx=SOFT)
    rect(pill, 8, 8, 24, 24, fill="#c061cb", r=12)
    vtext(pill, 42, 0, 40, "#C061CB", 14, FG, "Bold", font=MONO)
    vtext(pill, 122, 0, 40, "x 1184  y 646", 12, DIM, font=MONO)
    # multi-pick tray top
    mp = frame(d, 720 - 210, 52, 420, 48, name="Multi-pick bar", fill="#1e1e22f2", r=24, fx=SHADOW)
    icon(mp, "palette", 16, 16, 16, FG); vtext(mp, 42, 0, 48, "Adding to Anchan Brand", 13, FG, "Medium")
    for i, c in enumerate(["#3584e4", "#f6f5f4", "#c061cb"]):
        swatch(mp, 214 + i * 30, 12, 24, c, r=12, ring=True)
    vtext(mp, 312, 0, 48, "Enter to save", 12, DIM)
    # hint bar bottom
    hb = frame(d, 720 - 420, 900 - 70, 840, 44, name="Hint bar", fill="#1e1e22f2", r=22, fx=SHADOW)
    hints = [("Click", "pick"), ("Ctrl+Click", "add to palette"), ("Arrows", "nudge"), ("Shift", "precise"), ("Scroll", "zoom"), ("Esc", "cancel")]
    x = 20
    for k, v in hints:
        kb = frame(hb, x, 11, len(k) * 7.5 + 16, 22, fill="#ffffff1f", r=6)
        ctext(kb, 0, 0, len(k) * 7.5 + 16, 22, k, 11, FG, "Bold")
        x += len(k) * 7.5 + 24
        vtext(hb, x, 0, 44, v, 12, DIM); x += len(v) * 6.6 + 22
    return d

def pick_palettes(px, py):
    win, hd, stage, ins, tray = shell("Pick / Palettes library", px, py, "pick", "Palettes", "6 palettes  ·  58 colors")
    button(hd, 290, 7, 130, 34, "Pick color", "eyedropper", style="accent")
    rail(stage, PICK_TOOLS, "palette")
    # palette list column
    col = frame(stage, 88, 20, 240, H - HDR - TRAY - 40, name="Palette list", fill=CARD, r=16)
    entry(col, 10, 10, 220, 34, "Search colors", placeholder=True, ic="search")
    pals = [("Anchan Brand", PALETTE[:6], 11), ("GNOME", ["#3584e4", "#33d17a", "#f6d32d", "#ff7800", "#e01b24"], 45), ("Gruvbox", ["#282828", "#cc241d", "#98971a", "#d79921", "#458588"], 16),
            ("Website 2026", ["#0b1d3a", "#ffb703", "#fb8500", "#8ecae6", "#219ebc"], 9), ("Logo ideas", ["#9141ac", "#c061cb", "#dc8add"], 3), ("Recent colors", RECENT, 6)]
    for i, (nm, cols, n) in enumerate(pals):
        y = 56 + i * 64
        r = frame(col, 6, y, 228, 58, name=f"Palette {nm}", fill="#3584e433" if i == 0 else None, r=10)
        text(r, 12, 9, nm, 13, FG, "Bold" if i == 0 else "Medium")
        text(r, 0, 10, str(n), 12, DIM, w=216, align="right")
        for j, cc in enumerate((cols if isinstance(cols[0], str) else [c for _, c in cols])[:8]):
            rect(r, 12 + j * 22, 32, 20, 14, fill=cc, r=4)
    button(col, 10, H - HDR - TRAY - 40 - 48, 104, 36, "New", "plus", style="raised")
    button(col, 122, H - HDR - TRAY - 40 - 48, 108, 36, "Import", "import", style="raised")
    # palette detail
    x0 = 348; wd = STAGE_W - x0 - 24
    text(stage, x0, 24, "Anchan Brand", 24, FG, "Bold")
    text(stage, x0, 58, "11 colors  ·  edited 10 minutes ago", 13, DIM)
    button(stage, STAGE_W - 24 - 112, 24, 112, 34, "Export", "export", style="raised", drop=False)
    segmented(stage, STAGE_W - 24 - 112 - 92, 24, ["grid", "list"], 0, h=34, w=80, icons=True)
    cols = 4; tw = (wd - (cols - 1) * 14) / cols
    for i, (nm, c) in enumerate(PALETTE[:11]):
        cx = x0 + (i % cols) * (tw + 14); cy = 96 + (i // cols) * 148
        t = frame(stage, cx, cy, tw, 134, name=f"Color {nm}", fill=CARD, r=14, stroke=FG if i == 2 else None, sw=2)
        rect(t, 0, 0, tw, 82, fill=c, r=0)
        text(t, 12, 92, nm, 13, FG, "Bold")
        text(t, 12, 111, c.upper(), 12, DIM, font=MONO)
    nx = x0 + (11 % cols) * (tw + 14); ny = 96 + (11 // cols) * 148
    a = frame(stage, nx, ny, tw, 134, name="Add color", fill=None, r=14, stroke="#ffffff33", sw=2, dashes=[6, 5])
    icon(a, "plus", tw / 2 - 12, 42, 24, DIM, 2)
    ctext(a, 0, 76, tw, 20, "Add current", 13, DIM)
    palette_tray(tray, "pick", active=2)
    # inspector: selected color
    pick_inspector(ins, "HSL")
    return win

def pick_contrast(px, py):
    win, hd, stage, ins, tray = shell("Pick / Contrast checker", px, py, "pick", "Contrast", "Text on background")
    button(hd, 290, 7, 130, 34, "Pick color", "eyedropper", style="accent")
    rail(stage, PICK_TOOLS, "contrast")
    sw = STAGE_W
    prev = frame(stage, 100, 40, sw - 160, 300, name="Preview", fill="#3584e4", r=24)
    text(prev, 40, 40, "The quick brown fox", 40, "#ffffff", "Bold")
    text(prev, 40, 104, "Body text at 16 px. Jumps over the lazy dog and keeps going until the line wraps nicely.", 16, "#ffffff", w=560)
    text(prev, 40, 170, "Small 12 px caption text", 12, "#ffffff")
    big = frame(prev, sw - 160 - 220, 40, 180, 110, fill="#00000033", r=16)
    ctext(big, 0, 18, 180, 40, "3.8 : 1", 34, FG, "Bold")
    ctext(big, 0, 70, 180, 20, "APCA Lc 61", 13, "#ffffffcc")
    y = 370
    res = [("Large text", "AA", True), ("Large text", "AAA", False), ("Body text", "AA", False), ("Body text", "AAA", False), ("UI parts", "AA", True)]
    bw = (sw - 160 - 4 * 12) / 5
    for i, (t, lv, ok) in enumerate(res):
        c = frame(stage, 100 + i * (bw + 12), y, bw, 84, name="Result", fill=CARD, r=14)
        text(c, 14, 12, t, 12, DIM)
        text(c, 14, 34, lv, 22, FG, "Bold")
        b = frame(c, bw - 70, 38, 56, 24, fill="#26a26955" if ok else "#c01c2855", r=12)
        ctext(b, 0, 0, 56, 24, "Pass" if ok else "Fail", 12, "#8ff0a4" if ok else "#f66151", "Bold")
    y += 112
    fx = frame(stage, 100, y, sw - 160, 76, name="Fix suggestion", fill=CARD, r=14)
    icon(fx, "wand", 18, 30, 16, ACCF)
    text(fx, 46, 16, "Make it pass body text AA", 14, FG, "Bold")
    text(fx, 46, 40, "Darken the background to #1C71D8 (4.6 : 1), keeping the hue.", 13, DIM)
    rect(fx, sw - 160 - 250, 22, 32, 32, fill="#1c71d8", r=8)
    button(fx, sw - 160 - 206, 20, 90, 36, "Apply", style="accent")
    button(fx, sw - 160 - 108, 20, 90, 36, "Copy", style="raised")
    palette_tray(tray, "pick")
    segmented(ins, 16, 14, ["Adjust", "Formats", "Mix"], 0, h=34, w=INS - 32)
    cy = 66
    for lbl, c, nm in [("TEXT", "#ffffff", "Cloud  #FFFFFF"), ("BACKGROUND", "#3584e4", "Anchan Blue  #3584E4")]:
        field_label(ins, 20, cy, lbl); cy += 22
        r = frame(ins, 16, cy, INS - 32, 52, fill=CARD, r=12, stroke=ACC if lbl == "BACKGROUND" else None, sw=2)
        rect(r, 10, 10, 32, 32, fill=c, r=8, stroke="#ffffff33")
        vtext(r, 54, 0, 52, nm, 13, FG, "Medium")
        icon(r, "eyedropper", INS - 32 - 30, 18, 16, DIM)
        cy += 66
    button(ins, 16, cy - 6, INS - 32, 34, "Swap", "swap", style="raised")
    cy += 46
    text(ins, 20, cy, "Editing: Background", 13, FG, "Bold"); cy += 30
    sliders_block(ins, 20, cy, INS - 40, "HSL")
    return win

MW = 360

def mini_header(win, tab):
    hd = frame(win, 0, 0, MW, 48, name="Header", fill=HEAD)
    button(hd, 8, 8, 32, 32, ic="expand")  # swap to the full window
    segmented(hd, 46, 8, ["sliders", "palette"], tab, h=32, w=80, icons=True)
    text(hd, 0, 16, ["Pick", "Palettes"][tab], 13, FG, "Bold", w=MW, align="center")
    button(hd, MW - 76, 8, 32, 32, ic="menu")
    win_close(hd, MW - 36, 12)
    sep(hd, 0, 47, MW, "#00000066")

def pick_mini(px, py):
    """Compact picker: everything the earlier picker had, with the swatch on top."""
    h = 556
    win = window(px, py, MW, h, "Pick mini / Adjust tab")
    mini_header(win, 0)
    # 100 tall: the name on the line of "Was"; copy (in the entry's format) beside the eyedropper.
    sw = frame(win, 16, 62, MW - 32, 100, name="Swatch", fill=hx(*CUR), r=16)
    text(sw, 16, 64, "Anchan Blue", 17, FG, "Bold")
    c = frame(sw, MW - 32 - 92, 12, 36, 36, name="Copy", fill="#00000040", r=18)
    icon(c, "copy", 10, 10, 16, FG)
    b = frame(sw, MW - 32 - 48, 12, 36, 36, name="Eyedropper", fill="#00000040", r=18)
    icon(b, "eyedropper", 10, 10, 16, FG)
    was = frame(sw, MW - 32 - 74, 64, 62, 24, name="Was chip", fill="#2a6fc9", r=12, stroke="#ffffff55")
    icon(was, "undo", 8, 5, 14, FG)
    text(was, 26, 5, "Was", 11, FG, "Bold")
    cy = 178
    entry(win, 16, cy, MW - 32 - 86 - 8, 36, "#3584E4", mono=True, size=14)
    icon(win, "down", 16 + MW - 32 - 86 - 8 - 26, cy + 11, 14, DIM)  # the format dropdown
    button(win, MW - 16 - 80, cy, 80, 36, "RGB", style="raised", drop=True)
    cy += 62
    cy = sliders_block(win, 16, cy, MW - 32, "RGB", alpha=0.9, value_w=56)
    sep(win, 16, cy - 8, MW - 32)
    b = button(win, 10, cy + 2, 140, 28, style="flat")
    vtext(b, 10, 0, 28, "Anchan Brand", 12, FG, "Medium"); icon(b, "down", 116, 8, 12, DIM)
    text(win, 0, cy + 9, "11 colors", 11, DIM, w=MW - 16, align="right")
    for i, (nm, c) in enumerate(PALETTE[:9]):
        swatch(win, 16 + i * 32, cy + 40, 26, c, r=8, ring=True, sel=(i == 2))
    button(win, 16 + 9 * 32, cy + 40, 26, 26, ic="plus", style="raised", r=8)
    pop = popover(None, px + 70, py + 44, 230, 212, name="Pick mini / Context menu")
    menu_items(pop, [("Show Opacity", None, "checked"), ("Show Magnifier", None, "checked"), "sep",
                     ("Full Window", None, None), ("Open Snap", None, None), ("Open Ruler", None, None), "sep",
                     ("Preferences", "Ctrl+,", None)], w=218, ih=28)
    # The value entry's chevron: every format with the current color in it.
    fmt = popover(None, px + 60, py + 270, 270, 280, name="Pick mini / Color format dropdown (live values)")
    menu_items(fmt, [("#3584E4", None, "radioed"), ("rgb(53, 132, 228)", None, "radio"), ("rgb(21%, 52%, 89%)", None, "radio"),
                     ("rgb(0.21, 0.52, 0.89)", None, "radio"), ("hsl(213, 76%, 55%)", None, "radio"), ("hsv(213, 77%, 89%)", None, "radio"),
                     ("oklch(61% 0.16 255)", None, "radio"), ("cmyk(77, 42, 0, 11)", None, "radio")], w=258, ih=28)
    return win

MINI_PALS = [("Recent colors", RECENT), ("Anchan Brand", [c for _, c in PALETTE]), ("GNOME", ["#3584e4", "#33d17a", "#f6d32d", "#ff7800", "#e01b24", "#9141ac", "#986a44", "#deddda", "#5e5c64", "#241f31"]),
             ("Gruvbox", ["#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984"]),
             ("Website 2026", ["#0b1d3a", "#ffb703", "#fb8500", "#8ecae6", "#219ebc"])]

def pick_mini_palettes(px, py):
    h = 556
    win = window(px, py, MW, h, "Pick mini / Palettes tab")
    mini_header(win, 1)
    entry(win, 16, 62, MW - 32 - 44, 36, "Search palettes and colors", placeholder=True, ic="search", size=12)
    button(win, MW - 52, 62, 36, 36, ic="plus", style="raised")
    cy = 112
    # Recent colors first (it fills itself: no add cell, never active), then the library in the
    # order the person dragged it into; the active palette starts open.
    for i, (nm, cols) in enumerate(MINI_PALS):
        if i <= 1:
            recent = i == 0
            cols = cols[:8] if recent else cols
            n = len(cols) + (0 if recent else 1)
            ch = 46 + ((n + 7) // 8) * 38 + 6
            c = frame(win, 12, cy, MW - 24, ch, name=f"Palette {nm} (open)", fill=CARD2, r=12)
            icon(c, "down", 12, 16, 14, FG)
            text(c, 34, 14, nm, 13, FG, "Medium" if recent else "Bold")
            if not recent:
                ell(c, 34 + len(nm) * 7.6 + 6, 20, 6, 6, fill=ACCF, name="Active dot")
            text(c, 0, 15, f"{len(cols)}", 12, DIM, w=MW - 24 - 14, align="right")
            for j, cc in enumerate(cols):
                swatch(c, 14 + (j % 8) * 40, 46 + (j // 8) * 38, 30, cc, r=8, ring=True, sel=(not recent and j == 2))
            if not recent:
                jx = len(cols)
                b = frame(c, 14 + (jx % 8) * 40, 46 + (jx // 8) * 38, 30, 30, name="Add current", r=8, fill="#ffffff0d")
                icon(b, "plus", 8, 8, 14, DIM)
            cy += ch + 8
        else:
            if cy + 52 > h - 80:
                break  # the list scrolls under the footer
            c = frame(win, 12, cy, MW - 24, 52, name=f"Palette {nm}", fill=CARD, r=12)
            icon(c, "right", 12, 19, 14, DIM)
            text(c, 34, 9, nm, 13, FG, "Medium")
            text(c, 0, 10, f"{len(cols)}", 12, DIM, w=MW - 24 - 14, align="right")
            strip = frame(c, 34, 30, min(len(cols), 10) * 18, 12, name="Strip", r=4)
            for j, cc in enumerate(cols[:10]):
                rect(strip, j * 18, 0, 18, 12, fill=cc, r=0)
            cy += 60
    sep(win, 0, h - 72, MW)
    button(win, 16, h - 62, 158, 36, "Import", "import", style="raised")
    button(win, 186, h - 62, 158, 36, "Export", "export", style="raised")
    pop = popover(None, px + 150, py + 200, 230, 248, name="Pick mini / Swatch menu")
    menu_items(pop, [("Use Color", "Enter", None), ("Copy #3584E4", "Ctrl+C", None), ("Rename…", "F2", None), ("Move to Palette", None, "sub"),
                     "sep", ("Set as Active Palette", None, None), "sep", ("Remove", "Delete", None)], w=218)
    # Right-click (or double-click the name) on a palette's header; drag a header to reorder.
    hp = popover(None, px + 150, py + 470, 230, 120, name="Pick mini / Palette header menu")
    menu_items(hp, [("Rename…", None, None), ("Set as Active Palette", None, None), "sep", ("Delete Palette", None, None)], w=218)
    return win
