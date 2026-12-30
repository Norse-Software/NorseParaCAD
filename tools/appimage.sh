#!/usr/bin/env bash
# Builds Norse ParaCAD as one AppImage file: the release program, the AppDir (tools/appdir.sh), the check
# of the AppDir (tools/appdir-check.sh) and appimagetool. The result is put in target/appdir/ and,
# copied to dist/ and, when NORSE_PARACAD_RELEASES_DIR is set, to that folder too
# (tools/deliver-appimage.sh; tools/test-deliver.sh tests that without a build).
#
#   tools/appimage.sh
#
# By default the AppDir is the slim one (no graphics driver, no system library; see tools/appdir.sh).
# RF_APPDIR_MODE=host makes the large development one instead. A release is built in the Ubuntu
# 22.04 container by tools/container-build.sh, which calls this script; it sets CARGO_TARGET_DIR,
# OCCT_BASE, NETGEN_BASE and DIST_DIR so that nothing is written into the source folder.
#
# The optional mesher libraries (Netgen, LGPL-2.1, and our shim) are built by tools/netgen.sh when
# they are missing; tools/appdir.sh does that and copies them in as separate files.
#
# The examples of the start screen travel with it (tools/appdir.sh calls tools/pack-examples.sh, and
# tools/appdir-check.sh checks that they are there).
#
# appimagetool is a download (third_party/appimagetool/, 14.4 MB, from
# github.com/AppImage/appimagetool, the "continuous" release). When the folder is missing,
# tools/fetch-appimagetool.sh downloads it and checks it against tools/appimagetool.sha256.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
tdir=${CARGO_TARGET_DIR:-target}
if [ -n "${OCCT_BASE:-}" ] && [ -z "${SF_OCCT_DIR:-}" ]; then export SF_OCCT_DIR=$OCCT_BASE/install; fi
tool=third_party/appimagetool/appimagetool-x86_64.AppImage
[ -x "$tool" ] || bash tools/fetch-appimagetool.sh
[ -x "$tool" ] || { echo "appimagetool is missing: $tool (see the comment at the top of this file)" >&2; exit 1; }
# the version with its label, such as 26.11.1-alpha (tools/version.sh reads both from Cargo.toml)
ver=$(bash tools/version.sh --file)
name=NorseParaCAD-$ver-x86_64.AppImage
# The program must not carry the folders it was built in, nor the home folder (and so the login
# name) of whoever built it: panic messages and C++ assertions hold source paths. They are mapped to
# neutral prefixes (more specific mappings last: the last matching one wins). `--config` adds to the
# rpath flags of .cargo/config.toml; the RUSTFLAGS variable would replace them.
home=${HOME:-/nonexistent}
cargo_home=${CARGO_HOME:-$home/.cargo}
maps="'--remap-path-prefix=$home=/home/user', '--remap-path-prefix=$cargo_home=/cargo'"
for d in "$cargo_home"/registry/src/*/; do
    [ -d "$d" ] && maps="$maps, '--remap-path-prefix=${d%/}=/cargo/registry'"
done
rustup_home=${RUSTUP_HOME:-$home/.rustup}
[ -d "$rustup_home" ] && maps="$maps, '--remap-path-prefix=$rustup_home=/rustup'"
maps="$maps, '--remap-path-prefix=$PWD=/src'"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$home=/home/user -ffile-prefix-map=$PWD=/src"
export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$home=/home/user -ffile-prefix-map=$PWD=/src"
cargo build --release -p sf-gui --config "target.x86_64-unknown-linux-gnu.rustflags=[$maps]"
bash tools/appdir.sh
bash tools/appdir-check.sh
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$tdir/appdir/NorseParaCAD.AppDir" "$tdir/appdir/$name"
# it must run on its own: from another folder, with a bare environment
abs=$(realpath "$tdir/appdir/$name")
# (APPIMAGE_EXTRACT_AND_RUN: a machine without FUSE, such as the container, can still start it)
(cd / && env -i HOME="$HOME" PATH=/usr/bin:/bin XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" APPIMAGE_EXTRACT_AND_RUN=1 \
    WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" timeout 120 "$abs" --selftest | tail -1)
# dist/ (git-ignored) and the folder in NORSE_PARACAD_RELEASES_DIR, through the same helper
bash tools/deliver-appimage.sh "$tdir/appdir/$name" NorseParaCAD
# the updater must trust a release key, or a published copy could install no update
bash tools/release-check.sh || echo "WARNING: do not publish this build (tools/release-check.sh failed)" >&2
