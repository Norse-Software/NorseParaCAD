#!/usr/bin/env python3
"""Draws the Norse ParaCAD wordmark and the PNG sizes of the app icon (docs/BRAND.md).

The wordmark follows the logo type of the publisher's other programs: "Norse" in Germania One
(navy, cream on a dark ground) and the program's own word in Manrope SemiBold (600) in its
colours: here "Para" in a dark orange and "CAD" in a light orange. Letters are drawn as outlined
paths, so no font is needed to show them and no font file is in this repository.

The fonts (SIL Open Font License 1.1, from https://github.com/google/fonts/tree/main/ofl) are read
from a folder given with --fonts (or NORSE_FONTS) that holds germaniaone/GermaniaOne-Regular.ttf
and manrope/Manrope[wght].ttf. Needs python3 with fontTools, and rsvg-convert for the PNG files.

    python3 -I tools/make-brand.py --fonts <folder>        # writes into assets/brand and assets/icon

Outputs:
  assets/brand/norseparacad-wordmark.svg|.png        for a light ground
  assets/brand/norseparacad-wordmark-dark.svg|.png   for a dark ground
  assets/icon/norseparacad-{16,32,48,64,128,256}.png, from assets/icon/norseparacad.svg (the
  icon itself is drawn by hand and is the single source; it is not changed here)
"""
import argparse
import os
import subprocess
import sys

from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.varLib import instancer

# The palette (docs/BRAND.md). "Norse" as in the sibling programs.
NORSE_LIGHT = "#14213d"   # navy, on a light ground
NORSE_DARK = "#f2efe6"    # cream, on a dark ground
PARA_LIGHT = "#C2570C"    # dark orange, on a light ground
CAD_LIGHT = "#D4700F"     # light orange, as light as 3:1 on a light ground allows
PARA_DARK = "#D2691E"     # dark orange, on a dark ground
CAD_DARK = "#FFB066"      # light orange, on a dark ground

# the sizes of the app icon the repository ships (assets/icon/norseparacad-<size>.png)
ICON_SIZES = (16, 32, 48, 64, 128, 256)

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))


def load(path, wght=None):
    f = TTFont(path)
    if "fvar" in f and wght is not None:
        f = instancer.instantiateVariableFont(f, {"wght": wght}, inplace=False)
    return f


def glyph_bounds(f, ch):
    gs = f.getGlyphSet()
    g = f.getBestCmap().get(ord(ch))
    if not g:
        return None
    bp = BoundsPen(gs)
    gs[g].draw(bp)
    return bp.bounds


def metrics(f):
    """(cap height, x height) measured on the glyphs."""
    cs = [b[3] for b in (glyph_bounds(f, c) for c in "NHEZ") if b]
    xs = [b[3] for b in (glyph_bounds(f, c) for c in "xzvw") if b]
    cap = sum(cs) / len(cs)
    return cap, (sum(xs) / len(xs) if xs else cap * 0.7)


def runs(f, text, track):
    """Per character: (path in font units at its pen position, ink bounds), and the advance."""
    gs = f.getGlyphSet()
    cmap = f.getBestCmap()
    hmtx = f["hmtx"]
    upm = f["head"].unitsPerEm
    x = 0.0
    out = []
    for ch in text:
        g = cmap.get(ord(ch)) or cmap[ord("?")]
        pen = SVGPathPen(gs, ntos=lambda v: ("%.1f" % v).rstrip("0").rstrip("."))
        gs[g].draw(TransformPen(pen, (1, 0, 0, -1, x, 0)))
        bp = BoundsPen(gs)
        gs[g].draw(bp)
        b = bp.bounds
        out.append((pen.getCommands(), None if b is None else (x + b[0], b[1], x + b[2], b[3])))
        x += hmtx[g][0] + track * upm
    return out


def ink(rs):
    bs = [b for _, b in rs if b]
    return min(b[0] for b in bs), min(b[1] for b in bs), max(b[2] for b in bs), max(b[3] for b in bs)


