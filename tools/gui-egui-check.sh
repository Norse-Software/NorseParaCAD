#!/usr/bin/env bash
# The egui probe's checks, all of them, in a nested compositor with no screen: the panels through
# the test harness and the accessibility tree, then the real window on Wayland at three scales and on
# XWayland, with pointer, wheel, drag of a panel, text typed with æøå, and the time at rest.
#
#   tools/gui-egui-check.sh
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
fail=0
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
ok()  { printf '  ok    %s\n' "$*"; }
bad() { printf '  FAIL  %s\n' "$*"; fail=1; }

echo "build"
(cargo build --release -p sf-gui 2>&1 | tail -1 && cargo test -p sf-gui --no-run 2>&1 | tail -1) || { bad "does not build"; exit 1; }
export PROBE=$PWD/target/release/norseparacad

echo "panels, accessibility tree, keyboard, text, shortcuts, menus (egui_kittest)"
(cargo test -p sf-gui > "$out/kittest.txt" 2>&1)
if ! grep -q "FAILED" "$out/kittest.txt" && [ "$(grep -c "test result: ok" "$out/kittest.txt")" -ge 10 ]; then ok "the harness tests (panels, sizes, icons, editions, the view cube, the SpaceMouse, the buttons, settings, sketches, features and the shared session)"; else bad "harness tests"; tail -20 "$out/kittest.txt"; fi

report() { tail -1 "$1/stdout.txt"; }
check() { python3 - "$@" <<'PY'
import json, sys
kind, d, scale = sys.argv[1], sys.argv[2], float(sys.argv[3])
lines = [l for l in open(d + "/stdout.txt") if l.startswith("{")]
created = json.loads(lines[0]); rep = json.loads(lines[-1])
text = open(d + "/stdout.txt").read()
ok = True
def say(c, t):
    global ok
    print("  %s  %s" % ("ok  " if c else "FAIL", t)); ok = ok and c
if kind in ("wayland", "x11"):
    say(created["platform"] == kind, "the window is on %s (%s)" % (kind, created["adapter"]))
    say(abs(created["pixels_per_point"] - scale) < 1e-6, "pixels per point %.2f" % created["pixels_per_point"])
if kind == "wayland":
    say("hover: hovered Some(" in text and "selected Some(" in text, "the pointer hovers a body and a click selects it")
    say("orbited:" in text and "zoomed:" in text, "drag orbits and the wheel zooms")
    say(rep["picks"] > 0 and rep["last_pick_ms"] < 16, "a pick takes %.1f ms (software Vulkan)" % rep["last_pick_ms"])
if kind == "idle":
    w = rep["window_after_start"]
    say(w is not None and w["cpu_percent"] < 1.0, "at rest: %.2f%% CPU over %.0f s, %d frames" % (w["cpu_percent"], w["seconds"], w["frames"]))
sys.exit(0 if ok else 1)
PY
}
run() { # name scale platform seconds args...
    local name=$1 scale=$2 plat=$3 secs=$4; shift 4
    bash tools/gui-egui-run.sh "$out/$name" "$scale" "$plat" "$secs" "$@" >/dev/null
}

for s in 1 1.25 1.5; do
    echo "Wayland, scale $s"
    run w$s $s wayland 6 --scenario demo --exit-after 9
    check wayland "$out/w$s" $s || fail=1
done
echo "no Wayland to talk to: XWayland"
run x11 1 x11 4 --exit-after 6
check x11 "$out/x11" 1 || fail=1
echo "at rest"
run idle 1 wayland 4 --exit-after 25
check idle "$out/idle" 1 || fail=1

echo "a panel dragged into another"
run drag 1 wayland 6 --scenario drag --exit-after 8
if grep -q "^dragged:" "$out/drag/stdout.txt" && [ -s "$out/drag/shot.png" ]; then ok "the drag ran (look at the picture to see the panel: not checked by machine)"; else bad "drag"; fi

echo "text with æ, ø and å typed with wtype into the comment field"
WTYPE_TEXT="Bøtte, Åse og Ærlig: æøå ÆØÅ 1 234,5 mm" run text 1 wayland 6 --scenario text --exit-after 8
python3 - "$out/text/stdout.txt" <<'PY' || fail=1
import json, sys
rep = json.loads([l for l in open(sys.argv[1]) if l.startswith("{")][-1])
want = "Bøtte, Åse og Ærlig: æøå ÆØÅ 1 234,5 mm"
good = rep["comment"] == want
print("  %s  the field holds %r" % ("ok  " if good else "FAIL", rep["comment"]))
sys.exit(0 if good else 1)
PY

echo "the highlight round a ribbon button takes in its text, and the interface at 200%"
run plain 1 wayland 5 --active 1 --exit-after 7 --size 1280x720
run hover 1 wayland 5 --scenario hover --active 1 --exit-after 7 --size 1280x720
run big 1 wayland 5 --ui-scale 2 --active 1 --exit-after 7 --size 1280x720
python3 - "$out" <<'PY' || fail=1
import json, sys
sys.path.insert(0, "tools")
import gui_png
o = sys.argv[1]
plain, hover = gui_png.load(o + "/plain/shot.png"), gui_png.load(o + "/hover/shot.png")
bad = 0
def check(c, t):
    global bad
    print("  %s  %s" % ("ok  " if c else "FAIL", t)); bad += 0 if c else 1
# the Extrude button: icon above, text under it. The strip under the text, inside the button, is what
# the highlight must reach for it to take the text in.
under = (82, 138, 122, 146)
outside = (140, 100, 150, 140)
check(gui_png.distance(gui_png.mean_colour(plain, *under), gui_png.mean_colour(hover, *under)) > 12,
      "hovering the button changes the colour under its text (the highlight takes the text in)")
check(gui_png.distance(gui_png.mean_colour(plain, *outside), gui_png.mean_colour(hover, *outside)) < 3,
      "and nothing beside the button changes")
rep = json.loads([l for l in open(o + "/big/stdout.txt") if l.startswith('{"window')][-1])
check(abs(rep["pixels_per_point"] - 2.0) < 1e-6, "at 200%% the window draws at %.2f pixels to the point" % rep["pixels_per_point"])
sys.exit(1 if bad else 0)
PY

echo "real pointer and keyboard events from the compositor (tools/gui-egui-input.sh)"
bash tools/gui-egui-input.sh "$out/input" | tail -14 || fail=1

echo "the AppDir (tools/appdir-check.sh)"
bash tools/appdir-check.sh "$out/appdir" || fail=1

echo "a session shared with an agent over the socket (tools/gui-egui-live.sh)"
bash tools/gui-egui-live.sh "$out/live" || fail=1

echo
[ "$fail" = 0 ] && echo "the probe passes its checks" || echo "something failed (see FAIL)"
exit "$fail"
