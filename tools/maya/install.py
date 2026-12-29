"""Installs the Screamer Rally track editor into Maya (2025 or later).

Drag install.mel from this folder into a Maya viewport, or run in the Script Editor
(Python tab):

    import runpy; runpy.run_path(r"<this folder>/install.py", run_name="__main__")

It writes the module file srtrack.mod into your Maya modules folder (Documents/maya/modules)
pointing at this folder, so the package loads at every start without copying anything;
makes the package available in this session at once; registers the SRTrack* runtime
commands (hotkeys) and creates the "ScreamerRally" shelf (Panel, Send, Save, Game, Connect).
uninstall() removes the module file and the runtime commands (delete the shelf with
right-click > Delete Shelf on its tab).
"""

import os
import sys

import maya.cmds as cmds

HERE = os.path.dirname(os.path.abspath(__file__))
MODULE_FILE = "srtrack.mod"


def _modules_folder():
    return os.path.join(cmds.internalVar(userAppDir=True), "modules")


def _module_text():
    from srtrack import __version__
    root = HERE.replace("\\", "/")
    return (f"+ srtrack {__version__} {root}\n"
            "PYTHONPATH +:= .\n")


def install():
    if HERE not in sys.path:
        sys.path.insert(0, HERE)
    # already loaded in this Maya (an older version): load the files on disk now
    if "srtrack" in sys.modules:
        import importlib
        reloader = importlib.import_module("srtrack.reloader")
        reloader.reload_package()
    folder = _modules_folder()
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, MODULE_FILE)
    with open(path, "w", encoding="utf-8", newline="\n") as stream:
        stream.write(_module_text())
    from srtrack import commands
    commands.register_runtime_commands()
    shelf = None
    if not cmds.about(batch=True):
        shelf = commands.create_shelf()
    print(f"Screamer Rally track editor installed: module file {path} -> {HERE}"
          + (f"; shelf '{shelf}'." if shelf else "."))
    if shelf:
        import srtrack
        srtrack.show()
    return path


def uninstall():
    path = os.path.join(_modules_folder(), MODULE_FILE)
    if os.path.isfile(path):
        os.remove(path)
    from srtrack import commands
    commands.delete_runtime_commands()
    print(f"Screamer Rally track editor uninstalled ({path} removed). Delete the ScreamerRally shelf with "
          "right-click > Delete Shelf on its tab.")


if __name__ == "__main__":
    install()
