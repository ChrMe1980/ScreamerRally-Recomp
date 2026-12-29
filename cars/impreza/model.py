"""The low-polygon Impreza: every polygon of its three detail levels (docs/re/cars.md).

    python cars/impreza/model.py <out.json>

Corners in metres: x to the rear, y to the car's right, z up, measured on the high-polygon
model (`ortho.py --maps`). Texture coordinates from flat projections of the named picture
windows, parts named as the game names them. `pack.py` turns the result into the game's
files; `build_blend.py` into the editable `.blend`, and `export_blend.py` back into the same
json.
"""
import json
import sys
from math import cos, pi, sin

# The projection windows of the textures (metres): (axis, from, to) for u, then for v
# (v runs down the picture).
WIN = {
    'left': (('x', -2.23, 2.18), ('z', 0.93, 0.17)),
    'right': (('x', -2.23, 2.18), ('z', 0.93, 0.17)),
    'bonnet': (('y', -0.80, 0.80), ('x', -2.16, -0.78)),
    'roof': (('y', -0.58, 0.58), ('x', -0.24, 1.08)),
    'rear': (('y', -0.80, 0.80), ('z', 0.95, 0.23)),
    'front': (('y', 0.80, -0.80), ('z', 0.77, 0.24)),
    'under': (('y', -0.80, 0.80), ('x', 2.10, -2.20)),
    # two pictures in one: the left side's windows above, the right side's below
    'glass': (('x', -0.84, 1.64), ('z', 1.34, 0.89)),
    # two pictures in one: the boot lid on the left, the rear wing's pieces on the right
    'deck': (('y', -0.76, 0.76), ('x', 1.44, 2.10)),
    'wing': (('x', 1.64, 2.09), ('z', 1.225, 0.955)),
}
AX = {'x': 0, 'y': 1, 'z': 2}
BLACK = 0x18C3       # the wheel wells: darker than the 1997 cars' (2965h), beside the dark blue


def share(tex, p):
    """Where the point lies in the picture's window, 0..1 across and down."""
    return [min(1, max(0, (p[AX[ax]] - a) / (b - a))) for ax, a, b in WIN[tex]]


def uv(tex, p):
    return [1 + 253 * c for c in share(tex, p)]


def glass_uv(p):
    """The upper half of the picture for the left side, the lower for the right."""
    u, v = share('glass', p)
    return [1 + 253 * u, (1 if p[1] < 0 else 129) + 125 * v]


def deck_uv(p):
    u, v = share('deck', p)
    return [1 + 125 * u, 1 + 253 * v]


def leg_uv(p):
    u, v = share('wing', p)
    return [130 + 124 * u, (2 if p[1] < 0 else 106) + 96 * v]


# spots of the wing's pictures: the blade's top and its shaded underside and edges
def blade_uv(y, k):
    return [192 + 60 * y / .56, 212 + 16 * k]


SHADEUV = (192, 246)


class Part:
    def __init__(self, name, place=(0, 0, 0)):
        self.name, self.place, self.polys = name, place, []

    def add(self, tex, pts, out, uvs=None, colour=0, swap=None):
        """A polygon of 3 or 4 corners (two triangles when bent: the fold is put on the outer
        side), visible from the side `out` points to. `uvs`: a list, or a function of a corner."""
        pts = [tuple(map(float, p)) for p in pts]
        if uvs is None:
            uvs = {'glass': glass_uv, 'deck': deck_uv}.get(tex, (lambda p: uv(tex, p)) if tex in WIN else lambda p: (0, 0))
        if callable(uvs):
            uvs = [uvs(p) for p in pts]
        if dot(normal(pts), out) < 0:
            pts, uvs = pts[::-1], uvs[::-1]
        if len(pts) == 4:
            a, b = mid(pts[0], pts[2]), mid(pts[1], pts[3])
            bulge = dot([b[i] - a[i] for i in range(3)], out)
            if (bulge > 1e-5) != bool(swap):
                pts, uvs = pts[1:] + pts[:1], uvs[1:] + uvs[:1]
        self.polys.append({'tex': tex, 'pts': pts, 'uv': [list(t) for t in uvs], 'colour': colour})

    def both(self, tex, pts, out, uvs=None, colour=0, swap=None):
        """The same polygon on both sides of the car (`pts` on the left, y < 0). `left`
        becomes `right`; other projected textures follow the mirrored corners."""
        self.add(tex, pts, out, uvs, colour, swap)
        m = [mir(p) for p in pts]
        self.add('right' if tex == 'left' else tex, m, (out[0], -out[1], out[2]), uvs, colour, swap)


