"""TCP client for the editor game's live link (docs/06-track-editor.md, "The live link protocol").

Frames are ``"SRL1" | u32 type | u32 payload length | payload`` (little-endian). Text
payloads (HELLO, STATUS and COMMAND props, LOG lines) are plain UTF-8 without a length
prefix: the frame length already delimits them.

LinkClient never blocks its caller: one background thread owns the socket (non-blocking,
driven by select) and reports everything through ``on_event(kind, data)``, called *on that
thread*; the Maya session forwards the events to Maya's main thread. Events:

* ``("state", {"state": DISCONNECTED | CONNECTING | CONNECTED, "reason": str})``
* ``("hello", props)``   the game's HELLO (server name, protocol, texture hashes)
* ``("status", props)``  a STATUS (state, rev, message, warnings, missing, timings, track)
* ``("log", text)``      a LOG line from the game
* ``("sent", info)``     a SCENE went out: ``{"bytes", "textures", "resend"}``
* ``("error", text)``    a problem the user should read

Texture bookkeeping per connection: the hashes the game listed in its HELLO plus the ones
sent on this connection are not sent again; a STATUS ``missing=`` list removes hashes from
both and the last scene is sent again with those textures (at most MAX_RESENDS times per
scene). Everything is forgotten when the connection ends.

PING frames carry no request/reply flag, so a PING that arrives while this client waits for
the answer to its own PING is taken as that answer; any other PING is answered. (Answering
every PING would make two such peers ping-pong forever.)

This module has no Maya dependency.
"""

import collections
import select
import socket
import struct
import threading
import time

from . import srts

PROTOCOL = 1
MAGIC = b"SRL1"
HELLO, SCENE, STATUS, PING, COMMAND, LOG = 1, 2, 3, 4, 5, 6
MESSAGE_NAMES = {HELLO: "HELLO", SCENE: "SCENE", STATUS: "STATUS", PING: "PING", COMMAND: "COMMAND", LOG: "LOG"}
HEADER = struct.Struct("<4sII")
MAX_INCOMING = 64 * 1024 * 1024
MAX_RESENDS = 2

DISCONNECTED, CONNECTING, CONNECTED = "disconnected", "connecting", "connected"


class ProtocolError(Exception):
    """The peer sent something this protocol does not allow."""


def frame(kind, payload=b""):
    """One message: header + payload."""
    return HEADER.pack(MAGIC, kind, len(payload)) + payload


def text_frame(kind, text):
    return frame(kind, text.encode("utf-8"))


class FrameReader:
    """Splits a byte stream into (type, payload) messages."""

    def __init__(self, max_payload=MAX_INCOMING):
        self.buffer = bytearray()
        self.max_payload = max_payload

    def feed(self, data):
        self.buffer += data
        messages = []
        while len(self.buffer) >= HEADER.size:
            magic, kind, length = HEADER.unpack_from(self.buffer)
            if magic != MAGIC:
                raise ProtocolError(f"bad message header {bytes(self.buffer[:4])!r} (expected {MAGIC!r})")
            if length > self.max_payload:
                raise ProtocolError(f"message of {length} bytes is larger than the {self.max_payload} allowed")
            if len(self.buffer) < HEADER.size + length:
                break
            messages.append((kind, bytes(self.buffer[HEADER.size:HEADER.size + length])))
            del self.buffer[:HEADER.size + length]
        return messages


def decode_text(payload):
    return payload.decode("utf-8", errors="replace")


class _Connection:
    """State of one TCP connection (lives on the worker thread only)."""

    def __init__(self, sock):
        self.sock = sock
        self.reader = FrameReader()
        self.outgoing = bytearray()
        self.hello = False
        self.server_textures = set()
        self.sent_textures = set()
        self.last_scene = None
        self.resends = 0
        self.ping_outstanding = False
        now = time.monotonic()
        self.opened = self.last_heard = self.last_spoke = now

    def queue(self, data):
        self.outgoing += data


