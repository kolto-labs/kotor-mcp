#!/usr/bin/env bash
set -euo pipefail
umask 077

await_event() {
    local event=$1
    for ((attempt = 0; attempt < 200; attempt++)); do
        if grep -F "[global] $event" engine.log >/dev/null 2>&1; then
            return
        fi
        kill -0 "$engine_pid" 2>/dev/null || break
        sleep 0.1
    done
    printf 'Runtime did not report %s. See %s/engine.log\n' "$event" "$PWD" >&2
    return 1
}

play() {
    local root=$1
    local window engine_pid
    cd "$2"
    ./engine --game "$root" --commands-file entry.commands \
        --width 800 --height 600 --pbr false --ssao false --ssr false --fxaa false \
        --logsev 0 --logch -1 >process.log 2>&1 &
    engine_pid=$!
    trap "kill $engine_pid 2>/dev/null || true" EXIT
    window=$(timeout 25 xdotool search --sync --onlyvisible --name '^reone$')
    window=${window%%$'\n'*}
    await_event "Loading module 'study'"
    xdotool windowfocus --sync "$window"
    sleep 3
    xdotool keydown w
    await_event "Study threshold crossed for the first time."
    # Continue past the trigger before reversing direction.
    sleep 1
    xdotool keyup w
    xdotool keydown s
    # Reone can buffer the last script messages until shutdown.
    sleep 5
    xdotool keyup s

    # Deliver the same window-close request a window manager would send.
    # xdotool windowclose destroys the window without requesting a clean exit.
    python3 - "$window" <<'PY'
import ctypes as c
import sys


class ClientMessage(c.Structure):
    _fields_ = [
        ("type", c.c_int), ("serial", c.c_ulong), ("send_event", c.c_int),
        ("display", c.c_void_p), ("window", c.c_ulong), ("message_type", c.c_ulong),
        ("format", c.c_int), ("data", c.c_long * 5),
    ]


class XEvent(c.Union):
    _fields_ = [("message", ClientMessage), ("pad", c.c_long * 24)]


x11 = c.CDLL("libX11.so.6")
x11.XOpenDisplay.argtypes = [c.c_char_p]
x11.XOpenDisplay.restype = c.c_void_p
x11.XInternAtom.argtypes = [c.c_void_p, c.c_char_p, c.c_int]
x11.XInternAtom.restype = c.c_ulong
x11.XSendEvent.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_long, c.POINTER(XEvent)]
x11.XCloseDisplay.argtypes = [c.c_void_p]
display = x11.XOpenDisplay(None)
if not display:
    sys.exit("Could not open the replay display")
event = XEvent()
message = event.message
message.type = 33  # X11 ClientMessage
message.display = display
message.window = int(sys.argv[1])
message.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
message.format = 32
message.data[0] = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
sent = x11.XSendEvent(display, message.window, 0, 0, c.byref(event))
x11.XCloseDisplay(display)
if not sent:
    sys.exit("Could not send WM_DELETE_WINDOW to reone")
PY
    wait "$engine_pid"
    trap - EXIT
    if ! grep -F "[global] Study threshold crossed again." engine.log >/dev/null; then
        printf 'Runtime did not report the repeat crossing after exit. See %s/engine.log\n' "$PWD" >&2
        return 1
    fi
}

manifest() (
    cd "$1"
    find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
)

# Only the xvfb-run child enters the player.
if [[ ${1:-} == --play ]]; then
    play "$2" "$3"
    exit
fi

if [[ $# != 3 ]]; then
    echo "Usage: $0 KQ_BINARY REONE_BINARY NEW_OUTPUT_DIRECTORY" >&2
    exit 2
fi
kq=$(realpath -e -- "$1")
engine=$(realpath -e -- "$2")
shaderpack=$(dirname -- "$engine")/shaderpack.erf
[[ -x "$kq" && -x "$engine" && -f "$shaderpack" ]]
script=$(realpath -e -- "${BASH_SOURCE[0]}")
mkdir -- "$3"
output=$(realpath -e -- "$3")
sha256sum "$kq" "$engine" "$shaderpack" >"$output/inputs.sha256"

# Keep GUI and audio setup isolated from the user's desktop and use software EGL.
export LIBGL_ALWAYS_SOFTWARE=1 SDL_VIDEODRIVER=x11 SDL_VIDEO_FORCE_EGL=1
export SDL_AUDIODRIVER=dummy ALSOFT_DRIVERS=null NO_AT_BRIDGE=1
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER

for game in k1 k2; do
    dir="$output/$game"
    mkdir -p "$dir/runtime" "$dir/config" "$dir/data"
    cp -- "$engine" "$dir/runtime/engine"
    cp -- "$shaderpack" "$dir/runtime/shaderpack.erf"
    printf 'warp study\n' >"$dir/runtime/entry.commands"
    "$kq" init-game --game "$game" --menu --output "$dir/root" >"$dir/generate.json"
    "$kq" init-game --game "$game" --menu --output "$dir/repeat" >"$dir/repeat.json"
    manifest "$dir/root" >"$dir/before.sha256"
    manifest "$dir/repeat" >"$dir/repeat.sha256"
    diff -u "$dir/before.sha256" "$dir/repeat.sha256"
    XDG_CONFIG_HOME="$dir/config" XDG_DATA_HOME="$dir/data" \
        timeout --kill-after=5s 70s xvfb-run -a -e "$dir/xvfb.log" -s '-screen 0 800x600x24' \
        bash "$script" --play "$dir/root" "$dir/runtime"
    manifest "$dir/root" >"$dir/after.sha256"
    diff -u "$dir/before.sha256" "$dir/after.sha256"
    printf '%s replay passed and root hashes match\n' "$game"
done
