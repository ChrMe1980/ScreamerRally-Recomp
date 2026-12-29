"""Screamer Rally (3dfx build) track graphics files: readers AND writers.

Reference implementation for the Rust track generator. Layouts and the loader addresses are
in docs/re/track/gfx.md. Everything here is plain Python 3 + struct (numpy not needed).

    archive:  read_archive(path) -> [(name, bytes)]        write_archive(path, [(name, bytes)])
    MMP:      parse_mmp(bytes) -> Grid                     write_mmp(Grid, layout=...) -> bytes
    UNR/3DX:  parse_unr(bytes) -> [Model]                  write_unr([Model], layout=...) -> bytes
              parse_model(bytes, off) -> Model             write_model(Model, layout=...) -> bytes
    MLB:      parse_mlb(bytes) -> [Material]               write_mlb([Material]) -> bytes
    HIC:      parse_hic(bytes) -> [palette (256 u16)]      write_hic([palette]) -> bytes
"""
import struct

# ---------------------------------------------------------------- archives (.DAT)
NAME_KEY = 0x3A


def lzw_decode(inp, size):
    CLEAR, END, FIRST, LIMIT = 0x100, 0x101, 0x102, 4096
    out = bytearray()
    prefix = [0] * LIMIT
    suffix = [0] * LIMIT
    width, nxt, old, first = 9, FIRST, None, 0
    buf, nbits, pos, n = 0, 0, 0, len(inp)
    while len(out) < size:
        while nbits < width:
            if pos >= n:
                raise ValueError('compressed data ends early')
            buf |= inp[pos] << nbits
            pos += 1
            nbits += 8
        code = buf & ((1 << width) - 1)
        buf >>= width
        nbits -= width
        if code == END:
            break
        if code == CLEAR:
            width, nxt, old = 9, FIRST, None
            continue
        if old is None:
            first = code
            out.append(code)
            old = code
            continue
        c = code
        stack = []
        if c >= nxt:
            stack.append(first)
            c = old
        while c > 0xFF:
            stack.append(suffix[c])
            c = prefix[c]
        first = c
        stack.append(c)
        out.extend(reversed(stack))
        if nxt < LIMIT:
            prefix[nxt] = old
            suffix[nxt] = first
            nxt += 1
        if nxt >= (1 << width) and width < 12:
            width += 1
        old = code
    return bytes(out[:size])


def read_archive(path):
    """[(name, data)] in directory order (LZW entries decompressed)."""
    d = open(path, 'rb').read()
    dsize = struct.unpack('<I', d[-4:])[0]
    dirb = d[-4 - dsize:-4]
    out = []
    for i in range(0, len(dirb) - 31, 32):
        raw = dirb[i:i + 16]
        name = bytearray()
        for c in raw:
            c ^= NAME_KEY
            if c == 0:
                break
            name.append(c)
        if not name:
            break
        off, stored, size, flags = struct.unpack_from('<4I', dirb, i + 16)
        data = d[off:off + stored]
        if flags & 2:
            data = lzw_decode(data, size)
        out.append((name.decode('latin-1'), data))
    return out


def write_archive(path, entries, align=1):
    """Uncompressed archive (flags 0): data from offset 0, then the directory (32-byte
    records, name XOR 3Ah up to and including its NUL, zeros after; offset, stored size,
    size, flags), an empty record (name byte 0 = 3Ah) and the directory's size."""
    body = bytearray()
    recs = bytearray()
    for name, data in entries:
        nb = name.encode('latin-1')
        if not 1 <= len(nb) <= 15:
            raise ValueError('entry name must be 1..15 characters: %r' % name)
        while len(body) % align:
            body.append(0)
        off = len(body)
        body += data
        r = bytearray(16)
        for k, c in enumerate(nb + b'\0'):
            r[k] = c ^ NAME_KEY
        recs += r + struct.pack('<4I', off, len(data), len(data), 0)
    end = bytearray(32)
    end[0] = NAME_KEY
    recs += end
    with open(path, 'wb') as f:
        f.write(body + recs + struct.pack('<I', len(recs)))


