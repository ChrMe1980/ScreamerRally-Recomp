"""The photographs and road samples in tracks/japan/art, taken of the track itself.

    python tracks/japan/tools/photos.py [track.srts] [--backdrop fuji.png] [--only preview|loading|tiles]

The loading screen's picture is a finished one, not taken here: only `--only loading` replaces it with
a photo of the track.

Afterwards run pictures.py, which makes the game's files from them. A photo is an ordinary picture of
4:3 (the menus' preview: 361 x 280), so any other one can be put in its place.

`--backdrop`: a picture of Mount Fuji and the hills, finer than the track's sky (whose 1024 columns
are for a whole turn). Without it the sky of the scene is used.
"""
import argparse
import os

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

from scene import Backdrop, Camera, Scene, photo

HERE = os.path.dirname(os.path.abspath(__file__))
ART = os.path.join(HERE, '..', 'art')
SCENE = os.path.join(HERE, '..', '..', 'rally_japan.srts')

# The road's middle cut out of four of its pictures: name, material, the square to take (texels)
TILES = [('asphalt', 'RJT_road_asphalt_c_asphalt', (0, 56, 144)), ('dirt', 'RJT_road_dirt_c_dirt', (40, 40, 144)),
         ('stone', 'RJT_road_stone_c_cobbles', (60, 60, 112)), ('grass', 'RJT_ground_grass', (30, 30, 150))]


def eye(s, metres, side, up):
    """`side` metres right of the racing line, `up` metres above it."""
    p, bearing = s.along(metres)
    r = np.radians(bearing)
    return p + np.array([np.cos(r), 0, np.sin(r)]) * side + [0, up, 0]


def behind(s, picture, bearing, across, stretch):
    """`picture` with its middle at `bearing`, or the scene's own sky (its left edge lies north)."""
    if picture is not None:
        return Backdrop(picture, bearing, across, .70, stretch)
    sky = next(s.meshes[n[2]] for n in s.nodes if n[1] == 3)
    return Backdrop(s.pictures[s.materials[sky[3][0]][1]], 180, 360, .84, 1.5, turn=True)


def graded(rgb, contrast=1.12, colour=1.12):
    """A little more contrast and colour: the renderer's light is flat."""
    grey = (rgb @ np.array([.30, .59, .11]))[..., None]
    x = grey + (rgb - grey) * colour
    return np.clip((x - .46) * contrast + .46, 0, 1)


def save(rgb, name):
    im = Image.fromarray((np.clip(rgb, 0, 1) * 255 + .5).astype(np.uint8))
    path = os.path.join(ART, name)
    im.save(path, quality=93, method=6)
    print(f'{name}: {im.width} x {im.height}, {os.path.getsize(path) // 1024} KB')


