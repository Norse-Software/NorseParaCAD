#!/usr/bin/env bash
# Copies the examples that travel with the program into an AppDir, in
# usr/share/norseparacad/examples, where the program looks for them (crates/sf-io/src/examples.rs),
# and checks the copies. The list is named here file by file, so nothing else in examples/ goes along.
#
#   tools/pack-examples.sh <appdir>            pack and check
#   tools/pack-examples.sh --check <appdir>    only check that they are there and unchanged
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
files=(
    "angle_bracket/Angle Bracket.sforge" "angle_bracket/preview.png"
    "flange/Flange.sforge" "flange/preview.png"
    "sheet_box/Sheet Box.sforge" "sheet_box/preview.png"
    "hinge/Hinge.sforge" "hinge/Base.sforge" "hinge/Arm.sforge" "hinge/preview.png"
    "bracket/Bracket.sforge" "bracket/preview.png"
)
check=0
if [ "${1:-}" = "--check" ]; then check=1; shift; fi
app=${1:?usage: tools/pack-examples.sh [--check] <appdir>}
to=$app/usr/share/norseparacad/examples
fail=0
for f in "${files[@]}"; do
    if [ "$check" = 0 ]; then
        mkdir -p "$to/$(dirname "$f")"
        install -m 644 "$ROOT/examples/$f" "$to/$f"
    fi
    cmp -s "$ROOT/examples/$f" "$to/$f" || { echo "pack-examples: missing or changed: $f" >&2; fail=1; }
done
[ "$fail" = 0 ] || exit 1
echo "pack-examples: ${#files[@]} example files, $(cd "$to" && cat "${files[@]}" | wc -c) bytes"
