#!/usr/bin/env bash
# Runs INSIDE the build container (started by tools/container-build.sh); not meant to be run by hand.
#
# Mounts: /src = the repository (read-only), /cache = the cache folder (cargo registry, target
# folder, OpenCASCADE and Netgen builds, a working copy of the source, appimagetool),
# /out = dist/ of the repository.
#
# It copies the source (tracked files and new, not ignored ones) to a working copy in the cache,
# builds OpenCASCADE and Netgen once (later runs only check them), builds the release program and
# the slim AppImage with tools/appimage.sh, and delivers the file to /out.
set -euo pipefail

# the machine is shared with games and recordings: lowest priority, few jobs
low() { if ionice -c3 true 2>/dev/null; then nice -n 15 ionice -c3 "$@"; else nice -n 15 "$@"; fi; }
export OCCT_JOBS=${OCCT_JOBS:-3} NETGEN_JOBS=${NETGEN_JOBS:-2} CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}

work=/cache/work/src
echo "== container: $(. /etc/os-release; echo "$PRETTY_NAME"), glibc $(ldd --version | head -1 | awk '{print $NF}'), $(gcc --version | head -1)"
echo "== $(rustc --version), $(cmake --version | head -1)"

echo "== copying the source to the working copy"
mkdir -p /cache/work /cache/appimagetool
rm -rf "$work"; mkdir -p "$work"
git config --global --add safe.directory /src
git -C /src ls-files -z --cached --others --exclude-standard | rsync -a --from0 --files-from=- /src/ "$work/"
mkdir -p "$work/third_party"
ln -s /cache/appimagetool "$work/third_party/appimagetool"
cd "$work"

export OCCT_BASE=/cache/occt NETGEN_BASE=/cache/netgen
export CARGO_HOME=/cache/cargo CARGO_TARGET_DIR=/cache/target
export DIST_DIR=/out
export RF_APPDIR_MODE=slim RF_ENFORCE_BASELINE=1
# libz (Netgen's gzstream) is in the base system of every distribution and is not bundled; the clean
# container test confirms that it is there (see docs/BUILDING-RELEASES.md)
export RF_ALLOWED_SYSTEM_LIBS=${RF_ALLOWED_SYSTEM_LIBS:-libz\\.so}

echo "== OpenCASCADE ($OCCT_JOBS jobs)"
low bash tools/occt.sh
echo "== Netgen ($NETGEN_JOBS jobs)"
low bash tools/netgen.sh

echo "== release program and AppImage ($CARGO_BUILD_JOBS jobs)"
low bash tools/appimage.sh
echo "== done"
