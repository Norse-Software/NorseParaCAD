"""A sheet-metal bracket: a base, three flanges with a return, louvres and a cut-out."""
def build(c):
    c.call('part_new', {"title": "Sheet metal bracket"})
    c.call('sheetmetal_define', {"thickness": 1.5, "radius": 1.5, "k_factor": 0.4, "material": "steel"})
    c.call('feature_add_sheet_base', {"points": [[0, 0], [180, 0], [180, 110], [0, 110]], "name": "Base"})
    f1 = c.call('feature_add_flange', {"edge": {"near": [90, 0, 0]}, "length": 45, "name": "Front flange", "relief": "round"}, ok=False)
    f2 = c.call('feature_add_flange', {"edge": {"near": [90, 110, 0]}, "length": 45, "name": "Back flange", "relief": "round"}, ok=False)
    f3 = c.call('feature_add_flange', {"edge": {"near": [180, 55, 0]}, "length": 30, "name": "Side flange", "offset": 15, "width": 80}, ok=False)
    r = c.call('feature_add_flange', {"parent": "Front flange", "length": 14, "name": "Front lip"}, ok=False)
    for i, x in enumerate([40, 70, 100, 130]):
        c.call('feature_add_sheet_form', {"kind": "louvre", "x": x, "y": 45, "size": 40, "length": 8, "rotation": 90, "name": "Louvre %d" % (i+1)}, ok=False)
    c.call('feature_add_sheet_cutout', {"flange": "Back flange", "s_start": 60, "width": 60, "y_start": 12, "length": 20, "name": "Cable cut-out"}, ok=False)
    c.call('part_set_appearance', {"appearance": "Steel, Brushed"})
    return f1, f2, f3, r
