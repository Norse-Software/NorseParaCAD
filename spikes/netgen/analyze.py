#!/usr/bin/env python3
"""Check a tetrahedral mesh written by mesh_stl against its STL (standard library only).

  analyze.py STL MESH.txt EXACT_VOLUME [--hole cx,cy,r,z0,z1] [--json]

Reports: node/tet counts, volume sum, dihedral angles, radius-ratio quality
(3 r_in / R_circ), degenerate tets, tet-mesh conformity (no face shared by more than two tets),
boundary conformity against the STL (see below) and, for quadratic meshes, the node order.

Boundary conformity is measured in four ways, because Netgen re-meshes the STL surface:
  literal   : STL triangles that appear unchanged as a boundary face of one tet
  on_surface: all vertices and centroids of the boundary faces lie on the STL surface (1e-6)
  area      : total boundary-face area against total STL area
  stl_nodes : STL vertices that are mesh nodes
"""
import json
import math
import sys


def sub(a, b): return (a[0]-b[0], a[1]-b[1], a[2]-b[2])
def add(a, b): return (a[0]+b[0], a[1]+b[1], a[2]+b[2])
def mul(a, s): return (a[0]*s, a[1]*s, a[2]*s)
def dot(a, b): return a[0]*b[0] + a[1]*b[1] + a[2]*b[2]
def cross(a, b): return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
def norm(a): return math.sqrt(dot(a, a))


def read_mesh(path):
    nodes, tets, surf, timing, order = [], [], [], "", 1
    with open(path) as f:
        it = iter(f)
        n = int(next(it).split()[1])
        for _ in range(n):
            nodes.append(tuple(map(float, next(it).split())))
        h = next(it).split()
        m, order = int(h[1]), int(h[2])
        for _ in range(m):
            tets.append(tuple(map(int, next(it).split())))
        k = int(next(it).split()[1])
        for _ in range(k):
            surf.append(tuple(map(int, next(it).split())))
        timing = next(it).strip()
    return nodes, tets, surf, timing, order


def read_stl(path):
    tris, cur = [], []
    with open(path) as f:
        for line in f:
            p = line.split()
            if p and p[0] == "vertex":
                cur.append(tuple(map(float, p[1:4])))
                if len(cur) == 3:
                    tris.append(tuple(cur)); cur = []
    return tris


def pt_tri_dist(p, a, b, c):
    """Distance from point p to triangle abc (Ericson, Real-Time Collision Detection)."""
    ab, ac, ap = sub(b, a), sub(c, a), sub(p, a)
    d1, d2 = dot(ab, ap), dot(ac, ap)
    if d1 <= 0 and d2 <= 0: return norm(ap)
    bp = sub(p, b); d3, d4 = dot(ab, bp), dot(ac, bp)
    if d3 >= 0 and d4 <= d3: return norm(bp)
    vc = d1*d4 - d3*d2
    if vc <= 0 and d1 >= 0 and d3 <= 0:
        return norm(sub(p, add(a, mul(ab, d1/(d1-d3)))))
    cp = sub(p, c); d5, d6 = dot(ab, cp), dot(ac, cp)
    if d6 >= 0 and d5 <= d6: return norm(cp)
    vb = d5*d2 - d1*d6
    if vb <= 0 and d2 >= 0 and d6 <= 0:
        return norm(sub(p, add(a, mul(ac, d2/(d2-d6)))))
    va = d3*d6 - d5*d4
    if va <= 0 and (d4-d3) >= 0 and (d5-d6) >= 0:
        w = (d4-d3)/((d4-d3)+(d5-d6))
        return norm(sub(p, add(b, mul(sub(c, b), w))))
    den = 1.0/(va+vb+vc)
    q = add(a, add(mul(ab, vb*den), mul(ac, vc*den)))
    return norm(sub(p, q))


