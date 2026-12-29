"""Live link client against the mock game server: HELLO, texture bookkeeping, missing-texture
resend, STATUS, LOG, COMMAND, PING, failures and reconnection (no Maya)."""

import unittest

import numpy as np

from helpers import Events, wait_until
from mock_server import MockGame
from srtrack import link, srts
from test_srts import sample_scene


def fast_client(events, **options):
    settings = dict(connect_timeout=1.0, hello_timeout=1.0, ping_interval=5.0, idle_timeout=10.0, reconnect_delay=0.2)
    settings.update(options)
    return link.LinkClient(events, "tests srtrack", **settings)


class LinkTest(unittest.TestCase):
    def setUp(self):
        self.scene = sample_scene(3)
        self.hashes = self.scene.texture_hashes()
        self.server = MockGame(textures=[self.hashes[0]])
        self.events = Events()
        self.client = fast_client(self.events)

    def tearDown(self):
        self.client.disconnect()
        self.server.stop()

    def connect(self):
        self.client.connect("127.0.0.1", self.server.port)
        return self.events.wait("hello")

    def send_and_wait_ready(self, scene):
        self.assertTrue(self.client.send_scene(scene))
        return self.events.wait("status", lambda p: p.get("state") == "ready")

    def test_hello_and_textures_sent_once(self):
        self.client.connect("127.0.0.1", self.server.port)
        self.assertTrue(self.client.send_scene(self.scene))  # queued until the game's HELLO
        hello = self.events.wait("hello")
        self.assertEqual(hello["server"], "ScreamerRally mock")
        self.assertTrue(wait_until(lambda: self.server.hellos))
        self.assertEqual(self.server.hellos[0], {"client": "tests srtrack", "protocol": "1"})
        self.assertEqual(self.client.state, link.CONNECTED)
        ready = self.events.wait("status", lambda p: p.get("state") == "ready")
        self.assertEqual((ready["rev"], ready["track"], ready["ms_load"]), ("1", "MAP8", "34"))
        self.assertEqual(self.server.scenes[0][1], set(self.hashes[1:]))  # the game had the first one
        sent = [e[1] for e in self.events.seen if e[0] == "sent"]
        self.assertEqual(sent[0]["textures"], 2)
        self.send_and_wait_ready(self.scene)
        self.assertEqual(self.server.scenes[1][1], set())  # nothing again on this connection
        self.assertEqual(len(self.server.scenes[1][0].meshes), 1)

    def test_missing_textures_are_sent_again(self):
        self.connect()
        self.send_and_wait_ready(self.scene)
        lost = self.hashes[2]
        self.server.forget([lost])
        self.client.send_scene(self.scene)
        error = self.events.wait("status", lambda p: p.get("state") == "error")
        self.assertEqual(srts.parse_hash_list(error["missing"]), {lost})
        self.events.wait("status", lambda p: p.get("state") == "ready")
        self.assertEqual([s[1] for s in self.server.scenes[1:]], [set(), {lost}])
        resend = [e[1] for e in self.events.seen if e[0] == "sent"][-1]
        self.assertEqual((resend["resend"], resend["textures"]), (True, 1))

    def test_status_log_and_commands(self):
        self.connect()
        self.send_and_wait_ready(self.scene)
        self.assertIn(("log", "compiled 1 meshes, 2 nodes"), self.events.seen)
        self.assertTrue(self.client.send_command({"cmd": "restart"}))
        self.assertTrue(self.client.send_command({"cmd": "export", "path": "C:\\out dir"}))
        self.assertEqual(self.events.wait("log", lambda t: "export" in t), "command export done")
        self.assertEqual(self.server.commands, [{"cmd": "restart"}, {"cmd": "export", "path": "C:\\out dir"}])

    def test_keep_alive_pings(self):
        self.client.ping_interval = 0.1
        self.connect()
        self.assertTrue(wait_until(lambda: self.server.pings_received >= 3, timeout=3))
        self.client.ping_interval = 60
        self.server.ping()
        self.assertTrue(wait_until(lambda: not self.server.waiting_for_ping, timeout=3))  # answered
        self.assertEqual(self.client.state, link.CONNECTED)

    def test_game_not_running(self):
        port = self.server.port
        self.server.stop()
        self.client.connect("127.0.0.1", port)
        error = self.events.wait("error")
        self.assertIn("Cannot reach the game", error)
        self.events.wait("state", lambda d: d["state"] == link.DISCONNECTED)
        self.assertTrue(wait_until(lambda: not self.client.running))
        self.assertFalse(self.client.send_scene(self.scene))

    def test_scene_dropped_when_connection_fails(self):
        port = self.server.port
        self.server.stop()
        self.client.connect("127.0.0.1", port)
        self.client.send_scene(self.scene)
        self.events.wait("error", lambda text: "scene was not sent" in text)

    def test_reconnect_after_game_restart(self):
        self.client.auto_reconnect = True
        self.connect()
        self.send_and_wait_ready(self.scene)
        self.server.held.clear()  # the game restarts with an empty texture cache
        self.server.drop_client()
        self.events.wait("error", lambda text: "lost" in text)
        self.events.wait("state", lambda d: d["state"] == link.CONNECTED)
        self.send_and_wait_ready(self.scene)
        self.assertEqual(self.server.connections, 2)
        self.assertEqual(self.server.scenes[-1][1], set(self.hashes))  # bookkeeping was reset

    def test_disconnect(self):
        self.connect()
        self.client.disconnect()
        self.assertEqual(self.client.state, link.DISCONNECTED)
        self.assertFalse(self.client.running)
        self.assertFalse(self.client.send_scene(self.scene))
        self.assertTrue(wait_until(lambda: not self.server.connected))


