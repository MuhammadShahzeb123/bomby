#!/usr/bin/env bash
# Common payload for Debian and RPM packages.
set -euo pipefail
stage=${1:?package root required}
app=io.github.bomby.Browser
install -Dm755 target/release/bomby "$stage/usr/bin/bomby"
install -Dm644 "packaging/$app.desktop" "$stage/usr/share/applications/$app.desktop"
icons="$stage/usr/share/icons/hicolor"
install -Dm644 assets/bomby.svg "$icons/scalable/apps/$app.svg"
mkdir -p "$icons/128x128/apps"
rsvg-convert -w 128 -h 128 assets/bomby.svg -o "$icons/128x128/apps/$app.png"
docs="$stage/usr/share/doc/bomby"
install -dm755 "$docs"
install -m644 README.md assets/{glass-notices.txt,moonrise.md} "$docs/"
python3 packaging/notices.py > "$docs/rust-notices.txt"
