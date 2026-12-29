"""The low-polygon Stratos: every polygon of its three detail levels (docs/re/cars.md).

    python cars/stratos/model.py <out.json>

Corners in metres in the source model's axes (x to the rear, y to the car's right, z up;
`shape.py`), texture coordinates from flat projections of the named picture windows, parts
named as the game names them. `pack.py` turns the result into the game's files;
`build_blend.py` into the editable `.blend`, and `export_blend.py` back into the same json.
"""
import json
import sys
from math import cos, pi, sin

from shape import arch, crown, deck, high, lower, roll, roof, screen, side

# The projection windows of the textures (metres): (axis, from, to) for u, then for v
# (v runs down the picture). The glass and the small pieces have windows of their own.
WIN = {
    'left': (('x', -2.00, 1.80), ('z', 0.90, 0.14)),
    'right': (('x', -2.00, 1.80), ('z', 0.90, 0.14)),
    'bonnet': (('y', -0.80, 0.80), ('x', -1.975, -0.40)),
    'roof': (('y', -0.62, 0.62), ('x', -0.36, 0.72)),
    'engine': (('y', -0.84, 0.84), ('x', 0.50, 1.76)),
    'rear': (('y', -0.84, 0.84), ('z', 0.90, 0.16)),
    'front': (('y', 0.80, -0.80), ('z', 0.72, 0.18)),
    'glass': (('x', -0.50, 1.02), ('z', 1.10, 0.74)),
    'under': (('y', -0.80, 0.80), ('x', 1.80, -1.90)),
    'fog': (('y', None, None), ('z', None, None)),
}
AX = {'x': 0, 'y': 1, 'z': 2}
BLACK = 0x2965       # the 1997 cars' flat colour for tyres and wheel wells


def uv(tex, p):
    out = []
    for ax, a, b in WIN[tex]:
        out.append(1 + 253 * min(1, max(0, (p[AX[ax]] - a) / (b - a))))
    return out


class Part:
    def __init__(self, name, place=(0, 0, 0)):
        self.name, self.place, self.polys = name, place, []

    def add(self, tex, pts, out, uvs=None, colour=0, swap=None):
        """A polygon of 3 or 4 corners (two triangles when bent: the fold is put on the outer
        side), visible from the side `out` points to."""
        pts = [tuple(map(float, p)) for p in pts]
        n = normal(pts)
        if dot(n, out) < 0:
            pts = pts[::-1]
            uvs = uvs[::-1] if uvs else None
        if uvs is None:
            uvs = [uv(tex, p) for p in pts] if tex in WIN else [(0, 0)] * len(pts)
        if len(pts) == 4:
            a, b = mid(pts[0], pts[2]), mid(pts[1], pts[3])
            bulge = dot([b[i] - a[i] for i in range(3)], out)
            if (bulge > 1e-5) != bool(swap):
                pts, uvs = pts[1:] + pts[:1], uvs[1:] + uvs[:1]
        self.polys.append({'tex': tex, 'pts': pts, 'uv': [list(t) for t in uvs], 'colour': colour})

    def both(self, tex, pts, out, uvs=None, colour=0):
        """The same polygon on both sides of the car (`pts` on the left, y < 0). `left`
        becomes `right`; other projected textures follow the mirrored corners."""
        self.add(tex, pts, out, uvs, colour)
        m = [(p[0], -p[1], p[2]) for p in pts]
        self.add('right' if tex == 'left' else tex, m, (out[0], -out[1], out[2]), uvs, colour)


def dot(a, b):
    return sum(p * q for p, q in zip(a, b))


def mid(a, b):
    return [(p + q) / 2 for p, q in zip(a, b)]


def normal(p):
    """Newell's normal; outward for corners that run counter-clockwise seen from outside
    (right-handed source axes)."""
    n = [0.0, 0.0, 0.0]
    for a, b in zip(p, p[1:] + p[:1]):
        n[0] += (a[1] - b[1]) * (a[2] + b[2])
        n[1] += (a[2] - b[2]) * (a[0] + b[0])
        n[2] += (a[0] - b[0]) * (a[1] + b[1])
    return n


