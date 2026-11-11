#!/usr/bin/env bash
# Run the whole spike: build tools, generate STLs, mesh, analyse. One mesher process at a time.
# Needs third_party/netgen/install (bash tools/netgen.sh). Results land in spikes/netgen/out/.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
unset LD_LIBRARY_PATH LD_PRELOAD
OUT="$HERE/out"; mkdir -p "$OUT/stl" "$OUT/mesh" "$OUT/res"
bash "$HERE/build.sh"
python3 -I "$HERE/make_stl.py" "$OUT/stl"
M="$OUT/out_unused"; MESH="$HERE/out/mesh_stl"
PLATE_V=$(python3 -I -c "import math;print(100*50*5-0.5*96*100*math.sin(2*math.pi/96)*5)")
HOLE="--hole 0,0,10,0,5"
run() { # name stl exact extra-analyze-args -- mesher args
    local name="$1" stl="$2" exact="$3" aargs="$4"; shift 4
    local t0=$(date +%s.%N)
    "$MESH" "$stl" "$OUT/mesh/$name.txt" --quiet "$@"
    local t1=$(date +%s.%N)
    python3 -I "$HERE/analyze.py" "$stl" "$OUT/mesh/$name.txt" "$exact" $aargs > "$OUT/res/$name.json"
    echo "$name  wall $(python3 -I -c "print(round($t1-$t0,3))") s"
}
for h in 10 5 2.5; do
    run "box_h$h"   "$OUT/stl/box.stl"   40000 "" --maxh $h
    run "plate_h$h" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --maxh $h
done
# plate with a finer size around the hole (mesh-size box after the edges are made; and the same via file)
run "plate_h10_holebox1.5" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --maxh 10 --box -12,-12,0,12,12,5,1.5
run "plate_h5_holebox1"    "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --maxh 5  --box -12,-12,0,12,12,5,1
# mesh-size file: 0 points, then lines (the hole wall, 4 lines through the hole at z=0 and z=5 are not
# needed: restricting points on the hole circle is the same thing); write 96*2 points
python3 -I - "$OUT/holesize.msz" <<'PY'
import math, sys
pts = [(10*math.cos(2*math.pi*k/96), 10*math.sin(2*math.pi*k/96), z) for k in range(96) for z in (0.0, 5.0)]
with open(sys.argv[1], "w") as f:
    f.write(f"{len(pts)}\n")
    for p in pts: f.write(f"{p[0]:.12g} {p[1]:.12g} {p[2]:.12g} 1.0\n")
    f.write("0\n")
PY
run "plate_h10_sizefile1.0" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --maxh 10 --sizefile "$OUT/holesize.msz"
# quadratic elements
run "plate_h5_order2" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --maxh 5 --order2
run "box_h5_order2"   "$OUT/stl/box.stl"   40000 "" --maxh 5 --order2
# surface-mesh-given mode: use the STL triangles themselves as the boundary mesh (what an OCCT
# BRepMesh triangulation would be). Volume meshing only; boundary is kept exactly.
for shape in plate box; do
    python3 -I "$HERE/stl2surf.py" "$OUT/stl/$shape.stl" "$OUT/stl/${shape}_surf.txt"
    exact=40000; args=""; [[ $shape == plate ]] && { exact="$PLATE_V"; args="$HOLE"; }
    for h in 5; do
        run "${shape}_given_h$h" "$OUT/stl/$shape.stl" "$exact" "$args" --surf "$OUT/stl/${shape}_surf.txt" --maxh $h || echo "FAILED ${shape}_given_h$h"
    done
done
# a wrong orientation (inward normals) is NOT reported: NG_OK with zero tetrahedra
python3 -I "$HERE/stl2surf.py" "$OUT/stl/plate.stl" "$OUT/stl/plate_flip.txt" --flip
"$MESH" x "$OUT/mesh/plate_flipped.txt" --quiet --surf "$OUT/stl/plate_flip.txt" --maxh 5 \
    && echo "flipped surface: mesher returned success; tets in file: $(sed -n '/^tets/p' "$OUT/mesh/plate_flipped.txt")"
# a good boundary mesh given as-is: take Netgen's own surface mesh of plate_h2.5 and feed it back
python3 -I - "$OUT/mesh/plate_h2.5.txt" "$OUT/stl/plate_netgensurf.txt" <<'PY'
import sys
L = open(sys.argv[1]).read().split("\n")
n = int(L[0].split()[1]); nodes = L[1:1+n]
m = int(L[1+n].split()[1]); k0 = 2+n+m; k = int(L[k0].split()[1]); tris = L[k0+1:k0+1+k]
used = sorted(set(int(i) for t in tris for i in t.split()))
remap = {o: i for i, o in enumerate(used)}
with open(sys.argv[2], "w") as f:
    f.write(f"nodes {len(used)}\n")
    for o in used: f.write(nodes[o] + "\n")
    f.write(f"tris {k}\n")
    for t in tris: f.write(" ".join(str(remap[int(i)]) for i in t.split()) + "\n")
PY
run "plate_netgensurf_given_h5" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --surf "$OUT/stl/plate_netgensurf.txt" --maxh 5
run "plate_netgensurf_given_h2.5" "$OUT/stl/plate.stl" "$PLATE_V" "$HOLE" --surf "$OUT/stl/plate_netgensurf.txt" --maxh 2.5
