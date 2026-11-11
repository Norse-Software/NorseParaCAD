import json, socket
class S:
    def __init__(s, run_dir):
        key=open(run_dir+"/session.key").read().strip()
        s.s=socket.socket(socket.AF_UNIX); s.s.settimeout(600); s.s.connect(run_dir+"/session.sock")
        s.f=s.s.makefile("rw",buffering=1)
        s.f.write("KEY %s\n"%key); a=s.f.readline().strip()
        assert a=="OK",a
        s.n=0
        s.req("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"demo","version":"0"}})
        s.f.write(json.dumps({"jsonrpc":"2.0","method":"notifications/initialized"})+"\n")
    def req(s,m,p):
        s.n+=1
        s.f.write(json.dumps({"jsonrpc":"2.0","id":s.n,"method":m,"params":p})+"\n")
        while True:
            l=s.f.readline()
            if not l: raise SystemExit("closed")
            v=json.loads(l)
            if v.get("id")==s.n: return v
    def call(s,t,a=None,ok=True):
        v=s.req("tools/call",{"name":t,"arguments":a or {}})
        r=v["result"]["structuredContent"]
        if ok and not r.get("ok"):
            raise SystemExit("%s %s -> %s"%(t,json.dumps(a)[:300],json.dumps(r)[:800]))
        return r.get("result",r)
