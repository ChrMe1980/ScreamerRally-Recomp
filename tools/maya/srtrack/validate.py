"""Checks on a collected track before it goes to the game, with messages that say what to fix.

validate() works on an srts.Scene (what is actually sent), so it needs no Maya and checks
exactly the data the converter will see. Problems only visible in Maya (missing texture
files, objects outside any role group, several SR_TRACK roots) are reported by the
collector with the same Issue type.

Levels: "error" stops a send, "warning" is sent anyway, "info" is a note.
"""

from collections import defaultdict
from dataclasses import dataclass

import numpy as np

from . import conventions as cv
from . import srts

ERROR, WARNING, INFO = "error", "warning", "info"
MAX_NAMES = 5  # node names quoted in one message
ZERO_AREA_M2 = 1e-6
TINY_ROAD_M = 20.0
HEIGHT_LIMIT_M = 3000.0


@dataclass
class Issue:
    level: str
    message: str
    nodes: tuple = ()  # full DAG paths the message is about (the panel selects them)


def names(paths):
    """'a, b, c and 4 more' from full DAG paths."""
    shorts = [cv.short_name(p) for p in paths]
    if len(shorts) <= MAX_NAMES:
        return ", ".join(shorts)
    return ", ".join(shorts[:MAX_NAMES]) + f" and {len(shorts) - MAX_NAMES} more"


def counts(issues):
    """(errors, warnings, infos)."""
    levels = [issue.level for issue in issues]
    return levels.count(ERROR), levels.count(WARNING), levels.count(INFO)


# --------------------------------------------------------------------------------------
# Geometry helpers (row-vector matrices: p_world = p @ M[:3, :3] + M[3, :3])


def _world_points(points, matrix):
    m = np.asarray(matrix, dtype=np.float64)
    return np.asarray(points, dtype=np.float64) @ m[:3, :3] + m[3, :3]


class _MeshFaces:
    """Per-face data of one mesh, computed once for all the nodes that use it."""

    def __init__(self, mesh):
        self.mesh = mesh
        counts = mesh.counts.astype(np.int64)
        self.starts = np.cumsum(counts) - counts
        positions = mesh.positions.astype(np.float64)
        corners = mesh.corners.astype(np.int64)
        following = np.arange(1, len(corners) + 1)
        following[self.starts + counts - 1] = self.starts  # last corner -> first of its face
        a, b = positions[corners], positions[corners[following]]
        # Newell's method: twice the vector area of every polygon, any corner count.
        self.vector_area = np.add.reduceat(np.cross(a, b), self.starts, axis=0) if len(counts) else np.zeros((0, 3))
        self.area = 0.5 * np.linalg.norm(self.vector_area, axis=1)
        self.edges = (corners, corners[following])

    def faces_without_uvs(self):
        missing = (self.mesh.uv_corners == srts.NO_UV).astype(np.int64)
        return np.add.reduceat(missing, self.starts) > 0 if len(self.starts) else np.zeros(0, bool)

    def world_normals_y(self, matrix):
        """y of the faces' world normals (normals transform by the inverse transpose)."""
        m = np.asarray(matrix, dtype=np.float64)[:3, :3]
        try:
            normal_matrix = np.linalg.inv(m).T
        except np.linalg.LinAlgError:
            return np.zeros(len(self.area))
        return self.vector_area @ normal_matrix[:, 1]

    def edge_problems(self):
        """(non-manifold edges, edges whose two faces disagree on the winding)."""
        a, b = self.edges
        keep = a != b
        a, b = a[keep], b[keep]
        top = int(max(a.max(initial=0), b.max(initial=0))) + 1
        undirected = np.minimum(a, b) * top + np.maximum(a, b)
        _, undirected_counts = np.unique(undirected, return_counts=True)
        _, directed_counts = np.unique(a * top + b, return_counts=True)
        return int((undirected_counts > 2).sum()), int((directed_counts > 1).sum())


# --------------------------------------------------------------------------------------


