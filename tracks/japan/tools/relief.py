"""The relief of Rally Japan that turns on the pages of the time attack and of the championship:
tracks/japan/game/relief.3dx (the model), relief.raw (its texture, 256 x 256 colour numbers) and
relief.hic (256 RGB565 colours). Made from the scene alone, so make it again when the course has
changed:

    python tracks/japan/tools/relief.py [track.srts] [folder for .png copies]

As the 1997 ones: an aerial picture of the land with the road drawn wider than it is, over hills
raised 1.8 times, with a few landmarks as blocks, all in one texture. The model's material is number 65
of MAPS.MLB, the first one after the game's own; the program adds it there.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
# (last: there is a pictures.py there too)
sys.path.append(os.path.join(HERE, '..', '..', '..', 'cars', 'tools'))
import srgfx  # noqa: E402
from pictures import GAME, rgb565  # noqa: E402
from scene import Scene, from_above  # noqa: E402

MATERIAL, OPAQUE = 65, 0x10
# The model (as large as the game's): along the page (Maya's -x), across it (-z), how much higher
# than it is, and how far below the middle its lowest point lies. One part holds at most 906 polygons (the last one must begin within 32 KB)
# and 1000 points: the land takes 704 and 391.
LONG, WIDE, RAISED, DOWN = 7800, 5500, 1.8, -700
POINTS = 23, 17
METRE = 2.0     # of the pictures from above
EDGE = 60       # metres of land round the road
ROWS = 232      # rows of the texture for the land; the landmarks' walls and roofs are below them

# Landmarks: the end of the node's name, the blocks from the ground up (how wide, how high, how wide the roof
# at its foot and at its top, how high the roof; of the whole), the walls' and the roof's colours, how
# much larger than it is (it would be lost on a map)
CASTLE = [(.80, .22, .80, .80, 0), (.62, .20, .74, .46, .10), (.42, .16, .54, .26, .10), (.26, .10, .38, .02, .12)]
PAGODA = [(.42, .16, .74, .40, .07), (.38, .14, .68, .34, .07), (.33, .13, .60, .30, .07), (.28, .12, .52, .02, .12)]
HALL = [(.70, .26, .96, .60, .14), (.55, .18, .78, .04, .20)]
LANDMARKS = [
    ('_C01_dark_castle', CASTLE, (92, 86, 80), (52, 54, 60), 1.5),
    ('_C02_white_castle', CASTLE, (232, 230, 222), (84, 92, 104), 1.5),
    ('_P01_pagoda', PAGODA, (206, 50, 34), (122, 46, 36), 2.3),
    ('_K01_golden_pavilion', HALL, (226, 170, 40), (110, 86, 54), 1.6),
]


def blurred(a, sigma):
    """Gaussian, the edges held."""
    n = max(1, int(3 * sigma + .5))
    k = np.exp(-.5 * (np.arange(-n, n + 1) / sigma) ** 2)
    k /= k.sum()
    for axis in (0, 1):
        p = np.pad(a, [(n, n) if i == axis else (0, 0) for i in (0, 1)], 'edge')
        # by the transform: the widest is as wide as the picture
        size = p.shape[axis] + 2 * n
        f = np.fft.rfft(p, size, axis) * np.fft.rfft(k, size)[(slice(None), None) if axis == 0 else (None, slice(None))]
        out = np.fft.irfft(f, size, axis)
        a = np.take(out, np.arange(2 * n, 2 * n + a.shape[axis]), axis)
    return a


def land(top, ground):
    """Heights everywhere: the scene's where it has ground, hills running out from its edges elsewhere."""
    have = np.isfinite(ground)
    h = np.where(have, ground, 0)
    weight, total = np.zeros(h.shape), np.zeros(h.shape)
    for k in (4, 10, 25, 60, 150):      # near ground counts most
        w = blurred(have.astype(float), k)
        total += np.maximum(blurred(h * have, k), 0) * 40. ** -np.log(k)
        weight += np.maximum(w, 1e-9) * 40. ** -np.log(k)
    out = np.where(have, ground, total / weight)
    for k in (30, 15, 7, 4):
        for _ in range(4):
            out = np.where(have, ground, blurred(out, k))
    rng = np.random.default_rng(8)
    noise = sum(blurred(rng.standard_normal(h.shape), k) * k for k in (1.5, 4, 10, 22))
    noise /= noise.std()
    far = 1 - np.clip(blurred(have.astype(float), 14) * 2, 0, 1)
    return np.where(have, ground, out + far * 16 * np.clip(noise + .7, -.2, 3)), noise


