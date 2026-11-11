"""The presentation scene's documents: a copy of the housing assembly (made by build_docs.py) in
projects/present, with appearances chosen for pictures, and the frames of a turntable and of the
exploded view traced by the program (view.render_animation)."""
import os, shutil, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from offline import client, ROOT
SRC = ROOT + "/projects/housing"
P = ROOT + "/projects/present"
LOOKS = {
    "Bearing Housing.sforge": "Powder Coat, RAL 3020",
    "Base Plate.sforge": "Steel, Brushed",
    "Shaft.sforge": "Steel, Polished",
    "Bearing 6206.sforge": "Stainless, Semi-Polished",
    "Cap Screw M10x30.sforge": "Paint, Matte Black",
    "Washer M10.sforge": "Galvanised",
}
CAM = {"eye": [500, -460, 400], "target": [0, 0, 110], "up": [0, 0, 1], "fov_deg": 35}
LIGHT = {"preset": "studio"}


def documents():
    os.makedirs(P, exist_ok=True)   # traced frames already there are kept
    for f in os.listdir(SRC):
        if f in LOOKS or f == "Housing Assembly.sforge":
            shutil.copy(SRC + "/" + f, P + "/" + f)
    c = client(P)
    for f, look in LOOKS.items():
        c.call('document_open', {"path": f})
        c.call('part_set_appearance', {"appearance": look})
        c.call('document_save', {"path": f, "overwrite": True})
    return c


def eye(az_deg, dist, height, tz):
    import math
    a = math.radians(az_deg)
    return {"eye": [dist * math.cos(a), dist * math.sin(a), tz + height], "target": [0, 0, tz], "up": [0, 0, 1], "fov_deg": 35}


def animation(c):
    """A six second showcase in the Animate system: the camera swings round the assembly on an orbit
    path while the exploded view plays from assembled to fully exploded."""
    c.call('document_open', {"path": "Housing Assembly.sforge"})
    c.call('anim_delete', {"name": "Showcase"}, ok=False)
    c.call('anim_create', {"name": "Showcase", "fps": 10, "duration": 6})
    cam = {"kind": "camera"}
    # Camera keys every half second round a circle. An orbit key ("path": "orbit" in the value)
    # would be the natural way, but anim.render then refuses the camera (found 9 Nov 2026), so the
    # circle is made of short straight moves.
    for k in range(13):
        t = k * 0.5
        u = t / 6.0
        z = min(1.0, max(0.0, (t - 1.2) / 3.3))   # pull back while the parts move apart
        c.call('anim_key_set', {"animation": "Showcase", "target": cam, "time": t,
                                "value": eye(-60 + 100 * u, 430 + 190 * z, 270 + 80 * z, 45 + 125 * z)})
    ex = {"kind": "explode", "name": "Exploded"}
    c.call('anim_key_set', {"animation": "Showcase", "target": ex, "time": 2.0, "value": 0, "easing": "ease_in_out"})
    c.call('anim_key_set', {"animation": "Showcase", "target": ex, "time": 5.2, "value": 1})
    c.call('document_save', {"path": "Housing Assembly.sforge", "overwrite": True})


def render(c, w=1280, h=720, samples=4, preview=False, directory="frames/showcase"):
    c.call('document_open', {"path": "Housing Assembly.sforge"})
    return c.call('anim_render', {"animation": "Showcase", "directory": directory, "width": w, "height": h, "samples": samples,
                                  "reflections": True, "ambient_occlusion": True, "background": "white", "lighting": LIGHT,
                                  "overwrite": True, "preview": preview})


def frames(c, w=960, h=540, samples=4):
    c.call('document_open', {"path": "Housing Assembly.sforge"})
    common = {"width": w, "height": h, "samples": samples, "reflections": True, "ambient_occlusion": True,
              "background": "white", "lighting": LIGHT, "overwrite": True}
    a = c.call('view_render_animation', dict(common, kind="turntable", frames=36, view=CAM, directory="frames/turntable"))
    b = c.call('view_render_animation', dict(common, kind="explode", frames=24, view=CAM, explosion="Exploded", directory="frames/explode"))
    return a, b




def still(c, path="shot-render.png"):
    """The README still: 1600 x 900, 16 rays a pixel, studio light, the exploded view half way."""
    c.call('document_open', {"path": "Housing Assembly.sforge"})
    return c.call('view_render_realistic', {"width": 1600, "height": 900, "samples": 16, "view": eye(-35, 560, 300, 95),
                                            "background": "white", "lighting": LIGHT, "explode": {"view": "Exploded", "t": 0.45},
                                            "path": path, "overwrite": True})


if __name__ == "__main__":
    c = documents()
    animation(c)
    if "--preview" in sys.argv:
        print(render(c, 480, 270, 1, True, "frames/preview"))
    if "--render" in sys.argv:
        print(render(c))
    if "--still" in sys.argv:
        print(still(c))
    if "--frames" in sys.argv:
        print(frames(c))
    print("ok")
