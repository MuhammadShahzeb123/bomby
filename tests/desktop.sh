#!/usr/bin/env bash
# Run the full suite, a large migration benchmark, or the real-time test
# for a Chrome profile with pending writes.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${2:-}" in
    "") script=tests/desktop.py ;;
    --large-import) script=tests/large_import.py ;;
    --pending-history) script=tests/pending_history.py ;;
    *) echo "Usage: $0 [executable [--large-import|--pending-history]]" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME NO_AT_BRIDGE
export GIO_USE_VFS=local GSETTINGS_BACKEND=memory
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run" "$tmp/Downloads"
xvfb-run -a -s '-screen 0 1280x900x24 -noreset -r' dbus-run-session -- bash -eu -c '
    xfwm4 --compositor=off > "$HOME/wm.log" 2>&1 &
    wm=$!
    trap "kill $wm 2>/dev/null || true; wait $wm 2>/dev/null || true" EXIT
    # Wait for the window manager to publish its desktop before activating a window.
    for i in {1..300}; do
        if xdotool get_desktop >/dev/null 2>&1; then break; fi
        kill -0 "$wm"
        sleep .05
    done
    xdotool get_desktop >/dev/null
    python3 -B -u "$1" "$0"
' "${1:-target/release/bomby}" "$script"
