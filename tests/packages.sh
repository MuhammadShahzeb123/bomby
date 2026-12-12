#!/usr/bin/env bash
# Verify all three packages without installing anything on the host.
set -euo pipefail
cd "$(dirname "$0")/.."
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
deb="target/bomby_${version}_amd64.deb"
rpm="target/bomby-$version-1.x86_64.rpm"
exe="target/Bomby-$version-Windows-WSLg-x64.exe"
(cd target && sha256sum --check SHA256SUMS)
dpkg-deb -x "$deb" "$stage/linux"
desktop-file-validate "$stage/linux/usr/share/applications/io.github.bomby.Browser.desktop"
cmp "$stage/linux/usr/bin/bomby" target/release/bomby
test -s "$stage/linux/usr/share/doc/bomby/rust-notices.txt"
cmp "$stage/linux/usr/share/doc/bomby/glass-notices.txt" assets/glass-notices.txt
rpmkeys --checksig "$rpm"
rpm -qpR "$rpm" | grep -F 'libwebkit2gtk-4.1.so'
mkdir "$stage/fedora"
rpm2cpio "$rpm" | (cd "$stage/fedora" && cpio -idmu --quiet --no-absolute-filenames)
diff -qr "$stage/linux/usr" "$stage/fedora/usr"
7z x -bd -o"$stage/windows" "$exe" >/dev/null
payload="$stage/windows/\$PLUGINSDIR"
cmp "$payload/bomby.deb" "$deb"
cmp "$payload/install.sh" packaging/wsl-install.sh
bash -n "$payload/install.sh"
echo "Verified DEB and RPM payloads, desktop entry and Windows WSLg installer payload."
tests/smoke.sh "$stage/linux/usr/bin/bomby"
