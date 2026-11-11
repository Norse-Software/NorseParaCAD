#!/usr/bin/env bash
# Fetch, build and install the pinned OpenCASCADE (OCCT) used by sf-kernel.
#
#   bash tools/occt.sh            # fetch + configure + build + install (idempotent)
#   bash tools/occt.sh clean      # remove build and install, keep the source
#
# Everything lands in third_party/occt/ (ignored by version control), or in the folder named by the
# environment variable OCCT_BASE:
#   src/      the pinned source checkout
#   build/    CMake build tree
#   install/  headers and shared libraries, what sf-kernel links against
#
# Pinned to one release so the Rust kernel and the Python reference measure with
# the same OpenCASCADE (the reference runs 7.9.3). The commit is checked after
# checkout, so a moved tag cannot slip in.
#
# Visualization and Draw are left out: Norse ParaCAD draws with wgpu from
# tessellated geometry. Shared libraries are used on purpose (LGPL: the user
# can replace them).
set -euo pipefail

OCCT_TAG="V7_9_3"
OCCT_COMMIT="a016080bf6738d6aeae020badee4e888ad1540a5"   # commit the tag points at, 2026-10-09
OCCT_URL="https://github.com/Open-Cascade-SAS/OCCT.git"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# OCCT_BASE moves all three folders elsewhere (the container build keeps them in its cache folder)
BASE="${OCCT_BASE:-$ROOT/third_party/occt}"
SRC="$BASE/src"
BUILD="$BASE/build"
INSTALL="$BASE/install"

# Host libraries (the Claude desktop app sets this) must not shadow the toolchain.
unset LD_LIBRARY_PATH LD_PRELOAD

if [[ "${1:-}" == "clean" ]]; then
    rm -rf "$BUILD" "$INSTALL"
    echo "removed build and install"
    exit 0
fi

mkdir -p "$BASE"

if [[ ! -d "$SRC/.git" ]]; then
    echo "== fetching OCCT $OCCT_TAG"
    git clone --depth 1 --branch "$OCCT_TAG" "$OCCT_URL" "$SRC"
fi
HAVE="$(git -C "$SRC" rev-parse HEAD)"
if [[ "$HAVE" != "$OCCT_COMMIT" ]]; then
    echo "ERROR: source is at $HAVE, expected $OCCT_COMMIT for $OCCT_TAG" >&2
    exit 1
fi
echo "== source ok: $OCCT_TAG ($HAVE)"

# -O2, not CMake's default -O3: with GCC 16.2 the -O3 build crashes inside
# Extrema_ExtCC::Perform (a boolean on the excavator Boom example); the same
# 7.9.3 source built for the Python reference does not.
echo "== configuring"
cmake -S "$SRC" -B "$BUILD" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_CXX_FLAGS_RELEASE="-O2 -DNDEBUG -ffile-prefix-map=$HOME=/home/user -ffile-prefix-map=$ROOT=/src" \
    -DCMAKE_C_FLAGS_RELEASE="-O2 -DNDEBUG -ffile-prefix-map=$HOME=/home/user -ffile-prefix-map=$ROOT=/src" \
    -DCMAKE_INSTALL_PREFIX="$INSTALL" \
    -DCMAKE_INSTALL_RPATH='$ORIGIN' \
    -DBUILD_LIBRARY_TYPE=Shared \
    -DBUILD_MODULE_FoundationClasses=ON \
    -DBUILD_MODULE_ModelingData=ON \
    -DBUILD_MODULE_ModelingAlgorithms=ON \
    -DBUILD_MODULE_ApplicationFramework=ON \
    -DBUILD_MODULE_DataExchange=ON \
    -DBUILD_MODULE_Visualization=OFF \
    -DBUILD_MODULE_Draw=OFF \
    -DBUILD_MODULE_DETools=OFF \
    -DBUILD_DOC_Overview=OFF \
    -DBUILD_TESTING=OFF \
    -DBUILD_SAMPLES_MFC=OFF \
    -DUSE_FREETYPE=OFF \
    -DUSE_TK=OFF \
    -DUSE_TBB=OFF \
    -DUSE_RAPIDJSON=OFF \
    -DUSE_DRACO=OFF \
    -DUSE_FFMPEG=OFF \
    -DUSE_VTK=OFF \
    -DUSE_OPENGL=OFF \
    -DUSE_GLES2=OFF \
    -DUSE_XLIB=OFF \
    -DUSE_FREEIMAGE=OFF \
    -DUSE_OPENVR=OFF

JOBS="${OCCT_JOBS:-$(nproc)}"
echo "== building ($JOBS jobs)"
cmake --build "$BUILD" --parallel "$JOBS"

echo "== installing"
cmake --install "$BUILD" --strip

cat > "$BASE/PINNED" <<PIN
OCCT_TAG=$OCCT_TAG
OCCT_COMMIT=$OCCT_COMMIT
PIN
echo "== done: $INSTALL"
