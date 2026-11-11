import json, subprocess, sys, os
class C:
    def __init__(s, args):
        env=dict(os.environ); env.pop("LD_LIBRARY_PATH",None)
        s.p=subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env)
        s.n=0
        s.req("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"x","version":"0"}})
        s.p.stdin.write(json.dumps({"jsonrpc":"2.0","method":"notifications/initialized"})+"\n"); s.p.stdin.flush()
    def req(s,m,pa):
        s.n+=1
        s.p.stdin.write(json.dumps({"jsonrpc":"2.0","id":s.n,"method":m,"params":pa})+"\n"); s.p.stdin.flush()
        while True:
            l=s.p.stdout.readline()
            if not l: return None
            v=json.loads(l)
            if v.get("id")==s.n: return v
    def call(s,t,a=None,ok=True):
        v=s.req("tools/call",{"name":t,"arguments":a or {}})
        r=v["result"]["structuredContent"]
        if ok and not r.get("ok"):
            raise SystemExit("%s %s -> %s"%(t,json.dumps(a)[:300],json.dumps(r)[:900]))
        return r.get("result",r)
if __name__=="__main__":
    c=C([os.path.join(os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")), "target", "debug", "sf-mcp"),"--project",sys.argv[1] if len(sys.argv)>1 else "scene-project"])
    t=c.req("tools/list",{})
    tools=t["result"]["tools"]
    json.dump(tools,open("tools.json","w"))
    print(len(tools))
