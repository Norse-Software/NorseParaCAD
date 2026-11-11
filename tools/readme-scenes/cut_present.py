"""Cut the presentation GIF: the Render window part of the recording (presentscene.py), then the
frames the program traced for the Showcase animation (present.py --render), at 10 frames a second.

cut_present.py <recording> <showcase frames folder> <out.gif> [width]"""
import glob, json, os, subprocess, sys
rec, shots, gif = sys.argv[1], sys.argv[2], sys.argv[3]
w = int(sys.argv[4]) if len(sys.argv) > 4 else 1280
m = {}
for i, n in json.load(open(rec + "/marks.json")): m.setdefault(n, i)
items = []   # (file, seconds)
def part(a, b, speed, fps=15):
    k = float(m[a])
    while k < m[b]:
        items.append(("%s/f%05d.png" % (rec, int(k)), 1.0 / fps)); k += speed
part("start", "window", 2)
part("window", "set", 2.5)
part("set", "render", 1)
items.append(("%s/f%05d.png" % (rec, m["picture"] + 8), 2.2))      # the picture in the window
frames = sorted(glob.glob(shots + "/frame_*.png"))
for f in frames:
    items.append((f, 0.1))
items.append((frames[-1], 1.8))
# the window pictures (1600 x 900) and the traced frames (1280 x 720) are scaled to one size first:
# the concat reader of ffmpeg drops pictures when the size changes in the middle of the list
from PIL import Image
tmp = os.path.join(os.path.dirname(os.path.abspath(gif)), "present-scaled")
os.makedirs(tmp, exist_ok=True)
h = round(w * 9 / 16)
done = {}
for i, (p, d) in enumerate(items):
    if p not in done:
        q = "%s/p%04d.png" % (tmp, len(done))
        Image.open(p).convert("RGB").resize((w, h), Image.LANCZOS).save(q)
        done[p] = q
    items[i] = (done[p], d)
lst = os.path.join(os.path.dirname(os.path.abspath(gif)), "present-list.txt")
with open(lst, "w") as f:
    for p, d in items:
        f.write("file '%s'\nduration %f\n" % (p, d))
    f.write("file '%s'\n" % items[-1][0])
vf = ("fps=15,split[a][b];[a]palettegen=max_colors=160:stats_mode=diff[p];"
      "[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle")
subprocess.run(["nice", "-n", "19", "ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", lst,
                "-vf", vf, "-loop", "0", gif], check=True)
print(len(items), "pictures,", round(sum(d for _, d in items), 1), "s,", os.path.getsize(gif) / 1e6, "MB")
