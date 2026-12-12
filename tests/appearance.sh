#!/usr/bin/env bash
# Verify offline Liquid Glass in a desktop with no GPU or runtime SVG loader.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
python3 - <<'PY'
import os
from pathlib import Path
import sqlite3

profile = Path(os.environ["XDG_DATA_HOME"]) / "bomby/profiles/Default"
profile.mkdir(parents=True)
with sqlite3.connect(profile / "browser.sqlite") as db:
    db.execute("CREATE TABLE prefs(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
    db.executemany("INSERT INTO prefs VALUES (?,?)",
                   [("theme", "dark"), ("start_design", "glass"), ("gpu", "0")])
PY
xvfb-run -a -s '-screen 0 1280x850x24 -noreset -r' dbus-run-session -- bash -eu -c '
xfwm4 --compositor=off > "$HOME/wm" 2>&1 &
wm=$!
# Wait for the window manager to publish its desktop before activating a window.
for i in {1..300}; do
    if xdotool get_desktop >/dev/null 2>&1; then break; fi
    kill -0 "$wm"
    sleep .05
done
xdotool get_desktop >/dev/null
GDK_PIXBUF_MODULE_FILE=/dev/null "$0" --timing bomby://newtab bomby://newtab bomby://newtab 2>"$HOME/log" &
pid=$!
trap "kill $pid $wm 2>/dev/null || true" EXIT
# Xfwm may destroy a temporary startup window during xdotool enumeration.
# Only select a visible application window with the expected title.
wait_for_title() {
    for _ in {1..200}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        win=$(xdotool search --onlyvisible --all --pid "$pid" --name "^$1 — Bomby$" 2>/dev/null | head -1)
        if [[ -n "$win" ]] && timeout 2 xdotool windowactivate --sync "$win" 2>/dev/null; then
            return
        fi
        sleep .1
    done
    cat "$HOME/log"
    return 1
}
wait_for_title "New tab"
wait_for_glass() {
    for _ in {1..220}; do
        if [[ $(grep -c "^Bomby glass renderer: css" "$HOME/log") -ge $1 ]]; then
            sleep .5
            [[ $(grep -c "^Bomby glass renderer:" "$HOME/log") == "$1" ]]
            return
        fi
        sleep .1
    done
    cat "$HOME/log"
    return 1
}
wait_for_glass 1
xdotool key ctrl+2
wait_for_glass 2
xdotool mousemove --window "$win" 249 492 click 1
sleep .3
xdotool type --delay 35 "bomby://settings/import"
xdotool key Return
wait_for_title Settings
xdotool key ctrl+1
sleep .5
wait_for_title "New tab"
xdotool key ctrl+shift+w
wait "$pid"
grep "^Bomby glass renderer" "$HOME/log"
echo "Liquid Glass loaded only when selected, and its search field opened Settings."
' "${1:-target/release/bomby}"
