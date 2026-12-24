#!/usr/bin/env python3
"""Regenerates font/oldhud.woff2, the face compiled into the plugin, from Antonio.

The old HUD was drawn in the game's own HUD face, which is licensed and cannot be shipped. This
takes the closest open one (Antonio, SIL OFL 1.1) and gives it the original's proportions: how
wide and how tall each character is, how thick its strokes are, and how much room it takes. Those
are measurements, and they are all that is taken. Every outline is Antonio's own, stretched to
fit, except the vertical bar, which is a rectangle.

    pip install fonttools==4.69.1 brotli==1.2.1
    tools/build_font.py
"""
import os
import unicodedata

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables.TupleVariation import TupleVariation
from fontTools.varLib import instancer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "font", "Antonio-latin-wght.woff2")
OUT = os.path.join(ROOT, "font", "oldhud.woff2")
FAMILY = "GTAWOldHudCondensed"

# Everything below is in thousandths of the height of the capitals.
#
# The original's proportions: each character's advance, then where its ink starts and stops
# across, then where it starts and stops going up.
# The en dash is the exception. The game had one of its own, so it is measured on a screenshot.
PROPORTIONS = r"""
! 299 77 222 0 1061  " 410 55 354 633 1000  # 667 17 641 74 936  $ 541 57 480 -15 1015
% 871 43 828 -5 1005  & 721 46 689 -12 1071  ' 233 55 178 633 1000  ( 385 54 382 -178 1178
) 385 2 330 -178 1178  * 514 31 483 638 1074  + 555 43 512 97 750  , 258 52 206 -181 158
- 328 43 285 360 486  . 258 52 206 0 158  / 367 0 371 0 1061  0 537 54 483 -12 1012
1 322 5 253 0 1000  2 486 38 452 0 1012  3 502 37 459 -12 1012  4 534 14 509 0 1000
5 515 43 468 -12 1000  6 531 54 477 -12 1012  7 465 23 445 0 1000  8 532 43 488 -12 1012
9 531 54 477 -12 1012  : 258 52 206 0 762  ; 258 52 206 -181 762  < 535 58 483 84 761
= 580 55 525 212 638  > 535 52 477 84 761  ? 495 37 452 0 1069  @ 888 61 827 -75 992
A 479 0 479 0 1000  B 534 69 494 0 1000  C 508 54 469 -12 1012  D 552 69 498 0 1000
E 422 69 397 0 1000  F 405 69 397 0 1000  G 520 54 472 -12 1012  H 574 69 505 0 1000
I 270 69 201 0 1000  J 489 15 434 -12 1000  K 514 69 515 0 1000  L 406 69 397 0 1000
M 788 69 719 0 1000  N 597 69 528 0 1000  O 537 54 483 -12 1012  P 523 69 492 0 1000
Q 548 54 498 -130 1012  R 541 69 506 0 1000  S 502 31 468 -12 1012  T 423 2 422 0 1000
U 543 60 483 -12 1000  V 488 5 483 0 1000  W 767 5 762 0 1000  X 472 5 468 0 1000
Y 472 -3 475 0 1000  Z 443 8 426 0 1000  [ 402 104 383 -178 1178  \ 367 -5 367 0 1061
] 402 18 298 -178 1178  ^ 554 38 515 575 1000  _ 537 0 537 -232 -106  ` 640 155 445 925 1127
a 485 12 448 -12 802  b 525 55 479 -12 1061  c 471 41 443 -12 802  d 525 46 469 -12 1061
e 503 41 463 -12 802  f 288 14 307 0 1062  g 525 46 469 -299 802  h 517 55 466 0 1061
i 241 55 186 0 1061  j 241 -55 186 -296 1061  k 512 55 511 0 1061  l 241 55 186 0 1061
m 785 55 735 0 802  n 517 55 466 0 802  o 506 41 465 -12 802  p 525 55 479 -291 802
q 525 46 469 -291 802  r 362 55 359 0 796  s 468 21 445 -12 802  t 321 12 311 -1 977
u 517 51 462 -12 790  v 451 5 446 0 790  w 739 5 735 0 790  x 457 3 454 0 790
y 451 5 446 -294 790  z 379 6 373 0 790  { 420 28 402 -179 1179  } 420 18 393 -179 1179
~ 544 49 496 397 603  – 492 49 487 362 486  — 572 43 529 360 486  | 282 92 190 0 1061
"""
# The space has no ink to measure, only the gap it left on the screenshots.
SPACE = 235
# How thick its upright strokes are, and how tall its small letters are.
STEM, X_HEIGHT = 131, 790
# The old HUD drew it this much wider than it was designed. Screenshots at 1280x720 and 1600x900
# agree on it.
WIDER = 1.01

