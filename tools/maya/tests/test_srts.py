"""SRTS writer / reader: exact layout, padding, props, hashes, round trips and errors (no Maya)."""

import struct
import unittest

import numpy as np

import helpers  # noqa: F401  (sys.path)
from srtrack import conventions as cv
from srtrack import srts


def sample_scene(texture_count=2, seed=3):
    """A small scene using every chunk type."""
    rng = np.random.default_rng(seed)
    scene = srts.Scene(meta={"name": "Unit", "units": "m", "slot": 8})
    for index in range(texture_count):
        pixels = rng.integers(0, 256, (4 + index, 3 + index, 4), dtype=np.uint8)
        texture = srts.Texture.from_rgba(f"C:/tex/t{index}.png", pixels)
        scene.textures[texture.hash] = texture
        scene.materials.append(srts.Material(f"mat{index}", texture.hash, (1, 2, 3, 4), {"kind": "cutout"}))
    scene.materials.append(srts.Material("flat", 0, (200, 100, 50, 255), {}))
    counts = np.array([4, 3], np.uint32)
    scene.meshes.append(srts.Mesh(
        0, "quad_and_tri", rng.random((5, 3)).astype(np.float32), rng.random((6, 2)).astype(np.float32), counts,
        np.array([0, len(scene.materials) - 1], np.uint32), np.array([0, 1, 2, 3, 1, 4, 2], np.uint32),
        np.array([0, 1, 2, 3, srts.NO_UV, 4, 5], np.uint32)))
    matrix = np.eye(4, dtype=np.float32)
    matrix[3, :3] = (10, 2, -30)
    scene.nodes.append(srts.Node("|SR_TRACK|ROAD|road", 1, 0, matrix, {"note": "é ü"}))
    scene.nodes.append(srts.Node("|SR_TRACK|SCENERY|copy", 2, 0, matrix * 2, {}))
    scene.curves.append(srts.Curve("|SR_TRACK|AI_LINE|line", 4, True, rng.random((7, 3)).astype(np.float32), {}))
    scene.locators.append(srts.Locator("|SR_TRACK|PACENOTES|n1", 7, matrix, {"arrow": 3, "type": "locator"}))
    return scene


class HashTest(unittest.TestCase):
    def test_known_vectors(self):
        # Shared with the game side: BLAKE2b-64 of u32 w | u32 h | RGBA, as a little-endian u64.
        self.assertEqual(srts.hash_hex(srts.texture_hash(1, 1, bytes([255, 0, 0, 255]))), "a7e85c4e28a295ea")
        self.assertEqual(srts.hash_hex(srts.texture_hash(2, 1, bytes([0, 0, 0, 0, 255, 255, 255, 255]))),
                         "2d05271456c8d4ec")

    def test_texture_from_rgba(self):
        pixels = np.zeros((2, 3, 4), np.uint8)
        pixels[..., 3] = 255
        opaque = srts.Texture.from_rgba("a", pixels)
        self.assertEqual((opaque.width, opaque.height, opaque.flags), (3, 2, 0))
        self.assertEqual(opaque.hash, srts.texture_hash(3, 2, pixels.tobytes()))
        pixels[1, 2, 3] = 254
        self.assertEqual(srts.Texture.from_rgba("b", pixels).flags, srts.TEXTURE_HAS_ALPHA)

    def test_hash_lists(self):
        self.assertEqual(srts.parse_hash_list(" a7e85c4e28a295ea, 2D05271456C8D4EC,,"),
                         {0xa7e85c4e28a295ea, 0x2d05271456c8d4ec})
        self.assertEqual(srts.parse_hash_list(""), set())
        with self.assertRaises(srts.SrtsError):
            srts.parse_hash_list("xyz")


class PropsTest(unittest.TestCase):
    def test_encode_decode(self):
        text = srts.encode_props({"a": 1, "b": True, "c": 0.25, "d": "x=y", "e": "two\nlines"})
        self.assertEqual(text, "a=1\nb=1\nc=0.25\nd=x=y\ne=two lines")
        self.assertEqual(srts.decode_props(text + "\n\nnot a prop\r\n"),
                         {"a": "1", "b": "1", "c": "0.25", "d": "x=y", "e": "two lines"})
        self.assertEqual(srts.encode_props({}), "")
        with self.assertRaises(srts.SrtsError):
            srts.encode_props({"bad=key": 1})


