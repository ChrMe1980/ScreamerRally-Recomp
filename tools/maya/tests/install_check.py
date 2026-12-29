"""Checks the installer in throwaway Maya preferences (MAYA_APP_DIR in a temporary folder, so
your own Maya set-up is not touched): sourcing install.mel writes the module file and the
runtime commands, and a fresh mayapy then finds the package through the module. Run by
run_tests.py; prints "INSTALL OK" on success."""

import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS_MAYA = os.path.dirname(HERE)


def install_step():
    import maya.standalone
    maya.standalone.initialize(name="python")
    import maya.cmds as cmds
    import maya.mel as mel
    mel.eval(f'source "{os.path.join(TOOLS_MAYA, "install.mel").replace(os.sep, "/")}"')
    module = os.path.join(cmds.internalVar(userAppDir=True), "modules", "srtrack.mod")
    with open(module, encoding="utf-8") as stream:
        text = stream.read()
    assert text.split("\n")[0].endswith(TOOLS_MAYA.replace(os.sep, "/")), text
    assert all(cmds.runTimeCommand(name, exists=True) for name in ("SRTrackPanel", "SRTrackSend", "SRTrackConnect"))


def load_step():
    assert not any(os.path.normcase(p) == os.path.normcase(TOOLS_MAYA) for p in sys.path)
    import maya.standalone
    maya.standalone.initialize(name="python")
    import srtrack
    import srtrack.session  # noqa: F401  (imports every Maya-side module)
    found = os.path.dirname(os.path.dirname(os.path.abspath(srtrack.__file__)))
    assert os.path.normcase(found) == os.path.normcase(TOOLS_MAYA), found


def main():
    if len(sys.argv) > 1:
        {"install": install_step, "load": load_step}[sys.argv[1]]()
        print(f"{sys.argv[1]} step OK")
        return 0
    with tempfile.TemporaryDirectory(prefix="srtrack-prefs-") as prefs:
        env = dict(os.environ, MAYA_APP_DIR=prefs)
        env.pop("PYTHONPATH", None)
        for step in ("install", "load"):
            process = subprocess.run([sys.executable, os.path.abspath(__file__), step], env=env, cwd=prefs,
                                     capture_output=True, text=True, timeout=300)
            if process.returncode != 0 or f"{step} step OK" not in process.stdout:
                print(process.stdout + process.stderr)
                print(f"INSTALL FAILED at the {step} step")
                return 1
    print("INSTALL OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
