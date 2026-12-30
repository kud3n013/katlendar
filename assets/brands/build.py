#!/usr/bin/env python3
"""Builds brands.ttf, the font of service logos katlendar shows in the
settings and as the icon of a task list that comes from that service.

Each logo is a square SVG, most from Simple Icons (https://simpleicons.org,
CC0). A path becomes a glyph at a private-use code point, sized to sit beside
the Tabler icons. Google's and Microsoft's logos have four colours, so four
paths: each is a glyph of its own, and src/settings/logos.rs draws them over
each other. Run it again after adding a logo here:

    python3 assets/brands/build.py

and give the new code point a name in crates/katlendar-core/src/icons.rs.
"""

import re
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

HERE = Path(__file__).parent
# the logos, by the code point they get; add new ones at the end
LOGOS = [(0xF8E0, "todoist"), (0xF8E1, "nextcloud"), (0xF8E2, "clickup"), (0xF8E3, "github"), (0xF8E4, "obsidian"), (0xF8E5, "proton")]
LOGOS += [(0xF8E6 + i, f"google.{i}") for i in range(4)]
LOGOS += [(0xF8EA + i, f"microsoft.{i}") for i in range(4)]
EM = 1000
# an icon of assets/tabler is up to 880 wide and centred in its em; a filled
# logo of that size looks heavier, so it is drawn a little smaller
SIZE, LEFT, BOTTOM = 830, 85, 85


def glyph(name):
    # "google.2" is the third path of google.svg
    name, _, part = name.partition(".")
    svg = (HERE / f"{name}.svg").read_text()
    d = re.findall(r'<path[^>]* d="([^"]+)"', svg)[int(part or 0)]
    side = float(re.search(r'viewBox="0 0 (\d+) ', svg).group(1))
    pen = TTGlyphPen(None)
    scale = SIZE / side
    # SVG counts y downwards, fonts upwards
    flip = TransformPen(Cu2QuPen(pen, max_err=1.0, reverse_direction=True), (scale, 0, 0, -scale, LEFT, BOTTOM + SIZE))
    parse_path(d, flip)
    return pen.glyph()


def main():
    names = [".notdef"] + [n for _, n in LOGOS]
    fb = FontBuilder(EM, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap({cp: n for cp, n in LOGOS})
    glyphs = {".notdef": TTGlyphPen(None).glyph()}
    glyphs.update({n: glyph(n) for _, n in LOGOS})
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({n: (EM, getattr(glyphs[n], "xMin", 0)) for n in names})
    fb.setupHorizontalHeader(ascent=EM, descent=0)
    fb.setupNameTable({"familyName": "katlendar brands", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=EM, sTypoDescender=0, usWinAscent=EM, usWinDescent=0)
    fb.setupPost()
    fb.save(HERE / "brands.ttf")


if __name__ == "__main__":
    main()
