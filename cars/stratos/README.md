# Lancia Stratos, the sixth car

A low-polygon Stratos HF in the manner of the game's own 1997 cars. How those are made, the
comparison in numbers and how the car gets into the game: [docs/re/cars.md](../../docs/re/cars.md).

Made from the high-polygon model in the project's local `Lancia` folder (not in the
repository; its body surfaces and the pictures in `ortho/` are all that is used of it).

| file | what |
|---|---|
| `stratos_low.blend` | the finished car to look at and edit: a collection for each detail level, an object for each part (`L0 fauto` = nose, near level) |
| `textures/` | its pictures: `<name>_0` normal, `_1` the second state (damage, brake lamps, fast wheel), `rear_2` the damaged tail |
| `game/` | the game's own files made from them; the program carries these inside it |
| `build.py` | makes `game/` |
| `model.py`, `shape.py` | the polygons and the source body's surfaces they lie on |
| `textures.py`, `ortho.py`, `ortho/` | cut the pictures out of straight-on views of the source model |
| `pack.py`, `sprites.py` | write the game's files; draw the menu pictures |
| `build_blend.py`, `export_blend.py` | polygons to `.blend` and back |

**Wheels.** They are built round, larger than the body's scale, and the program takes their height off
while it draws, because the game stretches its picture upwards (docs/re/cars.md, "Round wheels").
`pack.py` marks their eight parts for that and sets their radius (`WHEEL`). The tyre is a block of eight
sides behind a round picture; the block's corners must stay inside the picture's round edge (`R` in
`model.py`), or they show from the side.

**To change the car**

* a picture: edit it in `textures/` (keep the size, and the transparent parts), then
  `python cars/stratos/build.py`. In `tread` (the tyres' face on the road, half a turn of it) the
  last column of pixels must be the same as the first, or a seam shows;
* the shape: edit `stratos_low.blend` (keep the object names), then
  `python cars/stratos/build.py --from-blend`. From then on use `--from-blend` every time, for the
  pictures too: without it the polygons come from `model.py` again;
* then build the program again.

`build.py` needs Python with numpy and Pillow; `--from-blend` runs Blender without a window.
`--textures` cuts the pictures out again and **drops hand edits**. Stay near the 1997 budget:
about 390 triangles near, 260 in the middle, 32 far.

After a change of the shape, look for holes (faces show from their front only):
`python cars/tools/holes.py cars/stratos/game/day 6 --level 0 --list`, and the same for levels 1 and 2.
`through` should stay near 1; the 1997 cars have 1.3 to 6.6 (docs/re/cars.md, "Holes").
