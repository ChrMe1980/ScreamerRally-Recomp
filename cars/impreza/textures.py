"""The Impreza's game textures, cut out of the straight-on pictures of the high-polygon car
(`ortho.py`) at the 1997 cars' sizes (docs/re/cars.md).

    python cars/impreza/textures.py            writes cars/impreza/textures/<name>_<frame>.png

Frames: `0` clean, `1` a car state (the damaged side / front, the brake lights, the wheel
turning fast), `2` the damaged tail. Transparent texels are the holes (colour-keyed
textures) or the windows' glass (alpha 102 = the 1997 tint's 6/15). The finished pictures
may be edited by hand: `pack.py` only reads them.
"""
import json
import math
import os

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

import model
from model import ARCHES, WIN

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'textures')
VIEWS = json.load(open(os.path.join(HERE, 'ortho', 'views.json')))
AX = 'xyz'
_cache = {}


def view(name):
    if name not in _cache:
        a = np.asarray(Image.open(os.path.join(HERE, 'ortho', name + '.webp')).convert('RGBA')).astype(np.float32) / 255
        _cache[name] = a
    return _cache[name]


def levels(rgb, black, white=1.0, sat=1.0, gamma=1.0):
    """Stretch black..white to 0..1, then saturate."""
    c = np.clip((rgb - black) / (white - black), 0, 1) ** gamma
    g = c.mean(-1, keepdims=True)
    return np.clip(g + (c - g) * sat, 0, 1)


def dilate(rgb, a, n=64):
    """Fill empty texels from their neighbours, so that filtering finds no foreign colour."""
    rgb, have = rgb.copy(), a > 0.5
    for _ in range(n):
        if have.all():
            break
        acc, cnt = np.zeros_like(rgb), np.zeros(have.shape)
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            h = np.roll(have, (dy, dx), (0, 1))
            c = np.roll(rgb, (dy, dx), (0, 1))
            if dy == 1:
                h[0] = False
            if dy == -1:
                h[-1] = False
            if dx == 1:
                h[:, 0] = False
            if dx == -1:
                h[:, -1] = False
            acc += c * h[..., None]
            cnt += h
        new = ~have & (cnt > 0)
        rgb[new] = acc[new] / cnt[new][:, None]
        have |= new
    return rgb


def cut(tex, name, size, ss=8, **lv):
    """The window of texture `tex` out of view `name`, `ss` times larger than `size`:
    (rgb, alpha) arrays."""
    v = VIEWS[name]
    im = view(name)
    h, w = im.shape[:2]
    W, H = size[0] * ss, size[1] * ss
    (uax, ua, ub), (vax, va, vb) = WIN[tex]
    u = ua + (ub - ua) * (np.arange(W) + .5) / W
    t = va + (vb - va) * (np.arange(H) + .5) / H
    val = {uax: u[None, :].repeat(H, 0), vax: t[:, None].repeat(W, 1)}
    r, up = v['axes']
    ri, ui = next(i for i in range(3) if r[i]), next(i for i in range(3) if up[i])
    px = (val[AX[ri]] * r[ri] - v['right'][0]) / (v['right'][1] - v['right'][0]) * w - .5
    py = (v['up'][1] - val[AX[ui]] * up[ui]) / (v['up'][1] - v['up'][0]) * h - .5
    x0, y0 = np.floor(px).astype(int), np.floor(py).astype(int)
    fx, fy = (px - x0)[..., None], (py - y0)[..., None]
    pm = im.copy()
    pm[..., :3] *= pm[..., 3:]

    def at(x, y):
        ok = (x >= 0) & (x < w) & (y >= 0) & (y < h)
        return pm[np.clip(y, 0, h - 1), np.clip(x, 0, w - 1)] * ok[..., None]
    c = at(x0, y0) * (1 - fx) * (1 - fy) + at(x0 + 1, y0) * fx * (1 - fy) + at(x0, y0 + 1) * (1 - fx) * fy + at(x0 + 1, y0 + 1) * fx * fy
    a = c[..., 3]
    rgb = np.where(a[..., None] > 1e-3, c[..., :3] / np.maximum(a[..., None], 1e-3), 0)
    if lv:
        rgb = levels(rgb, **lv)
    return rgb, a, val


def shrink(rgb, a, size, sharpen=0.55):
    """Area average (alpha weighted) to `size`, a little sharpened. Returns (rgb, coverage)."""
    W, H = size
    ss = rgb.shape[1] // W
    f = lambda x: x.reshape(H, ss, W, ss, -1).mean((1, 3))
    al = f(a[..., None])
    c = f(rgb * a[..., None]) / np.maximum(al, 1e-3)
    al = al[..., 0]
    c = dilate(c, al)
    if sharpen:
        p = np.pad(c, ((1, 1), (1, 1), (0, 0)), 'edge')
        blur = (p[:-2, 1:-1] + p[2:, 1:-1] + p[1:-1, :-2] + p[1:-1, 2:] + 4 * c) / 8
        c = np.clip(c + (c - blur) * 2 * sharpen, 0, 1)
    return c, al


def save(name, frame, rgb, a=None):
    a = np.ones(rgb.shape[:2]) if a is None else a
    im = np.concatenate([np.clip(rgb, 0, 1), a[..., None]], -1)
    Image.fromarray((im * 255 + .5).astype(np.uint8), 'RGBA').save(os.path.join(OUT, '%s_%d.png' % (name, frame)))


