import json, base64
from offline import client, ROOT
c = client(ROOT + "/projects/housing")
def A(t, a, ok=False):
    r = c.call(t, a, ok=ok); print(t, json.dumps(r)[:150]); return r
c.call("drawing_new", {"title": "Bearing Housing", "standard": "ISO", "size": "A3"})
F = "Bearing Housing.sforge"
A("drawing_add_view", {"kind": "base", "file": F, "orientation": "front", "scale": 1, "at": [110, 232], "display": "hidden", "name": "Front"})
A("drawing_add_view", {"kind": "projected", "parent": "Front", "side": "below", "at": [110, 105], "display": "visible", "name": "Plan"})
A("drawing_add_view", {"kind": "base", "file": F, "orientation": "iso", "scale": 0.8, "at": [312, 200], "display": "visible", "name": "Iso"})
# front
A("drawing_add_dimension", {"view": "Front", "kind": "linear", "points": [{"at": [-50, -32]}, {"at": [-45, 32]}], "offset": [-38, 0], "reach": 0.5})
A("drawing_add_dimension", {"view": "Front", "kind": "linear", "points": [{"at": [75, -28]}, {"at": [75, -14]}], "offset": [14, 0], "reach": 0.5})
A("drawing_add_dimension", {"view": "Front", "kind": "linear", "points": [{"model": [-45, 0, 60]}, {"model": [45, 0, 60]}], "prefix": "Ø", "offset": [0, 18]})
d62 = A("drawing_add_dimension", {"view": "Front", "kind": "linear", "points": [{"model": [-31, 0, 44]}, {"model": [31, 0, 44]}], "prefix": "Ø", "fit": "H7", "offset": [0, 8]})
A("drawing_add_datum", {"view": "Front", "at": [65, -25], "letter": "A", "offset": [0, -12]})
A("drawing_add_gdt_frame", {"view": "Front", "attach": d62.get("annotation"), "symbol": "perpendicularity", "zone": 0.02, "datums": ["A"]})
A("drawing_add_surface_texture", {"view": "Front", "at": [38, 32], "ra": 3.2})
# plan
A("drawing_auto_centremarks", {"view": "Plan"})
A("drawing_add_dimension", {"view": "Plan", "kind": "diameter", "points": [{"at": [0, 0]}, {"at": [53.033, -53.033]}], "offset": [30, 0]})
A("drawing_add_dimension", {"view": "Plan", "kind": "diameter", "points": [{"at": [0, 0]}, {"at": [-14.142, -14.142]}], "fit": "H7", "offset": [-55, -45]})
hn = A("drawing_add_hole_note", {"view": "Plan", "at": [57.46, 30], "text": "6x Ø11 THRU", "offset": [25, 18]})
A("drawing_add_gdt_frame", {"view": "Plan", "attach": hn.get("annotation"), "symbol": "position", "zone": 0.2, "diameter": True, "datums": ["A"]})
for k, v in {"Drawing.Author": "Demo", "Drawing.Company": "Example Works", "Drawing.Date": "2026-11-09", "Model.PartNumber": "BH-0150"}.items():
    A("drawing_set_field", {"name": k, "value": v})
v = c.req("tools/call", {"name": "drawing_render", "arguments": {}})
for b in v["result"]["content"]:
    if b["type"] == "image": open("drw4.png", "wb").write(base64.b64decode(b["data"]))
A("document_save", {"path": "Housing Drawing.sforge", "overwrite": True})
