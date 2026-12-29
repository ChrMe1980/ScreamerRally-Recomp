"""The Impreza's small pictures for the game's menus and race screens.

    python cars/impreza/sprites.py <game folder with day/AUTO7.*> <out folder>

The picture in the car list (and its grey version), the name plate (km/h and mph), the little
side view of the result lists, the marker of the race's order column: menu.spr and game.spr.
How they are drawn: cars/tools/pictures.py.
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'tools'))
from pictures import marker, plate, write  # noqa: E402

if __name__ == '__main__':
    # (its name stands two pixels higher than the others': the p needs room below)
    plates = [plate('Impreza', speed, unit, '4', 35) for speed, unit in ((190, 'Kmh'), (118, 'Mph'))]
    write(sys.argv[1], sys.argv[2], 7, plates, marker((16, 66, 190), (6, 22, 78), (250, 226, 40)), .60, 27, 1.09)