def aerial(colour, top, road, noise, line, height):
    """The texture's land, 256 x ROWS: columns along the page, rows across it. `line`: the racing
    line in pixels of `colour`."""
    h, w = road.shape
    seen = np.isfinite(top) & (colour.sum(2) > 0)
    forest = np.array([50, 64, 34]) + noise[..., None] * np.array([9, 11, 6])
    # woods as beside the course: dark cedars, with maples and cherry trees among them
    rng = np.random.default_rng(3)
    for much, tree in ((1.9, (112, 62, 34)), (2.0, (134, 100, 46)), (2.5, (164, 128, 134))):
        spots = blurred(rng.standard_normal(road.shape), 2.8)
        groves = blurred(rng.standard_normal(road.shape), 16)
        there = np.clip((spots / spots.std() + groves / groves.std() - much) * .7, 0, .6)[..., None]
        forest = forest * (1 - there) + np.array(tree) * there
    # light from the upper left on the slopes, as painted into the game's
    gy, gx = np.gradient(blurred(height, 2.5), METRE)
    sun = np.clip(1 + .9 * (gx * .7 + gy * .7), .62, 1.4)[..., None]
    rgb = np.where(seen[..., None], colour * 1.14, forest) * sun
    # the road's own colour along it, without what stands over it
    weight = blurred(road.astype(float), 3) + 1e-6
    own = np.stack([blurred(np.where(road, colour[..., k], 0), 3) / weight for k in range(3)], -1)
    x, y = np.clip(line[:, 0].astype(int), 0, w - 1), np.clip(line[:, 1].astype(int), 0, h - 1)
    c = np.where(weight[y, x, None] > .15, np.clip(own[y, x] * 1.45 + 20, 0, 255), 150.)   # (the tunnel: grey)
    k = 4
    big = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8)).resize((256, ROWS), Image.BOX).resize((256 * k, ROWS * k), Image.BICUBIC)
    d = ImageDraw.Draw(big)
    # as wide in both directions on the model, whose texels are longer across
    rx, ry = 1, (LONG / 256) / (WIDE / ROWS)
    for r, colours in ((2.5, np.full_like(c, 40)), (1.75, c)):
        for (u, v), q in zip(line / (w, h) * (256 * k, ROWS * k), colours):
            d.ellipse((u - r * rx * k, v - r * ry * k, u + r * rx * k, v + r * ry * k), fill=tuple(int(t) for t in q))
    return np.asarray(big.resize((256, ROWS), Image.BOX))


def walls(texture):
    """The landmarks' walls and roofs, 16 texels wide each, in the rows below the land; returns where
    each lies (first column)."""
    at = {}
    for i, (name, _, wall, roof, _) in enumerate(LANDMARKS):
        x = 32 * i
        at[name] = x
        y0 = ROWS + 2
        t = texture[y0:, x:x + 32]
        t[:, :16] = wall
        t[:, 16:] = roof
        t[8:11, 2:14:4] = np.array(wall) * .35      # windows
        t[8:11, 3:14:4] = np.array(wall) * .35
        t[::3, 16:] = np.array(roof) * .75          # rows of tiles
        t[-3:, 16:] = np.minimum(np.array(roof) * 1.5, 255)
    return at


class Solid:
    """Triangles with their visible sides outwards."""

    def __init__(self):
        self.vertices, self.uvs, self.faces = [], [], []

    def vertex(self, p, uv):
        self.vertices.append(tuple(int(round(v)) for v in p))
        self.uvs.append(uv)
        return len(self.vertices) - 1

    def ring(self, middle, turn, low, high, y0, y1, column):
        """Four sides from a rectangle of half sizes `low` at height y0 to one of `high` at y1."""
        c, s = np.cos(turn), np.sin(turn)
        corner = lambda half, y, k: (middle[0] + c * half[0] * k[0] - s * half[1] * k[1], y, middle[1] + s * half[0] * k[0] + c * half[1] * k[1])
        around = [(1, 1), (1, -1), (-1, -1), (-1, 1)]
        for a, b in zip(around, around[1:] + around[:1]):
            flat = max(high) < 25     # to a point: one triangle
            p = [self.vertex(corner(low, y0, a), (column + 1, 254)), self.vertex(corner(low, y0, b), (column + 15, 254)),
                 self.vertex(corner(high, y1, b), (column + 15, ROWS + 4))]
            self.faces.append(p)
            if not flat:
                self.faces.append([p[0], p[2], self.vertex(corner(high, y1, a), (column + 1, ROWS + 4))])


def landmark(solid, s, name, blocks, larger, column, place):
    """`name`'s blocks where it stands; `place` maps the world to the model."""
    which = np.array([n[0].endswith(name) for n in s.nodes])[s.node]
    if not which.any():
        print('not on this course:', name)
        return
    node = s.nodes[s.node[which][0]]
    p = s.pos[which].reshape(-1, 3)
    low, high = p.min(0), p.max(0)
    axis = node[3][0, :3]
    turn = np.arctan2(axis[2], axis[0])
    # its sizes in its own directions
    c, n = np.cos(turn), np.sin(turn)
    a, b = p[:, 0] * c + p[:, 2] * n, -p[:, 0] * n + p[:, 2] * c
    middle = [(a.max() + a.min()) / 2, (b.max() + b.min()) / 2]
    middle = [middle[0] * c - middle[1] * n, middle[0] * n + middle[1] * c]
    x, y, z, k = place(np.array([middle[0], low[1], middle[1]]))
    half = np.array([np.ptp(a), np.ptp(b)]) / 2 * k * larger
    # relief x = -z, relief z = -x of the world: its directions change places
    half, turn = half[::-1], -turn
    tall = (high[1] - low[1]) * k * larger
    y -= .03 * tall
    for wide, up, eaves, ridge, roof in blocks:
        solid.ring((x, z), turn, half * wide, half * wide * .96, y, y + up * tall, column)
        y += up * tall
        if roof:
            solid.ring((x, z), turn, half * eaves, half * ridge, y - .02 * tall, y + roof * tall, column + 16)
            y += roof * tall * .8


