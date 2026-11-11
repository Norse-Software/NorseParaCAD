import time, json
import app, ui
from sock import S
app.start('--no-home', settings={'agent_panel': True, 'show_print': True, 'dark': True})
time.sleep(3)
c = S(app.ROOT + '/run')
c.call('part_set_title', {"title": "Cover Plate"})
sk = c.call('sketch_new', {"plane": "XY", "name": "Block sketch"})["sketch"]
c.call('sketch_add_rectangle_center', {"sketch": sk, "center": [0, 0], "corner": [80, 50]})
c.call('feature_add_extrude', {"sketch_id": sk, "distance": 20, "name": "Block"})
c.call('feature_add_fillet', {"radius": 8, "edges": [{"where": {"direction": "z"}}], "name": "Corners"})
ps = c.call('sketch_new', {"face": {"near": [0, 0, 20]}, "name": "Pocket sketch"})["sketch"]
c.call('sketch_add_rectangle_center', {"sketch": ps, "center": [0, 0], "corner": [55, 32]})
c.call('sketch_add_circle', {"sketch": ps, "center": [0, 0], "radius": 14})
c.call('feature_add_extrude', {"sketch_id": ps, "distance": 8, "operation": "cut", "reversed": True, "regions": [0], "name": "Pocket"}, ok=False)
c.call('feature_add_fillet', {"radius": 6, "edges": [{"where": {"direction": "z", "length_max": 8.5, "length_min": 7.5}}], "name": "Pocket corners"}, ok=False)
hs = c.call('sketch_new', {"face": {"near": [70, 0, 20]}, "name": "Hole sketch"})["sketch"]
for x, y in [(-70, -40), (70, -40), (70, 40), (-70, 40)]:
    c.call('sketch_add_circle', {"sketch": hs, "center": [x, y], "radius": 2.5})
c.call('feature_add_hole', {"sketch_id": hs, "diameter": 5, "name": "Holes"})
c.call('part_set_material', {"material": "Aluminium 6061"}, ok=False)
c.call('part_set_appearance', {"appearance": "Aluminium, Anodised"}, ok=False)
time.sleep(1)
with ui.Burst():
    ui.move(800, 500); ui.hypr_focus(); time.sleep(0.2)
    ui.iso_fit(); ui.move(1596, 815); time.sleep(0.5)
    app.grab(app.ROOT + '/cand-agent.png')
