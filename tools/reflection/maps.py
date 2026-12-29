"""Makes the reflection maps of the car windows (docs/re/track/gfx.md, "ENVPn02.DAT"):

  tunnel_day, tunnel_night   the inside of a tunnel: sooty concrete, a pale tiled band at the
                             foot of the walls, rows of sodium lamps. The converter's
                             built-in ones (crates/sr-track/assets/*.bmp).
  japan_day, japan_night     Rally Japan's open air, from its own sky picture: its blue, its
                             clouds, its hills along both sides.

Each is 128 x 128 and tiles both ways. Seen on the glass it is a view from above: left and
right in the picture are the two sides of the road (the middle is straight up, the left and
right edges the horizon beside the car), up and down is along the road; the car's motion
slides it along that way.

    python tools/reflection/maps.py [--sky RallyJapan/track/tex/final/sky.png] [--out DIR]

Needs numpy and Pillow. Always gives the same pictures (fixed random seeds)."""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image

N = 128
HERE = Path(__file__).resolve().parent
ASSETS = HERE.parents[1] / "crates" / "sr-track" / "assets"


def blur(a, sv, su):
    """Gaussian blur that wraps around, sv texels along the road and su across."""
    f = np.fft.fft2(a, axes=(0, 1))
    k = lambda s, n: np.exp(-2 * (np.pi * np.fft.fftfreq(n) * s) ** 2)
    g = k(sv, a.shape[0])[:, None] * k(su, a.shape[1])[None, :]
    return np.real(np.fft.ifft2(f * (g[..., None] if a.ndim == 3 else g), axes=(0, 1)))


def noise(rng, sv, su):
    n = blur(rng.standard_normal((N, N)), sv, su)
    return n / n.std()


def smooth(x, a, b):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def wrapped(a, c, n=N):
    """Signed distance a - c around the edge."""
    return (a - c + n / 2) % n - n / 2


def tunnel(night):
    rng = np.random.default_rng(28)
    v, u = np.mgrid[0:N, 0:N] + 0.5
    side = np.abs(u - N / 2)  # 0 overhead .. 64 the foot of the walls
    # concrete: stains drawn out along the tunnel, streaks down the walls, grain
    stain = 0.10 * noise(rng, 9, 3) + 0.07 * noise(rng, 1.2, 7) + 0.05 * noise(rng, 0.6, 0.6)
    conc = np.array([84, 77, 67.0]) * (1 + stain)[..., None]
    # soot overhead
    conc *= (0.62 + 0.38 * smooth(side, 4, 40))[..., None]
    # the rings' joints, every quarter of the picture (7 m), and the cables along the walls
    joint = np.abs(wrapped(v % (N / 4), 0, N / 4))
    conc *= (1 - 0.45 * np.exp(-((joint / 0.9) ** 2)))[..., None]
    for c in (30, 32.5):
        conc *= (1 - 0.5 * np.exp(-(((side - c) / 0.8) ** 2)))[..., None]
    # tiles at the foot of the walls: pale, with grout lines and dirt
    tile = np.array([158, 149, 127.0]) * (1 + 0.06 * noise(rng, 1.5, 1.5) - 0.10 * np.clip(noise(rng, 4, 3), 0, 2))[..., None]
    grout = np.minimum(v % 4, 4 - v % 4) < 0.6
    tile[grout] *= 0.80
    tile[(side > 51) & (side < 52) | (side > 57) & (side < 58)] *= 0.80
    img = np.where((side > 49)[..., None], tile, conc)
    img[(side > 48) & (side <= 49)] *= 0.6
    k = 0.62 if night else 0.9
    img *= k
    # the lamps, stretched along the road by the motion, each with its light on the concrete
    # around it. Their places are those the glass shows: seen from behind, a car's rear window
    # covers 40..88 across the picture, its side windows 100..112 (or 16..28). So two rows
    # overhead and one on each wall, by turns left and right every 7 m of road.
    warm, core = np.array([255, 170, 70.0]), np.array([255, 236, 190.0])
    for row, start in ((-11, 16), (11, 48), (-41, 48), (41, 16)):
        for c in (start, start + 64):
            du, dv = u - (N / 2 + row), wrapped(v, c)
            glow = np.exp(-((du / 9) ** 2 + (dv / 13) ** 2))
            halo = np.exp(-((du / 3.6) ** 2 + (dv / 7.5) ** 2))
            lamp = smooth(1.35 - np.hypot(du / 2.2, dv / 5.0), 0, 0.5)
            img = img * (1 + 0.8 * glow)[..., None] + warm * (0.16 * glow)[..., None]
            img += (warm - img).clip(0) * (0.75 * halo)[..., None]
            img += (core - img) * lamp[..., None]
    return img


