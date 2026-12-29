"""SRTS scene files: the neutral track description sent to the game (docs/06-track-editor.md).

Writer and reader for SRTS version 1, plus the data classes the collector fills and the
link sends. No Maya dependency.

Layout: "SRTS", u32 version, u32 chunk count, then chunks of
``tag[4] | u32 payload size | payload | zero padding to a multiple of 4``. All integers and
floats are little-endian. A string is ``u32 byte length | UTF-8 | zero padding to 4``; props
are one string of ``key=value`` lines joined by ``\\n``. Because the 12-byte header, the
8-byte chunk headers, every string and every payload keep 4-byte alignment, all data in a
file sits at offsets that are multiples of 4 (not 8: the u64 fields are only 4-aligned).
"""

import hashlib
import struct
from dataclasses import dataclass, field

import numpy as np

MAGIC = b"SRTS"
VERSION = 1
NO_UV = 0xFFFFFFFF
TEXTURE_HAS_ALPHA = 1
CURVE_CLOSED = 1

_U32 = struct.Struct("<I")


class SrtsError(ValueError):
    """A malformed SRTS file or a value that cannot be written."""


# --------------------------------------------------------------------------------------
# Hashes and props


def texture_hash(width, height, rgba):
    """The spec's texture hash: BLAKE2b (digest size 8) of u32 width | u32 height | RGBA,
    read as a little-endian u64."""
    digest = hashlib.blake2b(struct.pack("<II", width, height), digest_size=8)
    digest.update(rgba)
    return int.from_bytes(digest.digest(), "little")


def hash_hex(value):
    """A texture hash as the link writes it: the u64 value in 16 lowercase hex digits."""
    return f"{value:016x}"


def parse_hash_list(text):
    """Parses ``<hex>,<hex>,...`` (the link's ``textures=`` / ``missing=`` props) into a set
    of u64 hashes. Raises SrtsError on a value that is not hexadecimal."""
    hashes = set()
    for item in text.split(","):
        item = item.strip()
        if not item:
            continue
        try:
            hashes.add(int(item, 16))
        except ValueError:
            raise SrtsError(f"'{item}' is not a hexadecimal texture hash") from None
    return hashes


def format_prop_value(value):
    """A Python value as a prop value: bools as 1/0, floats in short form, the rest as text
    with line breaks flattened (a value cannot span lines)."""
    if isinstance(value, bool):
        return "1" if value else "0"
    if isinstance(value, float):
        return format(value, ".7g")
    return str(value).replace("\r", " ").replace("\n", " ")


def encode_props(props):
    """``{key: value}`` -> ``key=value`` lines joined by ``\\n`` (empty dict -> empty text)."""
    lines = []
    for key, value in props.items():
        if not key or "=" in key or "\n" in key:
            raise SrtsError(f"invalid prop name {key!r}")
        lines.append(f"{key}={format_prop_value(value)}")
    return "\n".join(lines)


def decode_props(text):
    """``key=value`` lines -> dict. Blank lines and lines without '=' are ignored."""
    props = {}
    for line in text.split("\n"):
        line = line.rstrip("\r")
        key, sep, value = line.partition("=")
        if sep and key.strip():
            props[key.strip()] = value
    return props


# --------------------------------------------------------------------------------------
# Scene data


@dataclass(eq=False)
class Texture:
    """RGBA8 pixels, rows top to bottom."""

    hash: int
    width: int
    height: int
    flags: int
    name: str
    rgba: bytes

    @classmethod
    def from_rgba(cls, name, pixels):
        """Builds a texture from an (height, width, 4) uint8 array (rows top to bottom)."""
        pixels = np.ascontiguousarray(pixels, dtype=np.uint8)
        if pixels.ndim != 3 or pixels.shape[2] != 4:
            raise SrtsError(f"texture {name}: expected (height, width, 4) pixels, got {pixels.shape}")
        height, width = pixels.shape[:2]
        rgba = pixels.tobytes()
        flags = TEXTURE_HAS_ALPHA if bool((pixels[:, :, 3] < 255).any()) else 0
        return cls(texture_hash(width, height, rgba), width, height, flags, name, rgba)


@dataclass(eq=False)
class Material:
    name: str
    texture: int = 0  # texture hash, 0 = none
    colour: tuple = (128, 128, 128, 255)  # RGBA8, used without a texture
    props: dict = field(default_factory=dict)


