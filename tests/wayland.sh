#!/usr/bin/env bash
# Requires the desktop test packages plus weston and x11-utils. The browser
# runs on Wayland. Only the disposable, nested compositor runs on Xvfb.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME NO_AT_BRIDGE WAYLAND_DISPLAY GDK_BACKEND
export GIO_USE_VFS=local GSETTINGS_BACKEND=memory
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
cat > "$tmp/weston.ini" <<'CFG'
[core]
idle-time=0
xwayland=false
[shell]
locking=false
background-color=0xff20314a
panel-position=none
animation=none
startup-animation=none
CFG
xvfb-run -a -s '-screen 0 1280x900x24 -noreset -r' dbus-run-session -- bash -eu -c '
    socket=bomby-qa-0
    weston --backend=x11 --renderer=pixman --shell=desktop --width=1280 --height=900 \
        --config="$HOME/weston.ini" --socket="$socket" >"$HOME/weston.log" 2>&1 &
    wm=$!
    trap "kill $wm 2>/dev/null || true; wait $wm 2>/dev/null || true" EXIT
    win=""
    for i in {1..300}; do
        if ! kill -0 "$wm" 2>/dev/null; then break; fi
        if test -S "$XDG_RUNTIME_DIR/$socket"; then
            win=$(xwininfo -root -tree | awk "/1280x900/ {print \$1; exit}")
            if [[ -n "$win" ]] && xdotool windowfocus --sync "$win"; then break; fi
        fi
        sleep .1
    done
    if [[ -z "$win" ]]; then cat "$HOME/weston.log"; exit 1; fi
    export WAYLAND_DISPLAY=$socket
    python3 -B -u tests/wayland.py "$0"
' "${1:-target/release/bomby}"