# ---------------------------------------------------------------- MMP (the grid)
OBJ = 0x40              # object record size
REC2 = 12               # cell +08h records
REC3 = 0x1C             # cell +0Ch records


class Cell:
    """lists[0] / lists[1]: object records (raw 40h bytes each); rec2 / rec3: raw records of
    the +08h / +0Ch blocks; vis: visible cells (row << 16 | col)."""

    def __init__(self):
        self.lists = [[], []]
        self.rec2 = []
        self.rec3 = []
        self.vis = []


def parse_mmp(b):
    """{(row, col): Cell}"""
    i32 = lambda o: struct.unpack_from('<i', b, o)[0]
    grid = {}
    for r in range(256):
        ro = i32(4 * r)
        if ro == -1:
            continue
        for c in range(256):
            co = i32(ro + 4 * c)
            if co == -1:
                continue
            p = [i32(co + 4 * k) for k in range(5)]
            n = [i32(co + 0x14 + 4 * k) for k in range(5)]
            cell = Cell()
            for k in (0, 1):
                cell.lists[k] = [b[p[k] + OBJ * j:p[k] + OBJ * (j + 1)] for j in range(n[k])]
            cell.rec2 = [b[p[2] + REC2 * j:p[2] + REC2 * (j + 1)] for j in range(n[2])]
            cell.rec3 = [b[p[3] + REC3 * j:p[3] + REC3 * (j + 1)] for j in range(n[3])]
            cell.vis = [i32(p[4] + 4 * j) for j in range(n[4])]
            grid[(r, c)] = cell
    return grid


def write_mmp(grid, layout='original'):
    """layout 'original': row table, then per row (ascending) its 256 cell pointers followed
    by its cells (ascending column), each cell's 28h header followed by its blocks in the
    order +00, +04, +08, +0C, +10 (what the 1997 files do; lists 0 and 1 always get a
    pointer, the other blocks 0 when empty).
    layout 'shuffled': a different but equally valid layout (cells in reverse order, all
    headers first, blocks in reverse order and spread out, row tables at the end, 4-byte
    padding between blocks) - to prove that only the offsets matter."""
    out = bytearray(1024)
    rows = {}
    for (r, c) in grid:
        rows.setdefault(r, []).append(c)

    def put(data, pad=0):
        out.extend(bytes(pad))
        o = len(out)
        out.extend(data)
        return o

    def blocks(cell):
        return [b''.join(cell.lists[0]), b''.join(cell.lists[1]), b''.join(cell.rec2),
                b''.join(cell.rec3), b''.join(struct.pack('<i', v) for v in cell.vis)]

    def counts(cell):
        return [len(cell.lists[0]), len(cell.lists[1]), len(cell.rec2), len(cell.rec3), len(cell.vis)]

    rowoff = {}
    celloff = {}
    if layout == 'original':
        for r in sorted(rows):
            rowoff[r] = put(bytes(1024))
            for c in sorted(rows[r]):
                cell = grid[(r, c)]
                h = put(bytes(0x28))
                celloff[(r, c)] = h
                ptr = []
                for k, data in enumerate(blocks(cell)):
                    if k < 2 or data:
                        ptr.append(put(data))
                    else:
                        ptr.append(0)
                struct.pack_into('<10i', out, h, *(ptr + counts(cell)))
    elif layout == 'shuffled':
        keys = sorted(grid, reverse=True)
        for key in keys:
            celloff[key] = put(bytes(0x28), pad=4)
        for key in keys:
            cell = grid[key]
            data = blocks(cell)
            ptr = [0] * 5
            for k in (4, 3, 2, 1, 0):
                if data[k] or k < 2:
                    ptr[k] = put(data[k], pad=4)
            struct.pack_into('<10i', out, celloff[key], *(ptr + counts(cell)))
        for r in sorted(rows, reverse=True):
            rowoff[r] = put(bytes(1024), pad=4)
    else:
        raise ValueError(layout)
    for r in range(256):
        struct.pack_into('<i', out, 4 * r, rowoff.get(r, -1))
    for r, ro in rowoff.items():
        for c in range(256):
            struct.pack_into('<i', out, ro + 4 * c, celloff.get((r, c), -1))
    return bytes(out)