def validate(scene, thorough=True):
    """Checks a collected scene. ``thorough`` adds the slower topology checks
    (non-manifold edges, inconsistent winding)."""
    issues = []
    meshes = {mesh.id: mesh for mesh in scene.meshes}
    faces = {mesh.id: _MeshFaces(mesh) for mesh in scene.meshes}
    nodes_by_role = defaultdict(list)
    for node in scene.nodes:
        nodes_by_role[node.role].append(node)
    users = defaultdict(list)
    for node in scene.nodes:
        users[node.mesh].append(node.shown)

    _check_road(issues, nodes_by_role[cv.ROLE_ROAD], meshes, faces)
    unseen = [n.shown for role in (cv.ROLE_AILINE, cv.ROLE_START, cv.ROLE_CAMERA, cv.ROLE_PACENOTE)
              for n in nodes_by_role[role]]
    if unseen:
        issues.append(Issue(WARNING, f"{len(unseen)} meshes are not in the game: they are in a group for curves or "
                                     f"locators ({names(unseen)}). Put what is to be seen under SCENERY.",
                            tuple(unseen)))
    _check_bounds(issues, scene, meshes)
    _check_uvs(issues, scene, faces, users)
    _check_faces(issues, faces, users, thorough)
    _check_curves(issues, scene)
    _check_locators(issues, scene)
    if len(nodes_by_role[cv.ROLE_SKY]) > 1:
        sky = [node.shown for node in nodes_by_role[cv.ROLE_SKY]]
        issues.append(Issue(WARNING, f"{len(sky)} sky meshes ({names(sky)}): the game has one sky panorama; "
                                     "keep one mesh under SKY.", tuple(sky)))
    return issues


def _check_road(issues, road_nodes, meshes, faces):
    if not road_nodes:
        issues.append(Issue(ERROR, "No road: put the drivable meshes under SR_TRACK|ROAD (or give them "
                                   "srRole = road). The road is the one thing a track needs."))
        return
    points = np.concatenate([_world_points(meshes[n.mesh].positions, n.matrix) for n in road_nodes])
    extent = points.max(axis=0) - points.min(axis=0)
    if max(extent[0], extent[2]) < TINY_ROAD_M:
        issues.append(Issue(ERROR, f"The road is only {max(extent[0], extent[2]):.2f} m across. One unit of "
                                   f"Maya's current linear unit is one metre: is the track modelled to scale?",
                            tuple(n.shown for n in road_nodes)))
    down = []
    for node in road_nodes:
        normals_y = faces[node.mesh].world_normals_y(node.matrix)
        flipped = int((normals_y < 0).sum())
        if flipped:
            down.append((node.shown, flipped))
    if down:
        total = sum(n for _, n in down)
        issues.append(Issue(WARNING, f"{total} road faces face downwards in {names([d[0] for d in down])}: "
                                     "the game draws and drives the front side only. Reverse their normals "
                                     "(Mesh Display > Reverse).", tuple(d[0] for d in down)))


def _check_bounds(issues, scene, meshes):
    outside, bad, high = [], [], []
    furthest = 0.0
    placed = [(n.shown, _world_points(meshes[n.mesh].positions, n.matrix)) for n in scene.nodes if n.mesh in meshes]
    placed += [(c.name, np.asarray(c.points, dtype=np.float64)) for c in scene.curves]
    placed += [(loc.name, np.asarray(loc.matrix, dtype=np.float64)[3:4, :3]) for loc in scene.locators]
    for name, points in placed:
        if not len(points):
            continue
        if not np.isfinite(points).all():
            bad.append(name)
            continue
        reach = float(np.abs(points[:, [0, 2]]).max())
        if reach > cv.GRID_LIMIT_M:
            outside.append(name)
            furthest = max(furthest, reach)
        if float(np.abs(points[:, 1]).max()) > HEIGHT_LIMIT_M:
            high.append(name)
    if bad:
        issues.append(Issue(ERROR, f"Invalid (NaN or infinite) coordinates in {names(bad)}: delete history or "
                                   "rebuild these objects.", tuple(bad)))
    if outside:
        issues.append(Issue(ERROR, f"{names(outside)} reach {furthest:.0f} m from the origin: the game's grid ends "
                                   f"at ±{cv.GRID_LIMIT_M:.0f} m on x and z. Move the track towards the origin "
                                   "(or check the scale: 1 unit = 1 m).", tuple(outside)))
    if high:
        issues.append(Issue(WARNING, f"{names(high)} lie more than {HEIGHT_LIMIT_M:.0f} m above or below the "
                                     "origin: check the scale (1 unit = 1 m).", tuple(high)))


