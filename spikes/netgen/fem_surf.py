#!/usr/bin/env python3
"""Helpers for the FEM experiments (standard library only).

  fem_surf.py stl OUTDIR
      write plate10.stl: 200 x 100 x 5 mm plate, centred on x/y, hole d = 10 (d/W = 0.1),
      96 segments (same generator as make_stl.py)
  fem_surf.py project MESH.txt SURF.txt R
      take the boundary triangles of a mesh_stl output, move every node that lies on the hole
      wall (|r - R| < 0.02 mm about the z axis) radially onto the circle of radius R, and write
      the surface in the --surf input format ("nodes N" ... "tris M" ...). The result is a good
      (Netgen-made) surface mesh whose hole nodes lie exactly on the circle.
"""
import importlib.util
import math
import os
import sys


def load_make_stl():
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location("make_stl", os.path.join(here, "make_stl.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read_mesh(path):
    with open(path) as f:
        lines = f.read().split("\n")
    n = int(lines[0].split()[1])
    nodes = [tuple(map(float, l.split())) for l in lines[1:1 + n]]
    m = int(lines[1 + n].split()[1])
    k0 = 2 + n + m
    k = int(lines[k0].split()[1])
    tris = [tuple(map(int, l.split())) for l in lines[k0 + 1:k0 + 1 + k]]
    return nodes, tris


def project(mesh, dst, radius):
    nodes, tris = read_mesh(mesh)
    used = sorted(set(i for t in tris for i in t))
    remap = {o: i for i, o in enumerate(used)}
    moved = 0
    with open(dst, "w") as f:
        f.write(f"nodes {len(used)}\n")
        for o in used:
            x, y, z = nodes[o]
            r = math.hypot(x, y)
            if abs(r - radius) < 0.02:
                x, y = x * radius / r, y * radius / r
                moved += 1
            f.write("%.17g %.17g %.17g\n" % (x, y, z))
        f.write(f"tris {len(tris)}\n")
        for t in tris:
            f.write(" ".join(str(remap[i]) for i in t) + "\n")
    print(f"{dst}: {len(used)} nodes ({moved} moved onto r = {radius}), {len(tris)} triangles")


def main():
    if sys.argv[1] == "stl":
        ms = load_make_stl()
        tris, vol = ms.plate_with_hole(200.0, 100.0, 5.0, 5.0, 96)
        sv = ms.write_stl(os.path.join(sys.argv[2], "plate10.stl"), "plate10", tris)
        print(f"plate10.stl {len(tris)} triangles, polygon volume {vol:.9g}, signed {sv:.9g}")
    elif sys.argv[1] == "project":
        project(sys.argv[2], sys.argv[3], float(sys.argv[4]))
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main()
