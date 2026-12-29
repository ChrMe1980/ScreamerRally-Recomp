"""Shared test helpers: paths, a timing report, an independent PNG decoder, event capture
for the link client and the sample scene (built once per test run)."""

import contextlib
import os
import queue
import struct
import sys
import tempfile
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS_MAYA = os.path.dirname(HERE)
SAMPLES = os.path.join(TOOLS_MAYA, "samples")
for path in (TOOLS_MAYA, SAMPLES, HERE):
    if path not in sys.path:
        sys.path.insert(0, path)

TIMINGS = []  # (label, milliseconds), printed by run_tests.py


@contextlib.contextmanager
def timed(label):
    start = time.perf_counter()
    yield
    TIMINGS.append((label, (time.perf_counter() - start) * 1000.0))


def decode_png(path):
    """Decodes an 8-bit RGB/RGBA PNG without Maya: returns (width, height, RGBA bytes, rows
    top to bottom). Used to check the texture loader's orientation and channel order."""
    with open(path, "rb") as stream:
        data = stream.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    pos, idat = 8, b""
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, depth, colour_type, _, _, interlace = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and colour_type in (2, 6) and interlace == 0, (depth, colour_type, interlace)
        elif kind == b"IDAT":
            idat += body
    channels = 4 if colour_type == 6 else 3
    raw = zlib.decompress(idat)
    stride = width * channels
    previous = bytearray(stride)
    out = bytearray()
    for y in range(height):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - channels] if i >= channels else 0
            b = previous[i]
            c = previous[i - channels] if i >= channels else 0
            if kind == 1:
                line[i] = (line[i] + a) & 255
            elif kind == 2:
                line[i] = (line[i] + b) & 255
            elif kind == 3:
                line[i] = (line[i] + ((a + b) >> 1)) & 255
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        previous = line
        if channels == 3:
            for x in range(width):
                out += line[x * 3:x * 3 + 3] + b"\xff"
        else:
            out += line
    return width, height, bytes(out)


class Events:
    """Collects LinkClient events (called on the link thread) for a test to wait on."""

    def __init__(self):
        self.queue = queue.Queue()
        self.seen = []

    def __call__(self, kind, data):
        self.queue.put((kind, data))

    def wait(self, kind, predicate=lambda data: True, timeout=5.0):
        """Next event of a kind matching predicate; fails the test after timeout."""
        deadline = time.monotonic() + timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise AssertionError(f"no '{kind}' event within {timeout} s; seen: {self.seen[-10:]}")
            try:
                event = self.queue.get(timeout=remaining)
            except queue.Empty:
                continue
            self.seen.append(event)
            if event[0] == kind and predicate(event[1]):
                return event[1]

    def drain(self):
        while True:
            try:
                self.seen.append(self.queue.get_nowait())
            except queue.Empty:
                return self.seen


def wait_until(condition, timeout=5.0, step=0.01):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(step)
    return condition()


_sample = {}


def sample_scene():
    """Builds the sample track once per run in a temporary folder; returns
    (scene path, srts path, CollectResult). Maya must be initialised."""
    if not _sample:
        import make_test_track
        folder = tempfile.mkdtemp(prefix="srtrack-sample-")
        with timed("build the sample track (generator, textures, save .ma)"):
            _sample["result"] = make_test_track.build(folder)
        _sample["folder"] = folder
    return _sample["result"]
