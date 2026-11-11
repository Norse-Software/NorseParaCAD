"""The presentation recording: the housing assembly (present.py) in the window, the View tab, the
Render window set to 1280 x 720, a white background and studio light, and a picture traced.

`presentscene.py [out-dir]`; DEBUG=1 saves a picture after every step (dbg-*.png in the scene root).
The GIF (cut_present.py) follows this with the frames present.py --frames traced."""
import sys, time, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import app, ui
from rec import Recorder
OUT = sys.argv[1] if len(sys.argv) > 1 else app.ROOT + "/presentrec"
DEBUG = os.environ.get("DEBUG") == "1"
os.system("rm -rf '%s'" % OUT)
app.start(app.ROOT + '/projects/present/Housing Assembly.sforge',
          settings={"agent_panel": False, "show_print": True, "dark": True})
app.guard()
r = Recorder(OUT, 15)
n = [0]
def step(name, wait):
    r.mark(name)
    time.sleep(wait)
    if DEBUG:
        n[0] += 1; app.grab("%s/dbg-%02d-%s.png" % (app.ROOT, n[0], name))
def click(x, y, pause=0.5):
    with ui.Burst():
        ui.click(x, y); time.sleep(0.05)
    time.sleep(pause)

with ui.Burst():
    ui.move(900, 500); time.sleep(0.3); ui.move(900, 870)
time.sleep(1.0)
r.start(); step("start", 1.5)
app.tab(288, 42); step("view", 0.8)
click(447, 95); step("window", 1.2)              # Render
# the window opens where there is room: find its title (246 is where the clicks below were measured)
top = app.find_row("render-title.png", 1298, y0=30, y1=600)
if top is None: raise SystemExit("the Render window is not in view")
dy = top - 246
click(1272, 283 + dy); click(1255, 363 + dy)     # Size: 1280 x 720
click(1272, 358 + dy); click(1255, 412 + dy)     # Background: White
click(1248, 436 + dy); click(1232, 490 + dy); step("set", 1.0)   # Lighting: Studio
click(1168, 468 + dy); step("render", 1.5)       # Render
r.rate(2); r.mark("wait")                         # the tracing takes a while: two frames a second meanwhile
for _ in range(400):                              # until the picture is back: the window grows and moves up
    time.sleep(0.5)
    now = app.find_row("render-title.png", 1298, y0=30, y1=600)
    if now is not None and now < top - 40: break
r.rate(15); step("picture", 3.0)
step("end", 0.3)
r.stop()
print(r.n, "frames", r.marks)