def make_object(model, flags=0, pos=(0, 0, 0), angles=(0, 0, 0), anim=-1, f3c=0):
    """A 40h-byte cell object as the 1997 files have it (+20h = -1: the texture animation
    follows the global clock; +24h..+38h zero)."""
    o = bytearray(OBJ)
    struct.pack_into('<2i3i3i i', o, 0, model, flags, *pos, *angles, anim)
    struct.pack_into('<i', o, 0x3C, f3c)
    return bytes(o)


# ---------------------------------------------------------------- UNR / 3DX (models)
class Polygon:
    __slots__ = ('f00', 'colour', 'material', 'verts', 'f12', 'normal', 'f20')

    def __init__(self, material, verts, normal, colour=0, f20=0, f00=0, f12=0):
        self.material = material      # byte offset into the material directory (20h x index)
        self.verts = list(verts)      # vertex indices (3 or 4), visible side clockwise on screen
        self.normal = tuple(normal)   # Q14, pointing AWAY from the visible side
        self.colour = colour          # RGB565, flat polygons (mode 2) only
        self.f20 = f20                # near-test margin (see gfx.md)
        self.f00 = f00
        self.f12 = f12


class Part:
    def __init__(self):
        self.radius = 0
        self.centre = (0, 0, 0)
        self.f0a = 0
        self.flags = 0x200
        self.verts = []               # (x, y, z) int16
        self.uvs = []                 # (u, v, w) int16, w = 0
        self.normals = None           # None, or (count, raw bytes) of the +20h list
        self.polys = []               # [Polygon]
        self.orders = [[] for _ in range(16)]   # polygon indices per viewing sector
        self.name = b''
        self.name_raw = None          # 16 raw bytes (keeps bytes after the NUL)
        self.placement = None         # index into Model.placements


class Model:
    def __init__(self):
        self.radius = 0
        self.f04 = self.f08 = self.f0c = 0
        self.anim = -1
        self.levels = [[None] * 13 for _ in range(3)]   # part index or None
        self.nparts = 1
        self.fb4 = 0
        self.fb8 = 0
        self.fbc = -1
        self.fc0 = 0
        self.sort_bias = 0            # dword +C4h (the engine uses its low word)
        self.parts = []               # [Part]
        self.placements = []          # raw bytes of placement records (28h each + frames)


def parse_model(b, m):
    """Model at absolute offset m of b (offsets inside are relative to m)."""
    i32 = lambda o: struct.unpack_from('<i', b, o)[0]
    i16 = lambda o: struct.unpack_from('<h', b, o)[0]
    md = Model()
    md.radius, md.f04, md.f08, md.f0c, md.anim, md.nparts = struct.unpack_from('<6i', b, m)
    md.fb4, md.fb8, md.fbc, md.fc0, md.sort_bias = struct.unpack_from('<5i', b, m + 0xB4)
    partidx = {}
    plcidx = {}
    for L in range(3):
        for s in range(13):
            po = i32(m + 0x18 + 0x34 * L + 4 * s)
            if not po:
                continue
            if po not in partidx:
                partidx[po] = len(md.parts)
                md.parts.append(parse_part(b, m, m + po, plcidx, md))
            md.levels[L][s] = partidx[po]
    return md


