"""Runs every srtrack test headless and prints a timing report:

    "C:\\Program Files\\Autodesk\\Maya2025\\bin\\mayapy.exe" tools\\maya\\tests\\run_tests.py [-v] [name ...]

Names select what to run (srts, link, collect, import, session, ui, reload, install); default: all. The
Maya tests run in maya.standalone; the panel test (ui_smoke.py, offscreen QApplication) and
the installer test (install_check.py, throwaway Maya preferences) run as separate mayapy
processes. Exit code 0 when everything passed.
"""

import os
import subprocess
import sys
import time
import unittest

import helpers

MODULES = ("srts", "link", "collect", "import", "session")
# name -> (script, line it prints on success, label in the timing report)
PROCESSES = {
    "ui": ("ui_smoke.py", "UI OK", "panel smoke test (separate process)"),
    "reload": ("reload_check.py", "RELOAD OK", "live update test (separate process)"),
    "install": ("install_check.py", "INSTALL OK", "installer test (two separate Maya processes)"),
}


def run_process(name):
    script, success, label = PROCESSES[name]
    start = time.perf_counter()
    process = subprocess.run([sys.executable, os.path.join(helpers.HERE, script)], capture_output=True, text=True,
                             timeout=600)
    helpers.TIMINGS.append((label, (time.perf_counter() - start) * 1000))
    output = (process.stdout + process.stderr).strip()
    print(f"{name}: {output.splitlines()[-1] if output else 'no output'}")
    if process.returncode != 0 or success not in process.stdout:
        print(output)
        return False
    return True


def main(argv):
    verbosity = 2 if "-v" in argv else 1
    names = [a for a in argv if not a.startswith("-")] or list(MODULES) + list(PROCESSES)
    ok = True
    modules = [n for n in names if n in MODULES]
    if modules:
        start = time.perf_counter()
        import maya.standalone
        maya.standalone.initialize(name="python")
        helpers.TIMINGS.append(("maya.standalone.initialize", (time.perf_counter() - start) * 1000))
        suite = unittest.TestSuite(unittest.defaultTestLoader.loadTestsFromName(f"test_{n}") for n in modules)
        ok = unittest.TextTestRunner(verbosity=verbosity).run(suite).wasSuccessful()
    for name in PROCESSES:
        if name in names:
            ok = run_process(name) and ok
    print("\nTimings")
    for label, ms in helpers.TIMINGS:
        print(f"  {ms:9.1f} ms  {label}")
    print("\nALL TESTS PASSED" if ok else "\nSOME TESTS FAILED")
    if modules:
        import maya.standalone
        maya.standalone.uninitialize()
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
