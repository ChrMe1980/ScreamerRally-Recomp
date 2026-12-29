"""The Stratos's body surfaces, taken from the high-polygon model's own construction script
(`Lancia/scripts/body.py`, `core.py`): metres, x to the rear, y to the car's right, z up.
The low-polygon car's corners are points of these surfaces."""
from math import acos, cos, exp, hypot, pi, sin, sqrt


def clamp(t):
    return min(1, max(0, t))


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def mix(a, b, t):
    return a + (b - a) * t


def spline(keys, x):
    if x <= keys[0][0]:
        return keys[0][1]
    if x >= keys[-1][0]:
        return keys[-1][1]
    for i, ((a, u), (b, v)) in enumerate(zip(keys, keys[1:])):
        if x <= b:
            break
    t = (x - a) / (b - a)
    l, w = keys[max(0, i - 1)]
    r, z = keys[min(i + 2, len(keys) - 1)]
    return mix(u, v, smooth(t)) + (b - a) * t * (1 - t) * ((1 - t) * (v - w) / (b - l) - t * (z - u) / (r - a))


def deck(x):
    return spline([(-1.97, .421), (-1.88, .485), (-1.58, .577), (-1.18, .671), (-.925, .717), (-.55, .754), (-.12, .791), (.44, .842), (.73, .858), (1.12, .851), (1.56, .803), (1.74, .781)], x)


def width(x):
    return spline([(-1.97, .675), (-1.91, .727), (-1.64, .785), (-1.1, .814), (-.72, .811), (-.22, .803), (.32, .808), (.68, .831), (1.1, .85), (1.49, .834), (1.74, .803)], x)


def crease(x):
    return spline([(-1.97, .411), (-1.46, .47), (-.72, .49), (.6, .517), (1.74, .548)], x)


def lower(x):
    return spline([(-1.97, .405), (-1.88, .299), (-1.784, .249), (-1.47, .185), (-.75, .159), (.72, .159), (1.42, .216), (1.59, .306), (1.715, .412), (1.74, .467)], x)


def fender(x):
    return .063 * exp(-((x + 1.21) / .347) ** 2)


def arch_radius(x):
    return .342 if x < 0 else .353


def arch(x):
    """Height of the body's lower edge, the wheel openings included."""
    d, r = abs(abs(x) - 1.09), arch_radius(x)
    if d > r + .057:
        return lower(x)
    return max(lower(x), .318 + sqrt(max(0, r * r - d * d)) if d <= r else .318 - (d - r) * 3.2)


def flare(x, z):
    d, r = abs(abs(x) - 1.09), arch_radius(x)
    dist = hypot(d, max(z - .318, 0)) - r
    return (.069 if x < 0 else .073) * (1 - smooth((dist - .009) / (.113 if x < 0 else .147))) * smooth((z - .174) / .13)


def side(x, z):
    """Half width at height z."""
    g = crease(x)
    t = max(0, g - z)
    return width(x) - .256 * max(0, z - g) - .138 * t - .062 * (t / .34) ** 3 + flare(x, z)


def crown(x, y):
    """Height of the deck."""
    return deck(x) - .009 * (y / .7) ** 2 + fender(x) * smooth((abs(y) - .46) / .175)


def high(x):
    return crown(x, .657)


def roll(x, t):
    """The rounded shoulder from the deck (t = 0) to the side (t = 1): (y, z)."""
    h = high(x)
    r = .066 - .022 * exp(-((x + 1.1) / .415) ** 2)
    top = max(arch(x), h - r)
    a = acos(clamp((top - h + r) / r)) * t
    z = h - r * (1 - cos(a))
    return side(x, z) - r * 1.42 * (1 - sin(a)), z


def screen(t, u):
    """Windscreen: t = -pi/2 .. pi/2 around, u = 0 base, 1 top."""
    y = mix(.664, .531, u) * sin(t)
    x = mix(-.436 - .488 * cos(t), -.071 - .251 * cos(t), u) - .009 * sin(pi * u) * cos(t)
    z = mix(crown(-.436 - .488 * cos(t), .664 * sin(t)), 1.086 - .035 * sin(t) ** 2, u) + .011 * sin(pi * u)
    return x, y, z


def roof(x, y):
    return 1.101 - .034 * (y / .532) ** 2 - .016 * ((x - .113) / .444) ** 2
