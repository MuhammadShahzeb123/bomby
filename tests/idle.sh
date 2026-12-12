#!/usr/bin/env bash
# Real five-minute timeout. Never changes the host profile or the system clock.
set -euo pipefail
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
export GIO_USE_VFS=local GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
xvfb-run -a -s '-screen 0 1280x900x24 -noreset -r' dbus-run-session -- python3 -u tests/idle.py "${1:-target/release/bomby}"
