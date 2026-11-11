"""A cantilever bracket with a gusset in the stress check: bolted to a wall, a hanging load at the end of the arm."""
def build(c):
    c.call('part_new', {"title": "Cantilever bracket"})
    a = c.call('sketch_new', {"plane": "XZ", "name": "Side profile"})["sketch"]
    pts = [(0, 0), (120, 0), (120, 8), (14, 8), (8, 14), (8, 80), (0, 80)]
    c.call('sketch_add_polyline', {"sketch": a, "points": [list(p) for p in pts], "closed": True})
    c.call('feature_add_extrude', {"sketch_id": a, "distance": 40, "reversed": True, "name": "Bracket"})
    c.call('feature_add_workplane', {"name": "Middle", "base": "XZ", "offset": 20, "flip": True})
    g = c.call('sketch_new', {"plane": "Middle", "name": "Gusset sketch"})["sketch"]
    c.call('sketch_add_polyline', {"sketch": g, "points": [[8, 8], [95, 8], [8, 65]], "closed": True})
    c.call('feature_add_extrude', {"sketch_id": g, "distance": 8, "extent": "symmetric", "name": "Gusset"})
    w = c.call('sketch_new', {"plane": "YZ", "name": "Wall holes"})["sketch"]
    for y, z in [(10, 64), (30, 64), (10, 34), (30, 34)]:
        c.call('sketch_add_circle', {"sketch": w, "center": [y, z], "radius": 4.5})
    c.call('feature_add_hole', {"sketch_id": w, "diameter": 9, "name": "Wall holes"}, ok=False)
    e = c.call('sketch_new', {"plane": "XY", "name": "Arm hole"})["sketch"]
    c.call('sketch_add_circle', {"sketch": e, "center": [105, 20], "radius": 5.5})
    c.call('feature_add_hole', {"sketch_id": e, "diameter": 11, "name": "Load eye"}, ok=False)
    c.call('part_set_material', {"material": "Steel, Mild"})
def setup(c):
    c.call("analysis_set_options", {"method": "fem"}, ok=False)
    c.call('analysis_add_support', {"kind": "fixed", "face": {"near": [0, 20, 50]}})
    c.call('analysis_add_load', {"kind": "force", "face": {"near": [105, 25.5, 4]}, "vector": [0, 0, -2000]})
