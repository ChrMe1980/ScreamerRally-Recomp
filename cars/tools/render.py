"""Draw car models the way the game does, without the game (docs/re/cars.md).

A small software renderer for the game's own files (3DX + MLB + HIC): opaque, colour-keyed,
flat and mirror polygons with a depth buffer, then the alpha polygons over them under the
native renderer's rules for moving objects (docs/re/native/dynamics.md, "Depth rules"),
bilinear filtering, the game's back-face test, and the windows' texture coordinates from
the vertex normals as `bb380` computes them.

    from render import Scene, Camera, load_car, load_env
"""
import math
import os
import struct
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import srgfx  # noqa: E402
from texsheet import picture, rgb565  # noqa: E402


class Tex:
    """float RGBA texels plus the kept size (the game resamples to a power of two)."""

    def __init__(self, im):
        self.a = np.asarray(im.convert('RGBA'), dtype=np.float32) / 255.0
        self.h, self.w = self.a.shape[:2]


def p2(n):
    for lim, v in ((0xE0, 256), (0x70, 128), (0x38, 64), (0x1A, 32), (0x0C, 16), (6, 8)):
        if n >= lim:
            return v
    return 4


class Car:
    def __init__(self, model, mats, pals):
        self.model, self.mats, self.pals = model, mats, pals
        self.cache = {}

    def tex(self, mat, state):
        m = self.mats[mat]
        f = len(m.frames) * state >> 7
        key = (mat, m.frame_keys[f])
        if key not in self.cache:
            im = picture(m, f, self.pals).resize((p2(m.width), p2(m.height)), Image.NEAREST)
            self.cache[key] = Tex(im)
        return self.cache[key]


def load_car(folder, name):
    rd = lambda e: open(os.path.join(folder, name + '.' + e), 'rb').read()
    return Car(srgfx.parse_model(rd('3DX'), 0), srgfx.parse_mlb(rd('MLB')), srgfx.parse_hic(rd('HIC'))[0])


def load_env(path, frame=0):
    """The reflection map `path`.MLB / .HIC."""
    m = srgfx.parse_mlb(open(path + '.MLB', 'rb').read())[0]
    pals = srgfx.parse_hic(open(path + '.HIC', 'rb').read())[0]
    return Tex(picture(m, min(frame, len(m.frames) - 1), pals))


def rot(a0, a1, a2):
    """The game's rotation R(a0, a1, a2) (docs/re/native/world.md), rows x', y', z'."""
    t = 2 * math.pi / 2048
    A, B, C, D, E, F = math.sin(a0 * t), math.cos(a0 * t), math.sin(a1 * t), math.cos(a1 * t), math.sin(a2 * t), math.cos(a2 * t)
    r = [F * D - A * C * E, B * E, A * D * E + C * F, -(A * C * F + D * E), B * F, A * D * F - C * E, -B * C, -A, B * D]
    return np.array([[r[0], r[3], r[6]], [r[1], r[4], r[7]], [r[2], r[5], r[8]]])


def part_matrix(part, ang):
    """A part's rotation. A part marked `round` after its name (the wheels of the Stratos
    and the Impreza) is drawn 1.2 times lower after it, as the program does (docs/re/cars.md, "Round wheels")."""
    r = rot(*ang)
    return np.diag((1, 1 / 1.2, 1)) @ r if (part.name_raw or b'')[8:13] == b'round' else r


class Camera:
    """Looks from `eye` at `at`; x left, y up, z backwards, as the game's world and view."""

    def __init__(self, eye, at, fov=45.0, size=(1280, 720)):
        self.eye = np.array(eye, float)
        f = np.array(at, float) - self.eye
        f /= np.linalg.norm(f)
        r = np.cross((0, 1, 0), f)
        r /= np.linalg.norm(r)
        u = np.cross(f, r)
        self.m = np.array([-r, u, -f])
        self.size = size
        self.f = size[0] / 2 / math.tan(math.radians(fov) / 2)


