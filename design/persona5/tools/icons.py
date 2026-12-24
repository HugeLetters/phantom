#!/usr/bin/env -S uv run --with shapely --with pillow python
"""Phantom Thieves' icons (#1012), cut from paper: writes src/foundation/icon_shapes.rs.

    uv run --with shapely --with pillow python tools/icons.py [preview.png]

Every icon is drawn once, in a 24 x 24 box with y down, as a solid `body`, the `sign` cut out of it and
parts laid `over` it with a gap round them. The three styles are made from that one drawing:
  1 cut-outs   the solid body with its sign cut through
  2 blades     the body as an uneven outline, thick on one side, the sign in thin strokes
  3 scraps     style 1 reversed out of a scrap of paper of its own
The rule: straight cuts only, no rounding, no two edges parallel, strokes thicker at one end, one sign
an icon, no slit thinner than 1.8 units (1 point at 14).
Light, Dark and Both are the approved chips' own sun, moon and half disc in every style.
"""
import math
import pathlib
import random
import sys

from shapely import affinity
from shapely.geometry import GeometryCollection, MultiPolygon, Polygon
from shapely.ops import unary_union as union

MITRE = dict(join_style="mitre", mitre_limit=3.0)


def poly(*pts):
    return Polygon(pts).buffer(0)


def grow(g, d):
    return g.buffer(d, **MITRE)


def wedge(a, b, wa, wb=None):
    """A stroke from a to b, wa wide at a and wb at b."""
    wb = wa if wb is None else wb
    dx, dy = b[0] - a[0], b[1] - a[1]
    n = math.hypot(dx, dy)
    nx, ny = -dy / n / 2, dx / n / 2
    return poly((a[0] + nx * wa, a[1] + ny * wa), (b[0] + nx * wb, b[1] + ny * wb), (b[0] - nx * wb, b[1] - ny * wb), (a[0] - nx * wa, a[1] - ny * wa))


def ngon(cx, cy, r, n=9, turn=0.2, wobble=0.0, seed=1):
    rnd = random.Random(seed)
    return poly(*[(cx + math.cos(turn + i * math.tau / n) * r * (1 + wobble * (rnd.random() - 0.5)), cy + math.sin(turn + i * math.tau / n) * r * (1 + wobble * (rnd.random() - 0.5))) for i in range(n)])


def cross(cx, cy, s, a=3.2, b=4.0):
    return union([wedge((cx - s, cy - s * 0.92), (cx + s * 1.04, cy + s), a, b), wedge((cx + s * 0.94, cy - s), (cx - s, cy + s * 0.96), a, b)])


def plus(cx, cy, s, a=3.2, b=4.0):
    return union([wedge((cx - s, cy + 0.4), (cx + s, cy - 0.4), a, b), wedge((cx + 0.3, cy - s), (cx - 0.3, cy + s), a, b)])


def minus(cx, cy, s, a=3.2, b=4.0):
    return wedge((cx - s, cy + 0.35), (cx + s, cy - 0.35), a, b)


def check(cx, cy, s):
    """Its short arm starts narrow, its long one ends wide."""
    k = [(-1.02, 0.12), (-0.66, -0.24), (-0.27, 0.2), (0.74, -0.92), (1.12, -0.52), (-0.24, 0.86)]
    return poly(*[(cx + x * s, cy + y * s) for x, y in k])


def chevron(right=True):
    g = poly((8.6, 1.6), (18.6, 11.7), (8.0, 22.6), (4.8, 19.0), (11.4, 12.0), (5.6, 5.0))
    return g if right else affinity.scale(g, -1, 1, origin=(12, 12))


FOLDER = poly((1.6, 4.6), (9.6, 3.2), (11.8, 6.4), (22.6, 5.2), (21.6, 20.4), (2.6, 21.2))
PAGE = poly((4.0, 1.8), (14.2, 1.2), (20.4, 7.2), (19.6, 22.2), (3.4, 22.8))
LENS = lambda: ngon(10.2, 10.2, 9.0, 10, 0.25)
HANDLE = wedge((14.6, 14.6), (21.8, 21.8), 3.8, 5.4)


def noise(seed):
    """The sketch's own (src/noise.rs)."""
    m = 0xFFFFFFFF
    x = (seed * 747796405 + 2891336453) & m
    x = (((x >> ((x >> 28) + 4)) ^ x) * 277803737) & m
    return (((x >> 22) ^ x) & 0xFFFF) / 65535


