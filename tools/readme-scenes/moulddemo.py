"""An instrument lid moulded in a two-plate tool: cavity and core, sprue, runner, edge gate and serpentine cooling."""
def build(c):
    c.call('part_new', {"title": "Instrument lid"})
    sk = c.call('sketch_new', {"plane": "XY", "name": "Lid sketch"})["sketch"]
    c.call('sketch_add_rectangle_center', {"sketch": sk, "center": [0, 0], "corner": [45, 30]})
    c.call('feature_add_extrude', {"sketch_id": sk, "distance": 18, "taper": -2, "name": "Lid"})
    c.call('feature_add_fillet', {"radius": 8, "edges": [{"where": {"direction": "z", "angle_deg": 10}}], "name": "Corner rounds"}, ok=False)
    c.call('feature_add_fillet', {"radius": 3, "edges": [{"where": {"at": {"axis": "z", "value": 18}}}], "name": "Top round"}, ok=False)
    c.call('feature_add_shell', {"thickness": 2, "faces": [{"near": [0, 0, 0]}], "name": "Shell"}, ok=False)
    rs = c.call('sketch_new', {"plane": "XY", "name": "Runner path"})["sketch"]
    c.call('sketch_add_line', {"sketch": rs, "from": [-70, 0], "to": [-50, 0]})
    r = c.call('feature_add_mould_split', {"plane": "XY", "offset": 0, "margin": 25, "shrink": 0.006, "min_draft": 1,
        "sprue_diameter": 6, "sprue_at": [-70, 0, 0], "runner_sketch": rs, "runner_shape": "round", "runner_size": 5,
        "gate_style": "edge", "gate_width": 6, "gate_depth": 1.2,
        "cooling_diameter": 8, "cooling_count": 3, "cooling_offset": 10, "cooling_axis": "y", "cooling_sides": "both", "cooling_link": True,
        "name": "Mould"}, ok=False)
    return r
