"""Builds a Maya scene from a track's scene file (.srts): the way back of collect.py.

A track made by a script (RallyJapan/track/export.py) becomes a scene that can be edited by
hand and sent with the panel like any other: the SR_TRACK groups, one transform per object at
its own place, one shape per mesh (instanced under every object that uses it), a lambert per
material with its picture, the AI line, the start, the sky and every sr* attribute.

* Pictures are written as PNG files into a folder beside the scene.
* A face that the file gives a back (the same corners the other way round: how scripts make a
  cut-out visible from behind) becomes one face with a two-sided material (srDoubleSided), so
  that there is one polygon to click on. An object of such a material that shows one side only
  gets srDoubleSided = off itself.
* The viewport shows what the game draws: faces are seen from their front only, unless the
  object has two-sided materials.
* One unit is one metre (Maya's default units, like the panel's template).

The work is done in the open, empty scene; nothing here talks to the game.
"""

import itertools
import math
import os
import re
from collections import defaultdict

import numpy as np
import maya.api.OpenMaya as om
import maya.cmds as cmds

from . import conventions as cv
from . import srts
from . import textures as tx
from . import tools

# META props that are Maya's own or have an attribute already.
_META_SKIP = ("name", "author", "source", "units", "up", "client")
_PLACE2D = ("coverage", "translateFrame", "rotateFrame", "mirrorU", "mirrorV", "stagger", "wrapU", "wrapV", "repeatUV",
            "offset", "rotateUV", "noiseUV", "vertexUvOne", "vertexUvTwo", "vertexUvThree", "vertexCameraOne")
REFLECTIONS_GROUP = "REFLECTIONS"
CURVE_TOLERANCE_M = 0.02
SAME_PLACE_M = 0.01


def node_name(text):
    """A name Maya accepts (letters, digits, underscores, no digit first)."""
    name = re.sub(r"[^0-9A-Za-z_]+", "_", text).strip("_") or "object"
    return name if not name[0].isdigit() else "_" + name


def split_known_as(name):
    """('path', 'sprite') of "path|sprite", and of a Maya path with such a name: "|SR_TRACK|...|man_1||sprite"."""
    if cv.NAME_MARK in name:
        path, known_as = name.rsplit(cv.NAME_MARK, 1)
        return path, known_as
    if "|" in name and not name.startswith("|"):
        path, known_as = name.rsplit("|", 1)
        return path, known_as
    return name, ""


def default_place(node):
    """Where an object goes: the groups below its role's group, and its name."""
    path, _ = split_known_as(node.name)
    parts = [p for p in re.split(r"[|/]", path) if p]
    if cv.ROOT_NAME in parts:  # a Maya path: |SR_TRACK|SCENERY|trees|tree1
        parts = parts[parts.index(cv.ROOT_NAME) + 2:] or parts[-1:]
    return tuple(parts[:-1]), parts[-1]


# --------------------------------------------------------------------------------------
# Meshes as they are edited


def shut_faces(rings):
    """The faces ({id: corner positions}) that have another face at their back: the same corners to a
    centimetre, facing the other way. The converter gives them no second side (world.rs, both_sides)."""
    cells, sides = defaultdict(list), {}
    for face, ring in rings.items():
        middle = ring.mean(0)
        sides[face] = (np.cross(ring - ring[0], np.roll(ring, -1, 0) - ring[0]).sum(0), middle)
        cells[tuple(np.floor(middle / (4 * SAME_PLACE_M)).astype(int))].append(face)
    shut = set()
    for face, ring in rings.items():
        normal, middle = sides[face]
        low, high = (np.floor((middle + d) / (4 * SAME_PLACE_M)).astype(int) for d in (-SAME_PLACE_M, SAME_PLACE_M))
        for cell in itertools.product(*(range(a, b + 1) for a, b in zip(low, high))):
            for other in cells.get(cell, ()):
                if len(rings[other]) == len(ring) and normal @ sides[other][0] < 0 and (
                        np.linalg.norm(ring[:, None] - rings[other][None], axis=2).min(1) <= SAME_PLACE_M).all():
                    shut.add(face)
    return shut


