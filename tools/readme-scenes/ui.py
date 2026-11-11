import json, os, subprocess, time
os.environ["YDOTOOL_SOCKET"] = os.environ.get("SCENE_YDOTOOL_SOCKET", "/run/user/%d/scene-yd.sock" % os.getuid())
CLS="no.norsesoftware.norseparacad"
# SCENE_NOFOCUS=1: the window has a no_focus rule, so it never takes the
# keyboard. Pointer events still reach it; keys typed by the person at the desk stay in their window.
NOFOCUS=os.environ.get("SCENE_NOFOCUS")=="1"
OX,OY=8000,3000
def sh(*a): return subprocess.run(a,capture_output=True,text=True).stdout
def cursor():
    x,y=sh("hyprctl","cursorpos").strip().split(","); return int(x),int(y)
def active():
    try: return json.loads(sh("hyprctl","activewindow","-j")).get("class")
    except Exception: return None
def active_addr():
    try: return json.loads(sh("hyprctl","activewindow","-j")).get("address")
    except Exception: return None
def lmove(X,Y):
    sh("ydotool","mousemove","-a","-x",str(int(round(X/2))),"-y",str(int(round(Y/2))))
def move(x,y,settle=0.08):
    lmove(OX+x,OY+y); time.sleep(settle)
def ours():
    return active()==CLS
def btn(code):
    sh("ydotool","click",code); time.sleep(0.06)
def click(x,y,which="left",double=False):
    move(x,y,0.12)
    if not NOFOCUS and not ours():
        hypr_focus()
        time.sleep(0.15)
        if not ours(): raise SystemExit("app window not active: "+str(active()))
    c={"left":"0xC0","right":"0xC1","middle":"0xC2"}[which]
    btn(c)
    if double: time.sleep(0.05); btn(c)
def hypr_focus():
    sh("hyprctl","dispatch",'hl.dsp.focus({ window = "class:%s" })'%CLS.replace(".","\\."))
def keys(text):
    if not ours(): raise SystemExit("app window not active for typing: "+str(active()))
    sh("wtype","-d","25",text)
def key(name):
    if not ours(): raise SystemExit("app window not active for key: "+str(active()))
    sh("wtype","-k",name)
def drag(x1,y1,x2,y2,which="left",steps=24,dt=0.03):
    down,up={"left":("0x40","0x80"),"right":("0x41","0x81"),"middle":("0x42","0x82")}[which]
    move(x1,y1,0.15)
    if not NOFOCUS and not ours(): raise SystemExit("not ours for drag")
    btn(down)
    for k in range(1,steps+1):
        dx=(x2-x1)/steps; dy=(y2-y1)/steps
        sh("ydotool","mousemove","-x",str(int(round(dx))),"-y",str(int(round(dy))))
        time.sleep(dt)
    time.sleep(0.1); btn(up)
class Burst:
    def __enter__(s):
        s.pos=cursor(); s.win=None
        try:
            a=json.loads(sh("hyprctl","activewindow","-j"))
            if a.get("class") and a.get("class")!=CLS: s.win=a["address"]
        except Exception: pass
        if not s.win:
            cl=[c for c in json.loads(sh("hyprctl","clients","-j")) if c["class"]!=CLS]
            cl.sort(key=lambda c:c["focusHistoryID"])
            s.win=cl[0]["address"] if cl else None
        s.mon=json.loads(sh("hyprctl","activeworkspace","-j"))["monitor"]; return s
    def __exit__(s,*a):
        lmove(*s.pos); time.sleep(0.1)
        if s.win: sh("hyprctl","dispatch",'hl.dsp.focus({ window = "address:%s" })'%s.win)
        else: sh("hyprctl","dispatch",'hl.dsp.focus({ monitor = "%s" })'%s.mon)
        lmove(*s.pos)
def iso_fit():
    click(1556, 403); time.sleep(0.3); click(1478, 478); time.sleep(1.2)
    click(1556, 403); time.sleep(0.3); click(1465, 502); time.sleep(1.0)
def fit():
    click(1556, 403); time.sleep(0.3); click(1465, 502); time.sleep(1.0)
def wheel(x, y, n):
    move(x, y, 0.1)
    for _ in range(abs(n)):
        sh("ydotool", "mousemove", "-w", "-x", "0", "-y", str(1 if n > 0 else -1)); time.sleep(0.08)
