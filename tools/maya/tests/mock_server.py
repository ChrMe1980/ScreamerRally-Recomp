"""A stand-in for the editor game's live link server (docs/06-track-editor.md), pure Python,
for the tests: one client at a time, HELLO with the texture hashes it holds, SCENE parsed
with srtrack.srts and answered with STATUS received / compiling / loading / ready, or an
error listing the missing textures; PING answered; COMMAND recorded and acknowledged with a
LOG line, cmd=save with STATUS saved (or an error)."""

import select
import socket
import threading
import time

from srtrack import link, srts


class MockGame:
    def __init__(self, textures=(), server_name="ScreamerRally mock", protocol=link.PROTOCOL, save=True):
        self.held = set(textures)
        self.server_name = server_name
        self.protocol = protocol
        self.save = save  # announces that it can save the track
        self.save_error = ""  # why it cannot, when asked to
        self.broken = False  # refuses every scene
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.scenes = []  # (scene, TEXR hashes in that message)
        self.commands = []
        self.hellos = []
        self.pings_received = 0
        self.connections = 0
        self.rev = 0
        self.silent = False  # accept but never answer (HELLO timeout tests)
        self.garbage = False  # answer with a broken header (protocol error tests)
        self._client = None
        self._lock = threading.Lock()
        self._outgoing = []
        self._ping_outstanding = False
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, name="mock-game", daemon=True)
        self._thread.start()

    # ------------------------------------------------------------------ test controls

    def stop(self):
        self._stop.set()
        self._thread.join(timeout=2)
        self.listener.close()

    def drop_client(self):
        """Closes the client's connection (the game crashed or restarted)."""
        with self._lock:
            if self._client:
                self._client.close()
                self._client = None

    def forget(self, hashes):
        """The game loses textures (the client does not know)."""
        self.held -= set(hashes)

    def ping(self):
        """Sends a PING of the server's own; the client must answer it."""
        self._ping_outstanding = True
        self._send(link.PING)

    @property
    def connected(self):
        return self._client is not None

    @property
    def waiting_for_ping(self):
        return self._ping_outstanding

    # ------------------------------------------------------------------ server

    def _send(self, kind, text=""):
        with self._lock:
            client = self._client
        if client is not None:
            try:
                client.sendall(link.text_frame(kind, text))
            except OSError:
                pass

    def _status(self, **props):
        self._send(link.STATUS, srts.encode_props(props))

    def _serve(self):
        while not self._stop.is_set():
            if not select.select([self.listener], [], [], 0.05)[0]:
                continue
            client, _ = self.listener.accept()
            self.connections += 1
            with self._lock:
                self._client = client
            if self.garbage:
                client.sendall(b"JUNK" + bytes(8))
            elif not self.silent:
                hashes = ",".join(srts.hash_hex(h) for h in sorted(self.held))
                hello = {"server": self.server_name, "protocol": self.protocol, "textures": hashes}
                if self.save:
                    hello["save"] = 1
                self._send(link.HELLO, srts.encode_props(hello))
            self._read(client)

    def _read(self, client):
        reader = link.FrameReader()
        while not self._stop.is_set():
            try:
                ready = select.select([client], [], [], 0.05)[0]
                data = client.recv(1 << 16) if ready else None
            except OSError:
                break
            if data == b"":
                break
            if data:
                for kind, payload in reader.feed(data):
                    self._handle(kind, payload)
        with self._lock:
            if self._client is client:
                self._client = None
        client.close()

    def _handle(self, kind, payload):
        if kind == link.HELLO:
            self.hellos.append(srts.decode_props(payload.decode("utf-8")))
        elif kind == link.SCENE:
            scene = srts.read(payload)
            self.scenes.append((scene, set(scene.textures)))
            self.held |= set(scene.textures)
            self.rev += 1
            missing = [h for h in scene.texture_hashes() if h not in self.held]
            self._status(state="received", rev=self.rev)
            if missing:
                self._status(state="error", rev=self.rev, message=f"{len(missing)} textures missing",
                             missing=",".join(srts.hash_hex(h) for h in missing))
                return
            self._status(state="compiling", rev=self.rev)
            if self.broken:
                self._status(state="error", rev=self.rev, message="the scene has no road")
                return
            self._send(link.LOG, f"compiled {len(scene.meshes)} meshes, {len(scene.nodes)} nodes")
            time.sleep(0.01)
            self._status(state="loading", rev=self.rev, ms_compile=12)
            self._status(state="ready", rev=self.rev, ms_compile=12, ms_load=34, track="MAP8",
                         warnings="sky texture made smaller|3 faces cut at texture boundaries")
        elif kind == link.PING:
            self.pings_received += 1
            if self._ping_outstanding:
                self._ping_outstanding = False
            else:
                self._send(link.PING)
        elif kind == link.COMMAND:
            props = srts.decode_props(payload.decode("utf-8"))
            self.commands.append(props)
            if props.get("cmd") == "save":
                if self.save_error:
                    self._status(state="error", rev=self.rev, message=self.save_error)
                else:
                    self._status(state="saved", rev=self.rev, message="tracks\\rally_japan.srts, 10.4 MB")
                return
            self._send(link.LOG, f"command {props.get('cmd')} done")
