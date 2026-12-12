#!/usr/bin/env bash
# First new-tab window in each new process. No content processes are preloaded.
set -euo pipefail
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
xvfb-run -a -s '-screen 0 1280x900x24 -noreset' dbus-run-session -- bash -eu -c '
for i in 1 2 3 4 5; do
    "$0" --timing 2>"$HOME/draw-$i" &
    pid=$!
    for _ in {1..300}; do
        if grep -q "first draw" "$HOME/draw-$i"; then break; fi
        sleep 0.02
    done
    grep "first draw" "$HOME/draw-$i"
    sleep 0.3
    grep "^VmRSS" "/proc/$pid/status"
    win=$(xdotool search --all --onlyvisible --pid "$pid" --name Bomby | head -1)
    xdotool windowfocus --sync "$win" key ctrl+shift+w
    wait "$pid"
done
' "${1:-target/release/bomby}"
