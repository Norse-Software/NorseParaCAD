"""Reduce oracle/cube_geometry.json (large, local only: `bash oracle/run_gl.sh
oracle/export_navigation.py --geometry`) to oracle/cube_picks.json, which is committed.

    python3 -I oracle/reduce_cube_picks.py
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
d = json.load(open(os.path.join(HERE, "cube_geometry.json")))
names = sorted({h[2] for s in d["surveys"] for h in s["hits"]})
idx = {n: i for i, n in enumerate(names)}
alpha = "abcdefghijklmnopqrstuvwxyz"
out = {"note": "The old program's cube: which facet it picks under each pixel, from cube_geometry.json "
               "(export_navigation.py --geometry), every third pixel of the surveys taken a pixel apart and "
               "every pixel of the others (two apart). Rows run top to bottom from 80 above the survey's "
               "origin, a letter for a facet (the order of `facets`) and . for none.",
       "facets": names, "view": d["view"], "surveys": []}
for s in d["surveys"]:
    step = s["step"]
    k = 3 if step == 1 else 1
    hits = {(h[0], h[1]): h[2] for h in s["hits"]}
    cx, cy = int(s["centre"][0]), int(s["centre"][1])
    st = step * k
    rows = []
    for y in range(-80, 81, st):
        rows.append("".join(alpha[idx[hits[(x, y)]]] if (x, y) in hits else "."
                            for x in range(-80, 81, st)))
    out["surveys"].append({"tag": s["tag"], "origin": [cx, cy], "step": st, "toward": s["state"]["toward"],
                           "up": s["state"]["up"], "rows": rows})
json.dump(out, open(os.path.join(HERE, "cube_picks.json"), "w"), separators=(",", ":"))
