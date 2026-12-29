"""The one Screamer Rally track session of this Maya: the link to the game, the texture
cache, the panel's settings and every action the panel, the shelf and the hotkeys run.

The link's background thread reports events; in interactive Maya they are forwarded to the
main thread with maya.utils.executeDeferred, so listeners (the panel) and the Maya calls
they make always run on the main thread. In batch / mayapy (tests, scripts) events wait in
a queue until pump() handles them.

Settings (address, auto-send, auto-reconnect, last folders) are Maya optionVars.
"""

import collections
import contextlib
import hashlib
import os
import queue
import subprocess
import time
import traceback

import maya.api.OpenMaya as om
import maya.cmds as cmds
import maya.utils

from . import collect, link, srts, tools, validate
from . import conventions as cv
from .textures import TextureCache

OPTION_PREFIX = "srtrack_"
LOG_LENGTH = 1000
#: How often the package's files are looked at for an update (interactive Maya).
UPDATE_POLL_MS = 2000

# Log levels: validate's "error", "warning", "info", plus "ok" (done) and "game" (game's LOG).
LogEntry = collections.namedtuple("LogEntry", "time level text nodes")


def parse_address(text):
    """'host:port' or 'host' -> (host, port). ValueError with a readable message."""
    text = text.strip()
    host, sep, port = text.rpartition(":")
    if not sep:
        host, port = text, str(cv.DEFAULT_PORT)
    if not host:
        raise ValueError(f"'{text}' has no host: use host:port, e.g. {cv.DEFAULT_HOST}:{cv.DEFAULT_PORT}")
    if not port.isdigit() or not 0 < int(port) < 65536:
        raise ValueError(f"'{port}' is not a port number (1-65535)")
    return host, int(port)


def _size(count):
    return f"{count / 1048576:.1f} MB" if count >= 1048576 else f"{count / 1024:.0f} KB"


def _plural(count, word):
    return f"{count} {word}" + ("" if count == 1 else "s")


def default_game_paths():
    """(exe, data folder) guessed from where this package lives in the ScreamerRally checkout: the
    game in its folder ``game``, which has its own data; before there is one, the release build
    and the editor's data folder (work/track-editor/editor-data), when they exist; else empty."""
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
    installed = os.path.join(root, "game", "ScreamerRally.exe")
    if os.path.isfile(installed):
        return installed, ""
    exe = os.path.join(root, "target", "i686-pc-windows-msvc", "release", "ScreamerRally.exe")
    data = os.path.join(root, "work", "track-editor", "editor-data")
    return (exe if os.path.isfile(exe) else "", data if os.path.isdir(data) else "")


# How far the last scene sent has come
QUEUED, SENT, READY, REFUSED = "queued", "sent", "ready", "refused"


def _content(scene):
    """What a scene holds, as a short text: two scenes with the same one are the same track. None
    when it cannot be written (sending it says why)."""
    try:
        return hashlib.blake2b(srts.write(scene, set()), digest_size=16).hexdigest()
    except srts.SrtsError:
        return None


