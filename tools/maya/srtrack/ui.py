"""The "Screamer Rally Track" panel: a dockable Maya workspace control (PySide6).

Presentation only: every button calls the session (srtrack.session.Session) and the
session's events (state, server, status, log) update the widgets. TrackPanel receives the
session as a parameter and imports nothing from Maya, so it can be built and exercised
outside Maya; show() is the Maya part (workspace control, docking, restore at start-up).
"""

from PySide6 import QtCore, QtGui, QtWidgets

from . import conventions as cv

WORKSPACE_CONTROL = "SRTrackPanelWorkspaceControl"
PANEL_NAME = "SRTrackPanel"
TITLE = "Screamer Rally Track"

STATE_TEXT = {"disconnected": "Not connected", "connecting": "Connecting...", "connected": "Connected"}
LIGHT_COLOURS = {"disconnected": "#6e6e6e", "connecting": "#e0b030", "connected": "#3cc83c"}
LOG_COLOURS = {"error": "#ff7070", "warning": "#f0c850", "ok": "#78d878", "game": "#8cb8f8"}
GAME_STATE_COLOURS = {"ready": "#78d878", "error": "#ff7070"}
# session.save_state -> what the panel says of the track in the game
SAVE_TEXT = {"saving": "Saving to the game…", "saved": "Saved: the game's Rally Japan is this track.",
             "unsaved": "Sent, not saved yet: without the editor the game still has the Rally Japan saved before."}
SAVE_COLOURS = {"saving": "#e0b030", "saved": "#78d878", "unsaved": "#f0c850"}
SAVE_TIP = ("Keep the track in the game: Rally Japan is this track from then on, also without the editor. Sends it "
            "first when it has changed (runtime command SRTrackSave).")
OLD_GAME_TIP = "This ScreamerRally.exe cannot save the track: start a newer one."
ROLE_ORDER = (cv.ROLE_ROAD, cv.ROLE_SCENERY, cv.ROLE_SKY, cv.ROLE_AILINE, cv.ROLE_START, cv.ROLE_CAMERA,
              cv.ROLE_PACENOTE, cv.ROLE_NONE)
NODES_ROLE = QtCore.Qt.ItemDataRole.UserRole