class StripTest(unittest.TestCase):
    """The strips of frames of animated pictures (srFrames)."""

    def test_frame_count(self):
        self.assertEqual([cv.frame_count(v) for v in (10, "10", 10.0, " 1 ", 64)], [10, 10, 10, 1, 64])
        self.assertEqual([cv.frame_count(v) for v in ("", "ten", None, 0, -3, 2.5, 65, "nan", "inf")], [None] * 9)
        self.assertEqual(cv.prop_name(cv.FRAMES_ATTR), "frames")

    def test_size_counts_per_frame(self):
        self.assertEqual(cv.strip_size(128, 1280, 10), (128, 1280))
        self.assertEqual(cv.strip_size(1024, 10240, 10), (1024, 10240))
        self.assertEqual(cv.strip_size(2048, 10240, 10), (1024, 5120))
        self.assertEqual(cv.strip_size(1500, 7770, 7), (1024, 5306))  # 758 rows each
        self.assertEqual(cv.strip_size(1024, 64 * 1024, 64), (256, 16384))  # as high as a scene file takes
        # a frame's height rounded up does not make the strip higher than that
        for frames in range(1, 65):
            self.assertLessEqual(cv.strip_size(1024, 1024 * frames, frames)[1], 16384, frames)
            self.assertEqual(cv.strip_size(1024, 1024 * frames, frames)[1] % frames, 0)
        # a still picture: as ever
        self.assertEqual(cv.strip_size(1024, 700), (1024, 700))
        self.assertEqual(cv.strip_size(128, 1280), (102, 1024))
        self.assertEqual(cv.strip_size(3000, 1), (1024, 1))


class LayoutTest(unittest.TestCase):
    def test_header_and_string_padding(self):
        scene = srts.Scene(meta={"name": "abc"})
        data = srts.write(scene)
        self.assertEqual(data[:12], b"SRTS" + struct.pack("<II", 1, 2))
        # META: tag, size 12 = u32 length 8 + "name=abc", no padding needed.
        self.assertEqual(data[12:20], b"META" + struct.pack("<I", 12))
        self.assertEqual(data[20:32], struct.pack("<I", 8) + b"name=abc")
        # MATL with no material: u32 count 0.
        self.assertEqual(data[32:], b"MATL" + struct.pack("<II", 4, 0))

    def test_material_bytes(self):
        scene = srts.Scene(materials=[srts.Material("m", 0x1122334455667788, (1, 2, 3, 4), {"kind": "cutout"})])
        data = srts.write(scene, textures=set())
        matl = data[data.index(b"MATL"):]
        payload = (struct.pack("<I", 1) + struct.pack("<I", 1) + b"m\0\0\0" + struct.pack("<Q", 0x1122334455667788)
                   + bytes([1, 2, 3, 4]) + struct.pack("<I", 11) + b"kind=cutout\0")
        self.assertEqual(matl, b"MATL" + struct.pack("<I", len(payload)) + payload)

    def test_every_chunk_is_aligned(self):
        data = srts.write(sample_scene())
        pos = 12
        while pos < len(data):
            self.assertEqual(pos % 4, 0)
            size = struct.unpack_from("<I", data, pos + 4)[0]
            pos += 8 + size + (-size % 4)
        self.assertEqual(pos, len(data))


