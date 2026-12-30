#!/usr/bin/env bash
# Installs the Arch package in a clean Arch container and tries it: the libraries, the self test, the window on a
# software graphics driver, a machine that still has an AppImage with its link and menu entry, and removal.
#
#   tools/arch-package-test.sh <package.pkg.tar.zst> [<old appimage>]
#
# Needs podman and the network (pacman fetches the dependencies). A picture of the window goes to OUT (default /var/tmp).
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
pkg=$(realpath "${1:?usage: $0 <package> [<old appimage>]}")
old=$(realpath "${2:-$pkg}")
out=${OUT:-/var/tmp}
podman run --rm -v "$pkg:/p/$(basename "$pkg"):ro" -v "$old:/old/old.AppImage:ro" -v "$root/tools/container:/t:ro" \
    -v "$out:/out" docker.io/library/archlinux:base-devel bash /t/test-arch.sh "$(basename "$pkg")"
