#!/usr/bin/env python3
"""The licences in the dependency tree of a manifest, and which of them can bind us.

    python3 tools/gui-licences.py <folder with a Cargo.toml> [--features a,b]

Each package's licence is an expression (`MIT OR Apache-2.0`). A package is *free to use* when at
least one of the alternatives is permissive (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 for files,
Unicode, CC0, OFL for fonts, Unlicense, Boost, 0BSD, CDLA). A package none of whose alternatives is
permissive is listed as *binding*: GPL, AGPL and the like, or a licence of the maker's own that has
to be read. LGPL is listed apart: it is fine when linked dynamically, and OCCT already is.
"""
import re
import subprocess
import sys
from collections import Counter

PERMISSIVE = ("MIT", "Apache-2.0", "BSD", "ISC", "Zlib", "MPL-2.0", "Unicode", "CC0", "OFL", "Unlicense",
              "BSL-1.0", "0BSD", "CDLA", "Apache-2.0 WITH LLVM-exception", "NCSA")


def alternatives(expr):
    """The terms of an expression that can be chosen between: split on OR at the top level."""
    expr = expr.replace("(", " ").replace(")", " ")
    return [a.strip() for a in re.split(r"\s+OR\s+|/", expr) if a.strip()]


def permissive(term):
    # an AND is both at once, so every part must be permissive
    return all(any(p in part for p in PERMISSIVE) for part in re.split(r"\s+AND\s+", term))


def main():
    folder = sys.argv[1]
    extra = sys.argv[2:]
    out = subprocess.run(
        ["cargo", "tree", "--prefix", "none", "-e", "normal,build", "--target", "x86_64-unknown-linux-gnu",
         "--format", "{p}|{l}", *extra],
        cwd=folder, capture_output=True, text=True, check=True).stdout
    packages = {}
    for line in out.splitlines():
        line = line.replace(" (*)", "").replace(" (proc-macro)", "")
        name, _, lic = line.partition("|")
        if name.startswith("sf-") or " (/" in name:
            continue  # our own crates, and the probe that asks
        packages[name.strip()] = lic.strip() or "(none stated)"
    counts = Counter(packages.values())
    binding, lgpl, unknown = [], [], []
    for pkg, lic in sorted(packages.items()):
        if lic == "(none stated)":
            unknown.append(pkg)
        elif any(permissive(t) for t in alternatives(lic)):
            continue
        elif "LGPL" in lic and "GPL-" not in lic.replace("LGPL", ""):
            lgpl.append((pkg, lic))
        else:
            binding.append((pkg, lic))
    print(f"{len(packages)} packages, {len(counts)} different licence expressions")
    for lic, n in counts.most_common(8):
        print(f"  {n:4d}  {lic}")
    for title, items in (("binding", binding), ("LGPL (dynamic linking only)", lgpl)):
        print(f"{title}: {len(items)}")
        for pkg, lic in items:
            print(f"  {pkg}: {lic}")
    print(f"no licence stated: {len(unknown)} {unknown[:10]}")
    sys.exit(1 if binding else 0)


main()
