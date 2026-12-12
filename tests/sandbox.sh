#!/usr/bin/env bash
# On a restricted Ubuntu desktop, a loose executable should keep its native
# tabs working when WebKit can't start. Do not change any system policy.
set -euo pipefail
if [[ $EUID = 0 || ! -r /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]] ||
   [[ $(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns) != 1 ]] ||
   [[ $(cat /proc/self/attr/current) != unconfined ]]; then
    echo "This check needs an ordinary Ubuntu user without a user namespace grant."
    exit 77
fi
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
install -m 755 "${1:-target/release/bomby}" "$tmp/bomby"
python3 - <<'PY'
import os
from pathlib import Path
import sqlite3
profile = Path(os.environ["XDG_DATA_HOME"]) / "bomby/profiles/Default"
profile.mkdir(parents=True)
with sqlite3.connect(profile / "browser.sqlite") as db:
    db.execute("CREATE TABLE prefs(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
    db.executemany("INSERT INTO prefs VALUES (?,?)", [("preload", "1"), ("start_design", "glass")])
PY
xvfb-run -a -s '-screen 0 1280x900x24 -noreset -r' dbus-run-session -- bash -eu -c '
"$HOME/bomby" --timing http://127.0.0.1:1/ bomby://newtab bomby://settings/sites 2>"$HOME/log" &
pid=$!
trap "kill $pid 2>/dev/null || true" EXIT
focus() {
    for i in {1..300}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        win=$(xdotool search --all --onlyvisible --pid "$pid" --name "^$1 — Bomby$" 2>/dev/null | head -1)
        if [[ -n "$win" ]] && xdotool windowfocus --sync "$win"; then return; fi
        sleep .07
    done
    cat "$HOME/log"
    return 1
}
focus "Sandbox unavailable"
xdotool key ctrl+2
focus "New tab"
xdotool key ctrl+3
focus "Settings"
xdotool key ctrl+1
focus "Sandbox unavailable"
xdotool key ctrl+shift+w
wait "$pid"
trap - EXIT
grep -F "install the Bomby DEB" "$HOME/log"
echo "PASS restricted Ubuntu launch, new tab and site settings"
'
