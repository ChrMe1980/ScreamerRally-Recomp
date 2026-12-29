"""What the original cars are made of: prints every part, level, material and texture of the
cars extracted with `srtool dat` (docs/re/cars.md).

    python cars/tools/carinfo.py <folder with AUTO1.3DX, AUTO1.MLB, AUTO1.HIC ...> [car ...]
"""
import os
import struct
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import srgfx  # noqa: E402

TYPES = {0x10: 'opaque', 0x40: 'keyed', 0x80: 'flat', 0xA0: 'mirror', 0x100: 'alpha', 0x120: 'decal'}


def load(folder, n):
    rd = lambda e: open(os.path.join(folder, 'AUTO%d.%s' % (n, e)), 'rb').read()
    return srgfx.parse_model(rd('3DX'), 0), srgfx.parse_mlb(rd('MLB')), srgfx.parse_hic(rd('HIC'))


def main():
    folder = sys.argv[1]
    cars = [int(a) for a in sys.argv[2:]] or [1, 2, 3, 4, 5]
    for n in cars:
        md, mats, (pals, count) = load(folder, n)
        print('=== AUTO%d  radius %d parts %d sort %d  palettes %d (count %d)' % (n, md.radius, md.nparts, md.sort_bias, len(pals), count))
        for k, m in enumerate(mats):
            kinds = sorted(set(m.frame_keys or []))
            seq = ''
            if m.frame_keys:
                idx = [kinds.index(x) for x in m.frame_keys]
                seq = ''.join('%x' % i for i in idx)
            print('  mat %2d type %03x %-6s %3dx%-3d pal %2d frames %d (%d distinct) word1 %02x %s' % (
                k, m.type, TYPES.get(m.type, '?'), m.width, m.height, m.palette // 0x200, len(m.frames), len(kinds), m.word1, seq))
        for L in range(3):
            tot = 0
            for s in range(13):
                i = md.levels[L][s]
                if i is None:
                    continue
                p = md.parts[i]
                lo = [min(v[a] for v in p.verts) for a in range(3)]
                hi = [max(v[a] for v in p.verts) for a in range(3)]
                types = Counter(TYPES.get(mats[q.material // 32].type, '?') for q in p.polys)
                tri = sum(len(q.verts) - 2 for q in p.polys)
                tot += tri
                pl = md.placements[p.placement]
                plv = struct.unpack_from('<7i', pl, 0)
                print('  L%d slot %2d part %2d %-10s poly %3d tri %3d vert %3d nrm %s flags %04x r %d c %s box %s..%s place %s %s' % (
                    L, s, i, p.name.decode('latin-1'), len(p.polys), tri, len(p.verts), p.normals and p.normals[0], p.flags, p.radius, p.centre, lo, hi, plv[1:], dict(types)))
            print('  L%d total triangles %d' % (L, tot))


if __name__ == '__main__':
    main()
