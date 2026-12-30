#!/usr/bin/env bash
# The live probe in a nested compositor: the window holds a session, an agent (a script) comes in over
# the socket and works in it, and the window is photographed before and after each thing it does.
#
#   tools/gui-egui-live.sh [outdir]       (pictures are left in outdir, or in a temporary folder)
#
# Shows: the agent's change in the view within a second, in the same undo stack as the person's; a
# request waiting for the person with the banner and the buttons; the person allowing it; and stop.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
out=${1:-$(mktemp -d)}
mkdir -p "$out"
# a socket's path must be short, and the output folder may not be
run=$(mktemp -d /tmp/sfrun.XXXXXX)
probe=${PROBE:-$PWD/target/release/norseparacad}
ctl=$PWD/spikes/gui-env/target/debug/outputctl
agent=$PWD/crates/sf-gui/agent.py
fail=0
ok()  { printf '  ok    %s\n' "$*"; }
bad() { printf '  FAIL  %s\n' "$*"; fail=1; }
cat > "$out/inside.sh" <<INSIDE
#!/bin/bash
sleep 1
$ctl scale 1 > /dev/null 2>&1
sleep 0.5
$probe --live --plate --run-dir "$run" --level destructive --exit-after 26 \
    --hook 13:approve --hook 20:stop > "$out/app.txt" 2> "$out/app.err" &
pid=\$!
sleep 5
grim -t png "$out/a-before.png"
# 1. the agent writes a rule and changes the width: no asking, the level lets changes through
python3 $agent "$run" '[["rule_add", {"name": "Proportions", "source": "params.height = params.width * 0.5;", "on_rebuild": true}], ["param_set", {"name": "width", "expression": 100}]]' > "$out/agent1.txt"
sleep 1.5
grim -t png "$out/b-after-agent.png"
# 2. a request that asks: the level asks for removals, and the agent tries to remove a parameter
python3 $agent "$run" '[["param_remove", {"name": "height"}]]' > "$out/agent2.txt" &
agentpid=\$!
sleep 3
grim -t png "$out/c-waiting.png"
wait \$agentpid
sleep 1
grim -t png "$out/d-after-approval.png"
# 3. the person allows it (a hook stands in for the click), then another waits and the person presses stop
python3 $agent "$run" '[["param_remove", {"name": "width"}]]' > "$out/agent3.txt" &
agentpid=\$!
wait \$agentpid
sleep 1
grim -t png "$out/e-after-stop.png"
wait \$pid
labwc --exit
INSIDE
chmod +x "$out/inside.sh"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    timeout 150 labwc -s "$out/inside.sh" > "$out/labwc.log" 2>&1
echo "output in $out"
python3 - "$out" <<'PY' || fail=1
import json, sys, zlib, struct
o = sys.argv[1]
bad = 0
def check(c, t):
    global bad
    print("  %s  %s" % ("ok  " if c else "FAIL", t)); bad += 0 if c else 1
def lines(name):
    return [json.loads(l) for l in open(o + "/" + name) if l.startswith("{")]
a1, a2, a3 = lines("agent1.txt"), lines("agent2.txt"), lines("agent3.txt")
app = [e for e in lines("app.txt") if "event" in e]
check(len(a1) == 2 and all(r["ok"] for r in a1), "the agent wrote a rule and changed the width, and was not asked (level: only removals ask)")
width_reply = a1[1]["replied_ms"]
scene = next((e for e in app if e["event"] == "scene" and e["unix_ms"] >= a1[1]["started_ms"]), None)
drawn = next((e for e in app if e["event"] == "drawn" and e["unix_ms"] >= a1[1]["started_ms"]), None)
check(scene is not None and drawn is not None, "the window got a new scene and drew it")
if scene and drawn:
    late = drawn["unix_ms"] - width_reply
    check(late < 1000, "the new picture was handed to the card %d ms after the agent's answer (must be under 1000)" % late)
cmds = [e for e in app if e["event"] == "command"]
check(any(e["origin"].startswith("agent#") and e["command"] == "param.set" for e in cmds), "the window was told who changed the width")
check(a2[0]["ok"] and a2[0]["replied_ms"] - a2[0]["started_ms"] > 3000, "a removal waited for the person (%d ms) and went through when allowed" % (a2[0]["replied_ms"] - a2[0]["started_ms"]))
check(a3[0].get("code") == "refused_by_person", "stop refused what was waiting")

def png(path):
    d = open(path, "rb").read(); pos = 8; idat = b""
    while pos < len(d):
        n, t = struct.unpack(">I4s", d[pos:pos + 8]); body = d[pos + 8:pos + 8 + n]; pos += 12 + n
        if t == b"IHDR": w, h, bd, ct = struct.unpack(">IIBB", body[:10])
        if t == b"IDAT": idat += body
    raw = zlib.decompress(idat); bpp = 4 if ct == 6 else 3; stride = w * bpp
    rows = []; prev = bytearray(stride); i = 0
    for y in range(h):
        f = raw[i]; i += 1; line = bytearray(raw[i:i + stride]); i += stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0; b = prev[x]; c = prev[x - bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + ((a + b) >> 1)) & 255
            elif f == 4:
                pa = abs(b - c); pb = abs(a - c); pc = abs(a + b - 2 * c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else (b if pb <= pc else c))) & 255
        rows.append(line); prev = line
    return w, h, bpp, rows
def region(path, x0, y0, x1, y1):
    w, h, bpp, rows = png(path)
    return [bytes(rows[y][x0 * bpp:x1 * bpp]) for y in range(y0, y1)]
before = region(o + "/a-before.png", 200, 250, 940, 680)
after = region(o + "/b-after-agent.png", 200, 250, 940, 680)
same = sum(1 for p, q in zip(before, after) if p == q)
check(same < len(before), "the picture of the view is not the same before and after the agent's change (%d of %d rows equal)" % (same, len(before)))
def orange(path):
    w, h, bpp, rows = png(path)
    n = 0
    for y in range(28, 50):
        for x in range(0, 600):
            p = rows[y][x * bpp:x * bpp + 3]
            if p[0] > 230 and 140 < p[1] < 200 and p[2] < 90: n += 1
    return n
check(orange(o + "/c-waiting.png") > 50, "the banner 'Agent is writing' is on screen while a request waits")
check(orange(o + "/e-after-stop.png") < 5, "and gone after stop")
sys.exit(1 if bad else 0)
PY
[ "$fail" = 0 ] && echo "the live probe passes its checks" || echo "something failed (see FAIL)"
exit "$fail"