def dot(a, b):
    return sum(p * q for p, q in zip(a, b))


def mid(a, b):
    return [(p + q) / 2 for p, q in zip(a, b)]


def mir(p):
    return (p[0], -p[1], p[2])


def normal(p):
    """Newell's normal; outward for corners that run counter-clockwise seen from outside
    (right-handed source axes)."""
    n = [0.0, 0.0, 0.0]
    for a, b in zip(p, p[1:] + p[:1]):
        n[0] += (a[1] - b[1]) * (a[2] + b[2])
        n[1] += (a[2] - b[2]) * (a[0] + b[0])
        n[2] += (a[0] - b[0]) * (a[1] + b[1])
    return n


LEFT, RIGHT, UP, FRONT, BACK, DOWN = (0, -1, 0), (0, 1, 0), (0, 0, 1), (-1, 0, 0), (1, 0, 0), (0, 0, -1)


def P(x, w, z):
    """A corner on the left side, `w` from the middle."""
    return (x, -w, z)


# ---------------------------------------------------------- the corners (left side), level 0
# the side's three lines: its upper edge, its widest line over the wheels, its lower edge
A = {'n': P(-1.905, .682, .742), 'f1': P(-1.60, .765, .803), 'f2': P(-1.26, .785, .860), 'f3': P(-.88, .760, .899),
     'g': P(-.79, .737, .920), 'm': P(.46, .750, .908), 'r0': P(.90, .7555, .9124), 'r1': P(1.26, .760, .916), 'r2': P(1.60, .732, .912), 't': P(1.99, .632, .911)}
B = {'n': P(-1.955, .737, .562), 'f1': P(-1.60, .858, .690), 'f2': P(-1.26, .877, .750), 'f3': P(-.90, .862, .735),
     'd0': P(-.62, .838, .745), 'd1': P(.62, .846, .745), 'r0': P(.90, .870, .730), 'r1': P(1.26, .872, .755), 'r2': P(1.62, .848, .705), 't': P(1.985, .728, .562)}
C = {'n': P(-1.940, .745, .272), 'f1': P(-1.655, .795, .243), 'f3': P(-.86, .797, .203), 'd0': P(-.62, .778, .188), 'd1': P(.62, .778, .188),
     'r0': P(.875, .800, .203), 'r2': P(1.645, .790, .236), 't': P(1.950, .705, .262)}
# the nose: grille guard, bumper, the ledge under the lamps, the bonnet's front edge
GT, GB = P(-2.205, .462, .562), P(-2.180, .440, .262)
BT, BB = P(-2.085, .505, .566), P(-2.070, .505, .262)
LG, HD = P(-2.028, .420, .592), P(-2.020, .420, .740)
H1, H2, W1 = P(-1.80, .420, .833), P(-1.26, .420, .914), P(-.965, .420, .930)
# the roof
R0, T0 = P(-.185, .556, 1.293), P(-.195, .385, 1.331)
R1, S1 = P(.46, .543, 1.340), P(.46, .405, 1.397)
R2, T2 = P(.99, .522, 1.298), P(1.035, .385, 1.336)
# the tail: the rear screen's foot, the boot lid's edge, the bumper
D1, D2 = P(1.555, .385, .986), P(1.475, .618, .984)
E1 = P(2.058, .420, .936)
U1, U2, V1 = P(2.065, .550, .604), P(2.150, .550, .574), P(2.105, .550, .247)