class Geometry:
    """A mesh of the file without its baked back faces."""

    def __init__(self, mesh):
        counts = mesh.counts.astype(np.int64)
        starts = np.cumsum(counts) - counts
        uvs = np.where((mesh.uv_corners == srts.NO_UV)[:, None], np.nan,
                       mesh.uvs[np.minimum(mesh.uv_corners, max(len(mesh.uvs) - 1, 0))] if len(mesh.uvs) else 0.0)
        self.paired = set()  # materials of faces whose back was there
        self.single = set()  # materials of faces without one (and without any other face behind them)
        first = {}
        keep = np.ones(len(counts), dtype=bool)
        has_back = np.zeros(len(counts), dtype=bool)
        for face, (start, count) in enumerate(zip(starts, counts)):
            corners = mesh.corners[start:start + count]
            turn = int(np.argmin(corners))
            values = [(int(c), *np.round(uv.astype(np.float64), 6)) for c, uv in zip(corners, uvs[start:start + count])]
            material = int(mesh.materials[face])
            front = (material, tuple(values[turn:] + values[:turn]))
            flipped = values[::-1]
            turn = len(values) - 1 - turn
            back = (material, tuple(flipped[turn:] + flipped[:turn]))
            if back in first and not has_back[first[back]]:
                keep[face] = False
                has_back[first[back]] = True
            else:
                first.setdefault(front, face)
        rings = {int(f): mesh.positions[mesh.corners[starts[f]:starts[f] + counts[f]]].astype(np.float64)
                 for f in np.flatnonzero(keep)}
        for face in shut_faces(rings):
            rings.pop(face)  # its back is another face: it needs none
        for face in np.flatnonzero(keep):
            if has_back[face]:
                self.paired.add(int(mesh.materials[face]))
            elif int(face) in rings:
                self.single.add(int(mesh.materials[face]))
        self.mesh, self.keep = mesh, keep
        self.corner_keep = np.repeat(keep, counts)

    def arrays(self, stripped):
        """(counts, corners, uvs, uv corners, materials): with the back faces taken out or not; a
        corner's UV is shared by the faces that agree on it (so the UV editor shows whole pieces)."""
        mesh = self.mesh
        faces = self.keep if stripped else np.ones(len(mesh.counts), dtype=bool)
        corners = self.corner_keep if stripped else np.ones(len(mesh.corners), dtype=bool)
        points, uv_corners = mesh.corners[corners], mesh.uv_corners[corners]
        textured = uv_corners != srts.NO_UV
        uvs = np.zeros((0, 2), dtype=np.float32)
        ids = np.full(len(uv_corners), -1, dtype=np.int64)
        if textured.any():
            used = mesh.uvs[uv_corners[textured]]
            keys = np.column_stack([points[textured].astype(np.int64), used.view(np.uint32).astype(np.int64)])
            _, index, inverse = np.unique(keys, axis=0, return_index=True, return_inverse=True)
            order = np.argsort(np.argsort(index))  # in the order they are first used
            uvs = used[np.sort(index)]
            ids[textured] = order[inverse.reshape(-1)]
        return mesh.counts[faces], points, uvs, ids, mesh.materials[faces]


# --------------------------------------------------------------------------------------
# The closed line


def _spline_points(controls, steps):
    """Points of the closed uniform cubic B-spline, ``steps`` per control point."""
    n = len(controls)
    t = (np.arange(steps) / steps)[:, None]
    basis = np.hstack([(1 - t) ** 3, 3 * t ** 3 - 6 * t ** 2 + 4, -3 * t ** 3 + 3 * t ** 2 + 3 * t + 1, t ** 3]) / 6
    index = (np.arange(n)[:, None] + np.arange(-1, 3)) % n
    return np.einsum("sk,nkd->nsd", basis, controls[index]).reshape(-1, controls.shape[1])


def _through(points):
    """Control points of the closed cubic B-spline that passes through the points."""
    n = len(points)
    wave = (4 + 2 * np.cos(2 * np.pi * np.arange(n) / n)) / 6
    return np.real(np.fft.ifft(np.fft.fft(points, axis=0) / wave[:, None], axis=0))


