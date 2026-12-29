"""A track scene (SRTS, docs/06-track-editor.md) and a small software renderer for it: the
pictures of Rally Japan are made without the game, without a window and without a graphics card.

    s = Scene('tracks/rally_japan.srts')
    rgb, distance = photo(s, Camera(...), Backdrop(...))

Everything is in Maya's terms: metres, y up, north = -z. A heading is a compass bearing: 0 north,
90 east.
"""
import struct

import numpy as np

ROAD, SCENERY, SKY, AI_LINE = 1, 2, 3, 4    # the roles of nodes and curves
SUN = (200, 45)     # bearing and height of the sun on the track (the last line of its editor's sun.txt)


class Texture:
    """RGBA with its smaller versions, colour in linear light and weighted by the coverage."""

    def __init__(self, rgba):
        a = rgba.astype(np.float32) / 255
        self.key = (a[..., 3] < .5).any()
        rgb = a[..., :3] ** 2.2
        if self.key:
            a[..., 3] = a[..., 3] >= .5
        self.levels = [np.dstack([rgb * a[..., 3:], a[..., 3]])]
        while min(self.levels[-1].shape[:2]) > 1:
            t = self.levels[-1]
            h, w = t.shape[0] // 2, t.shape[1] // 2
            self.levels.append(t[:h * 2, :w * 2].reshape(h, 2, w, 2, 4).mean((1, 3)))

    def coverage(self, u, v, level):
        t = self.levels[max(0, min(int(level), len(self.levels) - 1))]
        h, w = t.shape[:2]
        return t[np.floor((1 - v) * h).astype(int) % h, np.floor(u * w).astype(int) % w, 3]

    def sample(self, u, v, level):
        """Bilinear in the nearest level, for flat arrays."""
        out = np.empty((len(u), 3), np.float32)
        level = np.clip(np.round(level), 0, len(self.levels) - 1).astype(int)
        for k in np.unique(level):
            m = level == k
            t = self.levels[k]
            h, w = t.shape[:2]
            x, y = u[m] * w - .5, (1 - v[m]) * h - .5
            x0, y0 = np.floor(x), np.floor(y)
            fx, fy = (x - x0)[:, None], (y - y0)[:, None]
            x0, y0 = x0.astype(int), y0.astype(int)
            at = lambda i, j: t[(y0 + j) % h, (x0 + i) % w]
            c = (at(0, 0) * (1 - fx) + at(1, 0) * fx) * (1 - fy) + (at(0, 1) * (1 - fx) + at(1, 1) * fx) * fy
            out[m] = c[:, :3] / np.maximum(c[:, 3:], .02)
        return out