def body(level):
    """Front, middle and rear parts of level 0 or 1."""
    fine = level == 0
    f, m, r = Part('fauto'), Part('MV_mauto'), Part('rauto')

    # the sides, two bands
    cols = ('n', 'f1', 'f2', 'f3', 'd0', 'd1', 'r0', 'r1', 'r2', 't') if fine else ('n', 'f2', 'd0', 'd1', 'r1', 't')
    a = dict(A, d0=A['g'], d1=A['m'])
    c = dict(C)
    lerp = lambda p, q, x: tuple(p[i] + (q[i] - p[i]) * (x - p[0]) / (q[0] - p[0]) for i in range(3))
    # (under the wheels the lower edge runs straight on: the openings are holes in the picture)
    c['f2'], c['r1'] = lerp(C['f1'], C['f3'], -1.26), lerp(C['r0'], C['r2'], 1.26)
    if not fine:
        c['f2'], c['r1'] = lerp(C['n'], C['d0'], -1.26), lerp(C['d1'], C['t'], 1.26)
    door = cols.index('d0')
    for i, (p, q) in enumerate(zip(cols, cols[1:])):
        part = f if i < door else m if i == door else r
        if fine and p == 'f3':              # the wing's end: a corner more, before the windscreen's foot
            part.both('left', [a['f3'], a['g'], B['d0'], B['f3']], LEFT)
        else:
            part.both('left', [a[p], a[q], B[q], B[p]], LEFT)
        part.both('left', [B[p], B[q], c[q], c[p]], LEFT)

    # the nose
    if fine:
        f.add('front', [GT, mir(GT), mir(GB), GB], FRONT)
        f.both('left', [GT, BT, BB, GB], (-.5, -1, 0))
        f.both('front', [BT, B['n'], c['n'], BB], (-1, -1, 0))
        # the bumper's upper side and the ledge the lamps stand on
        f.add('bonnet', [GT, mir(GT), mir(LG), LG], UP)
        f.both('bonnet', [GT, BT, LG], UP)
        f.both('bonnet', [BT, B['n'], LG], UP)
        f.add('front', [LG, mir(LG), mir(HD), HD], FRONT)
        f.both('front', [LG, HD, A['n'], B['n']], (-1, -.5, 0))
    else:
        f.add('front', [GT, mir(GT), mir(GB), GB], FRONT)
        f.both('front', [GT, B['n'], c['n'], GB], (-1, -.5, 0))
        f.add('front', [GT, mir(GT), mir(HD), HD], (-1, 0, .5))
        f.both('front', [GT, HD, A['n'], B['n']], (-1, -.5, .3))

    # the bonnet and its scoop
    foot = W1 if fine else P(-.79, .420, .920)       # (the middle level's screen is flat)
    row = [HD, H1, H2, W1] if fine else [HD, H2, foot]
    edge = [A['n'], A['f1'], A['f2'], A['f3']] if fine else [A['n'], A['f2'], A['g']]
    for p, q, e0, e1 in zip(row, row[1:], edge, edge[1:]):
        if q == foot and not fine:
            q = e1
        f.add('bonnet', [p, mir(p), mir(q), q], UP)
        f.both('bonnet', [p, e0, e1] + [q] * (q != e1), UP)
    if fine:
        f.both('bonnet', [W1, A['f3'], A['g']], UP)
    s0, s1, s2 = P(-1.430, .285, .884), P(-1.375, .255, .957), P(-1.03, .185, .925)
    f.add('bits', [s0, mir(s0), mir(s1), s1], FRONT, uvs=[SCOOPUV[0], SCOOPUV[1], SCOOPUV[2], SCOOPUV[3]])
    f.add('bonnet', [s1, mir(s1), mir(s2), s2], UP)
    f.both('bonnet', [s0, s1, s2], LEFT)

    # the windscreen and the rear screen: three panes, the reflection under the glass
    def screen(part, tex, foot, head, k, o):
        """`k`: how far out the middle pane reaches in the picture, 0..1."""
        if not fine:                    # one flat pane
            q, t = [foot[0], head[0], mir(head[0]), mir(foot[0])], [(1, 254), (1, 1), (254, 1), (254, 254)]
            part.add('mirror', q, (o, 0, 1), uvs=t)
            part.add(tex, q, (o, 0, 1), uvs=t)
            return
        lo, hi = foot + [mir(p) for p in foot[::-1]], head + [mir(p) for p in head[::-1]]
        us = [1, 127.5 - 126.5 * k, 127.5 + 126.5 * k, 254]
        for i in range(3):
            q = [lo[i], hi[i], hi[i + 1], lo[i + 1]]
            t = [(us[i], 254), (us[i], 1), (us[i + 1], 1), (us[i + 1], 254)]
            side = (o * 1.0, (i - 1) * .6, 1)
            part.add('mirror', q, side, uvs=t)
            part.add(tex, q, side, uvs=t)
    screen(m, 'screen', [A['g'], W1], [R0, T0], .64, -1)
    screen(m, 'rscreen', [D2, D1], [R2, T2], .69, 1)

    # the side windows with their frames and the rear pillar
    for q in ([A['g'], R0, R1, A['m']], [A['m'], R1, R2, A['r1']]):
        m.both('mirror', q, LEFT, uvs=glass_uv)
        m.both('glass', q, LEFT)
    # the rear pillar, down to the boot
    m.both('glass', [R2, D2, A['r2'] if fine else lerp(A['r1'], A['t'], 1.60), A['r1']], LEFT)

    # the roof
    if fine:
        m.add('roof', [T0, mir(T0), mir(S1), S1], UP)
        m.add('roof', [S1, mir(S1), mir(T2), T2], UP)
        m.both('roof', [R0, T0, S1, R1], (0, -1, 1))
        m.both('roof', [R1, S1, T2, R2], (0, -1, 1))
    else:
        m.add('roof', [R0, mir(R0), mir(S1), S1], UP)
        m.add('roof', [S1, mir(S1), mir(R2), R2], UP)
        m.both('roof', [R0, S1, R1], (0, -1, 1))
        m.both('roof', [R1, S1, R2], (0, -1, 1))

    # the boot lid and the tail
    if fine:
        r.add('deck', [D1, mir(D1), mir(E1), E1], UP)
        r.both('deck', [D1, D2, A['t'], E1], UP)
    else:
        r.add('deck', [D2, mir(D2), mir(E1), E1], UP)
        r.both('deck', [D2, A['t'], E1], UP)
    r.both('deck', [D2, A['r2'] if fine else lerp(A['r1'], A['t'], 1.60), A['t']], (0, -1, 1))
    if fine:
        r.add('rear', [E1, mir(E1), mir(U1), U1], BACK)
        r.both('rear', [E1, A['t'], B['t'], U1], (1, -.5, 0))
        r.add('rear', [U1, mir(U1), mir(U2), U2], UP)
        r.both('rear', [U1, B['t'], U2], UP)
        r.add('rear', [U2, mir(U2), mir(V1), V1], BACK)
        r.both('rear', [U2, B['t'], c['t'], V1], (1, -.5, 0))
    else:
        u = P(2.130, .550, .580)
        r.add('rear', [E1, mir(E1), mir(u), u], BACK)
        r.both('rear', [E1, A['t'], B['t'], u], (1, -.5, 0))
        r.add('rear', [u, mir(u), mir(V1), V1], BACK)
        r.both('rear', [u, B['t'], c['t'], V1], (1, -.5, 0))

    # the rear wing: the blade on its two swept legs, each seen from outside, inside and behind
    q0, q1, q2, q3 = P(1.665, .640, .940), P(1.955, .648, .962), P(2.075, .562, 1.210), P(1.858, .570, 1.196)
    b0, b1 = P(1.900, .558, 1.190), P(2.078, .558, 1.214)
    r.both('deck', [q0, q1, q2, q3], (0, -1, .3), uvs=leg_uv)
    r.add('deck', [b0, mir(b0), mir(b1), b1], UP, uvs=lambda p: blade_uv(p[1], p[0] > 2))
    if fine:
        t = .030
        inn = lambda p: (p[0], p[1] + t, p[2] - .004)       # (a wedge: closed at its front edge)
        # (lighter towards the front: its tip stands out beside the rear pillar)
        r.both('deck', [q0, inn(q1), inn(q2), q3], (0, 1, -.3), uvs=lambda p: SHADEUV if p[0] > 1.9 else (192, 214))
        r.both('deck', [q1, inn(q1), inn(q2), q2], BACK, uvs=lambda p: [192 + (30 if p[1] < 0 else -30), 240])
        n0, n1 = b0, P(2.074, .550, 1.186)
        r.add('deck', [n0, mir(n0), mir(n1), n1], DOWN, uvs=lambda p: SHADEUV)
        r.add('deck', [b1, mir(b1), mir(n1), n1], BACK, uvs=lambda p: blade_uv(p[1], 1.0))
    else:
        inn = lambda p: (p[0], p[1] + .004, p[2] - .003)
        r.both('deck', [inn(q0), inn(q1), inn(q2), inn(q3)], (0, 1, -.3), uvs=lambda p: SHADEUV)
        d = lambda p: (p[0], p[1], p[2] - .004)
        n1 = P(2.074, .550, 1.186)          # (with a rear edge: a sheet would vanish seen from behind)
        r.add('deck', [d(b0), mir(d(b0)), mir(n1), n1], DOWN, uvs=lambda p: SHADEUV)
        r.add('deck', [b1, mir(b1), mir(n1), n1], BACK, uvs=lambda p: blade_uv(p[1], 1.0))

    if fine:        # the exhaust, under the bumper's edge on the right
        c0, h, w, p0, p1 = .345, .262, .036, 1.93, 2.175
        for p, q, o in (((-w, -w), (0, w), (0, -1, 1)), ((0, w), (w, -w), (0, 1, 1))):
            r.add('bits', [(p0, c0 + p[0], h + p[1]), (p1, c0 + p[0], h + p[1]), (p1, c0 + q[0], h + q[1]), (p0, c0 + q[0], h + q[1])], o, uvs=PIPEUV)
        r.add('bits', [(p0, c0 - w, h - w), (p1, c0 - w, h - w), (p1, c0 + w, h - w), (p0, c0 + w, h - w)], DOWN, uvs=[BLACKUV] * 4)
        r.add('bits', [(p1, c0 - w, h - w), (p1, c0 + w, h - w), (p1, c0, h + w)], BACK, uvs=[BLACKUV] * 3)

    # mud flaps: with the bumper's shade all that shows under the tail from the chase view, in
    # the place of the tyres
    for s in (-1, 1):
        x0, x1 = 1.612, 1.640
        q = [(x0, s * .872, .400), (x0, s * .500, .400), (x1, s * .500, .048), (x1, s * .872, .048)]
        r.add('bits', q, BACK, uvs=[FLAPUV[0], FLAPUV[1], FLAPUV[2], FLAPUV[3]])
        r.add('bits', q, FRONT, uvs=[BLACKUV] * 4)
        if fine:                            # and the small ones behind the front wheels
            x0, x1 = -.900, -.912
            q = [(x0, s * .872, .290), (x0, s * .600, .290), (x1, s * .600, .062), (x1, s * .872, .062)]
            f.add('bits', q, BACK, uvs=[FLAPUV[0], FLAPUV[1], FLAPUV[2], FLAPUV[3]])
            f.add('bits', q, FRONT, uvs=[BLACKUV] * 4)
    return f, m, r


