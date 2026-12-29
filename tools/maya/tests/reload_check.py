"""Live update of the package (reloader): on a temporary copy of srtrack, so the real files
are never touched. A changed file is picked up once stable; a reload keeps the log and the
game connection; an update with a syntax error, or one that fails while starting, is refused
and the running version keeps working. What the game has and whether it is saved there goes over
too; a version from before "Save to game" hands over nothing of it. Run by run_tests.py in its own mayapy process; prints
"RELOAD OK" on success."""

import os
import shutil
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(os.path.dirname(HERE), "srtrack")
TEMP = tempfile.mkdtemp(prefix="srtrack-reload-")
shutil.copytree(SOURCE, os.path.join(TEMP, "srtrack"), ignore=shutil.ignore_patterns("__pycache__"))
sys.path.insert(0, TEMP)
sys.path.insert(1, HERE)
sys.path.append(os.path.dirname(HERE))  # helpers would put it first, before the copy
COPY = os.path.join(TEMP, "srtrack")

import maya.standalone  # noqa: E402

maya.standalone.initialize(name="python")

from helpers import wait_until  # noqa: E402
from mock_server import MockGame  # noqa: E402


def check(condition, message):
    if not condition:
        raise SystemExit(f"RELOAD FAILED: {message}")


def package():
    return sys.modules["srtrack"]


def session():
    return package().get_session()


def log_text():
    return "\n".join(e.text for e in session().log_entries)


def write(name, change):
    """Rewrite a file of the copy with `change(text)` (a new modification time for sure)."""
    path = os.path.join(COPY, name)
    with open(path, encoding="utf-8") as stream:
        text = stream.read()
    time.sleep(0.02)
    with open(path, "w", encoding="utf-8", newline="\n") as stream:
        stream.write(change(text))


def connected(s):
    return wait_until(lambda: s.pump() >= 0 and s.connection_state == "connected", 10)


def main():
    import srtrack
    check(srtrack.__file__.startswith(TEMP), f"the copy is loaded: {srtrack.__file__}")
    game = MockGame()
    first = session()
    first.set_address(f"127.0.0.1:{game.port}")
    first.connect()
    check(connected(first), "connected before the update")
    first.log("info", "a message from before the update")

    # the watcher: a change is reported once the files are stable, and once only
    from srtrack import reloader
    watcher = reloader.Watcher()
    check(watcher.poll() is None, "nothing changed yet")
    write("validate.py", lambda t: t + "\n# changed\n")
    check(watcher.poll() is None, "a change still in progress is not reported")
    check(watcher.poll() == ["validate.py"], "the changed file, once stable")
    check(watcher.poll() is None, "reported once")

    # an update: new code, same log and connection
    write("__init__.py", lambda t: t.replace('__version__ = "', '__version__ = "9.9.9-'))
    check(srtrack.reload() is True, "reload succeeds")
    second = session()
    check(second is not first, "a new session")
    check(package().__version__.startswith("9.9.9-"), "the new code runs")
    check("a message from before the update" in log_text() and "Tool updated" in log_text(), log_text())
    check(connected(second), "connected again after the update")
    check(game.connections >= 2, f"the game saw the reconnection ({game.connections})")
    check(first.connection_state == "disconnected", "the old session let go of the link")

    # a syntax error: refused, the running version stays
    write("tools.py", lambda t: t + "\ndef broken(:\n")
    check(package().reload() is False, "a broken update is refused")
    check(session() is second and package().__version__.startswith("9.9.9-"), "the running version stays")
    check("not loaded" in log_text() and "tools.py" in log_text(), log_text())
    check(second.connection_state == "connected", "still connected")

    # an error while starting (valid syntax): refused, the running version restored
    write("tools.py", lambda t: t.replace("\ndef broken(:\n", "\nraise RuntimeError('boom')\n"))
    check(package().reload() is False, "an update that fails to start is refused")
    check(session() is second, "the running session stays")
    check("fails to start" in log_text() and "boom" in log_text(), log_text())
    from srtrack import collect  # the package still imports and works
    check(hasattr(collect, "collect"), "modules restored")

    # fixed: loads
    write("tools.py", lambda t: t.replace("\nraise RuntimeError('boom')\n", "\n"))
    check(package().reload() is True, "the fixed update loads")
    check(connected(session()), "connected after the fix")

    # what is in the game and whether it is saved there: known to the next version too
    import maya.cmds as cmds
    from helpers import sample_scene
    cmds.file(str(sample_scene()[0]), open=True, force=True)

    def saved():
        return wait_until(lambda: session().pump() >= 0 and session().save_state == "saved", 10)

    check(session().save_to_game() and saved(), f"saved to the game: {log_text()}")
    check(package().reload() is True and connected(session()), "updated after the save")
    check(wait_until(lambda: session().pump() >= 0 and session().can_save, 10), "the game's HELLO")
    check(session().save_state == "saved", session().save_state)
    check(session().save_to_game() and saved() and len(game.scenes) == 1, "the scene is not sent again")
    # a version that knows nothing of it
    before = session()
    known = before.export_state()
    before.export_state = lambda: {k: v for k, v in known.items() if k != "track"}
    check(package().reload() is True and connected(session()), "updated from a version without Save to game")
    check(wait_until(lambda: session().pump() >= 0 and session().can_save, 10), "the game's HELLO")
    check(session().save_state == "", session().save_state)
    check(session().save_to_game() and saved() and len(game.scenes) == 2, f"saved: {log_text()}")
    session().shutdown()
    game.stop()
    print("RELOAD OK")


try:
    main()
finally:
    shutil.rmtree(TEMP, ignore_errors=True)
