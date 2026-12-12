#!/bin/bash
set -euo pipefail

case "${1:-}" in
  check)
    source /etc/os-release
    [[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]]
    [[ -d /mnt/wslg && $(dpkg --print-architecture) == amd64 && $EUID -ne 0 ]]
    ;;
  install)
    [[ $EUID -eq 0 && "${2:-}" =~ ^[0-9a-f]{64}$ ]]
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    install -m 644 ./bomby.deb "$stage/bomby.deb"
    cd "$stage"
    printf '%s  bomby.deb\n' "$2" | sha256sum --check
    chmod 755 "$stage"
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-remove ./bomby.deb
    /usr/bin/bomby --help
    ;;
  *) exit 2 ;;
esac
