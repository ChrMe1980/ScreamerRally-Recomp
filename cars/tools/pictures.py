"""The added cars' small pictures for the game's menus and race screens (used by each car's
sprites.py), and the arrows of the car list.

    python cars/tools/pictures.py          writes cars/arrows.spr

Drawn from the low-polygon car itself with the software renderer, in the manner of the 1997
cars' pictures; how those were measured: docs/re/cars.md, "Menu pictures". The files have the
game's own .SPR layout, and the port appends their pictures to the disc's MENUH.SPR and
GAMEH.SPR. Blue (0, 0, 255) is transparent, as in the game's.

The game stretches every picture upwards by 1.2 when it loads it, as it does its 3D scenes. So
nothing here is stretched: a car is drawn as its model is (render.py lowers the marked wheels).
"""
import os
import struct
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from render import Camera, Scene, load_car  # noqa: E402

# Where the 1997 cars' pictures were drawn from: 45 degrees round to the front of the right side,
# 11 degrees up, 2440 units from the car.
AT = (0, 170, 0)
EYE = (-1694, 636, -1694)
# The plates' lettering: Arial Black, leaning one pixel in three.
FONT = 'C:/Windows/Fonts/ariblk.ttf'
CAP = .716      # its capitals' height, of the font's size
LEAN = 1 / 3


def largest(m):
    """The largest connected piece of a mask, without stray pixels beside the car."""
    seed = np.zeros_like(m)
    ys, xs = np.nonzero(m)
    k = np.argmin(abs(ys - ys.mean()) + abs(xs - xs.mean()))
    seed[ys[k], xs[k]] = True
    n = 0
    while seed.sum() != n:
        n = seed.sum()
        for _ in range(16):
            g = seed.copy()
            g[1:] |= seed[:-1]
            g[:-1] |= seed[1:]
            g[:, 1:] |= seed[:, :-1]
            g[:, :-1] |= seed[:, 1:]
            seed = g & m
    return seed


def car_picture(car, eye, at, fov, width, sharp, taller=1.0):
    """The car alone, cropped, `width` pixels wide: (rgb, coverage)."""
    s = Scene(Camera(eye, at, fov, (900, 560)), background=((.35, .35, .38), (.35, .35, .38)), ss=2)
    s.car(car, state=0)
    a = largest(s.cls > 0).astype(np.float32)
    assert not (a[0].any() or a[-1].any() or a[:, 0].any() or a[:, -1].any()), 'the car leaves the picture'
    ys, xs = np.nonzero(a)
    y0, y1, x0, x1 = ys.min(), ys.max() + 1, xs.min(), xs.max() + 1
    rgb = np.clip(s.img[y0:y1, x0:x1], 0, 1)
    # the windows: nearly black to grey and without a tint, as in the game's pictures (their darkest
    # tenth, middle and lightest tenth: 8, 70, 148 of 255)
    glass = s.cls[y0:y1, x0:x1] == 2
    grey = rgb[glass] @ np.array([.30, .59, .11])
    low, mid, high = np.percentile(grey, (10, 50, 90))
    rgb[glass] = np.interp(grey, (0, low, mid, high, 1), (0, 8 / 255, 70 / 255, 148 / 255, .75))[:, None]
    rgb *= a[y0:y1, x0:x1, None]
    cov = a[y0:y1, x0:x1]
    h = max(1, round(width * (y1 - y0) / (x1 - x0) * taller))
    f = lambda c: np.asarray(Image.fromarray(c.astype(np.float32)).resize((width, h), Image.BOX))
    cv = f(cov)
    col = np.stack([f(rgb[..., k]) for k in range(3)], -1) / np.maximum(cv, 1e-3)[..., None]
    # sharper, without what lies outside the car; its outline goes over into black, as the game's do
    around = lambda c: sum(np.roll(np.pad(c, 1), d, a)[1:-1, 1:-1] for d in (1, -1) for a in (0, 1)) + 4 * c
    in_ = (cv > 0).astype(np.float32)
    blur = np.stack([around(col[..., k] * in_) for k in range(3)], -1) / np.maximum(around(in_), 1)[..., None]
    return np.clip(col + (col - blur) * 2 * sharp, 0, 1) * cv[..., None] ** 1.5, cv