# spots of the small-pieces picture (textures.py paints it): black, the exhaust, the scoop's mouth, the mud
# flap (the lower half; its outer edge on the left), the wheels' inner side (middle, half size)
BLACKUV = (16, 100)
PIPEUV = [(68, 120), (120, 120), (120, 76), (68, 76)]
SCOOPUV = [(4, 60), (124, 60), (124, 4), (4, 4)]
FLAPUV = [(3, 132), (253, 132), (253, 252), (3, 252)]
INNERUV = (192, 64, 60)


def skin(parts, x, z):
    """y of the left side's outer polygon at (x, z), its own flat triangles."""
    best = None
    for p in parts:
        for q in p.polys:
            if q['tex'] != 'left':
                continue
            for t in range(1, len(q['pts']) - 1):
                a, b, c = q['pts'][0], q['pts'][t], q['pts'][t + 1]
                d = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])
                if abs(d) < 1e-9:
                    continue
                u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / d
                v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / d
                if u > -1e-6 and v > -1e-6 and u + v < 1 + 1e-6:
                    y = a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1])
                    best = y if best is None else min(best, y)
    return best


# the wheel openings as the body's picture has them: (x, z) round the arch, measured
ARCHES = (((-1.645, .243), (-1.640, .417), (-1.620, .516), (-1.579, .605), (-1.513, .675), (-1.429, .727), (-1.335, .753), (-1.236, .757),
           (-1.137, .740), (-1.046, .697), (-.969, .633), (-.914, .546), (-.887, .467), (-.875, .402), (-.857, .270), (-.852, .203)),
          ((.891, .203), (.891, .260), (.897, .356), (.914, .452), (.951, .546), (1.006, .629), (1.084, .689), (1.177, .721), (1.275, .728),
           (1.371, .711), (1.460, .669), (1.536, .607), (1.588, .520), (1.616, .424), (1.629, .329), (1.633, .236)))


