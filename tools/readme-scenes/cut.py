"""Pick frames from a recording by its marks with speed factors, and write a GIF with ffmpeg."""
import json, os, subprocess, sys
def pick(d, plan, hold_end=22):
    m = {}
    for i, n in json.load(open(d + "/marks.json")): m.setdefault(n, i)
    out = []
    for a, b, speed, extra in plan:
        i0 = m[a] + extra.get("from", 0) if isinstance(a, str) else a
        i1 = m[b] + extra.get("to", 0) if isinstance(b, str) else b
        k = float(i0)
        while k < i1:
            out.append(int(k)); k += speed
    out += [out[-1]] * hold_end
    return out
def write(d, frames, gif, width=1280, fps=15, colors=192):
    lst = d + "/list.txt"
    with open(lst, "w") as f:
        for i in frames:
            f.write("file 'f%05d.png'\nduration %f\n" % (i, 1.0 / fps))
        f.write("file 'f%05d.png'\n" % frames[-1])
    vf = ("fps=%d,scale=%d:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=%d:stats_mode=diff[p];"
          "[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" % (fps, width, colors))
    subprocess.run(["nice", "-n", "19", "ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", lst,
                    "-vf", vf, "-loop", "0", gif], check=True)
    return os.path.getsize(gif)
