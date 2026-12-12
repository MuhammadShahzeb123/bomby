#!/usr/bin/env bash
# Full desktop test. Never discover Chrome outside this temporary home.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME NO_AT_BRIDGE
export GIO_USE_VFS=local GSETTINGS_BACKEND=memory
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run" "$tmp/Downloads"
xvfb-run -a -s '-screen 0 1280x900x24 -noreset' dbus-run-session -- bash -eu -c '
    xfwm4 --compositor=off > "$HOME/wm.log" 2>&1 &
    wm=$!
    trap "kill $wm 2>/dev/null || true; wait $wm 2>/dev/null || true" EXIT
    sleep 0.6
    python3 -u tests/desktop.py "$0"
' "${1:-target/release/bomby}"