class Session:
    """Link, texture cache, settings, log and the actions behind the panel's buttons. Use
    get_session() for the one session of this Maya."""

    def __init__(self):
        self.textures = TextureCache()
        self.link = link.LinkClient(self._from_link, collect.client_name())
        self.link.auto_reconnect = self.auto_reconnect
        self.log_entries = collections.deque(maxlen=LOG_LENGTH)
        self.server = {}  # the game's HELLO props while connected
        self.status = {}  # the game's last STATUS props
        self._listeners = []
        self._interactive = om.MGlobal.mayaState() == om.MGlobal.kInteractive
        self._inbox = queue.Queue()
        self._save_callback = None
        self._last_warnings = None
        self._game = None  # the game process this session started
        self._forget_game()
        self._watch_saves(self.auto_send)
        self._update_timer = None
        self._watch_updates()

    # ------------------------------------------------------------------ live update

    def _watch_updates(self):
        """Interactive Maya: the package reloads itself when its files change (reloader)."""
        if not self._interactive:
            return
        from PySide6 import QtCore
        from . import reloader
        self._update_watcher = reloader.Watcher()
        self._update_timer = QtCore.QTimer()
        self._update_timer.setInterval(UPDATE_POLL_MS)
        self._update_timer.timeout.connect(self._check_update)
        self._update_timer.start()

    def _check_update(self):
        try:
            changed = self._update_watcher.poll()
        except OSError:
            return
        if changed:
            from . import reloader
            maya.utils.executeDeferred(reloader.reload_package, changed)

    def export_state(self):
        """What a reloaded version's session takes over (reloader)."""
        return {"log": [tuple(e) for e in self.log_entries], "connected": self.connection_state != link.DISCONNECTED,
                "server": dict(self.server), "status": dict(self.status), "game": self._game,
                "track": {"content": self._content if self._step == READY else None, "in_game": self._in_game,
                          "saved": self._saved}}

    def import_state(self, state):
        for entry in state.get("log", ()):
            self.log_entries.append(LogEntry(*entry))
        self.status = dict(state.get("status") or {})
        self._game = state.get("game")
        track = state.get("track") or {}  # (a version without "Save to game" has none)
        self._content = track.get("content")
        self._step = READY if self._content else None
        self._in_game, self._saved = track.get("in_game"), track.get("saved")
        if state.get("connected"):
            self.connect()

    # ------------------------------------------------------------------ settings

    @staticmethod
    def _option(name, default):
        key = OPTION_PREFIX + name
        return cmds.optionVar(query=key) if cmds.optionVar(exists=key) else default

    @staticmethod
    def _set_option(name, value):
        key = OPTION_PREFIX + name
        if isinstance(value, (bool, int)):
            cmds.optionVar(intValue=(key, int(value)))
        else:
            cmds.optionVar(stringValue=(key, value))

    @property
    def address(self):
        return self._option("address", f"{cv.DEFAULT_HOST}:{cv.DEFAULT_PORT}")

    def set_address(self, text):
        """Stores 'host:port' (ValueError when malformed)."""
        host, port = parse_address(text)
        self._set_option("address", f"{host}:{port}")

    @property
    def auto_send(self):
        return bool(self._option("autoSend", 0))

    def set_auto_send(self, on):
        self._set_option("autoSend", bool(on))
        self._watch_saves(on)
        self.log("info", "Auto-send on save " + ("on: every save sends the track while connected." if on else "off."))

    @property
    def auto_reconnect(self):
        return bool(self._option("autoReconnect", 1))

    def set_auto_reconnect(self, on):
        self._set_option("autoReconnect", bool(on))
        self.link.auto_reconnect = bool(on)

    @property
    def game_exe(self):
        """The game to start (ScreamerRally.exe); by default this checkout's (default_game_paths)."""
        return self._option("gameExe", default_game_paths()[0])

    @property
    def game_data(self):
        """The game's data folder for --data ("" = the game's own, next to the exe)."""
        return self._option("gameData", default_game_paths()[1])

    def set_game_paths(self, exe, data):
        self._set_option("gameExe", exe.strip())
        self._set_option("gameData", data.strip())

    def folder(self, kind):
        """Last folder used for 'srts' or 'export' (default: the scene's folder)."""
        scene = cmds.file(query=True, sceneName=True)
        return self._option(kind + "Folder", os.path.dirname(scene) if scene else cmds.workspace(query=True,
                                                                                                    rootDirectory=True))

    def default_srts_path(self):
        scene = cmds.file(query=True, sceneName=True)
        base = os.path.splitext(os.path.basename(scene))[0] if scene else "track"
        return os.path.join(self.folder("srts"), base + ".srts")

    # ------------------------------------------------------------------ listeners and log

    def add_listener(self, listener):
        """listener(kind, data) on the main thread; kinds: state, server, status, saved (save_state
        may have changed), log."""
        if listener not in self._listeners:
            self._listeners.append(listener)

    def remove_listener(self, listener):
        if listener in self._listeners:
            self._listeners.remove(listener)

    def _notify(self, kind, data):
        for listener in list(self._listeners):
            try:
                listener(kind, data)
            except Exception:  # a broken listener must not stop the others
                traceback.print_exc()

    def log(self, level, text, nodes=()):
        entry = LogEntry(time.strftime("%H:%M:%S"), level, text, tuple(nodes))
        self.log_entries.append(entry)
        line = f"Screamer Rally: {text}"
        if level == validate.ERROR:
            om.MGlobal.displayError(line)
        elif level == validate.WARNING:
            om.MGlobal.displayWarning(line)
        else:
            om.MGlobal.displayInfo(line)
        self._notify("log", entry)

    def clear_log(self):
        self.log_entries.clear()

    # ------------------------------------------------------------------ link events

    @property
    def connection_state(self):
        return self.link.state

    def _from_link(self, kind, data):
        """Called on the link thread."""
        if self._interactive:
            maya.utils.executeDeferred(self._link_event, kind, data)
        else:
            self._inbox.put((kind, data))

    def pump(self, timeout=0.0):
        """Batch mode: handles the link events received so far, waiting up to ``timeout``
        seconds for the first one. Returns how many were handled."""
        handled = 0
        try:
            item = self._inbox.get(timeout=timeout) if timeout > 0 else self._inbox.get_nowait()
            while True:
                self._link_event(*item)
                handled += 1
                item = self._inbox.get_nowait()
        except queue.Empty:
            return handled

    def _link_event(self, kind, data):
        if kind == "state":
            state = self.link.state  # the current state (this event may be older)
            if state == link.DISCONNECTED:
                self.server = {}
            if data["state"] == link.DISCONNECTED:
                self._not_saved("the connection to the game was lost")
                self._forget_game()
            self._notify("state", {"state": state, "reason": data["reason"]})
        elif kind == "hello":
            self.server = data
            try:
                held = len(srts.parse_hash_list(data.get("textures", "")))
            except srts.SrtsError:
                held = 0
            self.log("ok", f"Connected to {data.get('server', 'the game')} ({_plural(held, 'texture')} already "
                           "in the game).")
            self._notify("server", data)
        elif kind == "status":
            if self._save_answer(data):
                return
            self.status = data
            self._log_status(data)
            self._follow_track(data)
            self._notify("status", data)
        elif kind == "log":
            self.log("game", data)
        elif kind == "sent":
            again = " again, with the textures the game asked for" if data["resend"] else ""
            self.log("info", f"Sent {_size(data['bytes'])}{again} ({_plural(data['textures'], 'new texture')}).")
            self._step = SENT
        elif kind == "error":
            self.log(validate.ERROR, data)
            self._not_saved("see the error above")

    def _log_status(self, props):
        state = props.get("state", "")
        rev = f" rev {props['rev']}" if props.get("rev") else ""
        message = props.get("message", "").strip()
        if state == "ready":
            timings = [f"{label} {props[key]} ms" for key, label in (("ms_compile", "compile"), ("ms_load", "load"))
                       if props.get(key)]
            track = f" {props['track']}" if props.get("track") else ""
            details = f" ({', '.join(timings)})" if timings else ""
            self.log("ok", f"Game ready{rev}:{track or ' racing'}{details}." + (f" {message}" if message else ""))
        elif state == "error":
            self.log(validate.ERROR, f"Game error{rev}: {message or 'no message'}")
        elif message:
            self.log("info", f"Game {state or 'status'}{rev}: {message}")
        for line in props.get("warnings", "").split("|"):
            if line.strip():
                self.log(validate.WARNING, "Game: " + line.strip())
        if props.get("missing", "").strip():
            self.log("info", "The game asks for textures again: resending them.")

    # ------------------------------------------------------------------ connection

    def connect(self, address=None):
        try:
            if address:
                self.set_address(address)
            host, port = parse_address(self.address)
        except ValueError as error:
            self.log(validate.ERROR, f"Address: {error}")
            return
        self.link.auto_reconnect = self.auto_reconnect
        self.link.connect(host, port)

    def disconnect(self):
        self.link.disconnect()

    def start_game(self):
        """Starts the game in editor mode (ScreamerRally.exe --track-editor) and connects to it,
        retrying while it starts. Does nothing but say so when the game is already there."""
        if self.connection_state == link.CONNECTED:
            self.log("info", "The game is already running and connected.")
            return False
        if self._game is not None and self._game.poll() is None:
            self.log("info", "The game is starting (connecting as soon as it listens).")
            self.connect()
            self.link.auto_reconnect = True
            return False
        exe = self.game_exe
        if not exe or not os.path.isfile(exe):
            self.log(validate.ERROR, f"The game was not found ({exe or 'no path set'}): set ScreamerRally.exe "
                                     "with the Game settings button (…).")
            return False
        try:
            host, port = parse_address(self.address)
        except ValueError as error:
            self.log(validate.ERROR, f"Address: {error}")
            return False
        args = [exe, "--track-editor"]
        data = self.game_data
        if data:
            args += ["--data", data]
        env = dict(os.environ)
        if port != cv.DEFAULT_PORT:
            env["SR_TRACK_PORT"] = str(port)
        flags = 0
        if os.name == "nt":
            flags = subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP
        try:
            self._game = subprocess.Popen(args, cwd=os.path.dirname(exe), env=env, creationflags=flags,
                                          stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                          stderr=subprocess.DEVNULL, close_fds=True)
        except OSError as error:
            self.log(validate.ERROR, f"The game could not be started: {error}")
            return False
        self.log("ok", f"Starting the game: {os.path.basename(exe)} --track-editor"
                       + (f" --data {data}" if data else "") + ". It goes straight into a race; connecting…")
        # the game listens a few seconds after it starts: keep trying until it does
        self.connect()
        self.link.auto_reconnect = True
        return True

    def toggle_connection(self):
        if self.link.running:
            self.disconnect()
        else:
            self.connect()

    # ------------------------------------------------------------------ track actions

    def _collect(self, thorough):
        try:
            result = collect.collect(self.textures)
        except collect.CollectError as error:
            self.log(validate.ERROR, str(error))
            return None
        result.issues += validate.validate(result.scene, thorough=thorough)
        return result

    def _report(self, issues, quiet_repeats):
        """Logs errors and warnings (warnings identical to the last send's in one line).
        Returns the number of errors."""
        errors = [i for i in issues if i.level == validate.ERROR]
        warnings = [i for i in issues if i.level == validate.WARNING]
        for issue in errors:
            self.log(issue.level, issue.message, issue.nodes)
        key = tuple(w.message for w in warnings)
        if quiet_repeats and key and key == self._last_warnings:
            self.log(validate.WARNING, f"{_plural(len(warnings), 'warning')}, the same as last time (Validate "
                                       "lists them).", tuple(n for w in warnings for n in w.nodes))
        else:
            for issue in warnings:
                self.log(issue.level, issue.message, issue.nodes)
        self._last_warnings = key
        return len(errors)

    @staticmethod
    def _summary(stats):
        return (f"{_plural(stats['nodes'], 'object')}, {_plural(stats['meshes'], 'mesh')}, "
                f"{stats['triangles']} triangles, {_plural(stats['textures'], 'texture')} "
                f"({stats['textures_read']} read from disk), collected in {stats['ms']:.0f} ms")

    def send(self):
        """Collects, checks and sends the track (connecting first when needed). False when
        nothing was sent because of errors."""
        result = self._collect_to_send("Not sent")
        if result is None:
            return False
        if not self.link.running:
            self.connect()
        self._send(result, _content(result.scene))
        return True

    def _collect_to_send(self, refusal):
        """The track, checked; None (and why in the log) when it has errors."""
        result = self._collect(thorough=False)
        if result is not None and self._report(result.issues, quiet_repeats=True):
            self.log(validate.ERROR, f"{refusal}: fix the errors above.")
            return None
        return result

    def _send(self, result, content):
        self.link.send_scene(result.scene)
        self._step, self._content = QUEUED, content
        self.log("info", f"Sending: {self._summary(result.stats)}.")

    # ------------------------------------------------------------------ save to the game

    def _forget_game(self):
        """Nothing is known of the track in the game (no connection, or a new one)."""
        self._step = None  # how far the last scene sent has come: QUEUED, SENT, READY, REFUSED
        self._content = None  # what that scene holds (_content)
        self._rev = None  # the game's number for it
        self._in_game = None  # the number of the track raced there
        self._saved = None  # the number of the track saved there
        self._save_next = False  # save the scene as soon as it is ready
        self._save_asked = False  # the game has been asked to save

    @property
    def can_save(self):
        """The connected game can save the track (it says so in its HELLO)."""
        return self.connection_state == link.CONNECTED and self.server.get("save", "").strip() == "1"

    @property
    def save_state(self):
        """Whether the track in the game is saved there: "saving", "saved", "unsaved", or "" when that is
        not known (nothing sent on this connection)."""
        if not self.can_save:
            return ""
        if self._save_next or self._save_asked:
            return "saving"
        if self._in_game is None:
            return ""
        return "saved" if self._saved == self._in_game else "unsaved"

    def save_to_game(self):
        """Keeps the track in the game: Rally Japan is this track from then on, also without the
        editor. Sends the scene first when it is not what the game has. False when nothing was
        asked of the game."""
        if self.connection_state != link.CONNECTED:
            self.log(validate.ERROR, "Not saved: not connected to the game. Start it or connect first.")
            return False
        if not self.can_save:
            self.log(validate.ERROR, "Not saved: this ScreamerRally.exe cannot save the track. Start a newer one.")
            return False
        result = self._collect_to_send("Not saved")
        if result is None:
            return False
        content = _content(result.scene)
        known = content is not None and content == self._content and self._step in (QUEUED, SENT, READY)
        if not known or self._save_next:  # (pressed again while waiting: a new start)
            self._send(result, content)
        if self._step == READY:
            self._ask_to_save()
        else:
            self._save_next = True
            self._notify("saved", self.save_state)
        return True

    def _ask_to_save(self):
        self._save_next, self._save_asked = False, True
        self.link.send_command({"cmd": "save"})
        self.log("info", "Asked the game to save the track.")
        self._notify("saved", self.save_state)

    def _follow_track(self, status):
        """What a STATUS says about the last scene sent."""
        state, rev = status.get("state"), status.get("rev")
        if state == "received":
            self._rev = rev
        elif state == "ready":
            self._in_game = rev
            if self._step == SENT and rev == self._rev:
                self._step = READY
                if self._save_next:
                    self._ask_to_save()
        elif state == "error" and not status.get("missing", "").strip() and self._step == SENT and rev in (None, self._rev):
            self._step = REFUSED
            self._not_saved("the game could not use the track")

    def _save_answer(self, status):
        """True when a STATUS is the game's answer to the save (the race goes on as it was)."""
        state, rev, message = status.get("state"), status.get("rev"), status.get("message", "").strip()
        if state == "saved":
            self._save_asked, self._saved = False, rev
            if self._in_game is None:
                self._in_game = rev
            self.log("ok", "Saved to the game" + (f" (rev {rev})" if rev else "") + (f": {message}" if message else "."))
        elif state == "error" and self._save_asked and self._step != SENT:
            self._not_saved(message or "the game gave no reason")
        else:
            return False
        self._notify("saved", self.save_state)
        return True

    def _not_saved(self, reason):
        """The save that was under way, if any, has failed."""
        if self._save_next or self._save_asked:
            self._save_next = self._save_asked = False
            self.log(validate.ERROR, f"Not saved to the game: {reason}.")
            self._notify("saved", self.save_state)

    def validate(self):
        """Runs every check and logs everything found. Returns the issues (None when the scene
        has no usable SR_TRACK)."""
        result = self._collect(thorough=True)
        if result is None:
            return None
        for issue in result.issues:
            self.log(issue.level, issue.message, issue.nodes)
        errors, warnings, notes = validate.counts(result.issues)
        self.log(validate.ERROR if errors else "ok",
                 f"Validation: {_plural(errors, 'error')}, {_plural(warnings, 'warning')}, {_plural(notes, 'note')}. "
                 f"{self._summary(result.stats)}.")
        self._last_warnings = None
        return result.issues

    def save_srts(self, path):
        """Writes the track as a complete .srts file (problems are logged, not blocking)."""
        result = self._collect(thorough=False)
        if result is None:
            return False
        self._report(result.issues, quiet_repeats=False)
        try:
            size = srts.save(path, result.scene)
        except (OSError, srts.SrtsError) as error:
            self.log(validate.ERROR, f"Cannot write {path}: {error}")
            return False
        self._set_option("srtsFolder", os.path.dirname(path))
        self.log("ok", f"Saved {path} ({_size(size)}): {self._summary(result.stats)}.")
        return True

    def _command(self, props, what):
        if not self.link.running:
            self.log(validate.ERROR, f"Not connected to the game: connect first ({what}).")
            return False
        self.link.send_command(props)
        return True

    def restart_race(self):
        if self._command({"cmd": "restart"}, "restart race"):
            self.log("info", "Asked the game to restart the race.")

    def export_game_files(self, folder):
        folder = os.path.normpath(folder)
        self._set_option("exportFolder", folder)
        if self._command({"cmd": "export", "path": folder}, "export"):
            self.log("info", f"Asked the game to write the track's game files to {folder}.")

    def _watch_saves(self, on):
        if on and self._save_callback is None:
            self._save_callback = om.MSceneMessage.addCallback(om.MSceneMessage.kAfterSave, self._after_save)
        elif not on and self._save_callback is not None:
            om.MMessage.removeCallback(self._save_callback)
            self._save_callback = None

    def _after_save(self, *_):
        if not self.link.running:
            return  # auto-send follows a connection; it does not start one
        if self._interactive:
            maya.utils.executeDeferred(self.send)
        else:
            self.send()

    def shutdown(self):
        """Stops watching saves and updates and closes the link (e.g. before reloading the
        package)."""
        if self._update_timer is not None:
            self._update_timer.stop()
            self._update_timer = None
        self._watch_saves(False)
        self.link.disconnect()
        self._listeners.clear()

    # ------------------------------------------------------------------ scene tools

    @contextlib.contextmanager
    def _tool(self, name):
        """One undo step per tool; tool errors are logged instead of raised."""
        cmds.undoInfo(openChunk=True, chunkName=f"Screamer Rally: {name}")
        try:
            yield
        except (tools.ToolError, collect.CollectError, RuntimeError, ValueError) as error:
            self.log(validate.ERROR, f"{name}: {error}")
        finally:
            cmds.undoInfo(closeChunk=True)

    def create_template(self):
        with self._tool("Create track template"):
            created = tools.create_template()
            self.log("ok", f"Created {', '.join(created)}." if created else "The track template is complete already.")

    def tag_selection(self, role, mode):
        """mode: 'group' (move under the role's group), 'attribute' (set srRole) or 'clear'
        (delete srRole)."""
        with self._tool("Tag selection"):
            nodes = tools.selected_transforms()
            if not nodes:
                raise tools.ToolError("select objects first")
            label = cv.ROLE_LABELS[role]
            if mode == "group":
                done = tools.move_to_role_group(nodes, role)
                self.log("ok", f"Moved {_plural(len(done), 'object')} into {cv.ROLE_GROUPS[role]}.", done)
            elif mode == "attribute":
                done = tools.set_role_attribute(nodes, role)
                self.log("ok", f"srRole = {cv.ROLE_NAMES[role]} ({label}) on {_plural(len(done), 'object')}.", done)
            else:
                done = tools.clear_role_attribute(nodes)
                self.log("ok", f"srRole removed from {_plural(len(done), 'object')}.", done)

    def set_material_attribute(self, attr, value):
        with self._tool(f"Set {attr}"):
            done = tools.set_material_attribute(tools.selected_materials(), attr, value)
            shown = "on" if value is True else "off" if value is False else value
            self.log("ok", f"{attr} = {shown} on {', '.join(done)}.")

    def select_nodes(self, nodes):
        existing = [n for n in nodes if cmds.objExists(n)]
        if existing:
            cmds.select(existing, replace=True)
        elif nodes:
            self.log(validate.WARNING, "Those objects are not in the scene any more.")


_session = None


def get_session():
    """The session of this Maya (created on first use)."""
    global _session
    if _session is None:
        _session = Session()
    return _session
