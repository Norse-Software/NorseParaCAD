"""The print preparation recording: the camera mount arm on the build plate, the print check, tree
supports suggested from the sidebar, a second filament for the foot, the check again, and the layer
preview slider run from the plate to the top.

Run `build_extra.py` first. `printscene.py [out-dir]`; with DEBUG=1 a picture is saved after every step
(`dbg-*.png` in the scene root), which is how the coordinates below were found."""
import sys, time, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import app, ui
from sock import S
from rec import Recorder
OUT = sys.argv[1] if len(sys.argv) > 1 else app.ROOT + "/printrec"
DEBUG = os.environ.get("DEBUG") == "1"
os.system("rm -rf '%s'" % OUT)
app.start(app.ROOT + '/projects/printarm/Camera Mount Arm.sforge',
          settings={"agent_panel": False, "show_print": True, "dark": True})
app.guard()
s = S(app.ROOT + '/run')
r = Recorder(OUT, 15)
n = [0]
def step(name, wait):
    r.mark(name)
    time.sleep(wait)
    if DEBUG:
        n[0] += 1; app.grab("%s/dbg-%02d-%s.png" % (app.ROOT, n[0], name))
def click(x, y):
    with ui.Burst():
        ui.click(x, y); time.sleep(0.05)
def wheel(x, y, k):
    # a few ticks per burst, so the pointer is never away from the person's screen for long
    # (a window opened elsewhere while the pointer is on the scene output lands there)
    left = k
    while left:
        part = max(-4, min(4, left))
        with ui.Burst():
            ui.wheel(x, y, part)
        left -= part
        time.sleep(0.05)
def drag(x1, y1, x2, y2, which="left", steps=24, dt=0.03):
    with ui.Burst():
        ui.drag(x1, y1, x2, y2, which=which, steps=steps, dt=dt)

with ui.Burst():
    ui.move(900, 500); time.sleep(0.3); ui.move(900, 870)
time.sleep(1.0)
r.start(); step("start", 1.2)
app.tab(527, 42); step("print", 2.0)                  # the Print tab: bed, build volume, the part on the plate
wheel(990, 585, 12); step("zoom", 1.0)
click(354, 107); step("check1", 2.6)                  # Print Check: overhang under the arm and the pad
click(192, 95); time.sleep(0.4)                        # Supports: the Support tab of the sidebar
click(208, 314); step("overhang", 1.6)                # Show overhang
click(208, 483); time.sleep(0.3)                       # Tree support on
click(95, 781); step("suggest", 3.5)                  # Suggest supports
for sp in s.call('print_support_list', {})["supports"]:
    s.call('print_support_set', {"id": sp["id"], "slot": 3})
step("blue", 1.2)
s.call('print_region_add', {"mode": "height", "from": 0, "to": 6, "slot": 2, "name": "Foot"})
step("colour", 2.0)
drag(1150, 520, 1070, 520, which="right", steps=40, dt=0.04); step("orbit", 0.8)
click(354, 107); step("check2", 2.6)                  # Print Check again
def seek(template, x):
    """Scroll the sidebar down until the label is in view; its row."""
    for _ in range(25):
        y = app.find_row(template, x)
        if y is not None and y < 832: return y
        wheel(170, 500, -4); time.sleep(0.3)
    raise SystemExit("not found in the sidebar: " + template)
click(54, seek("layers.png", 33)); time.sleep(0.6)     # open the Layers section
click(42, seek("layer-preview.png", 50)); step("layers", 1.5)   # Layer preview on
drag(1551, 342, 1551, 760, steps=20, dt=0.03); step("bottom", 1.0)
drag(1551, 760, 1551, 342, steps=60, dt=0.04); step("top", 1.5)
step("end", 0.5)
r.stop()
print(r.n, "frames", r.marks)
