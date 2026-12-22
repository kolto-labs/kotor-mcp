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
    cd "$2"
    engine_pid=''
    capture_pid=''
    trap 'if [[ -n $engine_pid ]]; then kill "$engine_pid" 2>/dev/null || true; fi; if [[ -n $capture_pid ]]; then kill -INT "$capture_pid" 2>/dev/null || true; fi' EXIT
    ffmpeg -nostdin -loglevel error -progress capture-progress.log -stats_period 0.2 \
        -f x11grab -probesize 32 -analyzeduration 0 -draw_mouse 1 -framerate 12 \
        -video_size 800x600 -i "$DISPLAY" -c:v libx264 -threads 2 -preset ultrafast \
        -pix_fmt yuv420p capture.mkv >capture.log 2>&1 &
    capture_pid=$!
    for ((attempt = 0; attempt < 50; attempt++)); do
        grep -q '^progress=continue$' capture-progress.log 2>/dev/null && break
        kill -0 "$capture_pid" 2>/dev/null || break
        sleep 0.1
    done
    if ! grep -q '^progress=continue$' capture-progress.log 2>/dev/null; then
        printf 'Capture failed to start. See %s/capture.log\n' "$PWD" >&2
        return 1
    fi
    ./engine --game "$root" --start-module study --dev false \
        --width 800 --height 600 --pbr false --ssao false --ssr false --fxaa false \
        --logsev 0 --logch -1 >process.log 2>&1 &
    engine_pid=$!
    local window
    window=$(timeout 25 xdotool search --sync --onlyvisible --name '^reone$')
    window=${window%%$'\n'*}
    xdotool windowfocus --sync "$window"
    sleep 1
    xdotool mousemove --window "$window" 400 358 click 1
    await_event "Loading module 'study'"
    sleep 3
    for pulse in {1..22}; do
        xdotool keydown w
        sleep 0.9
        xdotool keyup w
        sleep 0.1
        if grep -Fq "[global] Study threshold crossed for the first time." engine.log; then
            xdotool keydown w
            sleep 2
            xdotool keyup w
            break
        fi
    done
    xdotool windowfocus --sync "$window"
    for pulse in {1..22}; do
        xdotool keydown s
        sleep 0.9
        xdotool keyup s
        sleep 0.1
        if grep -Fq "[global] Study threshold crossed again." engine.log; then
            break
        fi
    done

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
    engine_pid=''
    kill -INT "$capture_pid"
    # FFmpeg returns 255 when it closes the output after SIGINT.
    wait "$capture_pid" || [[ $? == 255 ]]
    capture_pid=''
    ffmpeg -nostdin -loglevel error -i capture.mkv -map 0:v:0 -c copy \
        -movflags +faststart gameplay.mp4
    ffmpeg -nostdin -loglevel error -xerror -i gameplay.mp4 -f null -
    rm -- capture.mkv
    trap - EXIT
    if ! grep -F "[global] Study threshold crossed for the first time." engine.log >/dev/null ||
       ! grep -F "[global] Study threshold crossed again." engine.log >/dev/null; then
        printf 'Runtime did not report both threshold crossings after exit. See %s/engine.log\n' "$PWD" >&2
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

if [[ $# != 3 && $# != 5 ]]; then
    echo "Usage: $0 KQ_BINARY REONE_BINARY NEW_OUTPUT_DIRECTORY [K1_LAYOUT_JSON K2_LAYOUT_JSON]" >&2
    exit 2
fi
kq=$(realpath -e -- "$1")
engine=$(realpath -e -- "$2")
shaderpack=$(dirname -- "$engine")/shaderpack.erf
[[ -x "$kq" && -x "$engine" && -f "$shaderpack" ]]
script=$(realpath -e -- "${BASH_SOURCE[0]}")
input_files=("$kq" "$engine" "$shaderpack")
if [[ $# == 5 ]]; then
    k1_layout=$(realpath -e -- "$4")
    k2_layout=$(realpath -e -- "$5")
    input_files+=("$k1_layout" "$k2_layout")
fi
mkdir -- "$3"
output=$(realpath -e -- "$3")
sha256sum "${input_files[@]}" >"$output/inputs.sha256"

# Keep GUI and audio setup isolated from the user's desktop and use software EGL.
export LIBGL_ALWAYS_SOFTWARE=1 SDL_VIDEODRIVER=x11 SDL_VIDEO_DRIVER=x11 SDL_VIDEO_FORCE_EGL=1
export SDL_AUDIODRIVER=dummy ALSOFT_DRIVERS=null NO_AT_BRIDGE=1
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER

for game in k1 k2; do
    dir="$output/$game"
    mkdir -p "$dir/runtime" "$dir/config" "$dir/data"
    cp -- "$engine" "$dir/runtime/engine"
    cp -- "$shaderpack" "$dir/runtime/shaderpack.erf"
    layout=()
    if [[ $# == 5 ]]; then
        if [[ $game == k1 ]]; then
            layout=(--layout "$k1_layout")
        else
            layout=(--layout "$k2_layout")
        fi
    fi
    "$kq" init-game --game "$game" --menu "${layout[@]}" --output "$dir/root" >"$dir/generate.json"
    "$kq" init-game --game "$game" --menu "${layout[@]}" --output "$dir/repeat" >"$dir/repeat.json"
    manifest "$dir/root" >"$dir/before.sha256"
    manifest "$dir/repeat" >"$dir/repeat.sha256"
    diff -u "$dir/before.sha256" "$dir/repeat.sha256"
    XDG_CONFIG_HOME="$dir/config" XDG_DATA_HOME="$dir/data" \
        timeout --kill-after=5s 100s xvfb-run -a -e "$dir/xvfb.log" -s '-screen 0 800x600x24' \
        bash "$script" --play "$dir/root" "$dir/runtime"
    manifest "$dir/root" >"$dir/after.sha256"
    diff -u "$dir/before.sha256" "$dir/after.sha256"
    printf '%s replay passed and root hashes match\n' "$game"
done
