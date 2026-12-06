from kit import *
from pick import desktop, fake_browser

def ruler(par, x, y, length, horizontal=True, bg="#ffffff", fg="#000000", t=40, readout=None, name="Ruler", opacity_bg=None, sel=False):
    w, h = (length, t) if horizontal else (t, length)
    r = frame(par, x, y, w, h, name=name, fill=bg, r=4, fx=SOFT, stroke=fg + "33", sw=1)
    segs = []
    for p in range(0, length + 1, 2):
        L = 12 if p % 50 == 0 else (7 if p % 10 == 0 else 4)
        if horizontal:
            segs.append(f"M{p} 0 V{L} M{p} {t} V{t - L}")
        else:
            segs.append(f"M0 {p} H{L} M{t} {p} H{t - L}")
    vec(r, " ".join(segs), 0, 0, stroke=fg, sw=1, cap="none", name="Ticks")
    for p in range(100, length, 100):
        lab = str(p)
        if horizontal:
            text(r, p - 30, t / 2 - 7, lab, 11, fg, "Medium", w=60, align="center", font=MONO)
        else:
            text(r, 0, p - 7, lab, 10, fg, "Medium", w=t, align="center", font=MONO)
    if horizontal:
        text(r, 4, t / 2 - 7, "px", 10, fg + "99", font=MONO)
    if readout is not None:
        if horizontal:
            rect(r, readout, 0, 1.5, t, fill=ACC)
            b = frame(par, x + readout + 6, y + t + 6, 64, 24, fill=ACC, r=6, fx=SOFT)
        else:
            rect(r, 0, readout, t, 1.5, fill=ACC)
            b = frame(par, x + t + 6, y + readout - 12, 64, 24, fill=ACC, r=6, fx=SOFT)
        ctext(b, 0, 0, 64, 24, f"{readout} px", 12, FG, "Bold", font=MONO)
    return r

def ruler_desktop(px, py):
    d = desktop("Ruler / On the desktop (horizontal + vertical)", px, py)
    fake_browser(d, 160, 90, 1000, 640)
    ruler(d, 160, 380, 1000, True, readout=412, name="Ruler horizontal (Paper)")
    ruler(d, 1210, 90, 700, False, bg="#f6d32d", fg="#1e1e1e", readout=222, name="Ruler vertical (Highlighter)")
    note = frame(d, 160, 800, 640, 64, fill="#1e1e22e6", r=14)
    text(note, 18, 12, "The ruler is the whole window: no title bar, no border.", 13, FG, "Bold")
    text(note, 18, 34, "Drag to move · drag an end to resize · R or middle-click rotates · right-click for the menu", 12, DIM)
    return d

def ruler_menu(px, py):
    d = desktop("Ruler / Right-click menu", px, py, 1000, 680)
    ruler(d, 80, 140, 800, True, readout=300)
    pop = popover(d, 380, 196, 280, 400, name="Ruler menu")
    menu_items(pop, [("Horizontal", None, "radioed"), ("Vertical", "R", "radio"), "sep",
                     ("Background", None, "sub"), ("Opacity", None, "sub"), ("Length", None, "sub"),
                     ("Blur Background", None, "check"), "sep",
                     ("Keep on Top…", None, None), ("Lock Position", "L", "check"), ("Show Cursor Readout", None, "checked"), "sep",
                     ("Settings…", "Ctrl+,", None), ("Close", "Esc", None)], w=268)
    sub = popover(d, 664, 250, 220, 190, name="Background submenu")
    text(sub, 14, 12, "Background", 12, DIM, "Bold")
    for i, (nm, c) in enumerate([("Paper", "#ffffff"), ("Ink", "#1e1e1e"), ("Highlighter", "#f6d32d"), ("Anchan Blue", "#3584e4"), ("Glass", "#ffffff40")]):
        yy = 36 + (i // 3) * 64; xx = 14 + (i % 3) * 66
        rect(sub, xx, yy, 56, 36, fill=c, r=8, stroke=FG if i == 0 else "#ffffff33", sw=2 if i == 0 else 1)
        ctext(sub, xx - 6, yy + 38, 68, 16, nm, 10, DIM)
    b = frame(sub, 14 + 2 * 66, 100, 56, 36, fill="#ffffff12", r=8)
    icon(b, "plus", 20, 10, 16, DIM)
    note = frame(d, 80, 608, 840, 56, fill="#1e1e22e6", r=12)
    text(note, 16, 10, "GNOME note: apps cannot force themselves on top under Wayland.", 12, FG, "Bold")
    text(note, 16, 30, "“Keep on Top…” opens GNOME's own window menu, where Always on Top works. Windows and macOS just toggle it.", 12, DIM)
    return d

def ruler_settings(px, py):
    w, h = 560, 750
    win = window(px, py, w, h, "Ruler / Settings dialog")
    hd = frame(win, 0, 0, w, 48, name="Header", fill=POP)
    text(hd, 0, 15, "Ruler Settings", 14, FG, "Bold", w=w, align="center")
    win_close(hd, w - 36, 12)
    body = frame(win, 0, 48, w, h - 48, fill=POP)
    cy = 12
    label(body, 28, cy, "Presets"); cy += 28
    for i, (nm, bg, fg) in enumerate([("Paper", "#ffffff", "#000000"), ("Ink", "#1e1e1e", "#ffffff"), ("Highlighter", "#f6d32d", "#1e1e1e"), ("Glass", "#ffffff40", "#ffffff")]):
        x = 24 + i * 128
        c = frame(body, x, cy, 120, 62, fill=CARD, r=12, stroke=FG if i == 0 else None, sw=2)
        ruler(c, 10, 10, 100, True, bg=bg, fg=fg, t=24)
        ctext(c, 0, 40, 120, 18, nm, 12, FG if i == 0 else DIM, "Medium")
    cy += 80
    label(body, 28, cy, "Appearance"); cy += 28
    cd = card(body, 24, cy, w - 48, 6 * 50)
    rows_ = ["Background", "Ticks and numbers", "Background opacity", "Blur background", "Thickness", "Font"]
    for i, t2 in enumerate(rows_):
        yy = i * 50
        if i: sep(cd, 0, yy, w - 48)
        row(cd, 0, yy, w - 48, t2, h=50)
    swatch(cd, w - 48 - 48, 10, 30, "#ffffff", r=8, ring=True)
    swatch(cd, w - 48 - 48, 60, 30, "#000000", r=8, ring=True)
    slider(cd, w - 48 - 230, 115, 160, 0.85); text(cd, w - 48 - 62, 116, "85%", 12, FG, font=MONO)
    switch(cd, w - 48 - 56, 163, False)
    entry(cd, w - 48 - 110, 208, 96, 34, "40 px", mono=True)
    b = button(cd, w - 48 - 190, 258, 176, 34, "Adwaita Sans 11", style="raised", drop=True, size=12)
    cy += 6 * 50 + 22
    label(body, 28, cy, "Behavior"); cy += 28
    cd = card(body, 24, cy, w - 48, 4 * 50)
    for i, (t2, on) in enumerate([("Show cursor readout", True), ("Ticks on both edges", True), ("Remember position and length", True), ("Ask GNOME to keep it on top", False)]):
        yy = i * 50
        if i: sep(cd, 0, yy, w - 48)
        row(cd, 0, yy, w - 48, t2, h=50); switch(cd, w - 48 - 56, yy + 13, on)
    return win