# ------------------------------------------------------------------ the body's lines (left side)
LEFT, UP, FRONT, BACK, DOWN = (0, -1, 0), (0, 0, 1), (-1, 0, 0), (1, 0, 0), (0, 0, -1)
KICK = (1.748, -.815, .886)         # the tail wing's lip


def top_line(x):
    y, z = roll(x, .30)
    return (x, -y, z)


def lip_line(x):
    """The crease along the doors, the flares' edge over the wheels."""
    from shape import crease
    z = max(crease(x), arch(x) + .012)
    return (x, -side(x, z), z)


def low_line(x):
    z = lower(x)
    d = abs(abs(x) - 1.09)
    y = side(x, max(z, .2))
    if d < .36:         # cut away by the wheel opening: straight between the flares' feet
        y = side(-1.09 - .36 if x < 0 else 1.09 + .36, .24)
    return (x, -y, z)


def body(level):
    """Front, middle and rear parts of level 0 or 1."""
    fine = level == 0
    f, m, r = Part('fauto'), Part('MV_mauto'), Part('rauto')
    if fine:
        xa = [-1.965, -1.88, -1.50, -1.27, -.92, -.44, .53, .90, 1.28, 1.54, 1.748]
        xb = [-1.965, -1.83, -1.50, -1.27, -.92, -.64, .62, .90, 1.28, 1.54, 1.742]
    else:
        xa = [-1.965, -1.88, -1.09, -.44, .53, 1.09, 1.54, 1.748]
        xb = [-1.965, -1.83, -1.09, -.64, .62, 1.09, 1.54, 1.742]
    A, B, C = [top_line(x) for x in xa], [lip_line(x) for x in xb], [low_line(x) for x in xb]
    nose = (-1.965, -.672, .420)        # the bumper's top, deck, side and apron meet in one line
    A[0] = B[0] = C[0] = nose
    A[-2] = (1.545, -.79, .800)
    A[-1] = KICK
    C[-1] = (1.742, -.775, .445)
    if not fine:        # the tail panel is one polygon here: its sides are straight
        B[-1] = (1.742, -.784, .548)
    n = len(xa)
    door = xa.index(-.44)
    for i in range(n - 1):
        part = f if i < door else m if i == door else r
        if i == 0:
            part.both('left', [nose, A[1], B[1]], LEFT)
            part.both('left', [nose, B[1], C[1]], LEFT)
        else:
            part.both('left', [A[i], A[i + 1], B[i + 1], B[i]], LEFT)
            part.both('left', [B[i], B[i + 1], C[i + 1], C[i]], LEFT)

    # nose: apron, bonnet
    def mir(p):
        return (p[0], -p[1], p[2])

    apron = C[1]
    f.add('front', [nose, mir(nose), mir(apron), apron], FRONT)
    if fine:            # the apron's lower lip, rolling under the car
        lip = (-1.47, -.70, .188)
        f.add('front', [apron, mir(apron), mir(lip), lip], (-1, 0, -1))
    W0, W45 = screen(0, 0), screen(-pi / 4, 0)
    W90 = A[door]
    L0, L1 = (-1.88, -.469, deck(-1.88)), top_line(-1.88)
    nose0 = (-1.965, -.46, nose[2])
    if fine:
        f.add('front', [nose0, mir(nose0), mir(L0), L0], (-1, 0, 1))
        f.both('front', [nose0, A[0], L1, L0], (-1, 0, 1))
    else:
        f.add('front', [A[0], mir(A[0]), mir(L1), L1], (-1, 0, 1))
    row = [L0] + [(x, -.46, deck(x)) for x in ((-1.50, -1.27) if fine else (-1.09,))]
    for k, (p, q) in enumerate(zip(row, row[1:])):
        f.add('bonnet', [p, mir(p), mir(q), q], UP)
        f.both('bonnet', [p, A[k + 1] if k else L1, A[k + 2], q], UP)
    p = row[-1]
    f.add('bonnet', [p, mir(p), mir(W45), W45], UP)
    if fine:
        f.both('bonnet', [p, A[3], A[4], W45], UP)
        f.add('bonnet', [W45, mir(W45), W0], UP)
        f.both('bonnet', [W45, A[4], W90], UP)
    else:
        f.both('bonnet', [p, A[2], W90, W45], UP)

    # the lamp pod with its four lamps, the raised headlights, the low yellow lamps
    pf, pt, pr = (-1.88, -.469, .462), (-1.88, -.469, .700), (-1.551, -.469, .586)
    f.add('front', [pf, mir(pf), mir(pt), pt], FRONT)
    f.add('bonnet', [pt, mir(pt), mir(pr), pr], UP)
    f.both('bonnet', [pf, pt, pr], LEFT, uvs=[uv('bonnet', (-1.80, -.40, 0)), uv('bonnet', (-1.80, -.43, 0)), uv('bonnet', (-1.60, -.43, 0))])
    hx, hr = -1.845, -1.516
    i0, o0, o1, rt, i1 = (hx, -.469, .462), (hx, -.683, .462), (hx, -.683, .605), (hx, -.576, .680), (hx, -.469, .605)
    ro, rm, ri = (hr, -.683, .572), (hr, -.576, .580), (hr, -.469, .572)
    if fine:
        f.both('front', [i0, o0, o1, i1], FRONT)
        f.both('front', [i1, o1, rt], FRONT)
        f.both('bonnet', [o1, rt, rm, ro], (0, -1, 1))
        f.both('bonnet', [rt, i1, ri, rm], (0, 1, 1))
        f.both('left', [o0, o1, ro], LEFT)
    else:
        o1, i1 = (hx, -.665, .655), (hx, -.480, .655)
        f.both('front', [i0, o0, o1, i1], FRONT)
        f.both('bonnet', [o1, i1, rm], UP)
        f.both('bonnet', [o0, o1, rm], LEFT)
    if fine:
        for s in (-1, 1):
            c, q, x = s * .243, .081, -1.975
            back = (-1.84, c, .30)
            f.add('fog', [(x, c - q, .261 + q), (x, c + q, .261 + q), (x, c + q, .261 - q), (x, c - q, .261 - q)], FRONT,
                  uvs=[(254, 1), (1, 1), (1, 254), (254, 254)])
            e = .054        # the lamp's black shell
            k = [(x + .005, c - e, .261 + e), (x + .005, c + e, .261 + e), (x + .005, c, .261 - q * .95)]
            f.add('bits', [k[0], k[2], back], (0, -1, -.4), uvs=[BLACKUV] * 3)
            f.add('bits', [k[1], k[2], back], (0, 1, -.4), uvs=[BLACKUV] * 3)
            f.add('bits', [k[0], k[1], back], UP, uvs=[BLACKUV] * 3)

    # windscreen, side windows, roof
    ts = [-pi / 2, -pi / 4, 0, pi / 4, pi / 2] if fine else [-pi / 2, 0, pi / 2]
    lo = [screen(t, 0) for t in ts]
    hi = [screen(t, 1) for t in ts]
    lo[0], lo[-1] = W90, mir(W90)
    if not fine:
        # a flat-sided screen: the base's corners must stay on the bonnet's edge
        lo = [W90, W45, mir(W45), mir(W90)]
        hi = [hi[0], screen(-pi / 4, 1), screen(pi / 4, 1), hi[-1]]
        ts = [-pi / 2, -pi / 4, pi / 4, pi / 2]
    for i in range(len(ts) - 1):
        quad = [lo[i], hi[i], hi[i + 1], lo[i + 1]]
        o = (-1, sin((ts[i] + ts[i + 1]) / 2), 1)
        tu = lambda t: 1 + 253 * (t + pi / 2) / pi
        q = [(tu(ts[i]), 254), (tu(ts[i]), 1), (tu(ts[i + 1]), 1), (tu(ts[i + 1]), 254)]
        m.add('mirror', quad, o, uvs=q)
        m.add('screen', quad, o, uvs=q)
    T, rb, base, tip = hi[0], (.497, -.520, 1.052), A[door + 1], (.965, -.625, crown(.965, .62) + .002)
    m.both('mirror', [W90, T, rb, base], LEFT, uvs=[uv('glass', p) for p in (W90, T, rb, base)])
    m.both('glass', [W90, T, rb, base], LEFT)
    m.both('glass', [rb, base, tip], LEFT)
    R, R0 = rb, (.540, 0, 1.086)        # the roof ends at the side windows' rear corners
    if fine:
        m.add('roof', [hi[2], hi[1], R0], UP)
        m.add('roof', [hi[2], hi[3], R0], UP)
        m.both('roof', [hi[1], hi[0], R, R0], UP)
    else:
        m.add('roof', [hi[1], hi[2], mir(R), R], UP)
        m.both('roof', [hi[1], hi[0], R], UP)
    # the wing over the rear edge of the roof: closed all round, and down to the roof's edge, so
    # that nothing shows between the roof, the wing and the louvres
    wf, wt, wb = (.540, -.588, 1.104), (.690, -.588, 1.102), (.664, -.588, 1.076)
    if fine:
        r.add('roof', [wf, mir(wf), mir(wt), wt], UP)
        r.add('roof', [R, mir(R), mir(wf), wf], FRONT)
        dark = lambda p: (p[0] + .004, p[1] + .004, p[2])       # (not the same corners: Blender)
        r.add('bits', [dark(R), mir(dark(R)), mir(dark(wf)), dark(wf)], BACK, uvs=[BLACKUV] * 4)
        ed = [uv('roof', (wt[0] - .02, y, 0)) for y in (-.588, .588, .588, -.588)]
        r.add('roof', [wt, mir(wt), mir(wb), wb], BACK, uvs=ed)
        ed = [uv('roof', (wf[0] + .02, y, 0)) for y in (-.588, .588, .588, -.588)]
        r.add('roof', [wf, mir(wf), mir(wb), wb], DOWN, uvs=ed)
        g = uv('glass', (.60, 0, .99))          # its green feet on the sail panels, seen from both sides
        for d, o in ((0, LEFT), (.006, (0, 1, 0))):
            r.both('glass', [(x, y + d, z) for x, y, z in (wf, wt, (.615, -.550, 1.000), R)], o, uvs=[g] * 4)
    else:               # one sheet rising from the roof's edge
        lf, lt = (R[0], R[1] + .006, R[2]), (wt[0], wt[1] + .006, wt[2])
        r.add('roof', [R, mir(R), mir(wt), wt], UP)
        r.add('roof', [lf, mir(lf), mir(lt), lt], DOWN)

    # engine cover: the louvres over a dark well, which reaches from the roof to the deck and to
    # the sail panels at its sides; the deck, the tail wing
    D1, D2 = (1.245, -.585, crown(1.245, .585)), (1.545, -.60, .800)
    r.both('roof', [rb, tip, D1], (0, 1, 1), uvs=[uv('roof', (.35, -.43, 0))] * 3)      # red, as the louvres' ends
    if fine:
        r.add('bits', [rb, mir(rb), mir(D1), D1], UP, uvs=[BLACKUV] * 4)
        for k in range(6):
            x, z = .612 + .101 * k, 1.036 - .0325 * k
            a, b = (x, -.552, z), (x + .122, -.552, z - .012)
            r.add('engine', [a, mir(a), mir(b), b], UP)
            a, b = (a[0] + .004, a[1] + .004, a[2]), (b[0] - .004, b[1] + .004, b[2])      # its dark underside
            r.add('bits', [a, mir(a), mir(b), b], DOWN, uvs=[BLACKUV] * 4)
    else:
        r.add('engine', [rb, mir(rb), mir(D1), D1], UP)
    i9, i12 = (xa.index(.90), xa.index(1.28)) if fine else (xa.index(1.09),) * 2
    if fine:
        r.both('engine', [base, A[i9], tip], UP)
        r.both('engine', [tip, A[i9], A[i12], D1], UP)
    else:
        r.both('engine', [base, A[i9], D1, tip], UP)
    r.both('engine', [D1, A[i12], A[-2], D2], UP)
    r.add('engine', [D1, mir(D1), mir(D2), D2], UP)
    r.add('engine', [A[-2], mir(A[-2]), mir(KICK), KICK], UP)

    # tail: lamps, plate and lettering; the dark valance below with the exhausts
    if fine:
        r.add('rear', [KICK, mir(KICK), mir(B[-1]), B[-1]], BACK)
        r.add('rear', [B[-1], mir(B[-1]), mir(C[-1]), C[-1]], BACK)
    else:
        r.add('rear', [KICK, mir(KICK), mir(C[-1]), C[-1]], BACK)
    v = (1.60, -.70, .185)
    r.add('rear', [C[-1], mir(C[-1]), mir(v), v], BACK)
    r.both('bits', [C[-1], C[-2], v], LEFT, uvs=[BLACKUV] * 3)
    r.both('bits', [C[-2], (1.50, -.781, .19), v], LEFT, uvs=[BLACKUV] * 3)
    if fine:
        for s in (-1, 1):
            c = s * .421
            p0, p1, h, w = 1.62, 1.815, .273, .040
            for a, b, o in (((-w, -w), (0, w), (0, -1, 1)), ((0, w), (w, -w), (0, 1, 1))):
                r.add('bits', [(p0, c + a[0], h + a[1]), (p1, c + a[0], h + a[1]), (p1, c + b[0], h + b[1]), (p0, c + b[0], h + b[1])], o,
                      uvs=[PIPEUV[0], PIPEUV[1], PIPEUV[2], PIPEUV[3]])
            r.add('bits', [(p1, c - w, h - w), (p1, c + w, h - w), (p1, c, h + w)], BACK, uvs=[BLACKUV] * 3)
        # mud flaps: all that shows under the tail from the chase view, in the place of the tyres.
        # With a picture, as on the 1997 cars; its lettering reads the right way on both
        for y0, y1 in ((-.835, -.60), (.60, .835)):
            x0 = 1.485
            r.add('bits', [(x0, y0, .31), (x0, y1, .31), (x0 + .05, y1, .075), (x0 + .05, y0, .075)], BACK, uvs=FLAPUV)
    return f, m, r


