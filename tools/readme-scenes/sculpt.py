"""A tool handle sculpted on a cylinder frame: finger grooves, a palm swell, a flared guard and grip dimples."""
def build(c):
    c.call('part_new', {"title": "Sculpted handle"})
    c.call('sculpt_create', {"name": "Handle", "shape": "cylinder", "radius": 16, "height": 120, "resolution": 64})
    c.call('sculpt_layer_add', {"name": "Form", "mode": "keep_proportions"})
    c.call('sculpt_layer_add', {"name": "Grip", "mode": "keep_depth"})
    # a palm swell on the back and a waist under the guard
    c.call('sculpt_stroke', {"layer": "Form", "centre": [0.5, 0.45, 1], "radius": 45, "depth": 5, "brush": {"kind": "inflate"}})
    # a flared guard at the top and a knob at the bottom, all the way round
    c.call('sculpt_stroke', {"layer": "Form", "centre": [0.0, 0.97, 1], "radius": 9, "depth": 4.5, "symmetry": {"radial": 24}})
    c.call('sculpt_stroke', {"layer": "Form", "centre": [0.0, 0.04, 1], "radius": 8, "depth": 3, "symmetry": {"radial": 24}})
    # four finger grooves on the front
    for h in [0.3, 0.46, 0.62, 0.78]:
        c.call('sculpt_stroke', {"layer": "Form", "centre": [0.0, h, 1], "radius": 11, "depth": -3})
    # small grip dimples on the back
    for h in [0.2, 0.3, 0.4, 0.5, 0.6, 0.7]:
        c.call('sculpt_stroke', {"layer": "Grip", "centre": [0.5, h, 1], "radius": 3.5, "depth": -0.8, "symmetry": {"radial": 6}})
