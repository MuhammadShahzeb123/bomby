#!/usr/bin/env bash
# Verify both distributions without installing anything on the host.
set -euo pipefail
cd "$(dirname "$0")/.."
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
deb="target/bomby_${version}_amd64.deb"
exe="target/Bomby-$version-Windows-WSLg-x64.exe"
(cd target && sha256sum --check SHA256SUMS)
dpkg-deb -x "$deb" "$stage/linux"
desktop-file-validate "$stage/linux/usr/share/applications/io.github.bomby.Browser.desktop"
cmp "$stage/linux/usr/bin/bomby" target/release/bomby
7z x -bd -o"$stage/windows" "$exe" >/dev/null
payload="$stage/windows/\$PLUGINSDIR"
cmp "$payload/bomby.deb" "$deb"
cmp "$payload/install.sh" packaging/wsl-install.sh
bash -n "$payload/install.sh"
echo "Verified the Linux binary, desktop entry and Windows WSLg installer payload."
tests/smoke.sh "$stage/linux/usr/bin/bomby"