def wordmark(fonts, dark, gap=0.12, ratio=0.92, track_n=0.02, track_m=0.01, pad=0.06):
    """The SVG text of the wordmark, cropped to its ink with `pad` (of the height) around it."""
    fn = load(os.path.join(fonts, "germaniaone", "GermaniaOne-Regular.ttf"))
    fm = load(os.path.join(fonts, "manrope", "Manrope[wght].ttf"), 600)
    capn, xn = metrics(fn)
    capm, xm = metrics(fm)
    H = 100.0
    kn = H / capn
    km = ratio * ((capn + xn) / 2) * kn / ((capm + xm) / 2)
    rn = runs(fn, "Norse", track_n)
    rm = runs(fm, "ParaCAD", track_m)
    ln, bn, rgt_n, tn = ink(rn)
    lm, bm, rgt_m, tm = ink(rm)
    xo_n = -ln * kn
    wn = (rgt_n - ln) * kn
    xo_m = wn + gap * H - lm * km
    wm = (rgt_m - lm) * km
    width = wn + gap * H + wm
    up = max(tn * kn, tm * km)
    down = max(-bn * kn, -bm * km)
    height = up + down
    p = pad * height
    vw, vh = width + 2 * p, height + 2 * p
    norse, para, cad = (NORSE_DARK, PARA_DARK, CAD_DARK) if dark else (NORSE_LIGHT, PARA_LIGHT, CAD_LIGHT)
    dn = " ".join(d for d, _ in rn)
    dpara = " ".join(d for d, _ in rm[:4])
    dcad = " ".join(d for d, _ in rm[4:])
    ground = "dark" if dark else "light"
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vw:.1f} {vh:.1f}" '
        f'width="{vw:.0f}" height="{vh:.0f}">\n'
        f"<title>Norse ParaCAD wordmark ({ground} ground)</title>\n"
        f'<g transform="translate({p:.2f} {p + up:.2f})">\n'
        f'<g transform="translate({xo_n:.2f} 0) scale({kn:.5f})"><path d="{dn}" fill="{norse}"/></g>\n'
        f'<g transform="translate({xo_m:.2f} 0) scale({km:.5f})"><path d="{dpara}" fill="{para}"/>'
        f'<path d="{dcad}" fill="{cad}"/></g>\n'
        f"</g>\n</svg>\n"
    ), vw / vh


def png(svg, out, width=None, height=None):
    args = ["rsvg-convert", svg, "-o", out]
    if width:
        args[1:1] = ["-w", str(width)]
    if height:
        args[1:1] = ["-h", str(height)]
    subprocess.run(args, check=True)


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("--fonts", default=os.environ.get("NORSE_FONTS"))
    a.add_argument("--out", default=ROOT, help="the repository (or a copy) to write into")
    v = a.parse_args()
    if not v.fonts:
        sys.exit("say where the fonts are: --fonts <folder> (or NORSE_FONTS)")
    brand = os.path.join(v.out, "assets", "brand")
    icons = os.path.join(v.out, "assets", "icon")
    os.makedirs(brand, exist_ok=True)
    os.makedirs(icons, exist_ok=True)
    for dark, stem in ((False, "norseparacad-wordmark"), (True, "norseparacad-wordmark-dark")):
        text, ratio = wordmark(v.fonts, dark)
        svg = os.path.join(brand, stem + ".svg")
        with open(svg, "w") as f:
            f.write(text)
        png(svg, os.path.join(brand, stem + ".png"), width=1200)
        print(f"{stem}: ratio {ratio:.4f}")
    # the icon is drawn by hand (chosen design: an orange squircle with a white isometric block and
    # its three dimensions); only its PNG sizes are made here
    svg = os.path.join(icons, "norseparacad.svg")
    for size in ICON_SIZES:
        png(svg, os.path.join(icons, f"norseparacad-{size}.png"), width=size, height=size)


if __name__ == "__main__":
    main()
