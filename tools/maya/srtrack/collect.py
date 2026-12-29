"""Collects the SR_TRACK hierarchy of the open Maya scene into an srts.Scene.

What is collected (docs/06-track-editor.md, "Maya scene conventions"):

* meshes: object-space positions, the current UV set, corners per face and one material
  per face; one NODE per placed shape with its world matrix. A shape instanced under
  several transforms becomes one MESH used by several NODEs, and so do separate shapes with
  identical data (duplicates), compared by a content hash;
* NURBS curves, sampled in world space at most CURVE_STEP_M apart;
* locators and cameras (world matrices; cameras add their field of view);
* materials (one per shading group: the shader's colour texture, colour and sr* attributes)
  and their textures (through a TextureCache); also the shaders with an srReflection
  attribute (the car windows' reflections), whether an object wears them or not.

An object's srName attribute is the name the game knows it by ("sprite", "lag", ...): it is
sent behind the object's path ("|SR_TRACK|SCENERY|people|man_1||sprite").

srName, srShade and srDoubleSided on a group count for the objects below it that have no such
attribute themselves. An object without srShade is shaded where most objects with its pictures
are (two combined houses: Maya's Combine drops the attributes).

Roles come from the topmost role group above a node (ROAD, SCENERY, ...; below it, an object
or a group may have any name) unless an srRole attribute on the node or on a group above it
says otherwise. Hidden nodes (visibility,
display layers, draw overrides, LOD visibility) and intermediate objects are skipped.

Units: lengths go out in Maya's current linear unit (1 unit = 1 m by convention), while
the API works in centimetres internally, so positions and translations are converted with
MDistance.internalToUI.

Bulk API calls and numpy only: no per-vertex or per-face Python loops.
"""

import hashlib
import itertools
import math
import os
import time
from dataclasses import dataclass, field

import numpy as np
import maya.api.OpenMaya as om
import maya.cmds as cmds

from . import __version__
from . import conventions as cv
from . import srts
from . import textures as tx
from .validate import ERROR, INFO, WARNING, Issue, names

_TEXTURE_NODE_ATTRS = {"file": "fileTextureName", "psdFileTex": "fileTextureName", "aiImage": "filename"}
_COLOUR_ATTRS = ("baseColor", "color", "diffuseColor", "outColor")
_UPSTREAM_DEPTH = 8
_NO_MATERIAL = "(no material)"
# Shape types the collector looks at (a camera is checked before a locator).
_SHAPE_KINDS = (om.MFn.kMesh, om.MFn.kNurbsCurve, om.MFn.kNurbsSurface, om.MFn.kCamera, om.MFn.kLocator)


class CollectError(Exception):
    """The scene cannot be collected at all (no SR_TRACK, several SR_TRACK roots)."""


@dataclass
class CollectResult:
    scene: srts.Scene
    issues: list
    stats: dict = field(default_factory=dict)


def find_roots():
    """Full DAG paths of every SR_TRACK group in the scene (any namespace)."""
    return [p for p in cmds.ls("*" + cv.ROOT_NAME, recursive=True, long=True, type="transform") or []
            if cv.is_root_name(p)]


def find_root():
    """Full DAG path of the scene's SR_TRACK group; CollectError if there is none or several."""
    roots = find_roots()
    if not roots:
        raise CollectError(f"No {cv.ROOT_NAME} group in the scene. Click 'Create track template' (or group the "
                           f"track under a group called {cv.ROOT_NAME}).")
    if len(roots) > 1:
        raise CollectError(f"{len(roots)} {cv.ROOT_NAME} groups ({', '.join(roots)}): keep one, rename or delete "
                           "the others.")
    return roots[0]


def client_name():
    """The client string sent in META and HELLO, e.g. 'maya 2025 srtrack 1.0.0'."""
    return f"maya {cmds.about(version=True)} srtrack {__version__}"


def collect(texture_cache=None, root=None):
    """Collects the track below ``root`` (default: find_root()). Returns a CollectResult whose
    issues are the problems only visible in Maya; run validate.validate() on the scene for
    the rest."""
    start = time.perf_counter()
    collector = _Collector(texture_cache or tx.TextureCache())
    collector.run(root or find_root())
    result = collector.result()
    result.stats["ms"] = (time.perf_counter() - start) * 1000.0
    return result


