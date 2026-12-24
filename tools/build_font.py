#!/usr/bin/env python3
"""Regenerates font/oldhud.woff2, the face compiled into the plugin, from Antonio.

The old HUD was drawn in the game's own HUD face, which is licensed and cannot be shipped. This
takes the closest open one (Antonio, SIL OFL 1.1) and gives it the original's proportions: its
width, its stroke weight, and the gap it left between each pair of letters, all measured from
screenshots of the old HUD. Only spacing and scale are changed. No outline is copied from
anywhere; the one glyph drawn here, the vertical bar, is a rectangle.

    pip install fonttools==4.69.1 brotli==1.2.1
    tools/build_font.py
"""
import os

from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import GlyphCoordinates
from fontTools.ttLib.tables import ttProgram
from fontTools.varLib import instancer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "font", "Antonio-latin-wght.woff2")
OUT = os.path.join(ROOT, "font", "oldhud.woff2")
FAMILY = "GTAWOldHudCondensed"

# The Antonio weight the old HUD's strokes match. It is relabelled 400, so font_weight = 400 in
# a settings file means "what the old HUD looked like", with 200 to 700 around it.
WEIGHT = 640
WIDTH = 1.04

# Change to the space either side of a glyph, in thousandths of the cap height, as measured.
BEARINGS = """
$:-18,5 ,:-22,-10 .:-27,-36 /:-43,-47 0:-3,-32 1:-64,-50 2:-44,6 3:-19,-26 4:-14,5 5:-12,-13
6:-10,-18 7:-54,-20 8:1,-8 9:8,-21 ::-33,-24 A:-16,-13 B:-17,-7 C:0,-24 D:-3,-25 E:-9,-32
F:-17,-41 G:-17,-32 H:-10,-17 L:-7,-18 M:-17,-8 N:0,8 O:-10,-29 P:-8,-10 R:-10,-5 S:-11,-16 T:-3,-10
V:-38,-34 W:-39,-24 a:-45,-15 c:-58,-44 d:-22,-1 e:-25,-7 g:-13,-11 i:-31,-24 l:-32,-40 m:-17,-52
n:-28,-40 o:-26,-29 p:-32,-38 r:-17,-9 s:-27,-4 t:11,-22 u:-23,-35 v:-34,-16 y:-26,-16 -:75,-60
\u2013:-30,-75
"""
# Letters neither screenshot contains get the average of the ones they do.
CAPITAL, SMALL = (-13, -20), (-24, -27)
# The space, which has only an advance to change.
SPACE = -18

# Three marks the old HUD drew in other proportions: how much wider, and how much higher in
# thousandths of the cap height.
RESHAPED = {"%": (0.69, 0), "-": (0.88, 0), "\u2013": (1.45, 65)}

# The vertical bar, in cap heights: the two dividers beside the compass letter, and the fuel
# bars. left, width, bottom, top, advance.
BAR = (0.090, 0.095, 0.000, 1.067, 0.300)


def main():
    font = TTFont(SRC, recalcTimestamp=False)
    font = instancer.instantiateVariableFont(font, {"wght": (100, WEIGHT, 700)})
    axis = font["fvar"].axes[0]
    axis.minValue, axis.defaultValue, axis.maxValue = 200, 400, 700

    # HVAR only repeats what gvar's phantom points say, and would disagree once those are scaled.
    # The game does not kern this text, so neither do we.
    for tag in ("HVAR", "GPOS", "GSUB", "GDEF", "STAT"):
        if tag in font:
            del font[tag]

    cmap = font.getBestCmap()
    cap = font["OS/2"].sCapHeight
    glyf, gvar, hmtx = font["glyf"], font["gvar"], font["hmtx"]

    delta = {cmap[ord(c)]: SMALL if c.islower() else CAPITAL for c in map(chr, cmap) if c.isalnum()}
    delta[cmap[ord(" ")]] = (0, SPACE)
    for item in BEARINGS.split():
        ch, _, pair = item[0], item[1], item[2:]
        delta[cmap[ord(ch)]] = tuple(int(v) for v in pair.split(","))
    shift = {g: round(l * cap / 1000) for g, (l, _) in delta.items()}
    total = {g: round((l + r) * cap / 1000) for g, (l, r) in delta.items()}

    widths = {cmap[ord(c)]: WIDTH * wider for c, (wider, _) in RESHAPED.items()}
    raised = {cmap[ord(c)]: round(up * cap / 1000) for c, (_, up) in RESHAPED.items()}

    for name in font.getGlyphOrder():
        glyph = glyf[name]
        width = widths.get(name, WIDTH)
        advance, _ = hmtx[name]
        if glyph.isComposite():
            # An accented letter takes its base letter's spacing. The base's own outline has
            # already moved by that much, so only the accent has to follow it.
            base = glyph.components[0].glyphName
            for i, part in enumerate(glyph.components):
                if hasattr(part, "x"):
                    part.x = round(part.x * WIDTH)
                    if i > 0:
                        part.x += shift.get(base, 0) - shift.get(part.glyphName, 0)
            hmtx[name] = (round(advance * WIDTH) + total.get(base, 0), 0)
        else:
            if glyph.numberOfContours > 0:
                glyph.coordinates.scale((width, 1))
                glyph.coordinates.translate((shift.get(name, 0), raised.get(name, 0)))
                glyph.coordinates.toInt()
            hmtx[name] = (round(advance * width) + total.get(name, 0), 0)
        for var in gvar.variations.get(name, []):
            var.coordinates = [None if d is None else (round(d[0] * width), d[1])
                               for d in var.coordinates]

    bar = cmap[ord("|")]
    left, width, bottom, top, advance = (round(v * cap) for v in BAR)
    glyph = glyf[bar]
    glyph.numberOfContours = 1
    glyph.coordinates = GlyphCoordinates([(left, bottom), (left, top), (left + width, top),
                                          (left + width, bottom)])
    glyph.flags = bytearray([1, 1, 1, 1])
    glyph.endPtsOfContours = [3]
    glyph.program = ttProgram.Program()
    glyph.program.fromBytecode(b"")
    gvar.variations[bar] = []
    hmtx[bar] = (advance, left)

    for name in font.getGlyphOrder():
        glyph = glyf[name]
        glyph.recalcBounds(glyf)
        hmtx[name] = (hmtx[name][0], getattr(glyph, "xMin", 0) or 0)

    names = font["name"]
    names.names = [n for n in names.names if n.nameID in (0, 13, 14) or n.nameID >= 256]
    for nid, text in ((1, FAMILY), (2, "Regular"), (3, FAMILY + ";from Antonio 1.002"),
                      (4, FAMILY), (6, FAMILY),
                      (10, "Antonio with its width, weight and spacing adjusted. SIL OFL 1.1.")):
        names.setName(text, nid, 3, 1, 0x409)

    font.flavor = "woff2"
    font.save(OUT)
    print(f"{OUT}: {os.path.getsize(OUT)} bytes, {len(cmap)} characters")


if __name__ == "__main__":
    main()