# The notices' approved star: `burst(10, 10, 5.5, 10, 7, 0.3, 9)` in a box of 20.
STAR = poly(*[(12 + math.cos(0.3 + i * math.pi / 7) * r, 12 + math.sin(0.3 + i * math.pi / 7) * r) for i in range(14) for r in [12 * (0.8 + 0.2 * noise(9 + i)) if i % 2 == 0 else 6.6]])
BANG = union([poly((10.3, 6.4), (13.9, 6.1), (13.0, 13.4), (11.1, 13.5)), poly((10.9, 15.0), (13.2, 14.8), (13.1, 17.2), (11.0, 17.3))])


def bez(*segs):
    out = [segs[0]]
    for c1, c2, p in segs[1:]:
        a = out[-1]
        for i in range(1, 9):
            t = i / 8
            u = 1 - t
            out.append(tuple(u**3 * a[k] + 3 * u * u * t * c1[k] + 3 * u * t * t * c2[k] + t**3 * p[k] for k in (0, 1)))
    return out


def moon(cx, cy, r):
    p = lambda x, y: (cx + x * r, cy + y * r)
    return poly(*bez(p(0.35, -1.0), (p(-0.55, -1.0), p(-1.0, -0.4), p(-0.95, 0.15)), (p(-0.9, 0.75), p(-0.3, 1.1), p(0.25, 1.0)), (p(0.65, 0.93), p(0.9, 0.7), p(1.0, 0.35)), (p(0.45, 0.6), p(-0.1, 0.4), p(-0.25, -0.05)), (p(-0.38, -0.45), p(-0.1, -0.85), p(0.35, -1.0))))


def sun(cx, cy, r):
    parts = [ngon(cx, cy, r * 0.48, 18, 0)]
    for i in range(8):
        a = i * math.tau / 8 + 0.2
        p = lambda a, r: (cx + math.cos(a) * r, cy + math.sin(a) * r)
        parts.append(poly(p(a - 0.24, r * 0.62), p(a, r * 1.08), p(a + 0.24, r * 0.62)))
    return union(parts)


def both(cx, cy, r):
    ring = ngon(cx, cy, r, 40, 0).difference(ngon(cx, cy, r * 0.735, 40, 0))
    half = ngon(cx, cy, r * 0.81, 40, 0).intersection(poly((cx, 0), (0, 0), (0, 24), (cx, 24)))
    return union([ring, half])


def corners():
    c = [poly((1.6, 2.4), (9.6, 1.6), (9.4, 5.4), (5.8, 5.8), (5.4, 9.6), (1.9, 9.8))]
    return [affinity.rotate(c[0], k * 90, origin=(12, 12)) for k in range(4)]


ARROW_OUT = union([wedge((9.4, 15.0), (18.6, 5.6), 3.0, 3.8), poly((12.4, 1.8), (22.6, 1.2), (22.0, 11.8))])
MAG = union([ngon(15.0, 14.6, 5.9, 10, 0.25).difference(ngon(15.0, 14.6, 3.3, 10, 0.25)), wedge((18.4, 18.0), (23.0, 22.6), 3.2, 4.2)])
FRONT = poly((8.6, 7.6), (22.2, 6.6), (21.2, 22.0), (7.8, 22.8))
SCRAP = poly((2.0, 3.2), (22.4, 1.2), (21.0, 22.0), (0.9, 21.4))


class I:
    """body, minus sign, plus over (with `gap` units of air round it). `fine`: body is strokes already."""

    def __init__(self, body, sign=None, over=None, gap=1.8, fine=False, whole=False):
        self.body, self.sign, self.over, self.gap, self.fine, self.whole = body, sign, over, gap, fine, whole


