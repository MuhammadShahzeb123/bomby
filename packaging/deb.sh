#!/usr/bin/env bash
# Build from the repository root.
set -euo pipefail
cargo build --locked --release
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
install -Dm755 target/release/bomby "$stage/usr/bin/bomby"
install -Dm644 assets/bomby.svg "$stage/usr/share/icons/hicolor/scalable/apps/io.github.bomby.Browser.svg"
install -Dm644 packaging/io.github.bomby.Browser.desktop "$stage/usr/share/applications/io.github.bomby.Browser.desktop"
mkdir -p "$stage/DEBIAN"
arch=$(dpkg --print-architecture)
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
cat > "$stage/DEBIAN/control" <<CONTROL
Package: bomby
Version: $version
Section: web
Priority: optional
Architecture: $arch
Maintainer: Bomby contributors <108876799+MuhammadShahzeb123@users.noreply.github.com>
Homepage: https://github.com/MuhammadShahzeb123/bomby
Depends: libc6 (>= 2.39), libgtk-3-0t64, libwebkit2gtk-4.1-0 (>= 2.40), libsecret-tools, xdg-utils, librsvg2-common, fonts-ubuntu, adwaita-icon-theme
Recommends: gnome-keyring
Description: Experimental Rust browser for Linux using WebKitGTK
 Includes local profiles, private windows and imports from Chrome exports.
CONTROL
dpkg-deb --root-owner-group --build "$stage" "target/bomby_${version}_${arch}.deb"
