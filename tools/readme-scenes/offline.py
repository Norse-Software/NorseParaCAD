import sys, json, base64, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcpc import C
ROOT = os.environ.get("SCENE_ROOT", "/tmp/norse-demo")
SF_MCP = os.environ.get("SF_MCP", os.path.join(os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")), "target", "debug", "sf-mcp"))
def client(project):
    os.makedirs(project, exist_ok=True)
    return C([SF_MCP, "--project", project])
def shot(c, name, **kw):
    v = c.req("tools/call", {"name": "view_render", "arguments": dict({"view": "iso", "width": 700, "height": 500}, **kw)})
    for b in v["result"]["content"]:
        if b["type"] == "image":
            open(name, "wb").write(base64.b64decode(b["data"]))
    return v["result"]["structuredContent"]