class Scene:
    def __init__(self, path):
        d = open(path, 'rb').read()
        assert d[:4] == b'SRTS', f'{path} is no track scene'

        def text(at):
            n = struct.unpack_from('<I', d, at)[0]
            return d[at + 4:at + 4 + n].decode('utf-8', 'replace'), at + 4 + (n + 3) // 4 * 4

        pictures, small = {}, {}
        self.materials, self.meshes, self.nodes, self.curves = [], {}, [], []
        at = 12
        for _ in range(struct.unpack_from('<I', d, 8)[0]):
            tag, size = struct.unpack_from('<4sI', d, at)
            p, at = at + 8, at + 8 + (size + 3) // 4 * 4
            if tag == b'TEXR':
                key, w, h, _flags = struct.unpack_from('<QIII', d, p)
                _name, p = text(p + 20)
                pictures[key] = np.frombuffer(d, np.uint8, w * h * 4, p).reshape(h, w, 4)
            elif tag == b'TEXI':
                # a packed scene's: as the game has it, 256 colours, number 0 a hole in a cut-out
                key, keyed, _max, w, h = struct.unpack_from('<Q4I', d, p)
                v = np.frombuffer(d, '<u2', 256, p + 24).astype(int)
                table = np.stack([(v >> 11) * 255 // 31, (v >> 5 & 63) * 255 // 63, (v & 31) * 255 // 31, np.full(256, 255)], -1).astype(np.uint8)
                if keyed:
                    table[0] = 0
                if key not in small or keyed:
                    small[key] = table[np.frombuffer(d, np.uint8, w * h, p + 24 + 512).reshape(h, w)]
            elif tag == b'MATL':
                n, p = struct.unpack_from('<I', d, p)[0], p + 4
                for _ in range(n):
                    name, p = text(p)
                    key, colour = struct.unpack_from('<Q4s', d, p)
                    props, p = text(p + 12)
                    self.materials.append((name, key, tuple(colour[:3]), dict(l.split('=', 1) for l in props.splitlines() if '=' in l)))
            elif tag == b'MESH':
                number = struct.unpack_from('<I', d, p)[0]
                name, p = text(p + 4)
                points, uvs, faces, corners = struct.unpack_from('<4I', d, p)
                p += 16
                arrays = []
                for kind, n in (('<f4', points * 3), ('<f4', uvs * 2), ('<u4', faces), ('<u4', faces), ('<u4', corners), ('<u4', corners)):
                    arrays.append(np.frombuffer(d, kind, n, p))
                    p += 4 * n
                self.meshes[number] = (arrays[0].reshape(-1, 3), arrays[1].reshape(-1, 2), *arrays[2:])
            elif tag == b'NODE':
                name, p = text(p)
                role, mesh = struct.unpack_from('<Ii', d, p)
                self.nodes.append((name, role, mesh, np.frombuffer(d, '<f4', 16, p + 8).reshape(4, 4).astype(float)))
            elif tag == b'CURV':
                name, p = text(p)
                role, _flags, n = struct.unpack_from('<3I', d, p)
                self.curves.append((name, role, np.frombuffer(d, '<f4', 3 * n, p + 12).reshape(-1, 3).astype(float)))
        self.pictures = small | pictures
        self.textures = {key: Texture(px) for key, px in self.pictures.items()}
        self._triangles()

    def _triangles(self):
        """All faces but the sky's as triangles in the world."""
        pos, uv, mat, road, name = [], [], [], [], []
        for k, (nm, role, mesh, m) in enumerate(self.nodes):
            if mesh < 0 or role not in (ROAD, SCENERY):
                continue
            points, uvs, sizes, mats, ci, cu = self.meshes[mesh]
            world = points @ m[:3, :3] + m[3, :3]
            first = np.concatenate([[0], np.cumsum(sizes)[:-1]]).astype(int)
            fan = [(f + np.array([0, i, i + 1]), t) for f, n, t in zip(first, sizes, mats) for i in range(1, int(n) - 1)]
            if not fan:
                continue
            corner = np.array([f for f, _ in fan])
            t = cu[corner]
            has = t != 0xffffffff
            tuv = np.where(has[..., None], uvs[np.where(has, t, 0)] if len(uvs) else 0, 0)
            p = world[ci[corner]]
            if np.linalg.det(m[:3, :3]) < 0:
                p, tuv = p[:, ::-1], tuv[:, ::-1]
            pos.append(p)
            uv.append(tuv)
            mat += [t for _, t in fan]
            road += [role == ROAD] * len(fan)
            name += [k] * len(fan)
        self.pos, self.uv = np.concatenate(pos), np.concatenate(uv).astype(float)
        self.mat, self.road, self.node = np.array(mat, int), np.array(road), np.array(name)
        n = np.cross(self.pos[:, 1] - self.pos[:, 0], self.pos[:, 2] - self.pos[:, 0])
        self.area = np.linalg.norm(n, axis=1)
        self.normal = n / np.maximum(self.area, 1e-9)[:, None]
        cut = np.array([m[3].get('kind', 'opaque') == 'cutout' for m in self.materials])
        both = np.array([m[3].get('double') == '1' for m in self.materials])
        self.cut, self.both = cut[self.mat], both[self.mat] | cut[self.mat]
        # texels a metre, for the choice of a smaller texture
        size = np.array([self.textures[m[1]].levels[0].shape[1::-1] if m[1] in self.textures else (1, 1) for m in self.materials])
        t = self.uv * size[self.mat][:, None]
        a, b = t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]
        self.density = np.sqrt(np.abs(a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0]) / np.maximum(self.area, 1e-9))

    def named(self, *parts):
        """Which triangles belong to nodes with one of these in their names."""
        yes = np.array([any(p in n[0] for p in parts) for n in self.nodes])
        return yes[self.node]

    def line(self):
        """The racing line: its points, about a metre apart, and the metres from the start line."""
        p = next(c[2] for c in self.curves if c[1] == AI_LINE)
        step = np.linalg.norm(np.diff(p, axis=0), axis=1)
        return p, np.concatenate([[0], np.cumsum(step)])

    def along(self, metres):
        """The road at so many metres of the racing line: its middle there, and the bearing."""
        p, s = self.line()
        at = lambda x: np.array([np.interp(x % s[-1], s, p[:, k]) for k in range(3)])
        a, b = at(metres - 2), at(metres + 2)
        return at(metres), np.degrees(np.arctan2(b[0] - a[0], a[2] - b[2]))


