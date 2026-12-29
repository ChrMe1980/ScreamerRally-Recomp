"""The importer (srtrack/importer.py): a small scene file made into a Maya scene, saved, opened and
collected again must be the same track. Needs maya.standalone (run_tests.py starts it)."""

import os
import tempfile
import unittest

import numpy as np
import maya.cmds as cmds

from helpers import decode_png
from srtrack import collect, importer, srts, textures, validate
from srtrack import conventions as cv

SQUARE = np.array([(0, 0), (1, 0), (1, 1), (0, 1)], np.float32)


def mesh(number, faces):
    """A mesh of quads: (four corner positions, material, reversed picture corners or not)."""
    points, corners = np.unique(np.array([p for face in faces for p in face[0]], np.float32), axis=0, return_inverse=True)
    count = len(faces)
    uvs = np.concatenate([SQUARE[::-1] if back else SQUARE for _, _, back in faces])
    return srts.Mesh(number, f"mesh{number}", points, uvs, np.full(count, 4, np.uint32),
                     np.array([face[1] for face in faces], np.uint32), corners.reshape(-1).astype(np.uint32),
                     np.arange(4 * count, dtype=np.uint32))


def card(x0, x1, y0, y1, z=0.0):
    return [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)]


def place(x, y, z, turn=0.0):
    c, s = np.cos(turn), np.sin(turn)
    return np.array([(c, 0, -s, 0), (0, 1, 0, 0), (s, 0, c, 0), (x, y, z, 1)], np.float32)


def small_track():
    rng = np.random.default_rng(3)
    plain = rng.integers(0, 256, (16, 16, 4), np.uint8)
    plain[..., 3] = 255
    holes = rng.integers(0, 256, (16, 16, 4), np.uint8)
    holes[..., 3] = np.where(holes[..., 3] > 90, 255, 0)
    opaque, cutout = srts.Texture.from_rgba("wall.png", plain), srts.Texture.from_rgba("leaves.png", holes)
    scene = srts.Scene()
    scene.meta = {"name": "Small", "author": "test", "sun": "200,45", "areas": "1,2;3"}
    scene.textures = {t.hash: t for t in (opaque, cutout)}
    scene.materials = [
        srts.Material("road.png", opaque.hash, (255, 255, 255, 255), {"roadkind": "gravel", "kind": "opaque"}),
        srts.Material("leaves.001", cutout.hash, (255, 255, 255, 255), {"kind": "cutout"}),
        srts.Material("inside", opaque.hash, (255, 255, 255, 255), {"kind": "opaque", "reflection": "day"}),
    ]
    road = [(-50, 0, -50), (-50, 0, 50), (50, 0, 50), (50, 0, -50)]
    leaf = card(-1, 1, 0, 2)
    scene.meshes = [mesh(1, [(road, 0, False)]),
                    mesh(2, [(leaf, 1, False), (leaf[::-1], 1, True)]),  # a cut-out with its back baked
                    mesh(3, [(card(-.5, .5, 0, 1), 1, False)])]  # one side only: a picture that turns
    eye = np.eye(4, dtype=np.float32)
    scene.nodes = [srts.Node("X_Road/Road_1", cv.ROLE_ROAD, 1, eye, {}),
                   srts.Node("X_Plants/tree", cv.ROLE_SCENERY, 2, place(10, 0, 5, .7), {}),
                   srts.Node("X_Plants/tree.001", cv.ROLE_SCENERY, 2, place(-10, 1, 5, 2), {"shade": "1"}),
                   srts.Node("X_People/man|sprite", cv.ROLE_SCENERY, 3, place(0, 0, 9), {})]
    turn = np.arange(0, 2 * np.pi, .02)
    line = np.stack([30 * np.cos(turn), 0 * turn, 25 * np.sin(turn)], 1).astype(np.float32)
    scene.curves = [srts.Curve("AI_LINE", cv.ROLE_AILINE, True, line)]
    scene.locators = [srts.Locator("START", cv.ROLE_START, place(30, 0, 0, 0), {})]
    return scene, holes


class ImportTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source, cls.holes = small_track()
        cls.folder = tempfile.mkdtemp(prefix="srtrack-import-")
        cmds.file(new=True, force=True)
        cls.stats = importer.import_scene(cls.source, os.path.join(cls.folder, "pictures"))
        path = os.path.join(cls.folder, "small.mb")
        cmds.file(rename=path)
        cmds.file(save=True, force=True, type="mayaBinary")
        cmds.file(new=True, force=True)
        cmds.file(path, open=True, force=True)
        cls.result = collect.collect(textures.TextureCache())
        cls.scene = srts.read(srts.write(cls.result.scene))
        cls.nodes = {n.name: n for n in cls.scene.nodes}

    def test_objects(self):
        self.assertEqual(sorted(self.nodes), ["|SR_TRACK|ROAD|X_Road|Road_1", "|SR_TRACK|SCENERY|X_People|man||sprite",
                                              "|SR_TRACK|SCENERY|X_Plants|tree", "|SR_TRACK|SCENERY|X_Plants|tree_001"])
        for node, source in zip((self.nodes[n] for n in ("|SR_TRACK|ROAD|X_Road|Road_1", "|SR_TRACK|SCENERY|X_Plants|tree",
                                                        "|SR_TRACK|SCENERY|X_Plants|tree_001",
                                                        "|SR_TRACK|SCENERY|X_People|man||sprite")), self.source.nodes):
            np.testing.assert_allclose(node.matrix, source.matrix, atol=1e-6)
        problems = self.result.issues + validate.validate(self.result.scene, thorough=True)
        self.assertEqual([i.message for i in problems if i.level == validate.ERROR], [])

    def test_shared_shapes_are_instances(self):
        tree, copy = self.nodes["|SR_TRACK|SCENERY|X_Plants|tree"], self.nodes["|SR_TRACK|SCENERY|X_Plants|tree_001"]
        self.assertEqual(tree.mesh, copy.mesh)
        self.assertEqual(len(cmds.listRelatives("|SR_TRACK|SCENERY|X_Plants|tree", shapes=True, path=True)), 1)
        self.assertEqual(self.stats["instances"], 1)
        self.assertEqual((tree.props, copy.props), ({}, {"shade": "1"}))

    def test_a_baked_back_becomes_a_two_sided_material(self):
        meshes = {m.id: m for m in self.scene.meshes}
        self.assertEqual(len(meshes[self.nodes["|SR_TRACK|SCENERY|X_Plants|tree"].mesh].counts), 1)
        double = {m.name: m.props.get("double") for m in self.scene.materials}
        self.assertEqual(double, {"road": None, "leaves_001": "1", "inside": None})
        self.assertEqual(self.nodes["|SR_TRACK|SCENERY|X_People|man||sprite"].props, {"double": "0"})

    def test_a_scene_the_panel_wrote_can_be_made_again(self):
        path = cmds.file(query=True, sceneName=True)
        try:
            cmds.file(new=True, force=True)
            importer.import_scene(self.scene, os.path.join(self.folder, "again"))
            again = collect.collect(textures.TextureCache()).scene
            self.assertEqual(sorted(n.name for n in again.nodes), sorted(self.nodes))
            self.assertEqual(cmds.getAttr("|SR_TRACK|SCENERY|X_People|man.srName"), "sprite")
            (shape,) = cmds.listRelatives("|SR_TRACK|SCENERY|X_People|man", shapes=True, fullPath=True)
            self.assertTrue(cmds.getAttr(shape + ".doubleSided"))  # it turns to the eye: seen from every side
        finally:
            cmds.file(path, open=True, force=True)

    def test_materials_and_pictures(self):
        by_name = {m.name: m for m in self.scene.materials}
        self.assertEqual(by_name["road"].props, {"roadkind": "gravel", "kind": "opaque"})
        self.assertEqual(by_name["inside"].props, {"kind": "opaque", "reflection": "day"})  # on a hidden card
        self.assertEqual(by_name["road"].texture, self.source.materials[0].texture)
        _, _, rgba = decode_png(os.path.join(self.folder, "pictures", "leaves.png"))
        self.assertEqual(rgba, self.holes.tobytes())  # the colour under the holes is kept in the file
        sent = np.frombuffer(self.scene.textures[by_name["leaves_001"].texture].rgba, np.uint8).reshape(16, 16, 4)
        np.testing.assert_array_equal(sent[..., 3], self.holes[..., 3])
        np.testing.assert_array_equal(sent[self.holes[..., 3] > 0], self.holes[self.holes[..., 3] > 0])

    def test_pictures_without_names(self):
        """A packed scene (sr_track::pack) does not tell what its textures were called."""
        texture = srts.Texture.from_rgba("", np.full((4, 4, 4), 255, np.uint8))
        source, _ = small_track()
        source.textures[texture.hash] = texture
        source.materials[0].texture = texture.hash
        folder = tempfile.mkdtemp(prefix="srtrack-import-")
        own = importer._Importer(source, folder, importer.default_place, print)
        node = own._file_node(texture, False)
        try:
            self.assertEqual(os.path.basename(cmds.getAttr(node + ".fileTextureName")),
                             f"picture_{srts.hash_hex(texture.hash)}.png")
        finally:
            cmds.delete(node)

    def test_an_animated_picture_shows_its_first_frame(self):
        source, _ = small_track()
        source.materials[1].props["frames"] = "4"
        folder = tempfile.mkdtemp(prefix="srtrack-import-")
        path = cmds.file(query=True, sceneName=True)
        try:
            cmds.file(new=True, force=True)
            importer.import_scene(source, folder)
            (place,) = cmds.listConnections("leaves_file.uvCoord")
            self.assertEqual((cmds.getAttr(place + ".repeatV"), cmds.getAttr(place + ".offsetV")), (.25, .75))
            again = collect.collect(textures.TextureCache()).scene
            self.assertEqual({m.name: m.props.get("frames") for m in again.materials},
                             {"road": None, "leaves_001": 4, "inside": None})
        finally:
            cmds.file(path, open=True, force=True)

    def test_line_start_and_track(self):
        (line,), (start,) = self.scene.curves, self.scene.locators
        self.assertTrue(line.closed)
        np.testing.assert_allclose(line.points[0], (30, 0, 0), atol=.001)
        self.assertGreater(float(line.points[1][2]), 0)  # the same way round
        away = np.hypot(line.points[:, 0] / 30, line.points[:, 2] / 25) - 1
        self.assertLess(float(np.abs(away).max()), .001)
        np.testing.assert_allclose(start.matrix, self.source.locators[0].matrix, atol=1e-6)
        self.assertEqual({k: self.scene.meta[k] for k in self.source.meta}, self.source.meta)


if __name__ == "__main__":
    unittest.main()