def underside(level, parts):
    """The floor and, behind each wheel opening, a dark funnel: from the edge of the opening on
    the body's inner side to one point in the middle of the car. The wheel stands in it."""
    fine = level == 0
    p = Part('fai')
    c = C
    if fine:
        p.add('under', [GB, mir(GB), mir(C['n']), C['n']], DOWN)
        p.both('under', [GB, BB, C['n']], DOWN)
        p.add('under', [C['n'], mir(C['n']), mir(C['f1']), C['f1']], DOWN)
        a, b = P(-1.655, .64, .240), P(1.645, .64, .236)
        p.add('under', [a, mir(a), P(-.86, -.64, .195), P(-.86, .64, .195)], DOWN)
        p.add('under', [C['d0'], mir(C['d0']), mir(C['d1']), C['d1']], DOWN)
        p.add('under', [P(.875, .64, .195), P(.875, -.64, .195), mir(b), b], DOWN)
        p.add('under', [C['r2'], mir(C['r2']), mir(V1), V1], DOWN)
        p.both('under', [C['r2'], C['t'], V1], DOWN)
    else:
        a, b = P(-1.90, .72, .245), P(1.95, .70, .240)
        p.add('under', [GB, mir(GB), mir(a), a], DOWN)
        p.add('under', [a, mir(a), mir(b), b], DOWN)
    for rim in (((-1.665, .243), (-1.730, .560), (-1.560, .790), (-1.020, .790), (-.925, .660), (-.845, .500), (-.845, .203)),
                ((.872, .203), (.872, .470), (.945, .640), (1.045, .748), (1.500, .748), (1.675, .510), (1.675, .240))):
        if not fine:                        # fewer steps: the body hides the corners above
            top = max(z for _, z in rim)
            rim = rim[0], (rim[1][0], top), (rim[-2][0], top), rim[-1]
        on = lambda q: skin(parts, *q) or -.80
        depth = [.004] * len(rim)
        for k in range(len(rim) - 1):       # no edge may come out through the body
            (xa, za), (xb, zb) = rim[k:k + 2]
            ya, yb = on(rim[k]), on(rim[k + 1])
            out = max(on((xa + (xb - xa) * t / 16, za + (zb - za) * t / 16)) - ya - (yb - ya) * t / 16 for t in range(17))
            depth[k], depth[k + 1] = max(depth[k], out + .004), max(depth[k + 1], out + .004)
        edge = [(x, on((x, z)) + d, z) for (x, z), d in zip(rim, depth)]
        cx = -1.2425 if rim[0][0] < 0 else 1.2725
        inner = (cx, 0, .19)
        for q, w in zip(edge, edge[1:]):
            p.both('flat', [q, w, inner], (cx - (q[0] + w[0]) / 2, 0, .30 - (q[2] + w[2]) / 2), colour=BLACK)
        # (the floor's corners before and behind the tyre stand back, or they would show as spikes
        # beside the tread)
        first, last = ((e[0], -.64, e[2]) for e in (edge[0], edge[-1]))
        p.both('flat', [first, last, inner], UP, colour=BLACK)
    return p


