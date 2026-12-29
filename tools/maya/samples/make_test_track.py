"""Builds the first end-to-end test track for the Screamer Rally track editor.

    "C:\\Program Files\\Autodesk\\Maya2025\\bin\\mayapy.exe" tools\\maya\\samples\\make_test_track.py [folder]

Default folder: work/track-editor/sample/ in the repository (scratch, not committed). It
writes test_track.ma, the track's textures in textures/ (all generated here with numpy and
saved with om.MImage) and test_track.srts (the collector's output for this scene).

The track, in the SR_TRACK conventions (docs/06-track-editor.md):

* ROAD: a closed loop of about 1 km, 10 m wide, with a hairpin, S bends, a climb of 17 m
  to a crest and the drop after it; asphalt with a gravel stretch (per-face road kinds);
  u across the road (0 on the left edge), v along it, one texture tile every ~10 m.
* SCENERY: continuous 2 m concrete walls on both sides facing the road, terrain banks
  beside the road (narrowed on the inside of bends and where two parts of the loop come
  close), cut-out trees (crossed planes: one shape instanced many times plus identical
  duplicates) and box buildings with a roof material.
* SKY: an inward-facing cylinder with a generated panorama.
* AI_LINE: a closed periodic curve on the road centre, in the direction of travel.
* START: a locator on the start straight, Z axis along the direction of travel.
* CAMERAS: four replay cameras beside the road. PACENOTES stays empty (derived by the game).

Maya's linear unit is left at its default; by convention one unit is one metre.
"""

import math
import sys
from pathlib import Path

import numpy as np

TOOLS_MAYA = Path(__file__).resolve().parents[1]
REPOSITORY = TOOLS_MAYA.parents[1]
DEFAULT_FOLDER = REPOSITORY / "work" / "track-editor" / "sample"
SCENE_NAME = "test_track"

# Centre line control points (x, z, elevation y), metres; a centripetal Catmull-Rom loop
# runs through them in this order (the direction of travel).
CONTROL_POINTS = np.array([
    (-110, 0, 0), (-60, 2, 1), (-20, -8, 2), (25, 4, 3), (85, 22, 6),
    (120, 60, 9), (128, 105, 12), (105, 140, 15), (60, 150, 17),
    (22, 132, 14), (5, 100, 9),
    (-25, 80, 6), (-60, 95, 4), (-78, 130, 5),
    (-110, 162, 8), (-155, 165, 10), (-190, 135, 9),
    (-192, 95, 6), (-180, 55, 3), (-160, 18, 1),
], dtype=np.float64) * (1.1, 1.1, 1.0)

STEP = 2.0  # road cross-sections every STEP metres
HALF_WIDTH = 5.0
ROAD_TILE = 10.0  # metres of road per texture tile (rounded so the loop holds whole tiles)
GRAVEL = (0.56, 0.71)  # part of the lap (fractions of its length) that is gravel
WALL_OFFSET, WALL_HEIGHT, WALL_SINK, WALL_TILE = 5.8, 2.0, 0.4, 4.0
SHOULDER = 1.5
TERRAIN_WIDTH, TERRAIN_MIN, TERRAIN_TILE = 28.0, 9.0, 8.0
SKY_RADIUS, SKY_BOTTOM, SKY_TOP, SKY_SEGMENTS = 900.0, -100.0, 500.0, 48
TREE_COUNT, TREE_DUPLICATES = 40, 10
BUILDINGS = ((0.10, 1, (11, 7, 9)), (0.31, -1, (9, 6, 12)), (0.47, 1, (14, 8, 10)), (0.80, -1, (10, 9, 8)),
             (0.93, 1, (12, 6, 9)))  # (lap fraction, side: 1 left / -1 right, (width, height, depth))
CAMERAS = (0.15, 0.40, 0.65, 0.88)
START_AT = 30.0  # metres after the first point of the loop
SEED = 1997


# --------------------------------------------------------------------------------------
# Centre line


