"""Live update of the package: when its files change on disk (a git pull, a fix), the tool
reloads itself in the running Maya. No restart.

* The session watches the package's files (``Watcher``, interactive Maya only) and asks for a
  reload once they have changed and then stayed unchanged for a moment (an update writes
  several files: half of one is never loaded).
* ``reload_package()`` first compiles every file and imports the new version beside the
  running one's state: a file with an error is refused with the reason in the log, and the
  running version keeps working. Only then is the old version shut down: the new session
  takes over the log, the game connection (it reconnects at once: the game keeps its
  textures), the game process it started and the race status; settings live in optionVars
  anyway. The panel is rebuilt in its own place (docked or floating), the runtime commands
  are registered again and the shelf gets any new button.

This module uses nothing else of the package, so it works whatever version is loaded.
"""

import importlib
import os
import sys
import time
import traceback

PACKAGE = __name__.rpartition(".")[0] or "srtrack"
HERE = os.path.dirname(os.path.abspath(__file__))
#: The package modules imported again after a reload (the rest load when first used).
CORE = ("conventions", "srts", "link", "textures", "collect", "validate", "tools", "session", "commands", "ui")


def snapshot():
    """{file name: (modification time, size)} of the package's Python files."""
    files = {}
    for name in sorted(os.listdir(HERE)):
        if name.endswith(".py"):
            stat = os.stat(os.path.join(HERE, name))
            files[name] = (stat.st_mtime_ns, stat.st_size)
    return files


#: The files as this version was loaded.
LOADED = snapshot()


class Watcher:
    """Decides when to reload: the files differ from the loaded ones and did not change
    since the last look. ``poll()`` returns the changed files once they are stable."""

    def __init__(self, loaded=None):
        self.loaded = dict(LOADED if loaded is None else loaded)
        self.last = self.loaded

    def poll(self, now=None):
        now = snapshot() if now is None else now
        stable = now == self.last
        self.last = now
        if now == self.loaded or not stable:
            return None
        changed = sorted(n for n in set(now) | set(self.loaded) if now.get(n) != self.loaded.get(n))
        # a failed reload is not retried until the files change again
        self.loaded = now
        return changed


def check_sources():
    """Compile errors of the package's files on disk: [(file, message)]."""
    errors = []
    for name in sorted(os.listdir(HERE)):
        if not name.endswith(".py"):
            continue
        path = os.path.join(HERE, name)
        try:
            with open(path, encoding="utf-8") as stream:
                compile(stream.read(), path, "exec")
        except SyntaxError as error:
            errors.append((name, f"line {error.lineno}: {error.msg}"))
        except (OSError, UnicodeDecodeError) as error:
            errors.append((name, str(error)))
    return errors


def _modules():
    return {k: v for k, v in sys.modules.items() if k == PACKAGE or k.startswith(PACKAGE + ".")}


def _log(session, level, text):
    if session is not None and hasattr(session, "log"):
        try:
            session.log(level, text)
            return
        except Exception:  # an old session in a bad state: the Script Editor still shows it
            pass
    print(f"Screamer Rally: {text}")


def _export_state(session):
    """What the new session takes over (any version of the session)."""
    if session is None:
        return {}
    if hasattr(session, "export_state"):
        return session.export_state()
    link = getattr(session, "link", None)
    return {
        "log": [tuple(e) for e in getattr(session, "log_entries", ())],
        "connected": bool(link is not None and getattr(link, "state", "disconnected") != "disconnected"),
        "server": dict(getattr(session, "server", {}) or {}),
        "status": dict(getattr(session, "status", {}) or {}),
        "game": getattr(session, "_game", None),
    }


def _panel_widget():
    """The panel widget in its workspace control, or None (batch mode, panel never opened)."""
    try:
        from maya import OpenMayaUI as omui
        from maya import cmds
        from PySide6 import QtWidgets
        from shiboken6 import wrapInstance
    except ImportError:
        return None
    control = "SRTrackPanelWorkspaceControl"
    if cmds.about(batch=True) or not cmds.workspaceControl(control, exists=True):
        return None
    pointer = omui.MQtUtil.findControl(control)
    if not pointer:
        return None
    parent = wrapInstance(int(pointer), QtWidgets.QWidget)
    return parent.findChild(QtWidgets.QWidget, "SRTrackPanel")


def reload_package(changed=None):
    """Loads the package's files again in this Maya, keeping the session's state. Returns
    True when the new version runs; False (the old one still running) when it has an error."""
    started = time.perf_counter()
    old_modules = _modules()
    old_session_module = old_modules.get(PACKAGE + ".session")
    old_session = getattr(old_session_module, "_session", None)
    errors = check_sources()
    if errors:
        detail = "; ".join(f"{name} {message}" for name, message in errors)
        _log(old_session, "error", f"Tool update not loaded (the files have errors: {detail}). The current version "
                                   "keeps running; it loads as soon as the files are fixed.")
        return False
    # import the new version (its modules alone: no session, no UI yet)
    for name in old_modules:
        del sys.modules[name]
    try:
        package = importlib.import_module(PACKAGE)
        for name in CORE:
            importlib.import_module(f"{PACKAGE}.{name}")
    except Exception:
        for name in list(_modules()):
            del sys.modules[name]
        sys.modules.update(old_modules)
        _log(old_session, "error", "Tool update not loaded (it fails to start): "
                                   + traceback.format_exc(limit=3).strip().splitlines()[-1]
                                   + ". The current version keeps running.")
        return False
    # hand over: the old panel and session go, the new ones take their place
    state = _export_state(old_session)
    panel = _panel_widget()
    panel_open = panel is not None and panel.isVisible()
    if panel is not None:
        from shiboken6 import delete
        delete(panel)
    if old_session is not None and hasattr(old_session, "shutdown"):
        try:
            old_session.shutdown()
        except Exception:
            traceback.print_exc()
    session = sys.modules[PACKAGE + ".session"].get_session()
    session.import_state(state)
    commands = sys.modules[PACKAGE + ".commands"]
    try:
        commands.register_runtime_commands()
        commands.update_shelf()
    except Exception:
        traceback.print_exc()
    if panel_open:
        package.show()
    what = ", ".join(changed) if changed else "the package"
    session.log("ok", f"Tool updated to the files on disk ({what}) in {time.perf_counter() - started:.1f} s"
                      + (": reconnecting to the game." if state.get("connected") else "."))
    return True