@dataclass(eq=False)
class Mesh:
    """Object-space geometry in metres. ``corners`` / ``uv_corners`` hold one position / UV
    index per face corner, faces one after the other in Maya's order (counter-clockwise
    seen from the front); ``uv_corners`` is NO_UV where a face has no UVs."""

    id: int
    name: str
    positions: np.ndarray  # (P, 3) float32
    uvs: np.ndarray  # (U, 2) float32, u right, v up
    counts: np.ndarray  # (F,) uint32 corners per face
    materials: np.ndarray  # (F,) uint32 index into Scene.materials
    corners: np.ndarray  # (C,) uint32 position index per corner
    uv_corners: np.ndarray  # (C,) uint32 UV index per corner or NO_UV

    @property
    def triangle_count(self):
        return int(self.counts.sum(dtype=np.int64)) - 2 * len(self.counts)


@dataclass(eq=False)
class Node:
    """A placed mesh. ``matrix`` is Maya's world matrix (row vectors: p_world = p @ matrix,
    translation in row 3), metres."""

    name: str
    role: int
    mesh: int  # mesh id, -1 = none
    matrix: np.ndarray  # (4, 4) float32
    props: dict = field(default_factory=dict)
    path: str = ""  # the object in Maya, where the name is not its path (not in the file)

    @property
    def shown(self):
        """What messages call it, and what the panel selects."""
        return self.path or self.name


@dataclass(eq=False)
class Curve:
    """Points in world space, metres, at most 1 m apart. A closed curve does not repeat its
    first point at the end."""

    name: str
    role: int
    closed: bool
    points: np.ndarray  # (N, 3) float32
    props: dict = field(default_factory=dict)


@dataclass(eq=False)
class Locator:
    name: str
    role: int
    matrix: np.ndarray  # (4, 4) float32, like Node.matrix
    props: dict = field(default_factory=dict)


@dataclass(eq=False)
class Scene:
    meta: dict = field(default_factory=dict)
    textures: dict = field(default_factory=dict)  # hash -> Texture (data at hand, maybe not written)
    materials: list = field(default_factory=list)
    meshes: list = field(default_factory=list)
    nodes: list = field(default_factory=list)
    curves: list = field(default_factory=list)
    locators: list = field(default_factory=list)
    unknown_chunks: list = field(default_factory=list)  # tags the reader skipped

    def texture_hashes(self):
        """The texture hashes the materials use, in material order, without repeats."""
        seen = []
        for material in self.materials:
            if material.texture and material.texture not in seen:
                seen.append(material.texture)
        return seen


# --------------------------------------------------------------------------------------
# Writer


def _pad(length):
    return b"\0" * (-length % 4)


def _string(text):
    data = text.encode("utf-8")
    return _U32.pack(len(data)) + data + _pad(len(data))


def _props(props):
    return _string(encode_props(props))


def _array(values, dtype, shape, what):
    array = np.ascontiguousarray(values, dtype=dtype)
    if array.shape != shape:
        raise SrtsError(f"{what}: expected shape {shape}, got {array.shape}")
    return array.tobytes()


def _matrix(matrix, what):
    return _array(matrix, "<f4", (4, 4), what)


def _chunk(tag, payload):
    return tag + _U32.pack(len(payload)) + payload + _pad(len(payload))


def _meta_chunk(scene):
    return _chunk(b"META", _props(scene.meta))


def _texture_chunk(texture):
    if len(texture.rgba) != texture.width * texture.height * 4:
        raise SrtsError(f"texture {texture.name}: {len(texture.rgba)} bytes for {texture.width} x {texture.height}")
    head = struct.pack("<QIII", texture.hash, texture.width, texture.height, texture.flags)
    return _chunk(b"TEXR", head + _string(texture.name) + texture.rgba)


def _material_chunk(materials):
    parts = [_U32.pack(len(materials))]
    for material in materials:
        if len(material.colour) != 4:
            raise SrtsError(f"material {material.name}: colour must be RGBA")
        parts.append(_string(material.name))
        parts.append(struct.pack("<Q4B", material.texture, *(int(c) & 0xFF for c in material.colour)))
        parts.append(_props(material.props))
    return _chunk(b"MATL", b"".join(parts))