# The names' S has slanting, pointed ends, unlike Arial Black's: its outline, drawn here, as runs
# of smooth curve with a corner between them. The capitals are 100 high, the baseline is y = 0.
S = [
    [(100, 85), (87, 95), (70, 100), (51, 100.5), (31, 97), (16, 89), (8, 78), (6.5, 66), (11, 54.5), (23, 47), (41, 41), (57, 34.5),
     (63, 28), (60.5, 21.5), (52, 18.5), (41, 19.5), (31, 23.5), (24, 30.5)],
    [(24, 30.5), (0, 17.5)],
    [(0, 17.5), (12, 7), (28, 1), (47, -1.5), (67, 0), (85, 7), (96, 19), (100, 33), (97.5, 48), (88.5, 57.5), (72, 63), (54, 66.5),
     (42.5, 70.5), (39, 74.5), (42.5, 79.5), (52, 82), (62, 80), (70.5, 75.5), (78, 71.5)],
    [(78, 71.5), (100, 85)],
]


def curve(points, n=12):
    """A smooth curve through the points."""
    p = np.array([points[0], *points, points[-1]], float)
    if len(points) == 2:
        return points
    t = np.arange(n)[:, None] / n
    out = [.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t ** 2 + (3 * b - a - 3 * c + d) * t ** 3) for a, b, c, d in zip(p, p[1:], p[2:], p[3:])]
    return [tuple(q) for q in np.concatenate(out)] + [points[-1]]


