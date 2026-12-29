"""Contact sheet of a folder of finished textures.   python sheet.py <folder> <out.png>"""
import os
import sys

from PIL import Image, ImageDraw

S, W = 4, 1640
x = y = h = 0
place = []
for f in sorted(os.listdir(sys.argv[1])):
    if f.endswith('.png'):
        im = Image.open(os.path.join(sys.argv[1], f)).convert('RGBA')
        im = im.resize((im.width * S, im.height * S), Image.NEAREST)
        if x + im.width > W:
            x, y, h = 0, y + h + 18, 0
        place.append((f, im, x, y))
        x += max(im.width, 90) + 8
        h = max(h, im.height)
o = Image.new('RGB', (W, y + h + 18), (110, 60, 120))
d = ImageDraw.Draw(o)
for f, im, x, y in place:
    o.paste(im, (x, y + 14), im)
    d.text((x, y), f, fill=(255, 255, 0))
o.save(sys.argv[2])