def closed_curve(points, tolerance=CURVE_TOLERANCE_M):
    """Control points of a smooth closed curve through a closed line of points, with as few as keep
    it within ``tolerance`` of every point. The curve begins at the line's first point."""
    points = np.asarray(points, dtype=np.float64)
    closed = np.vstack([points, points[:1]])
    travelled = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(closed, axis=0), axis=1))])
    length = travelled[-1]

    def pick(n):
        at = np.arange(n) * length / n
        return _through(np.stack([np.interp(at, travelled, closed[:, k]) for k in range(closed.shape[1])], axis=1))

    def off(controls):
        steps = max(2, int(math.ceil(length / len(controls) / 0.05)))
        line = _spline_points(controls, steps)
        worst = 0.0
        for k, p in enumerate(points):
            near = int(round(travelled[k] / length * len(line)))
            window = line[np.arange(near - 60, near + 61) % len(line)]
            a, b = window[:-1], np.diff(window, axis=0)
            along = np.clip(((p - a) * b).sum(1) / np.maximum((b * b).sum(1), 1e-18), 0, 1)
            worst = max(worst, float(np.linalg.norm(a + along[:, None] * b - p, axis=1).min()))
        return worst

    for spacing in (10, 8, 6, 5, 4, 3, 2):
        n = max(8, int(round(length / spacing)))
        if n >= len(points):
            continue
        controls = pick(n)
        if off(controls) <= tolerance:
            return controls
    return _through(points)


def _make_curve(curve, parent, name):
    controls = closed_curve(curve.points) if curve.closed and len(curve.points) >= 8 else np.asarray(curve.points)
    scale = om.MDistance.uiToInternal(1.0)
    fn = om.MFnNurbsCurve()
    if curve.closed and len(curve.points) >= 8:
        # a span between neighbours: the curve starts where the second control point pulls it
        controls = np.vstack([controls[-1:], controls, controls[:2]])
        n = len(controls) - 3
        transform = fn.create(om.MPointArray((controls * scale).tolist()), list(range(-2, n + 3)), 3,
                              om.MFnNurbsCurve.kPeriodic, False, True)
    else:
        controls = np.vstack([controls, controls[:1]]) if curve.closed else controls
        transform = fn.create(om.MPointArray((controls * scale).tolist()), list(range(len(controls))), 1,
                              om.MFnNurbsCurve.kClosed if curve.closed else om.MFnNurbsCurve.kOpen, False, True)
    path = om.MFnDagNode(transform).fullPathName()
    path = cmds.ls(cmds.parent(path, parent), long=True)[0]
    return cmds.ls(cmds.rename(path, name), long=True)[0]


# --------------------------------------------------------------------------------------


def _set_prop(node, attr, value):
    """Adds a user attribute for a prop: on/off for 1 and 0, else text."""
    if not cmds.attributeQuery(attr, node=node, exists=True):
        if value in ("0", "1"):
            cmds.addAttr(node, longName=attr, attributeType="bool", keyable=False)
            cmds.setAttr(f"{node}.{attr}", edit=True, channelBox=True)
        else:
            cmds.addAttr(node, longName=attr, dataType="string")
    if cmds.getAttr(f"{node}.{attr}", type=True) == "string":
        cmds.setAttr(f"{node}.{attr}", str(value), type="string")
    else:
        cmds.setAttr(f"{node}.{attr}", float(value))


def _attr_name(prop):
    names = {prop_: attr for attr, prop_ in cv.MATERIAL_PROPS.items()}
    return names.get(prop, cv.ATTR_PREFIX + prop[:1].upper() + prop[1:])