# spots of the small-pieces picture (textures.py paints it): black, the pipes' metal, the mud
# flap (the lower half), the wheels' inner side (its middle and half its size)
BLACKUV = (32, 16)
PIPEUV = [(80, 50), (120, 50), (120, 14), (80, 14)]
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


def underside(level, parts):
    """The floor and, behind each wheel opening, a dark funnel: from the edge of the opening on
    the body's inner side to one point in the middle of the car. The wheel stands in it."""
    p = Part('fai')
    y = .70
    xs = [(-1.47, .19), (1.45, .19), (1.60, .185)] if level == 0 else [(-1.83, lower(-1.83)), (-1.47, .19), (1.60, .185)]
    for (a, za), (b, zb) in zip(xs, xs[1:]):
        p.add('under', [(a, -y, za), (a, y, za), (b, y, zb), (b, -y, zb)], DOWN)
    for rim in (((-1.50, .19), (-1.50, .467), (-1.27, .690), (-.92, .700), (-.64, .492), (-.64, .19)),
                ((.62, .19), (.62, .517), (.90, .715), (1.28, .715), (1.54, .542), (1.50, .19))):
        on = lambda q: skin(parts, *q) or -.785
        depth = [.004] * len(rim)
        for k in range(len(rim) - 1):       # no edge may come out through the body
            (xa, za), (xb, zb) = rim[k:k + 2]
            ya, yb = on(rim[k]), on(rim[k + 1])
            out = max(on((xa + (xb - xa) * t / 16, za + (zb - za) * t / 16)) - ya - (yb - ya) * t / 16 for t in range(17))
            depth[k], depth[k + 1] = max(depth[k], out + .004), max(depth[k + 1], out + .004)
        edge = [(x, on((x, z)) + d, z) for (x, z), d in zip(rim, depth)]
        c = (rim[2][0] + rim[3][0]) / 2
        inner = (c, 0, .19)
        for a, b in zip(edge, edge[1:]):
            p.both('flat', [a, b, inner], (c - (a[0] + b[0]) / 2, 0, .30 - (a[2] + b[2]) / 2), colour=BLACK)
        # (the floor's corner behind the rear tyre stands back, or it would show as a spike before
        # the tread)
        last = edge[-1] if c < 0 else (edge[-1][0], -.64, edge[-1][2])
        p.both('flat', [edge[0], last, inner], UP, colour=BLACK)
    return p