# Wheels: (slot names barrel / picture, axle x, outer face y, width), metres
WHEEL_R = .318
AXLES = {'f': (-1.26, .884, .240), 'r': (1.26, .880, .240)}
WHEELS = [('fli', 'flx', 'f', -1), ('rli', 'blx', 'r', -1), ('fri', 'frx', 'f', 1), ('rri', 'brx', 'r', 1)]


def wheel(inner, outer, axle, s):
    """The tyre, an eight-sided barrel with the tread's picture round it and its inner face, and
    the wheel's picture, a square a little larger: two slots, as every 1997 car has them (their
    barrels are flat black). The barrel's corners stay inside the picture's round tyre, or the
    wheel would look eight-sided from the side."""
    x, face, w = AXLES[axle]
    yi = s * (face - w)
    a, b = Part(inner, (x, yi, WHEEL_R)), Part(outer, (x, yi, WHEEL_R))
    R, c = WHEEL_R * .972, WHEEL_R
    ring = [(R * cos(pi / 8 + k * pi / 4), R * sin(pi / 8 + k * pi / 4)) for k in range(8)]
    back = [(x * .95, z * .95) for x, z in ring]        # the inner end, a little smaller: it hides sooner
    for k in range(8):
        (x0, z0), (x1, z1) = ring[k], ring[(k + 1) % 8]
        (x2, z2), (x3, z3) = back[k], back[(k + 1) % 8]
        # the picture goes round twice, u the way the wheel rolls, v from the outer edge in
        u0, u1, v = 2 + 63 * (k % 4), 65 + 63 * (k % 4), 254
        a.add('tread', [(x2, 0, z2), (x3, 0, z3), (x1, s * w, z1), (x0, s * w, z0)], (x0 + x1, 0, z0 + z1), uvs=[(u0, v), (u1, v), (u1, 1), (u0, 1)])
    for q in ((0, 1, 2, 3), (0, 3, 4, 7), (4, 5, 6, 7)):
        a.add('bits', [(back[k][0], 0, back[k][1]) for k in q], (0, -s, 0), uvs=[(INNERUV[0] + INNERUV[2] * back[k][0] / c, INNERUV[1] - INNERUV[2] * back[k][1] / c) for k in q])
    # the picture's right is the car's rear on the left side, its front on the right (the
    # lettering reads the right way on both; on the 1997 cars only on one)
    e = c if s < 0 else -c
    b.add('wheel', [(-e, s * w, c), (e, s * w, c), (e, s * w, -c), (-e, s * w, -c)], (0, s, 0), uvs=[(1, 1), (254, 1), (254, 254), (1, 254)])
    return a, b