class FailureTest(unittest.TestCase):
    def setUp(self):
        self.events = Events()
        self.client = fast_client(self.events)
        self.server = None

    def tearDown(self):
        self.client.disconnect()
        if self.server:
            self.server.stop()

    def expect_lost(self, server, fragment):
        self.server = server
        self.client.connect("127.0.0.1", server.port)
        error = self.events.wait("error", lambda text: "lost" in text)
        self.assertIn(fragment, error)

    def test_wrong_protocol(self):
        self.expect_lost(MockGame(protocol=2), "protocol 2")

    def test_garbage(self):
        server = MockGame()
        server.garbage = True
        self.expect_lost(server, "bad message header")

    def test_no_hello(self):
        server = MockGame()
        server.silent = True
        self.expect_lost(server, "no HELLO")

    def test_frame_reader(self):
        reader = link.FrameReader()
        data = link.frame(link.PING) + link.text_frame(link.LOG, "hé")
        messages = [m for i in range(len(data)) for m in reader.feed(data[i:i + 1])]
        self.assertEqual(messages, [(link.PING, b""), (link.LOG, "hé".encode())])
        with self.assertRaises(link.ProtocolError):
            link.FrameReader(max_payload=10).feed(link.frame(link.SCENE, bytes(11)))


class LargeSceneTest(unittest.TestCase):
    def test_large_scene_does_not_block_pings(self):
        server = MockGame()
        events = Events()
        client = fast_client(events, ping_interval=0.05)
        try:
            scene = sample_scene(1)
            big = srts.Texture.from_rgba("big", np.random.default_rng(1).integers(0, 256, (1024, 1024, 4), np.uint8))
            scene.textures[big.hash] = big
            scene.materials.append(srts.Material("big", big.hash))
            client.connect("127.0.0.1", server.port)
            events.wait("hello")
            client.send_scene(scene)
            events.wait("status", lambda p: p.get("state") == "ready")
            self.assertIn(big.hash, server.scenes[0][1])
        finally:
            client.disconnect()
            server.stop()


if __name__ == "__main__":
    unittest.main()
