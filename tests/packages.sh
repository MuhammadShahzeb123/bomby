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
dpkg-deb -e "$deb" "$stage/control"
cmp packaging/apparmor.bomby "$stage/linux/etc/apparmor.d/bomby"
cmp packaging/deb-postinst "$stage/control/postinst"
test -x "$stage/control/postinst"
grep -Fx '/etc/apparmor.d/bomby' "$stage/control/conffiles"
sh -n "$stage/control/postinst"
if command -v apparmor_parser >/dev/null && test -f /etc/apparmor.d/abi/4.0; then
    # Compile without loading any policies or updating the host cache.
    apparmor_parser -Q -T "$stage/linux/etc/apparmor.d/bomby"
fi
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
if cmp -s /usr/bin/bomby "$stage/linux/usr/bin/bomby"; then
    # Ubuntu attaches the package's AppArmor profile to the installed path.
    tests/smoke.sh /usr/bin/bomby
else
    tests/smoke.sh "$stage/linux/usr/bin/bomby"
fi