class LinkClient:
    """Connects to the editor game and exchanges messages on a background thread."""

    def __init__(self, on_event, client_name, connect_timeout=3.0, hello_timeout=5.0, ping_interval=5.0,
                 idle_timeout=60.0, reconnect_delay=2.0):
        self._on_event = on_event
        self.client_name = client_name
        self.connect_timeout = connect_timeout
        self.hello_timeout = hello_timeout
        self.ping_interval = ping_interval
        self.idle_timeout = idle_timeout
        self.reconnect_delay = reconnect_delay
        self.auto_reconnect = False
        self.state = DISCONNECTED
        self.server = {}  # props of the game's last HELLO
        self._lock = threading.Lock()
        self._requests = collections.deque()
        self._worker = None  # (thread, stop event, wake socket pair, generation)
        self._generation = 0

    # ------------------------------------------------------------------ caller side (any thread)

    @property
    def running(self):
        """True while the worker is connected, connecting or waiting to reconnect."""
        return self._worker is not None and self._worker[0].is_alive() and not self._worker[1].is_set()

    def connect(self, host, port):
        """Starts connecting (returns at once). An existing connection is closed first."""
        self.disconnect()
        with self._lock:
            self._generation += 1
            generation = self._generation
            stop = threading.Event()
            wake = socket.socketpair()
            thread = threading.Thread(target=self._run, args=(host, int(port), stop, wake, generation),
                                      name="srtrack-link", daemon=True)
            self._worker = (thread, stop, wake, generation)
        thread.start()

    def disconnect(self):
        """Closes the connection and stops reconnecting. Pending sends are dropped."""
        with self._lock:
            worker, self._worker = self._worker, None
            self._requests.clear()
            self._generation += 1  # from now on the old worker's events are dropped
            changed = self.state != DISCONNECTED
            self.state = DISCONNECTED
            self.server = {}
        if worker is None:
            return
        thread, stop, wake, _ = worker
        stop.set()
        self._wake(wake)
        thread.join(timeout=0.5)  # a connect() in progress may take longer; the thread is a daemon
        if changed:
            self._on_event("state", {"state": DISCONNECTED, "reason": "disconnected"})

    def send_scene(self, scene):
        """Queues a scene (srts.Scene, not modified afterwards). Sent as soon as the game has
        said HELLO; a newer scene replaces one still waiting. False when not connected or
        connecting."""
        return self._request(("scene", scene))

    def send_command(self, props):
        """Queues a COMMAND (e.g. {"cmd": "restart"}). False when not connected or connecting."""
        return self._request(("command", dict(props)))

    def _request(self, request):
        with self._lock:
            if self._worker is None:
                return False
            if request[0] == "scene":
                self._requests = collections.deque(r for r in self._requests if r[0] != "scene")
            self._requests.append(request)
            wake = self._worker[2]
        self._wake(wake)
        return True

    @staticmethod
    def _wake(wake):
        try:
            wake[1].send(b"!")
        except OSError:
            pass  # the worker has ended and closed its wake-up pair

    # ------------------------------------------------------------------ events

    def _emit(self, generation, kind, data):
        if generation == self._generation:
            self._on_event(kind, data)

    def _set_state(self, generation, state, reason=""):
        """Changes the state and reports it (only real changes are reported). Events can
        arrive late: listeners should read ``state`` for the current one."""
        with self._lock:
            if generation != self._generation or state == self.state:
                return
            self.state = state
        self._on_event("state", {"state": state, "reason": reason})

    # ------------------------------------------------------------------ worker thread

    def _run(self, host, port, stop, wake_pair, generation):
        wake = wake_pair[0]
        reported_failure = False
        try:
            while not stop.is_set():
                self._set_state(generation, CONNECTING, f"connecting to {host}:{port}")
                try:
                    sock = socket.create_connection((host, port), timeout=self.connect_timeout)
                except OSError as error:
                    if not reported_failure and not stop.is_set():
                        retry = f" Retrying every {self.reconnect_delay:g} s." if self.auto_reconnect else ""
                        self._emit(generation, "error", f"Cannot reach the game at {host}:{port} ({_reason(error)}). "
                                                        f"Is ScreamerRally.exe running with --track-editor?{retry}")
                        reported_failure = True
                else:
                    reported_failure = False
                    reason = self._serve(_Connection(sock), host, port, stop, wake, generation)
                    if stop.is_set():
                        break
                    self.server = {}
                    self._set_state(generation, DISCONNECTED, reason)
                    self._emit(generation, "error", f"Connection to the game lost: {reason}.")
                if stop.is_set() or not self.auto_reconnect:
                    break
                self._fail_requests(generation, keep_scene=True)
                if select.select([wake], [], [], self.reconnect_delay)[0]:
                    _drain(wake)
        finally:
            wake_pair[0].close()
            wake_pair[1].close()
        if stop.is_set():
            return
        # Ended by itself (no auto-reconnect): forget the worker and what was waiting for it.
        with self._lock:
            if self._worker is None or self._worker[3] != generation:
                return
            self._worker = None
        self._fail_requests(generation, keep_scene=False)
        self._set_state(generation, DISCONNECTED, "not connected")

    def _fail_requests(self, generation, keep_scene):
        """Drops the queued requests that cannot be sent now (all, or all but a scene)."""
        with self._lock:
            failed = [r for r in self._requests if not (keep_scene and r[0] == "scene")]
            self._requests = collections.deque(r for r in self._requests if keep_scene and r[0] == "scene")
        for kind, data in failed:
            what = "The scene was" if kind == "scene" else f"Command '{data.get('cmd', '?')}' was"
            self._emit(generation, "error", f"{what} not sent: no connection to the game.")

    def _serve(self, conn, host, port, stop, wake, generation):
        """Runs one connection until it ends; returns why it ended."""
        sock = conn.sock
        sock.setblocking(False)
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        conn.queue(text_frame(HELLO, srts.encode_props({"client": self.client_name, "protocol": PROTOCOL})))
        try:
            while not stop.is_set():
                if conn.hello:
                    self._take_requests(conn, generation)
                readable, writable, _ = select.select([sock, wake], [sock] if conn.outgoing else [], [],
                                                      self._timeout(conn))
                now = time.monotonic()
                if wake in readable:
                    _drain(wake)
                if sock in readable:
                    try:
                        data = sock.recv(1 << 16)
                    except BlockingIOError:
                        data = None
                    if data == b"":
                        return "the game closed the connection"
                    if data:
                        conn.last_heard = now
                        for kind, payload in conn.reader.feed(data):
                            self._handle(conn, kind, payload, host, port, generation)
                if sock in writable and conn.outgoing:
                    try:
                        sent = sock.send(conn.outgoing[:1 << 20])
                    except BlockingIOError:
                        sent = 0
                    if sent:
                        del conn.outgoing[:sent]
                        conn.last_spoke = now
                if not conn.hello and now - conn.opened > self.hello_timeout:
                    return (f"no HELLO from {host}:{port} within {self.hello_timeout:g} s (is it the game's "
                            "track editor port?)")
                alive = max(conn.last_heard, conn.last_spoke) if conn.outgoing else conn.last_heard
                if now - alive > self.idle_timeout:
                    return f"the game did not answer for {self.idle_timeout:g} s"
                if conn.hello and not conn.ping_outstanding and not conn.outgoing \
                        and now - max(conn.last_heard, conn.last_spoke) > self.ping_interval:
                    conn.queue(frame(PING))
                    conn.ping_outstanding = True
            return "disconnected"
        except ProtocolError as error:
            return f"protocol error: {error}"
        except OSError as error:
            return _reason(error)
        finally:
            sock.close()

    def _timeout(self, conn):
        if not conn.hello:
            return 0.25
        return max(0.05, min(1.0, self.ping_interval / 2))

    def _take_requests(self, conn, generation):
        while True:
            with self._lock:
                if not self._requests:
                    return
                kind, data = self._requests.popleft()
            if kind == "scene":
                conn.resends = 0
                self._send_scene(conn, data, False, generation)
            else:
                conn.queue(text_frame(COMMAND, srts.encode_props(data)))

    def _send_scene(self, conn, scene, resend, generation):
        include = {h for h in scene.textures if h not in conn.server_textures and h not in conn.sent_textures}
        try:
            data = srts.write(scene, include)
        except srts.SrtsError as error:
            self._emit(generation, "error", f"The scene could not be written: {error}")
            return
        conn.queue(frame(SCENE, data))
        conn.sent_textures |= include
        conn.last_scene = scene
        self._emit(generation, "sent", {"bytes": len(data), "textures": len(include), "resend": resend})

    def _handle(self, conn, kind, payload, host, port, generation):
        if kind == HELLO:
            props = srts.decode_props(decode_text(payload))
            if props.get("protocol", "").strip() != str(PROTOCOL):
                raise ProtocolError(f"the game speaks protocol {props.get('protocol', '?')}, this panel speaks "
                                    f"{PROTOCOL}: update the panel or the game")
            try:
                conn.server_textures = srts.parse_hash_list(props.get("textures", ""))
            except srts.SrtsError as error:
                raise ProtocolError(f"HELLO textures: {error}") from None
            conn.hello = True
            self.server = props
            self._set_state(generation, CONNECTED, f"connected to {host}:{port}")
            self._emit(generation, "hello", props)
        elif kind == STATUS:
            props = srts.decode_props(decode_text(payload))
            self._emit(generation, "status", props)
            if props.get("missing", "").strip():
                self._resend(conn, props["missing"], generation)
        elif kind == PING:
            if conn.ping_outstanding:
                conn.ping_outstanding = False
            else:
                conn.queue(frame(PING))
        elif kind == LOG:
            self._emit(generation, "log", decode_text(payload).rstrip("\r\n"))
        else:
            name = MESSAGE_NAMES.get(kind, str(kind))
            self._emit(generation, "log", f"(ignored a {name} message from the game: not expected by this panel)")

    def _resend(self, conn, missing_text, generation):
        try:
            missing = srts.parse_hash_list(missing_text)
        except srts.SrtsError as error:
            self._emit(generation, "error", f"The game's missing texture list is unreadable: {error}")
            return
        conn.server_textures -= missing
        conn.sent_textures -= missing
        scene = conn.last_scene
        if scene is None:
            self._emit(generation, "error", "The game asked for textures before any scene was sent.")
            return
        unknown = missing - set(scene.textures)
        if unknown:
            self._emit(generation, "error", "The game asked for textures this scene does not use: "
                                            + ", ".join(srts.hash_hex(h) for h in sorted(unknown)))
        if not missing & set(scene.textures):
            return
        if conn.resends >= MAX_RESENDS:
            self._emit(generation, "error", f"The game still misses textures after {MAX_RESENDS} resends: "
                                            "not sending again. Send the scene again to retry.")
            return
        conn.resends += 1
        self._send_scene(conn, scene, True, generation)


def _drain(wake):
    try:
        wake.recv(4096)
    except OSError:
        pass


def _reason(error):
    if isinstance(error, ConnectionRefusedError):
        return "connection refused"
    if isinstance(error, socket.timeout):
        return "timed out"
    if isinstance(error, ConnectionResetError):
        return "connection reset by the game"
    return error.strerror or str(error)
