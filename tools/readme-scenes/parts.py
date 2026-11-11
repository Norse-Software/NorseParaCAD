"""The other parts of the housing assembly, the catalogue parts and the assembly with its exploded view."""
import math
HOLES = [(60*math.cos(math.radians(30+60*k)), 60*math.sin(math.radians(30+60*k))) for k in range(6)]

def plate(c):
    c.call('part_new', {"title": "Base plate"})
    sk = c.call('sketch_new', {"plane": "XY", "name": "Plate sketch"})["sketch"]
    c.call('sketch_add_rectangle_center', {"sketch": sk, "center": [0, 0], "corner": [100, 100]}, ok=False)
    c.call('sketch_add_circle', {"sketch": sk, "center": [0, 0], "radius": 50.5, "weld": True})
    c.call('feature_add_extrude', {"sketch_id": sk, "distance": 16, "reversed": True, "name": "Plate"})
    c.call('feature_add_fillet', {"radius": 12, "edges": [{"where": {"direction": "z", "length_min": 15}}], "name": "Corner rounds"})
    th = c.call('sketch_new', {"face": {"near": [0, 90, 0]}, "name": "Tapped holes sketch"})["sketch"]
    for x, y in HOLES:
        c.call('sketch_add_circle', {"sketch": th, "center": [x, y], "radius": 4.25})
    c.call('feature_add_hole', {"sketch_id": th, "standard": "M10", "purpose": "tapped", "through": True, "name": "M10 tapped"}, ok=False)
    mh = c.call('sketch_new', {"face": {"near": [0, 90, 0]}, "name": "Mounting holes sketch"})["sketch"]
    for x, y in [(80, 80), (-80, 80), (-80, -80), (80, -80)]:
        c.call('sketch_add_circle', {"sketch": mh, "center": [x, y], "radius": 7})
    c.call('feature_add_hole', {"sketch_id": mh, "diameter": 14, "hole_type": "counterbore", "cb_diameter": 22, "cb_depth": 8, "name": "Mounting holes"})
    c.call('feature_add_chamfer', {"distance": 1, "edges": [{"where": {"at": {"axis": "z", "value": 0}, "length_min": 100}}], "name": "Top chamfer"}, ok=False)
    c.call('part_set_material', {"material": "Steel, Mild"})
    c.call('part_set_appearance', {"appearance": "#8a9199"})

def shaft(c):
    c.call('part_new', {"title": "Shaft"})
    sk = c.call('sketch_new', {"plane": "XZ", "name": "Shaft profile"})["sketch"]
    pts = [(0, -30), (14, -30), (15, -29), (15, 60), (18, 60), (18, 64), (12.5, 64), (12.5, 119), (11.5, 120), (0, 120)]
    c.call('sketch_add_polyline', {"sketch": sk, "points": [list(p) for p in pts], "closed": True})
    c.call('feature_add_revolve', {"sketch_id": sk, "axis": "world_z", "name": "Shaft"})
    kw = c.call('sketch_new', {"plane": "XZ", "name": "Keyway sketch"}, ok=False)
    c.call('part_set_material', {"material": "Steel, Mild"})
    c.call('part_set_appearance', {"appearance": "Steel, Polished"})

def catalogue(c):
    for kind, size, length, path, look in [
        ("iso4762", "M10", 30, "Cap Screw M10x30", "#2b2d31"),
        ("iso7089", "M10", None, "Washer M10", "Steel, Polished"),
        ("iso15", "6206", None, "Bearing 6206", "Steel, Polished"),
    ]:
        a = {"kind": kind, "size": size, "path": path, "overwrite": True}
        if length: a["length"] = length
        c.call('catalog_make', a)
        c.call('part_set_appearance', {"appearance": look})
        c.call('document_save', {"overwrite": True})

def assembly(c):
    c.call('assembly_new', {})
    c.call('assembly_place', {"path": "Base Plate.sforge", "name": "Base plate", "position": [0, 0, 0], "grounded": True})
    c.call('assembly_place', {"path": "Bearing Housing.sforge", "name": "Housing", "position": [0, 0, 0], "grounded": True})
    c.call('assembly_place', {"path": "Bearing 6206.sforge", "name": "Bearing", "position": [0, 0, 44]})
    c.call('assembly_place', {"path": "Shaft.sforge", "name": "Shaft", "position": [0, 0, 0]})
    for k, (x, y) in enumerate(HOLES):
        c.call('assembly_place', {"path": "Washer M10.sforge", "name": "Washer:%d" % (k+1), "position": [x, y, 14]})
        c.call('assembly_place', {"path": "Cap Screw M10x30.sforge", "name": "Screw:%d" % (k+1), "position": [x, y, 16]})

def explode(c):
    e = c.call('explode_new', {"name": "Exploded"})
    ref = "Exploded"
    screws = ["Screw:%d" % (k+1) for k in range(6)]
    washers = ["Washer:%d" % (k+1) for k in range(6)]
    c.call('explode_add_step', {"explosion": ref, "components": ["Shaft"], "direction": "z", "distance": 150, "trail": True})
    c.call('explode_add_step', {"explosion": ref, "components": screws, "direction": "z", "distance": 95, "trail": True})
    c.call('explode_add_step', {"explosion": ref, "components": washers, "direction": "z", "distance": 62, "trail": True})
    c.call('explode_add_step', {"explosion": ref, "components": ["Bearing"], "direction": "z", "distance": 78, "trail": True})
    c.call('explode_add_step', {"explosion": ref, "components": ["Base plate"], "direction": "-z", "distance": 40, "trail": True}, ok=False)
    return e

def mates(c):
    """Insert constraints: bearing in its seat, shaft on the bearing, a washer in each bolt hole, a screw on each washer."""
    out = []
    out.append(c.call('assembly_constrain', {"kind": "insert", "a": {"occurrence": "Housing", "edge": {"near": [0, 31, 44]}},
                                            "b": {"occurrence": "Bearing", "edge": {"near": [0, 31, 0]}}, "name": "Bearing in seat"}, ok=False))
    out.append(c.call('assembly_constrain', {"kind": "insert", "a": {"occurrence": "Bearing", "edge": {"near": [0, 15, 16]}},
                                            "b": {"occurrence": "Shaft", "edge": {"near": [0, 15, 60]}}, "name": "Shaft on bearing", "flip": True}, ok=False))
    for k, (x, y) in enumerate(HOLES):
        out.append(c.call('assembly_constrain', {"kind": "insert", "a": {"occurrence": "Housing", "edge": {"near": [x, y + 5.5, 14]}},
                                                "b": {"occurrence": "Washer:%d" % (k+1), "edge": {"near": [0, 5.25, 0]}}, "name": "Washer %d" % (k+1), "flip": True}, ok=False))
        out.append(c.call('assembly_constrain', {"kind": "insert", "a": {"occurrence": "Washer:%d" % (k+1), "edge": {"near": [0, 5.25, 2]}},
                                                "b": {"occurrence": "Screw:%d" % (k+1), "edge": {"near": [0, 5, 0]}}, "name": "Screw %d" % (k+1), "flip": True}, ok=False))
    return out