def noise(shape, cell, rng):
    """Smooth noise 0..1 with features of `cell` pixels."""
    h, w = shape
    g = rng.random((h // cell + 3, w // cell + 3))
    y, x = np.mgrid[0:h, 0:w] / cell
    iy, ix = y.astype(int), x.astype(int)
    s = lambda t: t * t * (3 - 2 * t)
    fy, fx = s(y - iy), s(x - ix)
    return (g[iy, ix] * (1 - fx) + g[iy, ix + 1] * fx) * (1 - fy) + (g[iy + 1, ix] * (1 - fx) + g[iy + 1, ix + 1] * fx) * fy


def crumple(rgb, seed, where, amount=1.0, unit=8):
    """Dents and scrapes: the sheet pushed about, lit by its folds, with bare-metal scratches.
    `where` 0..1: how badly each pixel is hit. `unit`: pixels per finished texel."""
    rng = np.random.default_rng(seed)
    h, w = rgb.shape[:2]
    # long dents, drawn out along the car
    long = lambda cell: np.asarray(Image.fromarray(noise((h, max(8, w // 3)), cell, rng).astype(np.float32)).resize((w, h), Image.BICUBIC))
    n = np.abs(long(9 * unit) - .5) * 2 + .5 * np.abs(long(5 * unit) - .5) * 2
    n = np.asarray(Image.fromarray(n.astype(np.float32)).resize((w // unit, h // unit), Image.BOX).resize((w, h), Image.BICUBIC))
    gy, gx = np.gradient(n)
    k = 20 * unit * amount * where
    y, x = np.mgrid[0:h, 0:w]
    sy, sx = np.clip(y + gy * k * 1.6, 0, h - 1).astype(int), np.clip(x + gx * k * 2.4, 0, w - 1).astype(int)
    c = rgb[sy, sx]
    light = np.clip((-gy - gx * .5) * 7.5 * unit, -1, 1) * where * amount
    c = np.where(light[..., None] > 0, c + (1 - c) * light[..., None] * .45, c * (1 + light[..., None] * .62))
    # scratches down to grey metal, along the car
    s = Image.new('L', (w, h), 0)
    d = ImageDraw.Draw(s)
    for _ in range(int(34 * amount)):
        x0, y0 = rng.random() * w, rng.random() * h
        ln, sl = (.05 + .16 * rng.random()) * w, (rng.random() - .5) * .25
        d.line([(x0, y0), (x0 + ln, y0 + ln * sl)], fill=int(90 + 150 * rng.random()), width=max(1, int(unit * (.35 + .9 * rng.random()))))
    s = np.asarray(s.filter(ImageFilter.GaussianBlur(unit * .25)), np.float32)[..., None] / 255 * np.clip(where * 1.4, 0, 1)[..., None]
    grey = .34 + .25 * noise((h, w), 2 * unit, rng)[..., None]
    return np.clip(c * (1 - s) + grey * s, 0, 1)


def dilate_big(rgb, a, step=4):
    k = dilate(rgb[::step, ::step], a[::step, ::step], 80)
    k = np.repeat(np.repeat(k, step, 0), step, 1)
    return np.where((a > .5)[..., None], rgb, k)


def shine(x, at, width):
    return np.exp(-((x - at) / width) ** 2)


# The paint: the straight-on pictures show it dull and a little pale; the car's own blue is deep
# and strong. The pictures' light from above stays in: the game lights no car, light and shade are
# part of the 1997 cars' textures too.
SIDE = dict(black=.030, white=.95, sat=1.20, gamma=1.28)
FACE = dict(black=.030, white=.95, sat=1.20, gamma=1.28)
TOP = dict(black=.040, white=1.03, sat=1.08, gamma=1.45)

# The sizes the game keeps of the 1997 cars' pictures (a 254 x 48 side becomes 256 x 32 when
# it is loaded): the same for this car, so that it is no sharper than the others.
SIDE_SIZE, TOP_SIZE, FACE_SIZE = (256, 32), (64, 64), (128, 32)


YELLOW, SHADOW = np.array([1.0, .92, .10]), np.array([.05, .42, .80])


def yellow(rgb):
    """The yellow lettering's pixels, and those of its light blue shadow."""
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    y = (r > .42) & (g > .72 * r) & (b < .62 * np.minimum(r, g))
    return y, (b > .45) & (g > .52 * b) & (r < .45 * b) & ~y


def fives(rgb, boxes, mirrored=False, turned=False, ss=8):
    """The smaller fives of the "555" drawn anew on whole texels (`boxes`: x, y, width, height in
    texels): cut out of the picture they are blots at this size. `mirrored`, `turned`: as the
    picture has them."""
    y, s = yellow(rgb)
    here = np.zeros(y.shape, bool)
    for x0, y0, w, h in boxes:
        here[max(0, (y0 - 1) * ss):(y0 + h + 1) * ss, (x0 - 1) * ss:(x0 + w + 2) * ss] = True
    old = np.asarray(Image.fromarray(((y | s) & here).astype(np.uint8) * 255).filter(ImageFilter.MaxFilter(11))) > 0
    rgb = paint_over(rgb, old)
    for x0, y0, w, h in boxes:
        m = np.zeros((h * ss, w * ss), bool)
        v, u = (np.mgrid[0:h * ss, 0:w * ss] + .5) / ss
        k = max(2.0, w * .25)
        mid = (h - 1) // 2
        m |= (v < 1) & (u > 1)
        m |= (v < mid + 1) & (u > 1) & (u < 1 + k)
        m |= (v >= mid) & (v < mid + 1) & (u > 1) & (u < w - 1)
        m |= (v > mid + .5) & (v < h - .5) & (u > w - k)
        m |= (v >= h - 1) & (u < w - 1)
        m |= (v >= h - 2) & (u < k * .8) & (h >= 7)
        if mirrored:
            m = m[:, ::-1]
        if turned:
            m = m[::-1, ::-1]
        dx, dy = (-6 if mirrored or turned else 6), (-4 if turned else 4)
        big = np.zeros(rgb.shape[:2], bool)
        big[y0 * ss:(y0 + h) * ss, x0 * ss:(x0 + w) * ss] = m
        shade = np.roll(big, (dy, dx), (0, 1)) & ~big
        rgb = np.where(shade[..., None], rgb * .45 + SHADOW * .55, rgb)
        rgb = np.where(big[..., None], YELLOW, rgb)
    return rgb


# SUBARU on the rear screen's strip, on whole texels: made small, its letters close up;
SUBARU = (' ####### ##    ## #######    ####   #######  ##    ##',
          '##       ##    ## ##    ##  ##  ##  ##    ## ##    ##',
          ' ######  ##    ## #######  ##    ## #######  ##    ##',
          '      ## ##    ## ##    ## ######## ##   ##  ##    ##',
          '#######   ######  #######  ##    ## ##    ##  ###### ')
# and on the windscreen's, which is higher
SUBARU_FRONT = (' #######  ##    ##  #######     ####    #######   ##    ##',
                '##        ##    ##  ##    ##   ##  ##   ##    ##  ##    ##',
                ' ######   ##    ##  #######   ##    ##  ##    ##  ##    ##',
                '      ##  ##    ##  ##    ##  ########  #######   ##    ##',
                '      ##  ##    ##  ##    ##  ##    ##  ##   ##   ##    ##',
                '#######    ######   #######   ##    ##  ##    ##   ###### ')
PLATE = (((1, 1, 1, 0), (1, 0, 0, 1), (1, 1, 1, 0), (1, 0, 0, 1)), ((1, 1, 1, 1), (0, 0, 0, 1), (0, 0, 1, 0), (0, 1, 0, 0)), ((0, 0),) * 4,
         ((1, 0, 0, 0, 1), (1, 0, 1, 0, 1), (1, 0, 1, 0, 1), (0, 1, 0, 1, 0)), ((1, 1, 1, 0), (1, 0, 0, 1), (1, 1, 1, 0), (1, 0, 0, 1)), ((0, 1, 1, 1), (1, 0, 0, 0), (1, 0, 0, 0), (0, 1, 1, 1)))


def plate(rgb, x0, y0, w, ss=8):
    """The tail's number plate, R7 WRC, `w` texels wide and six high, on whole texels."""
    p = np.zeros((6, w, 3)) + np.array([.95, .64, .17])
    p[0], p[5] = p[0] * 1.06, p[5] * .82
    x = (w - sum(len(g[0]) + 1 for g in PLATE) + 1) // 2
    for g in PLATE:
        g = np.array(g)
        p[1:5, x:x + g.shape[1]][g > 0] = (.10, .09, .08)
        x += g.shape[1] + 1
    rgb = rgb.copy()
    rgb[y0 * ss:(y0 + 6) * ss, x0 * ss:(x0 + w) * ss] = np.repeat(np.repeat(p, ss, 0), ss, 1)
    return rgb


def lettered(rgb, size, sharpen=.7, but=None):
    """`shrink` for paint with the yellow lettering on it: paint, the lettering's light blue
    shadow and the lettering itself are made small one by one and laid over each other, the
    letters with hard edges. All at once, letters of a few texels would run into the paint.
    `but`: where other pictures are (the start numbers)."""
    a = np.ones(rgb.shape[:2])
    y, s = yellow(rgb)
    if but is not None:
        y, s = y & ~but, s & ~but
    near = np.asarray(Image.fromarray((y * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(9))) > 0
    paint = paint_over(rgb, near | s)
    t = shrink(paint, a, size, sharpen)[0]
    part = lambda m: shrink(np.zeros(rgb.shape), m.astype(np.float32), size, 0)[1][..., None]
    cs, cy = part(s), np.clip((part(y) - .5) * 1.25 + .50, 0, 1)
    light = shrink(np.repeat(rgb[..., :2].max(-1)[..., None], 3, -1), y.astype(np.float32), size, 0)[0]
    t = t * (1 - .85 * cs) + SHADOW * .85 * cs
    return t * (1 - cy) + YELLOW * np.clip(light * 1.06, .55, 1) * cy


def inside(px, py, poly):
    """Which points lie in the closed polygon."""
    res = np.zeros(px.shape, bool)
    for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
        if y0 == y1:
            continue
        res ^= ((y0 > py) != (y1 > py)) & (px < (x1 - x0) * (py - y0) / (y1 - y0) + x0)
    return res


def sides():
    size = SIDE_SIZE
    for tex, seed in (('left', 11), ('right', 23)):
        rgb, a, val = cut(tex, tex, size, **SIDE)
        x, z = val['x'], val['z']
        # painted light: a soft sheen along the shoulder, the lower body in shade
        k = np.clip(.62 + .74 * (z - .17), 0, 1.06) + .20 * shine(z, .80, .040) + .10 * shine(z, .555, .030)
        rgb = np.clip(rgb * k[..., None], 0, 1)
        hole = np.zeros(x.shape, bool)
        for arch in ARCHES:
            hole |= inside(x, z, [(arch[0][0], -1)] + list(arch) + [(arch[-1][0], -1)])
        # nothing of the underside may show on the body's side: below its lower edge the paint
        # runs on, darker
        edge = np.interp(x, [-2.23, -2.05, -1.70, -1.64, -.86, -.60, .60, .88, 1.64, 1.75, 2.02, 2.18],
                         [.275, .300, .262, .262, .215, .200, .200, .215, .262, .268, .290, .300])
        junk = z < edge
        # the front guard's side: its tube before the bumper
        full = np.where(junk | hole, 0, a)
        rgb = dilate_big(np.where((full > .5)[..., None], rgb, 0), full)
        rgb = np.where((junk & ~hole)[..., None], rgb * np.clip(1 - (edge - z) / .05, .30, 1)[..., None], rgb)
        rgb = fives(rgb, [(188, 2, 10, 5), (173, 2, 13, 9)], mirrored=tex == 'right')
        for f in (0, 1):
            c = rgb
            if f:
                hit = np.clip(1.25 - np.abs(z - .50) / .38, 0, 1) * np.clip((2.20 - np.abs(x)) / .35, 0, 1)
                c = crumple(rgb, seed, hit)
                # (its ends of the lamps are broken with the nose's and the tail's)
                lamp = (rgb.min(-1) > .55) & (x < -1.70) & (z > .55) | (rgb[..., 0] > rgb[..., 2] + .10) & (x > 1.80) & (z > .60) & (z < .83)
                c = np.where(lamp[..., None], c * .5, c)
            t = lettered(c, size, but=(x > -.76) & (x < -.18))
            hs = hole.reshape(size[1], 8, size[0], 8).mean((1, 3)) > .5
            for half in (np.s_[:, :size[0] // 2], np.s_[:, size[0] // 2:]):
                # the flat top step of each opening is body: from the game's cameras it looked
                # like a slot over the tyre. The paint beside it runs on over it, a little darker
                # towards the new edge
                h, c = hs[half], t[half]
                top = np.argmax(h.any(1))
                u = np.nonzero(h[top])[0]
                a0, a1 = u[0] - 3, u[-1] + 3
                k = np.linspace(0, 1, a1 - a0 + 1)[:, None]
                for row, shade in ((top - 1, 1), (top, 1 - .12 * np.sin(np.pi * k) ** .5)):
                    c[row, a0:a1 + 1] = (c[row, a0] * (1 - k) + c[row, a1] * k) * shade
                h[top] = False
            save(tex, f, t, np.where(hs, 0.0, 1.0))


def paint_over(rgb, bad):
    """The paint beside them in the place of the `bad` pixels."""
    return dilate_big(np.where(bad[..., None], 0, rgb), np.where(bad, 0.0, 1.0))


def flat_views():
    # the bonnet with its scoop, vents and lettering
    size = TOP_SIZE
    rgb, a, val = cut('bonnet', 'top', size, **TOP)
    x, y = val['x'], val['y']
    rgb = dilate_big(rgb, a)
    # the bumper's upper side beside the plate: nothing of the lamps, tyres and stickers there
    nose = np.interp(np.abs(y), [0, .40, .60, .70, .80], [-9, -2.03, -1.93, -1.87, -1.80])
    rgb = paint_over(rgb, (x < nose + .06) & (np.abs(y) > .40))
    rgb = fives(rgb, [(30, 12, 7, 8), (23, 14, 6, 7), (17, 15, 6, 6)], turned=True)
    for f in (0, 1):
        c = crumple(rgb, 5, np.clip((-1.05 - x) / .5, 0, 1), .8) if f else rgb
        save('bonnet', f, lettered(c, size))
    # the roof: its number, the two vents; nothing of the screens' black borders at its ends
    size = (64, 64)
    rgb, a, val = cut('roof', 'top', size, **TOP)
    x, y = val['x'], val['y']
    dark = rgb.max(-1) < .33
    rgb = paint_over(rgb, (dark | (a < .5)) & ((x < -.10) | (x > .93)) | (np.abs(y) > .36))
    # its two seams, drawn anew: as fine as they are, their picture falls apart into dots here
    rgb = rgb * (1 - .38 * shine(np.abs(y), .425, .007) * (np.abs(x - .40) < .62))[..., None]
    for s in (-1, 1):       # the vents' rear edges stand up: a dark line, light on the lid
        vent = (np.abs(y - s * .222) < .105)
        rgb = rgb * (1 - .55 * (vent & (np.abs(x - .085) < .013)) - .25 * (vent & (np.abs(x + .118) < .010)))[..., None]
        rgb = np.clip(rgb * (1 + .16 * (vent & (x > -.11) & (x < .07)))[..., None], 0, 1)
    save('roof', 0, shrink(rgb, np.ones_like(a), size, .7)[0])
    tails()
    noses()
    # the underside
    size = (64, 32)
    rgb, a, val = cut('under', 'under', size, black=.0, white=1.0)
    g = rgb.mean(-1, keepdims=True)
    rng = np.random.default_rng(3)
    n = .55 * noise(g.shape[:2], 48, rng) + .45 * noise(g.shape[:2], 14, rng)
    x, y = val['x'], val['y']
    rib = .05 * (np.abs((x * 5) % 1 - .5) < .07) * (np.abs(y) < .5) + .06 * (np.abs(np.abs(y) - .42) < .018)
    pipe = .10 * np.clip(1 - np.abs(np.abs(y) - .16 - .05 * np.sin(x * 4)) / .05, 0, 1) * (x > -.2)
    c = np.clip(np.minimum(g, .30) * .7 + .05 + .15 * n[..., None] + (rib + pipe)[..., None], 0, 1) * np.array([1.0, .97, .93])
    save('under', 0, shrink(c, np.ones_like(a), size)[0])


# the tail lamps' outline seen from behind, |y| and z
LAMP = [(.363, .650), (.366, .705), (.378, .780), (.395, .797), (.570, .800), (.660, .797), (.705, .785), (.745, .740), (.765, .690), (.755, .655), (.640, .647)]


def tails():
    """The tail: as it is, braking, broken. And the boot lid with the wing's pieces."""
    size = FACE_SIZE
    rgb, a, val = cut('rear', 'rear', size, **FACE)
    y, z = val['y'], val['z']
    ay = np.abs(y)
    # (the flaps, wheels and what hangs under the car are not in the picture: the bumper's own dark)
    low = np.interp(ay, [0, .44, .47, .56, .70, .80], [.345, .345, .262, .250, .262, .285])
    under = z < low
    rgb = dilate_big(rgb, np.where(under & (ay > .46), 0, a))
    rgb = rgb * np.where(under & (ay > .46), .45, 1)[..., None]
    rgb = rgb * np.clip(1 + .8 * np.minimum(z - low, 0) / .1 * (ay < .46), .55, 1)[..., None]
    # painted light: brightest under the lid's edge, the bumper's lower half in shade
    rgb = rgb * (.66 + .50 * np.clip((z - .23) / .60, 0, 1))[..., None]
    rgb = np.clip(rgb * (1 + .38 * shine(z, .925, .020) + .42 * shine(z, .578, .014))[..., None], 0, 1)
    rgb = rgb * (1 - .50 * shine(z, .606, .010) * (ay < .76))[..., None]        # the gap over the bumper
    rgb = fives(rgb, [(54, 2, 12, 7), (67, 2, 11, 6), (79, 1, 9, 5)])
    rgb = plate(rgb, 45, 21, 38)
    lens = inside(ay, z, LAMP)
    red = lens & (z > .716)
    lit = np.clip((z - .700) / .02, 0, 1) * inside(ay, z, LAMP)
    mid = np.exp(-(np.minimum(np.abs(ay - .55) / .15, 9) ** 2) - ((z - .755) / .05) ** 2)
    rgb = np.where(lens[..., None], np.clip(rgb * np.array([1.12, .92, .92]), 0, 1), rgb)
    for f in range(3):
        c = rgb
        if f == 1:
            d = np.hypot(np.maximum(np.abs(ay - .56) - .15, 0), z - .755)
            glow = np.exp(-(d / .09) ** 2)[..., None]
            c = np.clip(c + glow * np.array([.30, .005, .0]), 0, 1)
            hot = np.array([1.0, .07, .035]) + .52 * mid[..., None] ** 3 * np.array([0, 1, .62])
            c = c * (1 - lit[..., None]) + np.clip(hot, 0, 1) * lit[..., None]
        if f == 2:
            c = crumple(rgb, 31, np.clip(1.3 - np.abs(z - .55) / .36, 0, 1), 1.1)
            c = c * (1 - .55 * lens)[..., None]
        save('rear', f, lettered(c, size))
    # the boot lid and the wing: 32 x 32 each in one picture
    half = (32, 32)
    rgb, a, val = cut('deck', 'top', half, 16, **TOP)
    x, y = val['x'], val['y']
    rgb = paint_over(rgb, (x < 1.51 + .17 * (1 - np.clip(np.abs(y) / .62, 0, 1) ** 2)) & (np.abs(y) < .66) | (a < .5))
    rgb = rgb * (1 - .50 * shine(x, 1.545 + .09 * np.clip(1 - np.abs(y) / .6, 0, 1), .014) * (np.abs(y) < .62))[..., None]     # the lid's front edge
    # the wing's shade under it, light on the lid before it and on its rear edge
    rgb = rgb * (1 - .18 * np.clip((x - 1.74) / .12, 0, 1) * np.clip((2.075 - x) / .03, 0, 1) * np.clip((.62 - np.abs(y)) / .06, 0, 1))[..., None]
    rgb = np.clip(rgb * (1 + .25 * shine(x, 1.655, .05))[..., None], 0, 1)
    boot = shrink(rgb, np.ones_like(a), half, .5)[0]
    wing = np.zeros((32, 32, 3))
    blue = np.median(levels(view('wing_top')[..., :3], **TOP)[view('wing_top')[..., 3] > .9], 0)
    wing[:] = blue * .42
    for row, side in ((0, 'left'), (13, 'right')):
        WIN['leg'] = WIN['wing']
        rgb, a, val = cut('leg', 'wing_' + side, (32, 12), 8, **SIDE)
        rgb = dilate_big(rgb, a, 2)
        names = rgb.min(-1, keepdims=True) > .50       # (six lines of a texel and a half: a hint of them)
        rgb = np.where(names, rgb * .62 + blue * .38, rgb)
        wing[row:row + 12] = shrink(rgb, np.ones_like(a), (32, 12), .15)[0]
        wing[row + 12] = wing[row + 11]
    # (the blade, front to rear edge: it lies under the open sky)
    sky = np.array([.52, .68, .95])
    k = np.array([.10, .30, .46, .16])[:, None, None] * (1 + .30 * np.cos(np.linspace(-4.5, 4.5, 32)))[None, :, None]
    wing[26:30] = np.clip(blue * np.array([1.0, 1.05, 1.05, .70])[:, None, None] * (1 - k) + sky * k, 0, 1)
    wing[30:] = blue * .42
    save('deck', 0, np.concatenate([boot, wing], 1))


# the headlamps seen from the front, |y| and z
HEAD = [(.366, .608), (.372, .690), (.400, .700), (.655, .716), (.655, .610), (.520, .604)]
CORNER = [(.668, .612), (.668, .716), (.740, .716), (.766, .690), (.752, .600)]


def noses():
    """The nose: lamps, grille, bumper and the guard before it."""
    size = FACE_SIZE
    rgb, a, val = cut('front', 'front', size, **FACE)
    y, z = val['y'], val['z']
    ay = np.abs(y)
    low = np.interp(ay, [0, .40, .47, .56, .72, .80], [.262, .262, .285, .290, .285, .300])
    under = (z < low) & (ay > .42)
    rgb = dilate_big(rgb, np.where(under, 0, a))
    rgb = rgb * np.where(under, .45, 1)[..., None]
    rgb = np.clip(rgb * (.74 + .44 * np.clip((z - .24) / .42, 0, 1))[..., None], 0, 1)
    head, corner = inside(ay, z, HEAD), inside(ay, z, CORNER)
    lens = head | corner
    # clear glass over bright reflectors
    rgb = np.where(lens[..., None], np.clip((rgb - .5) * 1.30 + .62, .10, 1), rgb)
    for f in (0, 1):
        c = crumple(rgb, 77, np.clip(1.2 - np.abs(z - .46) / .3, 0, 1), 1.0) if f else rgb
        if f:
            c = c * (1 - .50 * lens)[..., None]
        save('front', f, shrink(c, np.ones_like(a), size, .7)[0])
        if not f:           # night: the headlamps burn
            d = np.hypot((ay - .525) / .135, (z - .660) / .060)
            lit = np.clip(1.30 - .50 * d, .55, 1)[..., None] * np.array([1.0, .98, .88])
            glow = np.clip(1 - d / 2.2, 0, 1)[..., None] ** 2 * np.array([.30, .30, .27])
            c = np.where(head[..., None], np.maximum(c, lit), np.clip(c + glow * (~lens)[..., None], 0, 1))
            save('front_night', f, shrink(c, np.ones_like(a), size, .7)[0])


# The windows' see-through texels lie over the reflection at 6/15. On the five 1997 cars they are
# a neutral grey ramp from black to 189 and more, mean 52-116, spread 34-63: light and dark
# painted on the glass, which gives the windows their depth.
DOOR = [(-.700, .932), (-.522, 1.035), (-.434, 1.099), (-.344, 1.146), (-.258, 1.196), (-.171, 1.237), (-.078, 1.267), (.021, 1.285), (.121, 1.297), (.223, 1.306),
        (.326, 1.312), (.419, 1.311), (.438, 1.209), (.453, 1.101), (.463, 1.006), (.467, .938), (.161, .933), (-.226, .926), (-.421, .923)]
QUARTER = [(.532, 1.284), (.738, 1.287), (.802, 1.261), (.859, 1.231), (.909, 1.196), (.953, 1.160), (.992, 1.123), (1.027, 1.086), (1.060, 1.040), (1.016, 1.034), (.532, 1.031)]


# the stickers on the left rear pane, metres: middle x and z, width, height
STICKERS = (('oval', .549, 1.262, .143, .078), ('oval', .904, 1.103, .147, .088), ('oval', .580, 1.067, .147, .088), ('all', .704, 1.264, .106, .044),
            ('white', .716, 1.194, .275, .062), ('white', .720, 1.137, .160, .052), ('all', .721, 1.088, .086, .042))


def stickers(size, x, z, mirrored):
    """(picture, where) of the rear pane's stickers at the points: from the left side's picture, on
    the right side each turned round in its place."""
    v, im = VIEWS['left'], view('left')
    h, w = im.shape[:2]
    pic, on = np.zeros(x.shape + (3,)), np.zeros(x.shape, bool)
    for kind, cx, cz, sx, sz in STICKERS:
        dx, dz = (x - cx) / sx * 2, (z - cz) / sz * 2
        px = ((cx + (cx - x if mirrored else x - cx)) - v['right'][0]) / (v['right'][1] - v['right'][0]) * w
        py = (v['up'][1] - z) / (v['up'][1] - v['up'][0]) * h
        c = im[np.clip(py, 0, h - 1).astype(int), np.clip(px, 0, w - 1).astype(int), :3]
        m = (np.abs(dx) < 1) & (np.abs(dz) < 1)
        if kind == 'oval':
            m = dx * dx + dz * dz < 1
        if kind == 'white':
            m &= c.min(-1) > .82
            c = np.ones_like(c)
        pic, on = np.where(m[..., None], c, pic), on | m
    return pic, on


def glass():
    """The side windows (left above, right below) with frames, pillars and stickers."""
    size = (128, 32)
    out, cover = [], []
    for side in ('left', 'right'):
        rgb, a, val = cut('glass', side, size, **SIDE)
        x, z = val['x'], val['z']
        rgb = dilate_big(rgb, a)
        # (the source's right pane sits a little higher and further forward than the left one)
        dx, dz = (.02, .03) if side == 'right' else (0, 0)
        door, quarter = inside(x, z, DOOR), inside(x + dx, z - dz, QUARTER)
        pic, on = stickers(size, x + dx, z - dz, side == 'right')
        clear = (door | quarter) & ~on
        rgb = np.where(on[..., None], np.clip((pic - .10) / .85, 0, 1), rgb)
        # painted light: strongest under the roof, a slanting streak on the door, dark to the sill
        h = (z - .92) / .40
        g = .03 + .52 * shine(h, .90, .36) * (.60 + .40 * shine(x, .10, .35)) + .36 * shine(h, .60, .34) * shine(x - .50 * (h - .6), -.10, .12)
        g += .20 * shine(x - .50 * (h - .6), .13, .045) * np.clip(h + .3, 0, 1) + .16 * shine(x + .35 * (h - .5), .80, .14)
        g = np.repeat(np.clip(g, .015, .74)[..., None], 3, -1)
        # the frame round the glass: black rubber, no lighter than the 1997 cars'
        near = (~clear) & ~on & (rgb.max(-1) < .42) & (z > .90)
        rgb = np.where(near[..., None], rgb * .55, rgb)
        solid = shrink(np.where(clear[..., None], 0, rgb), (~clear).astype(np.float32), size, .6)
        pane = shrink(g, np.ones_like(a), size, 0)[0]
        s = solid[1] > .38
        out.append(np.where(s[..., None], solid[0], pane))
        cover.append(np.where(s, 1.0, .4))
    save('glass', 0, np.concatenate(out), np.concatenate(cover))
    screens()


def screens():
    """Windscreen and rear screen: what the straight-on pictures show on the three panes, the
    clear glass in the painted greys."""
    for name, size, look, foot, head, k, clear in (
            ('screen', (128, 32), 'front', (model.A['g'], model.W1), (model.R0, model.T0), .64,
             [(-.545, 1.222), (.545, 1.222), (.640, .990), (-.640, .990)]),
            ('rscreen', (128, 32), 'rear', (model.D2, model.D1), (model.R2, model.T2), .69,
             [(-.490, 1.262), (.490, 1.262), (.587, 1.018), (-.587, 1.018)])):
        W, H, ss = size[0], size[1], 8
        u, v = np.meshgrid((np.arange(W * ss) + .5) / W / ss * 2 - 1, (np.arange(H * ss) + .5) / H / ss)
        # the picture's (u, v) on the panes: (|y|, z)
        au = np.abs(u)
        t = np.where(au < k, au / k, 1 + (au - k) / (1 - k))
        def at(i):
            f = lambda p: abs(p[1]) if i == 1 else p[2]
            lo = np.interp(t, [0, 1, 2], [0 if i == 1 else f(foot[1]), f(foot[1]), f(foot[0])])
            hi = np.interp(t, [0, 1, 2], [0 if i == 1 else f(head[1]), f(head[1]), f(head[0])])
            return hi + (lo - hi) * v
        y, z = at(1) * np.sign(u), at(2)
        if name == 'screen':        # the front view's right is the car's left; u runs from the car's left
            pass
        V = VIEWS[look]
        im = view(look)
        h, w = im.shape[:2]
        side = V['axes'][0][1]
        px = np.clip((y * side - V['right'][0]) / (V['right'][1] - V['right'][0]) * w, 0, w - 1).astype(int)
        py = np.clip((V['up'][1] - z) / (V['up'][1] - V['up'][0]) * h, 0, h - 1).astype(int)
        raw = im[py, px, :3]
        rgb = levels(raw, **FACE)
        pane = inside(y, z, clear)
        # black border and strip; the lettering; blue only where the picture has the roof's edge
        rgb = np.where((raw.max(-1) < .45)[..., None], rgb * .55, rgb)
        rgb = np.where((raw.min(-1) > .60)[..., None], np.array([.90, .93, .97]), rgb)
        edge = (v < .035) | (v > .965)
        blue = (raw[..., 2] > raw[..., 0] + .18) & ~pane
        rgb = np.where((edge | blue)[..., None], np.array([.055, .065, .075]), rgb)
        rgb = np.where((np.abs(u) > .975)[..., None], np.array([.050, .058, .068]), rgb)
        s = np.clip((v - .30) / .62, 0, 1)
        if name == 'screen':
            g = .03 + .50 * shine(s, .02, .42) * (.74 + .26 * shine(u, -.2, .45))
            g += .38 * (shine(u - .08 * v, -.70, .15) + shine(u + .08 * v, .70, .15)) * (1 - .45 * s)
            g += .20 * shine(u + .40 * s, -.10, .08) * (1 - .5 * s) + .12 * shine(u + .40 * s, .14, .045) * (1 - .5 * s)
        else:       # seen from behind, from above: lighter at the top, a streak from the sky
            g = .05 + .46 * shine(s, .04, .46) * (.78 + .22 * shine(u, .25, .5))
            g += .26 * shine(u - .45 * s, .10, .13) * (1 - .45 * s) + .15 * shine(u - .45 * s, .40, .05) * (1 - .4 * s)
            g += .22 * (shine(u, -.72, .13) + shine(u, .72, .13)) * (1 - .4 * s)
        g = np.repeat(np.clip(g, .015, .74)[..., None], 3, -1)
        t = shrink(np.where(pane[..., None], 0, rgb), (~pane).astype(np.float32), size, .8)
        c = shrink(g, np.ones(u.shape), size, 0)[0]
        solid = t[1] > .5
        word, y0, y1 = (SUBARU, 1, 6) if name == 'rscreen' else (SUBARU_FRONT, 1, 8)
        m = np.array([[c == '#' for c in r.ljust(max(map(len, word)))] for r in word])
        if name == 'screen':        # this picture runs from the car's left: mirrored, seen from the front
            m = m[:, ::-1]
        x0 = (W - m.shape[1]) // 2
        t[0][y0:y1, x0 - 9:x0 + m.shape[1] + 9] = .055, .065, .075      # (over the picture's own word)
        t[0][y0:y0 + m.shape[0], x0:x0 + m.shape[1]][m] = .84, .87, .91
        save(name, 0, np.where(solid[..., None], t[0], c), np.where(solid, 1.0, .4))


DUST = (.47, .40, .27)
AXLE = 1.26, .313           # the straight-on picture's wheel: its middle (x, z)
TYRE = .3155                # and its tyre's radius


def ring_noise(rad, turn, around, across, seed):
    """Smooth noise 0..1 on the wheel: `around` features in a full turn (closed), `across` from
    the rim to the tread."""
    rng = np.random.default_rng(seed)
    g = rng.random((across + 2, around))
    u, v = (turn / (2 * np.pi) % 1) * around, np.clip((rad - .66) / .34, 0, .999) * across
    iu, iv = u.astype(int) % around, v.astype(int)
    s = lambda t: t * t * (3 - 2 * t)
    fu, fv = s(u % 1), s(v % 1)
    j = (iu + 1) % around
    return (g[iv, iu] * (1 - fu) + g[iv, j] * fu) * (1 - fv) + (g[iv + 1, iu] * (1 - fu) + g[iv + 1, j] * fu) * fv


def dirty(rad, turn, rubber):
    """The tyre's side as a rally leaves it, painted on as on the 1997 wheels: brown dust lying
    unevenly over the rubber (and over the maker's worn lettering), dark patches between."""
    n = .50 * ring_noise(rad, turn, 5, 1, 5) + .32 * ring_noise(rad, turn, 17, 2, 6) + .18 * ring_noise(rad, turn, 41, 4, 7)
    n = np.clip((n - .30) / .40, 0, 1)
    fine = ring_noise(rad, turn, 90, 7, 8)
    edge = np.clip((rad - .86) / .12, 0, 1)
    amount = np.clip(n ** 1.25 * (.80 + .40 * fine) + .16 * edge, 0, 1)[..., None]
    mix = lambda a, b, k: np.array(a) * (1 - k[..., None]) + np.array(b) * k[..., None]
    span = lambda n: np.clip((n - .25) / .5, 0, 1)
    dust = mix((.42, .40, .24), (.52, .38, .27), span(ring_noise(rad, turn, 9, 2, 11)))
    dust = dust * .65 + .35 * mix((.40, .38, .30), (.62, .56, .40), span(ring_noise(rad, turn, 15, 3, 12)))
    letters = np.clip((rubber[..., 0] - rubber[..., 2] - .20) / .25, 0, 1)[..., None]
    base = np.array([.125, .118, .098]) * (.82 + .36 * fine)[..., None]
    c = base * (1 - amount) + dust * (.84 + .32 * ring_noise(rad, turn, 23, 2, 9))[..., None] * amount
    # moulded rings: the bead at the rim, the shoulder before the tread
    c = c * (1 - .45 * np.exp(-((rad - .670) / .018) ** 2) - .30 * np.exp(-((rad - .935) / .012) ** 2))[..., None]
    worn = letters * (.62 + .38 * ring_noise(rad, turn, 13, 1, 10))[..., None]
    return np.clip(c * (1 - worn) + np.array([.93, .56, .12]) * worn, 0, 1)


def wheels():
    size = 64
    im = Image.open(os.path.join(HERE, 'ortho', 'wheel.webp')).convert('RGBA')
    v = VIEWS['wheel']
    ppm = im.width / (v['right'][1] - v['right'][0])
    cx, cy, r = (AXLE[0] - v['right'][0]) * ppm, (v['up'][1] - AXLE[1]) * ppm, TYRE * ppm
    im = im.transform((512, 512), Image.EXTENT, (cx - r, cy - r, cx + r, cy + r), Image.BICUBIC)
    a = np.asarray(im).astype(np.float32) / 255
    y, x = (np.mgrid[0:512, 0:512] + .5) / 256 - 1
    rad, turn = np.hypot(x, y), np.arctan2(x, -y)
    dark = np.array([.045, .045, .050])
    raw = a[..., :3] * a[..., 3:] + dark * (1 - a[..., 3:])
    # the golden rim, behind its spokes the dark
    rgb = levels(raw, black=.05, white=.80, sat=1.32)
    gold = np.clip((raw[..., 0] - raw[..., 2] - .05) / .12, 0, 1)
    rgb = rgb * (.50 + .50 * gold)[..., None]
    rgb = np.clip(rgb, 0, 1) * np.array([1.0, .90, .66]) * (1.04 - .26 * np.clip(y + .1, 0, 1))[..., None]
    rim = .640
    tyre = np.clip((rad - rim) / .02, 0, 1)[..., None]
    rgb = np.clip(rgb, 0, 1) * (1 - tyre) + dirty(rad, turn, raw) * tyre
    # a little of the dust on the rim's edge
    lip = np.exp(-((rad - rim + .03) / .035) ** 2) * ring_noise(rad, turn, 9, 2, 41)
    rgb = rgb * (1 - .30 * lip[..., None]) + np.array(DUST) * .30 * lip[..., None]
    for f in (0, 1):
        c = rgb
        if f:
            base = Image.fromarray((rgb * 255).astype(np.uint8))
            acc = np.zeros_like(rgb)
            N = 36
            for k in range(N):            # smeared the way it turns
                acc += np.asarray(base.rotate((k / (N - 1) - .5) * 62, Image.BICUBIC), np.float32) / 255
            c = acc / N
            c = np.where((rad < .20)[..., None], rgb * .5 + c * .5, c)
        t = shrink(c, (rad < 1.0).astype(np.float32), (size, size), 0.6 if not f else 0)[0]
        cov = (rad < .996).reshape(size, 8, size, 8).mean((1, 3))      # (as round and as large as the picture can be)
        save('wheel', f, t, np.where(cov > .5, 1.0, 0.0))


# The tread runs half round the wheel (four of the barrel's eight sides) in 63 steps: texel column
# 63 is column 0 again, so that the picture meets itself without a seam. Rows of blocks of uneven
# length, as on real tyres: an even row would seem to stand still or run backwards at some speed.
ROWS = (6, 8, 7, 6, 8, 7, 6, 8, 7)
# across the tyre, from the outer edge, in 1/32 of the rear tyre's width: shoulder, two lines of
# blocks, inner shoulder. The narrower front tyre ends after the second line.
LINES = ((0, 7), (9, 15), (17, 23), (25, 32))


def around(t, v, cells, across, seed):
    """Smooth noise 0..1 on the tread, closed over the half turn (t 0..1), v 0..1 across."""
    g = np.random.default_rng(seed).random((across + 2, cells))
    s = lambda x: x * x * (3 - 2 * x)
    u, w = (t % 1) * cells, np.clip(v, 0, .999) * across
    iu, iw = u.astype(int) % cells, w.astype(int)
    fu, fw = s(u % 1), s(w % 1)
    j = (iu + 1) % cells
    return (g[iw, iu] * (1 - fu) + g[iw, j] * fu) * (1 - fw) + (g[iw + 1, iu] * (1 - fu) + g[iw + 1, j] * fu) * fw


def tread():
    """The tyre's face on the road: blocks of dark rubber, worn lighter here and there, brown dust
    packed in the grooves and lying unevenly over it all. The second picture, for wheels that turn
    fast, is the first smeared along the way it rolls: the grooves round the tyre remain."""
    W, H, ss = 64, 32, 8
    x = (np.arange((W + 2) * ss) + .5) / ss - 1.5       # a column more on either side
    y = (np.arange(H * ss) + .5) / ss
    x, y = np.meshgrid(x, y)
    t, v = x / 63, y / 32
    starts = np.concatenate([[0], np.cumsum(ROWS)]).astype(float)
    ramp = lambda d, w: np.clip(d / w + .5, 0, 1)
    block = np.zeros(x.shape)           # 1 on a block, 0 in a groove
    face = np.zeros(x.shape)            # the blocks' wear
    rng = np.random.default_rng(3)
    for k, (a, b) in enumerate(LINES):
        outer = k in (0, 3)
        mid = (a + b) / 2
        # the lines stand half a block apart, their cross grooves lean a little
        along = (x + (0, 3.4, 0, 3.4)[k] + (y - mid) * (.10, -.22, .22, -.10)[k]) % 63
        row = np.searchsorted(starts, along, 'right') - 1
        front, back = along - starts[row], starts[row + 1] - along
        across = np.minimum(np.where(a == 0, 99, y - a), np.where(b == 32, 99, b - y))
        here = (y >= a - 1) & (y < b + 1)
        half = .95 if outer else .75    # half the cross groove
        on = ramp(np.minimum(front, back) - half, .6) * ramp(across, .6)
        wear = rng.random(len(ROWS))[row] * .55 + .25 * np.clip(1 - (front - half) / 1.6, 0, 1) - .20 * np.clip(1 - (back - half) / 1.4, 0, 1)
        block = np.where(here, on, block)
        face = np.where(here, wear, face)
    fine = around(t, v, 42, 21, 21)
    patch = np.clip((.6 * around(t, v, 3, 1, 22) + .4 * around(t, v, 8, 3, 23) - .30) / .40, 0, 1)
    rubber = np.array([.135, .130, .118]) * (.85 + .30 * fine)[..., None] + np.array([.150, .145, .125]) * np.clip(face, 0, 1)[..., None]
    mix = lambda a, b, k: np.array(a) * (1 - k[..., None]) + np.array(b) * k[..., None]
    dust = mix((.40, .345, .22), (.48, .385, .26), around(t, v, 5, 2, 24)) * (.80 + .35 * fine)[..., None]
    deep = np.array([.075, .070, .060])
    full = np.clip(.50 + .55 * patch, 0, 1)[..., None]          # how full of dust the grooves are
    groove = deep * (1 - full) + dust * full
    film = (.06 + .34 * patch * (.6 + .6 * fine))[..., None]
    c = (rubber * (1 - film) + dust * film) * block[..., None] + groove * (1 - block)[..., None]
    # the edges take the sidewall's colour, as the finished wheel's picture has it there; the rest
    # is no lighter than that: a dark tyre still
    w = np.asarray(Image.open(os.path.join(OUT, 'wheel_0.png')).convert('RGBA')) / 255.0
    rad = np.hypot(*(np.mgrid[0:64, 0:64] - 31.5)) / 32
    wall = w[(w[..., 3] > .5) & (rad > .90) & (rad < .985)][:, :3].mean(0)
    edge = np.clip(1.5 - np.minimum(y, 32 - y) / 2, 0, 1)[..., None]
    light = .85 + .30 * patch
    c = c * .90 * (1 - edge) + wall * (light / light.mean(1, keepdims=True))[..., None] * edge
    # darker from the outer edge in, as under the car's body: the flat sides show less, as on the
    # 1997 cars, whose barrels are plain dark grey
    c = c * (1 - .55 * np.clip((y - 2) / 24, 0, 1) ** .8)[..., None]
    for f in (0, 1):
        if f:
            turn = c[:, :63 * ss]
            by = range(-round(.30 * 63 * ss), round(.30 * 63 * ss) + 1, 4)
            c = sum(np.roll(turn, k, 1) for k in by) / len(by)
            c = c[:, np.arange((W + 2) * ss) % (63 * ss)]
        save('tread', f, shrink(c, np.ones(x.shape), (W + 2, H), 0.4)[0][:, 1:-1])


def flap(W, H):
    """A mud flap: black rubber, bowed (a band of light down it), its upper end in the dark of the
    wheel's arch, caked with dust from the bottom up."""
    ss = 16
    x, y = np.meshgrid((np.arange(W * ss) + .5) / W / ss, (np.arange(H * ss) + .5) / H / ss)
    blot = .6 * around(x / 2, y, 8, 2, 51) + .4 * around(x / 2, y, 22, 5, 52)
    c = np.array([.120, .122, .125]) * (.80 + .40 * around(x / 2, y, 40, 9, 53))[..., None]
    sheen = .16 * shine(x + .10 * y, .30, .10) + .09 * shine(x + .10 * y, .74, .06)
    c = c + (sheen * (1 - .35 * y))[..., None] * np.array([.95, 1.0, 1.08])
    mud = np.clip((y - .74 + .55 * (blot - .5)) / .16, 0, 1) * .92 + .26 * np.clip(blot - .25, 0, 1)
    dust = np.array([.46, .385, .255]) * (.75 + .45 * around(x / 2, y, 30, 7, 54))[..., None]
    c = c * (1 - mud[..., None]) + dust * mud[..., None]
    rim = np.minimum(np.minimum(x, 1 - x) * 2, np.minimum(y * 1.2, 1 - y))
    c = c * np.clip(.25 + 3 * y, 0, 1)[..., None]
    return shrink(c * (1 - .45 * np.exp(-(rim / .05) ** 2))[..., None], np.ones(x.shape), (W, H), .5)[0]


def small():
    # the small pieces. Above: the scoop's mouth, black, the wheels' closed inner side
    W, H = 32, 16
    c = np.zeros((2 * H, W, 3)) + np.array([.050, .052, .060])
    # (the mouth: black between the lips of the paint, its four bars)
    y, x = (np.mgrid[0:8 * 8, 0:16 * 8] + .5) / 8
    lip = np.minimum(np.minimum(x - .5, 15.5 - x) * 1.0, np.minimum(y - .5, 7.5 - y))
    m = np.where((lip < .95)[..., None], np.array([.09, .24, .66]) * np.where(y < 2, 1.15, .80)[..., None], np.array([.030, .032, .040]))
    bars = np.min([np.abs(x - 8 - b) for b in (-4.4, -1.5, 1.5, 4.4)], 0) < .22
    m = np.where((bars & (lip >= .95))[..., None], np.array([.045, .080, .190]), m)
    c[:8, :16] = shrink(m, np.ones(x.shape), (16, 8), .3)[0]
    for k, v in enumerate((.30, .85, 1.0, .72, .45, .30)):      # the exhaust, burnt brown
        c[9 + k, 8:16] = np.array([.52, .36, .25]) * v
    # (the inner side: the rim's dark dish, the tyre's dusty wall round it)
    y, x = (np.mgrid[0:H * 8, 0:H * 8] + .5) / (H * 4) - 1
    rad, turn = np.hypot(x, y), np.arctan2(x, -y)
    k = np.clip((rad - .60) / .10, 0, 1)[..., None]
    dish = np.array([.085, .075, .060]) * (.7 + .9 * np.clip(rad / .6, 0, 1) ** 2)[..., None]
    wall = np.array([.205, .180, .125]) * (.80 + .40 * ring_noise(rad, turn, 7, 1, 31))[..., None]
    wall = wall * (1 - .35 * np.exp(-((rad - .72) / .05) ** 2))[..., None]
    c[:H, 16:] = shrink(dish * (1 - k) + wall * k, np.ones(x.shape), (H, H), 0)[0]
    c[H:] = flap(W, H)
    save('bits', 0, c)
    # the windows' own map: a sky with small clouds. Seen in the .blend only: in the menus the port
    # puts the 1997 cars' own picture from the disc in its place, in a race the game the track's
    save('mirror', 0, sky())


def sky():
    """128 x 128, repeating: grey-blue with drifting clouds of fine grain, as dark, as light and as
    uneven as the picture of the 1997 cars (mean (133, 161, 175), spread 19, 3.2 from texel to
    texel)."""
    rng = np.random.default_rng(11)
    n = np.zeros((128, 128))
    for cx, cy, amp in ((64, 32, .50), (32, 16, .42), (16, 8, .30), (8, 4, .20), (4, 2, .13), (2, 1, .09)):
        qx, qy = 128 // cx, 128 // cy
        g = rng.random((qy, qx))
        y, x = np.mgrid[0:128, 0:128]
        y, x = y / cy, x / cx
        iy, ix = y.astype(int), x.astype(int)
        s = lambda t: t * t * (3 - 2 * t)
        fy, fx = s(y - iy), s(x - ix)
        n += amp * ((g[iy % qy, ix % qx] * (1 - fx) + g[iy % qy, (ix + 1) % qx] * fx) * (1 - fy)
                    + (g[(iy + 1) % qy, ix % qx] * (1 - fx) + g[(iy + 1) % qy, (ix + 1) % qx] * fx) * fy)
    n = (n - n.mean()) / n.std()
    k = np.clip(.44 + .36 * n, 0, 1)[..., None]
    return np.array([.325, .550, .640]) * (1 - k) + np.array([.755, .735, .750]) * k + rng.normal(0, .008, (128, 128, 1))


def far():
    """The stand-in's two pictures: the whole car from the side (wheels and wing put back) and
    from above."""
    x0, ln, ht = model.FAR
    v, vw = VIEWS['left'], VIEWS['wing_left']
    im = Image.open(os.path.join(HERE, 'ortho', 'left.webp')).convert('RGBA')
    ppm = im.width / (v['right'][1] - v['right'][0])
    full = Image.new('RGBA', (round(ln * ppm), round(ht * ppm)))
    full.alpha_composite(im.crop((round((x0 - v['right'][0]) * ppm), 0, im.width, im.height)), (0, round((ht - v['up'][1]) * ppm)))
    wing = Image.open(os.path.join(HERE, 'ortho', 'wing_left.webp')).convert('RGBA')
    wing = wing.resize((round((vw['right'][1] - vw['right'][0]) * ppm), round((vw['up'][1] - vw['up'][0]) * ppm)), Image.LANCZOS)
    full.alpha_composite(wing, (round((vw['right'][0] - x0) * ppm), round((ht - vw['up'][1]) * ppm)))
    r = model.WHEEL_R
    d = round(2 * r * ppm)
    w = Image.open(os.path.join(HERE, 'textures', 'wheel_0.png')).resize((d, d), Image.LANCZOS)
    for xc in (-1.26, 1.26):
        full.alpha_composite(w, (round((xc - r - x0) * ppm), round((ht - 2 * r) * ppm)))
    a = np.asarray(full.resize((64 * 8, 16 * 8), Image.LANCZOS)).astype(np.float32) / 255
    c = levels(a[..., :3], **SIDE)
    x = np.broadcast_to(np.linspace(x0, x0 + ln, 64 * 8)[None, :], (16 * 8, 64 * 8))
    z = np.broadcast_to(np.linspace(ht, 0, 16 * 8)[:, None], x.shape)
    win = inside(x, z, DOOR) | inside(x, z, QUARTER) & (c.min(-1) < .75)
    c = np.where(win[..., None], np.array([.25, .28, .32]), c)
    t, cov = shrink(c, a[..., 3], (64, 16), .5)
    # solid down to the sill (the polygons end at the profile); below it only the wheels
    solid = cov > .5
    while not solid[:14].all():
        s = solid.astype(np.float32)
        n, c = np.zeros(s.shape), np.zeros(t.shape)
        for ax, d in ((0, 1), (0, -1), (1, 1), (1, -1)):
            e = np.roll(s, d, ax)
            e[{(0, 1): np.s_[0], (0, -1): np.s_[-1], (1, 1): np.s_[:, 0], (1, -1): np.s_[:, -1]}[ax, d]] = 0
            n, c = n + e, c + e[..., None] * np.roll(t, d, ax)
        new = ~solid & (n > 0)
        new[14:] = False
        t = np.where(new[..., None], c / np.maximum(n, 1)[..., None], t)
        solid |= new
    save('far_side', 0, t, np.where(solid, 1.0, 0.0))
    size = (16, 64)
    WIN['far_top'] = (('y', -.86, .86), ('x', x0 + ln, x0))
    rgb, a, val = cut('far_top', 'top', size, **TOP)
    rgb = dilate_big(rgb, a)
    # the screens as the nearer levels show them: grey, not the straight-on picture's pale sky
    x, y = val['x'], np.abs(val['y'])
    rgb = np.where(((x > 1.03) & (x < 1.52) & (y < .55) & (rgb.min(-1) > .16))[..., None], np.array([.26, .27, .28]), rgb)
    save('far_top', 0, shrink(rgb, np.ones_like(a), size, .5)[0])


def main():
    os.makedirs(OUT, exist_ok=True)
    sides()
    flat_views()
    glass()
    wheels()
    tread()
    small()
    far()


if __name__ == '__main__':
    main()
