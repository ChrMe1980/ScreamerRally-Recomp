"""Screamer Rally track editor start-up (run by Maya for the srtrack module): keeps the
SRTrack* runtime commands up to date for hotkeys. Nothing else is loaded until used."""

import maya.cmds
import maya.utils


def _srtrack_register_runtime_commands():
    import srtrack.commands
    srtrack.commands.register_runtime_commands()


if not maya.cmds.about(batch=True):
    maya.utils.executeDeferred(_srtrack_register_runtime_commands)
