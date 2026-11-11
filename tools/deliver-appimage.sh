#!/usr/bin/env bash
# Delivers a finished AppImage: a copy in <project>/dist/ and, when NORSE_PARACAD_RELEASES_DIR names a
# folder, a copy there too. Both copies are named
# <Name>-<version>-<arch>.AppImage (version from tools/version.sh --file, such as 26.11.1-alpha: the
# cargo version and the release label in Cargo.toml), so a rebuild of the same version replaces the
# same file and a new version never overwrites an older file.
#
#   tools/deliver-appimage.sh <appimage-file> <Name>
#
# Environment: DIST_DIR (default <project>/dist), NORSE_PARACAD_RELEASES_DIR (a second place to copy to;
# without it only dist/ is used), ARCH (x86_64).
# A named Releases folder that is missing is a WARNING (it is never created); the exit code is
# non-zero only when the dist copy failed too. Each copy goes through a hidden .part file in the same folder, then mv.
set -u
src=${1:?usage: $0 <appimage-file> <Name>}
name=${2:?usage: $0 <appimage-file> <Name>}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
dist=${DIST_DIR:-$root/dist}
releases=${NORSE_PARACAD_RELEASES_DIR:-}
arch=${ARCH:-x86_64}
ver=$(bash "$root/tools/version.sh" --file) || { echo "ERROR: cannot read the version from $root/Cargo.toml" >&2; exit 1; }
[ -f "$src" ] || { echo "ERROR: $src is not a file" >&2; exit 1; }
final=$name-$ver-$arch.AppImage

put() { # put <folder>: copy via .part, mv into place; 0 = delivered
    local d=$1 tmp="$1/.$final.part"
    if [ -e "$d/$final" ] && [ "$d/$final" -ef "$src" ]; then echo "$d/$final"; return 0; fi
    if cp -f -- "$src" "$tmp" && chmod +x "$tmp" && mv -f -- "$tmp" "$d/$final"; then
        echo "$d/$final"; return 0
    fi
    rm -f -- "$tmp"; return 1
}

dist_ok=0
if mkdir -p "$dist" && put "$dist"; then dist_ok=1; else echo "ERROR: could not copy to $dist" >&2; fi
if [ -z "$releases" ]; then
    echo "note: NORSE_PARACAD_RELEASES_DIR is not set: the AppImage was copied to dist/ only" >&2
elif [ -d "$releases" ]; then
    put "$releases" || echo "WARNING: could not copy to $releases" >&2
else
    echo "WARNING: $releases does not exist: the AppImage was not copied there (not created)" >&2
fi
sha256sum -- "$src" | sed "s|  .*|  $final|"
[ "$dist_ok" = 1 ]
