#!/usr/bin/env bash
# The egui probe with real pointer and keyboard events: a nested compositor with no screen gives the window
# pointer presses, drags and wheel turns through a virtual pointer (events from the compositor, not
# made up in the program), and the camera the program ends with is read from its report and checked
# against what the old program's navigation does.
#
#   tools/gui-egui-input.sh [outdir]
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
out=${1:-$(mktemp -d)}
mkdir -p "$out/labwc"
probe=${PROBE:-$PWD/target/release/norseparacad}
ptr=$PWD/spikes/gui-env/target/debug/pointer
[ -x "$probe" ] && [ -x "$ptr" ] || { echo "build sf-gui (release) and spikes/gui-env first" >&2; exit 1; }
W=1280; H=720
cat > "$out/labwc/rc.xml" <<'XML'
<?xml version="1.0"?>
<labwc_config>
  <windowRules>
    <windowRule identifier="*"><serverDecoration>no</serverDecoration></windowRule>
  </windowRules>
</labwc_config>
XML
cat > "$out/inside.sh" <<INSIDE
#!/bin/bash
sleep 1
for scenario in none home yaw_left cube_click cube_drag right_drag middle_drag wheel key_fit; do
  d="$out/\$scenario"; mkdir -p "\$d"
  $probe ${PROBE_ARGS:-} --examples --size ${W}x${H} --print-layout --no-spacemouse --active 1 --exit-after 14 > "\$d/stdout.txt" 2> "\$d/stderr.txt" &
  pid=\$!
  for i in \$(seq 1 100); do grep -q '"event":"layout"' "\$d/stdout.txt" 2>/dev/null && break; sleep 0.2; done
  sleep 0.5
  python3 - "\$d" "$ptr" $W $H "\$scenario" <<'PY'
import json, subprocess, sys, time
d, ptr, W, H, scenario = sys.argv[1:6]
lay = json.loads([l for l in open(d + "/stdout.txt") if '"event":"layout"' in l][0])
vx, vy, vw, vh = lay["view_rect"]
cx, cy = vx + vw - 85, vy + 85          # the middle of the cube
def p(*a): subprocess.run([ptr, W, H, *map(str, a)], check=True)
if scenario == "home": p("click", cx - 56, cy + 126)
elif scenario == "yaw_left": p("click", cx - 72, cy)
elif scenario == "cube_click": p("click", cx, cy)
elif scenario == "cube_drag": p("drag", cx, cy, cx + 30, cy + 10)
elif scenario == "right_drag": p("drag", vx + 300, vy + 200, vx + 380, vy + 230, "right")
elif scenario == "middle_drag": p("drag", vx + 300, vy + 200, vx + 340, vy + 200, "middle")
elif scenario == "wheel": p("scroll", vx + 400, vy + 300, 3)
elif scenario == "key_fit":
    p("scroll", vx + 400, vy + 300, 3); time.sleep(1.0)
    p("click", vx + 100, vy + 100); time.sleep(0.5)
    subprocess.run(["wtype", "-d", "40", "x"], check=True); time.sleep(0.5)   # the first key a new keyboard sends can be lost
    subprocess.run(["wtype", "-d", "40", "f"], check=True)
time.sleep(1.0)
PY
  wait \$pid
done
labwc --exit
INSIDE
chmod +x "$out/inside.sh"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman timeout 300 labwc -C "$out/labwc" -s "$out/inside.sh" > "$out/labwc.log" 2>&1
echo "compositor exit $?"
python3 - "$out" <<'PY'
import json, math, sys
out = sys.argv[1]
def rep(name):
    lines = [l for l in open("%s/%s/stdout.txt" % (out, name)) if l.startswith('{"window')]
    return json.loads(lines[-1])["camera"]
def unit(v): n = math.sqrt(sum(c * c for c in v)); return [c / n for c in v]
def dot(a, b): return sum(x * y for x, y in zip(a, b))
def cross(a, b): return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
def turn(v, ax, ang):
    c, s = math.cos(ang), math.sin(ang); k = cross(ax, v); d = dot(ax, v)
    return [v[i]*c + k[i]*s + ax[i]*d*(1-c) for i in range(3)]
def close(a, b, tol=1e-6): return all(abs(x - y) < tol for x, y in zip(a, b))
bad = 0
def check(c, t):
    global bad
    print("  %s  %s" % ("ok  " if c else "FAIL", t)); bad += 0 if c else 1
base = rep("none")
check(close(base["towards"], unit([1, -1, 0.8])), "the camera starts where it should: %s" % [round(x, 3) for x in base["towards"]])
iso = unit([1, -1, 1])
check(close(rep("home")["towards"], iso), "a real click on the house goes to the isometric view")
want = turn(base["towards"], base["up"], math.radians(45))
check(close(rep("yaw_left")["towards"], want), "a real click on the left arrow turns the view 45 degrees about its up")
c = rep("cube_click")["towards"]
check(close(c, iso),
      "a real click on the cube went to a facet: %s" % [round(x, 3) for x in c])
check(not close(c, base["towards"]), "...and the view moved")
d = rep("cube_drag")
check(not close(d["towards"], base["towards"], 1e-4), "a real drag on the cube turns the view")
check(not any(abs(abs(x) - 1) < 1e-6 for x in d["towards"]), "...and it does not snap to a facet when let go")
check(abs(d["distance"] - base["distance"]) < 1e-9, "...without changing the distance")
r = rep("right_drag")
check(not close(r["towards"], base["towards"], 1e-4), "a real right-button drag turns the model like a trackball")
m = rep("middle_drag")
check(not close(m["target"], base["target"], 1e-4) and close(m["towards"], base["towards"]), "a real middle-button drag slides the view")
w = rep("wheel")
check(abs(w["distance"] - base["distance"]) > 1e-6, "a real wheel turn zooms (%.1f -> %.1f)" % (base["distance"], w["distance"]))
k = rep("key_fit")
check(k["distance"] < w["distance"] - 1e-6 and abs(k["distance"] - base["distance"]) < 0.5 * base["distance"], "a real key press (f) after the wheel fits the view again (%.1f)" % k["distance"])
print("real pointer and keyboard events: " + ("all as expected" if bad == 0 else "%d wrong" % bad))
sys.exit(1 if bad else 0)
PY
