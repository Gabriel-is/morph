"""Make "Morph Stitch": every pixel of Pixelify Sans (SIL OFL 1.1, no reserved
name) becomes a cross-stitch X.
  uv run --no-project --with fonttools --with brotli python3 -I stitch_font.py var.ttf out.woff2
"""
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.pointInsidePen import PointInsidePen
from fontTools.pens.boundsPen import BoundsPen

CELL, OVER, ARM = 90.6, 101, 19  # grid step, drawn pixel size, half a thread

src, out = sys.argv[1:3]
f = instantiateVariableFont(TTFont(src), {"wght": 400})
gs, glyf = f.getGlyphSet(), f["glyf"]
new, off = {}, []


def thread(pen, x0, y0, x1, y1):
    """A stitch: a line from corner to corner with pointed-round ends."""
    dx, dy = x1 - x0, y1 - y0
    n = (dx * dx + dy * dy) ** 0.5
    ux, uy, w = dx / n, dy / n, ARM
    pts = [(x0 - ux * 8, y0 - uy * 8), (x0 + ux * 10 - uy * w, y0 + uy * 10 + ux * w), (x1 - ux * 10 - uy * w, y1 - uy * 10 + ux * w),
           (x1 + ux * 8, y1 + uy * 8), (x1 - ux * 10 + uy * w, y1 - uy * 10 - ux * w), (x0 + ux * 10 + uy * w, y0 + uy * 10 - ux * w)]
    pen.moveTo(tuple(map(round, pts[0])))
    for p in pts[1:]:
        pen.lineTo(tuple(map(round, p)))
    pen.closePath()


for name in f.getGlyphOrder():
    b = BoundsPen(gs)
    gs[name].draw(b)
    pen = TTGlyphPen(None)
    if b.bounds:
        x0, y0, x1, y1 = b.bounds
        cols, rows = max(1, round((x1 - x0 - 10) / CELL)), max(1, round((y1 - y0 - 10) / CELL))
        if abs(cols * CELL + 10 - (x1 - x0)) > 14 or abs(rows * CELL + 10 - (y1 - y0)) > 14:
            off.append(name)
        sx, sy = (x1 - x0) / (cols * CELL + 10), (y1 - y0) / (rows * CELL + 10)
        for j in range(rows):
            for i in range(cols):
                cx, cy = x0 + (i * CELL + OVER / 2) * sx, y0 + (j * CELL + OVER / 2) * sy
                p = PointInsidePen(gs, (cx, cy))
                gs[name].draw(p)
                if p.getResult():
                    r = 34
                    thread(pen, cx - r, cy - r, cx + r, cy + r)
                    thread(pen, cx - r, cy + r, cx + r, cy - r)
    new[name] = pen.glyph()
# Upstream maps the Ukrainian letter ge with upturn to a Y. Draw it: ge plus
# one stitch above its right end.
cmap = f.getBestCmap()
for code, base in ((0x491, 0x433), (0x490, 0x413)):
    pen = TTGlyphPen(gs)
    b = BoundsPen(gs)
    gs[cmap[base]].draw(b)
    g = new[cmap[base]]
    start = 0
    for end in g.endPtsOfContours:
        pts = list(g.coordinates[start:end + 1])
        pen.moveTo(pts[0])
        for p in pts[1:]:
            pen.lineTo(p)
        pen.closePath()
        start = end + 1
    cx, cy = b.bounds[2] - OVER / 2, b.bounds[3] + CELL - OVER / 2
    thread(pen, cx - 34, cy - 34, cx + 34, cy + 34)
    thread(pen, cx - 34, cy + 34, cx + 34, cy - 34)
    new[cmap[code]] = pen.glyph()
    f["hmtx"][cmap[code]] = f["hmtx"][cmap[base]]
for name, g in new.items():
    glyf[name] = g
    f["hmtx"][name] = (f["hmtx"][name][0], 0)
for name in new:
    glyf[name].recalcBounds(glyf)
    f["hmtx"][name] = (f["hmtx"][name][0], getattr(glyf[name], "xMin", 0) or 0)
for r in list(f["name"].names):
    if r.nameID in (1, 3, 4, 6, 16, 17, 25):
        f["name"].removeNames(nameID=r.nameID)
for i, s in {1: "Morph Stitch", 2: "Regular", 3: "Morph Stitch 1", 4: "Morph Stitch", 6: "MorphStitch-Regular",
             10: "Pixelify Sans (OFL 1.1) with every pixel redrawn as a cross-stitch, by lab/sweater-mode/tools/stitch_font.py"}.items():
    f["name"].setName(s, i, 3, 1, 0x409)
for t in ("fpgm", "prep", "cvt ", "gasp", "STAT", "DSIG"):
    if t in f:
        del f[t]
f.flavor = "woff2"
f.save(out)
print(len(new), "glyphs; off the grid:", len(off), off[:12])
