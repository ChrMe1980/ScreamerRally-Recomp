"""Pack the low-polygon Stratos into the game's own car files (docs/re/cars.md).

    python cars/stratos/pack.py <model.json> <out folder> [--name AUTO6]

Writes <out>/day/AUTO6.3DX .MLB .HIC and <out>/night/... : what the game keeps for each car
in GFX\\CARS102.DAT (day) and GFX\\CARS112.DAT (night).
"""
import json
import math
import os
import struct
import sys

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..', 'tools'))
import srgfx  # noqa: E402

TEX = os.path.join(HERE, 'textures')

# Game units per metre. The 1997 cars are longer, wider and lower than life in the game's 300
# units to the metre (340..370 along and across, 290..300 up): so is the Stratos, or it would
# look like a toy beside them.
S, H = 340.0, 310.0
# The game draws everything 1.2 times taller than a square-pixel view would (its 640 x 400 picture
# fills a 4:3 screen, docs/re/native/transforms.md), so a wheel that is round in units is an upright
# ellipse on the screen, and it turns. This car's wheels carry a mark after their name, where the
# game's files have zeros: the program draws a marked part 1.2 times lower after it has turned it, so
# it is round on the screen at every angle (crates/sr-runtime/src/roundwheels.rs). Their radius in
# units: between the body's scale along (106) and its scale in height on the screen (116).
ROUND = b'round'
WHEEL = 112.0

# name: type, frames, palette group, frame chosen by the car's state bits
# (1 brake, 2 wheels turning fast, 4 front, 8 rear, 16 right side, 32 left side damaged)
bit = lambda b: (lambda s: int(bool(s & b)))
MATERIALS = [
    ('left', 0x40, 2, 'sides', bit(32)),
    ('right', 0x40, 2, 'sides', bit(16)),
    ('bonnet', 0x10, 2, None, bit(4)),
    ('front', 0x10, 2, None, bit(4)),
    ('roof', 0x10, 1, None, None),
    ('engine', 0x10, 1, None, None),
    ('rear', 0x10, 3, None, lambda s: 2 if s & 8 else s & 1),
    ('glass', 0x100, 1, None, None),
    ('screen', 0x100, 1, None, None),
    ('mirror', 0xA0, 1, None, None),
    ('wheel', 0x40, 2, None, bit(2)),
    ('tread', 0x10, 2, None, bit(2)),
    ('fog', 0x40, 1, None, None),
    ('under', 0x10, 1, None, None),
    ('bits', 0x10, 1, None, None),
    ('flat', 0x80, 0, None, None),
    ('far_side', 0x40, 1, 'far', None),
    ('far_top', 0x10, 1, 'far', None),
]
INDEX = {m[0]: k for k, m in enumerate(MATERIALS)}
BEAM = len(MATERIALS)           # night only
KEY = {'left': (24, 24, 28), 'right': (24, 24, 28), 'wheel': (32, 32, 32), 'fog': (24, 24, 24), 'far_side': (48, 48, 52)}


def rgb565(r, g, b):
    return (int(r) >> 3) << 11 | (int(g) >> 2) << 5 | int(b) >> 3


def quantise(pixels, n):
    """n colours for an (N, 3) uint8 array, and every pixel's index: median cut, then k-means."""
    im = Image.fromarray(pixels.reshape(1, -1, 3), 'RGB')
    q = im.quantize(n, Image.Quantize.MEDIANCUT, kmeans=3, dither=Image.Dither.NONE)
    pal = np.array(q.getpalette()[:3 * n], np.uint8).reshape(-1, 3)
    return pal, np.asarray(q).reshape(-1)