class Camera:
    """`size` pixels that are `tall` times as high as wide on the screen; `fov` is across."""

    def __init__(self, eye, heading, pitch, fov, size, tall=1.0):
        h, p = np.radians(heading), np.radians(pitch)
        f = np.array([np.sin(h) * np.cos(p), np.sin(p), -np.cos(h) * np.cos(p)])
        r = np.array([np.cos(h), 0, np.sin(h)])
        self.eye, self.axes = np.asarray(eye, float), np.stack([r, np.cross(r, f), f])
        self.size = size
        k = size[0] / 2 / np.tan(np.radians(fov) / 2)
        self.k = np.array([k, k / tall])

    def view(self, p):
        return (p - self.eye) @ self.axes.T


def clip(v, uv, near):
    """Triangles in view space, cut at the near plane: (vertices, uv, the triangle each came from)."""
    inside = v[..., 2] > near
    n = inside.sum(1)
    out = [(v[n == 3], uv[n == 3], np.nonzero(n == 3)[0])]
    for i in np.nonzero((n > 0) & (n < 3))[0]:
        poly = []
        for k in range(3):
            a, b = (v[i, k], uv[i, k]), (v[i, (k + 1) % 3], uv[i, (k + 1) % 3])
            if a[0][2] > near:
                poly.append(a)
            if (a[0][2] > near) != (b[0][2] > near):
                t = (near - a[0][2]) / (b[0][2] - a[0][2])
                poly.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
        for k in range(1, len(poly) - 1):
            tri = [poly[0], poly[k], poly[k + 1]]
            out.append((np.array([[t[0] for t in tri]]), np.array([[t[1] for t in tri]]), np.array([i])))
    return tuple(np.concatenate(c) for c in zip(*out))


def planes(xy, values):
    """Per triangle, x y 1 -> the value, for values linear on the screen. Also which are not edge-on."""
    x, y = xy[..., 0], xy[..., 1]
    d = (y[:, 1] - y[:, 2]) * (x[:, 0] - x[:, 2]) + (x[:, 2] - x[:, 1]) * (y[:, 0] - y[:, 2])
    ok = np.abs(d) > 1e-9
    d = np.where(ok, d, 1)
    a = np.stack([y[:, 1] - y[:, 2], x[:, 2] - x[:, 1]], -1) / d[:, None]
    b = np.stack([y[:, 2] - y[:, 0], x[:, 0] - x[:, 2]], -1) / d[:, None]
    a = np.concatenate([a, -(a * xy[:, 2]).sum(-1, keepdims=True)], -1)
    b = np.concatenate([b, -(b * xy[:, 2]).sum(-1, keepdims=True)], -1)
    c = -a - b
    c[:, 2] += 1
    bary = np.stack([a, b, c], 1)       # triangle, corner, (x, y, 1)
    return bary, [np.einsum('nk,nkj->nj', v, bary) for v in values], ok


