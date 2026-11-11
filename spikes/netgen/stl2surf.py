#!/usr/bin/env python3
"""ASCII STL -> indexed surface text ("nodes N / x y z ..." "tris M / a b c ...") for mesh_stl --surf.
Vertices are merged by rounding to 1e-9. Option --flip reverses the triangle orientation."""
import sys
src, dst = sys.argv[1], sys.argv[2]
flip = "--flip" in sys.argv
idx, pts, tris, cur = {}, [], [], []
for line in open(src):
    p = line.split()
    if p and p[0] == "vertex":
        xyz = tuple(map(float, p[1:4]))
        k = tuple(round(c, 9) for c in xyz)
        if k not in idx:
            idx[k] = len(pts); pts.append(xyz)
        cur.append(idx[k])
        if len(cur) == 3:
            tris.append(tuple(reversed(cur)) if flip else tuple(cur)); cur = []
with open(dst, "w") as f:
    f.write(f"nodes {len(pts)}\n")
    for p in pts: f.write("%.17g %.17g %.17g\n" % p)
    f.write(f"tris {len(tris)}\n")
    for t in tris: f.write("%d %d %d\n" % t)