class _Importer:
    def __init__(self, scene, texture_folder, place, log):
        self.scene, self.folder, self.place, self.log = scene, texture_folder, place, log
        self.groups = {}  # (role, group names...) -> full path
        self.engines = {}  # material index -> shading group
        self.files = {}  # (hash, with alpha, frames) -> file node
        self.file_names = set()
        self.geometry = {mesh.id: Geometry(mesh) for mesh in scene.meshes}
        self.two_sided = self._two_sided()
        self.shapes = {}  # mesh id -> (shape MObject, its transform's path)
        self.stats = defaultdict(int)

    def _two_sided(self):
        """The materials drawn from both sides: those with baked back faces."""
        return {m for g in self.geometry.values() for m in g.paired}

    # ------------------------------------------------------------------- groups

    def group(self, role, names):
        key = (role,)
        path = self.groups.get(key)
        if path is None:
            path = self.groups[key] = tools.role_group(role, self.root)
        for name in names:
            key += (name,)
            if key not in self.groups:
                made = cmds.createNode("transform", name=node_name(name), parent=path, skipSelect=True)
                self.groups[key] = cmds.ls(made, long=True)[0] if len(cmds.ls(made)) == 1 else f"{path}|{made.rsplit('|', 1)[-1]}"
            path = self.groups[key]
        return path

    # ------------------------------------------------------------------- materials

    def _file_node(self, texture, alpha, frames=1):
        key = (texture.hash, alpha, frames)
        if key in self.files:
            return self.files[key]
        # (the pictures of a packed scene have no names)
        file_name = os.path.basename(texture.name.replace("\\", "/")) or f"picture_{srts.hash_hex(texture.hash)}"
        base = node_name(os.path.splitext(file_name)[0])
        name, n = base, 2
        while name.lower() in self.file_names:
            name, n = f"{base}_{n}", n + 1
        self.file_names.add(name.lower())
        path = os.path.join(self.folder, name + ".png").replace("\\", "/")
        pixels = np.frombuffer(texture.rgba, dtype=np.uint8).reshape(texture.height, texture.width, 4)
        tx.save_png(path, pixels, alpha)
        node = cmds.shadingNode("file", asTexture=True, isColorManaged=True, name=name + "_file")
        place = cmds.shadingNode("place2dTexture", asUtility=True, name=name + "_place2d")
        for attr in _PLACE2D:
            cmds.connectAttr(f"{place}.{attr}", f"{node}.{attr}")
        cmds.connectAttr(place + ".outUV", node + ".uvCoord")
        cmds.connectAttr(place + ".outUvFilterSize", node + ".uvFilterSize")
        if frames > 1:  # the viewport shows the first frame, the strip's top (the game goes by the mesh's UVs alone)
            cmds.setAttr(place + ".repeatV", 1 / frames)
            cmds.setAttr(place + ".offsetV", 1 - 1 / frames)
        cmds.setAttr(node + ".fileTextureName", path, type="string")
        self.files[key] = node
        return node

    def engine(self, index):
        """The shading group of a material of the file."""
        if index in self.engines:
            return self.engines[index]
        material = self.scene.materials[index]
        name = node_name(re.sub(r"\.(png|jpg|tga|tif)\b", "", material.name))
        shader = cmds.shadingNode("lambert", asShader=True, name=name)
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=shader + "SG")
        cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
        # half lit by itself: the pictures are seen at any angle, the shapes still read, white stays white
        cmds.setAttr(shader + ".ambientColor", 0.5, 0.5, 0.5, type="double3")
        cmds.setAttr(shader + ".diffuse", 0.5)
        cmds.setAttr(shader + ".color", *(c / 255 for c in material.colour[:3]), type="double3")
        texture = self.scene.textures.get(material.texture)
        holes = material.props.get("kind", "") in ("cutout", "blend") or (
            "kind" not in material.props and texture is not None and bool(texture.flags & srts.TEXTURE_HAS_ALPHA))
        if texture is not None:
            node = self._file_node(texture, holes, cv.frame_count(material.props.get("frames", 1)) or 1)
            cmds.connectAttr(node + ".outColor", shader + ".color")
            if holes:
                cmds.connectAttr(node + ".outTransparency", shader + ".transparency")
        props = dict(material.props)
        if index in self.two_sided:
            props["double"] = "1"
        for prop, value in props.items():
            attr = _attr_name(prop)
            if attr == cv.DOUBLE_ATTR:
                tools.set_material_attribute([shader], attr, value == "1")
            elif attr in (cv.KIND_ATTR, cv.ROAD_KIND_ATTR, cv.REFLECTION_ATTR):
                tools.set_material_attribute([shader], attr, value)
            else:
                _set_prop(shader, attr, value)
        self.engines[index] = engine
        self.stats["materials"] += 1
        return engine

    # ------------------------------------------------------------------- objects

    def _sidedness(self, geometry):
        """(take the baked backs out, the object's own srDoubleSided or None)."""
        if geometry.paired:
            # every face of a two-sided material gets a back from the game, so a mesh that has them
            # for some faces only keeps its own
            if geometry.single & self.two_sided:
                return False, False
            return True, None
        return False, (False if geometry.single & self.two_sided else None)

    def mesh_node(self, node):
        groups, name = self.place(node)
        parent = self.group(node.role, groups)
        geometry = self.geometry[node.mesh]
        stripped, own = self._sidedness(geometry)
        if node.mesh in self.shapes:
            transform = cmds.createNode("transform", name=node_name(name), parent=parent, skipSelect=True)
            path = om.MSelectionList().add(f"{parent}|{transform.rsplit('|', 1)[-1]}").getDagPath(0)
            om.MFnDagNode(path).addChild(self.shapes[node.mesh], om.MFnDagNode.kNextPos, True)
            self.stats["instances"] += 1
        else:
            path = self._new_shape(node, geometry, stripped, parent, name)
        full = path.fullPathName()
        matrix = np.asarray(node.matrix, dtype=np.float64).copy()
        matrix[3, :3] *= om.MDistance.uiToInternal(1.0)
        if np.allclose(matrix, np.eye(4), atol=0):
            self._pivot_in_place(path, geometry.mesh)
        else:
            om.MFnTransform(path).setTransformation(om.MTransformationMatrix(om.MMatrix(matrix.ravel().tolist())))
        self._assign(path, geometry, stripped)
        props = dict(node.props)
        _, known_as = split_known_as(node.name)
        if known_as:
            _set_prop(full, cv.NAME_ATTR, known_as)
        if own is not None:
            props.setdefault("double", "1" if own else "0")
        for prop, value in props.items():
            _set_prop(full, _attr_name(prop), value)
        self.stats["objects"] += 1
        return full

    def _new_shape(self, node, geometry, stripped, parent, name):
        counts, corners, uvs, uv_ids, _ = geometry.arrays(stripped)
        scale = om.MDistance.uiToInternal(1.0)
        points = om.MPointArray((geometry.mesh.positions.astype(np.float64) * scale).tolist())
        transform = cmds.createNode("transform", name=node_name(name), parent=parent, skipSelect=True)
        path = om.MSelectionList().add(f"{parent}|{transform.rsplit('|', 1)[-1]}").getDagPath(0)
        fn = om.MFnMesh()
        shape = fn.create(points, counts.tolist(), corners.tolist(), parent=path.node())
        if len(uvs):
            fn.setUVs(uvs[:, 0].tolist(), uvs[:, 1].tolist())
            faces = np.repeat(np.arange(len(counts)), counts)
            textured = np.bincount(faces, weights=uv_ids < 0, minlength=len(counts)) == 0
            fn.assignUVs(np.where(textured, counts, 0).tolist(), uv_ids[textured[faces]].tolist())
        if fn.numPolygons != len(counts):
            self.log(f"{name}: Maya took {fn.numPolygons} of {len(counts)} faces")
        # flat faces, as the game shades them
        edges = range(fn.numEdges)
        fn.setEdgeSmoothings(list(edges), [False] * len(edges)) if hasattr(fn, "setEdgeSmoothings") else [
            fn.setEdgeSmoothing(e, False) for e in edges]
        fn.cleanupEdgeSmoothing()
        om.MFnDependencyNode(shape).setName(node_name(name) + "Shape")
        seen_from_behind = stripped or split_known_as(node.name)[1] == cv.NAME_SPRITE  # it turns to the eye in the game
        shape_path = om.MDagPath(path)
        shape_path.extendToShape()
        full = shape_path.fullPathName()
        cmds.setAttr(full + ".doubleSided", bool(seen_from_behind))
        self.shapes[node.mesh] = shape
        self.stats["shapes"] += 1
        self.stats["faces"] += fn.numPolygons
        return path

    def _pivot_in_place(self, path, mesh):
        """An object modelled where it stands: its handle goes to its middle, on its foot."""
        low, high = mesh.positions.min(0), mesh.positions.max(0)
        middle = [(low[0] + high[0]) / 2, low[1], (low[2] + high[2]) / 2]
        cmds.xform(path.fullPathName(), worldSpace=True, pivots=[float(v) for v in middle])

    def _assign(self, path, geometry, stripped):
        materials = geometry.mesh.materials[geometry.keep] if stripped else geometry.mesh.materials
        used = np.unique(materials)
        shape = om.MDagPath(path)
        shape.extendToShape()
        full = shape.fullPathName()
        if len(used) == 1:
            cmds.sets(full, edit=True, forceElement=self.engine(int(used[0])))
            return
        for material in used:
            faces = np.flatnonzero(materials == material)
            runs = np.split(faces, np.flatnonzero(np.diff(faces) > 1) + 1)
            cmds.sets([f"{full}.f[{r[0]}:{r[-1]}]" for r in runs], edit=True, forceElement=self.engine(int(material)))

    def locator(self, locator):
        path, _ = split_known_as(locator.name)
        name = node_name(re.split(r"[|/]", path)[-1])
        if cv.role_from_group_name(name) is not None:
            name = name.lower() + "_line"
        made = cmds.spaceLocator(name=name)[0]
        made = cmds.ls(cmds.parent(made, self.group(locator.role, ())), long=True)[0]
        cmds.xform(made, matrix=np.asarray(locator.matrix, dtype=np.float64).ravel().tolist())
        cmds.setAttr(made + ".localScale", 3, 3, 3)
        for prop, value in locator.props.items():
            if prop not in ("type", "fov"):
                _set_prop(made, _attr_name(prop), value)
        return made

    def _reflections(self):
        """The materials no object wears: the car windows' reflections. Hidden cards hold them, so that
        Maya's clean-up does not take them for unused."""
        used = {int(m) for mesh in self.scene.meshes for m in np.unique(mesh.materials)}
        rest = [i for i, m in enumerate(self.scene.materials) if i not in used and "reflection" in m.props]
        if not rest:
            return
        group = cmds.createNode("transform", name=REFLECTIONS_GROUP, parent=self.root, skipSelect=True)
        group = f"{self.root}|{group.rsplit('|', 1)[-1]}"
        tools.set_role_attribute([group], cv.ROLE_NONE)
        for k, index in enumerate(rest):
            card = cmds.polyPlane(width=4, height=4, subdivisionsX=1, subdivisionsY=1, axis=(0, 0, 1),
                                  constructionHistory=False, name=node_name(self.scene.materials[index].name) + "_card")[0]
            card = cmds.ls(cmds.parent(card, group), long=True)[0]
            cmds.setAttr(card + ".translateX", 5.0 * k)
            cmds.sets(card, edit=True, forceElement=self.engine(index))
        cmds.setAttr(group + ".visibility", False)

    # ------------------------------------------------------------------- all

    def run(self):
        scene = self.scene
        self.root = tools.ensure_root()
        for prop, attr in (("name", cv.ROOT_NAME_ATTR), ("author", cv.ROOT_AUTHOR_ATTR)):
            cmds.setAttr(f"{self.root}.{attr}", scene.meta.get(prop, ""), type="string")
        for prop, value in scene.meta.items():
            if prop not in _META_SKIP and prop != "slot":
                attr = _attr_name(prop)
                if not cmds.attributeQuery(attr, node=self.root, exists=True):
                    cmds.addAttr(self.root, longName=attr, dataType="string")
                cmds.setAttr(f"{self.root}.{attr}", value, type="string")
        for role in cv.ROLE_GROUPS:
            self.group(role, ())
        for node in scene.nodes:
            if node.mesh >= 0:
                self.mesh_node(node)
        for curve in scene.curves:
            name = node_name(re.split(r"[|/]", curve.name)[-1])
            _make_curve(curve, self.group(curve.role, ()), name.lower() + "_curve" if cv.role_from_group_name(name) else name)
        for locator in scene.locators:
            self.locator(locator)
        self._reflections()
        self._view()
        cmds.select(clear=True)
        return dict(self.stats)

    def _view(self):
        """Cut-outs as holes, colours as in the pictures, the camera behind the start."""
        cmds.setAttr("hardwareRenderingGlobals.transparencyAlgorithm", 5)  # alpha cut
        if "Un-tone-mapped (sRGB)" in (cmds.colorManagementPrefs(query=True, viewTransformNames=True) or ()):
            cmds.colorManagementPrefs(edit=True, viewTransformName="Un-tone-mapped (sRGB)")
        for start in [loc for loc in self.scene.locators if loc.role == cv.ROLE_START][:1]:
            matrix = np.asarray(start.matrix, dtype=np.float64)
            ahead = matrix[2, :3] / np.linalg.norm(matrix[2, :3])
            eye = matrix[3, :3] - ahead * 25 + (0, 9, 0)
            turn = math.degrees(math.atan2(-ahead[0], -ahead[2]))
            cmds.xform("persp", worldSpace=True, translation=eye.tolist(), rotation=(-12, turn, 0))
            cmds.setAttr("perspShape.centerOfInterest", 30)
        for camera in ("perspShape", "topShape", "frontShape", "sideShape"):
            cmds.setAttr(camera + ".farClipPlane", 10000)
        cmds.setAttr("perspShape.nearClipPlane", 0.2)
        cmds.setAttr("top.translateY", 2000)


def import_scene(scene, texture_folder, place=default_place, log=print):
    """Builds ``scene`` (srts.Scene) in the open, empty Maya scene, its pictures in
    ``texture_folder``. ``place(node)`` gives an object's groups (below its role's group) and its
    name. Returns what was made (counts)."""
    os.makedirs(texture_folder, exist_ok=True)
    texture_folder = os.path.abspath(texture_folder)
    return _Importer(scene, texture_folder, place, log).run()
