#!/usr/bin/env bash
# Take away build output that will never be used again, so that `target/` does not grow without
# end. Cargo leaves the old test programs behind each time a source changes (one copy per
# hash, hundreds of megabytes each), and the mutation checks make many builds.
#
#   tools/prune-target.sh          keep only the newest copy of each program in target/debug/deps
#   tools/prune-target.sh --all    and also empty target/debug/incremental (the next build is slower)
# NOTE: with the newer cargo layout the test programs live in target/debug/build; use tools/prune-build-dir.py.
#
# Nothing here is a source: everything it removes is built again when it is needed.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
deps=target/debug/deps
[ -d "$deps" ] || exit 0
python3 - "$deps" <<'PY'
import collections, os, re, sys
deps = sys.argv[1]
copies = collections.defaultdict(list)
for name in os.listdir(deps):
    path = os.path.join(deps, name)
    if os.path.isfile(path) and re.search(r"-[0-9a-f]{16}$", name) and os.access(path, os.X_OK):
        copies[name.rsplit("-", 1)[0]].append((os.path.getmtime(path), path))
freed = 0
for versions in copies.values():
    versions.sort()
    for _, path in versions[:-1]:
        freed += os.path.getsize(path)
        os.remove(path)
        # its dependency file, too
        if os.path.exists(path + ".d"):
            os.remove(path + ".d")
print(f"prune-target: removed old programs, {freed / 1e9:.1f} GB")
PY
if [ "${1:-}" = "--all" ]; then
    rm -rf target/debug/incremental
    echo "prune-target: emptied target/debug/incremental"
fi
