"""The egui probe in the REAL desktop session (Hyprland on Wayland, the real GPU), driven with the
real mouse and keyboard through ydotool and wtype. It moves the person's pointer for about two
minutes, so it only runs when REAL_SESSION_OK=1 and puts the pointer back afterwards.

    REAL_SESSION_OK=1 python3 tools/gui_real.py <outdir>

Needs ydotoold running (YDOTOOL_SOCKET), hyprctl, wtype and grim. The checks are the same as
tools/gui-egui-input.sh makes in the nested compositor.
"""
import json
import math
import os
import subprocess
import sys
import time

OUT = sys.argv[1]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROBE = os.environ.get("PROBE", ROOT + "/target/release/norseparacad")
if os.environ.get("REAL_SESSION_OK") != "1":
    sys.exit("this moves the real pointer: set REAL_SESSION_OK=1")
os.makedirs(OUT, exist_ok=True)


def sh(*a, **k):
    return subprocess.run(a, capture_output=True, text=True, **k)


def cursor():
    x, y = sh("hyprctl", "cursorpos").stdout.strip().split(",")
    return int(x), int(y)


home = cursor()
ARG = 0.5   # ydotool's absolute numbers are half of the pixels on this desktop (measured)


def move(x, y):
    sh("ydotool", "mousemove", "-a", "-x", str(int(round(x * ARG))), "-y", str(int(round(y * ARG))))
    time.sleep(0.12)


def button(code):
    sh("ydotool", "click", code)
    time.sleep(0.1)


def click(x, y, which="left"):
    move(x, y)
    time.sleep(0.15)
    button({"left": "0xC0", "right": "0xC1", "middle": "0xC2"}[which])


def drag(x1, y1, x2, y2, which="left"):
    down, up = {"left": ("0x40", "0x80"), "right": ("0x41", "0x81"), "middle": ("0x42", "0x82")}[which]
    move(x1, y1)
    time.sleep(0.2)
    button(down)
    for k in range(1, 13):
        move(x1 + (x2 - x1) * k / 12, y1 + (y2 - y1) * k / 12)
        time.sleep(0.04)
    time.sleep(0.15)
    button(up)


def wheel(x, y, n):
    move(x, y)
    for _ in range(abs(n)):
        sh("ydotool", "mousemove", "-w", "-x", "0", "-y", str(-1 if n > 0 else 1))
        time.sleep(0.1)


def window():
    for _ in range(80):
        for c in json.loads(sh("hyprctl", "clients", "-j").stdout):
            if c.get("class") == "no.norsesoftware.norseparacad":
                return c
        time.sleep(0.25)
    raise SystemExit("the probe's window did not appear")


def run(scenario):
    d = "%s/%s" % (OUT, scenario)
    os.makedirs(d, exist_ok=True)
    out = open(d + "/stdout.txt", "w")
    # an ordinary new window: the compositor places and focuses it as it does any
    proc = subprocess.Popen([PROBE, "--examples", "--size", "1400x900", "--print-layout", "--no-spacemouse", "--active", "1", "--exit-after", "16"],
                            stdout=out, stderr=open(d + "/stderr.txt", "w"))
    win = window()
    for _ in range(100):
        if '"event":"layout"' in open(d + "/stdout.txt").read():
            break
        time.sleep(0.2)
    lay = json.loads([l for l in open(d + "/stdout.txt") if '"event":"layout"' in l][0])
    win = window()
    wx, wy = win["at"]
    vx, vy, vw, vh = lay["view_rect"]
    vx, vy = vx + wx, vy + wy
    cx, cy = vx + vw - 85, vy + 85
    time.sleep(0.5)
    if scenario == "none":
        sh("grim", "-g", "%d,%d %dx%d" % (wx, wy, win["size"][0], win["size"][1]), d + "/shot.png")
    elif scenario == "home": click(cx - 56, cy + 126)
    elif scenario == "yaw_left": click(cx - 72, cy)
    elif scenario == "cube_click": click(cx, cy)
    elif scenario == "cube_drag": drag(cx, cy, cx + 30, cy + 10)
    elif scenario == "right_drag": drag(vx + 300, vy + 200, vx + 380, vy + 230, "right")
    elif scenario == "middle_drag": drag(vx + 300, vy + 200, vx + 340, vy + 200, "middle")
    elif scenario == "wheel": wheel(vx + 400, vy + 300, 3)
    elif scenario == "key_fit":
        wheel(vx + 400, vy + 300, 3)
        time.sleep(1.0)
        click(vx + 100, vy + 100)
        time.sleep(0.4)
        sh("wtype", "-d", "40", "x")
        time.sleep(0.4)
        sh("wtype", "-d", "40", "f")
    if scenario in ("home", "yaw_left", "cube_click"):
        time.sleep(0.8)
        sh("grim", "-g", "%d,%d %dx%d" % (wx, wy, win["size"][0], win["size"][1]), d + "/shot.png")
    time.sleep(1.2)
    proc.wait(timeout=60)
    out.close()
    lines = [l for l in open(d + "/stdout.txt") if l.startswith('{"window')]
    return json.loads(lines[-1])["camera"], json.loads(lines[-1]).get("pixels_per_point"), win


try:
    results = {}
    for s in ["none", "home", "yaw_left", "cube_click", "cube_drag", "right_drag", "middle_drag", "wheel", "key_fit"]:
        results[s] = run(s)
finally:
    move(*home)


def unit(v):
    n = math.sqrt(sum(c * c for c in v))
    return [c / n for c in v]


def dot(a, b): return sum(x * y for x, y in zip(a, b))
def cross(a, b): return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def turn(v, ax, ang):
    c, s = math.cos(ang), math.sin(ang)
    k = cross(ax, v)
    d = dot(ax, v)
    return [v[i] * c + k[i] * s + ax[i] * d * (1 - c) for i in range(3)]


def close(a, b, tol=1e-6): return all(abs(x - y) < tol for x, y in zip(a, b))


bad = 0


def check(c, t):
    global bad
    print("  %s  %s" % ("ok  " if c else "FAIL", t))
    bad += 0 if c else 1


rep = {k: v[0] for k, v in results.items()}
base = rep["none"]
check(close(base["towards"], unit([1, -1, 0.8])), "the camera starts where it should")
check(close(rep["home"]["towards"], unit([1, -1, 1])), "a click on the house goes to the isometric view")
check(close(rep["yaw_left"]["towards"], turn(base["towards"], base["up"], math.radians(45))), "a click on the left arrow turns the view 45 degrees")
check(close(rep["cube_click"]["towards"], unit([1, -1, 1])), "a click on the cube goes to the facet under it")
d = rep["cube_drag"]
check(not close(d["towards"], base["towards"], 1e-4) and not any(abs(abs(x) - 1) < 1e-6 for x in d["towards"]), "a drag on the cube turns the view and does not snap")
check(not close(rep["right_drag"]["towards"], base["towards"], 1e-4), "a right-button drag turns the model like a trackball")
check(not close(rep["middle_drag"]["target"], base["target"], 1e-4), "a middle-button drag slides the view")
check(abs(rep["wheel"]["distance"] - base["distance"]) > 1e-6, "the wheel zooms")
check(rep["key_fit"]["distance"] < rep["wheel"]["distance"] - 1e-6, "a key press (f) fits the view again")
w = results["none"][2]
print("  window %s at %s, pixels per point %s" % (w["size"], w["at"], results["none"][1]))
print("real session, real mouse and keyboard: " + ("all as expected" if bad == 0 else "%d wrong" % bad))
sys.exit(1 if bad else 0)
