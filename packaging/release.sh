#!/usr/bin/env bash
# Build Ubuntu and Fedora packages and wrap the Ubuntu payload for Windows WSLg.
set -euo pipefail
[[ $(dpkg --print-architecture) == amd64 ]]
cd "$(dirname "$0")/.."
packaging/deb.sh
packaging/rpm.sh
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
icons=()
for size in 16 24 32 48 64 128; do
    icon="target/bomby-$size.png"
    rsvg-convert -w "$size" -h "$size" assets/bomby.svg -o "$icon"
    icons+=("$icon")
done
icotool -c -o target/bomby.ico "${icons[@]}"
deb="bomby_${version}_amd64.deb"
rpm="bomby-$version-1.x86_64.rpm"
exe="Bomby-$version-Windows-WSLg-x64.exe"
digest=$(sha256sum "target/$deb" | cut -d' ' -f1)
makensis -V2 "-DVERSION=$version" "-DDEB_SHA=$digest" packaging/windows.nsi
cd target
sha256sum "$deb" "$rpm" "$exe" > SHA256SUMS
sha256sum -c SHA256SUMS
