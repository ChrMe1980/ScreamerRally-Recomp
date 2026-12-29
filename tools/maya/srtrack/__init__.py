"""Screamer Rally track editor for Maya: builds a track under SR_TRACK and sends it to the
running game (ScreamerRally.exe --track-editor) at the press of a button.

Modules: conventions (names and values), collect (scene -> srts.Scene), textures (image
files), srts (the scene file format), validate (checks), link (TCP client), session (the
one link/session object and its actions), tools (template, tagging, material attributes),
ui (the dockable panel), commands (runtime commands and shelf).

The functions below are what the shelf buttons and the SRTrack* runtime commands call.
See tools/maya/README.md and docs/06-track-editor.md.
"""

__version__ = "1.0.0"


def show():
    """Opens (or brings forward) the Screamer Rally Track panel."""
    from . import ui
    ui.show()


def get_session():
    """The session of this Maya (link, texture cache, settings, actions)."""
    from .session import get_session as session
    return session()


def send():
    """Collects, checks and sends the track to the game; connects first when needed."""
    return get_session().send()


def save_to_game():
    """Keeps the track in the game as its Rally Japan (sending it first when it has changed)."""
    return get_session().save_to_game()


def start_game():
    """Starts the game in editor mode (the Game settings' exe and data folder) and connects."""
    return get_session().start_game()


def reload():
    """Loads the package's files again in this Maya (normally automatic: the panel watches
    them), keeping the connection, the log and the settings."""
    from . import reloader
    return reloader.reload_package()


def connect():
    get_session().connect()


def disconnect():
    get_session().disconnect()


def toggle_connection():
    get_session().toggle_connection()


def restart_race():
    get_session().restart_race()


def validate_scene():
    """Runs every check and logs what it finds (the panel's Validate button)."""
    return get_session().validate()