class RoundTripTest(unittest.TestCase):
    def assert_same_scene(self, a, b, textures):
        self.assertEqual(a.meta, {k: srts.format_prop_value(v) for k, v in b.meta.items()})
        self.assertEqual(set(a.textures), textures)
        for h in textures:
            ta, tb = a.textures[h], b.textures[h]
            self.assertEqual((ta.width, ta.height, ta.flags, ta.name, ta.rgba), (tb.width, tb.height, tb.flags, tb.name,
                                                                                 tb.rgba))
        expected = [(m.name, m.texture, tuple(m.colour), {k: srts.format_prop_value(v) for k, v in m.props.items()})
                    for m in b.materials]
        self.assertEqual([(m.name, m.texture, m.colour, m.props) for m in a.materials], expected)
        for ma, mb in zip(a.meshes, b.meshes, strict=True):
            self.assertEqual((ma.id, ma.name), (mb.id, mb.name))
            for field in ("positions", "uvs", "counts", "materials", "corners", "uv_corners"):
                np.testing.assert_array_equal(getattr(ma, field), getattr(mb, field), field)
        for na, nb in zip(a.nodes, b.nodes, strict=True):
            self.assertEqual((na.name, na.role, na.mesh, na.props), (nb.name, nb.role, nb.mesh, nb.props))
            np.testing.assert_array_equal(na.matrix, nb.matrix)
        for ca, cb in zip(a.curves, b.curves, strict=True):
            self.assertEqual((ca.name, ca.role, ca.closed), (cb.name, cb.role, cb.closed))
            np.testing.assert_array_equal(ca.points, cb.points)
        for la, lb in zip(a.locators, b.locators, strict=True):
            self.assertEqual((la.name, la.role), (lb.name, lb.role))
            self.assertEqual(la.props, {k: srts.format_prop_value(v) for k, v in lb.props.items()})
            np.testing.assert_array_equal(la.matrix, lb.matrix)

    def test_full(self):
        scene = sample_scene()
        self.assert_same_scene(srts.read(srts.write(scene)), scene, set(scene.textures))

    def test_texture_subset(self):
        scene = sample_scene(3)
        keep = set(list(scene.textures)[1:2])
        read = srts.read(srts.write(scene, textures=keep))
        self.assert_same_scene(read, scene, keep)
        self.assertEqual(read.texture_hashes(), scene.texture_hashes())  # materials keep every hash

    def test_unknown_chunk_is_skipped(self):
        data = bytearray(srts.write(sample_scene()))
        extra = b"XTRA" + struct.pack("<I", 5) + b"hello" + b"\0\0\0"
        struct.pack_into("<I", data, 8, struct.unpack_from("<I", data, 8)[0] + 1)
        read = srts.read(bytes(data) + extra)
        self.assertEqual(read.unknown_chunks, ["XTRA"])
        self.assertEqual(len(read.meshes), 1)


class ErrorTest(unittest.TestCase):
    def test_packed_textures(self):
        """The textures of a scene the game has saved (TEXI: sr_track::pack), as pictures."""
        scene = sample_scene(2)
        whole, packed = scene.texture_hashes()
        data = srts.write(scene, {whole})
        palette = np.zeros(256, "<u2")
        palette[:3] = (0xF81F, 0x07E0, 0x8410)
        chunk = srts._chunk(b"TEXI", struct.pack("<QIIII", packed, 1, 256, 2, 2) + palette.tobytes() + bytes([0, 1, 2, 1]))
        count = struct.unpack_from("<I", data, 8)[0]
        back = srts.read(data[:8] + struct.pack("<I", count + 1) + data[12:] + chunk)
        self.assertEqual(back.unknown_chunks, [])
        texture = back.textures[packed]
        self.assertEqual((texture.width, texture.height, texture.flags, texture.name), (2, 2, srts.TEXTURE_HAS_ALPHA, ""))
        self.assertEqual(texture.rgba, bytes([0, 0, 0, 0, 0, 255, 0, 255, 132, 130, 132, 255, 0, 255, 0, 255]))
        self.assertEqual(back.textures[whole].rgba, scene.textures[whole].rgba)
        # an animated one: two frames of 2 x 1, as the strip they came from
        chunk = srts._chunk(b"TEXI", struct.pack("<QIIII", packed, 1 | 1 << 8, 256, 2, 1) + palette.tobytes() + bytes([0, 1, 2, 1]))
        strip = srts.read(data[:8] + struct.pack("<I", count + 1) + data[12:] + chunk).textures[packed]
        self.assertEqual((strip.width, strip.height, strip.flags, strip.rgba), (2, 2, texture.flags, texture.rgba))

    def test_bad_input(self):
        data = srts.write(sample_scene())
        for broken, message in ((b"NOPE" + data[4:], "magic"), (data[:4] + struct.pack("<I", 2) + data[8:], "version"),
                                (data[:-10], "truncated|runs past"), (data + b"\0\0\0\0", "after the last chunk")):
            with self.assertRaisesRegex(srts.SrtsError, message):
                srts.read(broken)

    def test_write_errors(self):
        scene = sample_scene()
        scene.textures.pop(next(iter(scene.textures)))
        with self.assertRaisesRegex(srts.SrtsError, "no pixels"):
            srts.write(scene)
        scene = sample_scene()
        scene.meshes[0].uvs = scene.meshes[0].uvs[:, :1]
        with self.assertRaisesRegex(srts.SrtsError, "UVs"):
            srts.write(scene)


if __name__ == "__main__":
    unittest.main()