# Wheels: (slot names barrel / picture, axle x, inner face y, width), metres
WHEEL_R = .313
AXLES = {'f': (-1.09, .863, .225), 'r': (1.09, .897, .310)}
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
        # the picture goes round twice, u the way the wheel rolls, v from the outer edge in; the
        # rear tyre has all of its width, the front one as much as its own width asks for
        u0, u1, v = 2 + 63 * (k % 4), 65 + 63 * (k % 4), 1 + 253 * w / max(q[2] for q in AXLES.values())
        a.add('tread', [(x2, 0, z2), (x3, 0, z3), (x1, s * w, z1), (x0, s * w, z0)], (x0 + x1, 0, z0 + z1), uvs=[(u0, v), (u1, v), (u1, 1), (u0, 1)])
    for q in ((0, 1, 2, 3), (0, 3, 4, 7), (4, 5, 6, 7)):
        a.add('bits', [(back[k][0], 0, back[k][1]) for k in q], (0, -s, 0), uvs=[(INNERUV[0] + INNERUV[2] * back[k][0] / c, INNERUV[1] - INNERUV[2] * back[k][1] / c) for k in q])
    # the picture's right is the car's rear on the left side, its front on the right (the
    # lettering reads the right way on both; on the 1997 cars only on one)
    e = c if s < 0 else -c
    b.add('wheel', [(-e, s * w, c), (e, s * w, c), (e, s * w, -c), (-e, s * w, -c)], (0, s, 0), uvs=[(1, 1), (254, 1), (254, 254), (1, 254)])
    return a, b