def _catmull_rom_loop(points, samples_per_segment=80):
    """Centripetal Catmull-Rom through a closed loop of points (parameterised on x, z)."""
    out = []
    count = len(points)
    for i in range(count):
        p0, p1, p2, p3 = (points[(i + k) % count] for k in (-1, 0, 1, 2))
        t0 = 0.0
        t1 = t0 + np.linalg.norm((p1 - p0)[:2]) ** 0.5
        t2 = t1 + np.linalg.norm((p2 - p1)[:2]) ** 0.5
        t3 = t2 + np.linalg.norm((p3 - p2)[:2]) ** 0.5
        t = np.linspace(t1, t2, samples_per_segment, endpoint=False)[:, None]
        a1 = (t1 - t) / (t1 - t0) * p0 + (t - t0) / (t1 - t0) * p1
        a2 = (t2 - t) / (t2 - t1) * p1 + (t - t1) / (t2 - t1) * p2
        a3 = (t3 - t) / (t3 - t2) * p2 + (t - t2) / (t3 - t2) * p3
        b1 = (t2 - t) / (t2 - t0) * a1 + (t - t0) / (t2 - t0) * a2
        b2 = (t3 - t) / (t3 - t1) * a2 + (t - t1) / (t3 - t1) * a3
        out.append((t2 - t) / (t2 - t1) * b1 + (t - t1) / (t2 - t1) * b2)
    return np.concatenate(out)


class CentreLine:
    """Evenly spaced points of the loop with their frames: points (N, 3) as (x, y, z),
    distance along the loop, unit tangent, unit left vector (horizontal) and the signed
    horizontal curvature towards the left."""

    def __init__(self, step=STEP):
        dense = _catmull_rom_loop(CONTROL_POINTS)
        dense = dense[:, [0, 2, 1]]  # (x, z, y) -> (x, y, z)
        closed = np.vstack([dense, dense[:1]])
        travelled = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(closed, axis=0), axis=1))])
        self.length = travelled[-1]
        self.count = int(round(self.length / step))
        self.distance = np.arange(self.count) * self.length / self.count
        self.points = np.stack([np.interp(self.distance, travelled, closed[:, k]) for k in range(3)], axis=1)
        forward = np.roll(self.points, -1, axis=0) - np.roll(self.points, 1, axis=0)
        self.tangent = forward / np.linalg.norm(forward, axis=1, keepdims=True)
        flat = self.tangent * (1, 0, 1)
        flat /= np.linalg.norm(flat, axis=1, keepdims=True)
        self.left = np.stack([flat[:, 2], np.zeros(self.count), -flat[:, 0]], axis=1)  # up x tangent
        bend = np.roll(flat, -1, axis=0) - np.roll(flat, 1, axis=0)
        self.curvature = np.einsum("ij,ij->i", bend, self.left) / (2 * self.length / self.count)

    def at(self, distance):
        """Index of the cross-section nearest to a distance along the loop."""
        return int(round(distance / self.length * self.count)) % self.count


def _circular_filter(values, radius, reduce):
    stacked = np.stack([np.roll(values, k) for k in range(-radius, radius + 1)])
    return reduce(stacked, axis=0)


def terrain_widths(line):
    """Width of the terrain bank on each side (left, right): at most TERRAIN_WIDTH, less on
    the inside of bends and where another part of the loop comes close."""
    widths = []
    gap = np.abs(line.distance[:, None] - line.distance[None, :])
    far = np.minimum(gap, line.length - gap) > 70.0
    delta = line.points[None, :, :] - line.points[:, None, :]
    distance = np.linalg.norm(delta[:, :, [0, 2]], axis=2)
    for side in (1.0, -1.0):
        lateral = np.einsum("jik,jk->ji", delta, line.left) * side
        reach = np.where(far & (lateral > 0), distance, np.inf).min(axis=1) / 2 - HALF_WIDTH - 3.0
        inner = side * line.curvature > 0
        bend_limit = np.where(inner, 0.85 / np.maximum(np.abs(line.curvature), 1e-6) - HALF_WIDTH, np.inf)
        width = np.clip(np.minimum(np.minimum(reach, bend_limit), TERRAIN_WIDTH), TERRAIN_MIN, TERRAIN_WIDTH)
        width = _circular_filter(_circular_filter(width, 8, np.min), 5, np.mean)
        widths.append(width)
    return widths