ICONS = {
    # Phantom's list, `gui/src/ui/icon.rs`.
    "Copy": I(poly((1.8, 2.2), (15.6, 1.2), (15.0, 15.8), (2.2, 16.4)), over=FRONT),
    "Warning": I(STAR, BANG, whole=True),
    "Check": I(check(12, 12.4, 10.2), fine=True),
    "Light": I(sun(12, 12, 10.8), whole=True),
    "Dark": I(moon(12, 12, 9.0), whole=True),
    "Both": I(both(12, 12, 9.6), whole=True),
    "Resume": I(poly((4.6, 1.6), (21.6, 11.6), (4.0, 22.6))),
    "Pause": I(union([poly((3.8, 2.4), (10.2, 1.8), (9.4, 22.0), (3.2, 22.4)), poly((14.2, 1.8), (20.8, 1.2), (20.0, 22.2), (13.6, 21.8))])),
    "Verify": I(PAGE, check(11.7, 13.6, 5.8)),
    "CancelCheck": I(PAGE, cross(11.7, 13.8, 4.2, 2.6, 3.4)),
    "CancelMove": I(FOLDER, cross(12.0, 13.4, 4.0, 2.6, 3.4)),
    "Open": I(poly((2.2, 6.6), (17.6, 5.4), (18.6, 21.4), (3.0, 22.4)), over=ARROW_OUT),
    "Folder": I(FOLDER, wedge((0, 11.0), (24, 9.6), 1.8)),
    "Drive": I(poly((5.0, 4.4), (19.4, 3.6), (22.8, 11.8), (22.2, 20.8), (1.8, 21.4), (1.2, 12.4)), union([wedge((0, 13.4), (24, 12.2), 1.8), poly((5.0, 16.4), (8.2, 16.2), (8.0, 18.9), (5.1, 19.0)), poly((10.4, 16.2), (13.6, 16.0), (13.4, 18.7), (10.5, 18.8))])),
    "Reveal": I(FOLDER.difference(grow(poly((15.0, 8.6), (24, 8.6), (24, 24), (9.6, 24), (9.6, 14)), 0.4)), over=MAG, gap=1.6),
    "MoveTo": I(FOLDER, union([wedge((-1, 13.8), (11.0, 13.4), 3.0, 3.4), poly((9.6, 8.4), (17.4, 13.0), (10.2, 18.4))])),
    "Rename": I(poly((1.6, 22.4), (3.8, 14.2), (15.6, 1.6), (22.4, 8.0), (10.2, 20.4)), wedge((9.4, 3.6), (20.6, 14.2), 1.8)),
    "Remove": I(union([wedge((1.8, 4.8), (22.2, 3.8), 3.8, 4.6), wedge((1.8, 12.2), (11.4, 11.8), 4.0, 4.4), wedge((1.8, 19.8), (11.4, 19.6), 4.0, 4.4), wedge((14.0, 16.0), (22.8, 15.2), 4.2, 5.2)]), fine=True),
    "Trash": I(union([poly((1.6, 5.4), (8.0, 4.8), (9.0, 1.6), (15.4, 1.2), (16.4, 4.2), (22.4, 3.8), (22.6, 7.6), (1.8, 8.8)), poly((3.4, 10.6), (20.6, 9.6), (18.6, 22.4), (5.8, 22.8))]), union([wedge((9.2, 12.6), (9.8, 20.0), 2.0), wedge((14.8, 12.2), (14.4, 19.8), 2.0)])),
    "AddFile": I(PAGE, plus(11.7, 13.8, 4.6, 2.8, 3.4)),
    "Undo": I(poly((1.2, 8.8), (9.4, 1.0), (9.8, 6.2), (16.4, 6.4), (21.4, 9.4), (22.8, 14.2), (20.8, 19.4), (15.8, 22.4), (7.6, 22.8), (7.0, 18.2), (14.4, 17.8), (17.4, 16.0), (18.0, 13.8), (16.8, 11.8), (14.0, 11.0), (9.8, 11.2), (9.2, 16.6)), fine=True),
    "Search": I(union([LENS().difference(ngon(10.2, 10.2, 4.9, 9, 0.5)), HANDLE]), fine=True),
    "ZoomIn": I(LENS(), plus(10.2, 10.2, 5.2, 2.8, 3.4), over=HANDLE, gap=0),
    "ZoomOut": I(LENS(), minus(10.2, 10.2, 5.2, 2.8, 3.4), over=HANDLE, gap=0),
    "ActualSize": I(union(corners()), fine=True),
    "Done": I(SCRAP, check(11.6, 12.0, 7.4)),
    "Info": I(SCRAP, union([poly((9.8, 9.8), (13.8, 9.4), (13.2, 18.6), (10.2, 18.8)), poly((9.9, 4.6), (13.6, 4.3), (13.4, 7.6), (10.0, 7.8))])),
    "Error": I(STAR, BANG, whole=True),
    "Close": I(cross(12, 12, 8.4, 4.0, 5.2), fine=True),
    "Previous": I(chevron(False), fine=True),
    "Next": I(chevron(), fine=True),
    "ResumeSolid": I(poly((4.6, 1.6), (21.6, 11.6), (4.0, 22.6)), fine=True, whole=True),
    "PauseSolid": I(union([poly((3.8, 2.4), (10.2, 1.8), (9.4, 22.0), (3.2, 22.4)), poly((14.2, 1.8), (20.8, 1.2), (20.0, 22.2), (13.6, 21.8))]), whole=True),
    "Menu": I(union([wedge((1.6, 5.0), (22.6, 3.8), 3.6, 4.4), wedge((2.4, 12.4), (21.6, 11.6), 4.4, 3.6), wedge((1.2, 20.0), (22.0, 19.2), 3.6, 4.4)]), fine=True),
    # What bypasses that list today.
    "SortUp": I(poly((12.8, 3.4), (22.6, 18.0), (12.4, 15.2), (1.6, 19.4)), whole=True),
    "SortDown": I(poly((11.2, 20.6), (1.4, 6.0), (11.6, 8.8), (22.4, 4.6)), whole=True),
    "ChevronRight": I(chevron(), fine=True),
    "ChevronDown": I(affinity.rotate(chevron(), 90, origin=(12, 12)), fine=True),
    "Minus": I(minus(12, 12, 9.6, 4.4, 5.6), fine=True),
    "Plus": I(plus(12, 12, 9.6, 4.4, 5.6), fine=True),
}