def _mesh_chunk(mesh):
    p, u, f, c = len(mesh.positions), len(mesh.uvs), len(mesh.counts), len(mesh.corners)
    what = f"mesh {mesh.name}"
    parts = [
        _U32.pack(mesh.id),
        _string(mesh.name),
        struct.pack("<IIII", p, u, f, c),
        _array(mesh.positions, "<f4", (p, 3), what + " positions"),
        _array(mesh.uvs, "<f4", (u, 2), what + " UVs"),
        _array(mesh.counts, "<u4", (f,), what + " counts"),
        _array(mesh.materials, "<u4", (f,), what + " materials"),
        _array(mesh.corners, "<u4", (c,), what + " corners"),
        _array(mesh.uv_corners, "<u4", (c,), what + " UV corners"),
    ]
    return _chunk(b"MESH", b"".join(parts))


def _node_chunk(node):
    head = _string(node.name) + struct.pack("<Ii", node.role, node.mesh)
    return _chunk(b"NODE", head + _matrix(node.matrix, f"node {node.name}") + _props(node.props))


def _curve_chunk(curve):
    n = len(curve.points)
    head = _string(curve.name) + struct.pack("<III", curve.role, CURVE_CLOSED if curve.closed else 0, n)
    points = _array(curve.points, "<f4", (n, 3), f"curve {curve.name}")
    return _chunk(b"CURV", head + points + _props(curve.props))


def _locator_chunk(locator):
    head = _string(locator.name) + _U32.pack(locator.role)
    return _chunk(b"LOCR", head + _matrix(locator.matrix, f"locator {locator.name}") + _props(locator.props))


def write(scene, textures=None):
    """Serialises a scene to SRTS bytes.

    ``textures`` is the set of texture hashes whose TEXR chunk to include (the live link
    leaves out what the game already holds); None includes every texture the materials use.
    Materials keep referencing all their hashes either way.
    """
    used = scene.texture_hashes()
    missing = [h for h in used if h not in scene.textures]
    if textures is None:
        if missing:
            raise SrtsError(f"no pixels for texture {hash_hex(missing[0])}")
        textures = set(used)
    chunks = [_meta_chunk(scene)]
    chunks += [_texture_chunk(scene.textures[h]) for h in used if h in textures and h in scene.textures]
    chunks.append(_material_chunk(scene.materials))
    chunks += [_mesh_chunk(mesh) for mesh in scene.meshes]
    chunks += [_node_chunk(node) for node in scene.nodes]
    chunks += [_curve_chunk(curve) for curve in scene.curves]
    chunks += [_locator_chunk(locator) for locator in scene.locators]
    return MAGIC + struct.pack("<II", VERSION, len(chunks)) + b"".join(chunks)


def save(path, scene):
    """Writes a complete scene file (every texture included)."""
    data = write(scene)
    with open(path, "wb") as stream:
        stream.write(data)
    return len(data)


# --------------------------------------------------------------------------------------
# Reader


class _Cursor:
    def __init__(self, data, start, end, where):
        self.data, self.pos, self.end, self.where = data, start, end, where

    def take(self, size):
        if size < 0 or self.pos + size > self.end:
            raise SrtsError(f"{self.where}: truncated at byte {self.pos} (needs {size} more)")
        start = self.pos
        self.pos += size
        return start

    def u32(self):
        return _U32.unpack_from(self.data, self.take(4))[0]

    def i32(self):
        return struct.unpack_from("<i", self.data, self.take(4))[0]

    def u64(self):
        return struct.unpack_from("<Q", self.data, self.take(8))[0]

    def array(self, dtype, count, shape):
        size = np.dtype(dtype).itemsize * count
        start = self.take(size)
        return np.frombuffer(self.data, dtype=dtype, count=count, offset=start).reshape(shape).copy()

    def raw(self, size):
        start = self.take(size)
        return bytes(self.data[start:start + size])

    def string(self):
        length = self.u32()
        text = self.raw(length)
        self.take(-length % 4)
        try:
            return text.decode("utf-8")
        except UnicodeDecodeError:
            raise SrtsError(f"{self.where}: string at byte {self.pos - length} is not UTF-8") from None

    def props(self):
        return decode_props(self.string())

    def matrix(self):
        return self.array("<f4", 16, (4, 4))


def _read_texture(cur):
    texture_id, width, height, flags = cur.u64(), cur.u32(), cur.u32(), cur.u32()
    name = cur.string()
    rgba = cur.raw(width * height * 4)
    return Texture(texture_id, width, height, flags, name, rgba)