def clouds(size, seed, octaves=6):
    """Smooth noise around 0, about -1..1."""
    w, h = size
    rng = np.random.default_rng(seed)
    out = np.zeros((h, w), np.float32)
    for k in range(octaves):
        n = 5 * 2 ** k
        g = Image.fromarray(rng.standard_normal((n, n * w // h + 1)).astype(np.float32))
        out += np.asarray(g.resize((w, h), Image.BICUBIC)) * .55 ** k
    return out / 2


def car_in(rgb, at, width):
    """The Impreza (art/car.webp) on the road, its left end and its roof at `at`, with its shadow and
    the smoke of its tyres. Points below are in the car's own picture, 1162 x 604."""
    h, w = rgb.shape[:2]
    car = Image.open(os.path.join(ART, 'car.webp')).convert('RGBA')
    k = width / car.width
    X = lambda p: [(at[0] + x * k, at[1] + y * k) for x, y in p]

    def soft(shapes, blur):
        m = Image.new('L', (w, h), 0)
        for p in shapes:
            ImageDraw.Draw(m).polygon(X(p), fill=255)
        return np.asarray(m.filter(ImageFilter.GaussianBlur(blur * k)), np.float32)[..., None] / 255

    # the sun is behind the car on the left: the shadow comes towards us, to the right
    far = soft([[(110, 500), (330, 590), (640, 640), (860, 610), (1100, 520), (1330, 400), (1230, 350), (1040, 330), (600, 420)]], 9)
    near = soft([[(150, 500), (520, 560), (800, 560), (1100, 400), (1000, 340), (500, 400)], [(560, 560), (640, 606), (730, 590), (760, 540)], [(1040, 360), (1100, 396), (1160, 376), (1150, 340)]], 7)
    rgb = rgb * (1 - far * .6) * (1 - near * .75)

    def smoke(rgb, path, grow, much, seed):
        """Puffs along `path`, each `grow` times as big as the one before."""
        rng = np.random.default_rng(seed)
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        d = np.zeros((h, w), np.float32)
        p, n = np.array(path, float), 34
        for i in range(n):
            t = i / (n - 1)
            c = np.array([np.interp(t, np.linspace(0, 1, len(p)), p[:, a]) for a in (0, 1)])
            r = 26 * grow ** t
            c = c + rng.normal(0, .35 * r, 2)
            (cx, cy), r = X([c])[0], r * k
            d += np.exp(-((xx - cx) / (1.25 * r)) ** 2 - ((yy - cy) / r) ** 2) * (1 - .72 * t)
        # (torn by the wind: thin where the noise is low)
        a = (1 - np.exp(-1.5 * d * much * np.clip(.75 + .85 * clouds((w, h), seed), .05, 2)))[..., None]
        tone = np.clip(.80 + .10 * clouds((w, h), seed + 1) - .10 * (yy - at[1]) / (604 * k), .5, .97)[..., None]
        return rgb * (1 - a) + tone * np.array([1.0, .985, .96]) * a

    rgb = smoke(rgb, [(1090, 372), (1200, 320), (1330, 240), (1560, 150)], 5, .42, 3)
    small = car.resize((round(car.width * k), round(car.height * k)), Image.LANCZOS)
    layer = Image.new('RGBA', (w, h))
    layer.paste(small, (round(at[0]), round(at[1])))
    c = np.asarray(layer, np.float32) / 255
    a = c[..., 3:]
    rgb = rgb * (1 - a) + graded(c[..., :3], 1.10, 1.05) * a
    # from the near wheels, low on the road
    rgb = smoke(rgb, [(1130, 392), (1200, 372), (1330, 350)], 2.6, .20, 11)
    return smoke(rgb, [(700, 600), (800, 585), (920, 545), (1080, 490)], 2.4, .16, 7)


def preview(s, picture):
    """The climb through the red gates towards Mount Fuji, from where the driver sees it."""
    e = eye(s, 3290, 3, 1.5)
    rgb, _ = photo(s, Camera(e, 89, 3, 65, (1444, 1120)), behind(s, picture, 90, 95, 1.25), fine=2)
    save(graded(rgb), 'preview.webp')


def loading(s, picture):
    """The pagoda, Mount Fuji and the bend below them, low across the road. The sun is moved to the
    side the car's light comes from. Its middle stays calm: the game writes the best times there."""
    e = eye(s, 2875, 5, 1.4)
    rgb, _ = photo(s, Camera(e, 85, 7.5, 67, (1920, 1440)), behind(s, picture, 79, 80, 1.2), hide=('/vehicles', '|vehicles'), fine=2, sun=(335, 42))
    horizon = 720 + 960 / np.tan(np.radians(67) / 2) * np.tan(np.radians(7.5))
    save(car_in(graded(rgb), (975, horizon - 14), 880), 'loading.webp')


def tiles(s):
    out = Image.new('RGB', (4 * 184, 184))
    for i, (_, material, (x, y, n)) in enumerate(TILES):
        px = s.pictures[next(m[1] for m in s.materials if m[0] == material)]
        t = Image.fromarray(px[y:y + n, x:x + n, :3])
        # (the roads' pictures run from left to right; on the panel the road goes up)
        out.paste(t.rotate(90).resize((184, 184), Image.LANCZOS), (184 * i, 0))
    save(np.asarray(out) / 255, 'tiles.webp')


if __name__ == '__main__':
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('scene', nargs='?', default=SCENE)
    a.add_argument('--backdrop')
    a.add_argument('--only', choices=('preview', 'loading', 'tiles'))
    a = a.parse_args()
    s = Scene(a.scene)
    fuji = Image.open(a.backdrop).convert('RGB') if a.backdrop else None
    if a.only in (None, 'tiles'):
        tiles(s)
    if a.only in (None, 'preview'):
        preview(s, fuji)
    if a.only == 'loading':
        loading(s, fuji)
