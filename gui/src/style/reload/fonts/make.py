"""Makes the two Inter Tight files from Google Fonts' variable one ([README.md](README.md)):

    uv run --no-project --with fonttools --with skia-pathops python make.py 'InterTight-Italic[wght].ttf' .

- InterTight-BlackItalic.ttf: its Black, the overlaps of each letter's strokes removed, so an outline of a letter has
  no lines inside it.
- InterTight-Lean.ttf: the same letters leaning 18 degrees, as the progress bar does, for
  the status words alone: Basic Latin and the punctuation Phantom writes.
"""

import math
import sys

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import OverlapMode, instantiateVariableFont

LEAN = 18.0
LEAN_NAME = "Inter Tight Lean"

source, out = sys.argv[1:3]
black = instantiateVariableFont(TTFont(source), {"wght": 900}, overlap=OverlapMode.REMOVE)
black["OS/2"].usWeightClass = 900
black.save(f"{out}/InterTight-BlackItalic.ttf")

lean = TTFont(f"{out}/InterTight-BlackItalic.ttf")
options = Options()
options.layout_features = ["kern", "mark", "mkmk", "ccmp"]
options.hinting = False
options.name_IDs = ["*"]
subsetter = Subsetter(options)
subsetter.populate(unicodes=[*range(0x20, 0x7F), 0xA0, 0xB7, *range(0x2013, 0x201E), 0x2026])
subsetter.subset(lean)
own = -lean["post"].italicAngle
shear = math.tan(math.radians(LEAN)) - math.tan(math.radians(own))
glyphs, glyf = lean.getGlyphSet(), lean["glyf"]
drawn = {}
for name in lean.getGlyphOrder():
    pen = TTGlyphPen(None)
    # Composites are drawn whole: a part sheared again by its parent would lean twice.
    whole = DecomposingRecordingPen(glyphs)
    glyphs[name].draw(whole)
    whole.replay(TransformPen(pen, (1, 0, shear, 1, 0, 0)))
    drawn[name] = pen.glyph()
for name, glyph in drawn.items():
    glyf[name] = glyph
    glyph.recalcBounds(glyf)
    advance, _ = lean["hmtx"][name]
    lean["hmtx"][name] = (advance, getattr(glyph, "xMin", 0))
# Letters this heavy and this close need more between words.
advance, side = lean["hmtx"]["space"]
lean["hmtx"]["space"] = (advance + round(0.09 * lean["head"].unitsPerEm), side)
lean["post"].italicAngle = -LEAN
for record in list(lean["name"].names):
    if record.nameID in (1, 16):
        record.string = LEAN_NAME
    elif record.nameID in (3, 4, 6):
        record.string = LEAN_NAME.replace(" ", "") if record.nameID == 6 else LEAN_NAME
lean.save(f"{out}/InterTight-Lean.ttf")