class TrackPanel(QtWidgets.QWidget):
    """The panel's widgets, bound to a session."""

    def __init__(self, session, parent=None):
        super().__init__(parent)
        self.session = session
        self.setObjectName(PANEL_NAME)
        self.setMinimumWidth(330)
        self._build()
        self._wire()
        self._show_state({"state": session.connection_state, "reason": ""})
        self._show_server(session.server)
        self._show_status(session.status)
        self._show_saved()
        for entry in session.log_entries:
            self._add_log(entry)
        listener = self._on_event
        session.add_listener(listener)
        self.destroyed.connect(lambda *_: session.remove_listener(listener))

    # ------------------------------------------------------------------ layout

    def _build(self):
        outer = QtWidgets.QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        scroll = QtWidgets.QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QtWidgets.QFrame.Shape.NoFrame)
        outer.addWidget(scroll)
        body = QtWidgets.QWidget()
        scroll.setWidget(body)
        layout = QtWidgets.QVBoxLayout(body)
        layout.setContentsMargins(6, 6, 6, 6)
        layout.setSpacing(8)
        layout.addWidget(self._build_game())
        layout.addLayout(self._build_send())
        layout.addWidget(self._build_scene())
        layout.addWidget(self._build_log(), 1)

    def _build_game(self):
        box = QtWidgets.QGroupBox("Game")
        grid = QtWidgets.QGridLayout(box)
        self.light = QtWidgets.QLabel()
        self.light.setFixedSize(14, 14)
        self.state_label = QtWidgets.QLabel()
        bold = self.state_label.font()
        bold.setBold(True)
        self.state_label.setFont(bold)
        self.address_edit = QtWidgets.QLineEdit(self.session.address)
        self.address_edit.setToolTip("host:port of the game's track editor link "
                                     f"(default {cv.DEFAULT_HOST}:{cv.DEFAULT_PORT})")
        self.address_edit.setMaximumWidth(150)
        self.connect_button = QtWidgets.QPushButton("Connect")
        self.connect_button.setMinimumWidth(90)
        self.reconnect_check = QtWidgets.QCheckBox("Reconnect automatically")
        self.reconnect_check.setChecked(self.session.auto_reconnect)
        self.reconnect_check.setToolTip("Keep trying while the game is closed or restarting.")
        self.server_label = QtWidgets.QLabel()
        self.status_label = QtWidgets.QLabel()
        self.status_label.setWordWrap(True)
        self.status_label.setTextInteractionFlags(QtCore.Qt.TextInteractionFlag.TextSelectableByMouse)
        row = QtWidgets.QHBoxLayout()
        row.addWidget(self.light)
        row.addWidget(self.state_label, 1)
        row.addWidget(self.address_edit)
        row.addWidget(self.connect_button)
        self.start_button = QtWidgets.QPushButton("Start game")
        self.start_button.setToolTip("Start ScreamerRally.exe --track-editor and connect to it (runtime command "
                                     "SRTrackStartGame). The game goes straight into a race you drive.")
        self.game_settings_button = QtWidgets.QPushButton("…")
        self.game_settings_button.setMaximumWidth(32)
        self.game_settings_button.setToolTip("Game settings: which ScreamerRally.exe to start and its data folder.")
        grid.addLayout(row, 0, 0)
        start_row = QtWidgets.QHBoxLayout()
        start_row.addWidget(self.start_button, 1)
        start_row.addWidget(self.game_settings_button)
        grid.addLayout(start_row, 1, 0)
        grid.addWidget(self.reconnect_check, 2, 0)
        grid.addWidget(self.server_label, 3, 0)
        grid.addWidget(self.status_label, 4, 0)
        return box

    def _build_send(self):
        layout = QtWidgets.QVBoxLayout()
        self.send_button = QtWidgets.QPushButton("Send to game")
        self.send_button.setMinimumHeight(52)
        font = self.send_button.font()
        font.setBold(True)
        font.setPointSizeF(font.pointSizeF() * 1.4)
        self.send_button.setFont(font)
        self.send_button.setStyleSheet("QPushButton { background-color: #3d6f99; color: white; border-radius: 4px; }"
                                       "QPushButton:hover { background-color: #4a83b3; }"
                                       "QPushButton:pressed { background-color: #2f5878; }")
        self.send_button.setToolTip("Collect SR_TRACK, check it and send it to the game (runtime command "
                                    "SRTrackSend).")
        self.save_game_button = QtWidgets.QPushButton("Save to game")
        self.save_game_button.setMinimumHeight(52)
        row = QtWidgets.QHBoxLayout()
        row.addWidget(self.send_button, 2)
        row.addWidget(self.save_game_button, 1)
        layout.addLayout(row)
        self.save_label = QtWidgets.QLabel()
        self.save_label.setWordWrap(True)
        layout.addWidget(self.save_label)
        row = QtWidgets.QHBoxLayout()
        self.auto_send_check = QtWidgets.QCheckBox("Auto-send on save")
        self.auto_send_check.setChecked(self.session.auto_send)
        self.auto_send_check.setToolTip("Send the track every time the scene is saved (while connected).")
        self.restart_button = QtWidgets.QPushButton("Restart race")
        self.restart_button.setToolTip("Put the car back on the start line.")
        row.addWidget(self.auto_send_check, 1)
        row.addWidget(self.restart_button)
        layout.addLayout(row)
        row = QtWidgets.QHBoxLayout()
        self.validate_button = QtWidgets.QPushButton("Validate")
        self.validate_button.setToolTip("Check the track and list every problem in the log.")
        self.save_button = QtWidgets.QPushButton("Save .srts...")
        self.save_button.setToolTip("Write the scene file (what Send transmits) to disk, e.g. for srtool.")
        self.export_button = QtWidgets.QPushButton("Export game files...")
        self.export_button.setToolTip("Ask the game to write the track's game files (MAPn.DAT, ...) to a folder.")
        for button in (self.validate_button, self.save_button, self.export_button):
            row.addWidget(button)
        layout.addLayout(row)
        return layout

    def _build_scene(self):
        box = QtWidgets.QGroupBox("Scene")
        layout = QtWidgets.QVBoxLayout(box)
        self.template_button = QtWidgets.QPushButton("Create track template")
        self.template_button.setToolTip("SR_TRACK with every role group and example materials (existing parts "
                                        "are kept).")
        layout.addWidget(self.template_button)

        layout.addWidget(QtWidgets.QLabel("Tag selection as"))
        row = QtWidgets.QHBoxLayout()
        self.role_combo = QtWidgets.QComboBox()
        for role in ROLE_ORDER:
            self.role_combo.addItem(cv.ROLE_LABELS[role], role)
        self.group_button = QtWidgets.QPushButton("Move into group")
        self.group_button.setToolTip("Parent the selected objects under the role's group in SR_TRACK.")
        self.role_attr_button = QtWidgets.QPushButton("Set srRole")
        self.role_attr_button.setToolTip("Keep the objects where they are; the srRole attribute gives the role.")
        self.clear_role_button = QtWidgets.QPushButton("Clear srRole")
        self.clear_role_button.setToolTip("Remove srRole: the objects take the role of their group again.")
        row.addWidget(self.role_combo, 1)
        row.addWidget(self.group_button)
        row.addWidget(self.role_attr_button)
        row.addWidget(self.clear_role_button)
        layout.addLayout(row)

        materials = QtWidgets.QGroupBox("Materials of the selected objects")
        grid = QtWidgets.QGridLayout(materials)
        self.kind_combo = QtWidgets.QComboBox()
        self.kind_combo.addItems((cv.KIND_AUTO,) + cv.KIND_VALUES)
        self.kind_combo.setToolTip("auto: cut-out when the texture has alpha below 0.5, else opaque.")
        self.road_kind_combo = QtWidgets.QComboBox()
        self.road_kind_combo.addItems(cv.ROAD_KIND_VALUES)
        self.road_kind_combo.setToolTip("The surface of road faces (grip, sound, dust).")
        self.double_combo = QtWidgets.QComboBox()
        self.double_combo.addItems(("off", "on"))
        self.kind_button = QtWidgets.QPushButton("Apply")
        self.road_kind_button = QtWidgets.QPushButton("Apply")
        self.double_button = QtWidgets.QPushButton("Apply")
        rows = (("Kind (srKind)", self.kind_combo, self.kind_button),
                ("Road kind (srRoadKind)", self.road_kind_combo, self.road_kind_button),
                ("Double-sided (srDoubleSided)", self.double_combo, self.double_button))
        for index, (label, combo, button) in enumerate(rows):
            grid.addWidget(QtWidgets.QLabel(label), index, 0)
            grid.addWidget(combo, index, 1)
            grid.addWidget(button, index, 2)
        grid.setColumnStretch(1, 1)
        layout.addWidget(materials)
        return box

    def _build_log(self):
        box = QtWidgets.QGroupBox("Log")
        layout = QtWidgets.QVBoxLayout(box)
        self.log_list = QtWidgets.QListWidget()
        self.log_list.setWordWrap(True)
        self.log_list.setMinimumHeight(140)
        self.log_list.setSelectionMode(QtWidgets.QAbstractItemView.SelectionMode.SingleSelection)
        self.log_list.setToolTip("Double-click a message to select the objects it is about.")
        self.clear_button = QtWidgets.QPushButton("Clear")
        row = QtWidgets.QHBoxLayout()
        row.addStretch(1)
        row.addWidget(self.clear_button)
        layout.addWidget(self.log_list, 1)
        layout.addLayout(row)
        return box

    # ------------------------------------------------------------------ actions

    def _wire(self):
        s = self.session
        self.connect_button.clicked.connect(self._toggle_connection)
        self.start_button.clicked.connect(s.start_game)
        self.game_settings_button.clicked.connect(self._game_settings)
        self.address_edit.returnPressed.connect(self._toggle_connection)
        self.reconnect_check.toggled.connect(s.set_auto_reconnect)
        self.send_button.clicked.connect(s.send)
        self.save_game_button.clicked.connect(s.save_to_game)
        self.auto_send_check.toggled.connect(s.set_auto_send)
        self.restart_button.clicked.connect(s.restart_race)
        self.validate_button.clicked.connect(s.validate)
        self.save_button.clicked.connect(self._save_srts)
        self.export_button.clicked.connect(self._export)
        self.template_button.clicked.connect(s.create_template)
        self.group_button.clicked.connect(lambda: s.tag_selection(self._role(), "group"))
        self.role_attr_button.clicked.connect(lambda: s.tag_selection(self._role(), "attribute"))
        self.clear_role_button.clicked.connect(lambda: s.tag_selection(self._role(), "clear"))
        self.role_combo.currentIndexChanged.connect(self._role_changed)
        self.kind_button.clicked.connect(lambda: s.set_material_attribute(cv.KIND_ATTR, self.kind_combo.currentText()))
        self.road_kind_button.clicked.connect(
            lambda: s.set_material_attribute(cv.ROAD_KIND_ATTR, self.road_kind_combo.currentText()))
        self.double_button.clicked.connect(
            lambda: s.set_material_attribute(cv.DOUBLE_ATTR, self.double_combo.currentText() == "on"))
        self.log_list.itemDoubleClicked.connect(self._select_log_nodes)
        self.clear_button.clicked.connect(self._clear_log)

    def _role(self):
        return self.role_combo.currentData()

    def _role_changed(self):
        self.group_button.setEnabled(self._role() in cv.ROLE_GROUPS)

    def _toggle_connection(self):
        if self.session.connection_state == "disconnected":
            self.session.connect(self.address_edit.text())
            self.address_edit.setText(self.session.address)
        else:
            self.session.disconnect()

    def _game_settings(self):
        dialog = GameSettingsDialog(self.session.game_exe, self.session.game_data, self)
        if dialog.exec():
            self.session.set_game_paths(*dialog.paths())
            exe = self.session.game_exe or "(not set)"
            data = self.session.game_data or "(the game's own)"
            self.session.log("info", f"Game: {exe}, data folder: {data}.")

    def _save_srts(self):
        path, _ = QtWidgets.QFileDialog.getSaveFileName(self, "Save the track scene", self.session.default_srts_path(),
                                                        "Screamer Rally track scene (*.srts)")
        if path:
            self.session.save_srts(path)

    def _export(self):
        folder = QtWidgets.QFileDialog.getExistingDirectory(self, "Folder for the game files",
                                                            self.session.folder("export"))
        if folder:
            self.session.export_game_files(folder)

    def _select_log_nodes(self, item):
        nodes = item.data(NODES_ROLE)
        if nodes:
            self.session.select_nodes(list(nodes))

    def _clear_log(self):
        self.log_list.clear()
        self.session.clear_log()

    # ------------------------------------------------------------------ session events

    def _on_event(self, kind, data):
        if kind == "state":
            self._show_state(data)
        elif kind == "server":
            self._show_server(data)
        elif kind == "status":
            self._show_status(data)
        elif kind == "log":
            self._add_log(data)
        if kind != "log":
            self._show_saved()

    def _show_state(self, data):
        state = data.get("state", "disconnected")
        self.light.setStyleSheet(f"background-color: {LIGHT_COLOURS.get(state, '#6e6e6e')}; border-radius: 7px;")
        self.state_label.setText(STATE_TEXT.get(state, state))
        self.state_label.setToolTip(data.get("reason", ""))
        self.connect_button.setText("Connect" if state == "disconnected" else "Disconnect")
        self.address_edit.setEnabled(state == "disconnected")
        if state == "disconnected":
            self._show_server({})

    def _show_server(self, props):
        self.server_label.setText(props.get("server", "Game: -") if props else "Game: -")

    def _show_status(self, props):
        if not props:
            self.status_label.setText("Race: no track sent yet")
            self.status_label.setStyleSheet("")
            return
        state = props.get("state", "?")
        parts = [f"Race: <b>{_escape(state)}</b>"]
        if props.get("rev"):
            parts.append(f"rev {_escape(props['rev'])}")
        if props.get("track"):
            parts.append(_escape(props["track"]))
        for key, label in (("ms_compile", "compile"), ("ms_load", "load")):
            if props.get(key):
                parts.append(f"{label} {_escape(props[key])} ms")
        warnings = [w for w in props.get("warnings", "").split("|") if w.strip()]
        if warnings:
            parts.append(f"{len(warnings)} warning{'s' if len(warnings) > 1 else ''} (see the log)")
        text = " · ".join(parts)
        if props.get("message"):
            text += "<br>" + _escape(props["message"])
        self.status_label.setText(text)
        colour = GAME_STATE_COLOURS.get(state)
        self.status_label.setStyleSheet(f"color: {colour};" if colour else "")

    def _show_saved(self):
        """The Save button and the line below it. A game that cannot save, or none: the button is
        grey and says why."""
        connected, can_save = self.session.connection_state == "connected", self.session.can_save
        # (between the connection and the game's HELLO nothing is known of it yet)
        old = connected and bool(self.session.server) and not can_save
        self.save_game_button.setEnabled(can_save)
        self.save_game_button.setToolTip(OLD_GAME_TIP if old else SAVE_TIP if can_save
                                         else SAVE_TIP + " Connect to the game first.")
        state = self.session.save_state
        self.save_label.setText(OLD_GAME_TIP if old else SAVE_TEXT.get(state, ""))
        colour = SAVE_COLOURS.get(state)
        self.save_label.setStyleSheet(f"color: {colour};" if colour else "")
        self.save_label.setVisible(bool(self.save_label.text()))

    def _add_log(self, entry):
        item = QtWidgets.QListWidgetItem(f"{entry.time}  {entry.text}")
        colour = LOG_COLOURS.get(entry.level)
        if colour:
            item.setForeground(QtGui.QColor(colour))
        if entry.nodes:
            item.setData(NODES_ROLE, list(entry.nodes))
            item.setToolTip("Double-click to select:\n" + "\n".join(entry.nodes[:20]))
        self.log_list.addItem(item)
        while self.log_list.count() > 1000:
            self.log_list.takeItem(0)
        self.log_list.scrollToBottom()