def textures(night):
    """[Material], [palette]"""
    groups = {}
    for name, typ, n, group, pick in MATERIALS:
        if n:
            groups.setdefault(group or name, []).append((name, typ, n))
    pals, index, pal_of, size_of = [], {}, {}, {}
    for g, members in groups.items():
        ims = []
        for name, typ, n in members:
            for f in range(n):
                p = os.path.join(TEX, '%s_%d.png' % (name, f))
                pn = os.path.join(TEX, '%s_night_%d.png' % (name, f))
                if night and os.path.exists(pn):
                    p = pn
                ims.append((name, f, typ, np.asarray(Image.open(p).convert('RGBA'))))
        keyed = any(t == 0x40 for _, _, t, _ in ims)
        alpha = ims[0][2] == 0x100
        solid = np.concatenate([a[a[..., 3] > 200][:, :3] for *_, a in ims])
        n = 239 if alpha else 255 if keyed else 256
        base = 1 if alpha or keyed else 0
        pal, idx = quantise(solid, n)
        table = [0] * 256
        for k, c in enumerate(pal):
            table[base + k] = rgb565(*c)
        if keyed:
            key = rgb565(*KEY[members[0][0]])
            table = [table[0]] + [c if c != key else c ^ 0x0020 for c in table[1:]]
            table[0] = key
        if alpha:
            tint = np.concatenate([a[(a[..., 3] > 20) & (a[..., 3] <= 200)][:, :3] for *_, a in ims])
            tp, ti = quantise(tint, 16)
            for k, c in enumerate(tp):
                table[0xF0 + k] = rgb565(*c)
        at = tat = 0
        for name, f, typ, a in ims:
            out = np.zeros(a.shape[:2], np.uint8)
            m = a[..., 3] > 200
            out[m] = idx[at:at + m.sum()] + base
            at += m.sum()
            if alpha:
                m = (a[..., 3] > 20) & (a[..., 3] <= 200)
                out[m] = ti[tat:tat + m.sum()] + 0xF0
                tat += m.sum()
            index[name, f] = out
            size_of[name] = (a.shape[1], a.shape[0])
        for name, *_ in members:
            pal_of[name] = (len(pals), len(pal) + base)
        pals.append(table)
    mats = []
    for name, typ, n, group, pick in MATERIALS:
        if not n:
            mats.append(srgfx.Material(typ))
            continue
        p, used = pal_of[name]
        m = srgfx.Material(typ, *size_of[name], palette=0x200 * p, word1=min(used, 255))
        keys = [pick(s) if pick else 0 for s in range(128)]
        rows = [[bytes(r) for r in index[name, f]] for f in range(n)]
        m.frames = [rows[k] for k in keys]
        m.frame_keys = keys
        mats.append(m)
    if night:
        mats.append(beam_texture(len(pals)))
        pals.append([rgb565(8 * (k & 31), 8 * (k & 31), 8 * (k & 31)) for k in range(256)])
    return mats, pals


def beam_texture(pal):
    """The headlights' glow: white, its strength in the index (30h + 0..15, 8 at the most, as
    the 1997 cars' lamps), gone well before the picture's edges so that no polygon shows."""
    w, h = 64, 128
    u = np.abs((np.arange(w) + .5) / w * 2 - 1)[None, :]
    v = ((np.arange(h) + .5) / h)[:, None]
    half = .62 * np.sqrt(np.clip((v - .07) / .30, 0.001, 1) * np.clip((.95 - v) / .16, 0.001, 1))
    a = 8.2 * np.clip(1 - (u / half) ** 2, 0, 1) ** .8 * np.clip((v - .08) / .14, 0, 1) * np.clip((.94 - v) / .18, 0, 1)
    rows = [bytes(0 if t < .35 else 0x30 + int(t + .5) for t in r) for r in a]
    m = srgfx.Material(0x120, w, h, palette=0x200 * pal, word1=255)
    m.frames, m.frame_keys = [rows] * 128, [0] * 128
    return m


# ------------------------------------------------------------------ geometry
def to_game(p):
    return (-p[1] * S, p[2] * H, p[0] * S)


def cross(a, b):
    return np.array([a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]])


def outward(v, idx):
    """Unit normal (pointing to the visible side) and double area of a polygon."""
    n = np.zeros(3)
    for k in range(1, len(idx) - 1):
        n += cross(np.subtract(v[idx[k]], v[idx[0]], dtype=float), np.subtract(v[idx[k + 1]], v[idx[0]], dtype=float))
    ln = np.linalg.norm(n)
    return n / (ln or 1), ln


CALM = .22          # how much of the windows' own curve the reflection follows


