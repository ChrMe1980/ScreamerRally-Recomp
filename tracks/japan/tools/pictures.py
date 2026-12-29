"""Rally Japan's pictures for the menus, the loading screen and the results, drawn and written in the
game's own formats: tracks/japan/game/menu.spr, game.spr, load_it.bkk, load_en.bkk.

    python tracks/japan/tools/pictures.py [folder for .png copies]

The photographs and the road samples come from tracks/japan/art (photos.py), everything else is
drawn here. Sizes and places are those of the 1997 pictures, measured. The game stretches every
picture upwards by 1.2 when it shows it (400 lines on a 4:3 screen): the photographs are
squeezed to allow for that, the plates are drawn as the game's are, which are not.
"""
import os
import struct
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
ART = os.path.join(HERE, '..', 'art')
GAME = os.path.join(HERE, '..', 'game')
FONT = 'C:/Windows/Fonts/ariblk.ttf'    # Arial Black, made to lean here
CAP = .716                              # its capitals' height, of the font's size

# The plate: black lacquer, gold, the red of a shrine's gate, cherry blossom
LACQUER, GOLD, RED, WHITE, BLOSSOM = (20, 17, 24), (250, 196, 40), (238, 52, 30), (255, 255, 255), (255, 176, 200)
PLATE = (LACQUER, GOLD, RED, WHITE, BLOSSOM)
YELLOW, DULL = (255, 214, 0), (106, 78, 0)      # the panel's words and stars; a star that is not lit


# ------------------------------------------------------------------ drawing, much enlarged
class Sheet:
    """A drawing in units of its own, `k` pixels each, scaled down at the end."""

    def __init__(self, w, h, k):
        self.w, self.h, self.k = w, h, k
        self.im = Image.new('RGBA', (round(w * k), round(h * k)))

    def shape(self, points, colour):
        ImageDraw.Draw(self.im).polygon([(x * self.k, y * self.k) for x, y in points], fill=(*colour, 255))

    def box(self, x0, y0, x1, y1, colour):
        self.shape([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], colour)

    def disc(self, x, y, r, colour):
        t = np.linspace(0, 2 * np.pi, 120)
        self.shape(np.stack([x + r * np.cos(t), y + r * np.sin(t)], -1), colour)

    def paint(self, mask, colour):
        """`mask`: coverage in this sheet's pixels; `colour`: one, or a picture as large."""
        c = Image.new('RGB', self.im.size, colour) if isinstance(colour, tuple) else colour
        self.im.paste(c, (0, 0), mask)

    def pixels(self, w, h):
        """(rgb 0..1, coverage) at the size it is used."""
        a = np.asarray(self.im, np.float32) / 255
        a[..., :3] *= a[..., 3:]
        f = lambda c: np.asarray(Image.fromarray(c).resize((w, h), Image.BOX))
        cov = f(a[..., 3])
        return np.clip(np.stack([f(a[..., i]) for i in range(3)], -1) / np.maximum(cov, 1e-3)[..., None], 0, 1), cov


