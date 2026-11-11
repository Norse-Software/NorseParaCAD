#!/usr/bin/env bash
# Build spikes/netgen/mesh_stl against third_party/netgen/install (run tools/netgen.sh first).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NG="$HERE/../../third_party/netgen/install"
unset LD_LIBRARY_PATH LD_PRELOAD
mkdir -p "$HERE/out"
g++ -O2 -std=c++17 -Wall -I"$NG/include" "$HERE/mesh_stl.cpp" -o "$HERE/out/mesh_stl" \
    -L"$NG/lib" -lnglib -lngcore -Wl,-rpath,"$NG/lib"
echo "built $HERE/out/mesh_stl"