def window_normals(verts, polys):
    """A normal for every vertex, pointing inwards as the 1997 files store them: smooth over
    the panes of the windscreen, and leaning to the neighbouring sheet metal, which bends the
    reflection in the flat side windows. Then calmed: turned most of the way to the mean of the
    whole window (the windscreen's four panes are one), so that a window shows as much of the
    reflection's picture as the 1997 cars' do (CALM)."""
    pos = {}
    for mat, idx, _ in polys:
        n, area = outward(verts, idx)
        for i in idx:
            pos.setdefault(verts[i], []).append((n, area, MATERIALS[mat][0] == 'mirror'))
    out = []
    glass = {}
    for mat, idx, _ in polys:
        if MATERIALS[mat][0] == 'mirror':
            n, _a = outward(verts, idx)
            for i in idx:
                glass.setdefault(i, n)
    for i, v in enumerate(verts):
        own = glass.get(i)
        acc = np.zeros(3)
        seen = []
        for n, area, mir in pos.get(v, []):
            if own is not None and n @ own < (.30 if mir else -.2):
                continue
            if any(np.allclose(n, s, atol=1e-3) for s in seen):
                continue
            seen.append(n)
            acc += n * (1.0 if mir else .30)
        if not acc.any():
            acc = np.array([0.0, 1.0, 0.0])
        acc /= np.linalg.norm(acc)
        out.append(-acc)
    window = list(range(len(verts)))        # corners of one window: joined over its panes
    for mat, idx, _ in polys:
        if MATERIALS[mat][0] == 'mirror':
            for i in idx[1:]:
                a, b = window[idx[0]], window[i]
                window = [a if w == b else w for w in window]
    for w in {window[i] for i in glass}:
        own = [i for i in glass if window[i] == w]
        mean = np.zeros(3)
        for mat, idx, _ in polys:
            if MATERIALS[mat][0] == 'mirror' and window[idx[0]] == w:
                n, area = outward(verts, idx)
                mean -= n * area
        mean /= np.linalg.norm(mean)
        for i in own:
            n = mean + (out[i] - mean) * CALM
            out[i] = n / np.linalg.norm(n)
    return out


def sector(k):
    """A direction (from the car to the camera) in the middle of order k's sector."""
    # bit 0: x >= 0, bit 1: z >= 0, bit 2: |x| >= |z| (81eac); the lists hold every polygon,
    # so a wrong guess of a sector can only cost sorting, never a missing polygon
    a, b = (2.0, 1.0) if k & 4 else (1.0, 2.0)
    d = np.array([a if k & 1 else -a, -1.2 if k & 8 else 1.2, b if k & 2 else -b])
    return d / np.linalg.norm(d)


