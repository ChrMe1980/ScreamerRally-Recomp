"""The Stratos's small pictures for the game's menus and race screens.

    python cars/stratos/sprites.py <game folder with day/AUTO6.*> <out folder>

The picture in the car list (and its grey version), the name plate (km/h and mph), the little
side view of the result lists, the marker of the race's order column: menu.spr and game.spr.
How they are drawn: cars/tools/pictures.py.
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'tools'))
from pictures import marker, plate, write  # noqa: E402

if __name__ == '__main__':
    plates = [plate('Stratos', speed, unit, 'R') for speed, unit in ((196, 'Kmh'), (122, 'Mph'))]
    write(sys.argv[1], sys.argv[2], 6, plates, marker((0, 120, 66), (0, 40, 22), (245, 250, 246)), .42, 24)
