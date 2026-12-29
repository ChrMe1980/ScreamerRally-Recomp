"""Build the Impreza's game files (`cars/impreza/game/`, which the program carries inside it).

    python cars/impreza/build.py                  the polygons from model.py
    python cars/impreza/build.py --from-blend     the polygons from impreza_low.blend, as edited
    python cars/impreza/build.py --textures       cut the textures out of the straight-on
                                                  pictures again first (drops hand edits)

Needs Python with numpy and Pillow; `--from-blend` runs Blender without a window (the
program at BLENDER, or the usual place). Afterwards build the program again.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
BLENDER = os.environ.get('BLENDER', r'C:\Program Files\Blender Foundation\Blender 5.2\blender.exe')


def run(*args):
    subprocess.run([str(a) for a in args], check=True)


def main():
    options = set(sys.argv[1:])
    if options - {'--from-blend', '--textures'}:
        sys.exit(__doc__)
    here = lambda name: os.path.join(HERE, name)
    if '--textures' in options:
        run(sys.executable, here('textures.py'))
    with tempfile.TemporaryDirectory() as tmp:
        model = os.path.join(tmp, 'impreza.json')
        if '--from-blend' in options:
            run(BLENDER, '-b', here('impreza_low.blend'), '-P', here('export_blend.py'), '--', model)
        else:
            run(sys.executable, here('model.py'), model)
        run(sys.executable, here('pack.py'), model, here('game'))
    run(sys.executable, here('sprites.py'), here('game'), here('game'))


if __name__ == '__main__':
    main()
