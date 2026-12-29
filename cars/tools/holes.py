"""Find the places where one can look through a car (docs/re/cars.md, "Holes").

    python cars/tools/holes.py <folder> <car> [--level 0] [--state 0] [--bounce 0] [--steer 0]
                               [--pitch 0] [--roll 0] [--dist 1250] [--list]

Draws the car's own files from a ring of directions as the native renderer does (faces by
their winding on the screen, folded quads, transparent texels cut out, the windows' glass
over their mirrors) and, at the same time, from both sides. A pixel is

* `through`: the ground shows where the car has a surface seen from its back only;
* `inside`:  a front face shows, but a back face lies more than EPS units before it: one
  looks into the car through a face that is not there;
* `glass`:   only see-through texels, nothing solid behind them;
* `gap`:     ground inside the outline with no surface at all (cut-out texels, gaps between parts).

Counts are in pixels per 1000 pixels of the car's outline, over all directions.
"""
import argparse
import math
import os
import struct
import sys
from collections import Counter
from multiprocessing import Pool

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from render import Camera, load_car, part_matrix, rot  # noqa: E402

EPS = 14.0              # units a back face must lie in front of what shows
FOLD = math.cos(math.radians(5))
AZ = range(0, 360, 10)
EL = (-3, 4, 12, 25, 45, 70)
SIZE = (480, 320)
WHEELS = ('fli', 'flx', 'fri', 'frx', 'rli', 'blx', 'rri', 'brx')


