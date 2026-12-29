"""Maya integration: the SRTrack* runtime commands (for hotkeys, Windows > Settings/Preferences
> Hotkey Editor > Runtime Command Editor, category "Custom Scripts.Screamer Rally") and the
"ScreamerRally" shelf.
"""

import maya.cmds as cmds
import maya.mel as mel

CATEGORY = "Custom Scripts.Screamer Rally"
SHELF = "ScreamerRally"

# name, label, annotation, Python command
RUNTIME_COMMANDS = (
    ("SRTrackPanel", "Panel", "Open the Screamer Rally Track panel", "import srtrack; srtrack.show()"),
    ("SRTrackSend", "Send", "Send the track to the game (connects first when needed)",
     "import srtrack; srtrack.send()"),
    ("SRTrackSave", "Save", "Save to game: the game's Rally Japan is this track from now on (sends it first when it "
     "has changed)", "import srtrack; srtrack.save_to_game()"),
    ("SRTrackStartGame", "Game", "Start the game in editor mode and connect to it",
     "import srtrack; srtrack.start_game()"),
    ("SRTrackConnect", "Connect", "Connect to the game, or disconnect", "import srtrack; srtrack.toggle_connection()"),
    ("SRTrackRestart", "Restart", "Restart the race in the game", "import srtrack; srtrack.restart_race()"),
    ("SRTrackValidate", "Validate", "Check the track and list the problems",
     "import srtrack; srtrack.validate_scene()"),
)
SHELF_BUTTONS = ("SRTrackPanel", "SRTrackStartGame", "SRTrackSend", "SRTrackSave", "SRTrackConnect")
SHELF_ICONS = {"SRTrackPanel": "menuIconWindow.png", "SRTrackStartGame": "playblast.png",
               "SRTrackSend": "game_exporter.png", "SRTrackSave": "fileSave.png",
               "SRTrackConnect": "menuIconConnect.png"}


def register_runtime_commands():
    """Creates (or updates) the runtime commands. They are saved with the preferences, so
    hotkeys bound to them keep working."""
    for name, _, annotation, command in RUNTIME_COMMANDS:
        flags = dict(annotation=annotation, category=CATEGORY, command=command, commandLanguage="python")
        if cmds.runTimeCommand(name, exists=True):
            cmds.runTimeCommand(name, edit=True, **flags)
        else:
            cmds.runTimeCommand(name, **flags)


def delete_runtime_commands():
    for name, *_ in RUNTIME_COMMANDS:
        if cmds.runTimeCommand(name, exists=True):
            cmds.runTimeCommand(name, edit=True, delete=True)


def update_shelf():
    """Rebuilds an existing ScreamerRally shelf when this version has other buttons (after a
    live update); a deleted shelf stays deleted. True when it was rebuilt."""
    if cmds.about(batch=True) or not cmds.shelfLayout(SHELF, exists=True):
        return False
    have = [cmds.shelfButton(b, query=True, label=True) for b in cmds.shelfLayout(SHELF, query=True, childArray=True) or ()
            if cmds.objectTypeUI(b) == "shelfButton"]
    wanted = [label for name, label, _, _ in RUNTIME_COMMANDS if name in SHELF_BUTTONS]
    if have == wanted:
        return False
    create_shelf()
    return True


def create_shelf():
    """(Re)creates the ScreamerRally shelf with the Panel, Send, Save, Game and Connect buttons and
    saves the shelves."""
    top = mel.eval("$srtrackShelfTop = $gShelfTopLevel")
    if cmds.shelfLayout(SHELF, exists=True):
        for button in cmds.shelfLayout(SHELF, query=True, childArray=True) or ():
            cmds.deleteUI(button)
    else:
        mel.eval(f'addNewShelfTab "{SHELF}"')
    for name, label, annotation, command in RUNTIME_COMMANDS:
        if name in SHELF_BUTTONS:
            cmds.shelfButton(parent=SHELF, label=label, imageOverlayLabel=label, annotation=annotation,
                             image=SHELF_ICONS[name], command=command, sourceType="python")
    cmds.saveAllShelves(top)
    return SHELF

