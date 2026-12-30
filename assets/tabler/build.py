#!/usr/bin/env python3
"""Builds tabler.ttf, the font of the icons katlendar shows, from the release
of Tabler Icons (https://tabler.io/icons, MIT) named below.

The icons are those crates/katlendar-core/src/icons.rs has: the comment behind
a code point is the Tabler name of what is drawn there. The code points are
katlendar's own, not Tabler's, and stay with their meaning for good, because a
task list keeps its icon as one in people's data. To add an icon, give it a
free code point there and its Tabler name as the comment, then run

    python3 assets/tabler/build.py

A few icons are drawn here instead (DRAWN), where Tabler has none that says the
same and can be read at 11 to 16 px; their names are not Tabler's.

It needs fontTools. The release is fetched from npm and checked against its
checksum, and nothing in it is run. A copy already here can be given instead:

    python3 assets/tabler/build.py icons-webfont-3.64.0.tgz

The same release gives the same font, byte for byte.
"""

import base64
import hashlib
import io
import math
import re
import sys
import tarfile
import urllib.request
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.recordingPen import RecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import flagOverlapSimple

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
# these are smaller than the others in Tabler's own drawing
SCALES = {
    "selector": 1.2,
    "chevrons-inward": 1.2,
    "pencil": 1.12,
}

# katlendar's own drawings, the way Tabler draws: SVG paths on 24 px, a 2 px
# line with round ends. They are put together from parts of Tabler's icons.
DRAWN = {
    # selector the other way round, to be its opposite
    "chevrons-inward": "M8 5l4 4l4 -4 M16 19l-4 -4l-4 4",
    # the tick inside the frame, where calendar-check has it on the corner
    "calendar-tick": "M4 7a2 2 0 0 1 2 -2h12a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2z"
    " M16 3v3 M8 3v3 M4 10h16 M9 15.5l2 2l4 -4",
    # stopwatch, crossed out like alarm-off
    "stopwatch-off": "M7.587 7.566a7 7 0 1 0 9.833 9.864 M18.77 14.785a7 7 0 0 0 -8.536 -8.56"
    " M14 3h-4 M17 8l1 -1 M3 3l18 18",
    # the cloud of cloud-download, open below, with one arrow going round
    "cloud-reload": "M21 10.5a3.4 3.4 0 0 0 -2.5 -4.5h-.7a5 4.5 0 0 0 -10.8 -1.5a4.4 4.4 0 0 0 -4 5.5"
    " M15.2 12.7A4.9 4.9 0 1 1 8.2 14.1 M8.9 17L8.2 14.1L5.3 14.8",
    # stack with more room between its two layers, which run together there
    "stack-open": "M12 3.5l-9 5l9 5l9 -5z M3 14.5l9 5l9 -5",
}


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


def lines(path):
    """An SVG path as lists of points, curves cut into short lines, and
    whether each is closed."""
    pen = RecordingPen()
    parse_path(path, pen)
    out = []
    for op, args in pen.value:
        if op == "moveTo":
            pts = [args[0]]
        elif op == "lineTo":
            pts.append(args[0])
        elif op == "curveTo":
            a, (b, c, d) = pts[-1], args
            for i in range(1, 13):
                t, u = i / 12, 1 - i / 12
                pts.append(tuple(
                    u**3 * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t**3 * d[k] for k in (0, 1)
                ))
        elif op in ("closePath", "endPath"):
            clean = [p for i, p in enumerate(pts) if i == 0 or math.dist(p, pts[i - 1]) > 1e-3]
            closed = op == "closePath"
            if closed and math.dist(clean[0], clean[-1]) < 1e-3:
                clean.pop()
            out.append((clean, closed))
        else:
            sys.exit(f"{op} in a drawing is not handled")
    return out


def side(pts, closed):
    """The outline one px to the side of a line, with round joins."""
    n, out = len(pts), []

    def normal(a, b):
        d = math.dist(a, b)
        return (b[1] - a[1]) / d, (a[0] - b[0]) / d

    for i, (x, y) in enumerate(pts):
        before = normal(pts[i - 1], pts[i]) if closed or i else None
        after = normal(pts[i], pts[(i + 1) % n]) if closed or i < n - 1 else None
        m, k = before or after, after or before
        turn = math.atan2(m[0] * k[1] - m[1] * k[0], m[0] * k[0] + m[1] * k[1])
        if turn > 0.35:  # the outside of a corner
            at, steps = math.atan2(m[1], m[0]), math.ceil(turn / 0.35)
            out += [(x + math.cos(at + turn * j / steps), y + math.sin(at + turn * j / steps)) for j in range(steps + 1)]
        else:
            f = 1 / (1 + m[0] * k[0] + m[1] * k[1])
            out.append((x + (m[0] + k[0]) * f, y + (m[1] + k[1]) * f))
    return out


def cap(a, b):
    """The half circle round the end b of the line from a, both ends left out."""
    at = math.atan2(a[0] - b[0], b[1] - a[1])
    return [(b[0] + math.cos(at + math.pi * j / 9), b[1] + math.sin(at + math.pi * j / 9)) for j in range(1, 9)]


def draw(path, pen):
    """Draws the outline of a path's 2 px line."""
    for pts, closed in lines(path):
        back = pts[::-1]
        if closed:
            contours = [side(pts, True), side(back, True)]
        else:
            contours = [side(pts, False) + cap(*pts[-2:]) + side(back, False) + cap(*back[-2:])]
        for c in contours:
            pen.moveTo(c[0])
            for p in c[1:]:
                pen.lineTo(p)
            pen.closePath()


def main():
    tar = release()
    css = tar.extractfile(NAMES).read().decode()
    theirs = {n: int(cp, 16) for n, cp in re.findall(r'\.ti-([a-z0-9-]+):before\s*\{\s*content: "\\([0-9a-f]+)"', css)}
    font = TTFont(io.BytesIO(tar.extractfile(FONT).read()))
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    icons = wanted()
    missing = [n for n in icons.values() if n not in theirs and n not in DRAWN]
    if missing:
        sys.exit(f"Tabler has no icon named {', '.join(missing)}")
    if twice := [n for n in DRAWN if n in theirs]:
        sys.exit(f"Tabler has an icon of its own named {', '.join(twice)}")

    down = font["hhea"].descent
    drawn = {".notdef": TTGlyphPen(None).glyph()}
    for name in icons.values():
        pen = TTGlyphPen(None)
        scale = SCALES.get(name, SCALE)
        move = EM / 2 * (1 - scale)
        if name in DRAWN:
            px = EM / 24 * scale
            draw(DRAWN[name], TransformPen(pen, (px, 0, 0, -px, move, EM - move)))
        else:
            # their em goes from -100 to 900, this one from 0 to 1000
            glyphs[cmap[theirs[name]]].draw(TransformPen(pen, (scale, 0, 0, scale, move, move - down * scale)))
        drawn[name] = pen.glyph()
        if name in DRAWN:
            # its lines lie over each other, which a font has to say
            drawn[name].flags[0] |= flagOverlapSimple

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
