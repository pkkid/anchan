from kit import *
from shell import PALETTE

def cover(px, py):
    c = frame(None, px, py, 1360, 620, name="Cover", fill="#151518", r=24)
    rect(c, 0, 0, 1360, 8, fills=lin(["#ff7a59", "#c84bdb", "#4f6bff", "#33d17a"]))
    text(c, 60, 56, "Anchan", 56, FG, "Bold")
    text(c, 60, 130, "Screenshots, colors and a ruler in one GNOME-first app. Mockups v1, 2026-11-29.", 18, DIM)
    cols = [("camera", "Snap", "Capture, annotate and frame screenshots. Arrows, text, blur, pixelate, redact, numbered steps, gradient backgrounds, borders, corners and saved looks."),
            ("eyedropper", "Pick", "A loupe eyedropper, a color editor with live gradient sliders, copy formats, named palettes, tints, harmonies and a contrast checker."),
            ("ruler", "Ruler", "A borderless pixel ruler. Horizontal or vertical, any background, cursor readout. The ruler is the whole window.")]
    for i, (ic, t, d) in enumerate(cols):
        x = 60 + i * 420
        k = frame(c, x, 190, 396, 200, name=f"Tool {t}", fill="#ffffff0d", r=18)
        b = frame(k, 24, 24, 48, 48, fill=ACC, r=14); icon(b, ic, 12, 12, 24, FG, 2)
        text(k, 88, 34, t, 24, FG, "Bold")
        text(k, 24, 92, d, 14, DIM, w=348, lh="150%")
    text(c, 60, 420, "One shell, three tools", 18, FG, "Bold")
    pts = ["Snap and Pick share one window layout: a tool switcher in the header, an inspector on the left (Snap's tools in a grid at its top), the stage, and Pick's floating rail.",
           "Palettes are shared too: the tray along the bottom of Pick, and the colors dropdown in Snap's inspector, so palettes made in Pick are one click away when coloring arrows and text.",
           "Every button is a command, so `anchan run snap.annot.add …` or the MCP server can do anything the window can.",
           "Each tool opens on its own from a shortcut or the tray: a capture opens only Snap, a pick opens only the loupe."]
    for i, p in enumerate(pts):
        ell(c, 62, 458 + i * 34 + 6, 7, 7, fill=ACCF)
        text(c, 82, 456 + i * 34, p, 14, "#ffffffcc", w=1220)
    return c

def tray_menu(px, py):
    d = frame(None, px, py, 520, 520, name="Tray / Top bar menu", fills=lin(["#1c3b6e", "#5a3a8c"], frm=[0, 0], to=[1, 1]), r=16)
    top = frame(d, 0, 0, 520, 32, fill="#000000")
    ctext(top, 0, 0, 220, 32, "Sun Nov 29  10:42", 13, FG, "Bold")
    rect(top, 380, 4, 26, 24, fill="#ffffff33", r=12); icon(top, "eyedropper", 385, 8, 16, FG)
    icon(top, "power", 490, 8, 16, FG)
    pop = popover(d, 180, 40, 320, 460, name="Anchan tray menu")
    menu_items(pop, [("Capture", None, "header"), ("Area", "Ctrl+Shift+A", None), ("Window", "Ctrl+Shift+W", None), ("Full Screen", "Ctrl+Shift+F", None),
                     ("Capture in 5 seconds", None, None), "sep",
                     ("Color", None, "header"), ("Pick a Color", "Ctrl+Shift+C", "hover"), ("Open Palettes", None, None), "sep",
                     ("Show Ruler", "Ctrl+Shift+R", None), "sep", ("Preferences", None, None), ("Quit Anchan", None, None)], w=308)
    return d