def triangles(car, level, steer=0, bounce=0, lean=(0, 0)):
    """[(world corners, uv, material, part name, polygon number, reversed copy)]"""
    md, out = car.model, []
    for s in range(13):
        i = md.levels[level][s]
        if i is None:
            continue
        part = md.parts[i]
        base = md.levels[0][s]
        pl = struct.unpack_from('<7i', md.placements[md.parts[base if base is not None else i].placement], 0)
        ang, off = pl[1:4], np.array(pl[4:7], float)
        name = part.name.decode('latin-1')
        if name in WHEELS:
            ang = (0, steer if name[0] == 'f' else 0, 0)
            v = np.array(part.verts, float) @ part_matrix(part, ang).T + off
        else:
            v = np.array(part.verts, float) @ rot(*ang).T + off
            if level < 2:
                v = v @ rot(lean[0], 0, lean[1]).T + (0, bounce, 0)
        uv = np.array([t[:2] for t in part.uvs], float)
        for k, pg in enumerate(part.polys):
            n0 = None
            for t in range(1, len(pg.verts) - 1):
                tri = [pg.verts[0], pg.verts[t], pg.verts[t + 1]]
                n = np.cross(v[tri[1]] - v[tri[0]], v[tri[2]] - v[tri[0]])
                n /= np.linalg.norm(n) or 1
                out.append((v[tri], uv[tri], pg.material // 32, name, k, False))
                if n0 is None:
                    n0 = n
                elif n @ n0 < FOLD:
                    tri = [tri[0], tri[2], tri[1]]
                    out.append((v[tri], uv[tri], pg.material // 32, name, k, True))
    return out


def raster(v, w, h, f):
    z = -v[:, 2]
    if (z < 20).any():
        return None
    sx, sy = w / 2 - v[:, 0] * f / z, h / 2 - v[:, 1] * f / z
    x0, x1 = max(int(sx.min()), 0), min(int(sx.max()) + 2, w)
    y0, y1 = max(int(sy.min()), 0), min(int(sy.max()) + 2, h)
    det = (sx[1] - sx[0]) * (sy[2] - sy[0]) - (sx[2] - sx[0]) * (sy[1] - sy[0])
    if x0 >= x1 or y0 >= y1 or abs(det) < 1e-9:
        return None
    xs, ys = np.arange(x0, x1) + .5, (np.arange(y0, y1) + .5)[:, None]
    b1 = ((xs - sx[0]) * (sy[2] - sy[0]) - (sx[2] - sx[0]) * (ys - sy[0])) / det
    b2 = ((sx[1] - sx[0]) * (ys - sy[0]) - (xs - sx[0]) * (sy[1] - sy[0])) / det
    ins = (b1 >= 0) & (b2 >= 0) & (b1 + b2 <= 1)
    if not ins.any():
        return None
    iy, ix = np.nonzero(ins)
    b1, b2 = b1[ins], b2[ins]
    b = np.stack([1 - b1 - b2, b1, b2], 1) / z
    d = 1 / b.sum(1)
    return iy + y0, ix + x0, d, b * d[:, None], det > 0


def alpha(car, mat, state, uv):
    t = car.tex(mat, state)
    x, y = uv[:, 0] / 256 * t.w - .5, uv[:, 1] / 256 * t.h - .5
    ix, iy = np.floor(x).astype(int), np.floor(y).astype(int)
    fx, fy = x - ix, y - iy
    at = lambda i, j: t.a[np.clip(j, 0, t.h - 1), np.clip(i, 0, t.w - 1), 3]
    return at(ix, iy) * (1 - fx) * (1 - fy) + at(ix + 1, iy) * fx * (1 - fy) + at(ix, iy + 1) * (1 - fx) * fy + at(ix + 1, iy + 1) * fx * fy


def flood(free):
    """The part of `free` connected with the picture's border."""
    out = np.zeros_like(free)
    out[0], out[-1], out[:, 0], out[:, -1] = free[0], free[-1], free[:, 0], free[:, -1]
    while True:
        g = out.copy()
        for a in (0, 1):            # whole runs at a time, both ways
            for r in (1, -1):
                s = (slice(None, None, r),) if a == 0 else (slice(None), slice(None, None, r))
                q, fr = g[s], free[s]
                idx = np.arange(q.shape[a]).reshape((-1, 1) if a == 0 else (1, -1))
                last = np.maximum.accumulate(np.where(q, idx, -1), a)
                wall = np.maximum.accumulate(np.where(~fr, idx, -1), a)
                q |= (last > wall) & fr
        if (g == out).all():
            return out
        out = g


def look(car, tris, cam, state=0, size=SIZE):
    """{layer: picture} for one camera."""
    w, h = size
    inf = np.inf
    zf, zb = np.full((h, w), inf), np.full((h, w), inf)         # nearest front / back surface
    idf, idb = np.full((h, w), -1), np.full((h, w), -1)
    solid, cls = np.zeros((h, w), bool), np.zeros((h, w), np.uint8)
    over = []
    for n, (p, uv, mat, name, k, rev) in enumerate(tris):
        r = raster((p - cam.eye) @ cam.m.T, w, h, cam.f)
        if r is None:
            continue
        iy, ix, d, b, cw = r            # front faces are clockwise on the screen
        typ = car.mats[mat].type
        if typ == 0x120:
            continue
        if typ == 0x100:
            if cw:
                over.append((n, iy, ix, d, alpha(car, mat, state, b @ uv)))
            continue
        solid[iy, ix] = True
        if typ == 0x40:
            ok = alpha(car, mat, state, b @ uv) >= .5
            iy, ix, d = iy[ok], ix[ok], d[ok]
        z, i = (zf, idf) if cw else (zb, idb)
        if rev and not cw:
            continue
        ok = d < z[iy, ix]
        iy, ix, d = iy[ok], ix[ok], d[ok]
        z[iy, ix], i[iy, ix] = d, n
        if cw:
            cls[iy, ix] = 2 if typ == 0xA0 else 1
    thin = np.zeros((h, w), bool)
    for n, iy, ix, d, a in over:
        ok = d - np.where(cls[iy, ix] == 2, 128.0, 1.0) <= zf[iy, ix]
        iy, ix, d, a = iy[ok], ix[ok], d[ok], a[ok]
        thin[iy, ix] |= (a > .1) & (a < .9) & ~np.isfinite(zf[iy, ix])
        s = a >= .9
        iy, ix, d = iy[s], ix[s], d[s]
        thin[iy, ix] = False
        idf[iy, ix] = np.where(d < zf[iy, ix], n, idf[iy, ix])
        zf[iy, ix] = np.minimum(d, zf[iy, ix])
    shown, back = np.isfinite(zf), np.isfinite(zb)
    outside = flood(~(shown | back | thin))
    return {'shown': shown, 'through': back & ~shown & ~thin, 'inside': back & shown & (zb < zf - EPS), 'glass': thin,
            'gap': ~shown & ~back & ~thin & ~outside, 'idf': idf, 'idb': idb, 'outline': ~outside, 'solid': solid}


def camera(az, el, dist, size=SIZE, at=(0, 150, 0)):
    a, e = math.radians(az), math.radians(el)
    eye = (at[0] + dist * math.sin(a) * math.cos(e), max(at[1] + dist * math.sin(e), 12), at[2] + dist * math.cos(a) * math.cos(e))
    return Camera(eye, at, 2 * math.degrees(math.atan(560 / dist)), size)


KINDS = ('through', 'glass', 'gap', 'inside')
_job = {}


def _init(folder, name, o):
    car = load_car(folder, name)
    _job.update(car=car, o=o, tris=triangles(car, o.level, o.steer, o.bounce, (o.pitch, o.roll)))


def _one(v):
    o = _job['o']
    L = look(_job['car'], _job['tris'], camera(*v, o.dist), o.state)
    who = {}
    for k in KINDS:
        ids = L['idb'][L[k]] if k in ('through', 'inside') else np.full(L[k].sum(), -1)
        c = Counter()
        for i, n in zip(*np.unique(ids, return_counts=True)):
            c[(_job['tris'][i][3], _job['tris'][i][2], _job['tris'][i][4]) if i >= 0 else ('-', -1, -1)] = int(n)
        who[k] = c
    return v, int(L['outline'].sum()), {k: int(L[k].sum()) for k in KINDS}, who


def measure(folder, name, o):
    views = [(a, e) for e in EL for a in AZ]
    with Pool(min(12, os.cpu_count() or 4), _init, (folder, name, o)) as p:
        return p.map(_one, views, 4)


def options(**k):
    d = dict(level=0, state=0, steer=0, bounce=0, pitch=0, roll=0, dist=1250.0)
    d.update(k)
    return argparse.Namespace(**d)


def total(res, kinds=KINDS):
    n = sum(r[1] for r in res)
    return {k: 1000 * sum(r[2][k] for r in res) / n for k in kinds}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('folder')
    ap.add_argument('car', nargs='+')
    for k, v in vars(options()).items():
        ap.add_argument('--' + k, type=type(v), default=v)
    ap.add_argument('--list', action='store_true', help='which polygons one looks through, and from where')
    o = ap.parse_args()
    for c in o.car:
        name = 'AUTO' + c if len(c) == 1 else c
        res = measure(o.folder, name, o)
        t = total(res)
        worst = {k: max(res, key=lambda r: r[2][k] / max(r[1], 1)) for k in KINDS}
        print('%s level %d: ' % (name, o.level) + ', '.join('%s %.1f (worst %.0f at %d/%d)' % (k, t[k], 1000 * worst[k][2][k] / worst[k][1], *worst[k][0]) for k in KINDS))
        if o.list:
            for k in ('through', 'inside'):
                c, best = Counter(), {}
                for r in res:
                    for q, n in r[3][k].items():
                        c[q] += n
                        if n > best.get(q, (0,))[0]:
                            best[q] = (n, r[0])
                for q, n in c.most_common(24):
                    print('   %-8s %-9s material %2d polygon %3d: %6d pixels, most from %s' % (k, *q, n, best[q]))


if __name__ == '__main__':
    main()
