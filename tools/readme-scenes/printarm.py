"""A camera mount arm for the print preparation scene: a round foot, a post and an arm with a round pad
at the top. Printed standing up, the arm and the pad hang out over the plate, so they need supports."""


def build(c):
    c.call('part_new', {"title": "Camera mount arm"})
    f = c.call('sketch_new', {"plane": "XY", "name": "Foot sketch"})["sketch"]
    c.call('sketch_add_circle', {"sketch": f, "center": [0, 0], "radius": 30, "weld": True})
    c.call('feature_add_extrude', {"sketch_id": f, "distance": 6, "name": "Foot"})
    p = c.call('sketch_new', {"plane": "XY", "name": "Post sketch"})["sketch"]
    c.call('sketch_add_circle', {"sketch": p, "center": [0, 0], "radius": 11, "weld": True})
    c.call('feature_add_extrude', {"sketch_id": p, "distance": 70, "name": "Post"})
    a = c.call('sketch_new', {"face": {"near": [0, 0, 70]}, "name": "Arm sketch"})["sketch"]
    c.call('sketch_add_rectangle', {"sketch": a, "corner1": [0, -8], "corner2": [72, 8]}, ok=False)
    c.call('feature_add_extrude', {"sketch_id": a, "distance": 12, "reversed": True, "name": "Arm"})
    d = c.call('sketch_new', {"face": {"near": [40, 0, 70]}, "name": "Pad sketch"})["sketch"]
    c.call('sketch_add_circle', {"sketch": d, "center": [72, 0], "radius": 16, "weld": True})
    c.call('feature_add_extrude', {"sketch_id": d, "distance": 12, "reversed": True, "name": "Pad"})
    h = c.call('sketch_new', {"face": {"near": [72, 0, 70]}, "name": "Screw hole sketch"})["sketch"]
    c.call('sketch_add_circle', {"sketch": h, "center": [72, 0], "radius": 3.25})
    c.call('feature_add_hole', {"sketch_id": h, "diameter": 6.5, "through": True, "name": "Camera screw"}, ok=False)
    m = c.call('sketch_new', {"face": {"near": [20, 0, 6]}, "name": "Foot holes sketch"})["sketch"]
    for x, y in [(21, 0), (-10.5, 18.19), (-10.5, -18.19)]:
        c.call('sketch_add_circle', {"sketch": m, "center": [x, y], "radius": 2.25})
    c.call('feature_add_hole', {"sketch_id": m, "diameter": 4.5, "through": True, "name": "Foot holes"}, ok=False)
    c.call('feature_add_fillet', {"radius": 3, "edges": [{"where": {"type": "circle", "radius": 11, "at": {"axis": "z", "value": 6}}}], "name": "Post fillet"}, ok=False)
    c.call('part_set_material', {"material": "PETG"}, ok=False)


def recipe(c):
    """The print recipe the scene starts from: two filaments; the body as modelled, in the middle."""
    c.call('print_create', {}, ok=False)
    c.call('print_set_colour', {"slot": 1, "colour": "#E07A1F", "name": "PETG orange"})
    c.call('print_set_colour', {"slot": 2, "colour": "#2B2F36", "name": "PETG black"})
    c.call('print_set_colour', {"slot": 3, "colour": "#3A7BD5", "name": "Support"})
    c.call('print_set_colour', {"body": "Solid1", "slot": 1})
