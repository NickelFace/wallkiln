"""Makes signs.ttf, the font of the tests: squares for letters and emojis, drawn here, so nobody else's font is in it.

    python3 tests/fonts/signs.py
"""

from pathlib import Path

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def square(x0, y0, x1, y1):
    pen = TTGlyphPen(None)
    pen.moveTo((x0, y0))
    for p in ((x0, y1), (x1, y1), (x1, y0)):
        pen.lineTo(p)
    pen.closePath()
    return pen.glyph()


empty, whole = TTGlyphPen(None).glyph(), square(50, 0, 950, 900)
glyphs = {
    ".notdef": empty, "space": empty, "joiner": empty, "A": square(100, 0, 500, 700),
    "face": whole, "man": whole, "woman": whole, "girl": whole, "family": whole,
    "eyes": square(300, 500, 700, 600),
}
chars = {0x20: "space", 0x41: "A", 0x200D: "joiner", 0x1F600: "face", 0x1F468: "man", 0x1F469: "woman", 0x1F467: "girl"}
font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap(chars)
font.setupGlyf(glyphs)
font.setupHorizontalMetrics({name: (0 if name == "joiner" else 600 if name == "A" else 1000, 0) for name in glyphs})
font.setupHorizontalHeader(ascent=900, descent=-100)
font.setupNameTable({"familyName": "WallKiln test signs", "styleName": "Regular"})
font.setupOS2(sTypoAscender=900, sTypoDescender=-100, usWinAscent=900, usWinDescent=100)
font.setupPost(keepGlyphNames=False)
font.font["CPAL"] = buildCPAL([[(1, 0.8, 0, 1), (0, 0, 0, 1), (0, 0.6, 0, 1)]])
layers = {"face": [("face", 0), ("eyes", 1)], "family": [("family", 2)]}
layers.update({name: [(name, 0)] for name in ("man", "woman", "girl")})
font.font["COLR"] = buildCOLR(layers, version=0)
addOpenTypeFeaturesFromString(font.font, "feature ccmp { sub man joiner woman joiner girl by family; } ccmp;")
font.font["head"].created = font.font["head"].modified = 0
font.font.recalcTimestamp = False
font.save(Path(__file__).with_name("signs.ttf"))
