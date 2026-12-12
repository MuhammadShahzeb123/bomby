#!/usr/bin/env bash
# Build the x86-64 Fedora package from the same binary as the DEB.
set -euo pipefail
[[ $(uname -m) == x86_64 ]]
cargo build --locked --release
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
mkdir -p "$root"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
packaging/stage.sh "$root/SOURCES/payload"
rpmbuild -bb --define "_topdir $root" --define "bomby_version $version" packaging/bomby.spec
cp "$root/RPMS/x86_64/bomby-$version-1.x86_64.rpm" target/
