"""The hero recording: a bearing housing built live in the window, then its assembly exploded."""
import sys, time, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import app, ui, housing
from sock import S
from rec import Recorder
OUT = sys.argv[1] if len(sys.argv) > 1 else app.ROOT + "/hero"
os.system("rm -rf '%s'" % OUT)
app.start(app.ROOT + '/projects/new/Bearing Housing.sforge')
with ui.Burst():
    ui.click(1301, 173); time.sleep(0.3); ui.move(900, 870)
time.sleep(1.0)
s = S(app.ROOT + '/run')
r = Recorder(OUT, 15); r.start(); r.mark("start")
time.sleep(1.2)
P = {"outer": 0.55, "d_outer": 0.6, "pcd": 0.6, "hole": 0.6, "angle": 0.5, "axis": 0.3, "pattern": 0.7, "held": 1.6}
def live(step, v):
    r.mark(step)
    if step == "sketch":
        time.sleep(0.5)
        with ui.Burst():
            ui.click(130, 369, double=True); ui.move(900, 870)
        time.sleep(0.9)
    else:
        time.sleep(P.get(step, 0.4))
FP = {"flange": 0.9, "hub": 0.7, "spigot": 0.6, "fillet": 0.6, "bore": 0.8, "ribsketch": 0.1, "rib": 0.7, "ribs": 0.9, "chamfer": 0.5, "rim": 1.0}
for step, v in housing.build(s, sketch_live=live):
    r.mark(step)
    if step == "sketch_done":
        with ui.Burst():
            ui.click(1553, 107); time.sleep(0.5)
            ui.click(1444, 403); time.sleep(0.4)
            ui.move(900, 870)
        time.sleep(0.4)
        continue
    time.sleep(FP.get(step, 0.5))
    if step == "hub":
        with ui.Burst():
            ui.click(1556, 403); time.sleep(0.25); ui.click(1465, 502); ui.move(900, 870)
        time.sleep(0.8)
r.mark("orbit")
with ui.Burst():
    ui.drag(330, 505, 480, 495, which="right", steps=45, dt=0.04); ui.move(900, 870)
time.sleep(0.8)
r.mark("assembly")
s.call('document_open', {"path": app.ROOT + "/projects/housing/Housing Assembly.sforge"})
time.sleep(2.0)
r.mark("scroll")
with ui.Burst():
    ui.move(140, 600)
    for i in range(40):
        ui.sh("ydotool", "mousemove", "-w", "-x", "0", "-y", "-1"); time.sleep(0.015)
    time.sleep(0.4)
    r.mark("play")
    ui.click(247, 391); ui.move(900, 870)
time.sleep(2.8)
with ui.Burst():
    ui.move(940, 470); time.sleep(0.1)
    ui.sh("ydotool", "mousemove", "-w", "-x", "0", "-y", "1"); ui.move(900, 870)
time.sleep(0.6)
r.mark("orbit2")
with ui.Burst():
    ui.drag(330, 505, 470, 500, which="right", steps=45, dt=0.04); ui.move(900, 870)
time.sleep(2.0)
r.mark("end")
r.stop()
print(r.n, "frames", r.marks)
