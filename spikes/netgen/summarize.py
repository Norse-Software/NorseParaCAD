#!/usr/bin/env python3
"""Print the results table (markdown) from out/res/*.json."""
import glob, json, os, re, sys
here = os.path.dirname(os.path.abspath(__file__))
rows = []
for p in sorted(glob.glob(os.path.join(here, "out", "res", "*.json"))):
    r = json.load(open(p))
    name = os.path.basename(p)[:-5]
    w = r["timing"].split()[1:]
    t = {w[i]: float(w[i + 1]) for i in range(0, len(w), 2)}
    rows.append((name, r, t))
print("| case | nodes | tets | time s | volume err (rel) | dihedral min/max | q min/mean | degenerate | >2 tets/face | STL tri literal | nodes off STL / face centroid off STL | area rel |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for name, r, t in rows:
    print(f"| {name} | {r['nodes']} | {r['tets']} | {t.get('total', 0):.3f} | {r['volume_rel']:.1e} | {r['dihedral_min']:.1f} / {r['dihedral_max']:.1f} | {r['quality_min']:.3f} / {r['quality_mean']:.3f} | {r['degenerate']} | {r['face_used_more_than_twice']} | {r['literal_stl_faces_found']}/{r['stl_triangles']} | {r['boundary_node_max_dist_to_stl']:.0e} / {r['boundary_face_centroid_max_dist_to_stl']:.2f} | {r['boundary_area_rel']:.1e} |")
print()
for name, r, t in rows:
    extra = []
    if "hole_nodes" in r:
        extra.append(f"hole nodes {r['hole_nodes']}, on circle (1e-6) {r['hole_nodes_on_circle_1e6']}, r in [{r['hole_r_min']:.5f}, {r['hole_r_max']:.5f}]")
    extra.append(f"STL vertices that are nodes {r['stl_vertices_that_are_nodes']}/{r['stl_vertices']}; neg-orient tets {r['negative_orientation']}; edge {r['edge_min']:.2f}..{r['edge_max']:.2f}; surf==boundary {r['surf_equals_boundary']}")
    print(f"- {name}: " + "; ".join(extra))
