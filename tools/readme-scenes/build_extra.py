"""Makes the documents of the print preparation and presentation scenes with the headless MCP server.
Run after `build_docs.py` (the presentation scene uses the housing assembly it makes)."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from offline import client, ROOT
import printarm
c = client(ROOT + "/projects/printarm")
printarm.build(c)
printarm.recipe(c)
c.call('document_save', {"path": "Camera Mount Arm.sforge", "overwrite": True})
print("ok")