def make(path, copies=None):
    s = Scene(path)
    drive = s.pos[s.road].reshape(-1, 3)
    # (the rectangle has the model's proportions)
    x0, z0 = drive[:, 0].min() - EDGE, drive[:, 2].min() - EDGE
    x1, z1 = drive[:, 0].max() + EDGE, drive[:, 2].max() + EDGE
    more = (x1 - x0) * WIDE / LONG - (z1 - z0)
    x0, x1 = (x0, x1) if more > 0 else (x0 + more * LONG / WIDE / 2, x1 - more * LONG / WIDE / 2)
    z0, z1 = (z0 - more / 2, z1 + more / 2) if more > 0 else (z0, z1)
    colour, top, ground, road = from_above(s, x0, x1, z0, z1, METRE, hide=('/people', '|people', '/vehicles', '|vehicles'))
    height, noise = land(top, ground)
    line = s.line()[0]
    line = np.stack([(x1 - line[:, 0]) / METRE, (z1 - line[:, 2]) / METRE], -1)
    texture = np.zeros((256, 256, 3), np.uint8)
    texture[:ROWS] = aerial(colour, top, road, noise, line, height)
    texture[ROWS:ROWS + 2] = texture[ROWS - 1]
    column = walls(texture)

    h, w = height.shape
    k = LONG / (x1 - x0)
    smooth = blurred(height, 3)
    lowest = smooth.min()
    solid = Solid()
    nu, nv = POINTS
    for b in range(nv):
        for a in range(nu):
            y = smooth[min(h - 1, round(b * (h - 1) / (nv - 1))), min(w - 1, round(a * (w - 1) / (nu - 1)))]
            solid.vertex(((b / (nv - 1) - .5) * WIDE, (y - lowest) * k * RAISED + DOWN, (a / (nu - 1) - .5) * LONG),
                         (round(1 + a * 254 / (nu - 1)), round(1 + b * (ROWS - 2) / (nv - 1))))
    for b in range(nv - 1):
        for a in range(nu - 1):
            p = b * nu + a
            solid.faces += [[p, p + 1, p + nu], [p + 1, p + nu + 1, p + nu]]
    grid = np.array(solid.vertices)

    def place(p):
        """A point of the world on the model: its ground there, and the model's units a metre."""
        x, z = ((z1 - p[2]) / (z1 - z0) - .5) * WIDE, ((x1 - p[0]) / (x1 - x0) - .5) * LONG
        a, b = np.clip((z / LONG + .5) * (nu - 1), 0, nu - 1.001), np.clip((x / WIDE + .5) * (nv - 1), 0, nv - 1.001)
        i, j = int(a), int(b)
        y = grid[[j * nu + i, j * nu + i + 1, (j + 1) * nu + i, (j + 1) * nu + i + 1], 1]
        return x, float(y.min()), z, k

    for name, blocks, _, _, larger in LANDMARKS:
        landmark(solid, s, name, blocks, larger, column[name], place)

    picture = Image.fromarray(texture)
    q = picture.quantize(256, method=Image.Quantize.MEDIANCUT, kmeans=2, dither=Image.Dither.NONE)
    palette = np.zeros(256, '<u2')
    found = rgb565(np.array(q.getpalette()).reshape(-1, 3))
    palette[:len(found)] = found
    types = [OPAQUE] * (MATERIAL + 1)
    # clockwise on the screen: the land seen from above, the blocks from outside
    part = srgfx.make_part(solid.vertices, solid.uvs, [(MATERIAL, f, 0) for f in solid.faces], 'mv_map8', types)
    data = srgfx.write_model(srgfx.make_model(part))
    for name, d in (('relief.3dx', data), ('relief.hic', palette.tobytes()), ('relief.raw', np.asarray(q).astype(np.uint8).tobytes())):
        open(os.path.join(GAME, name), 'wb').write(d)
    v = np.array(solid.vertices)
    print(f'relief: {len(v)} points, {len(solid.faces)} triangles, y {v[:, 1].min()}..{v[:, 1].max()}, radius {part.radius}, {len(data)} bytes; '
          f'{sum(p.normal[1] < 0 for p in part.polys[:2 * (nu - 1) * (nv - 1)])} of {2 * (nu - 1) * (nv - 1)} of the land face up')
    if copies:
        picture.save(os.path.join(copies, 'relief.png'))


if __name__ == '__main__':
    make(sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', '..', 'rally_japan.srts'), sys.argv[2] if len(sys.argv) > 2 else None)
