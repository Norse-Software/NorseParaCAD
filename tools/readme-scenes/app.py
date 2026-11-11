"""Start and stop the app in a clean environment on the headless output."""
import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ui
ROOT = os.environ.get("SCENE_ROOT", "/tmp/norse-demo")
OUTPUT = os.environ.get("SCENE_OUTPUT", "HEADLESS-1")
BIN = os.environ.get("APP_BIN", os.path.join(os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")), "target", "release", "norseparacad"))
def stop():
    try:
        pid = int(open(ROOT + "/app.pid").read())
        os.kill(pid, 15)
        for _ in range(50):
            os.kill(pid, 0); time.sleep(0.1)
    except Exception:
        pass
def start(*args, cwd=None, settings=None):
    stop()
    home = ROOT + "/home"
    shutil.rmtree(home, ignore_errors=True); shutil.rmtree(ROOT + "/run", ignore_errors=True)
    for d in [".config", ".local/share", ".cache", ".local/state", "tmp"]:
        os.makedirs(home + "/" + d, exist_ok=True)
    os.makedirs(ROOT + "/run", exist_ok=True)
    if settings is not None:
        os.makedirs(home + "/.config/norseparacad", exist_ok=True)
        json.dump(settings, open(home + "/.config/norseparacad/gui.json", "w"))
    env = {k: v for k, v in os.environ.items() if k not in ("LD_LIBRARY_PATH", "SF_CONFIG_DIR", "YDOTOOL_SOCKET")}
    env.update(HOME=home, XDG_CONFIG_HOME=home + "/.config", XDG_DATA_HOME=home + "/.local/share",
               XDG_CACHE_HOME=home + "/.cache", XDG_STATE_HOME=home + "/.local/state", TMPDIR=home + "/tmp",
               USER="demo", LOGNAME="demo")
    with ui.Burst():
        p = subprocess.Popen([BIN, "--agent", "--run-dir", ROOT + "/run", "--level", "destructive",
                              "--size", "1600x900", "--no-spacemouse", *args],
                             cwd=cwd or ROOT + "/projects", env=env,
                             stdout=open(ROOT + "/app.out", "w"), stderr=open(ROOT + "/app.err", "w"))
        open(ROOT + "/app.pid", "w").write(str(p.pid))
        for _ in range(120):
            if any(c["class"] == ui.CLS for c in json.loads(ui.sh("hyprctl", "clients", "-j"))): break
            time.sleep(0.25)
        time.sleep(1.0)
    ui.sh("hyprctl", "dispatch", 'hl.dsp.window.fullscreen({ window = "class:%s" })' % ui.CLS)
    time.sleep(1.0)
    for _ in range(60):
        if os.path.exists(ROOT + "/run/session.sock"): break
        time.sleep(0.25)
    return p
def guard():
    """Watch the scene workspace in the background: a window of another program that opens there
    (new windows go to the output under the pointer, and the pointer visits the scene output) is
    moved at once back to the workspace the person has in front on their own screen."""
    import threading
    def loop():
        while True:
            try:
                cl = json.loads(ui.sh("hyprctl", "clients", "-j"))
                mine = [c for c in cl if c["class"] == ui.CLS]
                if mine:
                    ws = mine[0]["workspace"]["id"]
                    mons = [m for m in json.loads(ui.sh("hyprctl", "monitors", "-j")) if m["name"] != OUTPUT]
                    home = (sorted(mons, key=lambda m: not m["focused"])[0]["activeWorkspace"]["id"]) if mons else None
                    for c in cl:
                        if c["class"] != ui.CLS and c["workspace"]["id"] == ws and home is not None:
                            ui.sh("hyprctl", "dispatch", 'hl.dsp.window.move({ window = "address:%s", workspace = "%d" })' % (c["address"], home))
                            print("moved a window of another program off the scene output:", c["class"], flush=True)
            except Exception:
                pass
            time.sleep(0.2)
    threading.Thread(target=loop, daemon=True).start()
def find_row(template, x, y0=160, y1=840, limit=12.0):
    """The row where a label of the sidebar is now (it moves as sections open and lists grow): the
    template (a grey crop in `templates/`) is compared at column `x` for every row from y0 to y1.
    Returns the middle row of the best match, or None when nothing is close (mean difference > limit)."""
    import numpy as np
    from PIL import Image
    probe = ROOT + "/find-probe.png"
    grab(probe)
    im = np.asarray(Image.open(probe).convert("L"), dtype=np.float32)
    t = np.asarray(Image.open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "templates", template)).convert("L"), dtype=np.float32)
    h, w = t.shape
    best, by = 1e9, None
    for y in range(y0, y1 - h):
        d = np.abs(im[y:y + h, x:x + w] - t).mean()
        if d < best: best, by = d, y
    return (by + h // 2) if best <= limit else None
def tab(x, y, tries=4):
    """Click a ribbon tab and check that it is the one in front (its label gets the blue highlight);
    the first click after the pointer enters the window is sometimes lost."""
    from PIL import Image
    probe = ROOT + "/tab-probe.png"
    for _ in range(tries):
        with ui.Burst():
            ui.click(x, y); time.sleep(0.05)
        time.sleep(0.6)
        grab(probe)
        r, g, b = Image.open(probe).convert("RGB").getpixel((x + 13, 35))
        if b > r + 30: return True
    raise SystemExit("the tab at %d,%d did not come to the front" % (x, y))
def grab(name):
    ui.sh("grim", "-o", OUTPUT, name)
