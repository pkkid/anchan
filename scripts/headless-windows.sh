#!/usr/bin/env bash
# Checks which windows Anchan maps on Wayland, in a private headless GNOME session
# (scripts/headless-run.sh). See docs/development.md, "Headless runs".
#
#   scripts/headless-windows.sh [--wait SECS] [--shot FILE.png] [--backdrop] [--log FILE]
#                               -- STEP [STEP...]
#
# Each STEP is one argument:
#
#   "pick --mini"     runs `anchan pick --mini`: the first one is the primary, logged with
#                     WAYLAND_DEBUG=client; later ones forward to it and exit
#   @sleep SECS       waits
#   @close            presses Alt+F4: the compositor closes the focused window
#   @key KEY...       presses keys together: Escape, Tab, Alt_L, F4 ("@key Alt_L Tab"
#                     focuses the previous window)
#   @backdrop         opens a full-screen magenta window on top (see --backdrop)
#   @expect A,B       checks that exactly the toplevels titled A and B have a buffer now
#                     (an empty list after the space, "@expect -", means none)
#
# --log keeps the raw log (the steps and the primary's WAYLAND_DEBUG output) in FILE.
# --backdrop first opens a full-screen magenta window, so a stray empty window shows as
# black in the screenshot. The backdrop is not logged and not counted.
#
# Afterwards it prints every toplevel the primary created, with its titles and when it got its
# first buffer and was destroyed, and the result of each @expect. It exits 1 when an @expect
# failed. The binary is ANCHAN_BIN, by default target/debug/anchan (build it first).
# HEADLESS_WINDOWS_VERBOSE=1 also prints the session's own output.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
wait_secs=""
shot=()
backdrop=0
save_log=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --wait) wait_secs="$2"; shift 2 ;;
        --shot) shot=(--shot "$2"); shift 2 ;;
        --backdrop) backdrop=1; shift ;;
        --log) save_log="$(realpath -m "$2")"; shift 2 ;;
        --) shift; break ;;
        *) echo "headless-windows: unknown option $1" >&2; exit 2 ;;
    esac
done
if [[ $# -eq 0 ]]; then
    echo "usage: $0 [--wait SECS] [--shot FILE.png] [--backdrop] [--log FILE] -- STEP..." >&2
    exit 2
fi

if [[ "${HEADLESS_WINDOWS_INNER:-}" == 1 ]]; then
    # Inner half: runs inside the private session and writes one log.
    log="$HEADLESS_WINDOWS_LOG"
    mark() { echo "@@ $(date -u +%T.%N | cut -c1-15) $*" >>"$log"; }
    input() {
        # Mutter's RemoteDesktop API, on the private bus. One connection: mutter ends the
        # session when its caller disconnects. Presses the keys named, then lets them go.
        python3 - "$@" <<'PY'
import sys
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
name, root = "org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop"
def call(path, iface, method, args):
    return bus.call_sync(name, path, iface, method, args, None, 0, -1, None).unpack()
session = call(root, name, "CreateSession", None)[0]
iface = name + ".Session"
names = sys.argv[1:]
call(session, iface, "Start", None)
def keysym(sym, pressed):
    call(session, iface, "NotifyKeyboardKeysym", GLib.Variant("(ub)", (sym, pressed)))
# Mutter adds the virtual keyboard on its first key, which clients miss: a Shift first.
keysym(0xFFE1, True)
keysym(0xFFE1, False)
GLib.usleep(1_000_000)
syms = [{"Alt_L": 0xFFE9, "F4": 0xFFC1, "Escape": 0xFF1B, "Tab": 0xFF09}[n] for n in names]
for sym in syms:
    keysym(sym, True)
for sym in reversed(syms):
    keysym(sym, False)
GLib.usleep(500_000)
call(session, iface, "Stop", None)
PY
    }
    backdrop() {
        python3 - <<'PY' >/dev/null 2>&1 &
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
css = Gtk.CssProvider()
css.load_from_data(b"window { background: #ff00ff; }")
def activate(app):
    Gtk.StyleContext.add_provider_for_display(
        Gtk.Widget.get_display(Gtk.Window()), css, Gtk.STYLE_PROVIDER_PRIORITY_USER)
    win = Gtk.ApplicationWindow(application=app, title="backdrop")
    win.fullscreen()
    win.present()
app = Gtk.Application(application_id="org.example.Backdrop")
app.connect("activate", activate)
app.run([])
PY
        sleep 1.5
    }
    if [[ "$HEADLESS_WINDOWS_BACKDROP" == 1 ]]; then
        backdrop
    fi
    first=1
    for step in "$@"; do
        mark "$step"
        case "$step" in
            "@sleep "*) sleep "${step#@sleep }" ;;
            @close) input Alt_L F4 ;;
            @backdrop) backdrop ;;
            # shellcheck disable=SC2086 # one or more key names
            "@key "*) input ${step#@key } ;;
            "@expect "*) ;;
            *)
                # shellcheck disable=SC2086 # a step is anchan's arguments, split on spaces
                if [[ $first == 1 ]]; then
                    WAYLAND_DEBUG=client "$HEADLESS_WINDOWS_BIN" $step >>"$log" 2>&1 &
                    first=0
                else
                    "$HEADLESS_WINDOWS_BIN" $step >>"$log" 2>&1 || true
                fi
                ;;
        esac
    done
    mark "@end"
    # Keep the session up for the screenshot; headless-run stops everything after --wait.
    wait
    exit 0
