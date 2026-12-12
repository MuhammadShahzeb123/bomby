#!/usr/bin/env bash
set -euo pipefail
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
xvfb-run -a -s '-screen 0 1280x900x24 -noreset -r' dbus-run-session -- python3 tests/smoke.py "${1:-target/release/bomby}"