def periodic_noise(count, rng, amplitude, harmonics=(2, 3, 5, 7, 11)):
    """Smooth random values around the loop (a sum of whole-lap sines, so it closes)."""
    phase = np.arange(count) / count * 2 * math.pi
    values = sum(rng.uniform(0.3, 1.0) / h ** 0.6 * np.sin(h * phase + rng.uniform(0, 2 * math.pi))
                 for h in harmonics)
    return values / np.abs(values).max() * amplitude


# --------------------------------------------------------------------------------------
# Textures (procedural)


def tileable_noise(rng, height, width, cells_y, cells_x):
    grid = rng.random((cells_y, cells_x))
    y = np.arange(height) * cells_y / height
    x = np.arange(width) * cells_x / width
    y0, x0 = np.floor(y).astype(int), np.floor(x).astype(int)
    fy, fx = y - y0, x - x0
    fy, fx = (fy * fy * (3 - 2 * fy))[:, None], (fx * fx * (3 - 2 * fx))[None, :]
    y1, x1 = (y0 + 1) % cells_y, (x0 + 1) % cells_x
    top = grid[y0][:, x0] * (1 - fx) + grid[y0][:, x1] * fx
    bottom = grid[y1][:, x0] * (1 - fx) + grid[y1][:, x1] * fx
    return top * (1 - fy) + bottom * fy


def fractal(rng, height, width, cells=4, octaves=5):
    total, amplitude, norm = np.zeros((height, width)), 1.0, 0.0
    for octave in range(octaves):
        scale = cells * 2 ** octave
        total += amplitude * tileable_noise(rng, height, width, min(scale, height), min(scale, width))
        norm += amplitude
        amplitude *= 0.5
    return total / norm


def _rgba(rgb, alpha=None):
    rgb = np.clip(rgb, 0, 255)
    alpha = np.full(rgb.shape[:2], 255.0) if alpha is None else alpha
    return np.dstack([rgb, alpha]).round().astype(np.uint8)