fi

bin="${ANCHAN_BIN:-$here/../target/debug/anchan}"
if [[ ! -x "$bin" ]]; then
    echo "headless-windows: no binary at $bin (cargo build -p anchan, or set ANCHAN_BIN)" >&2
    exit 2
fi
if [[ -z "$wait_secs" ]]; then
    # Enough for the steps' sleeps, plus time to start.
    wait_secs=4
    for step in "$@"; do
        if [[ "$step" == "@sleep "* ]]; then
            wait_secs=$(python3 -c "print($wait_secs + ${step#@sleep } + 0.5)")
        fi
    done
fi
work="$(mktemp -d "${TMPDIR:-/tmp}/anchan-windows.XXXXXX")"
trap 'rm -rf "$work"' EXIT
log="$work/log"
: >"$log"
HEADLESS_WINDOWS_INNER=1 HEADLESS_WINDOWS_LOG="$log" HEADLESS_WINDOWS_BIN="$(realpath "$bin")" \
    HEADLESS_WINDOWS_BACKDROP="$backdrop" \
    "$here/headless-run.sh" --wait "$wait_secs" "${shot[@]}" -- "$0" -- "$@" \
    >"$work/session.out" 2>&1 || {
    status=$?
    echo "headless-windows: the headless run failed ($status); its output follows" >&2
    cat "$work/session.out" >&2
    exit "$status"
}
if [[ -n "$save_log" ]]; then
    cp "$log" "$save_log"
fi
if [[ -n "${HEADLESS_WINDOWS_VERBOSE:-}" ]]; then
    cat "$work/session.out" >&2
fi

python3 - "$log" <<'PY'
import re, sys

created = re.compile(r"-> xdg_surface#(\d+)\.get_toplevel\(new id xdg_toplevel#(\d+)\)")
xdg_surface = re.compile(r"-> xdg_wm_base#\d+\.get_xdg_surface\(new id xdg_surface#(\d+), wl_surface#(\d+)\)")
title = re.compile(r'-> xdg_toplevel#(\d+)\.set_title\("(.*)"\)')
attach = re.compile(r"-> wl_surface#(\d+)\.attach\((nil|wl_buffer#\d+)")
destroy = re.compile(r"-> xdg_toplevel#(\d+)\.destroy\(\)")
stamp = re.compile(r"^\[(\d+:\d+:\d+\.\d{6})\]")

surface_of_xdg = {}
toplevels = []      # every toplevel, in creation order
live = {}           # toplevel id -> its record
by_surface = {}     # wl_surface id -> its live toplevel record
checks = []

def mapped():
    return sorted(t["titles"][-1] if t["titles"] else "?"
                  for t in live.values() if t["buffer"])

for line in open(sys.argv[1], errors="replace"):
    when = stamp.match(line)
    at = when.group(1) if when else ""
    if line.startswith("@@ "):
        _, at, step = line.rstrip("\n").split(" ", 2)
        if step.startswith("@expect "):
            want = sorted(w for w in step[len("@expect "):].split(",") if w and w != "-")
            checks.append((at, want, mapped()))
        elif not step.startswith("@sleep"):
            print(f"{at}  step: {step}")
        continue
    if m := xdg_surface.search(line):
        surface_of_xdg[m.group(1)] = m.group(2)
    elif m := created.search(line):
        record = {"id": m.group(2), "surface": surface_of_xdg.get(m.group(1)), "titles": [],
                  "buffer": False, "first_buffer": None, "destroyed": None, "created": at}
        toplevels.append(record)
        live[record["id"]] = record
        by_surface[record["surface"]] = record
        print(f"{at}  toplevel #{record['id']} created")
    elif m := title.search(line):
        record = live.get(m.group(1))
        if record is not None and (not record["titles"] or record["titles"][-1] != m.group(2)):
            record["titles"].append(m.group(2))
            print(f"{at}  toplevel #{record['id']} titled {m.group(2)!r}")
    elif m := attach.search(line):
        record = by_surface.get(m.group(1))
        if record is not None:
            had = record["buffer"]
            record["buffer"] = m.group(2) != "nil"
            if record["buffer"] and not had:
                record["first_buffer"] = record["first_buffer"] or at
                print(f"{at}  toplevel #{record['id']} {record['titles'][-1:]} gets a buffer (mapped)")
            elif had and not record["buffer"]:
                print(f"{at}  toplevel #{record['id']} unmapped")
    elif m := destroy.search(line):
        record = live.pop(m.group(1), None)
        if record is not None:
            record["destroyed"] = at
            by_surface.pop(record["surface"], None)
            print(f"{at}  toplevel #{record['id']} {record['titles'][-1:]} destroyed")

print()
print("toplevels:")
for t in toplevels:
    print(f"  #{t['id']}: titles {' -> '.join(t['titles']) or '?'}; "
          f"first buffer {t['first_buffer'] or 'never'}; destroyed {t['destroyed'] or 'no'}")
failed = 0
for at, want, got in checks:
    ok = want == got
    failed += not ok
    print(f"{'PASS' if ok else 'FAIL'} {at}: mapped {got}, expected {want}")
sys.exit(1 if failed else 0)
PY
