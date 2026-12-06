#!/usr/bin/env bash
# Run a command inside a private headless GNOME session, so nothing reaches the live desktop.
# See docs/development.md, "Headless runs".
#
#   scripts/headless-run.sh [--size WxH] [--monitor WxH]... [--wait SECS] [--shot FILE.png] \
#       -- COMMAND [ARGS...]
#
# Starts a private D-Bus session bus, a private PipeWire and WirePlumber, and
# `mutter --headless` with one virtual monitor (--size), plus one more per --monitor, all under
# a fresh XDG_RUNTIME_DIR. COMMAND runs
# against that compositor with the live session's display, bus, audio and accessibility
# addresses removed or replaced. After SECS seconds (default 3) it saves a screenshot of the
# first virtual monitor to FILE when --shot is given, then stops COMMAND and everything it started.
set -euo pipefail

size=1280x800
wait_secs=3
shot=""
extra=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --size) size="$2"; shift 2 ;;
        --monitor) extra+=(--monitor "$2"); shift 2 ;;
        --wait) wait_secs="$2"; shift 2 ;;
        --shot) shot="$(realpath -m "$2")"; shift 2 ;;
        --) shift; break ;;
        *) echo "headless-run: unknown option $1" >&2; exit 2 ;;
    esac
done
if [[ $# -eq 0 ]]; then
    echo "usage: $0 [--size WxH] [--monitor WxH]... [--wait SECS] [--shot FILE.png] -- COMMAND [ARGS...]" >&2
    exit 2
fi

if [[ "${HEADLESS_RUN_INNER:-}" != 1 ]]; then
    # Outer half: a private runtime dir and session bus, with the live session's addresses gone.
    root="$(mktemp -d "${TMPDIR:-/tmp}/anchan-headless.XXXXXX")"
    # Bus-activated helpers (the document portal's FUSE mount) can take a moment to go away.
    trap 'rm -rf "$root" 2>/dev/null || { sleep 1; rm -rf "$root"; }' EXIT
    mkdir -m 700 "$root/run" "$root/home"
    # setsid puts the whole private session in one process group, stopped as a unit below.
    # The same live-session variables as LIVE_VARS in xtask/src/ci.rs, plus the bus address.
    setsid env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY -u XAUTHORITY \
        -u DBUS_SESSION_BUS_ADDRESS -u XDG_SESSION_TYPE -u PIPEWIRE_RUNTIME_DIR -u PIPEWIRE_REMOTE \
        -u PULSE_SERVER -u AT_SPI_BUS_ADDRESS \
        XDG_RUNTIME_DIR="$root/run" \
        XDG_CONFIG_HOME="$root/home/config" XDG_DATA_HOME="$root/home/data" \
        XDG_STATE_HOME="$root/home/state" XDG_CACHE_HOME="$root/home/cache" \
        GSETTINGS_BACKEND=memory GIO_USE_VFS=local GVFS_DISABLE_FUSE=1 HEADLESS_RUN_INNER=1 \
        dbus-run-session -- "$0" --size "$size" "${extra[@]}" --wait "$wait_secs" ${shot:+--shot "$shot"} -- "$@" &
    session=$!
    # Stop anything left in the session's group, such as a bus-activated helper.
    stop_session() {
        kill -TERM -- "-$session" 2>/dev/null || return 0
        # Longer than the inner cleanup's own grace, so it can still stop the command's group.
        for _ in $(seq 40); do kill -0 -- "-$session" 2>/dev/null || return 0; sleep 0.1; done
        kill -KILL -- "-$session" 2>/dev/null || true
    }
    trap 'stop_session; exit 143' TERM INT HUP
    status=0
    wait "$session" || status=$?
    stop_session
    exit "$status"
fi

# Inner half: runs on the private bus. Every process started here is killed on exit.
log="$XDG_RUNTIME_DIR/log"
pids=()
cleanup() {
    for ((i = ${#pids[@]} - 1; i >= 0; i--)); do kill -TERM -- "${pids[i]}" 2>/dev/null || true; done
    # Give everything two seconds to exit, then kill what is left.
    for _ in $(seq 20); do
        alive=0
        for p in "${pids[@]}"; do kill -0 -- "$p" 2>/dev/null && alive=1; done
        [[ $alive == 0 ]] && break
        sleep 0.1
    done
    for p in "${pids[@]}"; do kill -KILL -- "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 143' TERM INT HUP

pipewire >>"$log" 2>&1 & pids+=($!)
wireplumber >>"$log" 2>&1 & pids+=($!)
display="anchan-headless-$$"
virtual=(--virtual-monitor "$size")
for ((i = 1; i < ${#extra[@]}; i += 2)); do virtual+=(--virtual-monitor "${extra[i]}"); done
mutter --headless --wayland --no-x11 "${virtual[@]}" --wayland-display "$display" \
    >>"$log" 2>&1 & pids+=($!)
for _ in $(seq 100); do [[ -S "$XDG_RUNTIME_DIR/$display" ]] && break; sleep 0.1; done
if [[ ! -S "$XDG_RUNTIME_DIR/$display" ]]; then
    echo "headless-run: mutter did not start; log follows" >&2
    cat "$log" >&2
    exit 1
fi
export WAYLAND_DISPLAY="$display"

# Its own process group, so `cargo run` and anything else it spawns are stopped too.
setsid "$@" & app=$!
pids+=("-$app")
sleep "$wait_secs"
status=0
if ! kill -0 "$app" 2>/dev/null; then
    wait "$app" || status=$?
    echo "headless-run: command exited early with status $status" >&2
fi

if [[ -n "$shot" ]]; then
    # Record the virtual monitor through mutter's ScreenCast API and keep one frame. Mutter ends
    # a cast when its caller disconnects, so the D-Bus calls share one connection (python3-gobject).
    if python3 - "$shot" "$log" <<'PY'
import subprocess, sys
from gi.repository import Gio, GLib
shot, log = sys.argv[1], sys.argv[2]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
name, root = "org.gnome.Mutter.ScreenCast", "/org/gnome/Mutter/ScreenCast"
def call(path, method, args):
    iface = name + (".Session" if path != root else "")
    return bus.call_sync(name, path, iface, method, args, None, 0, -1, None).unpack()
session = call(root, "CreateSession", GLib.Variant("(a{sv})", ({},)))[0]
stream = call(session, "RecordMonitor", GLib.Variant("(sa{sv})", ("", {})))[0]
loop, node = GLib.MainLoop(), []
def added(_c, _s, _p, _i, _sig, params):
    node.append(params.unpack()[0])
    loop.quit()
bus.signal_subscribe(name, name + ".Stream", "PipeWireStreamAdded", stream, None, 0, added)
GLib.timeout_add_seconds(10, loop.quit)
call(session, "Start", None)
loop.run()
if not node:
    sys.exit("headless-run: no screencast stream")
with open(log, "a") as out:
    subprocess.run(["gst-launch-1.0", "-q", "pipewiresrc", f"path={node[0]}", "num-buffers=1",
                    "!", "videoconvert", "!", "pngenc", "!", "filesink", f"location={shot}"],
                   stdout=out, stderr=out, check=True, timeout=20)
call(session, "Stop", None)
PY
    then
        echo "headless-run: saved $shot"
    else
        echo "headless-run: screenshot failed; log follows" >&2
        cat "$log" >&2
        exit $((status ? status : 1))
    fi
fi
exit "$status"
