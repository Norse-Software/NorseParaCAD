#!/usr/bin/env bash
# Mutation check: put a known fault into the code and confirm the tests go red.
# A test that has never been red is not proven (AGENTS rule 2.1).
#
#   tools/mutate.sh <label> <file> <old text> <new text> <cargo test args...>
#
# The file is always restored, and touched so cargo rebuilds it: a restored file
# keeps an old time stamp, and cargo would otherwise reuse the faulty build.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
label="$1"; file="$2"; old="$3"; new="$4"; shift 4
cp -p "$file" "$file.orig"
restore() { mv "$file.orig" "$file"; touch "$file"; }
python3 - "$file" "$old" "$new" <<'PY' || { restore; echo "$label: TARGET NOT FOUND"; exit 1; }
import sys
path, old, new = sys.argv[1:4]
text = open(path, encoding="utf-8").read()
if old not in text:
    sys.exit(1)
open(path, "w", encoding="utf-8").write(text.replace(old, new, 1))
PY
# A fault can make the code hang (OpenCASCADE loops on a zero-length extrude),
# so a test run gets a time limit. Running out of time counts as red.
# LD_LIBRARY_PATH: whatever the caller's shell has is dropped (a desktop app can set
# one that shadows the libraries), but the OpenCASCADE folder is kept on it. The
# run paths in .cargo/config.toml only reach it from target/<profile>/ and
# target/<profile>/deps/; test programs built in target/<profile>/build/<crate>/<hash>/
# would otherwise fail to start (exit 127), and that would count falsely as red.
occt_lib="$PWD/third_party/occt/install/lib"
[ -d "$occt_lib" ] || { restore; echo "$label: $occt_lib is missing (run tools/occt.sh)"; exit 1; }
out=$(env LD_LIBRARY_PATH="$occt_lib" timeout --kill-after=10 "${MUTATE_TIMEOUT:-240}" cargo test "$@" 2>&1)
code=$?
if echo "$out" | grep -qE 'error while loading shared libraries|exit status: 127'; then
    # the test program could not start: that says nothing about the fault
    echo "$label: NOT RUN: a test program could not start (missing library, exit 127)"
    echo "$out" | grep -E 'error while loading shared libraries|exit status: 127' | head -2
    status=3
elif [ "$code" -eq 124 ] || [ "$code" -eq 137 ]; then
    echo "$label: RED (good): the tests did not finish in time (hang)"
    status=0
elif [ "$code" -ne 0 ]; then
    # a failed test, a crash (segfault, abort) or a build error: all red
    why=$(echo "$out" | grep -E '^test .*FAILED|signal:|error(\[E[0-9]+\])?:' | head -3 | sed 's/ \.\.\. FAILED//' | tr '\n' ' ')
    echo "$label: RED (good): $why"
    status=0
else
    echo "$label: STILL GREEN (the test does not catch this fault)"
    status=2
fi
restore
# the build of the fault is not needed again: keep target/ from growing with every one
bash "$(dirname "${BASH_SOURCE[0]}")/prune-target.sh" > /dev/null 2>&1 || true
exit $status
