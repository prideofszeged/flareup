#!/usr/bin/env bash
# Use a new display, bus and profile. Never send keys to the desktop session.
set -euo pipefail
app=$(realpath -e "${1:-/usr/bin/flareup}")
profile=$(mktemp -d)
cleanup() {
    # A portal can release its FUSE mount between the check and removal.
    # Wait for late profile writes too. Never cross into a mounted filesystem.
    for i in {1..40}; do
        if ! mountpoint -q "$profile/run/doc" &&
            rm -rf --one-file-system -- "$profile" 2>/dev/null; then
            return 0
        fi
        sleep 0.05
    done
    rm -rf --one-file-system -- "$profile"
}
trap cleanup EXIT
export HOME="$profile" XDG_RUNTIME_DIR="$profile/run" XDG_DATA_HOME="$profile/data"
export XDG_CONFIG_HOME="$profile/config" XDG_CACHE_HOME="$profile/cache"
mkdir -m 700 "$XDG_RUNTIME_DIR" "$HOME/Downloads"
# Check the installed SEA host before exercising the desktop. Standalone
# launcher previews supplied as an argument may not have a matching host.
if [[ $# == 0 ]]; then
    fixture="$profile/extension"
    mkdir -p "$fixture/node_modules/example"
    echo '{"commands":[{"name":"check","mode":"view"}]}' > "$fixture/package.json"
    echo '{"exports":{"./lite":"./lite.js"}}' > "$fixture/node_modules/example/package.json"
    echo 'module.exports = true' > "$fixture/node_modules/example/lite.js"
    echo 'require("example/lite")' > "$fixture/check.js"
    timeout 10 /usr/bin/flareup-host --inspect-extension "$fixture" > "$profile/report.json"
    python3 - "$profile/report.json" <<'PY'
import json, sys
with open(sys.argv[1]) as report:
    command, = json.load(report)
if command["dependencies"] != ["example/lite"] or command["warnings"]:
    raise SystemExit(f"Failed bundled dependency check: {command}")
print("PASS packaged extension resolver")
PY
fi
# The existing user profile must be shared across the package rename.
mkdir -p "$XDG_DATA_HOME/dev.byteatatime.flare"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER
export GDK_BACKEND=x11 XDG_SESSION_TYPE=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1
export LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1
timeout 60 xvfb-run -a dbus-run-session -- bash -seu -- "$app" <<'TEST'
app=$1
if command -v openbox >/dev/null; then
    openbox --sm-disable &
elif command -v xfwm4 >/dev/null; then
    xfwm4 --compositor=off &
else
    echo "Install openbox or xfwm4 to run the X11 activation check." >&2
    exit 1
fi
wm=$!
finish() {
    if (( $? != 0 )); then
        xdotool getactivewindow getwindowname || true
        xdotool getwindowfocus getwindowname || true
        if [[ -n ${main_id:-} ]]; then
            xwininfo -id "$main_id" | grep 'Map State' || true
            xprop -id "$main_id" _NET_WM_STATE _NET_WM_USER_TIME || true
        fi
        grep -E 'Launcher activation|Launcher focus changed|[Ff]ailed to (focus|present)|[Pp]anic' "$HOME/launcher.log" | tail -30 || true
    fi
    if [[ -n ${launcher:-} ]]; then
        kill "$launcher" 2>/dev/null || true
        wait "$launcher" 2>/dev/null || true
    fi
    kill "${other:-}" "$wm" 2>/dev/null || true
}
trap finish EXIT

wait_for() {
    local label=$1
    shift
    for i in {1..160}; do
        if "$@" 2>/dev/null; then return; fi
        sleep 0.05
    done
    echo "Timed out waiting for $label" >&2
    exit 1
}
wm_ready() { xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'; }
active() { [[ $(xdotool getactivewindow getwindowpid) == "$launcher" ]]; }
hidden() { xwininfo -id "$main_id" | grep -q 'Map State: IsUnMapped'; }
switch_away() { xdotool search --name '^Focus fixture$' windowactivate --sync; }
shortcut() { xdotool key ctrl+alt+space; }

# Check the text selected by the webview. Window activation alone is insufficient.
query() {
    active || return 1
    xdotool type --delay 8 "$1"
    xdotool key ctrl+a ctrl+c
    # WebKit publishes the selection asynchronously. Poll only the read.
    # Each warm open gets exactly one sequence of keystrokes.
    local received i
    for i in {1..20}; do
        received=$(timeout 1 xclip -selection clipboard -o 2>/dev/null || true)
        [[ $received == "$1" ]] && break
        sleep 0.04
    done
    if [[ $received != "$1" ]]; then
        printf 'Expected %q, copied %q on isolated display\n' "$1" "$received" >&2
    elif (( i > 1 )); then
        echo "Copy became available on read $i"
    fi
    xdotool key ctrl+a BackSpace
    [[ "$received" == "$1" ]]
}
check() {
    wait_for "launcher focus ($1)" active
    query "$1" || { echo "Search did not receive $1 on first try" >&2; exit 1; }
    echo "PASS $1"
}

wait_for 'window manager' wm_ready
xmessage -title 'Focus fixture' 'Other application' &
other=$!
wait_for 'other window' switch_away
RUST_LOG=flareup_lib=debug "$app" >"$HOME/launcher.log" 2>&1 &
launcher=$!
wait_for 'first activation' active
main_id=$(xdotool getactivewindow)
wait_for 'webview startup' query cold
test "$XDG_DATA_HOME/dev.byteatatime.flareup/flareup.db" -ef "$XDG_DATA_HOME/dev.byteatatime.flare/flareup.db"
echo 'PASS startup'

# Pinning is the fresh profile default. FlareUp is still visible after switching.
switch_away
sleep 0.25
shortcut
check visible
# Keep the grab active while the launcher handles the press. GTK can report
# focus loss during this interval even when the WM has not switched windows.
xdotool keydown ctrl+alt+space
sleep 0.08
xdotool keyup ctrl+alt+space
wait_for 'shortcut dismissal' hidden
shortcut
check hidden
switch_away
"$app"
check relaunch
"$app"
check alreadyactive

# Enable close on blur, then reopen inside the previous 150 ms debounce.
python3 - <<'PY'
import os, sqlite3
from pathlib import Path
path = Path(os.environ["XDG_DATA_HOME"]) / "dev.byteatatime.flareup/flareup.db"
with sqlite3.connect(path) as db:
    db.execute("INSERT OR REPLACE INTO app_settings VALUES ('app_settings', ?, 0)",
               ('{"closeOnBlur":true}',))
PY
switch_away
sleep 0.03
shortcut
check rapid
sleep 0.25
check afterdebounce
switch_away
wait_for 'close on blur' hidden
shortcut
check afterblur
TEST
