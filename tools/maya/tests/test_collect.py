"""Collector and validator on real Maya scenes: the sample track (counts, values, hashes,
round trip through SRTS) and small scenes built for one rule each; plus the timing of a
200k-triangle scene. Needs maya.standalone (run_tests.py starts it)."""

import math
import os
import tempfile
import time
import unittest

import numpy as np
import maya.api.OpenMaya as om
import maya.cmds as cmds

import make_test_track
from helpers import TIMINGS, decode_png, sample_scene, timed
from srtrack import collect, srts, textures, tools, validate
from srtrack import conventions as cv


def issues_of(result, level=None):
    issues = result.issues + validate.validate(result.scene)
    return [i for i in issues if level is None or i.level == level]


def nodes_by_role(scene, role):
    return [n for n in scene.nodes if n.role == role]


def mesh_of(scene, node):
    return next(m for m in scene.meshes if m.id == node.mesh)


def world(mesh, node):
    return mesh.positions.astype(np.float64) @ node.matrix[:3, :3] + node.matrix[3, :3]


class SampleTrackTest(unittest.TestCase):
    """The sample track collected (fresh cache, like a first send)."""

    @classmethod
    def setUpClass(cls):
        cls.scene_path, cls.srts_path, _ = sample_scene()
        cmds.file(str(cls.scene_path), open=True, force=True)
        cls.cache = textures.TextureCache()
        with timed("collect the sample track (cold texture cache)"):
            cls.result = collect.collect(cls.cache)
        cls.scene = cls.result.scene
        cls.line = make_test_track.CentreLine()

    def test_no_problems(self):
        problems = [i for i in issues_of(self.result) if i.level != validate.INFO]
        self.assertEqual(problems, [])
        thorough = validate.validate(self.scene, thorough=True)
        self.assertEqual([i for i in thorough if i.level != validate.INFO], [])

    def test_counts(self):
        stats = self.result.stats
        self.assertEqual((stats["nodes"], stats["meshes"], stats["curves"], stats["locators"]), (51, 12, 1, 5))
        self.assertEqual(stats["textures"], 8)
        self.assertEqual(stats["textures_read"], 8)
        self.assertEqual([len(nodes_by_role(self.scene, r)) for r in (cv.ROLE_ROAD, cv.ROLE_SCENERY, cv.ROLE_SKY)],
                         [1, 49, 1])

    def test_meta(self):
        meta = self.scene.meta
        self.assertEqual((meta["name"], meta["slot"], meta["units"], meta["up"]), ("Test Loop", 8, "m", "y"))
        self.assertEqual(meta["author"], "srtrack sample generator")
        self.assertTrue(meta["client"].startswith("maya 2025 srtrack "))
        self.assertTrue(meta["source"].endswith("test_track.ma"))

    def test_trees_share_one_mesh(self):
        trees = [n for n in self.scene.nodes if "|trees|" in n.name]
        self.assertEqual(len(trees), make_test_track.TREE_COUNT)
        self.assertEqual({n.mesh for n in trees}, {trees[0].mesh})  # instances and duplicates
        self.assertEqual(len(mesh_of(self.scene, trees[0]).positions), 8)
        centre = self.line.points
        for tree in trees:  # beyond the walls, on the ground
            position = tree.matrix[3, :3].astype(np.float64)
            nearest = np.linalg.norm((centre - position)[:, [0, 2]], axis=1).min()
            self.assertGreater(nearest, make_test_track.WALL_OFFSET + 2.5, tree.name)

    def test_road(self):
        (road,) = nodes_by_role(self.scene, cv.ROLE_ROAD)
        mesh = mesh_of(self.scene, road)
        n = self.line.count
        self.assertEqual((len(mesh.positions), len(mesh.uvs), len(mesh.counts), len(mesh.corners)),
                         (2 * n, 2 * n + 2, n, 4 * n))
        np.testing.assert_array_equal(road.matrix, np.eye(4, dtype=np.float32))
        widths = np.linalg.norm(mesh.positions[0::2] - mesh.positions[1::2], axis=1)
        np.testing.assert_allclose(widths, 2 * make_test_track.HALF_WIDTH, atol=1e-3)  # metres
        self.assertEqual(set(mesh.uvs[:, 0]), {0.0, 1.0})  # u across
        tiles = round(self.line.length / make_test_track.ROAD_TILE)
        self.assertAlmostEqual(float(mesh.uvs[:, 1].max()), tiles, places=3)  # v along
        kinds = [self.scene.materials[i].props.get("roadkind") for i in mesh.materials]
        self.assertAlmostEqual(kinds.count("gravel") / n, make_test_track.GRAVEL[1] - make_test_track.GRAVEL[0],
                               delta=0.01)
        self.assertEqual(set(kinds), {"asphalt", "gravel"})
        self.assertGreater(self.line.length, 900)
        heights = mesh.positions[:, 1]
        self.assertGreater(heights.max() - heights.min(), 15)  # real elevation changes

    def test_corner_order_faces_up(self):
        """Corners are counter-clockwise seen from the front: the road's normals point up."""
        (road,) = nodes_by_role(self.scene, cv.ROLE_ROAD)
        mesh = mesh_of(self.scene, road)
        quads = mesh.positions[mesh.corners.reshape(-1, 4)].astype(np.float64)
        normals = np.cross(quads[:, 1] - quads[:, 0], quads[:, 2] - quads[:, 0])
        self.assertTrue((normals[:, 1] > 0).all())

    def test_materials_and_textures(self):
        by_name = {m.name: m for m in self.scene.materials}
        self.assertEqual(by_name["tree_cutout"].props, {"kind": "cutout", "double": "1"})
        self.assertEqual(by_name["road_gravel"].props, {"roadkind": "gravel"})
        self.assertEqual(by_name["building_roof"].props, {})
        for material in self.scene.materials:
            texture = self.scene.textures[material.texture]
            width, height, rgba = decode_png(texture.name)  # independent decoder: orientation, channels
            self.assertEqual((texture.width, texture.height), (width, height), material.name)
            ours = np.frombuffer(texture.rgba, np.uint8).reshape(height, width, 4)
            theirs = np.frombuffer(rgba, np.uint8).reshape(height, width, 4)
            np.testing.assert_array_equal(ours[..., 3], theirs[..., 3])
            opaque = theirs[..., 3] == 255
            np.testing.assert_array_equal(ours[opaque], theirs[opaque])
            self.assertFalse(ours[~opaque][:, :3].any())  # Maya's reader keeps no colour under alpha 0
            self.assertEqual(texture.hash, srts.texture_hash(width, height, texture.rgba))
            self.assertEqual(bool(texture.flags & srts.TEXTURE_HAS_ALPHA), material.name == "tree_cutout")

    def test_partial_alpha_comes_back_straight(self):
        pixels = np.array([[(200, 100, 50, 128), (200, 100, 50, 0), (200, 100, 50, 255), (90, 180, 240, 30)]],
                          np.uint8)
        path = os.path.join(tempfile.mkdtemp(prefix="srtrack-alpha-"), "alpha.png")
        textures.write_png(path, pixels)
        read = textures.read_rgba(path).astype(int)
        np.testing.assert_array_equal(read[0, 1:3], [(0, 0, 0, 0), (200, 100, 50, 255)])  # alpha 0 loses colour
        self.assertLessEqual(np.abs(read[0, 0] - pixels[0, 0]).max(), 1)  # within rounding
        self.assertLessEqual(np.abs(read[0, 3] - pixels[0, 3]).max(), 5)

    def test_large_texture_is_capped(self):
        pixels = np.zeros((512, 2048, 4), np.uint8)
        pixels[:256] = (255, 0, 0, 255)  # top half red
        pixels[256:] = (0, 0, 255, 255)
        path = os.path.join(tempfile.mkdtemp(prefix="srtrack-cap-"), "wide.png")
        textures.write_png(path, pixels)
        read = textures.read_rgba(path)
        self.assertEqual(read.shape, (256, 1024, 4))
        self.assertEqual(tuple(read[10, 500]), (255, 0, 0, 255))
        self.assertEqual(tuple(read[245, 500]), (0, 0, 255, 255))

    def test_a_strip_is_capped_per_frame(self):
        pixels = np.full((1280, 16, 4), 255, np.uint8)
        pixels[:128, :, 1:3] = 0
        path = os.path.join(tempfile.mkdtemp(prefix="srtrack-strip-"), "flag.png")
        textures.write_png(path, pixels)
        cache = textures.TextureCache()
        strip, still = cache.get(path, 10), cache.get(path)
        self.assertEqual(((strip.width, strip.height), (still.width, still.height)), ((16, 1280), (13, 1024)))
        self.assertEqual(strip.rgba, pixels.tobytes())
        self.assertIs(cache.get(path, 10), strip)
        self.assertEqual(cache.reads, 2)

    def test_ai_line(self):
        (curve,) = self.scene.curves
        self.assertEqual(curve.role, cv.ROLE_AILINE)
        self.assertTrue(curve.closed)
        points = curve.points.astype(np.float64)
        steps = np.linalg.norm(np.diff(np.vstack([points, points[:1]]), axis=0), axis=1)
        self.assertLessEqual(steps.max(), cv.CURVE_STEP_M)
        self.assertGreater(steps.min(), 0.5)
        fine = make_test_track.CentreLine(step=0.25)
        distance = np.linalg.norm(points[:, None, :] - fine.points[None, :, :], axis=2)
        self.assertLess(distance.min(axis=1).max(), 0.3)  # on the road centre
        nearest = distance.argmin(axis=1)
        heading = np.einsum("ij,ij->i", np.roll(points, -1, 0) - points, fine.tangent[nearest])
        self.assertTrue((heading > 0).all())  # in the direction of travel

    def test_start_and_cameras(self):
        (start,) = [loc for loc in self.scene.locators if loc.role == cv.ROLE_START]
        index = self.line.at(make_test_track.START_AT)
        np.testing.assert_allclose(start.matrix[2, :3], self.line.tangent[index], atol=1e-5)  # Z: travel
        np.testing.assert_allclose(start.matrix[3, :3], self.line.points[index], atol=1e-3)
        cameras = [loc for loc in self.scene.locators if loc.role == cv.ROLE_CAMERA]
        self.assertEqual(len(cameras), len(make_test_track.CAMERAS))
        for camera in cameras:
            self.assertEqual(camera.props["type"], "camera")
            # Maya's default camera: 35 mm lens, 1.41732 in horizontal film aperture.
            self.assertAlmostEqual(camera.props["fov"], math.degrees(2 * math.atan(1.41732 * 25.4 / 2 / 35)), 3)

    def test_srts_round_trip(self):
        with timed("write the sample's SRTS (all textures)"):
            data = srts.write(self.scene)
        read = srts.read(data)
        self.assertEqual(len(read.nodes), len(self.scene.nodes))
        self.assertEqual(set(read.textures), set(self.scene.textures))
        for a, b in zip(read.meshes, self.scene.meshes, strict=True):
            for field in ("positions", "uvs", "counts", "materials", "corners", "uv_corners"):
                np.testing.assert_array_equal(getattr(a, field), getattr(b, field))
        for a, b in zip(read.nodes, self.scene.nodes, strict=True):
            self.assertEqual((a.name, a.role, a.mesh), (b.name, b.role, b.mesh))
            np.testing.assert_array_equal(a.matrix, b.matrix)
        self.assertEqual([m.props for m in read.materials],
                         [{k: srts.format_prop_value(v) for k, v in m.props.items()} for m in self.scene.materials])
        on_disk = srts.load(str(self.srts_path))  # the generator's file
        self.assertEqual(set(on_disk.textures), set(self.scene.textures))
        self.assertEqual(len(on_disk.nodes), len(self.scene.nodes))

    def test_texture_cache(self):
        start = time.perf_counter()
        again = collect.collect(self.cache)
        TIMINGS.append(("collect the sample track again (warm texture cache)", (time.perf_counter() - start) * 1000))
        self.assertEqual((again.stats["textures_read"], self.cache.hits), (0, 8))
        path = next(iter(self.scene.textures.values())).name
        stat = os.stat(path)
        os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns + 10**9))  # "saved again"
        self.assertEqual(collect.collect(self.cache).stats["textures_read"], 1)


