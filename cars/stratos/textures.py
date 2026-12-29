"""The Stratos's game textures, cut out of the straight-on pictures of the high-polygon car
(`ortho.py`) at the 1997 cars' sizes (docs/re/cars.md).

    python cars/stratos/textures.py            writes cars/stratos/textures/<name>_<frame>.png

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

import pack
from model import WIN
from shape import arch, arch_radius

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


SIDE = dict(black=.055, white=.97, sat=1.22)
FACE = dict(black=.05, white=.90, sat=1.25)
TOP = dict(black=.15, white=.98, sat=1.10, gamma=1.28)


# The sizes the game keeps of the 1997 cars' pictures (a 254 x 48 side becomes 256 x 32 when
# it is loaded): the same for this car, so that it is no sharper than the others.
SIDE_SIZE, TOP_SIZE, FACE_SIZE = (256, 32), (64, 64), (128, 32)


def sides():
    size = SIDE_SIZE
    for tex, seed in (('left', 11), ('right', 23)):
        rgb, a, val = cut(tex, tex, size, **SIDE)
        x, z = val['x'], val['z']
        # painted light: the lower body falls into shade, as on the 1997 cars
        rgb = rgb * np.clip(.80 + .55 * (z - .16), 0, 1.0)[..., None]
        solid = a > .5
        # the wheel openings are holes
        d = np.abs(np.abs(x) - 1.09)
        r = np.where(x < 0, arch_radius(-1), arch_radius(1))
        top = np.where(d < r, .318 + np.sqrt(np.maximum(0, r * r - d * d)), np.where(d < r + .057, .318 - (d - r) * 3.2, 0))
        hole = z < top
        # nothing of the lamps, exhausts and underside may show on the body's side
        sill = np.where(d < .42, 0, .165)
        junk = (z < sill) | ((x > 1.752) & (z < .80))
        rgb = np.where((~solid | junk)[..., None], 0, rgb)
        full = np.where(junk, 0, a)
        keep = dilate(rgb[::4, ::4], full[::4, ::4], 60)
        big = np.repeat(np.repeat(keep, 4, 0), 4, 1)
        rgb = np.where((full > .5)[..., None], rgb, big)
        for f in (0, 1):
            c = rgb
            if f:
                hit = np.clip(1.25 - np.abs(z - .48) / .36, 0, 1) * np.clip((1.95 - np.abs(x + .05)) / .35, 0, 1)
                c = crumple(rgb, seed, hit)
            t, _ = shrink(c, np.ones_like(a), size)
            hs = hole.reshape(size[1], 8, size[0], 8).mean((1, 3)) > .5
            for half in (np.s_[:, :size[0] // 2], np.s_[:, size[0] // 2:]):
                # the flat top step of each opening is body: from the game's cameras it looked
                # like a slot over the tyre. The paint beside it runs on over it (and over the
                # old edge's shade in the line above), a little darker towards the new edge
                h, c = hs[half], t[half]
                top = np.argmax(h.any(1))
                u = np.nonzero(h[top])[0]
                a0, a1 = u[0] - 3, u[-1] + 3
                k = np.linspace(0, 1, a1 - a0 + 1)[:, None]
                for row, shade in ((top - 1, 1), (top, 1 - .12 * np.sin(np.pi * k) ** .5)):
                    c[row, a0:a1 + 1] = (c[row, a0] * (1 - k) + c[row, a1] * k) * shade
                h[top] = False
            save(tex, f, t, np.where(hs, 0.0, 1.0))


def flat_views():
    # bonnet, with the pod's top and the lamp lids
    size = TOP_SIZE
    rgb, a, val = cut('bonnet', 'top', size, **TOP)
    rgb = dilate_big(rgb, a)
    dark = rgb.max(-1) < .20
    glassy = dark & (val['x'] > -.96)                     # the cabin behind the screen's base
    rgb = np.where(glassy[..., None], np.array([.92, .93, .95]), rgb)
    for f in (0, 1):
        c = crumple(rgb, 5, np.clip((-.75 - val['x']) / .5, 0, 1), .8) if f else rgb
        save('bonnet', f, shrink(c, np.ones_like(a), size)[0])
    # roof and its wing
    size = (64, 64)
    rgb, a, val = cut('roof', 'top', size, **TOP)
    x, y = val['x'], val['y']
    rgb = dilate_big(rgb, np.where((rgb.max(-1) < .16) & (np.hypot(x - .19, y) > .31), 0, a))
    rgb = rgb * np.where((x > .50) & (x < .53), .62, 1.0)[..., None]        # the gap before the wing
    save('roof', 0, shrink(rgb, np.ones_like(a), size)[0])
    # louvres, deck, tail wing
    size = TOP_SIZE
    rgb, a, val = cut('engine', 'top', size, **TOP)
    x, y = val['x'], val['y']
    rgb = dilate_big(rgb, a)
    for k in range(7):                                     # the shadow in front of every vane
        xk = .612 + .101 * k + .118
        m = np.clip(1 - np.abs(x - xk) / .016, 0, 1) * (np.abs(y) < .56) * (x < 1.30)
        rgb = rgb * (1 - .75 * m[..., None])
    save('engine', 0, shrink(rgb, np.ones_like(a), size)[0])
    # tail: as it is, braking, broken
    size = FACE_SIZE
    rgb, a, val = cut('rear', 'rear', size, **FACE)
    y, z = val['y'], val['z']
    rgb = dilate_big(rgb, np.where((np.abs(y) > .80) & (z < .42), 0, a))
    rgb = rgb * np.where(z > .80, np.clip(1 - (.02 + .9 * (z - .80)), 0, 1), 1)[..., None]
    lamp = np.minimum(np.hypot(y - .62, z - .606), np.hypot(y + .62, z - .606))
    red = np.clip((.092 - lamp) / .006, 0, 1)[..., None]
    low = np.clip((.612 - z) / .006, 0, 1)[..., None]
    for f in range(3):
        c = rgb
        if f == 1:
            glow = np.exp(-(lamp / .13) ** 2)[..., None]
            c = np.clip(c + glow * np.array([.55, .02, .02]) * .5, 0, 1)
            hot = np.array([1.0, .20, .12]) + .75 * np.exp(-(lamp / .05) ** 2)[..., None] * np.array([0, 1, .9])
            c = c * (1 - red * low) + np.clip(hot, 0, 1) * red * low
        if f == 2:
            c = crumple(rgb, 31, np.clip(1.3 - np.abs(z - .5) / .34, 0, 1), 1.1)
            c = c * (1 - red * .75)
        save('rear', f, shrink(c, np.ones_like(a), size)[0])
    # nose: grille, indicators, lamps
    rgb, a, val = cut('front', 'front', size, **FACE)
    y, z = val['y'], val['z']
    fog = np.minimum(np.hypot(y - .243, z - .261), np.hypot(y + .243, z - .261)) < .084
    # the yellow lamps are polygons of their own: behind them goes what is between them
    row = np.array([np.median(r[np.abs(yy) < .12], 0) for r, yy in zip(rgb, y)])
    rgb = np.where(fog[..., None], row[:, None], rgb)
    # between and above the lamps the picture looks past them, at the bonnet: pod green, lid white
    pod = (np.abs(y) < .469) & (z > .50)
    disc = np.min([np.hypot(y - c, z - .581) for c in (-.345, -.115, .115, .345)], 0) < .108
    rgb = np.where((pod & ~disc)[..., None], np.array([.03, .42, .24]) * np.clip(.75 + (z - .5) * 1.6, .6, 1.1)[..., None], rgb)
    head = np.minimum(np.hypot(y - .576, z - .57), np.hypot(y + .576, z - .57))
    lid = (np.abs(y) >= .469) & (z > .57) & (head > .098)
    rgb = np.where(lid[..., None], np.array([.93, .94, .96]), rgb)
    lens = head < .080
    rgb = np.where(lens[..., None], np.clip(rgb * 1.15 + .10 + .35 * np.clip(1 - np.hypot(np.abs(y) - .60, z - .60) / .05, 0, 1)[..., None], 0, 1), rgb)
    # lower corners: the body's white
    for f in (0, 1):
        c = crumple(rgb, 77, np.clip(1.2 - np.abs(z - .42) / .3, 0, 1), 1.0) if f else rgb
        if f:
            c = c * np.where(lens | disc & (np.abs(y + .115) < .1), .35, 1)[..., None]
        save('front', f, shrink(c, np.ones_like(a), size)[0])
        if not f:           # night: the headlamps burn
            d = head / .080
            lit = np.clip(1.25 - .55 * d, 0, 1)[..., None] * np.array([1.0, .98, .88])
            save('front_night', f, shrink(np.where(lens[..., None], np.maximum(c, lit), c), np.ones_like(a), size)[0])
    # underside
    size = (64, 128)
    rgb, a, val = cut('under', 'under', size, ss=4, black=.0, white=1.0)
    g = rgb.mean(-1, keepdims=True)
    rng = np.random.default_rng(3)
    n = .55 * noise(g.shape[:2], 24, rng) + .45 * noise(g.shape[:2], 7, rng)
    x, y = val['x'], val['y']
    rib = .05 * (np.abs((x * 5) % 1 - .5) < .07) * (np.abs(y) < .5) + .06 * (np.abs(np.abs(y) - .42) < .018)
    pipe = .10 * np.clip(1 - np.abs(np.abs(y) - .16 - .05 * np.sin(x * 4)) / .05, 0, 1) * (x > -.2)
    c = np.clip(np.minimum(g, .30) * .7 + .05 + .15 * n[..., None] + (rib + pipe)[..., None], 0, 1) * np.array([1.0, .97, .93])
    save('under', 0, shrink(c, np.ones_like(a), size)[0])


def dilate_big(rgb, a, step=4):
    k = dilate(rgb[::step, ::step], a[::step, ::step], 80)
    k = np.repeat(np.repeat(k, step, 0), step, 1)
    return np.where((a > .5)[..., None], rgb, k)


# The windows' see-through texels lie over the reflection at 6/15. On the five 1997 cars they are
# a neutral grey ramp from black to 189 and more, mean 52-116, spread 34-63: light and dark
# painted on the glass, which gives the windows their depth.


def shine(x, at, width):
    return np.exp(-((x - at) / width) ** 2)


def glass():
    # the side: green pillar and sail, red roof edge, black seals around the glass
    size = (128, 32)
    rgb, a, val = cut('glass', 'left', size, **SIDE)
    x, z = val['x'], val['z']
    # the body's picture is empty where the glass is
    body = a > .5
    body |= x > .60
    rgb = dilate_big(rgb, a)
    cover = body.reshape(size[1], 8, size[0], 8).mean((1, 3))
    tt = shrink(np.where(body[..., None], rgb, 0), body.astype(np.float32), size, 0.3)[0]
    # light along the roof's edge, strongest over the door, a slanting streak, dark to the sill
    h = (z - .80) / .25         # 0 at the sill, 1 under the roof
    g = .03 + .50 * shine(h, .86, .34) * (.55 + .45 * shine(x, .02, .30)) + .34 * shine(h, .62, .30) * shine(x - .55 * (h - .6), -.12, .13)
    g += .22 * shine(x + .35 * (h - .5), .40, .10) * np.clip(h + .2, 0, 1)
    tg = shrink(np.repeat(np.clip(g, .015, .74)[..., None], 3, -1), np.ones_like(a), size, 0)[0]
    solid = cover > .45
    save('glass', 0, np.where(solid[..., None], tt, tg), np.where(solid, 1.0, .4))
    # the windscreen: a dark rubber frame, the green pillars; light under the roof and at the
    # bends, two slanting streaks, dark low in the middle
    size = (64, 32)
    W, H, ss = 64, 32, 8
    u, v = np.meshgrid((np.arange(W * ss) + .5) / W / ss, (np.arange(H * ss) + .5) / H / ss)
    g = .03 + .46 * shine(v, .10, .34) * (.72 + .28 * shine(u, .40, .22))
    g += .42 * (shine(u - .05 * v, .13, .085) + shine(u + .05 * v, .87, .085)) * (1 - .45 * v)
    g += .20 * shine(u + .20 * v, .42, .040) * (1 - .5 * v) + .12 * shine(u + .20 * v, .54, .022) * (1 - .5 * v)
    c = np.repeat(np.clip(g, .015, .74)[..., None], 3, -1)
    s = np.zeros(u.shape, bool)
    for m, col in (((v < .055) | (v > .955), (.06, .06, .07)), ((u < .022) | (u > .978), (.04, .36, .21)), (((u > .022) & (u < .04)) | ((u > .96) & (u < .978)), (.05, .05, .06))
                   ):
        c[m] = col
        s |= m
    cover = s.reshape(H, ss, W, ss).mean((1, 3))
    t = shrink(np.where(s[..., None], c, 0), s.astype(np.float32), size, 0)[0]
    g = shrink(c, np.ones(u.shape), size, 0)[0]
    solid = cover > .34
    save('screen', 0, np.where(solid[..., None], t, g), np.where(solid, 1.0, .4))


DUST = (.47, .40, .27)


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


def sidewall(rad, turn):
    """The tyre's side as a rally leaves it, painted on as on the 1997 wheels: brown dust lying
    unevenly around it, dark patches where the rubber shows, worn pale lettering."""
    n = .50 * ring_noise(rad, turn, 5, 1, 5) + .32 * ring_noise(rad, turn, 17, 2, 6) + .18 * ring_noise(rad, turn, 41, 4, 7)
    n = np.clip((n - .30) / .40, 0, 1)
    fine = ring_noise(rad, turn, 90, 7, 8)
    edge = np.clip((rad - .86) / .12, 0, 1)
    amount = np.clip(n ** 1.25 * (.80 + .40 * fine) + .16 * edge, 0, 1)[..., None]
    rubber = np.array([.125, .118, .098]) * (.82 + .36 * fine)[..., None]
    # the dust itself: olive mud here, reddish earth or pale sand there
    mix = lambda a, b, k: np.array(a) * (1 - k[..., None]) + np.array(b) * k[..., None]
    span = lambda n: np.clip((n - .25) / .5, 0, 1)
    dust = mix((.42, .40, .24), (.52, .38, .27), span(ring_noise(rad, turn, 9, 2, 11)))
    dust = dust * .65 + .35 * mix((.40, .38, .30), (.62, .56, .40), span(ring_noise(rad, turn, 15, 3, 12)))
    c = rubber * (1 - amount) + dust * (.84 + .32 * ring_noise(rad, turn, 23, 2, 9))[..., None] * amount
    # moulded rings: the bead at the rim, the shoulder before the tread
    c = c * (1 - .45 * np.exp(-((rad - .735) / .018) ** 2) - .30 * np.exp(-((rad - .935) / .012) ** 2))[..., None]
    # the maker's name above and below, half gone under the dirt
    im = Image.new('L', rad.shape, 0)
    font = ImageFont.truetype('C:/Windows/Fonts/arialbd.ttf', 40)
    h = rad.shape[0] / 2
    for side in (0, 180):
        for k, ch in enumerate('PIRELLI'):
            t = Image.new('L', (64, 64), 0)
            ImageDraw.Draw(t).text((32, 32), ch, font=font, fill=255, anchor='mm')
            a = side + (k - 3) * 9.5
            t = t.rotate(-a, Image.BICUBIC)
            s, d = math.sin(math.radians(a)), math.cos(math.radians(a))
            im.paste(255, (round(h + .845 * h * s - 32), round(h - .845 * h * d - 32)), t)
    name = np.asarray(im, np.float32)[..., None] / 255 * (.35 + .65 * ring_noise(rad, turn, 13, 1, 10))[..., None]
    return np.clip(c * (1 - .75 * name) + np.array([.62, .58, .46]) * .75 * name, 0, 1)


def wheels():
    size = 64
    im = Image.open(os.path.join(HERE, 'ortho', 'wheel.webp')).convert('RGBA')
    v = VIEWS['wheel']
    ppm = im.width / (v['right'][1] - v['right'][0])
    cx, cy = (-1.09 - v['right'][0]) * ppm, (v['up'][1] - .303) * ppm
    r = .303 * ppm
    im = im.crop((int(cx - r), int(cy - r), int(cx + r), int(cy + r))).resize((512, 512), Image.LANCZOS)
    a = np.asarray(im).astype(np.float32) / 255
    y, x = (np.mgrid[0:512, 0:512] + .5) / 256 - 1
    rad = np.hypot(x, y)
    dark = np.array([.05, .05, .055])
    rgb = a[..., :3] * a[..., 3:] + dark * (1 - a[..., 3:])
    rgb = levels(rgb, black=.03, white=.86, sat=1.12)
    rgb = rgb * (1 - .25 * np.clip((y + .1), 0, 1) * (rad < .70))[..., None]
    tyre = np.clip((rad - .70) / .03, 0, 1)[..., None]
    rgb = rgb * (1 - tyre) + sidewall(rad, np.arctan2(x, -y)) * tyre
    # a little of the dust on the rim's edge
    lip = np.exp(-((rad - .675) / .035) ** 2) * ring_noise(rad, np.arctan2(x, -y), 9, 2, 41)
    rgb = rgb * (1 - .30 * lip[..., None]) + np.array(DUST) * .30 * lip[..., None]
    for f in (0, 1):
        c = rgb
        if f:
            base = Image.fromarray((rgb * 255).astype(np.uint8))
            acc = np.zeros_like(rgb)
            N = 36
            for k in range(N):            # one spoke pitch either way, smeared
                acc += np.asarray(base.rotate((k / (N - 1) - .5) * 62, Image.BICUBIC), np.float32) / 255
            c = acc / N
            c = np.where((rad < .20)[..., None], rgb * .5 + c * .5, c)
        t = shrink(c, (rad < 1.0).astype(np.float32), (size, size), 0.5 if not f else 0)[0]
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
    """A mud flap: rubber with worn yellow lettering, caked with dust from the bottom up."""
    ss = 16
    x, y = np.meshgrid((np.arange(W * ss) + .5) / W / ss, (np.arange(H * ss) + .5) / H / ss)
    blot = .6 * around(x / 2, y, 8, 2, 51) + .4 * around(x / 2, y, 22, 5, 52)
    c = np.array([.165, .160, .145]) * (.80 + .40 * around(x / 2, y, 40, 9, 53))[..., None]
    im = Image.new('L', (W * ss, H * ss), 0)
    font = ImageFont.truetype('C:/Windows/Fonts/arialbd.ttf', 108)
    ImageDraw.Draw(im).text((W * ss / 2, H * ss * .68), 'PIRELLI', font=font, fill=255, anchor='mm')
    name = np.asarray(im, np.float32)[..., None] / 255 * (.62 + .38 * np.clip((blot - .25) / .3, 0, 1))[..., None]
    c = c * (1 - name) + np.array([.78, .66, .22]) * name
    mud = np.clip((np.abs(y - .66) - .22 + .30 * (blot - .5)) / .14, 0, 1) * np.where(y > .6, .95, .60) + .24 * blot
    dust = np.array([.46, .385, .255]) * (.75 + .45 * around(x / 2, y, 30, 7, 54))[..., None]
    c = c * (1 - mud[..., None]) + dust * mud[..., None]
    rim = np.minimum(np.minimum(x, 1 - x) * 2, np.minimum(y * 1.2, 1 - y))
    return shrink(c * (1 - .45 * np.exp(-(rim / .05) ** 2))[..., None], np.ones(x.shape), (W, H), .5)[0]


def small():
    # the yellow lamp
    a = np.asarray(Image.open(os.path.join(HERE, 'ortho', 'fog.webp')).convert('RGBA').resize((256, 256), Image.LANCZOS)).astype(np.float32) / 255
    rgb = levels(a[..., :3], black=.04, white=.85, sat=1.2)
    t, cov = shrink(rgb, a[..., 3], (32, 32), .5)
    save('fog', 0, t, np.where(cov > .5, 1.0, 0.0))
    # the small pieces. Above: black, the exhausts' metal, the wheels' closed inner side
    W, H = 32, 16
    c = np.zeros((2 * H, W, 3)) + np.array([.075, .075, .085])
    for y in range(H):
        s = math.sin(math.pi * (y - 1) / 12) if 1 <= y <= 13 else 0
        c[y, 9:16] = np.array([.25, .26, .28]) + .55 * max(0, s) ** 2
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
    """The stand-in's two pictures: the whole car from the side (wheels put back) and from
    above."""
    v = VIEWS['left']
    im = Image.open(os.path.join(HERE, 'ortho', 'left.webp')).convert('RGBA')
    ppm = im.width / (v['right'][1] - v['right'][0])
    wim = Image.open(os.path.join(HERE, 'textures', 'wheel_0.png'))
    full = Image.new('RGBA', (round(3.82 * ppm), round(1.15 * ppm)))
    full.paste(im, (round((v['right'][0] + 1.99) * ppm), round((1.15 - v['up'][1]) * ppm)), im)
    # (round on the screen, where the body is taller than it is long)
    dx, dz = 2 * pack.WHEEL / pack.S, 2 * pack.WHEEL / (1.2 * pack.H)
    w = wim.resize((round(dx * ppm), round(dz * ppm)), Image.LANCZOS)
    for xc in (-1.09, 1.09):
        full.paste(w, (round((xc - dx / 2 + 1.99) * ppm), round((1.15 - dz) * ppm)), w)
    a = np.asarray(full.resize((64 * 8, 16 * 8), Image.LANCZOS)).astype(np.float32) / 255
    c = levels(a[..., :3], **SIDE)
    x = np.linspace(-1.99, 1.83, 64 * 8)
    z = np.linspace(1.15, 0, 16 * 8)
    win = (a[..., 3] < .5) & (x[None, :] > -.5) & (x[None, :] < .6) & (z[:, None] > .8) & (z[:, None] < 1.07) & (z[:, None] < .78 + (x[None, :] + .5) * .75)
    c = np.where(win[..., None], np.array([.25, .28, .32]), c)
    al = np.where(win, 1, a[..., 3])
    t, cov = shrink(c, al, (64, 16), .5)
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
    WIN['far_top'] = (('y', -.80, .80), ('x', 1.83, -1.99))
    rgb, a, val = cut('far_top', 'top', size, **TOP)
    rgb = dilate_big(rgb, a)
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