FAR = (-2.24, 4.42, 1.46)       # the side picture's front edge, length and height, metres


def far_car():
    """Level 2, the far stand-in: a closed box over the car's profile with its two side
    pictures, solid down to the floor; only the wheels' lower ends are cut out."""
    p = Part('MV_mauto')
    low = FAR[2] * 2 / 16           # the side picture's last solid line of texels ends here
    y = .86
    prof = [(-2.08, y, .74), (-.86, y, .92), (-.17, .54, 1.345), (1.02, .52, 1.335), (1.52, y, .975), (2.06, y, .930)]
    at = lambda q, k: (q[0], k * q[1], q[2])
    top = lambda q, k: (127.5 + k * q[1] / y * 126.5, 254 - 253 * (q[0] - FAR[0]) / FAR[1])
    for a, b in zip(prof, prof[1:]):
        p.add('far_top', [at(a, -1), at(a, 1), at(b, 1), at(b, -1)], UP, uvs=[top(a, -1), top(a, 1), top(b, 1), top(b, -1)])
    side = lambda q: (1 + 253 * (q[0] - FAR[0]) / FAR[1], 254 - 253 * q[2] / FAR[2])
    f, b = (-2.17, y, 0), (2.12, y, 0)
    for q in ((f, prof[0], prof[1], prof[4]), (f, prof[4], prof[5], b), prof[1:5]):
        for k, o in ((-1, LEFT), (1, RIGHT)):
            p.add('far_side', [at(c, k) for c in q], o, uvs=[side(c) for c in q])
    x0 = f[0] + (prof[0][0] - f[0]) * low / prof[0][2]
    x1 = b[0] + (prof[5][0] - b[0]) * low / prof[5][2]
    p.add('front', [at(prof[0], -1), at(prof[0], 1), (x0, y, low), (x0, -y, low)], FRONT)
    p.add('rear', [at(prof[5], -1), at(prof[5], 1), (x1, y, low), (x1, -y, low)], BACK)
    p.add('under', [(x0, -y, low), (x0, y, low), (x1, y, low), (x1, -y, low)], DOWN)
    return p


def build():
    levels = []
    for level in (0, 1):
        f, m, r = body(level)
        wh = [p for w in WHEELS for p in wheel(*w)]
        levels.append([m, r, f, underside(level, (f, m, r))] + wh)
    levels.append([far_car()])
    return levels


def main():
    levels = build()
    data = {'levels': [[{'name': p.name, 'place': p.place, 'polys': p.polys} for p in parts] for parts in levels]}
    json.dump(data, open(sys.argv[1], 'w'), indent=0)
    for L, parts in enumerate(levels):
        n = sum(len(q['pts']) - 2 for p in parts for q in p.polys)
        print('level %d: %d polygons, %d triangles' % (L, sum(len(p.polys) for p in parts), n), {p.name: sum(len(q['pts']) - 2 for q in p.polys) for p in parts})


if __name__ == '__main__':
    main()
