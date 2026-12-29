"""Builds the panel outside Maya (offscreen Qt, a stand-in session), feeds it session events
and clicks every button. Run by run_tests.py in its own mayapy process (maya.standalone
provides no QApplication for widgets); prints "UI OK" on success."""

import collections
import os
import sys

os.environ["QT_QPA_PLATFORM"] = "offscreen"
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from PySide6 import QtCore, QtWidgets  # noqa: E402

from srtrack import conventions as cv  # noqa: E402
from srtrack import ui  # noqa: E402

LogEntry = collections.namedtuple("LogEntry", "time level text nodes")


class StandInSession:
    """Records every call the panel makes; emits events like the real session."""

    def __init__(self):
        self.calls = []
        self.listeners = []
        self.connection_state = "disconnected"
        self.server, self.status = {}, {}
        self.can_save, self.save_state = False, ""
        self.address = "127.0.0.1:47820"
        self.auto_send, self.auto_reconnect = False, True
        self.log_entries = [LogEntry("10:00:00", "ok", "earlier message", ())]

    def __getattr__(self, name):
        def record(*args):
            self.calls.append((name, args))
        return record

    def add_listener(self, listener):
        self.listeners.append(listener)

    def remove_listener(self, listener):
        self.listeners.remove(listener)

    def emit(self, kind, data):
        for listener in list(self.listeners):
            listener(kind, data)


def check(condition, message):
    if not condition:
        raise SystemExit(f"UI FAILED: {message}")


def main():
    app = QtWidgets.QApplication([])
    session = StandInSession()
    panel = ui.TrackPanel(session)
    panel.resize(420, 900)
    panel.show()
    app.processEvents()
    check(panel.log_list.count() == 1, "earlier log entries shown")
    check(panel.state_label.text() == "Not connected", panel.state_label.text())

    session.emit("state", {"state": "connected", "reason": "connected to 127.0.0.1:47820"})
    session.emit("server", {"server": "ScreamerRally 0.1.1", "protocol": "1"})
    session.emit("status", {"state": "ready", "rev": "7", "ms_compile": "85", "ms_load": "140", "track": "MAP8",
                            "warnings": "a|b", "message": "<ok>"})
    session.emit("log", LogEntry("10:00:01", "warning", "2 faces have no UVs", ("|SR_TRACK|ROAD|road",)))
    check(panel.state_label.text() == "Connected" and panel.connect_button.text() == "Disconnect", "state shown")
    check(panel.server_label.text() == "ScreamerRally 0.1.1", panel.server_label.text())
    text = panel.status_label.text()
    for fragment in ("<b>ready</b>", "rev 7", "MAP8", "compile 85 ms", "load 140 ms", "2 warnings", "&lt;ok&gt;"):
        check(fragment in text, f"status shows {fragment}: {text}")
    check(panel.log_list.count() == 2, "log entry added")

    # Save to game: grey without a game, and with one that cannot do it (which is said)
    check(not panel.save_game_button.isEnabled() and not panel.save_label.isVisible(), "no game: Save is grey")
    session.connection_state, session.server = "connected", {"server": "ScreamerRally 0.1.1"}
    session.emit("server", session.server)
    check(not panel.save_game_button.isEnabled() and "cannot save" in panel.save_label.text()
          and "cannot save" in panel.save_game_button.toolTip(), "an older game: Save is grey, and why")
    session.can_save = True
    session.emit("server", session.server)
    check(panel.save_game_button.isEnabled() and not panel.save_label.isVisible(), "a game that saves")
    for state, words in (("unsaved", "not saved yet"), ("saving", "Saving"), ("saved", "Rally Japan is this track")):
        session.save_state = state
        session.emit("saved", state)
        check(words in panel.save_label.text() and panel.save_label.isVisible(), f"{state}: {panel.save_label.text()}")
    check("rev 7" in panel.status_label.text(), "the race's line stays")

    buttons = [(panel.start_button, "start_game"), (panel.send_button, "send"),
               (panel.save_game_button, "save_to_game"), (panel.restart_button, "restart_race"),
               (panel.validate_button, "validate"),
               (panel.template_button, "create_template"), (panel.connect_button, "disconnect"),
               (panel.group_button, "tag_selection"), (panel.role_attr_button, "tag_selection"),
               (panel.clear_role_button, "tag_selection"), (panel.kind_button, "set_material_attribute"),
               (panel.road_kind_button, "set_material_attribute"), (panel.double_button, "set_material_attribute")]
    for button, name in buttons:
        before = len(session.calls)
        button.click()
        check(len(session.calls) == before + 1 and session.calls[-1][0] == name, f"{button.text()} -> {name}")
    check(session.calls[7][1] == (cv.ROLE_ROAD, "group"), session.calls[7])
    check(session.calls[-3][1] == (cv.KIND_ATTR, "auto"), session.calls[-3])
    check(session.calls[-1][1] == (cv.DOUBLE_ATTR, False), session.calls[-1])

    panel.role_combo.setCurrentIndex(panel.role_combo.findData(cv.ROLE_NONE))
    check(not panel.group_button.isEnabled(), "no group for 'None'")
    panel.auto_send_check.setChecked(True)
    panel.reconnect_check.setChecked(False)
    check(("set_auto_send", (True,)) in session.calls and ("set_auto_reconnect", (False,)) in session.calls, "checks")

    panel.log_list.itemDoubleClicked.emit(panel.log_list.item(1))
    check(session.calls[-1] == ("select_nodes", (["|SR_TRACK|ROAD|road"],)), session.calls[-1])

    session.emit("state", {"state": "disconnected", "reason": "lost"})
    session.connection_state = "disconnected"
    check(panel.connect_button.text() == "Connect" and panel.server_label.text() == "Game: -", "disconnected shown")
    panel.address_edit.setText("localhost:5000")
    panel.connect_button.click()
    check(session.calls[-1] == ("connect", ("localhost:5000",)), session.calls[-1])

    panel.clear_button.click()
    check(panel.log_list.count() == 0 and session.calls[-1][0] == "clear_log", "log cleared")

    dialog = ui.GameSettingsDialog(r"C:\game\ScreamerRally.exe", "", panel)
    check(dialog.paths() == (r"C:\game\ScreamerRally.exe", ""), dialog.paths())
    dialog.data_edit.setText(r"D:\data")
    check(dialog.paths()[1] == r"D:\data", "data folder edited")
    dialog.deleteLater()

    panel.deleteLater()
    app.sendPostedEvents(None, QtCore.QEvent.Type.DeferredDelete)
    app.processEvents()
    check(session.listeners == [], "listener removed when the panel is deleted")
    print("UI OK")


if __name__ == "__main__":
    main()
