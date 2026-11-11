#!/usr/bin/env bash
# Make the Netgen meshes for the FEM experiments (sf-fem, see FEM-RESULT.md). One mesher at a time.
# Needs third_party/netgen/install (bash tools/netgen.sh) and the STLs of run_all.sh (it is run
# first when they are missing). Meshes land in spikes/netgen/out/fem/ (git-ignored). Then:
#   unset LD_LIBRARY_PATH; cargo test -p sf-fem -j2 --release --test netgen -- --ignored --nocapture
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
unset LD_LIBRARY_PATH LD_PRELOAD
OUT="$HERE/out"; FEM="$OUT/fem"; mkdir -p "$FEM"
[[ -x "$OUT/mesh_stl" && -f "$OUT/stl/plate.stl" ]] || bash "$HERE/run_all.sh"
MESH="$OUT/mesh_stl"
python3 -I "$HERE/fem_surf.py" stl "$OUT/stl"
m() { local name="$1"; shift; "$MESH" "$@" "$FEM/$name.txt" --quiet --order2 2>/dev/null || { echo "FAILED $name"; return; }
      echo "$name: $(sed -n '/^tets/p' "$FEM/$name.txt") $(tail -1 "$FEM/$name.txt")"; }
mm() { local name="$1" stl="$2"; shift 2; "$MESH" "$stl" "$FEM/$name.txt" --quiet --order2 "$@" || { echo "FAILED $name"; return; }
      echo "$name: $(sed -n '/^tets/p' "$FEM/$name.txt") $(tail -1 "$FEM/$name.txt")"; }
# (a) cantilever box 200 x 20 x 10
for h in 10 5 2.5; do mm "box_h$h" "$OUT/stl/box.stl" --maxh $h; done
# (b) plate 100 x 50 x 5, hole d = 20 (d/W = 0.4), STL mode
P="$OUT/stl/plate.stl"
for h in 10 5 2.5; do mm "p40_h$h" "$P" --maxh $h; done
mm p40_h10_hb1.5 "$P" --maxh 10 --box -12,-12,0,12,12,5,1.5
mm p40_h5_hb1    "$P" --maxh 5  --box -12,-12,0,12,12,5,1
mm p40_h5_hb0.5  "$P" --maxh 5  --box -12,-12,0,12,12,5,0.5
# given-surface mode: Netgen's own surface of a run, hole nodes moved onto the circle, fed back
for src in p40_h2.5 p40_h5_hb1 p40_h5_hb0.5; do
    python3 -I "$HERE/fem_surf.py" project "$FEM/$src.txt" "$FEM/${src}_surf.txt" 10
done
m p40_given_h2.5      x --surf "$FEM/p40_h2.5_surf.txt"     --maxh 2.5
m p40_given_hb1_h5    x --surf "$FEM/p40_h5_hb1_surf.txt"   --maxh 5
m p40_given_hb0.5_h5  x --surf "$FEM/p40_h5_hb0.5_surf.txt" --maxh 5
# (c) plate 200 x 100 x 5, hole d = 10 (d/W = 0.1)
Q="$OUT/stl/plate10.stl"
mm p10_h10        "$Q" --maxh 10
mm p10_h10_hb1    "$Q" --maxh 10 --box -7,-7,0,7,7,5,1
mm p10_h10_hb0.5  "$Q" --maxh 10 --box -7,-7,0,7,7,5,0.5
python3 -I "$HERE/fem_surf.py" project "$FEM/p10_h10_hb0.5.txt" "$FEM/p10_h10_hb0.5_surf.txt" 5
m p10_given_hb0.5_h10 x --surf "$FEM/p10_h10_hb0.5_surf.txt" --maxh 10
