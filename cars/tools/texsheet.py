"""Contact sheet of a car's textures, every distinct frame, named by material and frame.

    python cars/tools/texsheet.py <folder> <car number> <out.png>
"""
import os
import sys

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from carinfo import TYPES, load  # noqa: E402


def rgb565(c):
    r, g, b = c >> 11, (c >> 5) & 63, c & 31
    return (r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2)


def picture(mat, frame, pals):
    """RGBA picture of one frame, transparent where the game does not draw it."""
    pal = pals[mat.palette // 0x200]
    im = Image.new('RGBA', (mat.width, mat.height))
    px = im.load()
    key = rgb565(pal[0])
    for y, row in enumerate(mat.frames[frame]):
        for x, i in enumerate(row):
            c = rgb565(pal[i])
            a = 255
            if mat.type == 0x40 and c == key:
                a = 0
            if mat.type == 0x100:
                a = 0 if i == 0 else 102 if i >= 0xF0 else 255
            if mat.type == 0x120:
                c, a = ((255, 255, 255), (i & 15) * 17) if 0x30 <= i < 0x60 else (c, 0 if i == 0 else 255)
            px[x, y] = c + (a,)
    return im


def main():
    folder, n, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    _, mats, (pals, _) = load(folder, n)
    cells = []
    for k, m in enumerate(mats):
        seen = {}
        for f, key in enumerate(m.frame_keys or []):
            seen.setdefault(key, f)
        for key, f in seen.items():
            cells.append(('%d %s %dx%d f%d' % (k, TYPES.get(m.type, hex(m.type)), m.width, m.height, f), picture(m, f, pals)))
    S = 3
    x = y = h = 0
    W = 1600
    place = []
    for t, im in cells:
        w = max(im.width * S, 150) + 8
        if x + w > W:
            x, y, h = 0, y + h + 22, 0
        place.append((x, y))
        x += w
        h = max(h, im.height * S)
    sheet = Image.new('RGB', (W, y + h + 22), (90, 60, 110))
    d = ImageDraw.Draw(sheet)
    for (t, im), (x, y) in zip(cells, place):
        big = im.resize((im.width * S, im.height * S), Image.NEAREST)
        sheet.paste(big, (x, y + 14), big)
        d.text((x, y), t, fill=(255, 255, 0))
    sheet.save(out)


if __name__ == '__main__':
    main()