def open_air(sky):
    """From a sky picture that is a whole turn of the horizon (Rally Japan's sky.png)."""
    s = np.asarray(Image.open(sky).convert("RGB").resize((1024, 256), Image.LANCZOS), float)
    h, w = s.shape[:2]
    # the clouds, as what is lighter than the sky's own blue in their row
    top = s[int(h * 0.26) : int(h * 0.52)]  # between the plain sky and the ridges
    blue = np.percentile(top, 12, axis=1)
    cloud = np.clip(top - blue[:, None], 0, None)
    zenith = blue[: h // 4].mean(0)
    horizon = blue[-h // 24 :].mean(0)
    v, u = np.mgrid[0:N, 0:N] + 0.5
    side = np.abs(u - N / 2)
    img = zenith + (horizon - zenith) * (0.55 * smooth(side, 10, 64))[..., None]
    add = np.zeros((N, N, 3))
    # pieces of the cloud band, laid over the picture so that they run on around its edges
    for x, v0, u0, scale, flip in (
        [(0, 2, 8, 0.28, 0), (390, 34, 66, 0.34, 0), (560, 62, 6, 0.32, 1), (40, 84, 58, 0.32, 1), (420, 104, 16, 0.28, 1)]
    ):
        p = cloud[:, x : x + 330]
        ends = lambda n, m: np.clip(np.minimum(np.arange(n), np.arange(n)[::-1]) / m, 0, 1)
        p = p * ends(330, 40)[None, :, None] * ends(p.shape[0], 12)[:, None, None]
        # taller than in the sky picture: there they are seen from the side, here from below
        size = (int(330 * scale), int(p.shape[0] * scale * 2.6))
        p = np.stack([np.asarray(Image.fromarray(p[..., c].astype("float32")).resize(size, Image.LANCZOS)) for c in range(3)], -1)
        p = p[:, ::-1] if flip else p
        vs, us = (np.arange(size[1]) + v0) % N, (np.arange(size[0]) + u0) % N
        block = add[np.ix_(vs, us)]
        add[np.ix_(vs, us)] = np.maximum(block, p)
    img = np.clip(img + add * 1.05, 0, 250)
    # the hills along both sides: their ridges point to the middle
    hills = s[int(h * 0.56) : int(h * 0.965)]
    for k, (x, flip) in enumerate([(150, 0), (60, 1)]):
        # 600 columns (without Mount Fuji), their ends blended into one another
        a = hills[:, x : x + 600].copy()
        m = 70
        t = np.linspace(0, 1, m)[None, :, None]
        a[:, :m] = a[:, :m] * t + a[:, -m:] * (1 - t)
        a = a[:, :-m]
        depth = 24
        a = np.asarray(Image.fromarray(a.clip(0, 255).astype("uint8")).resize((N, depth), Image.LANCZOS), float)
        # solid where it is land rather than sky: green at least as strong as blue
        land = blur_rows(smooth(a[..., 1] - a[..., 2], -32, 2))
        land = np.maximum.accumulate(land, 0)
        if flip:
            a, land = a[:, ::-1], land[:, ::-1]
        a, land = a.transpose(1, 0, 2), land.T  # rows along the road, columns from the ridge to the foot
        cols = np.arange(N - depth, N) if k == 0 else np.arange(depth)[::-1]
        img[:, cols] = img[:, cols] * (1 - land[..., None]) + a * land[..., None]
    return img


def blur_rows(a):
    return (np.roll(a, 1, 1) + 2 * a + np.roll(a, -1, 1)) / 4


def by_night(img):
    """As the converter darkens the sky itself: less overhead than at the hills."""
    u = np.arange(N) + 0.5
    side = np.abs(u - N / 2)
    k = 0.50 - 0.22 * smooth(side, 38, 60)
    return img * k[None, :, None]


def save(img, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(img.round().clip(0, 255).astype("uint8")).save(path)
    print(path, "mean", img.mean((0, 1)).round().astype(int))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--sky", type=Path, help="the sky picture: makes the open-air maps from it")
    ap.add_argument("--out", type=Path, default=HERE, help="where the PNG files go")
    a = ap.parse_args()
    for name, night in (("tunnel_day", False), ("tunnel_night", True)):
        img = tunnel(night)
        save(img, a.out / f"{name}.png")
        save(img, ASSETS / f"{name}.bmp")
    if a.sky:
        day = open_air(a.sky)
        save(day, a.out / "japan_day.png")
        save(by_night(day), a.out / "japan_night.png")


if __name__ == "__main__":
    main()