# Antonio's own small letters are taller, and its tails shorter. A tail keeps the thickness of the
# stroke at the end of it, and only what is above that is stretched.
ANTONIO_X_HEIGHT = 852
TAILED, TAIL = "gjpqy", 105
# How much Antonio is stretched where there is no measurement to go by.
USUAL = 1.09


class Antonio:
    """Antonio at one weight."""

    made = {}

    @classmethod
    def at(cls, weight):
        weight = max(100, min(700, weight))
        if weight not in cls.made:
            cls.made[weight] = cls(weight)
        return cls.made[weight]

    def __init__(self, weight):
        font = instancer.instantiateVariableFont(TTFont(SRC), {"wght": weight})
        self.glyphs, self.hmtx = font.getGlyphSet(), font["hmtx"]
        self.unit = font["OS/2"].sCapHeight / 1000
        # An l is nothing but an upright stroke.
        left, _, right, _ = self.bounds(font.getBestCmap()[ord("l")])
        self.stem = right - left

    def bounds(self, name):
        pen = BoundsPen(self.glyphs)
        self.glyphs[name].draw(pen)
        return [v / self.unit for v in pen.bounds]

    def advance(self, name):
        return self.hmtx[name][0] / self.unit

    def outline(self, name):
        pen = DecomposingRecordingPen(self.glyphs)
        self.glyphs[name].draw(pen)
        return [(op, [(x / self.unit, y / self.unit) for x, y in points])
                for op, points in pen.value]


def masters(scale):
    """Antonio at the lightest weight, the old HUD's own and the heaviest, for a character that is
    going to be stretched by this much. Stretching thickens the strokes, so it starts lighter."""
    own = min(range(100, 701, 10), key=lambda w: abs(Antonio.at(w).stem * scale - STEM * WIDER))
    return Antonio.at(own - 250), Antonio.at(own), Antonio.at(own + 220)


def through(*anchors):
    """The line through these (from, to) pairs, carried on past both ends."""
    def at(v):
        i = 0
        while i < len(anchors) - 2 and v > anchors[i + 1][0]:
            i += 1
        (a, x), (b, y) = anchors[i], anchors[i + 1]
        return x + (v - a) * (y - x) / (b - a)
    return at


def heights(ch, bottom, top, low, high):
    """Antonio's heights to the original's, for a character that runs from bottom to top in one
    and from low to high in the other."""
    if not ch.islower():
        return through((bottom, low), (top, high))
    anchors = [(0, 0), (ANTONIO_X_HEIGHT, X_HEIGHT)]
    if ch in TAILED:
        anchors = [(bottom, low), (bottom + TAIL, low + TAIL)] + anchors
    if top > ANTONIO_X_HEIGHT + 60:
        anchors.append((top, high))
    return through(*anchors)


def move(outline, across, up):
    return [(op, [(across(x), up(y)) for x, y in points]) for op, points in outline]


def fit(ch, name, advance, left, right, low, high):
    """A character with these proportions: its outline, advance and middle at each weight."""
    left, right, advance = left * WIDER, right * WIDER, advance * WIDER
    scale = USUAL
    for _ in range(6):
        own = masters(scale)[1]
        x0, _, x1, _ = own.bounds(name)
        scale = (right - left) / (x1 - x0)
    out = []
    for face in masters(scale):
        x0, y0, x1, y1 = face.bounds(name)
        room = (face.advance(name) - own.advance(name)) * scale
        middle = (left + right + room) / 2
        out.append((move(face.outline(name),
                         lambda x: middle + (x - (x0 + x1) / 2) * scale,
                         heights(ch, y0, y1, low, high)), advance + room, middle))
    return out


def stretch(ch, name):
    """A character there is no measurement of, stretched as much as the rest were."""
    own = masters(USUAL)[1]
    x0, y0, x1, y1 = own.bounds(name)
    x0, x1, advance = (v * USUAL / WIDER for v in (x0, x1, own.advance(name)))
    return fit(ch, name, advance, x0, x1, y0, y1)


def accent(name, plain, base, mark):
    """A letter with a mark on it: the letter as it was fitted, and Antonio's mark over it."""
    lower = X_HEIGHT - ANTONIO_X_HEIGHT if base.islower() and unicodedata.combining(mark) > 219 \
        else 0
    out = []
    for face, (letter, advance, middle) in zip(masters(1), fitted_letters[plain]):
        x0, _, x1, _ = face.bounds(plain)
        # The letter's own contours come first.
        skip = sum(op == "moveTo" for op, _ in face.outline(plain))
        marks = []
        for op, points in face.outline(name):
            skip -= op == "moveTo"
            if skip < 0:
                marks.append((op, points))
        out.append((letter + move(marks, lambda x: x - (x0 + x1) / 2 + middle,
                                  lambda y: y + lower), advance, middle))
    return out


