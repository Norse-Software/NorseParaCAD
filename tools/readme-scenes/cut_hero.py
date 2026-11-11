import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cut import pick, write
d = sys.argv[1]; gif = sys.argv[2]; w = int(sys.argv[3]) if len(sys.argv) > 3 else 1280
plan = [
    ("sketch", "sketch", 1, {"from": -8}),
    ("sketch", "outer", 2, {}),
    ("outer", "held", 1.3, {}),
    ("held", "sketch_done", 1, {}),
    ("sketch_done", "flange", 2, {}),
    ("flange", "orbit", 1.8, {}),
    ("orbit", "assembly", 1.4, {}),
    ("scroll", "play", 1, {"from": 14}),
    ("play", "orbit2", 1, {}),
    ("orbit2", "end", 1.5, {}),
]
fr = pick(d, plan)
print(len(fr), "frames", len(fr) / 15.0, "s")
print(write(d, fr, gif, width=w) / 1e6, "MB")
