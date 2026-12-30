#!/usr/bin/env bash
# Makes the Arch package from a finished, tested AppImage (nothing is built again).
#
#   tools/arch-package.sh [<pkgrel>] [<appimage>]     # default: 1, and the AppImage of this version in dist/
#
# The package goes to dist/. The work is done in NORSE_PARACAD_ARCH_BUILD (default /var/tmp/norse-paracad-arch), so
# that no folder of the person's own is written into the package. Raise pkgrel for a new package of the same version.
# Run tools/arch-package-test.sh afterwards.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
rel=${1:-1}
ver=$(bash "$root/tools/version.sh" --file)
app=$(realpath "${2:-$root/dist/NorseParaCAD-$ver-x86_64.AppImage}")
[ -f "$app" ] || { echo "ERROR: $app is not a file" >&2; exit 1; }
[[ "$rel" =~ ^[1-9][0-9]*$ ]] || { echo "ERROR: pkgrel must be a whole number" >&2; exit 1; }
work=${NORSE_PARACAD_ARCH_BUILD:-/var/tmp/norse-paracad-arch}
rm -rf -- "$work"; mkdir -p "$work"
cp -- "$app" "$work/"
sum=$(sha256sum -- "$app" | cut -d' ' -f1)
# (a dash is not allowed in a pkgver; 26.11.1alpha sorts before 26.11.1)
sed -e "s|@PKGVER@|${ver//-/}|" -e "s|@PKGREL@|$rel|" -e "s|@SHA256@|$sum|" -e "s|@APPIMAGE@|${app##*/}|g" \
    "$root/packaging/arch/PKGBUILD" > "$work/PKGBUILD"
cd "$work"
env -u LD_LIBRARY_PATH -u BUILDDIR PACKAGER="Norse Software" PKGDEST="$work" SRCDEST="$work" PKGEXT=.pkg.tar.zst \
    makepkg --force --nodeps --noconfirm
pkg=$(ls -- *.pkg.tar.zst)
mkdir -p "$root/dist"
cp -- "$pkg" "$root/dist/.$pkg.part"; mv -f -- "$root/dist/.$pkg.part" "$root/dist/$pkg"
rm -rf -- "$work"
echo "$root/dist/$pkg"; sha256sum -- "$root/dist/$pkg"