def _digest(*arrays):
    hasher = hashlib.blake2b(digest_size=16)
    for array in arrays:
        hasher.update(np.int64(len(array)).tobytes())
        hasher.update(np.ascontiguousarray(array).tobytes())
    return hasher.digest()


def _uints(values):
    return np.fromiter(values, dtype=np.uint32, count=len(values))


def _matrix(mmatrix, scale):
    """MMatrix (internal units) -> (4, 4) float32 with the translation in UI units."""
    matrix = np.array(list(mmatrix), dtype=np.float64).reshape(4, 4)
    matrix[3, :3] *= scale
    return matrix.astype(np.float32)


def _parent_path(path):
    parent = om.MDagPath(path)
    parent.pop()
    return parent


def _attr_value(node, attr):
    """An attribute as a prop value (enums as their label, bools as 1/0)."""
    value = cmds.getAttr(f"{node}.{attr}", asString=True) if cmds.attributeQuery(attr, node=node, enum=True) \
        else cmds.getAttr(f"{node}.{attr}")
    if isinstance(value, list):  # compound (e.g. a colour): [(r, g, b)]
        value = ",".join(srts.format_prop_value(float(v)) for v in (value[0] if value else ()))
    return value


def _user_props(node, skip=(cv.ROLE_ATTR,)):
    """Props from the node's user attributes named sr<Name> (srArrow -> arrow)."""
    props = {}
    for attr in cmds.listAttr(node, userDefined=True) or ():
        if attr.startswith(cv.ATTR_PREFIX) and len(attr) > len(cv.ATTR_PREFIX) and attr not in skip:
            value = _attr_value(node, attr)
            if value is not None and value != "":
                props[cv.prop_name(attr)] = value
    return props


@dataclass
class _Geometry:
    name: str
    positions: np.ndarray
    uvs: np.ndarray
    counts: np.ndarray
    corners: np.ndarray
    uv_corners: np.ndarray
    digest: bytes


