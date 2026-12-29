"""The 30th anniversary's own piece of the title (`logo.spr`): drawn under the game's logo in the attract
mode (`crates/sr-runtime/src/anniversary.rs`). The logo itself stays the one of the player's disc, whatever
the game is called there.

  python assets/anniversary/make.py [<preview.png>]        (numpy, Pillow; the fonts of Windows)

Drawn large, in the look of the logo (thick slanted letters with a side below them), then brought down to
the game's pixels, which are 1.2 times as high as they are wide."""
import os, struct, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
FONTS = os.path.join(os.environ.get('WINDIR', 'C:/Windows'), 'Fonts')
K = 8                       # drawn this many times larger
TALL = 1.2                  # a pixel's height by its width
W, H = 420, 74              # the canvas in square units; the picture is cut out of it
SLANT = 0.24

YELLOW = ((255, 236, 20), (248, 184, 0), (138, 84, 0))      # face above, below, side
RED = ((255, 64, 52), (232, 18, 28), (112, 6, 14))
WHITE = ((255, 255, 255), (222, 226, 236), (92, 96, 112))

def letters(text, size, stretch=1.0, font='ariblk.ttf', gap=0):
    """a mask of the text, slanted, cut to its ink"""
    f = ImageFont.truetype(os.path.join(FONTS, font), int(size * K))
    x, parts = 0, []
    for c in text:
        parts.append((c, x)); x += f.getlength(c) + gap * K
    m = Image.new('L', (int(x) + 40 * K, int(size * 2 * K))); d = ImageDraw.Draw(m)
    for c, at in parts: d.text((20 * K + at, size * .3 * K), c, 255, font=f)
    m = m.resize((int(m.width * stretch), m.height), Image.LANCZOS)
    m = m.transform((m.width + int(m.height * SLANT), m.height), Image.AFFINE, (1, SLANT, -m.height * SLANT, 0, 1, 0), Image.BICUBIC)
    return m.crop(m.getbbox())

def put(canvas, mask, x, y, colours, side=3.0, edge=1.3):
    """letters with a dark edge, a side towards below left, and a face with light on its upper rim"""
    face_up, face_down, dark = colours
    full = Image.new('L', canvas.size); full.paste(mask, (int(x * K), int(y * K)))
    solid = np.array(full); n = int(side * K)
    body = solid.copy()
    for i in range(1, n + 1):
        body = np.maximum(body, np.roll(solid, (i, -i // 2), (0, 1)))
    rim = Image.fromarray(body).filter(ImageFilter.MaxFilter(2 * int(edge * K) + 1))
    canvas.paste((22, 14, 8), (0, 0), rim)
    canvas.paste(dark, (0, 0), Image.fromarray(body))
    a = np.array(full).astype(float) / 255; h = mask.height
    t = np.clip((np.arange(canvas.height) - y * K) / h, 0, 1)[:, None, None]
    face = np.array(face_up) * (1 - t) + np.array(face_down) * t
    face = np.broadcast_to(face, (*a.shape, 3)).copy()
    light = np.clip(a - np.roll(a, (int(.8 * K), int(.5 * K)), (0, 1)), 0, 1)[..., None]
    face = face * (1 - .6 * light) + 255 * .6 * light
    canvas.paste(Image.fromarray(face.astype(np.uint8)), (0, 0), full)

def draw():
    c = Image.new('RGBA', (W * K, H * K))
    class On:                                       # paste that keeps the alpha
        size, height = c.size, c.height
        def paste(self, what, at, mask):
            top = Image.new('RGBA', c.size); src = Image.new('RGBA', c.size, (*what, 255)) if isinstance(what, tuple) else what.convert('RGBA')
            top.paste(src, (0, 0), mask); c.alpha_composite(top)
    on = On()
    big = letters('30', 72, 1.0, gap=-3); put(on, big, 14, 6, YELLOW, 4.5, 1.6)
    x = 14 + big.width / K
    th = letters('TH', 19); put(on, th, x + 2, 7, YELLOW, 2.5, 1.4)
    left = x + 2 + th.width / K + 6
    word = letters('ANNIVERSARY', 30); put(on, word, left, 7, RED, 3, 1.5)
    second = letters('EDITION', 21, gap=11); put(on, second, left + (word.width - second.width) / K / 2 - 9, 38, WHITE, 2.4, 1.4)
    return c

def small(c):
    """in the game's pixels, on or off: 0 is transparent"""
    size = (c.width // K, round(c.height / K / TALL))
    a = np.array(c.convert('RGBa').resize(size, Image.BOX).convert('RGBA'))
    a[..., 3] = np.where(a[..., 3] >= 128, 255, 0); a[a[..., 3] == 0] = 0
    m = Image.fromarray(a); m = m.crop(m.getbbox())
    return m.crop((0, 0, m.width + m.width % 2, m.height))

def spr(m):
    a = np.array(m); q = Image.fromarray(a[..., :3]).quantize(255, dither=Image.Dither.NONE)
    pal = np.zeros((256, 3), int); p = np.array(q.getpalette()).reshape(-1, 3); pal[1:1 + len(p[:255])] = p[:255]
    px = np.where(a[..., 3] > 0, np.array(q).astype(int) + 1, 0).astype(np.uint8)
    rgb565 = (pal[:, 0] >> 3) << 11 | (pal[:, 1] >> 2) << 5 | pal[:, 2] >> 3
    return struct.pack('<3I', 1, 1, px.size) + struct.pack('<6I', 0, 0, m.width, m.height, 0, 0) + rgb565.astype('<u2').tobytes() + px.tobytes()

if __name__ == '__main__':
    big = draw(); m = small(big)
    open(os.path.join(HERE, 'logo.spr'), 'wb').write(spr(m)); print('logo.spr', m.size)
    if len(sys.argv) > 1: m.save(sys.argv[1])