class SceneRulesTest(unittest.TestCase):
    """Small scenes for one rule each."""

    def setUp(self):
        cmds.file(new=True, force=True)
        self.root = tools.ensure_root()
        self.groups = {role: tools.role_group(role, self.root) for role in cv.ROLE_GROUPS}

    def tearDown(self):
        cmds.currentUnit(linear="cm")

    def plane(self, role=cv.ROLE_ROAD, width=40.0, name="plane", parent=None, **flags):
        node = cmds.polyPlane(width=width, height=width, subdivisionsX=2, subdivisionsY=2, name=name, **flags)[0]
        return cmds.ls(cmds.parent(node, parent or self.groups[role]), long=True)[0]

    def collect(self):
        return collect.collect(textures.TextureCache())

    def messages(self, level=None):
        return " | ".join(i.message for i in issues_of(self.collect(), level))

    def test_units(self):
        self.plane(width=20.0)
        cmds.move(10, 0, 5, self.groups[cv.ROLE_ROAD] + "|plane")
        node = self.collect().scene.nodes[0]
        self.assertAlmostEqual(float(node.matrix[3, 0]), 10.0, 5)
        cmds.currentUnit(linear="m")  # the same scene shown in metres is 100 times smaller
        scene = self.collect().scene
        self.assertAlmostEqual(float(scene.nodes[0].matrix[3, 0]), 0.1, 5)
        self.assertAlmostEqual(float(np.ptp(scene.meshes[0].positions[:, 0])), 0.2, 5)
        self.setUp()  # modelled in metres: the typed numbers are metres
        cmds.currentUnit(linear="m")
        self.plane(width=20.0)
        cmds.move(10, 0, 5, self.groups[cv.ROLE_ROAD] + "|plane")
        scene = self.collect().scene
        self.assertAlmostEqual(float(np.ptp(scene.meshes[0].positions[:, 0])), 20.0, 4)
        self.assertAlmostEqual(float(scene.nodes[0].matrix[3, 0]), 10.0, 4)

    def test_hidden_and_intermediate_objects(self):
        self.plane(name="shown")
        hidden = self.plane(role=cv.ROLE_SCENERY, name="hidden")
        cmds.setAttr(hidden + ".visibility", 0)
        layered = self.plane(role=cv.ROLE_SCENERY, name="layered")
        layer = cmds.createDisplayLayer(layered, name="hiddenLayer", noRecurse=True)
        cmds.setAttr(layer + ".visibility", 0)
        group = cmds.group(empty=True, parent=self.groups[cv.ROLE_SCENERY], name="closed")
        self.plane(name="inside", parent=group)
        cmds.setAttr(group + ".visibility", 0)
        bent = self.plane(role=cv.ROLE_SCENERY, name="bent")
        handle = cmds.cluster(bent + ".vtx[4]")[1]  # a deformer adds an intermediate "Orig" shape
        cmds.move(0, 5, 0, handle, relative=True)
        scene = self.collect().scene
        names = sorted(cv.short_name(n.name) for n in scene.nodes)
        self.assertEqual(names, ["bent", "shown"])
        bent_node = next(n for n in scene.nodes if n.name.endswith("bent"))
        self.assertGreater(float(np.ptp(mesh_of(scene, bent_node).positions[:, 1])), 1.0)  # deformed points

    def test_roles(self):
        self.plane(name="road")
        moved = self.plane(role=cv.ROLE_SCENERY, name="shortcut")
        tools.set_role_attribute([moved], cv.ROLE_ROAD)
        excluded = self.plane(role=cv.ROLE_SCENERY, name="reference")
        tools.set_role_attribute([excluded], cv.ROLE_NONE)
        loose = cmds.polyCube(name="loose")[0]
        cmds.parent(loose, self.root)
        copy = cmds.group(empty=True, parent=self.root, name="Scenery2")  # Maya's duplicate suffix
        self.plane(name="tree", parent=copy)
        result = self.collect()
        roles = {cv.short_name(n.name): n.role for n in result.scene.nodes}
        self.assertEqual(roles, {"road": cv.ROLE_ROAD, "shortcut": cv.ROLE_ROAD, "tree": cv.ROLE_SCENERY})
        (lost,) = [i for i in result.issues if i.level == validate.WARNING]  # a send says it too
        self.assertIn("loose", lost.message)
        self.assertEqual(lost.nodes, ("|SR_TRACK|loose",))
        tools.clear_role_attribute([moved])
        roles = {cv.short_name(n.name): n.role for n in self.collect().scene.nodes}
        self.assertEqual(roles["shortcut"], cv.ROLE_SCENERY)

    def test_names_and_sides_of_objects(self):
        road = self.plane(name="road")
        man = self.plane(role=cv.ROLE_SCENERY, name="man")
        cmds.addAttr(man, longName=cv.NAME_ATTR, dataType="string")
        self.assertEqual([n.name for n in self.collect().scene.nodes if "man" in n.name], [man])  # an empty name is none
        cmds.setAttr(f"{man}.{cv.NAME_ATTR}", cv.NAME_SPRITE, type="string")
        cmds.addAttr(man, longName=cv.DOUBLE_ATTR, attributeType="bool")
        nodes = {n.name: n.props for n in self.collect().scene.nodes}
        self.assertEqual(nodes, {road: {}, man + "||sprite": {"double": 0}})

    def test_names_below_a_role_group_are_free(self):
        self.plane(name="road")
        self.plane(role=cv.ROLE_SCENERY, name="Start1")  # a gantry
        gate = cmds.group(empty=True, parent=self.groups[cv.ROLE_SCENERY], name="road2")
        self.plane(name="post", parent=gate)
        lost = self.plane(role=cv.ROLE_START, name="arch")
        result = self.collect()
        roles = {cv.short_name(n.name): n.role for n in result.scene.nodes}
        self.assertEqual(roles, {"road": cv.ROLE_ROAD, "Start1": cv.ROLE_SCENERY, "post": cv.ROLE_SCENERY,
                                 "arch": cv.ROLE_START})
        (issue,) = [i for i in issues_of(result, validate.WARNING) if "not in the game" in i.message]
        self.assertEqual(issue.nodes, (lost,))

    def shaded(self, *nodes):
        for node in nodes:
            cmds.addAttr(node, longName=cv.SHADE_ATTR, attributeType="bool")
            cmds.setAttr(f"{node}.{cv.SHADE_ATTR}", True)

    def paint(self, name, *nodes):
        shader = cmds.shadingNode("lambert", asShader=True, name=name)
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=name + "SG")
        cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
        cmds.sets(nodes, edit=True, forceElement=engine)

    def shades(self):
        return {cv.short_name(n.shown): n.props.get("shade") for n in self.collect().scene.nodes}

    def test_separated_and_combined_objects_keep_their_settings(self):
        road = self.plane(name="road")
        self.paint("tar", road)
        boxes = [cmds.polyCube(name=f"box{k}", constructionHistory=False)[0] for k in range(2)]
        house = cmds.polyUnite(boxes, name="house", constructionHistory=False)[0]
        house = cmds.ls(cmds.parent(house, self.groups[cv.ROLE_SCENERY]), long=True)[0]
        self.paint("wall", house)
        self.shaded(house)
        cmds.addAttr(house, longName=cv.DOUBLE_ATTR, attributeType="bool")
        cmds.addAttr(house, longName=cv.NAME_ATTR, dataType="string")
        cmds.setAttr(f"{house}.{cv.NAME_ATTR}", "reflex", type="string")
        cmds.polySeparate(house, constructionHistory=False)
        nodes = [n for n in self.collect().scene.nodes if n.role == cv.ROLE_SCENERY]
        self.assertEqual(len(nodes), 2)  # the old object is their group now
        for node in nodes:
            self.assertEqual(node.props, {"shade": 1, "double": 0})
            self.assertTrue(node.name.endswith("||reflex") and cmds.objExists(node.shown), node.name)
        # a word of its own goes before the group's
        piece = nodes[0].shown
        cmds.addAttr(piece, longName=cv.SHADE_ATTR, attributeType="bool")
        cmds.addAttr(piece, longName=cv.NAME_ATTR, dataType="string")
        node = next(n for n in self.collect().scene.nodes if n.shown == piece)
        self.assertEqual((node.name, node.props["shade"]), (piece, 0))

    def test_objects_are_shaded_like_the_others_with_their_pictures(self):
        self.paint("tar", self.plane(name="road"))
        houses = [self.plane(role=cv.ROLE_SCENERY, name=f"house{k}", width=2.0 + k) for k in range(3)]
        self.paint("wall", *houses)
        self.shaded(houses[0])
        self.assertEqual(self.shades(), {"road": None, "house0": 1, "house1": None, "house2": None})  # one of three
        self.shaded(houses[1])
        self.assertEqual(self.shades()["house2"], 1)
        self.assertIn("house2", self.messages(validate.INFO))
        cmds.addAttr(houses[2], longName=cv.SHADE_ATTR, attributeType="bool")
        self.assertEqual(self.shades()["house2"], 0)

    def test_messages_name_the_object_not_what_the_game_calls_it(self):
        self.plane(name="road")
        man = self.plane(role=cv.ROLE_SCENERY, name="man")
        cmds.addAttr(man, longName=cv.NAME_ATTR, dataType="string")
        cmds.setAttr(f"{man}.{cv.NAME_ATTR}", cv.NAME_SPRITE, type="string")
        cmds.move(9000, 0, 0, man)
        (issue,) = issues_of(self.collect(), validate.ERROR)
        self.assertEqual(issue.nodes, (man,))
        self.assertTrue(issue.message.startswith("man reach"), issue.message)

    def test_pictures_beside_a_moved_scene(self):
        with tempfile.TemporaryDirectory() as folder:
            os.mkdir(os.path.join(folder, "track_textures"))
            wall = os.path.join(folder, "track_textures", "wall.png")
            textures.save_png(wall, np.zeros((4, 4, 4), np.uint8))
            found = textures.resolve_path("Q:/gone/track_textures/wall.png", folder)
            self.assertEqual(os.path.normpath(wall), found)
            self.assertIsNone(textures.resolve_path("Q:/gone/other/wall.png", folder))

    def test_reflections_are_sent_without_an_object(self):
        self.plane(name="road")
        for name, value in (("by_day", "day"), ("by_night", "night")):
            shader = cmds.shadingNode("lambert", asShader=True, name=name)
            tools.set_material_attribute([shader], cv.REFLECTION_ATTR, value)
        props = {m.name: m.props.get("reflection") for m in self.collect().scene.materials[1:]}  # after the road's
        self.assertEqual(props, {"by_day": "day", "by_night": "night"})
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="daySG")
        cmds.connectAttr("by_day.outColor", engine + ".surfaceShader")
        cmds.sets(self.plane(role=cv.ROLE_SCENERY, name="card"), edit=True, forceElement=engine)
        self.assertEqual(len(self.collect().scene.materials), 3)  # worn by an object: still once

    def test_frames_of_an_animated_picture(self):
        self.plane()
        flag = cmds.shadingNode("lambert", asShader=True, name="flag_mat")
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="flag_matSG")
        cmds.connectAttr(flag + ".outColor", engine + ".surfaceShader")
        cmds.sets("plane", edit=True, forceElement=engine)
        cmds.addAttr(flag, longName=cv.FRAMES_ATTR, attributeType="long", defaultValue=10)
        self.assertEqual(self.collect().scene.materials[0].props, {"frames": 10})
        cmds.setAttr(f"{flag}.{cv.FRAMES_ATTR}", 0)
        result = self.collect()
        self.assertEqual(result.scene.materials[0].props, {})
        self.assertIn("srFrames '0' is not a number of frames", "\n".join(i.message for i in result.issues))

    def test_per_instance_materials(self):
        original = self.plane(role=cv.ROLE_SCENERY, name="sign")
        self.plane(name="road", width=60.0)  # not identical to the sign (that would share its mesh)
        same = cmds.instance(original)[0]
        other = cmds.ls(cmds.instance(original)[0], long=True)[0]
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="redSG")
        shader = cmds.shadingNode("lambert", asShader=True, name="red")
        cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
        cmds.sets(other, edit=True, forceElement=engine)
        scene = self.collect().scene
        signs = [n for n in scene.nodes if "sign" in cv.short_name(n.name)]
        self.assertEqual(len(signs), 3)
        meshes = {cv.short_name(n.name): n.mesh for n in signs}
        self.assertEqual(meshes["sign"], meshes[cv.short_name(same)])
        self.assertNotEqual(meshes["sign"], meshes[cv.short_name(other)])
        a, b = mesh_of(scene, signs[0]), next(m for m in scene.meshes if m.id == meshes[cv.short_name(other)])
        self.assertIs(a.positions, b.positions)  # one geometry, two material lists

    def test_missing_texture_and_faces_without_uvs(self):
        road = self.plane(name="road")
        shader = cmds.shadingNode("lambert", asShader=True, name="ghost")
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="ghostSG")
        cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
        node = cmds.shadingNode("file", asTexture=True, name="ghost_file")
        cmds.setAttr(node + ".fileTextureName", "C:/nowhere/ghost.png", type="string")
        cmds.connectAttr(node + ".outColor", shader + ".color")
        cmds.sets(road, edit=True, forceElement=engine)
        result = self.collect()
        self.assertEqual(result.scene.materials[0].texture, 0)
        self.assertIn("missing file: C:/nowhere/ghost.png", self.messages(validate.WARNING))
        folder = tempfile.mkdtemp(prefix="srtrack-test-")
        pixels = np.zeros((4, 4, 4), np.uint8)
        pixels[..., 3] = 255
        textures.write_png(os.path.join(folder, "ghost.png"), pixels)
        cmds.setAttr(node + ".fileTextureName", os.path.join(folder, "ghost.png"), type="string")
        cmds.polyMapDel(road + ".f[0:1]")
        result = self.collect()
        mesh = result.scene.meshes[0]
        self.assertNotEqual(result.scene.materials[0].texture, 0)
        self.assertEqual(int((mesh.uv_corners == srts.NO_UV).sum()), 8)
        self.assertIn("2 textured faces have no UVs", self.messages(validate.WARNING))

    def test_curves(self):
        self.plane(name="road")
        circle = cmds.circle(radius=50, normal=(0, 1, 0), name="line")[0]
        cmds.parent(circle, self.groups[cv.ROLE_AILINE])
        guide = cmds.curve(degree=1, point=[(0, 0, 0), (30, 0, 0)], name="guide")
        cmds.parent(guide, self.groups[cv.ROLE_SCENERY])
        cmds.setAttr(self.groups[cv.ROLE_SCENERY] + "|guide.scaleX", 2.0)
        scene = self.collect().scene
        curves = {cv.short_name(c.name): c for c in scene.curves}
        line, guide = curves["line"], curves["guide"]
        self.assertTrue(line.closed and not guide.closed)
        for curve in (line, guide):
            closed = np.vstack([curve.points, curve.points[:1]]) if curve.closed else curve.points
            self.assertLessEqual(float(np.linalg.norm(np.diff(closed, axis=0), axis=1).max()), cv.CURVE_STEP_M)
        np.testing.assert_allclose(guide.points[[0, -1], 0], (0.0, 60.0), atol=1e-4)  # world space
        self.assertGreater(np.linalg.norm(line.points[0] - line.points[-1]), 0.5)  # no repeated first point

    def test_locators(self):
        self.plane(name="road")
        note = cmds.spaceLocator(name="note1")[0]
        cmds.addAttr(note, longName=cv.ARROW_ATTR, attributeType="long")
        cmds.setAttr(f"{note}.{cv.ARROW_ATTR}", 3)
        cmds.parent(note, self.groups[cv.ROLE_PACENOTE])
        bare = cmds.spaceLocator(name="note2")[0]
        cmds.parent(bare, self.groups[cv.ROLE_PACENOTE])
        result = self.collect()
        notes = {cv.short_name(loc.name): loc.props for loc in result.scene.locators}
        self.assertEqual(notes["note1"], {"arrow": 3, "type": "locator"})
        self.assertIn("note2", self.messages(validate.WARNING))

    def test_errors(self):
        cmds.file(new=True, force=True)
        with self.assertRaisesRegex(collect.CollectError, "No SR_TRACK"):
            collect.collect()
        self.setUp()
        self.assertIn("No road", self.messages(validate.ERROR))
        road = self.plane(name="road")
        cmds.move(4000, 0, 0, road)
        for name in ("line1", "line2"):
            curve = cmds.curve(degree=1, point=[(0, 0, 0), (100, 0, 0)], name=name)
            cmds.parent(curve, self.groups[cv.ROLE_AILINE])
        for name in ("start1", "start2"):
            cmds.parent(cmds.spaceLocator(name=name)[0], self.groups[cv.ROLE_START])
        errors = self.messages(validate.ERROR)
        for fragment in ("reach 4020 m", "2 AI lines", "line1 is open", "2 start locators"):
            self.assertIn(fragment, errors)

    def test_geometry_warnings(self):
        positions = [(0, 0, 0), (10, 0, 0), (10, 0, 10), (0, 0, 10), (5, 5, 0), (5, -5, 0), (20, 0, 0), (30, 0, 0),
                     (40, 0, 0)]
        counts = [3, 3, 3, 3]
        # Edge 0-1 in three faces (two of them wound the same way), the first face upside down
        # and a zero-area triangle (6, 7, 8 on one line).
        corners = [0, 1, 2, 0, 1, 4, 1, 0, 5, 6, 7, 8]
        mesh = om.MFnMesh()
        transform = mesh.create([om.MPoint(*p) for p in positions], counts, corners)
        name = cmds.parent(om.MFnDagNode(transform).fullPathName(), self.groups[cv.ROLE_ROAD])[0]
        cmds.sets(name, edit=True, forceElement="initialShadingGroup")
        ngon = cmds.polyCylinder(subdivisionsAxis=8, name="column")[0]
        cmds.parent(ngon, self.groups[cv.ROLE_SCENERY])
        warnings = self.messages(validate.WARNING)
        for fragment in ("zero-area", "non-manifold", "opposite normals", "face downwards"):
            self.assertIn(fragment, warnings)
        self.assertIn("2 faces have more than four corners", self.messages(validate.INFO))