def _read_converted(cur):
    """A texture in the game's form (a packed scene has them: palette and indices), as the picture
    it shows (an animated one: the strip of its frames). It has no name."""
    texture_id, flags, _, width, height = cur.u64(), cur.u32(), cur.u32(), cur.u32(), cur.u32()
    keyed = flags & 1
    height *= (flags >> 8) + 1
    palette = cur.array("<u2", 256, (256,))
    red, green, blue = palette >> 11, palette >> 5 & 63, palette & 31
    colours = np.stack([red << 3 | red >> 2, green << 2 | green >> 4, blue << 3 | blue >> 2,
                        np.full(256, 255, np.uint16)], axis=1).astype(np.uint8)
    if keyed:
        colours[0] = 0  # the holes
    rgba = colours[cur.array("u1", width * height, (height, width))].tobytes()
    return Texture(texture_id, width, height, TEXTURE_HAS_ALPHA if keyed else 0, "", rgba)


def _read_materials(cur):
    materials = []
    for _ in range(cur.u32()):
        name = cur.string()
        texture = cur.u64()
        colour = tuple(cur.raw(4))
        materials.append(Material(name, texture, colour, cur.props()))
    return materials


def _read_mesh(cur):
    mesh_id, name = cur.u32(), cur.string()
    p, u, f, c = cur.u32(), cur.u32(), cur.u32(), cur.u32()
    return Mesh(
        mesh_id, name,
        cur.array("<f4", p * 3, (p, 3)),
        cur.array("<f4", u * 2, (u, 2)),
        cur.array("<u4", f, (f,)),
        cur.array("<u4", f, (f,)),
        cur.array("<u4", c, (c,)),
        cur.array("<u4", c, (c,)),
    )


def _read_node(cur):
    name, role, mesh = cur.string(), cur.u32(), cur.i32()
    return Node(name, role, mesh, cur.matrix(), cur.props())


def _read_curve(cur):
    name, role, flags, n = cur.string(), cur.u32(), cur.u32(), cur.u32()
    points = cur.array("<f4", n * 3, (n, 3))
    return Curve(name, role, bool(flags & CURVE_CLOSED), points, cur.props())


def _read_locator(cur):
    name, role = cur.string(), cur.u32()
    return Locator(name, role, cur.matrix(), cur.props())


def read(data):
    """Parses SRTS bytes into a Scene. Unknown chunks are skipped (their tags are listed in
    ``scene.unknown_chunks``); a malformed file raises SrtsError."""
    data = memoryview(data)
    if len(data) < 12 or bytes(data[:4]) != MAGIC:
        raise SrtsError("not an SRTS file (no 'SRTS' magic)")
    version, count = struct.unpack_from("<II", data, 4)
    if version != VERSION:
        raise SrtsError(f"SRTS version {version} is not supported (this reader knows version {VERSION})")
    scene = Scene()
    pos = 12
    for index in range(count):
        if pos + 8 > len(data):
            raise SrtsError(f"chunk {index}: truncated header at byte {pos}")
        tag = bytes(data[pos:pos + 4])
        size = _U32.unpack_from(data, pos + 4)[0]
        start, end = pos + 8, pos + 8 + size
        if end > len(data):
            raise SrtsError(f"chunk {index} ({tag!r}): payload of {size} bytes runs past the end of the file")
        cur = _Cursor(data, start, end, f"chunk {index} ({tag.decode('ascii', 'replace')})")
        if tag == b"META":
            scene.meta = cur.props()
        elif tag == b"TEXR":
            texture = _read_texture(cur)
            scene.textures[texture.hash] = texture
        elif tag == b"TEXI":
            texture = _read_converted(cur)
            scene.textures.setdefault(texture.hash, texture)
        elif tag == b"MATL":
            scene.materials = _read_materials(cur)
        elif tag == b"MESH":
            scene.meshes.append(_read_mesh(cur))
        elif tag == b"NODE":
            scene.nodes.append(_read_node(cur))
        elif tag == b"CURV":
            scene.curves.append(_read_curve(cur))
        elif tag == b"LOCR":
            scene.locators.append(_read_locator(cur))
        else:
            scene.unknown_chunks.append(tag.decode("ascii", "replace"))
        pos = end + (-size % 4)
    if pos != len(data):
        raise SrtsError(f"{len(data) - pos} bytes after the last chunk")
    return scene


def load(path):
    with open(path, "rb") as stream:
        return read(stream.read())
