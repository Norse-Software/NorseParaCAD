#!/usr/bin/env bash
# Run a script with the frozen Python app's environment, headless.
#
# LD_LIBRARY_PATH is cleared on purpose: when it points at other programs'
# libraries (the Claude desktop app sets it), the venv's own VTK/OpenCASCADE
# libraries are shadowed and OCP fails to import with an undefined symbol.
#
#   bash oracle/run.sh                      # export fixtures
#   bash oracle/run.sh path/to/script.py    # run any script
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$HERE")"
# the frozen old Python app: OLD_APP, else the one folder next to oracle/ whose name ends in ".old"
OLD_APP="${OLD_APP:-$(find "$ROOT" -mindepth 1 -maxdepth 1 -type d -name '*.old' | sort | head -n1)}"
PY="$OLD_APP/.venv/bin/python3"
[[ -x "$PY" ]] || {
    echo "Missing $PY: the old Python app (a folder whose name ends in .old next to oracle/, or OLD_APP) is needed" >&2
    echo "to make fixtures. The Rust tests do not need it. See oracle/README.md." >&2
    exit 1
}
SCRIPT="${1:-$HERE/export_fixtures.py}"
[[ $# -gt 0 ]] && shift
exec env -u LD_LIBRARY_PATH -u LD_PRELOAD QT_QPA_PLATFORM=offscreen \
    "$PY" -I "$SCRIPT" "$@"
