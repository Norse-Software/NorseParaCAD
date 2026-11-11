#!/usr/bin/env bash
# Fetch, build and install the pinned Netgen mesher library (nglib) only, and Norse ParaCAD's C shim
# for it (librf_netgen.so, which crates/sf-netgen loads at run time).
#
#   bash tools/netgen.sh          # fetch + configure + build + install + shim (idempotent)
#   bash tools/netgen.sh clean    # remove build and install, keep the source
#
# Everything lands in third_party/netgen/ (ignored by version control), or in the folder named by the
# environment variable NETGEN_BASE:
#   src/      the pinned source checkout
#   build/    CMake build tree
#   install/  nglib.h and libnglib.so (+ libngcore.so), shared on purpose
#             (LGPL-2.1: the user can replace them; same rule as OCCT), and lib/librf_netgen.so
#
# Only the tetrahedral mesher library is built: no GUI, no Python, no OpenCASCADE
# interface, no MPI, no OpenGL, no Tcl/Tk. Not needed to build Norse ParaCAD: without these files the
# program starts and says "mesher not available"; see spikes/netgen/RESULT.md and docs/ANALYSIS.md
# ("Netgen runtime"). Uses at most 2 build jobs (the machine is shared).
set -euo pipefail

NETGEN_TAG="v6.2.2608"
NETGEN_COMMIT="96e5682f6ea43ba77ba3bb2ae4bb4bd1791f506e"   # commit the tag points at
NETGEN_URL="https://github.com/NGSolve/netgen.git"
JOBS="${NETGEN_JOBS:-2}"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# NETGEN_BASE moves all three folders elsewhere (the container build keeps them in its cache folder)
BASE="${NETGEN_BASE:-$ROOT/third_party/netgen}"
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
    echo "== fetching Netgen $NETGEN_TAG"
    git clone --depth 1 --branch "$NETGEN_TAG" "$NETGEN_URL" "$SRC"
fi
HAVE="$(git -C "$SRC" rev-parse HEAD)"
if [[ "$HAVE" != "$NETGEN_COMMIT" ]]; then
    echo "ERROR: source is at $HAVE, expected $NETGEN_COMMIT for $NETGEN_TAG" >&2
    exit 1
fi
echo "== source ok: $NETGEN_TAG ($HAVE)"
# (BUILD_STUB_VISUALIZATION does not exist in this release; the visualization stubs are only
# used when USE_GUI is on.)
# The pybind11 submodule is deliberately NOT fetched: nglib does not use it.

echo "== configuring"
cmake -S "$SRC" -B "$BUILD" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_CXX_FLAGS="-ffile-prefix-map=$HOME=/home/user -ffile-prefix-map=$ROOT=/src" \
    -DCMAKE_C_FLAGS="-ffile-prefix-map=$HOME=/home/user -ffile-prefix-map=$ROOT=/src" \
    -DCMAKE_INSTALL_PREFIX="$INSTALL" \
    -DCMAKE_INSTALL_RPATH='$ORIGIN' \
    -DUSE_SUPERBUILD=OFF \
    -DUSE_GUI=OFF \
    -DUSE_PYTHON=OFF \
    -DBUILD_STUB_FILES=OFF \
    -DUSE_OCC=OFF \
    -DUSE_MPI=OFF \
    -DUSE_JPEG=OFF \
    -DUSE_MPEG=OFF \
    -DUSE_CGNS=OFF \
    -DUSE_NATIVE_ARCH=OFF \
    -DENABLE_UNIT_TESTS=OFF

echo "== building nglib ($JOBS jobs)"
cmake --build "$BUILD" --target nglib --parallel "$JOBS"

echo "== installing"
cmake --install "$BUILD" --component netgen_devel --strip
cmake --install "$BUILD" --component netgen --strip || true

cat > "$BASE/PINNED" <<PIN
NETGEN_TAG=$NETGEN_TAG
NETGEN_COMMIT=$NETGEN_COMMIT
PIN

# Norse ParaCAD's own C shim (MIT, crates/sf-netgen/cpp/shim.cpp): a plain C interface that the Rust
# crate sf-netgen loads at run time. It links dynamically to libnglib.so and libngcore.so and finds
# them next to itself ($ORIGIN), so all three stay separate, replaceable files. Rebuilt only when
# the source, this script or the Netgen library is newer than it.
SHIM_SRC="$ROOT/crates/sf-netgen/cpp/shim.cpp"
SHIM="$INSTALL/lib/librf_netgen.so"
if [[ ! -f "$SHIM" || "$SHIM_SRC" -nt "$SHIM" || "${BASH_SOURCE[0]}" -nt "$SHIM" \
      || "$INSTALL/lib/libnglib.so" -nt "$SHIM" ]]; then
    echo "== building the shim librf_netgen.so"
    I="$INSTALL/include"
    "${CXX:-g++}" -std=c++17 -O2 -s -fPIC -shared -Wall -Wextra \
        -isystem "$I" -isystem "$I/include" -isystem "$I/meshing" -isystem "$I/general" \
        -isystem "$I/gprim" -isystem "$I/linalg" \
        "$SHIM_SRC" -o "$SHIM.part" \
        -L"$INSTALL/lib" -lnglib -lngcore -Wl,-rpath,'$ORIGIN' -Wl,--no-undefined
    mv "$SHIM.part" "$SHIM"
else
    echo "== shim up to date: $SHIM"
fi
echo "== done: $INSTALL"
