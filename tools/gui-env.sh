#!/usr/bin/env bash
# What the GUI spike stands on: is there a Vulkan adapter (real and software), can a window be made
# on Wayland with fractional scale and on XWayland, can it be photographed and given keys, mouse
# and text, all in a nested compositor with no screen. Says what is missing and exits 1 if
# something the spike needs is.
#
#   tools/gui-env.sh            everything
#   tools/gui-env.sh --quick    only the tools and the adapters
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
spike=spikes/gui-env
bin=$PWD/$spike/target/debug
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
fail=0
ok()   { printf '  ok    %s\n' "$*"; }
bad()  { printf '  FAIL  %s\n' "$*"; fail=1; }
note() { printf '  --    %s\n' "$*"; }

echo "tools"
for t in labwc wtype grim vulkaninfo Xwayland python3; do
    if command -v "$t" >/dev/null; then ok "$t"; else bad "$t is missing"; fi
done
command -v ydotool >/dev/null && note "ydotool is there and must not be used: it types into the real session"
for t in weston sway cage wlrctl; do command -v "$t" >/dev/null || note "$t is not installed (not needed)"; done

echo "the spike's own probes"
(cd "$spike" && cargo build --quiet --bins 2>&1 | tail -5) || { bad "gui-env did not build"; exit 1; }
ok "gui-env builds (wgpu, winit, wayland-client)"

echo "vulkan"
adapters=$("$bin/adapters" --json 2>/dev/null || echo '[]')
python3 - "$adapters" <<'PY' || fail=1
import json, sys
a = json.loads(sys.argv[1])
if not a:
    print("  FAIL  wgpu finds no Vulkan adapter"); sys.exit(1)
for x in a:
    print("  %s  %s [%s] driver %s" % ("ok  " if x["draws"] else "FAIL", x["name"], x["type"], x["driver"]))
if not any(x["type"] == "Cpu" and x["draws"] for x in a):
    print("  FAIL  no software adapter (lavapipe) that draws: tests without a GPU cannot run"); sys.exit(1)
if not any(x["type"] in ("DiscreteGpu", "IntegratedGpu") and x["draws"] for x in a):
    print("  --    no real GPU adapter that draws: only the software one can be measured")
PY

[ "${1:-}" = "--quick" ] && exit "$fail"

echo "a window in a nested compositor"
cat > "$out/inside.sh" <<'INSIDE'
#!/bin/bash
b=$BIN; o=$OUT
sleep 1
env -u WAYLAND_DISPLAY "$b/outputctl" globals > "$o/globals.txt" 2>&1 || true
"$b/outputctl" globals > "$o/globals.txt" 2>&1
# wayland, scale 1, keys and a photograph
"$b/window" --seconds 5 --size 400x300 > "$o/w1.jsonl" 2>"$o/w1.err" &
sleep 2.5
wtype -d 40 "hq" 2> "$o/wtype.err"
sleep 0.5
grim -t ppm "$o/shot.ppm" 2> "$o/grim.err"
wait
# fractional scales
for s in 1.25 1.5; do
    "$b/outputctl" scale $s > "$o/set-$s.txt" 2>&1
    sleep 0.5
    "$b/window" --seconds 2 --size 400x300 > "$o/w-$s.jsonl" 2>"$o/w-$s.err"
done
# the way in when Wayland is not there
env -u WAYLAND_DISPLAY "$b/window" --seconds 2 > "$o/x11.jsonl" 2>"$o/x11.err"
echo "$DISPLAY" > "$o/display.txt"
labwc --exit
INSIDE
chmod +x "$out/inside.sh"
BIN=$bin OUT=$out WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    timeout 90 labwc -s "$out/inside.sh" >"$out/labwc.log" 2>&1
python3 - "$out" <<'PY' || fail=1
import json, os, sys
o = sys.argv[1]
def events(name):
    p = os.path.join(o, name)
    if not os.path.exists(p):
        return []
    return [json.loads(l) for l in open(p) if l.startswith("{")]
bad = 0
def check(cond, text):
    global bad
    print("  %s  %s" % ("ok  " if cond else "FAIL", text))
    bad += 0 if cond else 1
g = open(os.path.join(o, "globals.txt")).read() if os.path.exists(os.path.join(o, "globals.txt")) else ""
for proto in ("wp_fractional_scale_manager_v1", "wp_viewporter", "zwlr_virtual_pointer_manager_v1",
              "zwp_virtual_keyboard_manager_v1", "zwlr_screencopy_manager_v1", "zwp_text_input_manager_v3"):
    check(proto in g, "the nested compositor offers " + proto)
w = events("w1.jsonl")
created = next((e for e in w if e["event"] == "created"), None)
check(created is not None and created["platform"] == "wayland", "the window is on Wayland")
keys = "".join(e["key"] for e in w if e["event"] == "key" and e["state"] == "down")
check("q" in keys, "keys sent with wtype arrive (got %r)" % keys)
# the photograph: the window's colour is somewhere in it
try:
    data = open(os.path.join(o, "shot.ppm"), "rb").read()
    head = data.split(b"\n", 3)
    width, height = map(int, head[1].split())
    px = head[3]
    hits = sum(1 for i in range(0, len(px) - 2, 3 * 7)
               if abs(px[i] - 231) <= 3 and abs(px[i + 1] - 124) <= 3 and abs(px[i + 2] - 89) <= 3)
    check(hits > 200, "grim photographs the window: %dx%d, %d sampled pixels of its colour" % (width, height, hits))
except Exception as e:
    check(False, "grim photograph unreadable: %s" % e)
for s in ("1.25", "1.5"):
    e = events("w-%s.jsonl" % s)
    got = next((x["scale"] for x in e if x["event"] == "scale"), None)
    check(got is not None and abs(got - float(s)) < 1e-9, "the window is given scale %s (got %s)" % (s, got))
x = events("x11.jsonl")
c = next((e for e in x if e["event"] == "created"), None)
check(c is not None and c["platform"] == "x11", "with no Wayland to talk to it is on X11 (XWayland)")
sys.exit(1 if bad else 0)
PY
echo
[ "$fail" = 0 ] && echo "the spike can stand here" || echo "something the spike needs is missing (see FAIL)"
exit "$fail"