def parse_part(b, m, p, plcidx, md):
    i32 = lambda o: struct.unpack_from('<i', b, o)[0]
    i16 = lambda o: struct.unpack_from('<h', b, o)[0]
    u16 = lambda o: struct.unpack_from('<H', b, o)[0]
    pt = Part()
    pt.radius = i32(p)
    pt.centre = struct.unpack_from('<3h', b, p + 4)
    pt.f0a = u16(p + 0xA)
    plo = i32(p + 0xC)
    nv = i32(p + 0x10)
    pt.flags = i32(p + 0x18)
    vl = m + i32(p + 0x1C)
    nl = i32(p + 0x20)
    tl = m + i32(p + 0x24)
    pt.verts = [struct.unpack_from('<3h', b, vl + 6 * k) for k in range(nv)]
    assert i16(vl + 6 * nv) == 0x7FFF
    pt.uvs = [struct.unpack_from('<3h', b, tl + 6 * k) for k in range(nv)]
    if nl != -1:
        cnt = i32(m + nl)
        pt.normals = (cnt, b[m + nl + 4:m + nl + 4 + 12 * cnt])
    raw_orders = []
    offs = set()
    for o in range(16):
        q = p + i32(p + 0x28 + 4 * o)
        lst = []
        while i16(q) > 0:
            lst.append(i16(q))
            q += 2
        raw_orders.append(lst)
        offs.update(lst)
    order = sorted(offs)
    index = {x: k for k, x in enumerate(order)}
    for x in order:
        r = p + x
        f00, colour, mat, n = struct.unpack_from('<HHhH', b, r)
        vo = struct.unpack_from('<%dH' % (n + 1), b, r + 8)
        assert vo[n] == vo[0] and all(v % 6 == 0 for v in vo)
        f12 = u16(r + 0x12)
        nrm = struct.unpack_from('<3i', b, r + 0x14)
        f20 = i32(r + 0x20)
        pt.polys.append(Polygon(mat, [v // 6 for v in vo[:n]], nrm, colour, f20, f00, f12))
    pt.orders = [[index[x] for x in lst] for lst in raw_orders]
    pt.name_raw = b[p + 0x68:p + 0x78]
    pt.name = pt.name_raw.split(b'\0')[0]
    if plo not in plcidx:
        plcidx[plo] = len(md.placements)
        if plo == 0:
            md.placements.append(None)
        else:
            md.placements.append(b[m + plo:m + plo + 0x28])
    pt.placement = plcidx[plo]
    return pt


def parse_unr(b):
    size, count = struct.unpack_from('<2I', b, 0)
    offs = struct.unpack_from('<%dI' % count, b, 8)
    base = 8 + 4 * count
    return [parse_model(b, base + o) for o in offs]


def _poly_bytes(pg):
    n = len(pg.verts)
    if not 3 <= n <= 4:
        raise ValueError('polygons have 3 or 4 vertices')
    r = bytearray(0x24)
    vo = [6 * v for v in pg.verts] + [6 * pg.verts[0]]
    struct.pack_into('<HHhH', r, 0, pg.f00, pg.colour, pg.material, n)
    struct.pack_into('<%dH' % (n + 1), r, 8, *vo)
    struct.pack_into('<H', r, 0x12, pg.f12)
    struct.pack_into('<3i i', r, 0x14, *pg.normal, pg.f20)
    return bytes(r)


def write_model(md, layout='original'):
    """One model, offsets relative to its start (a UNR entry or a whole .3DX file).
    'original': header C8h, then per part (in part order): part data 78h, its polygons,
    a zero 24h record, vertex list (+ 7FFFh x3 + 8 zero bytes), texture coordinates
    (+ FFFFh x3), 16 orders (each ending with FFFFh), and the placement records after the
    first part that uses them - the 1997 converter's layout.
    'shuffled': vertex lists, texture-coordinate tables, normal lists and placement records
    of every part first (in reverse part order), then per part (reverse) part data, polygons
    and orders, with 4 or 8 bytes of padding between items - only the offsets matter."""
    out = bytearray(0xC8)
    nparts = len(md.parts)
    poff = [0] * nparts
    vloff = [0] * nparts
    tloff = [0] * nparts
    nloff = [-1] * nparts
    ordoff = [None] * nparts
    plcoff = [None] * len(md.placements)

    def align(n=4):
        while len(out) % n:
            out.append(0)

    def emit_vtx(i):
        pt = md.parts[i]
        vloff[i] = len(out)
        for v in pt.verts:
            out.extend(struct.pack('<3h', *v))
        out.extend(struct.pack('<3h', 0x7FFF, 0x7FFF, 0x7FFF) + bytes(8))

    def emit_uv(i):
        pt = md.parts[i]
        tloff[i] = len(out)
        for t in pt.uvs:
            out.extend(struct.pack('<3h', *t))
        out.extend(b'\xff' * 6)

    def emit_normals(i):
        pt = md.parts[i]
        if pt.normals is not None:
            align()
            nloff[i] = len(out)
            out.extend(struct.pack('<i', pt.normals[0]) + pt.normals[1])

    def emit_plc(i):
        k = md.parts[i].placement
        if md.placements[k] is not None and plcoff[k] is None:
            align()
            plcoff[k] = len(out)
            out.extend(md.placements[k])

    def emit_part(i, pad):
        pt = md.parts[i]
        out.extend(bytes(pad))
        align()
        poff[i] = len(out)
        out.extend(bytes(0x78))
        for pg in pt.polys:
            out.extend(_poly_bytes(pg))
        out.extend(bytes(0x24))
        if poff[i] + 0x78 + 0x24 * len(pt.polys) > poff[i] + 0x7FFF:
            raise ValueError('polygons must lie within 32 KB after their part data')

    def emit_orders(i, share):
        pt = md.parts[i]
        align(2)
        ordoff[i] = []
        cache = {}
        for lst in pt.orders:
            key = tuple(lst)
            if share and key in cache:
                ordoff[i].append(cache[key])
                continue
            o = len(out)
            for k in lst:
                out.extend(struct.pack('<h', 0x78 + 0x24 * k))
            out.extend(struct.pack('<h', -1))
            cache[key] = o
            ordoff[i].append(o)

    if layout == 'original':
        for i in range(nparts):
            emit_part(i, 0)
            emit_vtx(i)
            emit_uv(i)
            emit_normals(i)
            emit_orders(i, False)
            emit_plc(i)
        align()
    elif layout == 'shuffled':
        for i in reversed(range(nparts)):
            out.extend(bytes(8))
            emit_plc(i)
            emit_uv(i)
            align()
            emit_vtx(i)
            emit_normals(i)
        for i in reversed(range(nparts)):
            emit_part(i, 8)
            emit_orders(i, True)
        align()
    else:
        raise ValueError(layout)

    # model header
    struct.pack_into('<6i', out, 0, md.radius, md.f04, md.f08, md.f0c, md.anim, md.nparts)
    for L in range(3):
        for s in range(13):
            k = md.levels[L][s]
            struct.pack_into('<i', out, 0x18 + 0x34 * L + 4 * s, poff[k] if k is not None else 0)
    struct.pack_into('<5i', out, 0xB4, md.fb4, md.fb8, md.fbc, md.fc0, md.sort_bias)
    # part data
    for i, pt in enumerate(md.parts):
        p = poff[i]
        plc = plcoff[pt.placement] if md.placements[pt.placement] is not None else 0
        struct.pack_into('<i3hH i i i i i i i', out, p, pt.radius, *pt.centre, pt.f0a, plc,
                         len(pt.verts), len(pt.polys), pt.flags, vloff[i], nloff[i], tloff[i])
        for o in range(16):
            struct.pack_into('<i', out, p + 0x28 + 4 * o, ordoff[i][o] - p)
        name = pt.name_raw if pt.name_raw is not None else (pt.name + bytes(16))[:16]
        out[p + 0x68:p + 0x78] = name
    return bytes(out)


def make_part(verts, uvs, polys, name, material_types):
    """A part from plain mesh data, derived fields as in the 1997 files (gfx.md):
    verts [(x, y, z)] int16 around the part centre (0, 0, 0); uvs [(u, v)] in 1/256 of the
    texture (0..256); polys [(material index, [vertex indices], flat colour)] with 3 or 4
    vertices each, visible side clockwise on screen; material_types: directory types by
    index (for the +18h flags). Radius = the largest vertex distance (rounded up), normals
    Q14 pointing away from the visible side (-(v1 - v0) x (v2 - v0)), near margin +20h =
    2 x radius, every order = all polygons (the physics walks order 0 with count +14h)."""
    import math
    if not 1 <= len(verts) <= 1000:
        raise ValueError('1..1000 vertices per part')
    if not 1 <= len(polys) <= 999:
        raise ValueError('1..999 polygons per part')
    pt = Part()
    pt.verts = [tuple(int(c) for c in v) for v in verts]
    pt.uvs = [(int(u), int(v), 0) for u, v in uvs]
    pt.radius = int(math.ceil(max(math.sqrt(x * x + y * y + z * z) for x, y, z in pt.verts)))
    flags = 0
    for mat, idx, colour in polys:
        a, b, c = (pt.verts[i] for i in idx[:3])
        e1 = [b[k] - a[k] for k in range(3)]
        e2 = [c[k] - a[k] for k in range(3)]
        n = [-(e1[1] * e2[2] - e1[2] * e2[1]), -(e1[2] * e2[0] - e1[0] * e2[2]), -(e1[0] * e2[1] - e1[1] * e2[0])]
        ln = math.sqrt(sum(t * t for t in n)) or 1.0
        nq = tuple(int(round(16384 * t / ln)) for t in n)
        pt.polys.append(Polygon(0x20 * mat, idx, nq, colour, 2 * pt.radius))
        t = material_types[mat]
        flags |= 0x800 if 0x30 <= t <= 0x70 else 0x200
    pt.flags = flags
    pt.orders = [list(range(len(pt.polys))) for _ in range(16)]
    pt.name = name.encode('latin-1')[:15]
    pt.name_raw = (pt.name + bytes(16))[:16]
    pt.placement = 0
    return pt


def make_model(part, sort_bias=0):
    """A one-part model (slot 0 at all three levels, zero placement), as every 1997 world model."""
    md = Model()
    md.parts = [part]
    md.radius = part.radius
    md.nparts = 1
    for L in range(3):
        md.levels[L][0] = 0
    md.placements = [struct.pack('<i', 1) + bytes(0x24)]
    md.sort_bias = sort_bias
    return md


def write_unr(models, layout='original'):
    data = bytearray()
    offs = []
    for md in models:
        while len(data) % 4:
            data.append(0)
        offs.append(len(data))
        data += write_model(md, layout)
    return struct.pack('<2I', len(data), len(models)) + struct.pack('<%dI' % len(offs), *offs) + bytes(data)


# ---------------------------------------------------------------- MLB / HIC (textures)
class Material:
    """type: 10h opaque, 40h colour-keyed, A0h reflection, E0h keyed additive, 100h / 120h
    alpha, 80h flat (no texture). frames: [(width, height, rows)] with rows = h byte strings
    of w palette indices each (one entry per animation frame / car state; equal entries are
    shared). width / height: the directory's (all frames share them). palette: byte offset
    of the palette in the HIC data (multiple of 200h). word1: frame list +4. extra: raw
    directory +14h..+1Fh."""

    def __init__(self, type_, width=0, height=0, palette=0, frames=None, word1=0, extra=bytes(12)):
        self.type = type_
        self.width = width
        self.height = height
        self.palette = palette
        self.frames = frames or []      # [rows]   rows = [bytes(width)] * height
        self.word1 = word1
        self.extra = extra
        self.frame_keys = None          # per frame: key of its texel block (sharing)


def parse_mlb(b):
    mats = []
    o = 0
    while True:
        t, fl, w, h, pal = struct.unpack_from('<5I', b, o)
        if t == 0 and fl == 0 and w == 0 and h == 0:
            break
        m = Material(t, w, h, pal, [], 0, b[o + 0x14:o + 0x20])
        if fl:
            cnt, m.word1 = struct.unpack_from('<2I', b, fl)
            offs = struct.unpack_from('<%dI' % cnt, b, fl + 8)
            m.frame_keys = list(offs)
            cache = {}
            for x in offs:
                if x not in cache:
                    cache[x] = [b[x + 256 * y:x + 256 * y + w] for y in range(h)]
                m.frames.append(cache[x])
        mats.append(m)
        o += 0x20
    return mats


def write_mlb(mats, pack='shelf'):
    """Directory (20h per material) + a 20h terminator (first four dwords 0), frame lists,
    then the texel pages from the next multiple of 256: textures are rows of 256 bytes, a
    texture of width w (<= 256) at offset x has row y at x + 256 y. Frames with the same
    key (Material.frame_keys) share one texel block. pack: 'shelf' packs textures side by
    side in 256-byte-wide pages; 'column0' starts every texture at column 0 of a new row."""
    head = bytearray(0x20 * (len(mats) + 1))
    lists = bytearray()
    lists_at = []
    for m in mats:
        if m.frames:
            lists_at.append(len(lists))
            lists += struct.pack('<2I', len(m.frames), m.word1) + bytes(4 * len(m.frames))
        else:
            lists_at.append(None)
    texbase = len(head) + len(lists)
    texbase = (texbase + 255) & ~255
    # place texel blocks
    blocks = {}
    order = []
    for mi, m in enumerate(mats):
        for fi, rows in enumerate(m.frames):
            key = (mi, m.frame_keys[fi]) if m.frame_keys else (mi, fi)
            if key not in blocks:
                blocks[key] = None
                order.append((key, m.width, m.height, rows))
    pages = bytearray()
    shelf_y = 0      # first row of the current shelf
    shelf_h = 0
    x = 0
    for key, w, h, rows in order:
        if w > 256:
            raise ValueError('texture wider than 256')
        if pack == 'column0' or x + w > 256:
            shelf_y += shelf_h
            shelf_h = 0
            x = 0
        need = (shelf_y + h) * 256
        if len(pages) < need:
            pages.extend(bytes(need - len(pages)))
        for y in range(h):
            o = (shelf_y + y) * 256 + x
            pages[o:o + w] = rows[y]
        blocks[key] = texbase + shelf_y * 256 + x
        x += w
        shelf_h = max(shelf_h, h)
    for mi, m in enumerate(mats):
        fl = 0
        if m.frames:
            fl = len(head) + lists_at[mi]
            for fi in range(len(m.frames)):
                key = (mi, m.frame_keys[fi]) if m.frame_keys else (mi, fi)
                struct.pack_into('<I', lists, lists_at[mi] + 8 + 4 * fi, blocks[key])
        struct.pack_into('<5I', head, 0x20 * mi, m.type, fl, m.width, m.height, m.palette)
        head[0x20 * mi + 0x14:0x20 * mi + 0x20] = m.extra
    body = head + lists
    body += bytes(texbase - len(body))
    return bytes(body + pages)


def parse_hic(b):
    size, count = struct.unpack_from('<2I', b, 0)
    n = size // 0x200
    return [list(struct.unpack_from('<256H', b, 8 + 0x200 * k)) for k in range(n)], count


def write_hic(pals, count=None):
    data = b''.join(struct.pack('<256H', *p) for p in pals)
    return struct.pack('<2I', len(data), len(pals) if count is None else count) + data