def _check_uvs(issues, scene, faces, users):
    textured = np.array([m.texture != 0 for m in scene.materials] or [False])
    for mesh_id, mesh_faces in faces.items():
        mesh = mesh_faces.mesh
        if not len(mesh.counts):
            continue
        if not np.isfinite(mesh.uvs).all():
            issues.append(Issue(ERROR, f"Invalid (NaN or infinite) UVs in {names(users[mesh_id])}: unwrap these "
                                       "objects again.", tuple(users[mesh_id])))
        without = mesh_faces.faces_without_uvs() & textured[np.minimum(mesh.materials, len(textured) - 1)]
        count = int(without.sum())
        if count:
            issues.append(Issue(WARNING, f"{count} textured faces have no UVs in {names(users[mesh_id])}: the "
                                         "texture cannot be placed. Unwrap them (current UV set) or give them "
                                         "a material without a texture.", tuple(users[mesh_id])))


def _check_faces(issues, faces, users, thorough):
    zero, ngons, non_manifold, flipped = [], 0, [], []
    for mesh_id, mesh_faces in faces.items():
        node_names = users[mesh_id]
        if (mesh_faces.area < ZERO_AREA_M2).any():
            zero.append((node_names, int((mesh_faces.area < ZERO_AREA_M2).sum())))
        ngons += int((mesh_faces.mesh.counts > 4).sum()) * len(node_names)
        if thorough and len(mesh_faces.mesh.counts):
            bad_edges, bad_winding = mesh_faces.edge_problems()
            if bad_edges:
                non_manifold.append((node_names, bad_edges))
            if bad_winding:
                flipped.append((node_names, bad_winding))
    for found, text in (
        (zero, "zero-area faces in {}: they are invisible and can confuse collisions. "
               "Mesh > Cleanup (zero area faces) removes them."),
        (non_manifold, "non-manifold edges (shared by more than two faces) in {}. "
                       "Mesh > Cleanup (non-manifold geometry) finds them."),
        (flipped, "edges between faces with opposite normals in {}: some faces face the wrong way. "
                  "Mesh Display > Conform fixes the winding."),
    ):
        if found:
            paths = [p for node_names, _ in found for p in node_names]
            total = sum(n for _, n in found)
            issues.append(Issue(WARNING, f"{total} " + text.format(names(paths)), tuple(paths)))
    if ngons:
        issues.append(Issue(INFO, f"{ngons} faces have more than four corners: fine, the converter "
                                  "triangulates them."))


def _check_curves(issues, scene):
    lines = [c for c in scene.curves if c.role == cv.ROLE_AILINE]
    if len(lines) > 1:
        issues.append(Issue(ERROR, f"{len(lines)} AI lines ({names([c.name for c in lines])}): keep one curve "
                                   "under AI_LINE.", tuple(c.name for c in lines)))
    for line in lines:
        if not line.closed:
            issues.append(Issue(ERROR, f"The AI line {cv.short_name(line.name)} is open: it must be a closed loop "
                                       "in the direction of travel (Curves > Open/Close).", (line.name,)))
        points = np.asarray(line.points, dtype=np.float64)
        length = float(np.linalg.norm(np.diff(points, axis=0), axis=1).sum()) if len(points) > 1 else 0.0
        if length < 50.0:
            issues.append(Issue(WARNING, f"The AI line {cv.short_name(line.name)} is only {length:.1f} m long: "
                                         "check the scale (1 unit = 1 m).", (line.name,)))


def _check_locators(issues, scene):
    starts = [loc for loc in scene.locators if loc.role == cv.ROLE_START]
    if len(starts) > 1:
        issues.append(Issue(ERROR, f"{len(starts)} start locators ({names([s.name for s in starts])}): keep one "
                                   "locator under START.", tuple(s.name for s in starts)))
    notes = [loc.name for loc in scene.locators if loc.role == cv.ROLE_PACENOTE and "arrow" not in loc.props]
    if notes:
        issues.append(Issue(WARNING, f"Pace notes without an {cv.ARROW_ATTR} attribute: {names(notes)}. Add the "
                                     "attribute (the arrow to show) or the note is ignored.", tuple(notes)))
