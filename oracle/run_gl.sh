#!/usr/bin/env bash
# Run a script of the frozen Python app with a real OpenGL display (a private virtual X server with
# GLX), the way its own GUI tests run, and stop the server afterwards. For fixtures that need the
# real 3D view: where the camera stands after a click on the cube, which facet is under a pixel.
#
#   bash oracle/run_gl.sh oracle/export_navigation.py
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$HERE")"
# the frozen old Python app: OLD_APP, else the one folder next to oracle/ whose name ends in ".old"
OLD_APP="${OLD_APP:-$(find "$ROOT" -mindepth 1 -maxdepth 1 -type d -name '*.old' | sort | head -n1)}"
PY="$OLD_APP/.venv/bin/python3"
[[ -x "$PY" ]] || { echo "Missing $PY (the old Python app: a folder whose name ends in .old next to oracle/, or OLD_APP)" >&2; exit 1; }
command -v Xvfb >/dev/null 2>&1 || { echo "Xvfb is not installed" >&2; exit 2; }
command -v glxinfo >/dev/null 2>&1 || { echo "glxinfo is not installed (mesa-utils)" >&2; exit 2; }
DISP=""
for n in $(seq 90 130); do
    if [ ! -e "/tmp/.X${n}-lock" ] && [ ! -e "/tmp/.X11-unix/X${n}" ]; then DISP=":${n}"; break; fi
done
[ -n "$DISP" ] || { echo "no free display number" >&2; exit 2; }
XVFB_PID=""
cleanup() { if [ -n "$XVFB_PID" ] && kill -0 "$XVFB_PID" 2>/dev/null; then kill "$XVFB_PID" 2>/dev/null; wait "$XVFB_PID" 2>/dev/null; fi; }
trap cleanup EXIT INT TERM
Xvfb "$DISP" -screen 0 1600x1000x24 +extension GLX +render -noreset >/dev/null 2>&1 &
XVFB_PID=$!
ready=0
for _ in $(seq 1 50); do
    if glxinfo -display "$DISP" -B >/dev/null 2>&1; then ready=1; break; fi
    kill -0 "$XVFB_PID" 2>/dev/null || break
    sleep 0.1
done
[ "$ready" = 1 ] || { echo "Xvfb did not come up with GLX" >&2; exit 2; }
SCRIPT="${1:?a script}"
shift
cd "$OLD_APP"
DISPLAY="$DISP" env -u LD_LIBRARY_PATH -u LD_PRELOAD DATUM_SETTINGS_ORG=IITEG-tests \
    "$PY" -I "$SCRIPT" "$@"