class _Collector:
    def __init__(self, texture_cache):
        self.root = None
        self.textures_cache = texture_cache
        self.scale = om.MDistance.internalToUI(1.0)
        scene_file = cmds.file(query=True, sceneName=True) or ""
        self.scene_file = scene_file
        self.scene_dir = os.path.dirname(scene_file) if scene_file else None
        self.issues = []
        self.scene = srts.Scene()
        self.material_index = {}  # shading engine name -> index in scene.materials
        self.default_material = None
        self.geometry = {}  # shape UUID -> _Geometry
        self.mesh_ids = {}  # content digest -> mesh id
        self.roles = {}  # transform full path -> role id, -1 = no role group above
        self.given = {}  # transform full path -> the INHERITED props that hold there
        self.own = {}  # transform full path -> its own sr* props (only where there are any)
        self.unassigned = []
        self.texture_warnings = set()
        self.static_attributes = {}  # node type -> attribute count without added attributes

    # ----------------------------------------------------------------------- traversal

    def run(self, root):
        self.root = root
        self.scene.meta = self._meta(root)
        self.textures_cache.reset_counters()
        selection = om.MSelectionList()
        selection.add(root)
        root_path = selection.getDagPath(0)
        if not root_path.isVisible():
            self.issues.append(Issue(ERROR, f"{cv.ROOT_NAME} is hidden: nothing below it is sent. Show it.", (root,)))
            return
        dag = om.MItDag()
        dag.reset(root_path, om.MItDag.kDepthFirst, om.MFn.kInvalid)
        while not dag.isDone():
            path = dag.getPath()
            if path.hasFn(om.MFn.kTransform):
                if path.isVisible():
                    self._transform(path)
                else:
                    dag.prune()
            elif path.isVisible() and not om.MFnDagNode(path).isIntermediateObject:
                self._shape(path)
            dag.next()
        self._reflections()

    def _role_override(self, path):
        node = om.MFnDependencyNode(path.node())
        if not node.hasAttribute(cv.ROLE_ATTR):
            return None
        name = path.fullPathName()
        value = str(_attr_value(name, cv.ROLE_ATTR) or "").strip().lower()
        if not value:
            return None
        if value not in cv.ROLE_IDS:
            self.issues.append(Issue(WARNING, f"{cv.short_name(name)}: unknown srRole '{value}' ignored (use one of "
                                              f"{', '.join(cv.ROLE_IDS)}).", (name,)))
            return None
        return cv.ROLE_IDS[value]

    def _transform(self, path):
        name = path.fullPathName()
        if name == self.root:
            role = -1
            self.given[name] = {}  # the root's srName is the track's name
        else:
            above = _parent_path(path).fullPathName()
            role = self.roles.get(above, -1)
            if role == -1:
                group_role = cv.role_from_group_name(om.MFnDependencyNode(path.node()).name())
                role = -1 if group_role is None else group_role
            self._inherit(path, name, self.given.get(above, {}))
        override = self._role_override(path)
        self.roles[name] = role if override is None else override

    def _inherit(self, path, name, given):
        own = self._node_props(path)
        if own or self._has_added(path):
            self.own[name] = own
            node = om.MFnDependencyNode(path.node())
            # an attribute of its own counts even when it is empty or off
            given = {prop: value for prop, value in given.items() if not node.hasAttribute(cv.INHERITED[prop])}
            given.update((prop, value) for prop, value in own.items() if prop in cv.INHERITED)
        self.given[name] = given

    def _has_added(self, path):
        """The node has attributes that its type has not."""
        node = om.MFnDependencyNode(path.node())
        static = self.static_attributes.get(node.typeName)
        if static is None:
            static = self.static_attributes[node.typeName] = om.MNodeClass(node.typeName).attributeCount
        return node.attributeCount() > static

    def _node_props(self, path):
        """Props of a DAG node's sr* attributes. Only nodes with added attributes are listed
        (listAttr per node is the slowest call when thousands of trees are placed)."""
        return _user_props(path.fullPathName()) if self._has_added(path) else {}

    def _shape(self, path):
        kind = next((k for k in _SHAPE_KINDS if path.hasFn(k)), None)
        if kind is None:
            return
        transform = _parent_path(path)
        override = self._role_override(path)
        role = self.roles.get(transform.fullPathName(), -1) if override is None else override
        if role == -1:
            self.unassigned.append(transform.fullPathName())
        elif role == cv.ROLE_NONE:
            return
        elif kind == om.MFn.kMesh:
            self._mesh(path, transform, role)
        elif kind == om.MFn.kNurbsCurve:
            self._curve(path, transform, role)
        elif kind == om.MFn.kNurbsSurface:
            name = transform.fullPathName()
            self.issues.append(Issue(WARNING, f"{cv.short_name(name)} is a NURBS surface and is not sent: convert "
                                              "it to polygons (Modify > Convert > NURBS to Polygons).", (name,)))
        else:
            self._locator(path, transform, role)

    # ----------------------------------------------------------------------- meshes

    def _geometry_of(self, path):
        node = om.MFnDependencyNode(path.node())
        key = node.uuid().asString()
        if key in self.geometry:
            return self.geometry[key]
        mesh = om.MFnMesh(path)
        points = mesh.getPoints(om.MSpace.kObject)
        positions = np.fromiter(itertools.chain.from_iterable(points), dtype=np.float64, count=len(points) * 4)
        positions = (positions.reshape(-1, 4)[:, :3] * self.scale).astype(np.float32)
        face_counts, face_vertices = mesh.getVertices()
        counts = _uints(face_counts)
        corners = _uints(face_vertices)
        uv_set = mesh.currentUVSetName()
        if uv_set:
            u, v = mesh.getUVs(uv_set)
            uvs = np.empty((len(u), 2), dtype=np.float32)
            uvs[:, 0] = np.fromiter(u, dtype=np.float32, count=len(u))
            uvs[:, 1] = np.fromiter(v, dtype=np.float32, count=len(v))
            uv_counts, uv_ids = mesh.getAssignedUVs(uv_set)
            uv_counts = _uints(uv_counts)
            uv_ids = _uints(uv_ids)
            if len(uv_ids) == len(corners):
                uv_corners = uv_ids
            else:
                uv_corners = np.full(len(corners), srts.NO_UV, dtype=np.uint32)
                uv_corners[np.repeat(uv_counts > 0, counts)] = uv_ids
        else:
            uvs = np.zeros((0, 2), dtype=np.float32)
            uv_corners = np.full(len(corners), srts.NO_UV, dtype=np.uint32)
        geometry = _Geometry(node.name(), positions, uvs, counts, corners, uv_corners,
                             _digest(positions, uvs, counts, corners, uv_corners))
        self.geometry[key] = geometry
        return geometry

    def _mesh(self, path, transform, role):
        geometry = self._geometry_of(path)
        if not len(geometry.counts):
            return
        shading_engines, face_sets = om.MFnMesh(path).getConnectedShaders(path.instanceNumber())
        lookup = [self._material(sg) for sg in shading_engines]
        face_sets = np.fromiter(face_sets, dtype=np.int64, count=len(face_sets))
        if (face_sets < 0).any() or not lookup:
            lookup.append(self._fallback_material())
            face_sets[face_sets < 0] = len(lookup) - 1
        materials = np.array(lookup, dtype=np.uint32)[face_sets]
        key = _digest(np.frombuffer(geometry.digest, dtype=np.uint8), materials)
        mesh_id = self.mesh_ids.get(key)
        if mesh_id is None:
            mesh_id = self.mesh_ids[key] = len(self.scene.meshes)
            self.scene.meshes.append(srts.Mesh(mesh_id, geometry.name, geometry.positions, geometry.uvs,
                                               geometry.counts, materials, geometry.corners, geometry.uv_corners))
        path_name = name = transform.fullPathName()
        props = {**self.own.get(name, {}), **self.given.get(name, {})}
        known_as = str(props.pop("name", "")).strip()
        if known_as:
            name = f"{name}{cv.NAME_MARK}{known_as}"
        self.scene.nodes.append(srts.Node(name, role, mesh_id, _matrix(path.inclusiveMatrix(), self.scale), props,
                                          path_name))

    def _shade_like_the_rest(self):
        """Scenery without a word on srShade is shaded where most objects with its pictures are."""
        worn = [np.unique(mesh.materials) for mesh in self.scene.meshes]
        shaded, plain = (np.zeros(len(self.scene.materials), dtype=np.int64) for _ in range(2))
        kept = np.zeros(len(self.scene.materials), dtype=bool)  # worn by an object that says off, or is no scenery
        unsaid = []
        for node in self.scene.nodes:
            if node.role != cv.ROLE_SCENERY or str(node.props.get("shade", "1")) in ("0", "False", "false"):
                kept[worn[node.mesh]] = True
            elif "shade" in node.props:
                shaded[worn[node.mesh]] += 1
            else:
                plain[worn[node.mesh]] += 1
                unsaid.append(node)
        follow = (shaded > plain) & ~kept
        same = [node for node in unsaid if follow[worn[node.mesh]].all()]
        for node in same:
            node.props["shade"] = 1
        if same:
            paths = [node.shown for node in same]
            self.issues.append(Issue(INFO, f"{len(same)} objects without {cv.SHADE_ATTR} are shaded by the sun like "
                                           f"the others with their pictures: {names(paths)}. Set {cv.SHADE_ATTR} off "
                                           "on an object to keep it as painted.", tuple(paths)))

    # ----------------------------------------------------------------------- materials

    def _fallback_material(self):
        if self.default_material is None:
            self.default_material = len(self.scene.materials)
            self.scene.materials.append(srts.Material(_NO_MATERIAL))
        return self.default_material

    def _material(self, shading_engine):
        engine = om.MFnDependencyNode(shading_engine).name()
        if engine in self.material_index:
            return self.material_index[engine]
        index = self.material_index[engine] = len(self.scene.materials)
        shader = self._shader_of(engine)
        if shader is None:
            self.issues.append(Issue(WARNING, f"Shading group {engine} has no surface shader: its faces get a "
                                              "flat grey material."))
            self.scene.materials.append(srts.Material(engine))
            return index
        self.scene.materials.append(self._shader_material(shader))
        return index

    def _reflections(self):
        """The materials with srReflection that no collected object wears."""
        collected = {material.name for material in self.scene.materials}
        for shader in cmds.ls(f"*.{cv.REFLECTION_ATTR}", recursive=True, objectsOnly=True) or ():
            if shader in collected or not _attr_value(shader, cv.REFLECTION_ATTR):
                continue
            material = self._shader_material(shader)
            if "reflection" in material.props:
                self.scene.materials.append(material)

    def _shader_material(self, shader):
        material = srts.Material(shader, props=self._material_props(shader))
        colour_attr = next((a for a in _COLOUR_ATTRS if cmds.attributeQuery(a, node=shader, exists=True)), None)
        if colour_attr:
            material.colour = self._display_colour(cmds.getAttr(f"{shader}.{colour_attr}")[0])
            texture_node = self._texture_node(f"{shader}.{colour_attr}")
            if texture_node:
                self._texture(material, texture_node)
        return material

    @staticmethod
    def _shader_of(engine):
        for attr in ("surfaceShader", "aiSurfaceShader"):
            if cmds.attributeQuery(attr, node=engine, exists=True):
                shaders = cmds.listConnections(f"{engine}.{attr}", source=True, destination=False)
                if shaders:
                    return shaders[0]
        return None

    def _material_props(self, shader):
        props = _user_props(shader, skip=())
        checks = (("kind", cv.KIND_ATTR, cv.KIND_VALUES), ("roadkind", cv.ROAD_KIND_ATTR, cv.ROAD_KIND_VALUES),
                  ("reflection", cv.REFLECTION_ATTR, cv.REFLECTION_VALUES))
        for prop, attr, allowed in checks:
            if prop not in props:
                continue
            value = str(props[prop]).strip().lower()
            if value in ("", cv.KIND_AUTO):
                del props[prop]
            elif value not in allowed:
                self.issues.append(Issue(WARNING, f"Material {shader}: {attr} '{value}' is not one of "
                                                  f"{', '.join(allowed)}; the default is used."))
                del props[prop]
            else:
                props[prop] = value
        if "frames" in props:
            frames = cv.frame_count(props["frames"])
            if frames is None:
                self.issues.append(Issue(WARNING, f"Material {shader}: {cv.FRAMES_ATTR} '{props['frames']}' is not a "
                                                  f"number of frames (1 to {cv.MAX_FRAMES}); the picture stands still."))
                del props["frames"]
            else:
                props["frames"] = frames
        if "double" in props:
            props["double"] = "1" if str(props["double"]) not in ("0", "False", "false", "") else "0"
        return props

    @staticmethod
    def _display_colour(rgb):
        """A shader colour as the swatch shows it, as RGBA8 (colour management applied)."""
        if cmds.colorManagementPrefs(query=True, cmEnabled=True):
            rgb = cmds.colorManagementConvert(toDisplaySpace=list(rgb))
        return tuple(int(round(min(max(c, 0.0), 1.0) * 255)) for c in rgb) + (255,)

    @staticmethod
    def _texture_node(plug):
        """The nearest file texture node upstream of a shader plug (through any utility nodes)."""
        frontier = cmds.listConnections(plug, source=True, destination=False) or []
        seen = set()
        for _ in range(_UPSTREAM_DEPTH):
            following = []
            for node in frontier:
                if node in seen:
                    continue
                seen.add(node)
                if cmds.nodeType(node) in _TEXTURE_NODE_ATTRS:
                    return node
                following += cmds.listConnections(node, source=True, destination=False) or []
            if not following:
                return None
            frontier = following
        return None

    def _texture(self, material, node):
        raw = cmds.getAttr(f"{node}.{_TEXTURE_NODE_ATTRS[cmds.nodeType(node)]}") or ""
        if cmds.attributeQuery("defaultColor", node=node, exists=True):
            material.colour = self._display_colour(cmds.getAttr(f"{node}.defaultColor")[0])
        if cmds.attributeQuery("uvTilingMode", node=node, exists=True) and cmds.getAttr(f"{node}.uvTilingMode"):
            self._texture_warning(material, node, "uses UV tiles (UDIM); one texture per material is supported")
            return
        if not raw:
            self._texture_warning(material, node, "has no image file")
            return
        path = tx.resolve_path(raw, self.scene_dir)
        if path is None:
            self._texture_warning(material, node, f"names a missing file: {raw}")
            return
        try:
            texture = self.textures_cache.get(path, material.props.get("frames", 1))
        except tx.TextureError as error:
            self._texture_warning(material, node, str(error))
            return
        material.texture = texture.hash
        self.scene.textures[texture.hash] = texture

    def _texture_warning(self, material, node, problem):
        if (material.name, problem) not in self.texture_warnings:
            self.texture_warnings.add((material.name, problem))
            self.issues.append(Issue(WARNING, f"Material {material.name}: file node {node} {problem}. "
                                              "The faces get a flat colour (the file node's default colour)."))

    # ----------------------------------------------------------------------- curves and locators

    def _curve(self, path, transform, role):
        curve = om.MFnNurbsCurve(path)
        start, end = curve.knotDomain
        world = np.array(list(path.inclusiveMatrix()), dtype=np.float64).reshape(4, 4)
        stretch = float(np.linalg.norm(world[:3, :3], axis=1).max()) * self.scale
        estimate = curve.length() * stretch
        dense = int(min(max(estimate * 4.0, 64.0), 400000.0))

        def evaluate(params):
            flat = itertools.chain.from_iterable(curve.getPointAtParam(p, om.MSpace.kWorld) for p in params)
            return np.fromiter(flat, dtype=np.float64, count=len(params) * 4).reshape(-1, 4)[:, :3] * self.scale

        params = np.linspace(start, end, dense + 1)
        travelled = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(evaluate(params), axis=0), axis=1))])
        closed = curve.form != om.MFnNurbsCurve.kOpen
        # 5 % margin: the dense polyline slightly underestimates the arc between samples.
        segments = max(1 if not closed else 3, int(math.ceil(travelled[-1] / (cv.CURVE_STEP_M * 0.95))))
        targets = np.linspace(0.0, travelled[-1], segments + 1)
        if closed:
            targets = targets[:-1]
        points = evaluate(np.interp(targets, travelled, params))
        name = transform.fullPathName()
        self.scene.curves.append(srts.Curve(name, role, closed, points.astype(np.float32),
                                            self._node_props(transform)))

    def _locator(self, path, transform, role):
        name = transform.fullPathName()
        props = self._node_props(transform)
        if path.hasFn(om.MFn.kCamera):
            props["type"] = "camera"
            props["fov"] = math.degrees(om.MFnCamera(path).horizontalFieldOfView())
        else:
            props["type"] = "locator"
        self.scene.locators.append(srts.Locator(name, role, _matrix(path.inclusiveMatrix(), self.scale), props))

    # ----------------------------------------------------------------------- result

    def _meta(self, root):
        props = _user_props(root)
        base = os.path.splitext(os.path.basename(self.scene_file))[0] if self.scene_file else "untitled"
        meta = {
            "name": props.pop("name", "") or base,
            "author": props.pop("author", ""),
            "source": self.scene_file,
            "units": "m",
            "up": "y",
            "client": client_name(),
        }
        meta.update(props)
        return meta

    def result(self):
        if self.unassigned:
            self.issues.append(Issue(WARNING, f"{len(self.unassigned)} objects are not in the game: they are under "
                                              f"{cv.ROOT_NAME}, but in no role group (ROAD, SCENERY, ...): "
                                              f"{names(self.unassigned)}. Move them into one.",
                                     tuple(self.unassigned)))
        self._shade_like_the_rest()
        scene = self.scene
        stats = {
            "nodes": len(scene.nodes),
            "meshes": len(scene.meshes),
            "triangles": sum(scene.meshes[n.mesh].triangle_count for n in scene.nodes),
            "unique_triangles": sum(m.triangle_count for m in scene.meshes),
            "materials": len(scene.materials),
            "textures": len(scene.textures),
            "textures_read": self.textures_cache.reads,
            "curves": len(scene.curves),
            "locators": len(scene.locators),
        }
        return CollectResult(scene, self.issues, stats)
