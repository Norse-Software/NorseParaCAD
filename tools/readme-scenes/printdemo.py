"""The bearing housing on the print plate, flange down, with hand-placed supports under the flange."""
import math
def build(c):
    c.call('document_open', {"path": "Bearing Housing.sforge"})
    c.call('print_create', {})
    c.call('print_set_colour', {"body": "Solid1", "slot": 1, "colour": "#E07A1F", "name": "PETG orange"})
    c.call('print_set_colour', {"slot": 2, "colour": "#3A7BD5", "name": "Support"})
    n = 0
    for k in range(12):
        a = math.radians(15 + 30 * k)
        for r in (56, 69):
            if k % 2 == 1 and r == 56:   # skip the spots right under the bolt holes' inner side
                pass
            res = c.call('print_support_add', {"type": "thumbtack", "slot": 2, "near": [r * math.cos(a), r * math.sin(a), 0]}, ok=False)
            n += 1 if res.get("ok", True) and "error" not in res else 0

    return n