def _escape(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


# --------------------------------------------------------------------------------------
# Maya


def _add_panel(parent_pointer):
    """Puts a TrackPanel into the Maya layout at parent_pointer (once)."""
    from maya import OpenMayaUI as omui
    from shiboken6 import getCppPointer, wrapInstance
    from . import session

    parent = wrapInstance(int(parent_pointer), QtWidgets.QWidget)
    if parent.findChild(QtWidgets.QWidget, PANEL_NAME) is not None:
        return
    # Parented through Qt, so the C++ side owns the panel (Python must not delete it).
    panel = TrackPanel(session.get_session(), parent)
    omui.MQtUtil.addWidgetToMayaLayout(int(getCppPointer(panel)[0]), int(parent_pointer))


def restore():
    """The workspace control's uiScript: builds the panel inside it (also when Maya restores
    the docked panel at start-up)."""
    from maya import OpenMayaUI as omui
    _add_panel(omui.MQtUtil.getCurrentParent())


def show():
    """Opens the panel (a floating workspace control the first time; dock it anywhere)."""
    from maya import OpenMayaUI as omui
    from maya import cmds

    if cmds.workspaceControl(WORKSPACE_CONTROL, exists=True):
        cmds.workspaceControl(WORKSPACE_CONTROL, edit=True, restore=True)
        cmds.workspaceControl(WORKSPACE_CONTROL, edit=True, visible=True)
    else:
        cmds.workspaceControl(WORKSPACE_CONTROL, label=TITLE, retain=False, floating=True, initialWidth=420,
                              initialHeight=760, uiScript="import srtrack.ui; srtrack.ui.restore()")
    _add_panel(omui.MQtUtil.findControl(WORKSPACE_CONTROL))


class GameSettingsDialog(QtWidgets.QDialog):
    """Which ScreamerRally.exe 'Start game' runs, and its data folder (settings, controls,
    saved choices; empty: the game's own, next to the exe)."""

    def __init__(self, exe, data, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Screamer Rally: game settings")
        self.setMinimumWidth(560)
        form = QtWidgets.QFormLayout(self)
        self.exe_edit = QtWidgets.QLineEdit(exe)
        self.data_edit = QtWidgets.QLineEdit(data)
        self.data_edit.setPlaceholderText("(the game's own data folder, next to the exe)")
        form.addRow("ScreamerRally.exe", self._with_browse(self.exe_edit, self._browse_exe))
        form.addRow("Data folder", self._with_browse(self.data_edit, self._browse_data))
        buttons = QtWidgets.QDialogButtonBox(QtWidgets.QDialogButtonBox.StandardButton.Ok
                                             | QtWidgets.QDialogButtonBox.StandardButton.Cancel)
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)
        form.addRow(buttons)

    @staticmethod
    def _with_browse(edit, browse):
        row = QtWidgets.QWidget()
        layout = QtWidgets.QHBoxLayout(row)
        layout.setContentsMargins(0, 0, 0, 0)
        button = QtWidgets.QPushButton("Browse…")
        button.clicked.connect(browse)
        layout.addWidget(edit, 1)
        layout.addWidget(button)
        return row

    def _browse_exe(self):
        path, _ = QtWidgets.QFileDialog.getOpenFileName(self, "ScreamerRally.exe", self.exe_edit.text(),
                                                        "ScreamerRally (ScreamerRally.exe);;Programs (*.exe)")
        if path:
            self.exe_edit.setText(path.replace("/", "\\"))

    def _browse_data(self):
        path = QtWidgets.QFileDialog.getExistingDirectory(self, "The game's data folder", self.data_edit.text())
        if path:
            self.data_edit.setText(path.replace("/", "\\"))

    def paths(self):
        return self.exe_edit.text(), self.data_edit.text()
