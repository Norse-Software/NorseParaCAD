"""Grab the headless output at a steady rate into numbered PNGs, with a log of marks."""
import os, subprocess, threading, time, json
OUTPUT = os.environ.get("SCENE_OUTPUT", "HEADLESS-1")
class Recorder:
    def __init__(s, out, fps=15):
        s.out = out; s.dt = 1.0 / fps; s.n = 0; s.run = False; s.marks = []
        os.makedirs(out, exist_ok=True)
    def _loop(s):
        nxt = time.time()
        while s.run:
            subprocess.run(["grim", "-o", OUTPUT, "-l", "1", "%s/f%05d.png" % (s.out, s.n)])
            s.n += 1
            nxt += s.dt
            d = nxt - time.time()
            if d > 0: time.sleep(d)
            else: nxt = time.time()
    def rate(s, fps):
        """Grab at another rate from now on (a long wait is kept at a frame a second, say)."""
        s.dt = 1.0 / fps
    def start(s):
        s.run = True; s.th = threading.Thread(target=s._loop, daemon=True); s.th.start()
    def mark(s, name):
        s.marks.append((s.n, name))
    def stop(s):
        s.run = False; s.th.join()
        json.dump(s.marks, open(s.out + "/marks.json", "w"))
