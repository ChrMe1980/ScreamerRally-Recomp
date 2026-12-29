"""Texture files for the track: any image Maya reads, as RGBA8 rows top to bottom.

Images are read with om.MImage (so every format Maya's file node reads works), capped at
TEXTURE_MAX_SIZE on the longest side (aspect kept; the game side fits them further; of a
strip of frames, conventions.FRAMES_ATTR, each frame's side counts) and
hashed as the SRTS spec says. TextureCache keeps the result per file and only reads a file
again when its modification time or size changes, so repeated sends cost nothing.

MImage keeps its rows bottom to top; read_rgba and write_png flip them so that callers
always work with rows top to bottom (row 0 = the top of the picture, v = 1 in Maya).
MImage also returns colours premultiplied by alpha: read_rgba divides them back, so fully
transparent pixels come out black (their colour is lost in Maya's reader).
"""

import ctypes
import os
import struct
import zlib

import numpy as np
import maya.api.OpenMaya as om
import maya.cmds as cmds

from . import conventions as cv
from . import srts


class TextureError(Exception):
    """A texture file that is missing or that Maya cannot read."""


def read_rgba(path, max_size=cv.TEXTURE_MAX_SIZE, frames=1):
    """Reads an image file as an (height, width, 4) uint8 array, rows top to bottom, its
    longest side (of a strip of ``frames``, each one's) at most ``max_size`` pixels."""
    if not os.path.isfile(path):
        raise TextureError(f"file not found: {path}")
    image = om.MImage()
    try:
        image.readFromFile(path)
    except RuntimeError:
        raise TextureError(f"Maya cannot read this image (unknown format or damaged file): {path}") from None
    width, height = image.getSize()
    if not width or not height:
        raise TextureError(f"empty image: {path}")
    size = cv.strip_size(width, height, frames, max_size)
    if size != (width, height):
        image.resize(*size, False)
        width, height = image.getSize()
    if image.pixelType() != om.MImage.kByte:
        raise TextureError(f"Maya read this image with float pixels; save it as 8 bits per channel: {path}")
    buffer = (ctypes.c_ubyte * (width * height * 4)).from_address(image.pixels())
    pixels = np.frombuffer(buffer, dtype=np.uint8).reshape(height, width, 4)[::-1].copy()
    if not image.isRGBA():
        pixels = pixels[:, :, [2, 1, 0, 3]].copy()
    return _unpremultiply(pixels)


def _unpremultiply(pixels):
    """MImage hands out colours multiplied by alpha; the game wants them straight. Pixels
    with alpha 0 have lost their colour (they stay black); partly transparent ones come
    back within rounding (exact for alpha 255)."""
    alpha = pixels[:, :, 3:4]
    partial = (alpha > 0) & (alpha < 255)
    if partial.any():
        straight = np.minimum(np.round(pixels[:, :, :3] * (255.0 / np.maximum(alpha, 1))), 255).astype(np.uint8)
        pixels[:, :, :3] = np.where(partial, straight, pixels[:, :, :3])
    return pixels


def write_png(path, pixels):
    """Writes an (height, width, 4) uint8 array (rows top to bottom) as a PNG with om.MImage."""
    pixels = np.ascontiguousarray(pixels, dtype=np.uint8)
    height, width = pixels.shape[:2]
    image = om.MImage()
    image.create(width, height, 4, om.MImage.kByte)
    image.setPixels(bytearray(np.ascontiguousarray(pixels[::-1]).tobytes()), width, height)
    image.writeToFile(path, "png")


def save_png(path, pixels, alpha=True):
    """Writes an (height, width, 4) uint8 array (rows top to bottom) as a PNG exactly as it is: the
    colour under the holes stays (a picture edited later keeps it), without alpha where not wanted."""
    pixels = np.ascontiguousarray(pixels, dtype=np.uint8)[:, :, :4 if alpha else 3]
    height, width, channels = pixels.shape
    rows = np.zeros((height, 1 + width * channels), dtype=np.uint8)  # filter 0 before each row
    rows[:, 1:] = pixels.reshape(height, -1)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    head = struct.pack(">IIBBBBB", width, height, 8, 6 if alpha else 2, 0, 0, 0)
    with open(path, "wb") as stream:
        stream.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows.tobytes(), 9))
                     + chunk(b"IEND", b""))


def resolve_path(raw, scene_dir=None):
    """Finds the file a file node names, the way an artist expects: the path itself
    (environment variables expanded), relative to the Maya project, relative to the scene
    file, then the file in a folder of its old folder's name next to the scene (a scene moved
    together with its pictures), next to the scene itself or in the project's sourceimages.
    Returns None when nothing exists."""
    if not raw:
        return None
    path = os.path.expandvars(raw)
    candidates = [path]
    if not os.path.isabs(path):
        candidates.append(cmds.workspace(expandName=path))
        if scene_dir:
            candidates.append(os.path.join(scene_dir, path))
    base = os.path.basename(path.replace("\\", "/"))
    if scene_dir:
        folder = os.path.basename(os.path.dirname(path.replace("\\", "/")))
        if folder:
            candidates.append(os.path.join(scene_dir, folder, base))
        candidates.append(os.path.join(scene_dir, base))
    images = cmds.workspace(fileRuleEntry="sourceImages") or "sourceimages"
    candidates.append(os.path.join(cmds.workspace(expandName=images), base))
    for candidate in candidates:
        if candidate and os.path.isfile(candidate):
            return os.path.normpath(candidate)
    return None


class TextureCache:
    """Loaded textures by file, valid while the file's modification time and size stay."""

    def __init__(self, max_size=cv.TEXTURE_MAX_SIZE):
        self.max_size = max_size
        self._entries = {}  # (normalised path, frames) -> ((mtime_ns, size), srts.Texture)
        self.reads = 0  # files read since the last reset_counters()
        self.hits = 0  # files served from the cache since the last reset_counters()

    def get(self, path, frames=1):
        """The texture of a file (srts.Texture), a strip of ``frames``; raises TextureError."""
        key = (os.path.normcase(os.path.abspath(path)), frames)
        try:
            stat = os.stat(key[0])
        except OSError:
            raise TextureError(f"file not found: {path}") from None
        state = (stat.st_mtime_ns, stat.st_size)
        entry = self._entries.get(key)
        if entry and entry[0] == state:
            self.hits += 1
            return entry[1]
        texture = srts.Texture.from_rgba(os.path.normpath(path), read_rgba(path, self.max_size, frames))
        self._entries[key] = (state, texture)
        self.reads += 1
        return texture

    def reset_counters(self):
        self.reads = self.hits = 0

    def clear(self):
        self._entries.clear()
        self.reset_counters()
