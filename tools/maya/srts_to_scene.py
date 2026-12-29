"""Makes a Maya scene of a track's scene file (srtrack/importer.py), headless:

    "C:\\Program Files\\Autodesk\\Maya2025\\bin\\mayapy.exe" tools\\maya\\srts_to_scene.py track.srts track.mb
        [--textures FOLDER] [--place FILE.py] [--fbx] [--force]

The pictures go to <scene>_textures beside the scene unless --textures names another folder. --place names a Python
file with a function place(node) -> (group names, object name) that sorts the objects into groups. --fbx writes the
same scene as FBX too (for other programs; the panel needs the Maya scene, which has the track's attributes).
An existing scene, or a folder that holds pictures already, is the artist's work: it is only replaced with --force.
"""

import argparse
import importlib.util
import os
import sys
import time

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


def main(argv):
    parser = argparse.ArgumentParser(description="SRTS scene file -> Maya scene")
    parser.add_argument("srts")
    parser.add_argument("scene")
    parser.add_argument("--textures")
    parser.add_argument("--place")
    parser.add_argument("--fbx", action="store_true")
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args(argv)
    target = os.path.abspath(args.scene)
    if os.path.exists(target) and not args.force:
        print(f"{target} exists: it may hold work done by hand. Name another file, or --force to replace it.")
        return 2
    textures = args.textures or os.path.splitext(target)[0] + "_textures"
    if os.path.isdir(textures) and os.listdir(textures) and not args.force:
        print(f"{textures} holds pictures already, which another scene may use. Name another folder with --textures, "
              "or --force to write over them.")
        return 2

    import maya.standalone
    maya.standalone.initialize(name="python")
    import maya.cmds as cmds
    from srtrack import importer, srts

    place = importer.default_place
    if args.place:
        spec = importlib.util.spec_from_file_location("srts_place", args.place)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        place = module.place
    start = time.perf_counter()
    scene = srts.load(args.srts)
    cmds.file(new=True, force=True)
    cmds.undoInfo(state=False)
    stats = importer.import_scene(scene, textures, place)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    cmds.file(rename=target)
    cmds.file(save=True, force=True, type="mayaAscii" if target.lower().endswith(".ma") else "mayaBinary")
    print(f"SCENE {target} ({os.path.getsize(target) // 1024} KB): "
          + ", ".join(f"{v} {k}" for k, v in stats.items()) + f", {time.perf_counter() - start:.0f} s")
    if args.fbx:
        import maya.mel as mel
        cmds.loadPlugin("fbxmaya", quiet=True)
        path = (os.path.splitext(target)[0] + ".fbx").replace("\\", "/")
        for option in ("FBXResetExport", "FBXExportInstances -v true", "FBXExportEmbeddedTextures -v false",
                       "FBXExportSmoothingGroups -v true", "FBXExportInputConnections -v false", "FBXExportUpAxis y"):
            mel.eval(option)
        cmds.select("SR_TRACK", replace=True)
        mel.eval(f'FBXExport -f "{path}" -s')
        print(f"FBX {path} ({os.path.getsize(path) // 1024} KB)")
    cmds.file(new=True, force=True)
    return 0


if __name__ == "__main__":
    code = main(sys.argv[1:])
    sys.stdout.flush()
    sys.exit(code)
