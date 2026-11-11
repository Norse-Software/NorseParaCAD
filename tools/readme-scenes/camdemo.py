"""A machined cover plate: a block with a pocket round a boss, four holes; facing, adaptive clearing, finishing contour and drilling."""
def build(c):
    c.call('part_new', {"title": "Cover plate"})
    sk = c.call('sketch_new', {"plane": "XY", "name": "Block sketch"})["sketch"]
    c.call('sketch_add_rectangle_center', {"sketch": sk, "center": [0, 0], "corner": [80, 50]})
    c.call('feature_add_extrude', {"sketch_id": sk, "distance": 20, "name": "Block"})
    c.call('feature_add_fillet', {"radius": 8, "edges": [{"where": {"direction": "z"}}], "name": "Corners"})
    ps = c.call('sketch_new', {"face": {"near": [0, 0, 20]}, "name": "Pocket sketch"})["sketch"]
    c.call('sketch_add_rectangle_center', {"sketch": ps, "center": [0, 0], "corner": [55, 32]})
    c.call('sketch_add_circle', {"sketch": ps, "center": [0, 0], "radius": 14})
    r = c.call('feature_add_extrude', {"sketch_id": ps, "distance": 8, "operation": "cut", "reversed": True, "regions": [0], "name": "Pocket"}, ok=False)
    c.call('feature_add_fillet', {"radius": 6, "edges": [{"where": {"direction": "z", "length_max": 8.5, "length_min": 7.5}}], "name": "Pocket corners"}, ok=False)
    hs = c.call('sketch_new', {"face": {"near": [70, 0, 20]}, "name": "Hole sketch"})["sketch"]
    for x, y in [(70, 40), (-70, 40), (-70, -40), (70, -40)]:
        c.call('sketch_add_circle', {"sketch": hs, "center": [x, y], "radius": 2.5})
    c.call('feature_add_hole', {"sketch_id": hs, "diameter": 5, "name": "Holes"})
    c.call('part_set_appearance', {"appearance": "Aluminium, Anodised"})
    # machining
    c.call('cam_add_tool', {"from_library": "10 mm flat end mill", "number": 1})
    c.call('cam_add_tool', {"from_library": "6 mm flat end mill", "number": 2})
    c.call('cam_add_tool', {"from_library": "5 mm drill", "number": 3})
    c.call('cam_setup', {"stock_side": 3, "stock_top": 1.5, "stock_bottom": 0}, ok=False)
    out = []
    out.append(c.call('cam_add_operation', {"kind": "face", "tool": 1, "name": "Face top"}, ok=False))
    out.append(c.call('cam_add_operation', {"kind": "adaptive", "tool": 2, "faces": [{"near": [40, 0, 12]}], "down_to_face": True, "stepdown": 5, "stepover": 1.5, "name": "Adaptive pocket"}, ok=False))
    out.append(c.call('cam_add_operation', {"kind": "contour", "tool": 1, "sketch": "Block sketch", "side": "outside", "depth": 21.5, "stepdown": 5.5, "top": 0, "name": "Outside contour"}, ok=False))
    out.append(c.call('cam_add_operation', {"kind": "drill", "tool": 3, "sketch": "Hole sketch", "depth": 22, "name": "Drill holes"}, ok=False))
    return r, out