def cutout(i):
    g = i.body
    if i.sign is not None:
        g = g.difference(i.sign)
    if i.over is not None:
        g = g.difference(grow(i.over, i.gap)).union(i.over)
    return g


def hollow(g, t=2.0):
    """g as an outline, thick at the lower right and thin at the upper left."""
    parts = g.geoms if isinstance(g, MultiPolygon) else [g]
    out = []
    for p in parts:
        inner = affinity.translate(grow(Polygon(p.exterior), -t), -0.45, -0.45)
        out.append(p.difference(inner))
    return union(out)


def thin(g, d=0.55):
    s = grow(g, -d)
    return g if s.is_empty else s


def blade(i):
    if i.whole:
        return cutout(i)
    if i.fine:
        return thin(i.body, 0.85)
    g = hollow(i.body)
    if i.sign is not None:
        sign = i.sign.intersection(i.body)
        g = g.union(thin(sign, 0.3)) if i is not ICONS["Drive"] else g.union(sign)
    if i.over is not None:
        g = g.difference(grow(i.over, i.gap * 0.7)).union(thin(i.over, 0.45) if i.gap else i.over)
    return g


def scrap(i, name):
    rnd = random.Random(name)
    r = lambda: rnd.random() * 1.8
    tile = poly((r(), 0.2 + r()), (24 - r(), r()), (24 - r(), 23.8 - r()), (r(), 24 - r()))
    g = affinity.rotate(affinity.scale(cutout(i), 0.68, 0.68, origin=(12, 12)), (rnd.random() - 0.5) * 14, origin=(12, 12))
    return tile.difference(g)


def leaned(g):
    return affinity.affine_transform(g, [1, -0.07, 0, 1, 0.84, 0])


def polygons(g):
    if isinstance(g, Polygon):
        return [g]
    return [p for p in g.geoms if isinstance(p, Polygon) and p.area > 0.15]


def rings(g):
    out = []
    for p in polygons(g):
        out.append(list(p.exterior.coords)[:-1])
        out += [list(h.coords)[:-1] for h in p.interiors]
    return out


STYLES = {1: {}, 2: {}, 3: {}}
for name, i in ICONS.items():
    lean = (lambda g: g) if name in ("Light", "Dark", "Both", "Warning", "Error") else leaned
    STYLES[1][name] = lean(cutout(i)).simplify(0.02)
    STYLES[2][name] = lean(blade(i)).simplify(0.02)
    STYLES[3][name] = scrap(i, name).simplify(0.02)

