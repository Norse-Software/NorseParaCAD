"""Cut the print preparation recording (printscene.py) into docs/images/norseparacad-print.gif."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cut import pick, write
d = sys.argv[1]; gif = sys.argv[2]; w = int(sys.argv[3]) if len(sys.argv) > 3 else 1280
plan = [
    ("start", "print", 2, {"from": 8}),
    ("print", "zoom", 2, {}),
    ("zoom", "check1", 1.5, {}),
    ("check1", "overhang", 2, {}),
    ("overhang", "suggest", 1.5, {}),
    ("suggest", "blue", 2.5, {}),
    ("blue", "colour", 1.5, {}),
    ("colour", "orbit", 2.5, {}),
    ("orbit", "check2", 1.5, {}),
    ("check2", "layers", 4, {}),
    ("layers", "bottom", 1.5, {"from": 6}),
    ("bottom", "top", 1, {}),
    ("top", "end", 1.5, {}),
]
fr = pick(d, plan)
print(len(fr), "frames", len(fr) / 15.0, "s")
print(write(d, fr, gif, width=w) / 1e6, "MB")