def tet_metrics(p):
    """signed volume, dihedral angles (deg), radius ratio."""
    a, b, c, d = p
    V = dot(sub(b, a), cross(sub(c, a), sub(d, a))) / 6.0
    faces = [(b, c, d), (a, d, c), (a, b, d), (a, c, b)]   # face i is opposite vertex i
    nrm, area = [], []
    sgn = 1.0 if V > 0 else -1.0
    for f in faces:
        n = cross(sub(f[1], f[0]), sub(f[2], f[0]))
        ar = norm(n) / 2.0
        area.append(ar)
        nrm.append(mul(n, sgn / (2*ar)) if ar > 0 else (0, 0, 0))
    # for V>0 the listed faces have outward normals (b,c,d) etc.; sgn handles V<0
    dih = []
    for i in range(4):
        for j in range(i+1, 4):
            cs = max(-1.0, min(1.0, -dot(nrm[i], nrm[j])))
            dih.append(math.degrees(math.acos(cs)))
    av = abs(V)
    S = sum(area)
    rin = 3*av/S if S > 0 else 0.0
    # circumradius: solve 2 (pi - a) . x = |pi|^2 - |a|^2
    A = [mul(sub(q, a), 2.0) for q in (b, c, d)]
    rhs = [dot(sub(q, a), sub(q, a)) for q in (b, c, d)]
    det = dot(A[0], cross(A[1], A[2]))
    if abs(det) < 1e-300:
        R = float("inf")
    else:
        x = add(add(mul(cross(A[1], A[2]), rhs[0]), mul(cross(A[2], A[0]), rhs[1])), mul(cross(A[0], A[1]), rhs[2]))
        x = mul(x, 1.0/det)
        R = norm(x)
    q = 3*rin/R if R not in (0.0, float("inf")) else 0.0
    return V, dih, q


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    stl_path, mesh_path, exact = args[0], args[1], float(args[2])
    hole = None
    if "--hole" in sys.argv:
        hole = tuple(map(float, sys.argv[sys.argv.index("--hole")+1].split(",")))
    nodes, tets, surf, timing, order = read_mesh(mesh_path)
    stl = read_stl(stl_path)
    R = {"stl": stl_path.split("/")[-1], "mesh": mesh_path.split("/")[-1], "nodes": len(nodes),
         "tets": len(tets), "order": order, "timing": timing}

    vol = 0.0; neg = 0; degen = 0
    mn_d, mx_d = 360.0, 0.0
    qs = []
    emin, emax = 1e30, 0.0
    for t in tets:
        P = [nodes[i] for i in t[:4]]
        V, dih, q = tet_metrics(P)
        vol += abs(V)
        if V < 0: neg += 1
        if abs(V) <= 1e-12: degen += 1
        mn_d = min(mn_d, min(dih)); mx_d = max(mx_d, max(dih))
        qs.append(q)
        for i in range(4):
            for j in range(i+1, 4):
                e = norm(sub(P[i], P[j])); emin = min(emin, e); emax = max(emax, e)
    R.update(volume=vol, exact=exact, volume_err=vol-exact, volume_rel=(vol-exact)/exact,
             negative_orientation=neg, degenerate=degen, dihedral_min=mn_d, dihedral_max=mx_d,
             quality_min=min(qs), quality_mean=sum(qs)/len(qs), edge_min=emin, edge_max=emax,
             q_below_0_1=sum(1 for q in qs if q < 0.1))

    # faces
    cnt = {}
    for t in tets:
        a, b, c, d = t[:4]
        for f in ((b, c, d), (a, c, d), (a, b, d), (a, b, c)):
            k = tuple(sorted(f)); cnt[k] = cnt.get(k, 0) + 1
    R["face_used_more_than_twice"] = sum(1 for v in cnt.values() if v > 2)
    bfaces = [k for k, v in cnt.items() if v == 1]
    R["boundary_faces"] = len(bfaces)
    R["surf_equals_boundary"] = (set(tuple(sorted(s)) for s in surf) == set(bfaces))
    used = set(i for t in tets for i in t[:4])
    R["unused_nodes"] = len(nodes) - len(used)

    # boundary conformity
    key = lambda p: tuple(round(x, 7) for x in p)
    bface_keys = set(frozenset(key(nodes[i]) for i in f) for f in bfaces)
    stl_keys = [frozenset(key(p) for p in t) for t in stl]
    R["stl_triangles"] = len(stl)
    R["literal_stl_faces_found"] = sum(1 for k in stl_keys if k in bface_keys)
    node_keys = set(key(p) for p in nodes)
    stl_verts = set(key(p) for t in stl for p in t)
    R["stl_vertices"] = len(stl_verts)
    R["stl_vertices_that_are_nodes"] = len(stl_verts & node_keys)

    boxes = []
    for t in stl:
        lo = tuple(min(p[i] for p in t) - 1e-6 for i in range(3))
        hi = tuple(max(p[i] for p in t) + 1e-6 for i in range(3))
        boxes.append((lo, hi, t))

    def dist_to_stl(p):
        for lo, hi, t in boxes:
            if lo[0] <= p[0] <= hi[0] and lo[1] <= p[1] <= hi[1] and lo[2] <= p[2] <= hi[2]:
                d = pt_tri_dist(p, *t)
                if d < 1e-6:
                    return d
        return min(pt_tri_dist(p, *t) for _, _, t in boxes)

    worst_v = 0.0; worst_c = 0.0; barea = 0.0
    bnodes = set(i for f in bfaces for i in f)
    for i in bnodes:
        worst_v = max(worst_v, dist_to_stl(nodes[i]))
    for f in bfaces:
        P = [nodes[i] for i in f]
        barea += norm(cross(sub(P[1], P[0]), sub(P[2], P[0]))) / 2
        cen = mul(add(add(P[0], P[1]), P[2]), 1/3.0)
        worst_c = max(worst_c, dist_to_stl(cen))
    sarea = sum(norm(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2 for t in stl)
    R.update(boundary_node_max_dist_to_stl=worst_v, boundary_face_centroid_max_dist_to_stl=worst_c, boundary_area=barea, stl_area=sarea,
             boundary_area_rel=(barea-sarea)/sarea)

    if hole:
        cx, cy, r, z0, z1 = hole
        hn = [p for p in nodes if z0-1e-9 <= p[2] <= z1+1e-9 and math.hypot(p[0]-cx, p[1]-cy) < r + 0.5]
        rr = [math.hypot(p[0]-cx, p[1]-cy) for p in hn]
        on_circle = sum(1 for x in rr if abs(x-r) < 1e-6)
        rmin_poly = r*math.cos(math.pi/96)
        R.update(hole_nodes=len(hn), hole_nodes_on_circle_1e6=on_circle, hole_r_min=min(rr), hole_r_max=max(rr),
                 hole_nodes_inside_polygon_band=sum(1 for x in rr if rmin_poly-1e-6 <= x <= r+1e-6),
                 polygon_facet_min_radius=rmin_poly)

    if order == 2:
        # find which edge each of the 6 extra nodes sits on (midpoint test)
        edges = [(i, j) for i in range(4) for j in range(i+1, 4)]
        mapping = {}; dev = 0.0; bad = 0
        for t in tets:
            for k in range(4, 10):
                m = nodes[t[k]]
                best = None
                for (i, j) in edges:
                    mid = mul(add(nodes[t[i]], nodes[t[j]]), 0.5)
                    dd = norm(sub(m, mid))
                    if best is None or dd < best[0]: best = (dd, (i, j))
                dev = max(dev, best[0])
                if best[0] > 1e-6: bad += 1
                mapping.setdefault(k, {}).setdefault(best[1], 0)
                mapping[k][best[1]] += 1
        R["t10_midnode_max_dev_from_edge_midpoint"] = dev
        R["t10_nodes_off_midpoint_1e-6"] = bad
        R["t10_node_to_edge"] = {str(k): {f"{a}-{b}": c for (a, b), c in v.items()} for k, v in mapping.items()}
    print(json.dumps(R, indent=1))


if __name__ == "__main__":
    main()
