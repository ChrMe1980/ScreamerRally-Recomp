"""Wireframe of a car's level over its picture: polygon edges by material kind.

    python cars/tools/wire.py <folder> <name> <out.png> [level]
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from render import Camera, Scene, load_car, part_matrix  # noqa: E402
import struct  # noqa: E402

COL = {0x10: (255, 255, 0), 0x40: (0, 255, 0), 0x80: (255, 0, 255), 0xA0: (0, 220, 255), 0x100: (255, 120, 0), 0x120: (255, 0, 0)}


def wire(car, cam, level=0, only=None, ss=1):
    s = Scene(cam, ss=1)
    s.ground()
    s.car(car, level=level, only=only)
    s.img *= 0.55
    im = s.picture()
    d = ImageDraw.Draw(im)
    md = car.model
    f = cam.f
    W, H = cam.size
    for sl in range(13):
        i = md.levels[level][sl]
        if i is None or (only is not None and sl not in only):
            continue
        p = md.parts[i]
        off = np.array(struct.unpack_from('<7i', md.placements[md.parts[md.levels[0][sl]].placement], 0)[4:7], float)
        R = part_matrix(p, (0, 0, 0))
        world = np.array(p.verts, float) @ R.T + off
        v = s.view(world)
        for q in p.polys:
            if (world[q.verts[0]] - cam.eye) @ (np.array(q.normal, float) @ np.linalg.inv(R)) < 0:
                continue
            pts = [(W / 2 - v[k][0] * f / -v[k][2], H / 2 - v[k][1] * f / -v[k][2]) for k in q.verts]
            c = COL[car.mats[q.material // 32].type]
            d.line(pts + [pts[0]], fill=c, width=1)
    return im


def main():
    car = load_car(sys.argv[1], sys.argv[2])
    L = int(sys.argv[4]) if len(sys.argv) > 4 else 0
    W, H = 900, 520
    views = [((5200, 260, 0), 17), ((1500, 700, -1700), 40), ((-1500, 700, 1700), 40), ((1, 5200, 0), 17)]
    out = Image.new('RGB', (2 * W, 2 * H))
    for k, (eye, fov) in enumerate(views):
        out.paste(wire(car, Camera(eye, (0, 190, 0), fov, (W, H)), L), ((k % 2) * W, (k // 2) * H))
    out.save(sys.argv[3])


if __name__ == '__main__':
    main()