def bar(advance, left, right, low, high):
    left, right, advance = left * WIDER, right * WIDER, advance * WIDER
    box = [("moveTo", [(left, low)]), ("lineTo", [(left, high)]), ("lineTo", [(right, high)]),
           ("lineTo", [(right, low)]), ("closePath", [])]
    return [(box, advance, (left + right) / 2)] * 3


fitted_letters = {}


def main():
    source = TTFont(SRC)
    cmap, cap = source.getBestCmap(), source["OS/2"].sCapHeight
    unit = cap / 1000

    drawn = {}
    entries = [e.split() for line in PROPORTIONS.split("\n") for e in line.split("  ") if e]
    for ch, *numbers in entries:
        numbers, name = [int(n) for n in numbers], cmap[ord(ch)]
        drawn[name] = bar(*numbers) if ch == "|" else fit(ch, name, *numbers)
        if ch == "i":
            dotless = cmap[0x131]
            drawn[dotless] = fit("i", dotless, *numbers[:3], 0, X_HEIGHT)
    fitted_letters.update(drawn)

    for code, name in cmap.items():
        ch = chr(code)
        if name in drawn:
            continue
        base, *marks = unicodedata.normalize("NFD", ch)
        if ch.isspace() or not Antonio.at(400).glyphs[name].width or unicodedata.combining(ch):
            drawn[name] = [([], SPACE * WIDER if ch.isspace() else 0, 0)] * 3
        elif len(marks) == 1:
            drawn[name] = accent(name, cmap[0x131 if base == "i" else ord(base)], base, marks[0])
        else:
            drawn[name] = stretch(ch, name)

    glyphs, metrics, variations = {".notdef": TTGlyphPen(None).glyph()}, {".notdef": (cap // 2, 0)}, {}
    for name, weights in drawn.items():
        shapes = []
        for outline, advance, _ in weights:
            pen = TTGlyphPen(None)
            for op, points in outline:
                getattr(pen, op)(*[(round(x * unit), round(y * unit)) for x, y in points])
            shapes.append((pen.glyph(), round(advance * unit)))
        (light, a), (own, b), (heavy, c) = shapes
        glyphs[name], metrics[name] = own, (b, 0)
        points = [list(getattr(g, "coordinates", [])) for g in (light, own, heavy)]
        assert len({len(p) for p in points}) == 1, name
        variations[name] = [
            TupleVariation({"wght": axis}, [(x - u, y - v) for (x, y), (u, v) in zip(p, points[1])]
                           + [(0, 0), (wide - b, 0), (0, 0), (0, 0)])
            for axis, p, wide in (((-1, -1, 0), points[0], a), ((0, 1, 1), points[2], c))]

    font = FontBuilder(source["head"].unitsPerEm)
    font.setupGlyphOrder(list(glyphs))
    font.setupCharacterMap(cmap)
    font.setupGlyf(glyphs)
    glyf = font.font["glyf"]
    font.setupHorizontalMetrics(
        {name: (wide, getattr(glyf[name], "xMin", 0)) for name, (wide, _) in metrics.items()})
    font.setupHorizontalHeader(ascent=source["hhea"].ascent, descent=source["hhea"].descent)
    font.setupNameTable({})
    font.setupFvar([("wght", 200, 400, 700, "Weight")], [])
    font.setupGvar(variations)
    font.font["OS/2"] = source["OS/2"]
    font.setupPost(keepGlyphNames=False)

    names = font.font["name"]
    for old in source["name"].names:
        if old.nameID in (0, 13, 14):
            names.setName(str(old), old.nameID, 3, 1, 0x409)
    for nid, text in ((1, FAMILY), (2, "Regular"), (3, FAMILY + ";from Antonio 1.002"),
                      (4, FAMILY), (6, FAMILY),
                      (10, "Antonio with its proportions, weight and spacing adjusted. SIL OFL 1.1.")):
        names.setName(text, nid, 3, 1, 0x409)

    # The same input gives the same file, whenever it is built.
    font.font.recalcTimestamp = False
    for field in ("created", "modified"):
        setattr(font.font["head"], field, getattr(source["head"], field))
    font.font.flavor = "woff2"
    font.save(OUT)
    print(f"{OUT}: {os.path.getsize(OUT)} bytes, {len(cmap)} characters")


if __name__ == "__main__":
    main()
