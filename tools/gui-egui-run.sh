#!/usr/bin/env bash
# Runs the egui probe in a nested compositor with no screen and photographs it.
#
#   tools/gui-egui-run.sh <outdir> <scale> <wayland|x11> <shot-at-seconds> [probe args...]
#
# Leaves in <outdir>: shot.png, stdout.txt (the probe's report), stderr.txt, labwc.log.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
unset LD_LIBRARY_PATH
case " $* " in *" --live "*) EXAMPLES="";; *) EXAMPLES="--examples";; esac
out=$1; scale=$2; platform=$3; shot_at=$4; shift 4
mkdir -p "$out"
probe=${PROBE:-$PWD/target/debug/norseparacad}
ctl=$PWD/spikes/gui-env/target/debug/outputctl
[ -x "$probe" ] || { echo "build sf-gui first" >&2; exit 1; }
cat > "$out/inside.sh" <<INSIDE
#!/bin/bash
sleep 1
$ctl scale $scale > "$out/scale.txt" 2>&1
sleep 0.5
if [ "$platform" = x11 ]; then unset WAYLAND_DISPLAY; fi
$probe $EXAMPLES $* > "$out/stdout.txt" 2> "$out/stderr.txt" &
pid=\$!
if [ -n "\${WTYPE_TEXT:-}" ]; then
    sleep 3.5
    wtype -d 30 "x" 2> "$out/wtype.err"
    wtype -d 30 "\$WTYPE_TEXT" 2>> "$out/wtype.err"
    sleep $((shot_at - 3))
else
    sleep $shot_at
fi
grim -t png "$out/shot.png" 2> "$out/grim.err"
wait \$pid
labwc --exit
INSIDE
chmod +x "$out/inside.sh"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    timeout 120 labwc -s "$out/inside.sh" > "$out/labwc.log" 2>&1
echo "exit $?"