# The die-cut edge round a button's icon: its outline grown in steps of 0.375 units, its holes filled.
STEP, STEPS = 0.375, 14
STICKERS = ["Menu", "Close", "Previous", "Next", "PauseSolid", "ResumeSolid", "Minus", "Plus", "Reveal"]


def sticker(g, d):
    # Close the gaps between an icon's parts first, so the edge is one shape.
    g = grow(grow(g, 1.4), -1.4)
    return union([Polygon(p.exterior) for p in polygons(grow(g, d))])


def rust():
    num = lambda v: f"{v:.2f}".rstrip("0").rstrip(".") + ("" if "." in f"{v:.2f}".rstrip("0").rstrip(".") else ".0")
    ring = lambda r: "&[" + ", ".join(f"[{num(x)}, {num(y)}]" for x, y in r) + "]"
    lit = lambda g: "&[" + ", ".join(ring(r) for r in rings(g)) + "]"
    names = list(ICONS)
    out = ["//! Made by tools/icons.py: don't edit. Each icon's rings in a 24 x 24 box, to be filled even-odd.", "", "#![cfg_attr(rustfmt, rustfmt_skip)]", "", "pub type Rings = &'static [&'static [[f32; 2]]];", "", "#[derive(Clone, Copy, Debug, PartialEq, Eq)]", "pub enum Icon {"]
    out += [f"    {n}," for n in names] + ["}", "", f"pub const ALL: [Icon; {len(names)}] = ["] + [f"    Icon::{n}," for n in names] + ["];", ""]
    out += ["/// The icon in a style: 1 cut-outs, 2 blades, 3 scraps.", "pub fn rings(icon: Icon, style: u8) -> Rings {", "    match (style, icon) {"]
    for s in (1, 2, 3):
        for n in names:
            pat = "_" if s == 3 else str(s)
            out.append(f"        ({pat}, Icon::{n}) => {lit(STYLES[s][n])},")
    out += ["    }", "}", "", "/// How far a step of [`sticker`] grows the icon, in the box's units.", f"pub const STEP: f32 = {STEP};", "", "/// The outline round a cut-out icon, grown by `step` + 1 steps, its holes filled.", "pub fn sticker(icon: Icon, step: usize) -> Rings {", "    let steps: &[Rings] = match icon {"]
    for n in STICKERS:
        out.append(f"        Icon::{n} => &[" + ", ".join(lit(sticker(STYLES[1][n], STEP * (k + 1)).simplify(0.02)) for k in range(STEPS)) + "],")
    out += ['        _ => panic!("{icon:?} is on no button"),', "    };", "    steps[step.min(steps.len() - 1)]", "}", ""]
    return "\n".join(out)


def preview(path):
    from PIL import Image, ImageDraw

    ss = 4
    cell, cols = 150, 10
    rows = (len(ICONS) + cols - 1) // cols
    img = Image.new("RGB", (cols * cell, rows * cell * 3), "#0b0b0b")

    def stamp(g, size, x, y):
        n = int(size * ss)
        m = Image.new("L", (n, n), 0)
        for p in polygons(g):
            d = Image.new("L", (n, n), 0)
            dr = ImageDraw.Draw(d)
            f = lambda c: [(a * n / 24, b * n / 24) for a, b in c]
            dr.polygon(f(p.exterior.coords), fill=255)
            for h in p.interiors:
                dr.polygon(f(h.coords), fill=0)
            from PIL import ImageChops

            m = ImageChops.lighter(m, d)
        m = m.resize((int(size), int(size)), Image.LANCZOS)
        img.paste((244, 242, 236), (int(x), int(y)), m)

    for s in (1, 2, 3):
        for k, n in enumerate(ICONS):
            x, y = k % cols * cell, ((s - 1) * rows + k // cols) * cell
            stamp(STYLES[s][n], 88, x + 6, y + 8)
            stamp(STYLES[s][n], 32, x + 104, y + 8)
            stamp(STYLES[s][n], 28, x + 104, y + 50)
            stamp(STYLES[s][n], 16, x + 104, y + 88)
            ImageDraw.Draw(img).text((x + 6, y + 110), n, fill="#999")
    img.save(path)


if __name__ == "__main__":
    here = pathlib.Path(__file__).resolve().parent
    (here.parent / "src/foundation/icon_shapes.rs").write_text(rust())
    if len(sys.argv) > 1:
        preview(sys.argv[1])