#!/usr/bin/env python3
"""Generate the two test solids as ASCII STL (standard library only).

  box.stl    200 x 20 x 10 mm box, corner at the origin
  plate.stl  100 x 50 x 5 mm plate, centred on x/y (z from 0 to 5), with a 20 mm
             hole (radius 10, 96 segments) in the centre

Outward normals, watertight (every edge shared by exactly two triangles with
opposite direction), checked before writing. Usage: make_stl.py OUTDIR
"""
import math
import os
import sys


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def check_closed(tris):
    """Return signed volume; raise if not a closed, consistently oriented surface."""
    edges = {}
    for t in tris:
        for i in range(3):
            e = (t[i], t[(i + 1) % 3])
            if e in edges:
                raise SystemExit(f"edge used twice in the same direction: {e}")
            edges[e] = 1
    for (a, b) in edges:
        if (b, a) not in edges:
            raise SystemExit(f"open edge {a} -> {b}")
    vol = 0.0
    for a, b, c in tris:
        vol += dot(a, cross(b, c)) / 6.0
    return vol


def write_stl(path, name, tris):
    vol = check_closed(tris)
    if vol <= 0:
        raise SystemExit(f"{name}: signed volume {vol} <= 0 (normals point inwards)")
    with open(path, "w") as f:
        f.write(f"solid {name}\n")
        for a, b, c in tris:
            n = cross(sub(b, a), sub(c, a))
            ln = math.sqrt(dot(n, n))
            n = (n[0] / ln, n[1] / ln, n[2] / ln)
            f.write(f"  facet normal {n[0]:.9g} {n[1]:.9g} {n[2]:.9g}\n    outer loop\n")
            for p in (a, b, c):
                f.write(f"      vertex {p[0]:.17g} {p[1]:.17g} {p[2]:.17g}\n")
            f.write("    endloop\n  endfacet\n")
        f.write(f"endsolid {name}\n")
    return vol


def box(lx, ly, lz):
    v = [(x, y, z) for z in (0, lz) for y in (0, ly) for x in (0, lx)]
    P = lambda i: tuple(float(c) for c in v[i])
    # index = x + 2*y + 4*z
    quads = [  # counter-clockwise seen from outside
        (0, 2, 3, 1),  # z = 0 (bottom, normal -z)
        (4, 5, 7, 6),  # z = lz
        (0, 1, 5, 4),  # y = 0
        (2, 6, 7, 3),  # y = ly
        (0, 4, 6, 2),  # x = 0
        (1, 3, 7, 5),  # x = lx
    ]
    tris = []
    for a, b, c, d in quads:
        tris.append((P(a), P(b), P(c)))
        tris.append((P(a), P(c), P(d)))
    return tris, lx * ly * lz


def plate_with_hole(lx, ly, t, r, nseg):
    hx, hy = lx / 2.0, ly / 2.0
    ang = [2 * math.pi * k / nseg for k in range(nseg)]
    cs = [(math.cos(a), math.sin(a)) for a in ang]

    def to_rect(c, s):
        k = min(hx / abs(c) if abs(c) > 1e-12 else 1e30, hy / abs(s) if abs(s) > 1e-12 else 1e30)
        return (c * k, s * k)

    inner = [(r * c, r * s) for c, s in cs]
    outer = [to_rect(c, s) for c, s in cs]
    corners = [(hx, hy), (-hx, hy), (-hx, -hy), (hx, -hy)]  # ccw order starting at +x,+y

    def corner_between(k):
        """Rectangle corner(s) strictly between outer[k] and outer[k+1] (ccw)."""
        a0, a1 = ang[k], ang[(k + 1) % nseg] + (2 * math.pi if k + 1 == nseg else 0)
        res = []
        for cx, cy in corners:
            a = math.atan2(cy, cx) % (2 * math.pi)
            for aa in (a, a + 2 * math.pi):
                if a0 + 1e-12 < aa < a1 - 1e-12:
                    res.append((cx, cy))
                    break
        return res

    # boundary loop of the outer rectangle with all q_k and corners, ccw
    loop = []
    for k in range(nseg):
        loop.append(outer[k])
        loop.extend(corner_between(k))

    def lift(p, z):
        return (p[0], p[1], z)

    tris = []
    # top face (z = t, normal +z) and bottom face (z = 0, normal -z)
    top2d = []
    for k in range(nseg):
        k1 = (k + 1) % nseg
        p0, p1, q0, q1 = inner[k], inner[k1], outer[k], outer[k1]
        cs_ = corner_between(k)
        # polygon p0 p1 q1 [corners reversed] q0 is clockwise seen from +z; flipped when emitted
        top2d.append((p0, p1, q1))
        chain = [q1] + list(reversed(cs_)) + [q0]
        for i in range(len(chain) - 1):
            top2d.append((p0, chain[i], chain[i + 1]))
    for a, b, c in top2d:
        tris.append((lift(a, t), lift(c, t), lift(b, t)))
        tris.append((lift(a, 0.0), lift(b, 0.0), lift(c, 0.0)))
    # outer wall: loop is ccw seen from +z, outward normal for (b0, b1, t1)
    n = len(loop)
    for i in range(n):
        a, b = loop[i], loop[(i + 1) % n]
        tris.append((lift(a, 0.0), lift(b, 0.0), lift(b, t)))
        tris.append((lift(a, 0.0), lift(b, t), lift(a, t)))
    # hole wall: material is outside the circle, outward normal points to the axis
    for k in range(nseg):
        a, b = inner[k], inner[(k + 1) % nseg]
        tris.append((lift(a, 0.0), lift(b, t), lift(b, 0.0)))
        tris.append((lift(a, 0.0), lift(a, t), lift(b, t)))
    # polygon area of the 96-gon: nseg/2 * r^2 * sin(2 pi / nseg)
    poly_area = 0.5 * nseg * r * r * math.sin(2 * math.pi / nseg)
    return tris, (lx * ly - poly_area) * t


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    tris, vol = box(200.0, 20.0, 10.0)
    sv = write_stl(os.path.join(out, "box.stl"), "box", tris)
    print(f"box.stl   {len(tris)} triangles, exact volume {vol}, signed volume {sv:.9g}")
    tris, vol = plate_with_hole(100.0, 50.0, 5.0, 10.0, 96)
    sv = write_stl(os.path.join(out, "plate.stl"), "plate", tris)
    print(f"plate.stl {len(tris)} triangles, polygon volume {vol:.9g}, signed volume {sv:.9g}")
    print(f"           true-circle volume {100*50*5 - math.pi*100*5:.9g}")


if __name__ == "__main__":
    main()