def lettering(sheet, text, cap, lean, left, right, base, centre=False):
    """Coverage of a leaning text with capitals `cap` high on the line `base`, as wide as from `left` to
    `right` (`centre`: at its own width, in the middle between them)."""
    q = 300
    font = ImageFont.truetype(FONT, q)
    im = Image.new('L', (int(font.getlength(text)) + 2 * q, 2 * q), 0)
    ImageDraw.Draw(im).text((q, q * 3 // 2), text, font=font, fill=255, anchor='ls')
    high = q * CAP
    # leaning makes the top reach further to the right: measure the slanted text
    ys, xs = np.nonzero(np.asarray(im) > 127)
    slanted = xs + (q * 1.5 - ys) * lean
    x0, x1 = slanted.min(), slanted.max()
    ky = high / (cap * sheet.k)
    if centre:
        kx = ky
        left = (left + right) / 2 - (x1 - x0) / kx / sheet.k / 2
    else:
        kx = (x1 - x0) / ((right - left) * sheet.k)
    # sheet pixel -> font pixel
    b = base * sheet.k
    to = (kx, lean * ky, x0 - left * sheet.k * kx - lean * ky * b, 0, ky, q * 1.5 - b * ky)
    return im.transform(sheet.im.size, Image.AFFINE, to, Image.BICUBIC)


def moved(mask, dx, dy):
    out = Image.new('L', mask.size, 0)
    out.paste(mask, (round(dx), round(dy)))
    return out


# ------------------------------------------------------------------ the plate
W, H = 288, 100     # its units: the largest one's pixels


def outline(inset=0.0):
    """The 1997 plates' shape, an arch over a bar, or a line `inset` inside it."""
    t = np.linspace(-1, 1, 161)
    # the arch as measured: flatter than a circle in the middle, steep at its feet
    x, y = 144 + 104 * t, 31 * (1 - (1 - t ** 2) ** .62)
    p = np.array([(0, H), (0, 31), *zip(x, y), (W, 31), (W, H)])
    if not inset:
        return p
    e = np.roll(p, -1, 0) - p
    keep = np.hypot(*e.T) > 1e-6
    p, e = p[keep], e[keep]
    n = np.stack([-e[:, 1], e[:, 0]], -1) / np.hypot(*e.T)[:, None]
    m = n + np.roll(n, 1, 0)
    return p + m * (inset / np.maximum((m * n).sum(1), .35))[:, None]


def gate(s, x, y, h, colour):
    """A torii, its feet at (x, y)."""
    w = h * .62
    top = y - h
    s.shape([(x - w * 1.02, top - h * .05), (x - w * .5, top + h * .03), (x + w * .5, top + h * .03), (x + w * 1.02, top - h * .05),
             (x + w * .92, top + h * .17), (x - w * .92, top + h * .17)], colour)
    s.box(x - w * .76, top + h * .33, x + w * .76, top + h * .46, colour)
    s.box(x - h * .05, top + h * .1, x + h * .05, top + h * .4, colour)
    for k in (-1, 1):
        a, b = x + k * w * .50, x + k * w * .60
        t = h * .085
        s.shape([(a - t, top + h * .1), (a + t, top + h * .1), (b + t, y), (b - t, y)], colour)


def blossom(s, x, y, r, colour, heart):
    for k in range(5):
        a = np.radians(72 * k - 90)
        d, side = np.array([np.cos(a), np.sin(a)]), np.array([-np.sin(a), np.cos(a)])
        petal = [(0, .10), (.30, .30), (.62, .36), (.88, .26), (1.0, .11), (.88, 0)]
        half = [np.array([x, y]) + r * (u * d + v * side) for u, v in petal]
        other = [np.array([x, y]) + r * (u * d - v * side) for u, v in petal]
        s.shape(half + other[::-1], colour)
    s.disc(x, y, r * .20, heart)


def plate(w, h):
    """RALLY JAPAN, `w` x `h` pixels: (rgb, coverage). Its lines never get thinner than a pixel."""
    s = Sheet(W, H, 12)
    px, py = W / w, H / h
    fine = lambda t, p: max(t, 1.15 * p)
    s.shape(outline(), GOLD)
    s.shape(outline(fine(4.2, 1.5 * py)), LACQUER)
    # the flag, 3 : 2, its disc round on the screen (the game stretches by 1.2)
    s.box(122, 13.5, 166, 41, WHITE)
    e = np.linspace(0, 2 * np.pi, 120)
    s.shape(np.stack([144 + 9.6 * np.cos(e), 27.25 + 8.6 * np.sin(e)], -1), (226, 16, 32))
    for k in (-1, 1):
        gate(s, 144 + k * 42.5, 41, 22, RED)
        blossom(s, 144 + k * 74, 33, 9.6, BLOSSOM, (214, 40, 84))
    t = fine(2.2, py)
    s.box(15, 49.4 - t / 2, 273, 49.4 + t / 2, RED)
    s.box(15, 83.4 - t / 2, 273, 83.4 + t / 2, RED)
    s.paint(lettering(s, 'RALLY JAPAN', 21.5, .30, 18, 270, 77.6), WHITE)
    return s.pixels(w, h)


def unlit(rgb):
    """Its grey version in the list: 0.8 of its brightness, as the game's (the darkest a little lighter,
    so that the plate still stands out)."""
    g = rgb @ np.array([.30, .59, .11])
    return np.repeat((.045 + .765 * g)[..., None], 3, -1)


# ------------------------------------------------------------------ the preview and the panel
def picture(name, w, h):
    return np.asarray(Image.open(os.path.join(ART, name)).convert('RGB').resize((w, h), Image.LANCZOS), np.float32) / 255


def crisp(rgb, much=.35):
    im = Image.fromarray((np.clip(rgb, 0, 1) * 255 + .5).astype(np.uint8))
    return np.asarray(im.filter(ImageFilter.UnsharpMask(.8, int(much * 100), 0)), np.float32) / 255


def preview():
    """376 x 243: the photograph with the list's white and dark frame."""
    out = np.ones((243, 376, 3), np.float32)
    out[3:240, 5:372] = 8 / 255
    out[5:238, 8:369] = crisp(picture('preview.webp', 361, 233))
    return out, np.ones((243, 376), np.float32)


def star(s, x, y, r, colour):
    """Leaning, with its shadow."""
    a = np.radians(np.arange(10) * 36 - 90)
    rr = np.where(np.arange(10) % 2, .42, 1) * r
    p = np.stack([rr * np.cos(a), rr * np.sin(a)], -1)
    tilt = np.radians(8)
    p = p @ np.array([[np.cos(tilt), np.sin(tilt)], [-np.sin(tilt), np.cos(tilt)]])
    s.shape(p + (x + 3, y + 3), (0, 0, 0))
    s.shape(p + (x, y), colour)


def panel(words, stars=3):
    """186 x 400, the pages of the time attack and of the championship's next race: the plate over a
    red bar, the road's four surfaces, the difficulty."""
    w, h = 186, 400
    s = Sheet(w, h, 6)
    ground, difficulty = words
    tiles = Image.open(os.path.join(ART, 'tiles.webp')).convert('RGB')
    n = tiles.height
    for i, (x, y) in enumerate(((34, 169), (104, 169), (34, 237), (104, 237))):
        s.box(x + 3, y + 3, x + 50, y + 50, (0, 0, 0))
        s.box(x, y, x + 47, y + 47, (0, 0, 0))
        t = tiles.crop((i * n, 0, i * n + n, n)).resize((45 * 6, 45 * 6), Image.LANCZOS)
        s.im.paste(t, ((x + 1) * 6, (y + 1) * 6))
    for text, base in ((ground, 152), (difficulty, 326)):
        m = lettering(s, text, 19.2, .30, 12, 174, base, centre=True)
        s.paint(moved(m, 18, 18), (0, 0, 0))
        s.paint(m, YELLOW)
    for i in range(3):
        star(s, 56 + 37 * i, 360, 14.5, YELLOW if i < stars else DULL)
    rgb, cov = s.pixels(w, h)
    # the bar, as measured: the page's night blue above the plate, then dark red to pure red
    y = np.arange(h)
    bar = np.stack([np.interp(y, (0, 70, 71, 391), v) for v in ((32, 32, 92, 255), (32, 32, 26, 8), (49, 49, 36, 8))], -1) / 255
    bar = np.repeat(bar[:, None], w, 1)
    bar[:, 10] *= .82
    rgb = bar * (1 - cov[..., None]) + rgb * cov[..., None]
    on = np.zeros((h, w), np.float32)
    on[:, 10:176] = 1
    p, c = plate(186, 64)
    m = c >= .5
    rgb[39:103][m], on[39:103][m] = p[m], 1
    return rgb, on


# ------------------------------------------------------------------ the loading screen
def loading(word):
    """640 x 400: the photograph, the plate with its soft shadow, the red band with the word."""
    w, h = 640, 400
    rgb = crisp(picture('loading.webp', w, h))
    x0, y0 = 11, 7
    p, c = plate(288, 83)
    shadow = np.zeros((h, w), np.float32)
    shadow[y0 + 6:y0 + 89, x0 + 7:x0 + 295] = c
    shadow = np.asarray(Image.fromarray((shadow * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(3.5)), np.float32)[..., None] / 255
    rgb = rgb * (1 - .72 * shadow)
    c = c[..., None]
    rgb[y0:y0 + 83, x0:x0 + 288] = rgb[y0:y0 + 83, x0:x0 + 288] * (1 - c) + p * c
    # the band: from the left edge, gone before the car's rear wheel (at 329)
    band = np.zeros((h, w), np.float32)
    x = np.arange(w)
    band[326:388] = .97 * np.interp(x, (0, 150, 335), (1, .93, 0)) ** 1.15
    band = band[..., None]
    rgb = rgb * (1 - band) + np.array([206, 38, 22]) / 255 * band
    s = Sheet(w, 62, 5)
    end = {'Caricando...': 320, 'Loading...': 274}[word]
    m = lettering(s, word, 36.5, .42, 9, end, 47.5)
    side = Image.new('L', m.size, 0)
    for i in range(int(2.6 * s.k)):     # its thickness, to the right and down
        side.paste(255, (0, 0), moved(m, .55 * i, i))
    s.paint(side, (150, 128, 0))
    fade = np.interp(np.arange(s.im.width), (0, end * s.k), (0, 1))[None, :, None]
    face = np.array([255, 238, 74]) * (1 - fade) + np.array([228, 206, 0]) * fade
    s.paint(m, Image.fromarray(np.repeat(face, s.im.height, 0).astype(np.uint8)))
    t, c = s.pixels(w, 62)
    c = c[..., None]
    rgb[326:388] = rgb[326:388] * (1 - c) + t * c
    return rgb


# ------------------------------------------------------------------ the game's formats
def rgb565(pal):
    p = np.asarray(pal, int)
    return (np.clip((p[:, 0] + 4) // 8, 0, 31) << 11) | (np.clip((p[:, 1] + 2) // 4, 0, 63) << 5) | np.clip((p[:, 2] + 4) // 8, 0, 31)


def shown(v):
    """The colours the game makes of its 16-bit ones."""
    r, g, b = v >> 11, v >> 5 & 63, v & 31
    return np.stack([r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2], -1).astype(np.uint8)


def indexed(rgb, mask, colours, dither):
    """A palette of 16-bit colours and each pixel's number in it. `mask`: the pixels that count.
    The plate's own colours are always in it."""
    u8 = (np.clip(rgb, 0, 1) * 255 + .5).astype(np.uint8)
    q = Image.fromarray(u8[mask].reshape(1, -1, 3)).quantize(colours - len(PLATE), Image.Quantize.MEDIANCUT, kmeans=3, dither=Image.Dither.NONE)
    pal = np.unique(rgb565(np.concatenate([np.array(q.getpalette()).reshape(-1, 3), PLATE])))
    lookup = Image.new('P', (1, 1))
    c = shown(pal)
    lookup.putpalette(np.concatenate([c, np.repeat(c[-1:], 256 - len(c), 0)]).tobytes())
    how = Image.Dither.FLOYDSTEINBERG if dither else Image.Dither.NONE
    # (what lies outside the mask would spread into it)
    clean = np.where(mask[..., None], u8, u8[mask].mean(0).astype(np.uint8))
    idx = np.asarray(Image.fromarray(clean).quantize(palette=lookup, dither=how))
    return pal, np.minimum(idx, len(pal) - 1)


def spr(items, path):
    """[(rgb, coverage, dither)] -> a .SPR: {sprites, palettes, bytes of pixels}, records of 24 bytes
    {x, y, width, height, first pixel, palette}, palettes of 256 RGB565 colours, 8-bit pixels.
    Number 0 is clear; it is blue in the game's files."""
    records, palettes, pixels = b'', b'', b''
    for k, (rgb, cov, dither) in enumerate(items):
        mask = cov >= .5
        pal, idx = indexed(rgb, mask, 255, dither)
        table = np.zeros(256, '<u2')
        table[0] = 0x1f
        table[1:len(pal) + 1] = pal
        h, w = mask.shape
        records += struct.pack('<6i', 0, 0, w, h, len(pixels), k)
        palettes += table.tobytes()
        pixels += np.where(mask, idx.astype(int) + 1, 0).astype(np.uint8).tobytes()
    open(path, 'wb').write(struct.pack('<3I', len(items), len(items), len(pixels)) + records + palettes + pixels)


def bkk(rgb, path):
    """A .BKK: 'VK56', colours, width, height, bytes of pixels, 0 (the palette is in the file), 256
    RGB565 colours, 8-bit pixels."""
    h, w = rgb.shape[:2]
    pal, idx = indexed(rgb, np.ones((h, w), bool), 256, True)
    table = np.zeros(256, '<u2')
    table[:len(pal)] = pal
    open(path, 'wb').write(struct.pack('<4s5I', b'VK56', 256, w, h, w * h, 0) + table.tobytes() + idx.astype(np.uint8).tobytes())


def main():
    os.makedirs(GAME, exist_ok=True)
    small, cov = plate(149, 51)
    menu = [('plate', small, cov, False), ('plate_grey', unlit(small), cov, False), ('preview', *preview(), True),
            ('league', *plate(186, 64), False), ('panel_it', *panel(('Terreno', 'Difficolt\u00e0')), True), ('panel_en', *panel(('Terrain', 'Difficulty')), True)]
    title = [('title', *plate(288, 100), False)]
    screens = [('load_it', loading('Caricando...')), ('load_en', loading('Loading...'))]
    spr([m[1:] for m in menu], os.path.join(GAME, 'menu.spr'))
    spr([m[1:] for m in title], os.path.join(GAME, 'game.spr'))
    for name, rgb in screens:
        bkk(rgb, os.path.join(GAME, name + '.bkk'))
    if len(sys.argv) > 1:
        os.makedirs(sys.argv[1], exist_ok=True)
        for name, rgb, *_ in menu + title + screens:
            Image.fromarray((np.clip(rgb, 0, 1) * 255 + .5).astype(np.uint8)).save(os.path.join(sys.argv[1], name + '.png'))


if __name__ == '__main__':
    main()
