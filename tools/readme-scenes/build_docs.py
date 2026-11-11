"""Makes the demo documents with the headless MCP server (no window)."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from offline import client, ROOT
import housing, parts
P = ROOT + "/projects/housing"
c = client(P)
c.call('part_new', {"title": "Bearing housing"})
for step, v in housing.build(c): pass
c.call('part_set_material', {"material": "Aluminium 6061"})
c.call('part_set_appearance', {"appearance": "Aluminium, Cast"})
c.call('document_save', {"path": "Bearing Housing.sforge", "overwrite": True})
parts.plate(c); c.call('document_save', {"path": "Base Plate.sforge", "overwrite": True})
parts.shaft(c); c.call('document_save', {"path": "Shaft.sforge", "overwrite": True})
parts.catalogue(c)
parts.assembly(c)
parts.mates(c)
parts.explode(c)
c.call('document_save', {"path": "Housing Assembly.sforge", "overwrite": True})
# an empty part for the live build in the window
H = ROOT + "/projects/new"
c2 = client(H)
c2.call('part_new', {"title": "Bearing housing"})
c2.call('part_set_material', {"material": "Aluminium 6061"})
c2.call('part_set_appearance', {"appearance": "Aluminium, Cast"})
c2.call('document_save', {"path": "Bearing Housing.sforge", "overwrite": True})
print("ok")
