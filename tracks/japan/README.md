# Rally Japan's pictures

What the menus, the loading screen and the results show of the eighth track: placeholders in the
manner of the 1997 pictures, to be refined. The track itself is `tracks/rally_japan.srts`
([docs/06-track-editor.md](../../docs/06-track-editor.md)).

| file | what |
|---|---|
| `art/preview.webp` | photo beside the menus' track list, 4:3 |
| `art/loading.webp` | picture of the loading screen, 4:3, without plate and band: a finished one of the Impreza at the pagoda |
| `art/tiles.webp` | the four road surfaces of the information panel: asphalt, dirt, stone, grass |
| `art/car.webp` | the Impreza cut out, for the loading photo `photos.py --only loading` takes (not used now) |
| `game/menu.spr` | plate lit and grey (149 x 51), preview (376 x 243), league plate (186 x 64), panel Italian and English (186 x 400), in this order |
| `game/game.spr` | title of the result pages (288 x 100) |
| `game/load_it.bkk`, `load_en.bkk` | loading screens (640 x 400) |
| `game/relief.3dx`, `.raw`, `.hic` | the turning relief: model, texture (256 x 256), its colours |
| `tools/pictures.py` | draws plate, panel and band; writes `menu.spr`, `game.spr` and the loading screens |
| `tools/relief.py` | makes the relief from the track |
| `tools/photos.py`, `scene.py` | take the photos and the road samples from the track (a software renderer; about two minutes) |

The program carries `game/` inside it. Keep names, sizes and the sprites' order.

**To make them again** (Python with numpy and Pillow, on Windows: the lettering is Arial Black):

    python tracks/japan/tools/pictures.py [folder for .png copies]
    python tracks/japan/tools/relief.py  [track.srts] [folder for .png copies]
    python tracks/japan/tools/photos.py  [track.srts] [--backdrop fuji.png] [--only preview|loading|tiles]

Without a track they take `tracks/rally_japan.srts`.

* The course has changed: `relief.py`. If the change shows in a photo: `photos.py`, then
  `pictures.py`.
* A better photo: put it in `art/` under the same name, at 4:3 and any size, then `pictures.py`. For
  the loading screen leave the upper left free for the plate and the lower left for the word, and
  keep the middle calm: the best times are written there. The squeezing to the game's 400 lines is
  done by the script.
* Another plate: `plate()` in `pictures.py`; it is drawn once and used at every size.
* Difficulty: `panel(..., stars=3)`.

The photos here were taken with `--backdrop` and the full-size picture of Mount Fuji that the
track's sky was made from (not in the repository). Without it the track's own, coarser sky is used.

**Nothing here is taken from the 1997 game.** Plates, panel, band and stars are drawn by the script
in the original pictures' measures; photos, road samples and relief show our own track; the car is
from a render of our own Impreza model.

**To refine**: the plate's drawing (torii and blossoms are simple shapes); trees close to the camera
are coarse in the photo beside the list, as their textures are; the relief's landmarks (two castles, pagoda, golden
pavilion) are plain blocks, and the woods away from the road are invented.