def make_part(src, night_beams=False):
    """A game part from a json part: shared corners, normals, orders."""
    name = src['name']
    wheel = name[0] in 'fr' and name[-1] in 'ix' and len(name) == 3 and name != 'fai' or name in ('blx', 'brx')
    keys, verts, uvs, polys = {}, [], [], []
    wid = max((abs(p[1]) for q in src['polys'] for p in q['pts']), default=0)
    for q in src['polys']:
        idx = []
        for p, t in zip(q['pts'], q['uv']):
            if wheel:       # one scale both ways: the program lowers it (ROUND)
                k = WHEEL / src['place'][2]
                g = (-p[1] * H, p[2] * k, p[0] * k)
            else:
                g = to_game(p)
            g = tuple(int(round(c)) for c in g)
            u = (0, 0) if q['tex'] == 'flat' else tuple(int(round(c)) for c in t)
            k = g + u
            if k not in keys:
                keys[k] = len(verts)
                verts.append(g)
                uvs.append(u)
            idx.append(keys[k])
        idx = [i for n, i in enumerate(idx) if verts[i] != verts[idx[n - 1]]]
        if len(idx) < 3:
            continue
        # mirrored axes: turned round, from the same first corner (a bent polygon keeps its fold)
        polys.append((INDEX[q['tex']], idx[:1] + idx[:0:-1], q.get('colour', 0)))
    if night_beams:
        beams(verts, uvs, polys)
    pt = srgfx.Part()
    pt.verts, pt.uvs = verts, [(u, v, 0) for u, v in uvs]
    r = math.ceil(max(math.sqrt(x * x + y * y + z * z) for x, y, z in verts))
    pt.radius = r
    lo, hi = np.min(verts, 0), np.max(verts, 0)
    pt.centre = tuple(int(c) for c in (lo + hi) // 2)
    flags = 0
    for mat, idx, colour in polys:
        n, _ = outward(verts, idx)
        t = 0x120 if mat == BEAM else MATERIALS[mat][1]
        pt.polys.append(srgfx.Polygon(0x20 * mat, idx, tuple(int(round(-16384 * c)) for c in n), colour, 2 * r))
        flags |= {0x80: 1, 0x40: 0x800, 0x10: 0x200, 0x100: 0x8000, 0xA0: 0x2000, 0x120: 0x10}[t]
    pt.flags = flags
    if flags & 0x2000:
        ns = window_normals(verts, [p for p in polys if p[0] != BEAM])
        pt.normals = (len(verts), b''.join(struct.pack('<3f', *n) for n in ns))
    mids = [np.mean([verts[i] for i in idx], 0) for _, idx, _ in polys]
    last = [2 if m == BEAM else int(MATERIALS[m][1] == 0x100) for m, *_ in polys]
    pt.orders = [sorted(range(len(polys)), key=lambda i: (last[i], mids[i] @ sector(k))) for k in range(16)]
    pt.name = name.encode()
    pt.name_raw = (pt.name + bytes(8))[:8] + (ROUND if wheel else b'').ljust(8, b'\0')
    x, y, z = src['place']
    if wheel:
        face = abs(y) + wid
        s = -1 if y > 0 else 1
        place = (int(round(s * (face * S - wid * H))), int(round(WHEEL / 1.2)), int(round(x * S)))
    else:
        place = (0, 0, 0)
    return pt, struct.pack('<10i', 1, 0, 0, 0, *place, 0, 0, r)


def beams(verts, uvs, polys):
    """The two headlight beams of the night cars: for each lamp a long low wedge of light over
    the road, its top and the sides."""
    for s in (-1, 1):
        x, y, z = s * .576 * S, .575 * H, -1.86 * S
        near = [(x + s * 40, y, z), (x - s * 40, y, z)]
        far = [(x + s * 760, 12, -3900), (x - s * 620, 12, -4300)]
        low = [(x + s * 190, -8, z - 560), (x - s * 170, -8, z - 560)]
        side = [(x + s * 1380, -20, -3350), (x - s * 1180, -20, -3450)]
        P = [near[0], near[1], far[1], far[0], low[0], low[1], side[0], side[1]]
        T = [(96, 4), (160, 4), (160, 252), (96, 252), (4, 4), (252, 4), (4, 252), (252, 252)]
        base = len(verts)
        for p, t in zip(P, T):
            verts.append(tuple(int(round(c)) for c in p))
            uvs.append(t)
        for a, b, c in ((0, 1, 2), (0, 2, 3), (0, 3, 6), (0, 6, 4), (1, 5, 7), (1, 7, 2)):
            idx = [base + a, base + b, base + c]
            n, _ = outward(verts, idx)
            up = np.array([0, 1, 0]) if (a, b) in ((0, 1), (0, 2)) else np.array([(s if 6 in (b, c) else -s) * .9, 1, .3])
            if n @ up < 0:
                idx = idx[::-1]
            polys.append((BEAM, idx, 0))


def model(data, night):
    md = srgfx.Model()
    plc = {}
    for L, parts in enumerate(data['levels']):
        for s, src in enumerate(parts):
            pt, place = make_part(src, night and src['name'] == 'MV_mauto')
            if s not in plc or (L == 2):
                plc.setdefault(s, len(md.placements))
                if plc[s] == len(md.placements):
                    md.placements.append(place)
            pt.placement = plc[s]
            md.levels[L][s] = len(md.parts)
            md.parts.append(pt)
    md.nparts = len(data['levels'][0])
    md.radius = max(p.radius for p in md.parts[:md.nparts])
    return md


def report(md):
    for L in range(3):
        ps = [md.parts[i] for i in md.levels[L] if i is not None]
        v = np.concatenate([np.array(p.verts) for p in ps if len(p.name) != 3 or p.name == b'fai'])
        print('level %d: %3d polygons %3d triangles %3d corners, box' % (L, sum(len(p.polys) for p in ps), sum(len(q.verts) - 2 for p in ps for q in p.polys), sum(len(p.verts) for p in ps)), v.min(0), v.max(0))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    name = sys.argv[sys.argv.index('--name') + 1] if '--name' in sys.argv else 'AUTO6'
    data = json.load(open(args[0]))
    for night in (False, True):
        out = os.path.join(args[1], 'night' if night else 'day')
        os.makedirs(out, exist_ok=True)
        md = model(data, night)
        mats, pals = textures(night)
        for ext, b in (('3DX', srgfx.write_model(md)), ('MLB', srgfx.write_mlb(mats)), ('HIC', srgfx.write_hic(pals))):
            open(os.path.join(out, name + '.' + ext), 'wb').write(b)
        print('night' if night else 'day', {e: os.path.getsize(os.path.join(out, name + '.' + e)) for e in ('3DX', 'MLB', 'HIC')}, len(mats), 'materials', len(pals), 'palettes')
        report(md)


if __name__ == '__main__':
    main()