def flow(px, py):
    c = frame(None, px, py, 820, 520, name="Flow / Shortcut to window", fill="#151518", r=16)
    text(c, 28, 24, "How a global shortcut opens just one tool", 18, FG, "Bold")
    text(c, 28, 54, "Shortcuts are set in GNOME Settings ▸ Keyboard ▸ Custom Shortcuts and run an Anchan command line.", 13, DIM, w=760)
    steps = [("keyboard", "Ctrl+Shift+A", "GNOME custom shortcut"), ("info", "anchan snap --area", "CLI command"), ("power", "Anchan running?", "yes: hand off over D-Bus\nno: start, then exit when done"),
             ("area", "GNOME screenshot UI", "portal picks the area"), ("camera", "Snap window", "image on clipboard, editor open")]
    for i, (ic, t, s) in enumerate(steps):
        x = 28 + i * 156
        k = frame(c, x, 110, 140, 150, fill="#ffffff0d", r=14)
        b = frame(k, 14, 14, 36, 36, fill=ACC, r=10); icon(b, ic, 10, 10, 16, FG)
        text(k, 14, 62, t, 13, FG, "Bold", w=116)
        text(k, 14, 100, s, 11, DIM, w=116)
        if i < 4: icon(c, "right", x + 141, 177, 14, DIM)
    cmds = [("anchan snap --area", "Region capture via portal"), ("anchan snap --screen --delay 5", "Full screen after 5 s"), ("anchan snap --open file.png", "Edit an existing image"),
            ("anchan pick", "Loupe straight away, copy on click"), ("anchan pick --window", "Open the Pick editor"), ("anchan ruler --vertical", "Show a ruler"),
            ("anchan run <id> --params '{…}'", "Any command, headless"), ("anchan mcp", "MCP server for agents")]
    for i, (cm, d2) in enumerate(cmds):
        x = 28 + (i % 2) * 390; y = 290 + (i // 2) * 52
        k = frame(c, x, y, 374, 42, fill="#ffffff0d", r=10)
        vtext(k, 12, 0, 42, cm, 12, "#8ff0a4", font=MONO)
        vtext(k, 0, 0, 42, d2, 11, DIM, w=360, align="right")
    return c

def prefs(px, py, page="general"):
    w, h = 640, 760
    win = window(px, py, w, h, f"Preferences / {page.title()}", bg=POP)
    hd = frame(win, 0, 0, w, 48, fill=POP)
    segmented(hd, w / 2 - 210, 8, ["General", "Snap", "Pick", "Shortcuts"], ["general", "snap", "pick", "shortcuts"].index(page), h=32, w=420)
    win_close(hd, w - 36, 12)
    body = frame(win, 0, 48, w, h - 48, fill=POP)
    cy = 16
    if page == "general":
        label(body, 32, cy, "Running"); cy += 28
        cd = card(body, 24, cy, w - 48, 3 * 58)
        for i, (t, s, on) in enumerate([("Keep running in the background", "Shortcuts open instantly; the tray menu stays available", True),
                                          ("Show icon in the top bar", "Needs the AppIndicator extension on GNOME", True),
                                          ("Start at login", None, False)]):
            if i: sep(cd, 0, i * 58, w - 48)
            row(cd, 0, i * 58, w - 48, t, s, h=58); switch(cd, w - 48 - 56, i * 58 + 17, on)
        cy += 3 * 58 + 24
        label(body, 32, cy, "Appearance"); cy += 28
        cd = card(body, 24, cy, w - 48, 58)
        row(cd, 0, 0, w - 48, "Style", h=58)
        segmented(cd, w - 48 - 250, 13, ["System", "Light", "Dark"], 0, h=32, w=236)
        cy += 58 + 24
        label(body, 32, cy, "Files"); cy += 28
        cd = card(body, 24, cy, w - 48, 2 * 58)
        row(cd, 0, 0, w - 48, "Screenshots folder", "~/Pictures/Screenshots", h=58); icon(cd, "folder", w - 48 - 36, 21, 16, DIM)
        sep(cd, 0, 58, w - 48)
        row(cd, 0, 58, w - 48, "Palettes folder", "~/.local/share/anchan/palettes", h=58); icon(cd, "folder", w - 48 - 36, 58 + 21, 16, DIM)
        cy += 2 * 58 + 24
        label(body, 32, cy, "Automation"); cy += 28
        cd = card(body, 24, cy, w - 48, 58)
        row(cd, 0, 0, w - 48, "Allow agents over MCP", "Only while you are signed in", h=58); switch(cd, w - 48 - 56, 17, True)
    else:
        text(body, 32, cy, "Anchan can't register global shortcuts itself on GNOME. Add these as custom shortcuts and they open just the tool you need.", 13, DIM, w=w - 64, lh="140%")
        cy += 60
        button(body, 24, cy, 280, 36, "Open GNOME Keyboard Settings", "keyboard", style="raised")
        cy += 56
        label(body, 32, cy, "Commands"); cy += 28
        rows_ = [("Capture area", "anchan snap --area", "Ctrl+Shift+A"), ("Capture window", "anchan snap --window", "Ctrl+Shift+W"),
                 ("Capture screen", "anchan snap --screen", "Ctrl+Shift+F"), ("Pick a color", "anchan pick", "Ctrl+Shift+C"),
                 ("Open Pick", "anchan pick --window", "None"), ("Show ruler", "anchan ruler", "Ctrl+Shift+R")]
        cd = card(body, 24, cy, w - 48, len(rows_) * 62)
        for i, (t, cm, k) in enumerate(rows_):
            yy = i * 62
            if i: sep(cd, 0, yy, w - 48)
            text(cd, 16, yy + 11, t, 13, FG)
            text(cd, 16, yy + 33, cm, 12, "#8ff0a4", font=MONO)
            kb = frame(cd, w - 48 - 190, yy + 17, 120, 28, fill="#ffffff17", r=7)
            ctext(kb, 0, 0, 120, 28, k, 12, FG if k != "None" else DIM, "Medium")
            button(cd, w - 48 - 56, yy + 13, 36, 36, ic="copy")
        cy += len(rows_) * 62 + 18
        text(body, 32, cy, "The key shown is a suggestion. Copy the command, then set the key in GNOME.", 12, DIM, w=w - 64)
    return win