class Scene:
    def __init__(self, cam, background=((0.55, 0.66, 0.78), (0.80, 0.84, 0.86)), ss=2):
        self.cam, self.ss = cam, ss
        w, h = cam.size[0] * ss, cam.size[1] * ss
        self.w, self.h = w, h
        t = np.linspace(0, 1, h)[:, None, None]
        self.img = np.broadcast_to(np.array(background[0]) * (1 - t) + np.array(background[1]) * t, (h, w, 3)).astype(np.float32).copy()
        self.depth = np.full((h, w), np.inf, np.float32)       # 1 / w is compared as distance along the view
        self.cls = np.zeros((h, w), np.uint8)                  # 0 ground, 1 car, 2 mirror
        self.tris = 0

    def view(self, p):
        return (p - self.cam.eye) @ self.cam.m.T

    def _raster(self, v, attrs):
        """Perspective-correct pixels of one view-space triangle."""
        z = -v[:, 2]
        if (z < 20).any():
            return None
        f = self.cam.f * self.ss
        sx = self.w / 2 - v[:, 0] * f / z
        sy = self.h / 2 - v[:, 1] * f / z
        x0, x1 = max(int(sx.min()), 0), min(int(sx.max()) + 2, self.w)
        y0, y1 = max(int(sy.min()), 0), min(int(sy.max()) + 2, self.h)
        if x0 >= x1 or y0 >= y1:
            return None
        det = (sx[1] - sx[0]) * (sy[2] - sy[0]) - (sx[2] - sx[0]) * (sy[1] - sy[0])
        if abs(det) < 1e-9:
            return None
        xs, ys = np.meshgrid(np.arange(x0, x1) + 0.5, np.arange(y0, y1) + 0.5)
        b1 = ((xs - sx[0]) * (sy[2] - sy[0]) - (sx[2] - sx[0]) * (ys - sy[0])) / det
        b2 = ((sx[1] - sx[0]) * (ys - sy[0]) - (xs - sx[0]) * (sy[1] - sy[0])) / det
        b0 = 1 - b1 - b2
        e = -1e-6
        ins = (b0 >= e) & (b1 >= e) & (b2 >= e)
        if not ins.any():
            return None
        iy, ix = np.nonzero(ins)
        b = np.stack([b0[ins], b1[ins], b2[ins]], 1) / z
        d = 1 / b.sum(1)
        a = (b @ attrs) * d[:, None]
        return iy + y0, ix + x0, d, a

    @staticmethod
    def sample(tex, uv, wrap):
        """Bilinear; uv in 1/256 of the texture. Returns RGBA, alpha from the nearest texel
        for colour keys being decided per texel before filtering (the renderer's rule)."""
        x = uv[:, 0] / 256 * tex.w - 0.5
        y = uv[:, 1] / 256 * tex.h - 0.5
        ix, iy = np.floor(x).astype(int), np.floor(y).astype(int)
        fx, fy = (x - ix)[:, None], (y - iy)[:, None]

        def at(i, j):
            if wrap:
                return tex.a[j % tex.h, i % tex.w]
            return tex.a[np.clip(j, 0, tex.h - 1), np.clip(i, 0, tex.w - 1)]
        t = [(at(ix, iy), (1 - fx) * (1 - fy)), (at(ix + 1, iy), fx * (1 - fy)), (at(ix, iy + 1), (1 - fx) * fy), (at(ix + 1, iy + 1), fx * fy)]
        a = sum(c[:, 3:4] * w for c, w in t)
        rgb = sum(c[:, :3] * c[:, 3:4] * w for c, w in t) / np.maximum(a, 1e-6)
        return np.concatenate([rgb, a], 1)

    def car(self, car, pos=(0, 0, 0), angles=(0, 0, 0), state=0, env=None, level=0, steer=0, spin=0, scroll=(0, 0), only=None, bounce=0):
        """`state`: 0..127, the car's state bits (1 brake, 2 wheels turning fast, 4 front, 8
        rear, 16 / 32 the sides damaged); steer, spin in 1/2048 turn."""
        Ro, to = rot(*angles), np.array(pos, float)
        blended, beams = [], []
        md = car.model
        for s in range(13):
            i = md.levels[level][s]
            if i is None or (only is not None and s not in only):
                continue
            part = md.parts[i]
            base = md.levels[0][s]
            pl = struct.unpack_from('<7i', md.placements[md.parts[base if base is not None else i].placement], 0)
            ang, off = pl[1:4], np.array(pl[4:7], float)
            name = part.name.decode('latin-1')
            wheel = name in ('fli', 'flx', 'fri', 'frx', 'rli', 'blx', 'rri', 'brx')
            if wheel:
                ang = (spin, steer if name[0] == 'f' else 0, 0)
            elif level < 2:
                off = off + (0, bounce, 0)
            R = Ro @ part_matrix(part, ang)
            verts = np.array(part.verts, float)
            world = verts @ R.T + off @ Ro.T + to
            view = self.view(world)
            refl = None
            if part.flags & 0x2000 and part.normals:
                n = np.frombuffer(part.normals[1], '<f4').reshape(-1, 3).astype(float)
                n = n @ R.T @ self.cam.m.T
                e = view / np.linalg.norm(view, axis=1)[:, None]
                r = 2 * (e * n).sum(1)[:, None] * n - e
                refl = np.stack([np.rint(127 * r[:, 0]) + 127 - scroll[0], np.rint(127 * r[:, 2]) + 127 - scroll[1]], 1)
            uvs = np.array([t[:2] for t in part.uvs], float)
            nrm = np.array([p.normal for p in part.polys], float) @ np.linalg.inv(R) if part.polys else None
            for k, pg in enumerate(part.polys):
                vi = pg.verts
                if (world[vi[0]] - self.cam.eye) @ nrm[k] < 0:
                    continue
                m = car.mats[pg.material // 32]
                for t in range(1, len(vi) - 1):
                    tri = [vi[0], vi[t], vi[t + 1]]
                    self.tris += 1
                    if m.type == 0x100:
                        blended.append((view[tri], uvs[tri], pg, m, pg.material // 32))
                    elif m.type == 0x120:
                        beams.append((view[tri], uvs[tri], pg, m, pg.material // 32))
                    else:
                        self._opaque(car, view[tri], uvs[tri] if m.type != 0xA0 or refl is None else refl[tri], pg, m, state, env)
        for v, uv, pg, m, mi in beams:          # light on the road: added softly, hides nothing
            r = self._raster(v, uv)
            if r is None:
                continue
            iy, ix, d, a = r
            ok = (d - 60 <= self.depth[iy, ix]) & (self.cls[iy, ix] == 0)
            c = self.sample(car.tex(mi, state), a[ok], False)
            iy, ix = iy[ok], ix[ok]
            self.img[iy, ix] = self.img[iy, ix] * (1 - c[:, 3:4]) + c[:, :3] * c[:, 3:4]
        for v, uv, pg, m, mi in blended:
            r = self._raster(v, uv)
            if r is None:
                continue
            iy, ix, d, a = r
            pull = np.where(self.cls[iy, ix] == 2, 128.0, 1.0)
            ok = d - pull <= self.depth[iy, ix]
            c = self.sample(car.tex(mi, state), a, False)
            iy, ix, d, c = iy[ok], ix[ok], d[ok], c[ok]
            al = c[:, 3:4]
            self.img[iy, ix] = self.img[iy, ix] * (1 - al) + c[:, :3] * al
            solid = al[:, 0] >= 0.9
            self.depth[iy[solid], ix[solid]] = np.minimum(self.depth[iy[solid], ix[solid]], d[solid])
            self.cls[iy[solid], ix[solid]] = 1

    def _opaque(self, car, v, uv, pg, m, state, env):
        r = self._raster(v, uv)
        if r is None:
            return
        iy, ix, d, a = r
        ok = d < self.depth[iy, ix]
        if m.type == 0x80:
            c = np.tile(np.array(rgb565(pg.colour) + (255,), np.float32) / 255, (len(d), 1))
        elif m.type == 0xA0:
            c = self.sample(env or car.tex(pg.material // 32, state), a, True)
        else:
            c = self.sample(car.tex(pg.material // 32, state), a, False)
            if m.type == 0x40:
                ok &= c[:, 3] >= 0.5
        iy, ix = iy[ok], ix[ok]
        self.img[iy, ix] = c[ok, :3]
        self.depth[iy, ix] = d[ok]
        self.cls[iy, ix] = 2 if m.type == 0xA0 else 1

    def ground(self, colour=(0.42, 0.40, 0.36), y=0.0, size=20000, shadows=()):
        """A flat ground with soft shadows [(x, z, half width, half length)]."""
        w, h, f = self.w, self.h, self.cam.f * self.ss
        xs, ys = np.meshgrid((w / 2 - np.arange(w) - 0.5) / f, (h / 2 - np.arange(h) - 0.5) / f)
        dirs = np.stack([xs, ys, -np.ones_like(xs)], -1) @ self.cam.m
        t = np.where(dirs[..., 1] < -1e-4, (y - self.cam.eye[1]) / np.minimum(dirs[..., 1], -1e-4), np.inf)
        hit = t < size
        px = self.cam.eye[0] + dirs[..., 0] * t
        pz = self.cam.eye[2] + dirs[..., 2] * t
        with np.errstate(invalid='ignore'):
            g = 1 - 0.06 * (((np.floor(px / 300) + np.floor(pz / 300)) % 2) == 0)
            for sx, sz, hw, hl in shadows:
                q = np.maximum(np.abs(px - sx) / hw, np.abs(pz - sz) / hl)
                g = g * (1 - 0.6 * np.clip((1.12 - q) / 0.25, 0, 1))
        fade = np.clip(t / size, 0, 1)[..., None]
        c = np.array(colour) * g[..., None]
        img = np.where(hit[..., None], c * (1 - fade) + self.img * fade, self.img)
        self.img = np.nan_to_num(img).astype(np.float32)
        # the ground never hides a car standing on it
        self.depth[:] = np.where(hit, t + 40, np.inf)

    def picture(self):
        s = self.ss
        a = self.img.reshape(self.h // s, s, self.w // s, s, 3).mean((1, 3))
        return Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8))