def far_car():
    """Level 2, the far stand-in: a closed box over the car's profile with its two side
    pictures, solid down to the floor; only the wheels' lower ends are cut out."""
    p = Part('MV_mauto')
    low = .1438                     # the side picture's last solid line of texels ends here
    y = .86
    prof = [(-1.90, y, .70), (-.84, y, .755), (-.25, .55, 1.075), (.56, .56, 1.09), (1.25, y, .86), (1.75, y, .885)]
    at = lambda q, k: (q[0], k * q[1], q[2])
    top = lambda q, k: (127.5 + k * q[1] / y * 126.5, 254 - 253 * (q[0] + 1.99) / 3.82)
    for a, b in zip(prof, prof[1:]):
        p.add('far_top', [at(a, -1), at(a, 1), at(b, 1), at(b, -1)], UP, uvs=[top(a, -1), top(a, 1), top(b, 1), top(b, -1)])
    side = lambda q: (1 + 253 * (q[0] + 1.99) / 3.82, 254 - 253 * q[2] / 1.15)
    f, b = (-1.965, y, 0), (1.75, y, 0)
    for q in ((f, prof[0], prof[1], prof[4]), (f, prof[4], prof[5], b), prof[1:5]):
        for k, o in ((-1, LEFT), (1, (0, 1, 0))):
            p.add('far_side', [at(c, k) for c in q], o, uvs=[side(c) for c in q])
    x = f[0] + (prof[0][0] - f[0]) * low / prof[0][2]
    p.add('front', [at(prof[0], -1), at(prof[0], 1), (x, y, low), (x, -y, low)], FRONT)
    p.add('rear', [at(prof[5], -1), at(prof[5], 1), (1.75, y, low), (1.75, -y, low)], BACK)
    p.add('under', [(x, -y, low), (x, y, low), (1.75, y, low), (1.75, -y, low)], DOWN)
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