def fill(size, xy, q, depth, uv, tex, level):
    """Depth buffer. `q`: 1 / distance (1 for a view without perspective), `depth`: greater is
    nearer, both by corner. `tex[i]`: the texture whose holes are left out, or None.
    Returns the triangle at each pixel (-1: none), its depth there, the triangles' planes."""
    w, h = size
    bary, (pq, pd, pu, pv), ok = planes(xy, [q, depth, uv[..., 0] * q, uv[..., 1] * q])
    front, best = np.full((h, w), -1, np.int32), np.full((h, w), -np.inf, np.float64)
    lo, hi = np.floor(xy.min(1)).astype(int), np.ceil(xy.max(1)).astype(int)
    lo, hi = np.maximum(lo, 0), np.minimum(hi, (w, h))
    order = np.argsort(-depth.max(1))
    order = order[ok[order] & (hi[order] > lo[order]).all(1)]
    X, Y = np.arange(w) + .5, np.arange(h)[:, None] + .5
    top = depth.max(1)
    for i in order:
        (x0, y0), (x1, y1) = lo[i], hi[i]
        box = best[y0:y1, x0:x1]
        if box.min() >= top[i]:
            continue
        x, y = X[x0:x1], Y[y0:y1]
        at = lambda p: p[0] * x + (p[1] * y + p[2])
        e = bary[i]
        d = at(pd[i])
        m = (at(e[0]) >= 0) & (at(e[1]) >= 0) & (at(e[2]) >= 0) & (d > box)
        if not m.any():
            continue
        if tex[i] is not None:
            iq = 1 / at(pq[i])
            m &= tex[i].coverage(at(pu[i]) * iq, at(pv[i]) * iq, level[i]) >= .5
        box[m] = d[m]
        front[y0:y1, x0:x1][m] = i
    return front, best, (pq, pu, pv)


def shadows(s, sun, middle, reach, cell):
    """The sun's own view of the ground round `middle`: a function from points in the world to how
    much of the sun they see."""
    b, e = np.radians(sun)
    to_sun = np.array([np.sin(b) * np.cos(e), np.sin(e), -np.cos(b) * np.cos(e)])
    r = np.array([np.cos(b), 0, np.sin(b)])
    axes = np.stack([r, np.cross(r, to_sun), to_sun])
    n = int(2 * reach / cell)
    p = (s.pos - middle) @ axes.T
    near = (np.abs(p[..., :2]) < reach).any(1).all(-1) & ~s.named('/sky')
    xy = p[near][..., :2] / cell + n / 2
    tex = [s.textures.get(s.materials[m][1]) if c else None for m, c in zip(s.mat[near], s.cut[near])]
    level = np.log2(np.maximum(s.density[near] * cell, 1e-6))
    one = np.ones(xy.shape[:2])
    _, best, _ = fill((n, n), xy, one, p[near][..., 2], s.uv[near], tex, level)

    def lit(points, bias):
        q = (points - middle) @ axes.T
        x, y = q[:, 0] / cell + n / 2, q[:, 1] / cell + n / 2
        out = np.zeros(len(q), np.float32)
        spots = [(i, j) for i in (-1.2, 0, 1.2) for j in (-1.2, 0, 1.2)]
        for i, j in spots:
            c, r = np.floor(x + i).astype(int), np.floor(y + j).astype(int)
            inside = (c >= 0) & (c < n) & (r >= 0) & (r < n)
            out += ~inside | (best[np.clip(r, 0, n - 1), np.clip(c, 0, n - 1)] < q[:, 2] + bias)
        return out / len(spots)

    return lit, to_sun


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


