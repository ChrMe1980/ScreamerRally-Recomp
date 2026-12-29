"""The session end to end in mayapy: Maya scene -> collect -> validate -> link -> mock game,
auto-send on save, commands, .srts saving and the scene tools. Needs maya.standalone."""

import os
import tempfile
import unittest

import maya.cmds as cmds

from helpers import sample_scene, timed, wait_until
from mock_server import MockGame
from srtrack import conventions as cv
from srtrack import link, session, srts, tools


class SessionTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.scene_path, _, _ = sample_scene()

    def setUp(self):
        cmds.file(str(self.scene_path), open=True, force=True)
        self.server = MockGame()
        self.session = session.Session()
        self.session.set_address(f"127.0.0.1:{self.server.port}")
        self.events = []
        self.session.add_listener(lambda kind, data: self.events.append((kind, data)))

    def tearDown(self):
        self.session.shutdown()
        self.server.stop()
        for name in ("address", "autoSend", "autoReconnect", "srtsFolder", "exportFolder", "gameExe", "gameData"):
            if cmds.optionVar(exists=session.OPTION_PREFIX + name):
                cmds.optionVar(remove=session.OPTION_PREFIX + name)

    def pump_until(self, condition, timeout=5.0):
        self.assertTrue(wait_until(lambda: self.session.pump() >= 0 and condition(), timeout), self.log_text())

    def log_text(self):
        return "\n".join(f"{e.level}: {e.text}" for e in self.session.log_entries)

    def ready(self, count):
        return lambda: sum(1 for k, d in self.events if k == "status" and d.get("state") == "ready") >= count

    def test_send_resend_and_status(self):
        with timed("Send: collect + validate + SRTS + TCP to the mock game, until 'ready' (cold)"):
            self.assertTrue(self.session.send())  # connects first
            self.pump_until(self.ready(1))
        self.assertEqual(self.session.connection_state, link.CONNECTED)
        self.assertEqual(self.session.server["server"], "ScreamerRally mock")
        scene, sent = self.server.scenes[0]
        self.assertEqual(len(sent), 8)
        self.assertEqual(len(scene.nodes), 51)
        self.assertEqual(self.session.status["track"], "MAP8")
        with timed("Send again (textures cached on both sides), until 'ready'"):
            self.session.send()
            self.pump_until(self.ready(2))
        self.assertEqual(self.server.scenes[1][1], set())
        lost = scene.texture_hashes()[0]
        self.server.forget([lost])
        self.session.send()
        self.pump_until(self.ready(3))
        self.assertEqual(self.server.scenes[-1][1], {lost})
        log = self.log_text()
        for fragment in ("Connected to ScreamerRally mock", "Game ready rev 1: MAP8 (compile 12 ms, load 34 ms).",
                         "warning: Game: sky texture made smaller", "game: compiled 12 meshes, 51 nodes",
                         "asks for textures again", "again, with the textures the game asked for"):
            self.assertIn(fragment, log)

    def test_auto_send_on_save_and_commands(self):
        self.session.set_auto_send(True)
        cmds.file(save=True, force=True)  # not connected: auto-send does not connect
        self.assertEqual(self.server.scenes, [])
        self.session.connect()
        self.pump_until(lambda: self.session.connection_state == link.CONNECTED)
        cmds.file(save=True, force=True)
        self.pump_until(self.ready(1))
        self.session.set_auto_send(False)
        folder = tempfile.mkdtemp(prefix="srtrack-export-")
        self.session.restart_race()
        self.session.export_game_files(folder)
        self.pump_until(lambda: len(self.server.commands) == 2)
        self.assertEqual(self.server.commands,
                         [{"cmd": "restart"}, {"cmd": "export", "path": os.path.normpath(folder)}])
        self.session.disconnect()
        self.session.restart_race()
        self.assertIn("Not connected to the game", self.session.log_entries[-1].text)

    def saves(self):
        return [c for c in self.server.commands if c["cmd"] == "save"]

    def test_save_to_game(self):
        # not connected: said, nothing sent
        self.assertFalse(self.session.save_to_game())
        self.assertIn("Not saved: not connected to the game", self.log_text())
        self.session.connect()
        self.pump_until(lambda: self.session.can_save)
        self.assertEqual(self.session.save_state, "")
        # never sent: the scene goes first, the save follows once it is raced
        self.assertTrue(self.session.save_to_game())
        self.assertEqual((self.session.save_state, self.saves()), ("saving", []))
        self.pump_until(lambda: self.session.save_state == "saved")
        self.assertEqual((len(self.server.scenes), len(self.saves())), (1, 1))
        self.assertIn("ok: Saved to the game (rev 1): tracks\\rally_japan.srts", self.log_text())
        self.assertEqual(self.session.status["state"], "ready")  # the race's own state stays
        # a change that is sent only
        cmds.move(0, 1, 0, "|SR_TRACK|SCENERY", relative=True)
        self.session.send()
        self.pump_until(self.ready(2))
        self.assertEqual((self.session.save_state, len(self.saves())), ("unsaved", 1))
        # what the game has already is not sent again
        self.assertTrue(self.session.save_to_game())
        self.pump_until(lambda: self.session.save_state == "saved")
        self.assertEqual((len(self.server.scenes), len(self.saves())), (2, 2))
        # one not sent yet is
        cmds.move(0, 1, 0, "|SR_TRACK|SCENERY", relative=True)
        self.session.save_to_game()
        self.pump_until(lambda: self.session.save_state == "saved")
        self.assertEqual((len(self.server.scenes), len(self.saves())), (3, 3))
        # sent a moment ago and not raced yet: waited for, not sent twice
        cmds.move(0, 1, 0, "|SR_TRACK|SCENERY", relative=True)
        self.session.send()
        self.session.save_to_game()
        self.pump_until(lambda: self.session.save_state == "saved")
        self.assertEqual((len(self.server.scenes), len(self.saves())), (4, 4))
        # another game: nothing is known of it
        self.session.disconnect()
        self.session.connect()
        self.pump_until(lambda: self.session.can_save)
        self.assertEqual(self.session.save_state, "")

    def test_save_waits_for_textures(self):
        self.session.send()
        self.pump_until(self.ready(1))
        self.server.forget(self.server.scenes[0][0].texture_hashes()[:1])
        cmds.move(0, 1, 0, "|SR_TRACK|SCENERY", relative=True)
        self.session.save_to_game()  # the game asks for the texture first
        self.pump_until(lambda: self.session.save_state == "saved")
        self.assertEqual((len(self.server.scenes), len(self.saves())), (3, 1))

    def test_save_refused(self):
        self.session.send()
        self.pump_until(self.ready(1))
        # the game cannot write its file
        self.server.save_error = "tracks: access denied"
        self.session.save_to_game()
        self.pump_until(lambda: "error: Not saved to the game: tracks: access denied." in self.log_text())
        self.assertEqual((self.session.save_state, self.session.status["state"]), ("unsaved", "ready"))
        # the game cannot use the track: it keeps the one before, nothing is saved
        self.server.broken = True
        cmds.move(0, 1, 0, "|SR_TRACK|SCENERY", relative=True)
        self.session.save_to_game()
        self.pump_until(lambda: "Not saved to the game: the game could not use the track." in self.log_text())
        self.assertEqual((self.session.save_state, len(self.saves())), ("unsaved", 1))
        # the connection is lost while waiting
        self.session.save_to_game()
        self.server.drop_client()
        self.pump_until(lambda: "Not saved to the game: the connection to the game was lost." in self.log_text())
        # an error in the scene
        cmds.delete(tools.role_group(cv.ROLE_ROAD))
        self.pump_until(lambda: self.session.can_save)
        self.assertFalse(self.session.save_to_game())
        self.assertIn("Not saved: fix the errors above.", self.log_text())

    def test_a_game_that_cannot_save(self):
        self.server.save = False
        self.session.send()
        self.pump_until(self.ready(1))
        self.assertFalse(self.session.save_to_game())
        self.assertIn("this ScreamerRally.exe cannot save the track", self.log_text())
        self.assertEqual((self.session.save_state, self.server.commands), ("", []))

    def test_the_game_to_start(self):
        # beside a copy of the package: the one game folder first, else the build and the editor's data
        root = tempfile.mkdtemp(prefix="srtrack-repo-")

        def file(*parts):
            path = os.path.join(root, *parts)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "w").close()
            return path

        own, session.__file__ = session.__file__, os.path.join(root, "tools", "maya", "srtrack", "session.py")
        try:
            self.assertEqual(session.default_game_paths(), ("", ""))
            built = file("target", "i686-pc-windows-msvc", "release", "ScreamerRally.exe")
            data = os.path.dirname(file("work", "track-editor", "editor-data", "settings.ini"))
            self.assertEqual(session.default_game_paths(), (built, data))
            installed = file("game", "ScreamerRally.exe")
            self.assertEqual(session.default_game_paths(), (installed, ""))
        finally:
            session.__file__ = own

    def test_game_not_running(self):
        self.server.stop()
        self.session.set_auto_reconnect(False)
        self.session.send()
        self.pump_until(lambda: "scene was not sent" in self.log_text())
        self.assertIn("Cannot reach the game", self.log_text())

    def test_start_game(self):
        # no game at the path: a clear error, nothing started
        self.session.set_game_paths(os.path.join(tempfile.gettempdir(), "no-such-ScreamerRally.exe"), "")
        self.assertFalse(self.session.start_game())
        self.assertIn("The game was not found", self.log_text())
        # a stand-in program (it exits at once on the editor's arguments): started, then the
        # session connects to the game (the mock) and a second click only says so
        import sys
        self.session.set_game_paths(sys.executable, tempfile.gettempdir())
        self.assertTrue(self.session.start_game())
        self.assertIn("Starting the game", self.log_text())
        self.pump_until(lambda: self.session.connection_state == link.CONNECTED)
        self.assertFalse(self.session.start_game())
        self.assertIn("already running and connected", self.log_text())
        self.session._game.wait(10)

    def test_validate_and_save(self):
        issues = self.session.validate()
        self.assertEqual([i for i in issues if i.level != "info"], [])
        self.assertIn("Validation: 0 errors, 0 warnings", self.log_text())
        path = os.path.join(tempfile.mkdtemp(prefix="srtrack-save-"), "track.srts")
        self.assertTrue(self.session.save_srts(path))
        self.assertEqual(len(srts.load(path).nodes), 51)

    def test_errors_block_the_send(self):
        cmds.delete(tools.role_group(cv.ROLE_ROAD))
        self.assertFalse(self.session.send())
        self.assertIn("No road", self.log_text())
        self.assertFalse(self.session.link.running)

    def test_scene_tools(self):
        cmds.file(new=True, force=True)
        self.session.create_template()
        self.assertIn("Created SR_TRACK, ROAD, SCENERY", self.log_text())
        for role, group in cv.ROLE_GROUPS.items():
            self.assertTrue(cmds.objExists(f"|SR_TRACK|{group}"), group)
        self.assertEqual(cmds.getAttr("sr_cutout.srKind", asString=True), "cutout")
        self.assertTrue(cmds.getAttr("sr_cutout.srDoubleSided"))
        self.session.create_template()
        self.assertIn("complete already", self.session.log_entries[-1].text)
        cube = cmds.polyCube(name="house")[0]
        cmds.select(cube)
        self.session.tag_selection(cv.ROLE_SCENERY, "group")
        self.assertTrue(cmds.objExists("|SR_TRACK|SCENERY|house"))
        cmds.undo()  # one undo step per tool
        self.assertTrue(cmds.objExists("|house"))
        cmds.select(cube)
        self.session.tag_selection(cv.ROLE_SKY, "attribute")
        self.assertEqual(cmds.getAttr("house.srRole"), "sky")
        self.session.tag_selection(cv.ROLE_SKY, "clear")
        self.assertFalse(cmds.attributeQuery("srRole", node="house", exists=True))
        (shader,) = tools.selected_materials()  # Maya 2025's default material (standardSurface1)
        self.session.set_material_attribute(cv.ROAD_KIND_ATTR, "mud")
        self.assertEqual(cmds.getAttr(f"{shader}.srRoadKind", asString=True), "mud")
        self.session.set_material_attribute(cv.KIND_ATTR, "blend")
        self.session.set_material_attribute(cv.DOUBLE_ATTR, True)
        self.assertEqual((cmds.getAttr(f"{shader}.srKind", asString=True), cmds.getAttr(f"{shader}.srDoubleSided")),
                         ("blend", True))
        cmds.select(clear=True)
        self.session.tag_selection(cv.ROLE_ROAD, "group")
        self.assertIn("select objects first", self.session.log_entries[-1].text)
        self.session.select_nodes(["|house", "|gone"])
        self.assertEqual(cmds.ls(selection=True), ["house"])


if __name__ == "__main__":
    unittest.main()
