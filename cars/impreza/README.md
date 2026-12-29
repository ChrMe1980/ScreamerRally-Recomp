# Subaru Impreza, the seventh car

A low-polygon Impreza WRC 97 in the manner of the game's own 1997 cars. How those are made, the
comparison in numbers and how the car gets into the game: [docs/re/cars.md](../../docs/re/cars.md).
It is a car of its own beside the Stratos (`cars/stratos/`): the two share only the tools in
`cars/tools/`.

Made from the high-polygon model in the project's local `Subaru` folder (not in the
repository; the pictures in `ortho/` and the measured corners in `model.py` are all that is used
of it).

| file | what |
|---|---|
| `impreza_low.blend` | the finished car to look at and edit: a collection for each detail level, an object for each part (`L0 fauto` = nose, near level) |
| `textures/` | its pictures: `<name>_0` normal, `_1` the second state (damage, brake lamps, fast wheel), `rear_2` the damaged tail |
| `game/` | the game's own files made from them; the program carries these inside it |
| `build.py` | makes `game/` |
| `model.py` | the polygons |
| `textures.py`, `ortho.py`, `ortho/` | cut the pictures out of straight-on views of the source model |
| `pack.py`, `sprites.py` | write the game's files; draw the menu pictures |
| `build_blend.py`, `export_blend.py` | polygons to `.blend` and back |

**Proportions.** The `.blend` has the real car's. The game draws everything 1.2 times taller than
a normal camera would, so `pack.py` makes the game's model 1.2 times lower: on the screen it then
has the real car's proportions again. A picture of the game's files drawn without that stretch
shows a car that is too long and flat.

**Wheels.** They are the exception: they turn, so they are built round at full size, and the program
takes their height off while it draws (docs/re/cars.md, "Round wheels"). `pack.py` marks their
eight parts for that. The tyre is a block of eight sides behind a round picture; the block's
corners must stay inside the picture's round edge (`R` in `model.py`), or they show from the side.

**To change the car**

* a picture: edit it in `textures/` (keep the size, and the transparent parts), then
  `python cars/impreza/build.py`. In `tread` (the tyres' face on the road, half a turn of it) the
  last column of pixels must be the same as the first, or a seam shows. The nose is there twice:
  `front_0` by day, `front_night_0` (headlamps lit) at night;
* the shape: edit `impreza_low.blend` (keep the object names), then
  `python cars/impreza/build.py --from-blend`. From then on use `--from-blend` every time, for the
  pictures too: without it the polygons come from `model.py` again;
* then build the program again.

`build.py` needs Python with numpy and Pillow; `--from-blend` runs Blender without a window.
`--textures` cuts the pictures out again and **drops hand edits**. Stay near the 1997 budget:
about 390 triangles near, 260 in the middle, 32 far.

After a change of the shape, look for holes (faces show from their front only):
`python cars/tools/holes.py cars/impreza/game/day 7 --level 0 --list`, and the same for levels 1 and 2.
`through` should stay near 1; the 1997 cars have 1.3 to 6.6 (docs/re/cars.md, "Holes").
