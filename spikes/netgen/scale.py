#!/usr/bin/env python3
"""Time and peak memory of one mesh_stl run: scale.py SHAPE MAXH (uses out/stl/SHAPE.stl)."""
import resource, subprocess, sys, time, os
here = os.path.dirname(os.path.abspath(__file__))
n, h = sys.argv[1:3]
out = f"{here}/out/mesh/scale_{n}_{h}.txt"
t = time.time()
subprocess.run([f"{here}/out/mesh_stl", f"{here}/out/stl/{n}.stl", out, "--maxh", h, "--addtri", "--quiet"], check=True)
ru = resource.getrusage(resource.RUSAGE_CHILDREN)
L = [l.split()[:2] for l in open(out) if l.startswith(("nodes", "tets"))]
print(n, "maxh", h, "wall %.2f s, cpu %.2f s, peak RSS %d MB" % (time.time() - t, ru.ru_utime + ru.ru_stime, ru.ru_maxrss // 1024), L)
