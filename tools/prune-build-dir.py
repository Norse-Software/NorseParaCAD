#!/usr/bin/env python3
"""Remove old copies of test programs in target/debug/build/<package>/<hash>/out (cargo's newer layout,
which tools/prune-target.sh does not know: it looks in target/debug/deps). Keeps the newest copy of each
program. Usage: python3 tools/prune-build-dir.py [--delete]   (without --delete it only reports)."""
import os, re, sys, collections
root = "target/debug/build"; doit = "--delete" in sys.argv
pat = re.compile(r'^(.*)-([0-9a-f]{16})$')
groups = collections.defaultdict(list)  # (pkg, name) -> [(mtime, path, size)]
for pkg in os.listdir(root):
    pd = os.path.join(root, pkg)
    if not os.path.isdir(pd): continue
    for h in os.listdir(pd):
        out = os.path.join(pd, h, "out")
        if not os.path.isdir(out): continue
        for f in os.listdir(out):
            m = pat.match(f)
            p = os.path.join(out, f)
            if m and os.path.isfile(p) and os.access(p, os.X_OK):
                st = os.stat(p)
                groups[(pkg, m.group(1))].append((st.st_mtime, p, st.st_size))
tot = 0; n = 0
for k, v in groups.items():
    v.sort(reverse=True)
    for mt, p, sz in v[1:]:
        tot += sz; n += 1
        if doit:
            for ext in ("", ".d"):
                try: os.remove(p + ext)
                except FileNotFoundError: pass
print(("deleted" if doit else "would delete"), n, "files,", round(tot / 1e9, 1), "GB")