def texture_asphalt(rng):
    size = 256
    base = 58 + 34 * fractal(rng, size, size, 8) + 40 * (rng.random((size, size)) > 0.985)
    rgb = np.dstack([base, base, base * 1.04])
    u = (np.arange(size) + 0.5) / size
    lines = ((u > 0.03) & (u < 0.06)) | ((u > 0.94) & (u < 0.97))
    paint = np.zeros((size, size), bool)
    paint[:, lines] = True
    paint[: size // 2, (u > 0.49) & (u < 0.51)] = True  # dashed centre line: 5 m on, 5 m off
    wear = fractal(rng, size, size, 16, 3) > 0.35
    rgb[paint & wear] = (215, 212, 200)
    return _rgba(rgb)


def texture_gravel(rng):
    size = 256
    base = fractal(rng, size, size, 8)
    stones = fractal(rng, size, size, 64, 2)
    rgb = np.dstack([128 + 50 * base, 112 + 42 * base, 88 + 34 * base])
    rgb[stones > 0.62] *= 1.25
    rgb[stones < 0.30] *= 0.75
    u = (np.arange(size) + 0.5) / size
    ruts = np.exp(-((u - 0.3) / 0.06) ** 2) + np.exp(-((u - 0.7) / 0.06) ** 2)
    rgb *= (1 - 0.18 * ruts)[None, :, None]
    return _rgba(rgb)


def texture_grass(rng):
    size = 256
    base = fractal(rng, size, size, 6)
    blades = rng.random((size, size))
    rgb = np.dstack([50 + 40 * base, 95 + 60 * base, 30 + 25 * base]) * (0.85 + 0.3 * blades)[:, :, None]
    return _rgba(rgb)


def texture_wall(rng):
    height, width = 128, 256  # 2 m high, 4 m long
    base = 150 + 35 * fractal(rng, height, width, 8)
    rgb = np.dstack([base, base, base * 0.97])
    rgb[:, (np.arange(width) % 64) < 2] *= 0.55  # panel joints every metre
    rgb[10:26] = np.where((np.arange(width) // 32 % 2 == 0)[None, :, None], (200, 40, 35), (235, 235, 230))
    rgb[height - 8:] *= 0.7  # dirt at the foot
    return _rgba(rgb)


def texture_tree(rng):
    height, width = 256, 128
    y, x = np.mgrid[0:height, 0:width]
    edge = fractal(rng, height, width, 16, 3)
    half = (y - 8) / (220 - 8) * 60 * (0.8 + 0.4 * edge)
    foliage = (y >= 8) & (y < 222) & (np.abs(x - width / 2 + 0.5) < half)
    trunk = (y >= 200) & (np.abs(x - width / 2 + 0.5) < 6)
    shade = fractal(rng, height, width, 12)
    rgb = np.dstack([25 + 30 * shade, 70 + 60 * shade, 30 + 25 * shade])
    rgb[trunk & ~foliage] = (90, 60, 35)
    alpha = np.where(foliage | trunk, 255.0, 0.0)
    return _rgba(rgb, alpha)


def texture_building(rng):
    size = 256
    base = fractal(rng, size, size, 8)
    rgb = np.dstack([200 + 30 * base, 180 + 28 * base, 140 + 25 * base])
    for row in (40, 150):
        for column in (40, 150):
            rgb[row:row + 70, column:column + 66] = (70, 60, 50)  # frame
            rgb[row + 5:row + 65, column + 5:column + 61] = (60, 80, 105)  # glass
            rgb[row + 34:row + 36, column + 5:column + 61] = (70, 60, 50)
    rgb[size - 10:] *= 0.75
    return _rgba(rgb)


def texture_roof(rng):
    size = 128
    rgb = np.dstack([np.full((size, size), 165.0), np.full((size, size), 75.0), np.full((size, size), 50.0)])
    rgb *= (0.85 + 0.3 * fractal(rng, size, size, 8))[:, :, None]
    rgb[(np.arange(size) % 16) < 2] *= 0.6
    y, x = np.mgrid[0:size, 0:size]
    rgb[((x + 8 * ((y // 16) % 2)) % 16 < 1)] *= 0.7
    return _rgba(rgb)


def texture_sky(rng):
    height, width = 256, 1024
    row = np.linspace(0.0, 1.0, height)[:, None]
    zenith, horizon = np.array([55, 105, 185.0]), np.array([195, 212, 230.0])
    rgb = zenith + (horizon - zenith) * (row ** 1.6)[:, :, None]
    clouds = fractal(rng, height, width, 6)
    cover = np.clip((clouds - 0.52) * 4.0, 0, 1) * np.clip((0.78 - row) * 4, 0, 1)
    rgb = rgb * (1 - cover[:, :, None]) + 245 * cover[:, :, None]
    hills = 186 + 50 * fractal(rng, 1, width, 5, 4)[0]  # tileable around the panorama
    below = np.arange(height)[:, None] > hills[None, :]
    rgb[below] = (95, 112, 125)
    return _rgba(np.broadcast_to(rgb, (height, width, 3)).copy())


TEXTURES = {
    "asphalt": texture_asphalt, "gravel": texture_gravel, "grass": texture_grass, "wall": texture_wall,
    "tree": texture_tree, "building": texture_building, "roof": texture_roof, "sky": texture_sky,
}


# --------------------------------------------------------------------------------------
# Maya scene


def _material(cmds, name, texture=None, colour=(0.5, 0.5, 0.5), attributes=(), cutout=False):
    """A lambert with an optional file texture; returns its shading group."""
    from srtrack import tools
    shader = cmds.shadingNode("lambert", asShader=True, name=name)
    engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=name + "SG")
    cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
    cmds.setAttr(shader + ".color", *colour, type="double3")
    if texture:
        node = cmds.shadingNode("file", asTexture=True, isColorManaged=True, name=name + "_file")
        place = cmds.shadingNode("place2dTexture", asUtility=True, name=name + "_place2d")
        for attr in ("coverage", "translateFrame", "rotateFrame", "mirrorU", "mirrorV", "stagger", "wrapU", "wrapV",
                     "repeatUV", "offset", "rotateUV", "noiseUV", "vertexUvOne", "vertexUvTwo", "vertexUvThree",
                     "vertexCameraOne"):
            cmds.connectAttr(f"{place}.{attr}", f"{node}.{attr}")
        cmds.connectAttr(place + ".outUV", node + ".uvCoord")
        cmds.connectAttr(place + ".outUvFilterSize", node + ".uvFilterSize")
        cmds.setAttr(node + ".fileTextureName", str(texture), type="string")
        cmds.connectAttr(node + ".outColor", shader + ".color")
        if cutout:
            cmds.connectAttr(node + ".outTransparency", shader + ".transparency")
    for attr, value in attributes:
        tools.set_material_attribute([shader], attr, value)
    return engine


def _mesh(om, cmds, name, parent, positions, counts, corners, uvs, uv_corners, engines, face_engines):
    """Creates a mesh from numpy data (metres) under parent and assigns its materials."""
    to_internal = om.MDistance.uiToInternal(1.0)
    points = om.MPointArray([om.MPoint(*(p * to_internal)) for p in positions])
    mesh = om.MFnMesh()
    transform = mesh.create(points, [int(c) for c in counts], [int(c) for c in corners],
                            uvs[:, 0].tolist(), uvs[:, 1].tolist())
    mesh.assignUVs([int(c) for c in counts], [int(c) for c in uv_corners])
    created = om.MFnDagNode(transform).fullPathName()
    created = cmds.parent(cmds.rename(created, name), parent)[0]
    created = cmds.ls(created, long=True)[0]
    for index, engine in enumerate(engines):
        faces = np.flatnonzero(face_engines == index)
        if len(faces) == len(counts):
            cmds.sets(created, edit=True, forceElement=engine)
        elif len(faces):
            cmds.sets([f"{created}.f[{f}]" for f in faces], edit=True, forceElement=engine)
    return created


def _strip(rows_a, rows_b):
    """Quads between two closed rows of vertex indices: (a_i, b_i, b_i+1, a_i+1); their
    normal is (b - a) x (direction of the rows)."""
    following_a, following_b = np.roll(rows_a, -1), np.roll(rows_b, -1)
    return np.stack([rows_a, rows_b, following_b, following_a], axis=1)


def _frame(z_axis, position):
    """A row-vector matrix (Maya's xform order) with the given Z axis and Y up as much as
    possible."""
    z_axis = z_axis / np.linalg.norm(z_axis)
    x_axis = np.cross((0.0, 1.0, 0.0), z_axis)
    x_axis /= np.linalg.norm(x_axis)
    y_axis = np.cross(z_axis, x_axis)
    return [*x_axis, 0.0, *y_axis, 0.0, *z_axis, 0.0, *position, 1.0]


def build_scene(folder):
    """Builds the scene in the open Maya session (replacing it); returns the scene path."""
    import maya.api.OpenMaya as om
    import maya.cmds as cmds
    from srtrack import conventions as cv
    from srtrack import textures, tools

    folder = Path(folder)
    texture_folder = folder / "textures"
    texture_folder.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(SEED)
    paths = {}
    for name, make in TEXTURES.items():
        paths[name] = texture_folder / f"{name}.png"
        textures.write_png(str(paths[name]), make(rng))

    cmds.file(new=True, force=True)
    root = tools.ensure_root()
    cmds.setAttr(f"{root}.{cv.ROOT_NAME_ATTR}", "Test Loop", type="string")
    cmds.setAttr(f"{root}.{cv.ROOT_AUTHOR_ATTR}", "srtrack sample generator", type="string")
    group = {role: tools.role_group(role, root) for role in cv.ROLE_GROUPS}

    asphalt = _material(cmds, "road_asphalt", paths["asphalt"], attributes=((cv.ROAD_KIND_ATTR, "asphalt"),))
    gravel = _material(cmds, "road_gravel", paths["gravel"], attributes=((cv.ROAD_KIND_ATTR, "gravel"),))
    grass = _material(cmds, "terrain_grass", paths["grass"], attributes=((cv.KIND_ATTR, "opaque"),))
    wall = _material(cmds, "barrier_wall", paths["wall"], attributes=((cv.KIND_ATTR, "opaque"),))
    tree = _material(cmds, "tree_cutout", paths["tree"], cutout=True,
                     attributes=((cv.KIND_ATTR, "cutout"), (cv.DOUBLE_ATTR, True)))
    building = _material(cmds, "building_wall", paths["building"])
    roof = _material(cmds, "building_roof", paths["roof"])
    sky = _material(cmds, "sky_panorama", paths["sky"], attributes=((cv.KIND_ATTR, "opaque"),))

    line = CentreLine()
    n = line.count
    rows = np.arange(n)
    centre, left = line.points, line.left
    up = np.array([0.0, 1.0, 0.0])

    # Road: rows of (left edge, right edge); UV rows are not closed (v grows along the lap).
    tiles = max(1, round(line.length / ROAD_TILE))
    v = np.append(line.distance, line.length) / line.length * tiles
    positions = np.empty((2 * n, 3))
    positions[0::2] = centre + left * HALF_WIDTH
    positions[1::2] = centre - left * HALF_WIDTH
    uvs = np.zeros((2 * (n + 1), 2))
    uvs[1::2, 0] = 1.0
    uvs[0::2, 1] = uvs[1::2, 1] = v
    corners = _strip(2 * rows, 2 * rows + 1)
    uv_corners = np.stack([2 * rows, 2 * rows + 1, 2 * rows + 3, 2 * rows + 2], axis=1)
    middle = (line.distance + line.length / n / 2) / line.length
    face_material = ((middle >= GRAVEL[0]) & (middle < GRAVEL[1])).astype(int)
    _mesh(om, cmds, "road", group[cv.ROLE_ROAD], positions, np.full(n, 4), corners.ravel(), uvs,
          uv_corners.ravel(), [asphalt, gravel], face_material)

    # Walls: (top, bottom) on the left and (bottom, top) on the right face the road; u runs
    # along the direction of travel on the left wall and against it on the right one, so
    # that both read left to right from the road.
    barriers = cmds.ls(cmds.group(empty=True, parent=group[cv.ROLE_SCENERY], name="barriers"), long=True)[0]
    u_wall = np.append(line.distance, line.length) / WALL_TILE
    for side, name in ((1.0, "wall_left"), (-1.0, "wall_right")):
        foot = centre + left * side * WALL_OFFSET - up * WALL_SINK
        positions = np.empty((2 * n, 3))
        positions[0::2], positions[1::2] = foot, foot + up * (WALL_SINK + WALL_HEIGHT)  # bottom, top
        uvs = np.zeros((2 * (n + 1), 2))
        uvs[0::2, 0] = uvs[1::2, 0] = u_wall * side
        uvs[1::2, 1] = 1.0
        bottom, top = 2 * rows, 2 * rows + 1
        if side > 0:
            corners = _strip(top, bottom)
            uv_corners = np.stack([top, bottom, bottom + 2, top + 2], axis=1)
        else:
            corners = _strip(bottom, top)
            uv_corners = np.stack([bottom, top, top + 2, bottom + 2], axis=1)
        _mesh(om, cmds, name, barriers, positions, np.full(n, 4), corners.ravel(), uvs, uv_corners.ravel(),
              [wall], np.zeros(n, int))

    # Terrain banks: columns at the road edge, the shoulder, mid-bank and the outer edge.
    terrain = cmds.ls(cmds.group(empty=True, parent=group[cv.ROLE_SCENERY], name="terrain"), long=True)[0]
    widths = terrain_widths(line)
    bank_heights = {}
    for (side, name), width in zip(((1.0, "terrain_left"), (-1.0, "terrain_right")), widths):
        rise_mid = 1.0 + periodic_noise(n, rng, 2.5)
        rise_out = 4.0 + periodic_noise(n, rng, 7.0)
        offsets = np.stack([np.full(n, HALF_WIDTH), np.full(n, HALF_WIDTH + SHOULDER),
                            HALF_WIDTH + 0.4 * width, HALF_WIDTH + width], axis=1)
        heights = np.stack([np.zeros(n), np.full(n, -0.3), rise_mid, rise_out], axis=1)
        bank_heights[side] = (offsets, heights)
        positions = (centre[:, None, :] + left[:, None, :] * side * offsets[:, :, None]
                     + up * heights[:, :, None]).reshape(-1, 3)
        uvs = positions[:, [0, 2]] / TERRAIN_TILE
        grid = rows[:, None] * 4 + np.arange(4)[None, :]
        quads = [_strip(grid[:, k + 1], grid[:, k]) if side > 0 else _strip(grid[:, k], grid[:, k + 1])
                 for k in range(3)]
        corners = np.concatenate(quads).ravel()
        _mesh(om, cmds, name, terrain, positions, np.full(3 * n, 4), corners, uvs, corners, [grass],
              np.zeros(3 * n, int))

    def ground(index, side, offset):
        """A point on the terrain bank at a lateral offset from the centre line."""
        offsets, heights = bank_heights[side]
        height = np.interp(offset, offsets[index], heights[index])
        return centre[index] + left[index] * side * offset + up * height

    # Buildings: boxes beside the road, turned along it, sunk 1 m into the bank.
    houses = cmds.ls(cmds.group(empty=True, parent=group[cv.ROLE_SCENERY], name="buildings"), long=True)[0]
    taken = []
    for number, (fraction, side, (width, height, depth)) in enumerate(BUILDINGS):
        index = line.at(fraction * line.length)
        offset = min(WALL_OFFSET + 3 + depth / 2, HALF_WIDTH + widths[0 if side > 0 else 1][index] - depth / 2)
        base = ground(index, side, offset)
        box = cmds.polyCube(width=width, height=height + 1.0, depth=depth, createUVs=2,
                            name=f"building{number + 1}")[0]
        cmds.sets(box, edit=True, forceElement=building)
        cmds.sets(f"{box}.f[1]", edit=True, forceElement=roof)
        cmds.xform(box, matrix=_frame(line.tangent[index] * (1, 0, 1), base + up * ((height + 1.0) / 2 - 1.0)))
        cmds.parent(box, houses)
        taken.append((index, side))

    # Trees: one crossed-planes shape, instanced, plus identical duplicates.
    trees = cmds.ls(cmds.group(empty=True, parent=group[cv.ROLE_SCENERY], name="trees"), long=True)[0]
    tree_positions = np.array([(-2, 0, 0), (2, 0, 0), (2, 6, 0), (-2, 6, 0), (0, 0, -2), (0, 0, 2), (0, 6, 2),
                               (0, 6, -2)], dtype=np.float64)
    tree_uvs = np.array([(0, 0), (1, 0), (1, 1), (0, 1)] * 2, dtype=np.float64)
    original = _mesh(om, cmds, "tree", trees, tree_positions, [4, 4], list(range(8)), tree_uvs, list(range(8)),
                     [tree], np.zeros(2, int))
    placed = 0
    for k in range(TREE_COUNT * 3):
        if placed == TREE_COUNT:
            break
        index = int((k * 0.37 + rng.uniform(0, 0.3)) * n / 3) % n
        side = 1.0 if k % 2 == 0 else -1.0
        room = widths[0 if side > 0 else 1][index]
        if room < 10 or any(abs(index - i) < 12 and side == s for i, s in taken):
            continue
        offset = rng.uniform(WALL_OFFSET + 3.0, HALF_WIDTH + room - 2.0)
        if placed == 0:
            node = original
        elif placed < TREE_COUNT - TREE_DUPLICATES:
            node = cmds.instance(original)[0]
        else:
            node = cmds.duplicate(original)[0]
        node = cmds.ls(node, long=True)[0]
        cmds.xform(node, worldSpace=True, translation=tuple(ground(index, side, offset) - up * 0.2),
                   rotation=(0, rng.uniform(0, 360), 0), scale=(rng.uniform(0.8, 1.3),) * 3)
        placed += 1

    # Sky: an inward-facing cylinder around the track; u around, v up.
    middle_xz = (centre.min(axis=0) + centre.max(axis=0)) / 2 * (1, 0, 1)
    angle = np.arange(SKY_SEGMENTS) / SKY_SEGMENTS * 2 * math.pi
    ring = middle_xz + np.stack([np.cos(angle), np.zeros(SKY_SEGMENTS), np.sin(angle)], axis=1) * SKY_RADIUS
    positions = np.empty((2 * SKY_SEGMENTS, 3))
    positions[0::2] = ring + up * SKY_TOP
    positions[1::2] = ring + up * SKY_BOTTOM
    segments = np.arange(SKY_SEGMENTS)
    uvs = np.zeros((2 * (SKY_SEGMENTS + 1), 2))
    uvs[0::2, 0] = uvs[1::2, 0] = np.arange(SKY_SEGMENTS + 1) / SKY_SEGMENTS
    uvs[0::2, 1] = 1.0
    corners = _strip(2 * segments, 2 * segments + 1)
    uv_corners = np.stack([2 * segments, 2 * segments + 1, 2 * segments + 3, 2 * segments + 2], axis=1)
    _mesh(om, cmds, "sky", group[cv.ROLE_SKY], positions, np.full(SKY_SEGMENTS, 4), corners.ravel(), uvs,
          uv_corners.ravel(), [sky], np.zeros(SKY_SEGMENTS, int))

    # AI line: periodic curve through every second cross-section, in the direction of travel.
    to_internal = om.MDistance.uiToInternal(1.0)
    holder = om.MFnDagNode().create("transform", "ai_line", om.MSelectionList().add(group[cv.ROLE_AILINE])
                                    .getDependNode(0))
    edit_points = om.MPointArray([om.MPoint(*(p * to_internal)) for p in centre[::2]])
    om.MFnNurbsCurve().createWithEditPoints(edit_points, 3, om.MFnNurbsCurve.kPeriodic, False, False, True, holder)

    # Start: Z along the direction of travel.
    start = cmds.spaceLocator(name="start")[0]
    index = line.at(START_AT)
    cmds.xform(start, matrix=_frame(line.tangent[index], centre[index]))
    cmds.parent(start, group[cv.ROLE_START])

    # Replay cameras: beside the road, 4 m up, looking at the road 25 m ahead (cameras look down -Z).
    for number, fraction in enumerate(CAMERAS):
        index = line.at(fraction * line.length)
        side = 1.0 if widths[0][index] >= widths[1][index] else -1.0
        eye = ground(index, side, WALL_OFFSET + 6.0) + up * 4.0
        target = centre[line.at(fraction * line.length + 25.0)]
        camera = cmds.camera(name=f"replay{number + 1}")[0]
        cmds.xform(camera, matrix=_frame(eye - target, eye))
        cmds.parent(camera, group[cv.ROLE_CAMERA])

    # A view of the whole track for whoever opens the scene.
    eye = middle_xz + np.array([0.0, 380.0, -420.0])
    cmds.xform("persp", matrix=_frame(eye - middle_xz, eye))
    cmds.setAttr("perspShape.farClipPlane", 20000)
    cmds.setAttr("perspShape.nearClipPlane", 0.1)

    scene = folder / f"{SCENE_NAME}.ma"
    cmds.file(rename=str(scene))
    cmds.file(save=True, type="mayaAscii", force=True)
    return scene


def build(folder=DEFAULT_FOLDER):
    """Builds and saves the scene, collects it, writes the .srts next to it and prints a
    summary. Returns (scene path, srts path, CollectResult with the validation issues)."""
    from srtrack import collect, srts, validate

    scene = build_scene(folder)
    result = collect.collect()
    result.issues += validate.validate(result.scene)
    srts_path = Path(folder) / f"{SCENE_NAME}.srts"
    size = srts.save(str(srts_path), result.scene)
    stats = result.stats
    print(f"{scene}\n{srts_path} ({size / 1048576:.2f} MB): {stats['nodes']} objects, {stats['meshes']} meshes, "
          f"{stats['triangles']} triangles, {stats['textures']} textures, {stats['curves']} curve, "
          f"{stats['locators']} locators; collected in {stats['ms']:.0f} ms")
    for issue in result.issues:
        print(f"  {issue.level}: {issue.message}")
    return scene, srts_path, result


def main(argv):
    folder = Path(argv[1]) if len(argv) > 1 else DEFAULT_FOLDER
    sys.path.insert(0, str(TOOLS_MAYA))
    import maya.standalone
    maya.standalone.initialize(name="python")
    try:
        _, _, result = build(folder)
    finally:
        maya.standalone.uninitialize()
    return 1 if any(issue.level == "error" for issue in result.issues) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