class Backdrop:
    """A picture behind the track. `bearing`: what its middle looks to, `across`: how many degrees it is
    wide, `horizon`: the row (0..1) at eye level, `stretch`: how much taller it is shown than it is."""

    def __init__(self, rgb, bearing, across, horizon, stretch=1.0, turn=False):
        self.px = (np.asarray(rgb)[..., :3].astype(np.float32) / 255) ** 2.2
        self.bearing, self.across, self.horizon, self.stretch, self.turn = bearing, across, horizon, stretch, turn

    def at(self, d):
        h, w = self.px.shape[:2]
        b = (np.degrees(np.arctan2(d[..., 0], -d[..., 2])) - self.bearing + 180) % 360 - 180
        e = np.degrees(np.arctan2(d[..., 1], np.hypot(d[..., 0], d[..., 2])))
        x = (b / self.across + .5) * w - .5
        y = self.horizon * h - e * w / self.across / self.stretch - .5
        x = x % w if self.turn else np.clip(x, 0, w - 1.001)
        y = np.clip(y, 0, h - 1.001)
        x0, y0 = np.floor(x).astype(int), np.floor(y).astype(int)
        fx, fy = (x - x0)[..., None], (y - y0)[..., None]
        px = lambda i, j: self.px[np.minimum(y0 + j, h - 1), (x0 + i) % w]
        return (px(0, 0) * (1 - fx) + px(1, 0) * fx) * (1 - fy) + (px(0, 1) * (1 - fx) + px(1, 1) * fx) * fy


