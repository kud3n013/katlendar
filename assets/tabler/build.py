#!/usr/bin/env python3
"""Builds tabler.ttf, the font of the icons katlendar shows, from the release
of Tabler Icons (https://tabler.io/icons, MIT) named below.

The icons are those crates/katlendar-core/src/icons.rs has: the comment behind
a code point is the Tabler name of what is drawn there. The code points are
katlendar's own, not Tabler's, and stay with their meaning for good, because a
task list keeps its icon as one in people's data. To add an icon, give it a
free code point there and its Tabler name as the comment, then run

    python3 assets/tabler/build.py

It needs fontTools. The release is fetched from npm and checked against its
checksum, and nothing in it is run. A copy already here can be given instead:

    python3 assets/tabler/build.py icons-webfont-3.64.0.tgz

The same release gives the same font, byte for byte.
"""

import base64
import hashlib
import io
import re
import sys
import tarfile
import urllib.request
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parent
ICONS = HERE.parent.parent / "crates/katlendar-core/src/icons.rs"

VERSION = "3.64.0"
URL = f"https://registry.npmjs.org/@tabler/icons-webfont/-/icons-webfont-{VERSION}.tgz"
# npm's own checksum of that file
SHA512 = "Qn2ellbV1nCLUoDRjTHGZ1m5YVXJzcGn6vQHGLqOJ6mJynnv8e0llv+neRsp4m39fy+RNLqXpzq0Pn5Xuqd7+w=="
# the outline icons in their regular weight, a 2 px line on 24 px
FONT = "package/dist/fonts/tabler-icons-outline.ttf"
# which name has which code point there; the font's own glyph names are not
# all right, since one glyph can have several names
NAMES = "package/dist/tabler-icons-outline.css"

EM = 1000
# Tabler leaves 3 px free around most icons, so at a text's size they look
# small beside it; they are drawn this much larger around the middle
SCALE = 1.06


def release():
    if len(sys.argv) > 1:
        data = Path(sys.argv[1]).read_bytes()
    else:
        with urllib.request.urlopen(URL) as r:
            data = r.read()
    if base64.b64encode(hashlib.sha512(data).digest()).decode() != SHA512:
        sys.exit(f"not the release of Tabler Icons {VERSION}: its checksum differs")
    return tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")


def wanted():
    """The code points of icons.rs with the Tabler name each has."""
    out = {}
    for cp, name in re.findall(r'"\\u\{([0-9a-f]+)\}"[;,] // ([a-z0-9-]+)$', ICONS.read_text(), re.M):
        if out.setdefault(int(cp, 16), name) != name:
            sys.exit(f"U+{cp} has two names in icons.rs")
    return dict(sorted(out.items()))


def main():
    tar = release()
    css = tar.extractfile(NAMES).read().decode()
    theirs = {n: int(cp, 16) for n, cp in re.findall(r'\.ti-([a-z0-9-]+):before\s*\{\s*content: "\\([0-9a-f]+)"', css)}
    font = TTFont(io.BytesIO(tar.extractfile(FONT).read()))
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    icons = wanted()
    missing = [n for n in icons.values() if n not in theirs]
    if missing:
        sys.exit(f"Tabler has no icon named {', '.join(missing)}")

    # their em goes from -100 to 900, this one from 0 to 1000
    move = EM / 2 * (1 - SCALE)
    down = font["hhea"].descent
    drawn = {".notdef": TTGlyphPen(None).glyph()}
    for name in icons.values():
        pen = TTGlyphPen(None)
        glyphs[cmap[theirs[name]]].draw(TransformPen(pen, (SCALE, 0, 0, SCALE, move, move - down * SCALE)))
        drawn[name] = pen.glyph()

    order = list(drawn)
    fb = FontBuilder(EM, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(icons)
    fb.setupGlyf(drawn)
    fb.setupHorizontalMetrics({n: (EM, getattr(drawn[n], "xMin", 0)) for n in order})
    fb.setupHorizontalHeader(ascent=EM, descent=0)
    fb.setupNameTable({
        "copyright": f"Tabler Icons {VERSION}, copyright Paweł Kuna, MIT License",
        "familyName": "katlendar icons",
        "styleName": "Regular",
    })
    fb.setupOS2(sTypoAscender=EM, sTypoDescender=0, usWinAscent=EM, usWinDescent=0)
    fb.setupPost(keepGlyphNames=False)
    # no date of the build in it, so that it can be compared
    fb.font["head"].created = fb.font["head"].modified = 0
    fb.font.recalcTimestamp = False
    fb.save(HERE / "tabler.ttf")
    (HERE / "LICENSE").write_bytes(tar.extractfile("package/LICENSE").read())
    print(f"{len(icons)} icons, {(HERE / 'tabler.ttf').stat().st_size} bytes")


if __name__ == "__main__":
    main()