class LargeSceneTest(unittest.TestCase):
    """About 200k triangles: big meshes, many instances, a 1024 x 1024 texture."""

    def test_timing(self):
        cmds.file(new=True, force=True)
        root = tools.ensure_root()
        road, scenery = tools.role_group(cv.ROLE_ROAD, root), tools.role_group(cv.ROLE_SCENERY, root)
        folder = tempfile.mkdtemp(prefix="srtrack-large-")
        path = os.path.join(folder, "big.png")
        textures.write_png(path, np.random.default_rng(5).integers(0, 256, (1024, 1024, 4), np.uint8))
        shader = cmds.shadingNode("lambert", asShader=True, name="big")
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="bigSG")
        cmds.connectAttr(shader + ".outColor", engine + ".surfaceShader")
        node = cmds.shadingNode("file", asTexture=True, name="big_file")
        cmds.setAttr(node + ".fileTextureName", path, type="string")
        cmds.connectAttr(node + ".outColor", shader + ".color")
        pieces = [cmds.polyPlane(width=3000, height=3000, subdivisionsX=220, subdivisionsY=220, name="ground")[0],
                  cmds.polySphere(radius=50, subdivisionsAxis=200, subdivisionsY=150, name="dome")[0],
                  cmds.polyTorus(radius=80, sectionRadius=10, subdivisionsAxis=150, subdivisionsHeight=100,
                                 name="ring")[0]]
        cmds.parent(pieces[0], road)
        cmds.parent(pieces[1:], scenery)
        cmds.sets(pieces, edit=True, forceElement=engine)
        prop = cmds.polyCube(name="post")[0]
        cmds.parent(prop, scenery)
        for k in range(999):
            copy = cmds.instance(prop)[0] if k % 2 else cmds.duplicate(prop)[0]
            cmds.move(k % 40 * 20, 0, k // 40 * 20, copy)
        start = time.perf_counter()
        result = collect.collect(textures.TextureCache())
        cold = (time.perf_counter() - start) * 1000
        cache = textures.TextureCache()
        collect.collect(cache)
        start = time.perf_counter()
        warm_result = collect.collect(cache)
        warm = (time.perf_counter() - start) * 1000
        triangles = result.stats["triangles"]
        TIMINGS.append((f"collect {triangles} triangles, {result.stats['nodes']} objects (cold, 1024^2 texture)", cold))
        TIMINGS.append((f"collect {triangles} triangles, {result.stats['nodes']} objects (warm texture cache)", warm))
        with timed("validate the large scene (send checks)"):
            validate.validate(warm_result.scene, thorough=False)
        with timed("validate the large scene (thorough, Validate button)"):
            validate.validate(warm_result.scene, thorough=True)
        with timed("write the large scene's SRTS"):
            size = len(srts.write(warm_result.scene))
        self.assertGreater(triangles, 190000)
        self.assertEqual(result.stats["meshes"], 4)  # 999 copies of the post are one mesh
        self.assertGreater(size, 0)
        self.assertLess(warm, 1000)


if __name__ == "__main__":
    unittest.main()