def photo(s, cam, backdrop, hide=(), fine=3, reach=130.0, cell=.06, haze=.0011, near=.25, shade=.50, sun=SUN):
    """The track from `cam` in the sun: rgb 0..1 and the distances. `hide`: parts of names left out."""
    w, h = cam.size[0] * fine, cam.size[1] * fine
    k = cam.k * fine
    v = cam.view(s.pos)
    facing = np.einsum('ij,ij->i', s.normal, cam.eye - s.pos[:, 0]) > 0
    slope = np.array([w, h]) / 2 / k
    out = np.zeros(len(v), bool)
    for a in (0, 1):
        out |= (v[..., a] > v[..., 2] * slope[a] + .01).all(1) | (-v[..., a] > v[..., 2] * slope[a] + .01).all(1)
    use = np.nonzero((v[..., 2] > near).any(1) & ~out & (facing | s.both) & ~(s.named(*hide) if hide else False))[0]
    v, uv, src = clip(v[use], s.uv[use], near)
    src = use[src]
    q = 1 / v[..., 2]
    xy = np.stack([w / 2 + k[0] * v[..., 0] * q, h / 2 - k[1] * v[..., 1] * q], -1)
    tex = [s.textures.get(s.materials[m][1]) if c else None for m, c in zip(s.mat[src], s.cut[src])]
    level = np.log2(np.maximum(s.density[src] / q.mean(1) / k[0], 1e-6)) - .5
    front, _, (pq, pu, pv) = fill((w, h), xy, q, q, uv, tex, level)

    Y, X = np.mgrid[0:h, 0:w].astype(np.float32) + .5
    ray = np.stack([(X - w / 2) / k[0], (h / 2 - Y) / k[1], np.ones_like(X)], -1) @ cam.axes.astype(np.float32)
    img = backdrop.at(ray).astype(np.float32)
    ys, xs = np.nonzero(front >= 0)
    t = front[ys, xs]
    x, y = xs + .5, ys + .5
    at = lambda p: p[t, 0] * x + p[t, 1] * y + p[t, 2]
    z = 1 / at(pq)
    u, v_ = at(pu) * z, at(pv) * z
    tri = s.mat[src][t]
    base = np.empty((len(t), 3), np.float32)
    # (a road seen flat is sharper across than along: a level between the two)
    grazing = np.abs(np.einsum('ij,ij->i', s.normal[src][t], ray[ys, xs])) / np.linalg.norm(ray[ys, xs], axis=1)
    lod = np.log2(np.maximum(s.density[src][t] * z / k[0], 1e-6)) + .35 * -np.log2(np.clip(grazing, .06, 1)) - .3
    for m in np.unique(tri):
        here = tri == m
        _, key, colour, _ = s.materials[m]
        tx = s.textures.get(key)
        base[here] = tx.sample(u[here], v_[here], lod[here]) if tx else (np.array(colour) / 255) ** 2.2
    p = cam.eye + ray[ys, xs] * z[:, None]
    lit, to_sun = shadows(s, sun, cam.eye + cam.axes[2] * [reach * .8, 0, reach * .8], reach, cell)
    n = s.normal[src][t]
    side = np.sign(np.einsum('ij,ij->i', n, cam.eye - p))
    fall = np.clip((n @ to_sun) * np.where(s.both[src][t], side, 1), 0, 1)
    cut = s.cut[src][t]
    plant = cut & s.named('plant', 'tree', 'bush', 'people')[src][t]
    away = np.linalg.norm(p - cam.eye, axis=1)
    light = np.where(plant, lit(p, 3.0), lit(p, .10 + 2.4 * cell) * smooth(0, .35, fall))
    # shaded sides see the blue of the sky, sunlit ones the warm sun; plants are flat pictures
    # with their own light and shade in them
    dark = np.where(plant[:, None], np.array([.80, .84, .92]), np.array([.88, .98, 1.16]) * shade)
    bright = np.where(plant[:, None], 1.0, np.array([1.22, 1.15, 1.02]) * (.72 + .36 * fall[:, None]))
    c = base * (dark + (bright - dark) * light[:, None])
    f = (1 - np.exp(-haze * np.maximum(away - 25, 0)))[:, None]
    img[ys, xs] = c * (1 - f) + np.array([.46, .60, .80]) * f
    far = np.full((h, w), np.inf, np.float32)
    far[ys, xs] = away
    box = lambda a: a.reshape(cam.size[1], fine, cam.size[0], fine, -1).mean((1, 3))
    return np.clip(box(np.clip(img, 0, 1.6)), 0, 1) ** (1 / 2.2), far[fine // 2::fine, fine // 2::fine]


def from_above(s, x0, x1, z0, z1, metre, hide=()):
    """Straight down on x0..x1, z0..z1, `metre` metres a pixel, as the menus' relief lies: columns
    run from x1 to x0, rows from z1 to z0. Returns colour (0..255, black: nothing there), the height
    of the highest surface and of the ground (-inf: none), and where the road lies on top."""
    w, h = int((x1 - x0) / metre), int((z1 - z0) / metre)
    use = s.normal[:, 1] > 0
    use |= s.cut
    if hide:
        use &= ~s.named(*hide)
    xy = np.stack([(x1 - s.pos[..., 0]) / metre, (z1 - s.pos[..., 2]) / metre], -1)
    ground = s.road | s.named('/ground', '|ground')

    def one(m):
        tex = [s.textures.get(s.materials[k][1]) if c else None for k, c in zip(s.mat[m], s.cut[m])]
        level = np.log2(np.maximum(s.density[m] * metre, 1e-6))
        return fill((w, h), xy[m], np.ones((len(xy[m]), 3)), s.pos[m][..., 1], s.uv[m], tex, level)

    front, top, (_, pu, pv) = one(use)
    _, land, _ = one(use & ground)
    ys, xs = np.nonzero(front >= 0)
    t = front[ys, xs]
    at = lambda p: p[t, 0] * (xs + .5) + p[t, 1] * (ys + .5) + p[t, 2]
    u, v = at(pu), at(pv)
    img, mat = np.zeros((h, w, 3), np.float32), s.mat[use][t]
    lod = np.log2(np.maximum(s.density[use][t] * metre, 1e-6))
    for m in np.unique(mat):
        here = mat == m
        _, key, colour, _ = s.materials[m]
        tx = s.textures.get(key)
        img[ys[here], xs[here]] = tx.sample(u[here], v[here], lod[here]) ** (1 / 2.2) * 255 if tx else colour
    road = np.zeros((h, w), bool)
    road[ys, xs] = s.road[use][t]
    return img, top, land, road