def letters(text, q, name):
    """The text upright, black on nothing: (picture, its pixels a letter's em `q`); the baseline's left
    end is at (q / 2, 3 q / 2). `name`: with the S, s and t of the plates' names."""
    font = ImageFont.truetype(FONT, q)
    im = Image.new('L', (int(font.getlength(text)) + 2 * q, 2 * q), 0)
    base = q * 3 // 2
    if not name:
        ImageDraw.Draw(im).text((q // 2, base), text, font=font, fill=255, anchor='ls')
        return im
    for i, c in enumerate(text):
        x = q / 2 + font.getlength(text[:i])
        one = Image.new('L', im.size, 0)
        d = ImageDraw.Draw(one)
        d.text((x, base), c, font=font, fill=255, anchor='ls')
        x0, y0, x1, _ = one.getbbox()
        if c in 'Ss':
            high = (base - y0) / 100.5
            wide = (x1 - x0) / 100 * (1.05 if c == 'S' else 1.0)
            x0 -= 5 * wide if c == 'S' else 0
            d.rectangle((0, 0, *im.size), fill=0)
            outline = [(x0 + u * wide, base - v * high) for part in S for u, v in curve(part)]
            d.polygon(outline, fill=255)
            if c == 's':        # (as heavy as the letters beside it)
                d.line(outline + outline[:2], fill=255, width=round(q * .022), joint='curve')
        elif c == 't':          # flat on top, not slanting
            a = np.array(one)
            foot = np.nonzero(a[base - round(q * .3)] > 127)[0]
            top = base - round(q * CAP * .955)
            above = base - round(q * .53)
            a[:above] = 0
            a[top:above, foot[0]:foot[-1] + 1] = 255
            one = Image.fromarray(a)
        im = Image.fromarray(np.maximum(np.asarray(im), np.asarray(one)))
    return im


def ink(text, cap, x, y, across=1.0, name=False, size=(374, 44)):
    """Coverage of a leaning text: its capitals `cap` pixels high, its baseline's left end at (x, y),
    `across` times as wide as the font."""
    q, s = 160, 4
    im = letters(text, q, name)
    ky = q * CAP / cap
    kx = ky / across
    to = (kx / s, LEAN * kx / s, (-x - LEAN * y) * kx + q / 2, 0, ky / s, -y * ky + 1.5 * q)
    w, h = size
    # (made smaller first, so that no pixel of the large letters is passed over)
    n = max(1, int(ky / s))
    if n > 1:
        im = im.resize((im.width // n, im.height // n), Image.BOX, (0, 0, im.width // n * n, im.height // n * n))
        to = tuple(v / n for v in to)
    im = im.transform((w * s, h * s), Image.AFFINE, to, Image.BILINEAR)
    return np.asarray(im.resize((w, h), Image.BOX), np.float32) / 255


def soft(a, dx, dy, r):
    """Coverage `a`, moved and blurred: a shadow."""
    p = np.pad(a, 24)
    p = np.roll(p, (int(dy), int(dx)), (0, 1))
    fx, fy = dx - int(dx), dy - int(dy)
    p = p * (1 - fx) + np.roll(p, 1, 1) * fx
    p = p * (1 - fy) + np.roll(p, 1, 0) * fy
    p = Image.fromarray((p * 255 + .5).astype(np.uint8)).filter(ImageFilter.GaussianBlur(r)) if r else p * 255
    return np.asarray(p, np.float32)[24:-24, 24:-24] / 255


def plate(name, speed, unit, wheels, baseline=37):
    """374 x 44: a leaning metal plate with the car's name in gold, its speed and its driven wheels.
    Letters, places, colours and shadows as measured on the five of the game."""
    w, h = 374, 44
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    # a long name is set narrower, as the game's are
    cap = 30.2
    across = min(1, 153 / (ImageFont.truetype(FONT, 100).getlength(name) / 100 * cap / CAP))
    c = ink(name, cap, 9.5, baseline, across, True)
    c[41:] = 0      # (a p's tail ends on the plate)
    end = np.nonzero(c.max(0) > .5)[0].max()

    # the metal: lighter behind the name, with a cloud at the name's end and a fine grain
    light = np.interp(x[0], (95, 165), (1, 0))
    cloud = lambda cx, cy, rx, ry: np.exp(-((x - cx) / rx) ** 2 - ((y - cy) / ry) ** 2)
    grey = 177 - 10 * np.clip((x - 170) / 170, 0, 1) + 12 * light
    grey += 7 * cloud(58, 5, 14, 6) - 15 * cloud(end - 14, 7, 16, 11) - 8 * cloud(end - 48, 3, 10, 6)
    grey += np.random.default_rng(4).normal(0, 2.2, (h, w))
    shade = lambda a: 1 - np.clip(.55 * soft(a, 4.75, 2.6, 1.8) + .30 * soft(a, 2.7, -.4, 7.4), 0, 1)
    grey *= shade(c)
    # its edges: rows at the top and the bottom, soft slanting lines at the left and the right
    for row, tone, more in ((0, 55, 26), (1, 158, 44), (2, 143, 29), (h - 3, 128, -6), (h - 2, 139, 9), (h - 1, 48, 6)):
        grey[row] = tone + more * light
    left, right = 16.56 - .39 * y, 373.62 - .39 * y
    l, r = np.floor(left), np.floor(right)
    grey = np.where((x == l + 1) & (y > 0), np.maximum(grey, 186), grey)
    body = (y > 1) & (y < h - 2)
    grey = np.where(body & (x == r - 2), 132 + 36 * (right - r), np.where(body & (x == r - 1), 132, grey))
    grey = np.where(x == l, np.where(y == 0, 41, 8 + 165 * (1 - left + l)), grey)
    grey = np.where(x == r, np.where(y == h - 1, 49, 8 + 125 * (right - r)), grey)
    # (the metal a trace green, the shadows a trace violet)
    dark = np.clip((150 - grey) / 50, 0, 1)[..., None]
    rgb = np.repeat(grey[..., None], 3, -1) + (1 - dark) * [-.7, 1.4, -.6] + dark * [1, -.7, .8]

    def put(c, colour):
        nonlocal rgb
        rgb = rgb * (1 - c[..., None]) + np.asarray(colour, np.float32) * c[..., None]

    # the letters' dark edge, to the right and below, and their gold
    put(soft(c, 1.1, .4, 0), (84, 58, 10))
    put(c, np.array([251, 183, 26]) - (x[..., None] - 80) / 100 * [8, 12, 28] - (y[..., None] - 22) / 30 * [4, 9, 19])
    put(ink(str(speed), 15.7, 172.2, 30.2, 1.01), (6, 3, 3))
    put(ink(unit, 15.8, 223.9, 30.3), (6, 3, 3))
    at = {'4': 287.3, 'F': 289.2, 'R': 287.6}[wheels]
    c = ink(wheels, 21.1, at, 32.5)
    put((soft(c, 2, 2, 0) > .4).astype(np.float32), (4, 3, 3))
    put(c, (250, 80, 0))
    put(ink('WD', 15.4, 316.1, 30.3, 1.03), (6, 3, 3))
    return np.clip(rgb, 0, 255) / 255, ((x >= l) & (x <= r)).astype(np.float32)


def marker(face, shade, edge):
    """14 x 14: the order column's arrow head."""
    s = 8
    im = Image.new('RGB', (14 * s, 14 * s), (0, 0, 0))
    m = Image.new('L', im.size, 0)
    tri = [(0, 0), (14 * s, 0), (14 * s, 2 * s), (8 * s, 14 * s), (6 * s, 14 * s), (0, 2 * s)]
    ImageDraw.Draw(m).polygon(tri, fill=255)
    d = ImageDraw.Draw(im)
    d.rectangle((0, 0, 14 * s, 14 * s), fill=face)
    d.polygon([(7 * s, 14 * s), (14 * s, 0), (14 * s, 14 * s)], fill=shade)
    d.line([(0, 2 * s), (7 * s, 15 * s)], fill=edge, width=3 * s)
    d.rectangle((0, 0, 12 * s, 2 * s), fill=edge)
    return np.asarray(im.resize((14, 14), Image.BOX), np.float32) / 255, np.asarray(m.resize((14, 14), Image.BOX), np.float32) / 255


def arrow(down):
    """40 x 8: "more cars this way", gold with a dark edge. The list leaves 11 lines of the screen free
    above it and 14 below; this takes 10."""
    w, h, s = 40, 8, 8
    m, body = (Image.new('L', (w * s, h * s), 0) for _ in range(2))
    ImageDraw.Draw(m).polygon([(0, h * s), (w * s / 2 - s, 0), (w * s / 2 + s, 0), (w * s, h * s)], fill=255)
    ImageDraw.Draw(body).polygon([(5.5 * s, (h - 1.2) * s), (w * s / 2, 1.3 * s), ((w - 5.5) * s, (h - 1.2) * s)], fill=255)
    m, body = (np.asarray(i.resize((w, h), Image.BOX), np.float32) / 255 for i in (m, body))
    if down:
        m, body = m[::-1], body[::-1]
    t = np.linspace(0, 1, h)[:, None, None]
    gold = np.array([255, 206, 70]) * (1 - t) + np.array([240, 160, 10]) * t
    return (gold * body[..., None] + np.array([40, 8, 4]) * (1 - body[..., None])) / 255, m


def spr(items, path):
    """[(rgb, coverage, ox, oy)] -> the game's .SPR: {count, palettes, pixel bytes}, 24-byte
    records {ox, oy, w, h, offset, palette}, RGB565 palettes, 8-bit pixels; colour 0 = clear."""
    recs, pals, px = b'', b'', b''
    for k, (rgb, cov, ox, oy) in enumerate(items):
        h, w = cov.shape
        u8 = (np.clip(rgb, 0, 1) * 255 + .5).astype(np.uint8)
        m = cov >= .5
        q = Image.fromarray(u8[m].reshape(1, -1, 3)).quantize(255, Image.Quantize.MEDIANCUT, kmeans=3, dither=Image.Dither.NONE)
        pal = np.array(q.getpalette(), np.uint8).reshape(-1, 3)
        t = [0x001F]
        for r, g, b in pal[:255]:
            c = (int(r) >> 3) << 11 | (int(g) >> 2) << 5 | int(b) >> 3
            t.append(c if c != 0x001F else 0x003F)
        t += [0] * (256 - len(t))
        idx = np.zeros((h, w), np.uint8)
        idx[m] = np.asarray(q).reshape(-1) + 1
        recs += struct.pack('<6i', ox, oy, w, h, len(px), k)
        pals += struct.pack('<256H', *t)
        px += idx.tobytes()
    open(path, 'wb').write(struct.pack('<3I', len(items), len(items), len(px)) + recs + pals + px)


def write(game, out, number, plates, mark, grey, fov, taller=1.0):
    """A car's two files. menu.spr: picture, grey picture, plate km/h, plate mph, small car; game.spr:
    small car, marker. `grey`: the grey picture's brightness; `fov`: of the small side view,
    `taller`: how much that is drawn too tall (the game's are, by 2-19 %, 9 in the middle)."""
    car = load_car(os.path.join(game, 'day'), 'AUTO%d' % number)
    rgb, cov = car_picture(car, EYE, AT, 40, 142, .5)
    dark = np.repeat((rgb @ np.array([.30, .59, .11]))[..., None], 3, -1) * grey
    side, scov = car_picture(car, (4200, 420, -300), AT, fov, 62, .4, taller)
    print('picture %dx%d, small car %dx%d' % (*cov.shape[::-1], *scov.shape[::-1]))
    small = (side, scov, 0, 22 - scov.shape[0])
    spr([(rgb, cov, 0, 0), (dark, cov, 0, 0), *((*p, 0, 0) for p in plates), small], os.path.join(out, 'menu.spr'))
    spr([small, (*mark, 0, 1)], os.path.join(out, 'game.spr'))


if __name__ == '__main__':
    spr([(*arrow(False), 0, 0), (*arrow(True), 0, 0)], os.path.join(HERE, '..', 'arrows.spr'))
