"""The bearing housing: a round flange with six bolt holes, a hub with a bearing seat, six ribs."""
import time, math
def pause(c, t):
    if getattr(c, "live", False): time.sleep(t)

def flange_sketch(c, slow=0.0):
    sk = c.call('sketch_new', {"plane": "XY", "name": "Flange sketch"})["sketch"]
    yield "sketch", sk
    o = c.call('sketch_add_circle', {"sketch": sk, "center": [0, 0], "radius": 75, "weld": True})
    yield "outer", o
    c.call('sketch_constrain', {"sketch": sk, "kind": "diameter", "entities": o["entities"], "value": 150})
    yield "d_outer", None
    pcd = c.call('sketch_add_circle', {"sketch": sk, "center": [0, 0], "radius": 60, "construction": True, "weld": True})
    c.call('sketch_constrain', {"sketch": sk, "kind": "diameter", "entities": pcd["entities"], "value": 120})
    yield "pcd", None
    a = math.radians(30)
    h = c.call('sketch_add_circle', {"sketch": sk, "center": [60*math.cos(a), 60*math.sin(a)], "radius": 5.5})
    c.call('sketch_constrain', {"sketch": sk, "kind": "point_on", "points": h["points"], "entities": pcd["entities"]})
    c.call('sketch_constrain', {"sketch": sk, "kind": "diameter", "entities": h["entities"], "value": 11})
    yield "hole", None
    # the angle of the first hole: a construction line from the centre to it, 30 degrees from X
    ln = c.call('sketch_add_line', {"sketch": sk, "from": [0, 0], "to": [60*math.cos(a), 60*math.sin(a)], "construction": True})
    c.call('sketch_constrain', {"sketch": sk, "kind": "coincident", "points": [ln["points"][1], h["points"][0]]})
    ax = c.call('sketch_add_line', {"sketch": sk, "from": [0, 0], "to": [75, 0], "construction": True})
    c.call('sketch_constrain', {"sketch": sk, "kind": "horizontal", "entities": ax["entities"]})
    r = c.call('sketch_constrain', {"sketch": sk, "kind": "angle", "entities": [ax["entities"][0], ln["entities"][0]], "value": 30})
    yield "angle", r
    c.call('sketch_constrain', {"sketch": sk, "kind": "point_on", "points": [ax["points"][1]], "entities": o["entities"]})
    yield "axis", None
    p = c.call('sketch_pattern_circular', {"sketch": sk, "entities": h["entities"], "count": 6, "center": [0, 0]})
    yield "pattern", p
    # hold the copies: on the bolt circle, the same size, one pitch (60 mm, a sixth of the circle) apart
    prev = h["points"][0]
    for e, ctr in zip(p["entities"], p["points"]):
        c.call('sketch_constrain', {"sketch": sk, "kind": "point_on", "points": [ctr], "entities": pcd["entities"]})
        c.call('sketch_constrain', {"sketch": sk, "kind": "equal", "entities": [h["entities"][0], e]})
        r = c.call('sketch_constrain', {"sketch": sk, "kind": "distance", "points": [prev, ctr], "value": 60})
        prev = ctr
    yield "held", r

def build(c, sketch_live=None):
    """Run every step; `sketch_live(step)` is called after each sketch step (for pictures)."""
    sk = None
    for step, v in flange_sketch(c):
        if step == "sketch": sk = v
        if sketch_live: sketch_live(step, v)
    info = c.call('sketch_info', {"sketch": sk})
    yield "sketch_done", info
    e = c.call('feature_add_extrude', {"sketch_id": sk, "distance": 14, "name": "Flange"})
    yield "flange", e
    hub = c.call('sketch_new', {"plane": "XY", "name": "Hub sketch"})["sketch"]
    hc = c.call('sketch_add_circle', {"sketch": hub, "center": [0, 0], "radius": 45, "weld": True})
    c.call('sketch_constrain', {"sketch": hub, "kind": "diameter", "entities": hc["entities"], "value": 90})
    e = c.call('feature_add_extrude', {"sketch_id": hub, "distance": 60, "name": "Hub"})
    yield "hub", e
    sp = c.call('sketch_new', {"plane": "XY", "name": "Spigot sketch"})["sketch"]
    sc = c.call('sketch_add_circle', {"sketch": sp, "center": [0, 0], "radius": 50, "weld": True})
    c.call('sketch_constrain', {"sketch": sp, "kind": "diameter", "entities": sc["entities"], "value": 100})
    e = c.call('feature_add_extrude', {"sketch_id": sp, "distance": 4, "reversed": True, "name": "Spigot"})
    yield "spigot", e
    f = c.call('feature_add_fillet', {"radius": 4, "edges": [{"where": {"type": "circle", "radius": 45, "at": {"axis": "z", "value": 14}}}], "name": "Hub fillet"})
    yield "fillet", f
    bs = c.call('sketch_new', {"face": {"near": [0, 0, 60]}, "name": "Bore sketch"})["sketch"]
    bc = c.call('sketch_add_circle', {"sketch": bs, "center": [0, 0], "radius": 20, "weld": True})
    hole = c.call('feature_add_hole', {"sketch_id": bs, "diameter": 40, "hole_type": "counterbore", "cb_diameter": 62, "cb_depth": 16, "name": "Bearing seat"})
    yield "bore", hole
    rs = c.call('sketch_new', {"plane": "XZ", "name": "Rib sketch"})["sketch"]
    yield "ribsketch", rs
    ln = c.call('sketch_add_line', {"sketch": rs, "from": [45, 46], "to": [68, 14]})
    rib = c.call('feature_add_rib', {"sketch_id": rs, "thickness": 8, "name": "Rib"})
    yield "rib", rib
    pat = c.call('feature_add_pattern', {"mode": "circular", "parents": [rib["feature"]], "count1": 6, "axis": "Z", "name": "Rib pattern"})
    yield "ribs", pat
    ch = c.call('feature_add_chamfer', {"distance": 2, "edges": [{"where": {"type": "circle", "radius": 45, "at": {"axis": "z", "value": 60}}}], "name": "Top chamfer"})
    yield "chamfer", ch
    fo = c.call('feature_add_fillet', {"radius": 2, "edges": [{"where": {"type": "circle", "radius": 75}}], "name": "Rim round"})
    yield "rim", fo
