#!/usr/bin/env bash
# Run only against a fresh, disposable D-Bus session and a throwaway keyring.
set -euo pipefail
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export HOME=$tmp XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$tmp/cache
mkdir -m 700 "$tmp/run"
unset GNOME_KEYRING_CONTROL
export BOMBY_TEST_KEYRING=temporary
dbus-run-session -- bash -eu -c '
    echo -n temporary | gnome-keyring-daemon --unlock --components=secrets
    cargo test --locked vault::isolated_keyring_roundtrip -- --ignored --exact
'
