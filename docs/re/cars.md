# The cars: how the 1997 ones are made, and the two added

What a car of Screamer Rally consists of (files, polygons, textures, states, wheels,
windows), where the game lists and limits its cars, and how the Lancia Stratos
(`cars/stratos/`, `crates/sr-runtime/src/stratos.rs`) was built to the same measures and
added, and after it the Subaru Impreza (`cars/impreza/`, `impreza.rs`; how it is made is in its
`README.md`). Addresses are link addresses of `START0\STRT3FX.EXE` (`docs/re/strt3fx.md`).

**Read** = from the files and the disassembly. **Seen** = in pictures drawn from the files
by our own software viewer (`cars/tools/render.py`), not in the running game. The sixth car
has been driven once in the running game (2026-12-20, on the Rally Japan track: one could see
through it in places); **its closed model (section "Holes") has not been seen there yet**. Section 8
lists what is still to look at.

Tools (Python, numpy and Pillow): `cars/tools/carinfo.py` (every part, level and texture of
extracted cars), `texsheet.py` (their textures on one sheet), `render.py` (viewer), `wire.py`
(polygons), `holes.py` (where one can look through a car), `srgfx.py` (reader / writer of the formats in `docs/re/track/gfx.md`). The
originals are unpacked with `srtool dat`; nothing of them is in the repository.

## 1. Files

| archive | when | entries |
|---|---|---|
| `GFX\CARS102.DAT` | day, fog, all menus | `AUTOn.3DX` (model), `AUTOn.MLB` (textures), `AUTOn.HIC` (palettes), n = 1..5 |
| `GFX\CARS112.DAT` | night | the same names: the same cars with headlight beams |

(`CARS101` / `CARS111` are the software version's.) The textures of the two archives are the
same except one of car 1.

| n | name in the game | looks like | speed | drive |
|---|---|---|---|---|
| 1 | Motrail | Toyota Celica | 180 km/h | 4WD |
| 2 | Skendell | Ford Escort | 177 | 4WD |
| 3 | Kino | Renault Mégane | 182 | front |
| 4 | Sonell | Peugeot 306 | 185 | front |
| 5 | Shield (bonus car) | Lancia Delta | 194 | "F" on its plate; four-wheel in the parameters |

## 2. The model

* **Axes**: x to the car's **left**, y up, z to the **rear**; the nose points to -z; the
  ground is y = 0, the origin is between the axles. 300 units = 1 m in the tracks; the cars
  are larger than life: 310 (Escort) to 380 units (Delta, Mégane) to the metre of the real
  car's wheelbase.
* **Twelve parts**, found by name (their order differs from car to car): `MV_mauto` the cabin
  (and the middle of the body), `fauto` the nose, `rauto` the tail, `fai` lamps, sill and
  underside pieces, and for each wheel an inner part (the barrel: `fli`, `rli`, `fri`, `rri`) and an outer
  one (the picture: `flx`, `blx`, `frx`, `brx`). There is no part that comes off: damage is
  only drawn (section 3). The nose, cabin and tail are separate because the game sorts whole
  parts, not for moving them.
* **Three levels of detail**: 0 and 1 have all twelve parts, level 2 is one box-like
  stand-in in `MV_mauto`, wheels included.
* **Shadow**: not the car's. All cars use the track's `ASHADOW.3DX`.

| polygons (triangles) | cabin | nose | tail | lamps etc. | 4 wheels | level 0 | level 1 | level 2 |
|---|---|---|---|---|---|---|---|---|
| 1 Motrail | 105 (126) | 24 (30) | 45 (72) | 33 (48) | 48 (96) | 255 (**372**) | 169 (260) | 17 (32) |
| 2 Skendell | 81 (99) | 62 (75) | 57 (80) | 28 (39) | 48 (96) | 276 (**389**) | 172 (254) | 19 (32) |
| 3 Kino | 90 (118) | 54 (72) | 38 (50) | 33 (46) | 48 (96) | 263 (**382**) | 141 (216) | 17 (32) |
| 4 Sonell | 64 (91) | 71 (88) | 63 (75) | 30 (43) | 48 (96) | 276 (**393**) | 178 (256) | 17 (32) |
| 5 Shield | 42 (58) | 54 (64) | 40 (51) | 25 (41) | 48 (96) | 209 (**310**) | 140 (219) | 19 (32) |
| **6 Stratos** | 22 (40) | 59 (99) | 63 (116) | 26 (28) | 48 (96) | 218 (**379**) | 152 (260) | 14 (28) |
| **7 Impreza** | 32 (64) | 48 (88) | 47 (89) | 38 (44) | 48 (96) | 213 (**381**) | 144 (260) | 14 (28) |

Night models have 16 polygons more (the beams), the Stratos and the Impreza 12.

| size in units | width | height | length (front .. rear) | wheelbase | wheel radius |
|---|---|---|---|---|---|
| 1 Motrail | 644 | 386 | -751 .. 751 | 840 | 109 |
| 2 Skendell | 606 | 396 | -685 .. 684 | 790 | 103 |
| 3 Kino | 600 | 428 | -695 .. 818 | 932 | 103 |
| 4 Sonell | 638 | 414 | -680 .. 680 | 889 | 96 |
| 5 Shield | 612 | 418 | -704 .. 733 | 933 | 103 |
| **6 Stratos** | 610 | 345 | -672 .. 617 | 742 | 112 |
| **7 Impreza** | 604 | 400 | -759 .. 748 | 866 | 109 |

The Stratos is shorter and lower than the others because the real one is; its width follows
theirs. Heights are the model's; on the screen everything is 1.2 times taller (section 4, "Round
wheels"). The Impreza is built for that: 344 units to the metre along and across, 344 / 1.2 = 287 in
height, so that it has the real car's proportions when it is drawn.

### What the writer must fill

Formats as in `docs/re/track/gfx.md`; for a car (all five agree):

* part flags: `MV_mauto` AA00h (reflection coordinates, normals), `fauto` / `rauto` 0A00h (8A00h
  with see-through polygons), `fai` 201h, wheel inner 1, wheel outer 800h, the level 2
  stand-in 0A00h;
* `MV_mauto` has a normal for each corner (pointing **inwards**, smoothed over the window
  polygons): the reflection is made from them; no other part has any;
* the drawing order lists: eight sectors around the car, for a camera above or below;
* twelve placements of ten dwords {1, angles, position, 0, 0, radius}; model fields: fog group
  -1, animation -1;
* wheel parts turn about their own origin, which the placement puts at the hub.

## 3. Textures and the car's states

18-19 materials in a car; 24-26 pictures; 14-17 palettes of 256 colours (RGB565), shared
between materials. The files hold odd sizes (254 x 48 for a side, 90 x 102 for a bonnet,
68 x 68 for a wheel); the loader brings every picture to a power of two by dropping rows and
columns (`docs/re/track/gfx.md`): a side is **256 x 32** in the game, a bonnet 64 x 64, a tail
64 x 32 or 128 x 32, a wheel 64 x 64. The last column counts those.

| | materials | pictures | palettes | texels loaded |
|---|---|---|---|---|
| 1 Motrail | 19 | 26 | 15 | 116 736 |
| 2 Skendell | 18 | 24 | 14 | 98 048 |
| 3 Kino | 18 | 24 | 16 | 101 376 |
| 4 Sonell | 18 | 24 | 15 | 99 584 |
| 5 Shield | 18 | 24 | 16 | 106 752 |
| **6 Stratos** | 18 | 25 | 15 | 116 736 |
| **7 Impreza** | 18 | 25 | 15 | 117 760 |

Material types of a car:

| type | count | use |
|---|---|---|
| 10h opaque | 9 | bonnet, roof, nose, tail, lamps, underside, the far sides |
| 40h keyed | 4-5 | the two sides (arches and window outlines are holes: palette entry 0), the wheels, the wing |
| 100h see-through | 3 | the windows: a dark tint with its frame and rubber painted in (the glass 6/15 opaque) |
| A0h mirror | 1 | under the windows (section 5) |
| 80h plain colour | 1 | the wheels' barrels, black pieces |
| 120h beam | 1, night only | the headlights on the road |

**The livery's shading is painted**: sides get darker towards the sill, the bonnet and roof are
brighter, shut lines and grilles are dark pixels. The models carry nothing for lighting (only
the windows' part has normals, for the reflection).

**States.** Each picture of a material can change with the car's state: the frame list has 128
entries, one for each value of seven bits.

| bit | meaning | pictures that change |
|---|---|---|
| 0 | braking | tail (lamps lit) |
| 1 | wheels turning fast | wheel |
| 2 | nose damaged | bonnet, nose |
| 3 | tail damaged | tail (damage wins over the brake lamps) |
| 4 | right side (x < 0) damaged | right side |
| 5 | left side (x > 0) damaged | left side |
| 6 | not used | |

So damage is a second picture with dents, scratches and bare metal: the shape does not
change, nothing falls off. There is **no dirt**: a car stays clean for the whole race.

## 4. Wheels

A wheel is a black **barrel** of 11 plain polygons (a ring of eight and the closed inner
face) and **one square** with the picture of tyre and rim, cut out round by its
transparent colour, standing on the barrel's outer end.

* They **really turn**: the game gives each wheel part its angles every step: spin
  about the axle, steering for the front ones, and a little camber from the suspension
  (`docs/re/native/dynamics.md`).
* **Above a certain speed** the picture changes to a blurred one (state bit 1), and that
  turns too: spokes that go round faster than the picture rate would otherwise seem to stand
  still or turn backwards. The speed (`2711a`-`271db`, read in the disassembly): more than 0.29
  half turns, **52 degrees, in one simulation step**, about a third of the highest speeds seen.
  Bit 1 follows the rear wheels, on a front-wheel-drive car the front ones, and is the same
  for all four; bit 6 follows the other axle of a two-wheel-drive car, and no picture uses it.
* **The barrel's corners stay inside the round picture.** The barrel has eight sides on every car, and
  its corners reach as far as the picture's round edge or a little less: 110 units to 107.8-110.8 on the
  Motrail, 104 to 102-103, 97 to 95-96. It is also flat dark grey, the picture's outer colour. So
  from the side one sees the picture's outline only. (The first versions of the added cars had their
  corners outside it, the Impreza at 109 with a picture of 104.6-106.7, the Stratos at 97 with 93.1-94.9,
  and a brown tread: the eight sides showed. Now the corners lie at 0.972 of the wheel's radius, the
  picture's edge at 0.985-0.992, the inner end is 5 % smaller, and the tread gets darker inwards.)
* Suspension: the wheels stay on the road, the body parts move and lean above them
  (the parts' own heights from the model are added: 26b7e).
* The game reads the hubs' x and z from the model (wheelbase, track, and the corners used
  for collisions: 250 units before the front hubs, 150 behind the rear ones). It reads no
  wheel radius: the wheel must touch y = 0 by itself.

Brake lamps are in the tail's picture (bit 0). Headlamps are always the same picture. The
night model has, for each lamp, a long low wedge of see-through polygons over the road, from
the nose to z = -4300: a white glow in 16 steps of opacity (at most 8) from a 64 x 140
picture, gone before the polygons' edges. (The Stratos has the same wedges, with a glow of
its own, and its night archive has a nose with the headlamps lit. So has the Impreza.)

### Round wheels

The game draws a scene 1.2 times taller than it is: 400 lines stretched to 480
(`docs/re/native/transforms.md`, 7). A wheel that is round in the model is an upright ellipse on the
screen, on all 1997 cars: 1.2 times as high as wide. A body can be built lower to make up for it, a
wheel cannot: it turns, and an ellipse that turns is high at one moment and long at the next.

For the cars made for this version the program does it (`roundwheels.rs`): a wheel is built round, and
its height is divided by 1.2 **after** its own turning, steering and camber:
`diag(1, 1 / 1.2, 1) R` in the place of the part's rotation R.

* The wheel parts carry a mark: the bytes `round` at +70h of the part's data, in the second half of the
  16 bytes of its name (+68h). The original files have zeros there (tested on the disc's ten
  models).
* This version's renderer: `Slot::round`, `part_transform` in `native/dynamics.rs`.
* The original drawing code: an observer at `8276c`, where the part's matrix (+28h of its draw record)
  and the inverse (+58h) have just been made (`82d04`, `79638`, `79360`) and nothing has used them:
  the second row is divided by 1.2, the inverse's second column multiplied.
* `cars/tools/render.py` and `holes.py` do the same (`part_matrix`).

Everything else of the wheel (hub, suspension, tyre marks, the collision) is the game's own.

The Stratos's body is not built 1.2 times lower but about 1.1 (340 units to the metre along, 310 in
height), so on the screen it is 9 % taller than the real car. Its wheels are round there with a radius
of 112, between what the length asks for (106) and the height (116): they fill the arches. The hubs keep their
places along and across the car, which the game reads; they are 4 units lower, and the tyres
still stand on y = 0.

The height comes off in the car's space, as it does from the body. On a slope the wheel is therefore
not quite a circle (computed: 3 % at 5 degrees, 7 % at 10), and it still fits its arch.

## 5. Windows: yes, the reflection is a trick with a texture

Every window is **two polygons in the same place**:

1. the **mirror** (type A0h, mode 5): opaque, showing the surroundings' picture;
2. the **glass** over it (type 100h): the painted frame, and see-through texels (palette entries
   F0h-FFh, 6/15 opaque) that are a neutral grey ramp from black to 189 and more. Mean 52 to 116,
   spread 34 to 63: light along the roof and the corners, dark in the middle, painted on.

The mirror has no texture coordinates of its own. For every corner the game mirrors the view
direction at the corner's normal and uses x and z of the result as the place in a 128 x 128
picture (127 texels per unit, repeating; `bb380`, `docs/re/native/polygons.md`), and it
shifts the picture as the car drives (0.008 per unit driven). So the reflection
slides over the glass with the view and with the car's motion, although nothing of the
scene is really reflected.

The picture is the car's own material A0h in the menus (blue sky with clouds, the same on all
five: mean (133, 161, 175), brightness 116-199, spread 19). In a race the game
replaces it by the track's: `GFX\ENVP<track>02.DAT` by day, `ENVP<track>12.DAT` at night
(clouds and sky, or dark with lamps). The change on entering a tunnel is the port's own
work, done on that picture for all cars alike.

The Stratos's windows are built in exactly this way (6 mirror polygons with smoothed inward
normals, glass 6/15), so whatever is done with the picture applies to it too. Three things make
them look like the 1997 cars' (the first version was purple, smooth, and full of small clouds):

* the tint is grey with painted light (`glass` in `textures.py`): mean 67 and 75, spread 53 and 49;
* in the menus it reflects the 1997 cars' own clouds: the port copies that picture and its palette
  from the disc's `AUTO1` into the car's files in memory (`with_reflection_of` in `extracars.rs`,
  for the Impreza too).
  The repository holds a painted sky with the same numbers, for the .blend and in case that fails;
* the normals are turned to each window's mean by 78 % (`CALM` in `pack.py`), because the wrap-round
  windscreen squeezed the picture. Texels of reflection per unit of glass, over 24 views around the
  car: the 1997 cars 0.057-0.097, the Stratos 0.235 before, 0.095 now.

The windows as drawn, under the same clouds: the 1997 cars' mean (105-126, 119-140, 127-148) and
spread 22-26; the Stratos (107, 118, 139) and 19 before, (101, 119, 127) and 27 now.

The Impreza's windows are made the same way (10 mirror polygons; 6 at the middle level). Measured
together with the others over 24 views: 0.071 texels per unit (1997 cars 0.053-0.085, Stratos 0.078).
Drawn by this version's own renderer from five sides, with the picture at four places, under the
tracks' maps 102, 302, 312 and 702:

| | mean under 302 (day) | mean under 312 (night) | spread, all four | change as the picture slides |
|---|---|---|---|---|
| the five originals | (108-120, 127-137, 136-145) | (71-84, 80-90, 76-87) | 20-36 | 5-20 |
| Stratos | (106, 124, 133) | (70, 78, 75) | 24-33 | 6-14 |
| Impreza | (102, 124, 135) | (72, 81, 78) | 25-35 | 5-17 |

## 6. Where the game lists its cars

Car numbers are 0-4; the file is `auto<number+1>`.

| what | where |
|---|---|
| chosen car | profile [13b100 + 188h p] (p = [13b03c], always 0), split screen [13b050], [13b054]; all in the block saved as `CONFIG\CHOICE.DAT` |
| bonus car won | [13b104 + 188h p] |
| race records | 1435cc + 2Ch n: +4 the number (the player's written at 3c160, split screen 3d79c / 3d7ab) |
| file names | 38901-389c0, the night digit from the race's condition |
| parameters | `GAME.DAT` `CARS.DTR` section `CAR_PARAMS` -> 12e378, 58h bytes a row, **20 rows**: 0-4 the game's, 5-19 left over from Screamer 2 |
| set-ups | 60h bytes a car in the profile, only for the first **four** |
| engine sound | samples number and number + 19h (loud) of `SOUND.DAT` |
| computer's cars | 3c16x-3c24a: the next numbers after the player's, round the first four (five in the last championship and at the highest skill); then `opponents.rs` at 3c7ae and 431ab (section 8) |
| arcade and split-screen list | 46d80-47c0f: pictures MENUH.SPR 2Ah + n (grey 2Fh + n, "?" 34h), plates with name, speed and drive 5Eh + n |
| championship and time-attack garage | 43278-44610: cars 143a0c, shadows 143a5c (five of each), places 145264 + 0Ch n |
| results, records | small side views, drawn by `bfcae`: GAMEH.SPR 2Ah + n at 4d73a (race), 4d885 (final), 4cf7b (records after a race), 4dd65 (records after a time attack of three laps: `4d908`, for [1436dc] & 7 = 4); MENUH.SPR 83h + n at 493cd, 49565 (hall of fame). No other place. The model's number is stored with each record (tables 13bb1c, 13dbec, 13fde8, 141d8c, in the block saved as `CHOICE.DAT`) and replay |
| order column in a race | markers GAMEH.SPR 0-4 |

The names are only in the plates' pictures. Nothing else in the menus is per car: there
are no statistics bars.

Parameters (speed x 1.3285 = km/h):

| row | speed | steering | acceleration | grip | wheels front / rear | traction front / rear |
|---|---|---|---|---|---|---|
| 0 Motrail | 135.5 | 1.0 | 1.15 | 0.90 | 1 / 0.96 | 0.5 / 0.5 |
| 1 Skendell | 133.5 | 1.0 | 1.30 | 0.92 | 1 / 0.96 | 0.5 / 0.5 |
| 2 Kino | 137.5 | 1.0 | 1.00 | 0.85 | 1 / 0.94 | 1 / 0 |
| 3 Sonell | 139.5 | 1.0 | 0.90 | 0.82 | 1 / 0.94 | 1 / 0 |
| 4 Shield | 146.0 | 1.1 | 1.10 | 0.90 | 1 / 0.96 | 0.5 / 0.5 |
| **5 (Stratos)** | 147.5 | 1.1 | 1.00 | 0.80 | 1 / 0.95 | **0 / 1** |
| **6 (Impreza)** | 143.0 | 1.05 | 1.10 | 0.90 | 1 / 0.96 | 0.5 / 0.5 |

Rows 0-5 are the game's data. Row 6 is the port's (`PARAMETERS` in `impreza.rs`), written over
Screamer 2's (144.5, 1.0, 1.0, grip 0.80, four-wheel drive) while the Impreza is on. The
acceleration has no effect in a race: 253d7 (`c7 43 70 00 00 80 3f`) puts 1.0 in its place for
every car.

Limits: 250 scene entries (a car takes one per model instance), 32 texture libraries (one per
car and set), 6 cars in a race. With the extra cars on, a race loads six different models at once;
the original game never had more than five. The tables allow it. The garage's two tables have
room for seven cars and seven shadows (143a0c-143a83) and no more.

## 7. The Stratos

Source: the high-polygon model made for the project by another AI (the local `Lancia`
folder, not in the repository; only read). Its construction script gives the body's surfaces
in numbers, so the low-polygon corners are points of the real shape (`shape.py`), placed where
the silhouette needs them: the wedge and the cut-off tail, the wrap-round windscreen, the flared arches,
the roof wing and the tail lip, the louvres and the four-lamp pack. The textures are cut out of
straight-on pictures of that model (`ortho.py`, `ortho/`) and reduced to the sizes the game
keeps of the 1997 pictures, with the same painted shading.

| | originals | Stratos |
|---|---|---|
| triangles, near | 310-393 | 379 |
| triangles, middle | 216-260 | 260 |
| triangles, far | 32 | 28 |
| materials | 18-19 | 18 |
| pictures | 24-26 | 25 |
| a side / bonnet / nose / tail | 256x32 / 64x64 / 64x32-128x32 / 64x32-128x32 | 256x32 / 64x64 / 128x32 / 128x32 |
| palettes | 14-16 | 15 |
| texels loaded | 98 048 - 116 736 | 116 736 |
| parts | 12 | 12, the same names |
| window layers | mirror + glass | mirror + glass |
| states | brake, fast wheel, nose, tail, two sides | the same |

The wheelbase is 742 units: 2.18 m at the scale of the model (340 units to the metre along and
across, 310 in height).

Files: `cars/stratos/` (`README.md` there says how to change the car and build it again); the
program carries the results (`cars/stratos/game/`) inside it.

### Holes

Every face shows from its front only, so a part left out, or drawn on one side only, lets one look
through the car. `cars/tools/holes.py` finds such places: it draws a car as the native renderer
does from 36 directions at six heights (-3 to 70 degrees), draws it again with both sides of
every face, and counts in pixels per 1000 pixels of the car's outline. *Through* = the ground shows
where the car has only the back of a face; *inside* = the back of a face lies before what shows.

| through / inside | near | middle | far |
|---|---|---|---|
| the five originals | 1.3-6.6 / 0.2-1.3 | 1.4-6.4 / 0.6-2.0 | 4.5-24.7 / 0 |
| Stratos, first version | 10.5 / 2.4 | 13.4 / 5.3 | 29.8 / 1.0 |
| **Stratos now** | **1.0 / 0.2** | **1.4 / 0.3** | **0.8 / 0.0** |
| **Impreza** | **0.5 / 0.6** | **1.1 / 1.3** | **0.8 / 0.0** |

From the chase camera (25 degrees up, up to 60 degrees to either side of straight behind): 12.8
before, 0.15 now, originals 0.5-4.8. Day and night are the same. With the wheels 34 units up or
down, steered, or the body leaning, the near level has 1.1-2.0 *through*, the originals 1.4-9.3; the
damage pictures have the same cut-outs as the whole ones.

What the holes were, and what closes them:

| hole | closed by |
|---|---|
| a wedge on each side of the louvres, between them and the roof pillars: the one seen best from behind | red side faces from the roof's corner down to the deck (black ones still looked like a hole), and the engine's dark floor now ends at the deck |
| between the roof's edge, the wing over it and the first louvre | the wing is closed down to the roof's edge: painted in front, black behind |
| under the louvres, from the side and low down | a dark underside for each |
| wheel openings without a ceiling or an inner wall | a dark funnel of five triangles behind each, from a rim just inside the skin to the car's middle. The originals have `fai` for this |
| a slot across the nose between bumper and apron | one shared front corner |
| roof wing, its feet, lamp pod, fog lamps, the tail's underside behind the wheels: faces on one side only | the missing side |
| far level: the side pictures ended above the box's lower edge | a closed box with shared corners, and pictures that are solid down to its edge |
| thin cracks in bent four-cornered faces | `pack.py` keeps the first corner when it turns a face round, so the game folds it as `model.py` meant |

Left, no more than the originals have: thin crescents of the wheel discs from behind and from the
front.

The 1997 cars are not closed either: one sees through beside and behind their wheels, and their
pictures have transparent texels in the dark parts of the paint. The Shield has the most (up to 35 per
1000 from the side): strips of the road show through its doors.

### Wheels, arches and what was left out

* The **tyres' dirt is paint**, as on the 1997 cars: two fixed pictures (normal, turning fast), the
  same by day and night, following neither the ground nor the race. In the ring of 0.74-0.95 of
  the picture's half width the originals have a brightness spread of 20-25 (fast: 15-17) and 85-97
  (51-68) colours; the Stratos had 8.7 (8.4) and 25 (24), an even grey, and has 24.6 (18.1) and 58 (39).
  Its own dust, patches and worn lettering are drawn in `textures.py` (`sidewall`), and the fast picture is
  the same wheel smeared. No key-colour texel lies inside it.
* The **tread has a picture** (`tread`, 64 x 32, normal and fast), which no 1997 car has: their
  barrels are flat (41, 44, 41). Blocks of dark rubber, brown dust in the grooves, at the edges the
  sidewall's colour. It covers half a turn, four of the barrel's eight sides, in 63 steps: its last
  column is its first again, so it closes without a seam (opaque pictures are clamped, not
  repeated). The front tyre takes 0.225 / 0.310 of its width, so the blocks are as large as at
  the rear.
  Against strobing the rows of blocks have uneven lengths (6, 7 or 8 steps): turned by one block
  the picture resembles itself by 0.26, at any other angle by 0.38 at the most (the spokes of
  the 1997 wheels: 0.35-0.77). Just below the switch a wheel turns 29 degrees from frame to frame
  at 60 pictures a second. The fast picture is the first smeared over 60 % of its length; the
  grooves round the tyre remain as bands.
* The wheels' closed inner side and the **mud flaps** have pictures too (in `bits`). Straight behind
  the car, from F3 and F4, the tail hides the tyres, and the flaps are all that shows in their
  place; they were plain black. The 1997 cars' flaps carry lettering as well.
* The **top step of the arches' cut-out** (one line of texels) is body paint: over the tyre it
  looked like a slot. With the wheels at rest, hanging, or steered nothing of them covers the
  body. On a hard bump (wheels 10 cm up) the tyre's top comes out over the arch, as it does on the
  1997 cars.
* **No door mirrors**: none of the 1997 cars has any.

### Menu pictures

`cars/tools/pictures.py` draws them, each car's `sprites.py` calls it. All of it was measured on the
game's own five cars (2026-12-26):

* **The game stretches its pictures too.** When it loads an `.SPR` it makes every picture 1.2 times
  higher (1.2 h + 0.4999 rows), and it puts it at line 1.2 y + 0.499. A picture is therefore stored
  as the model is, without the 1.2, and with the wheels lowered by `part_matrix`: on the screen
  they are round.
* **The list's pictures were drawn from one camera**: 45 degrees round to the front of the car's right
  side, 11 degrees up, 2440 units away, aimed at (0, 170, 0). Found by fitting the 1997 models to
  their own pictures, position, size and camera free. One by one: 135, 138, 135, 135 and 127
  degrees round from the tail (the Shield's fits worst), 11, 9, 11, 11 and 13 up. The best common
  camera is the one above. The game's pictures are 3-7 % lower than their models give from there; that
  is not copied, it would make the wheels oval. They are 137-142 pixels wide and 57-64 high.
* **The windows in them** are nearly black to grey, without a tint (darkest tenth 8, middle 70,
  lightest tenth 148 of 255), not the light glass of the models' textures; `car_picture` gives
  ours the same.
* **The plates' letters** are Arial Black leaning one pixel in three, but for the names' S
  (slanting, pointed ends) and t (flat on top); `letters` draws those two, and an s to go with
  them. The name's capitals are 30 pixels high, its baseline on row 37, its left end at 9-11; a
  long name is set narrower (Skendell 0.81, Shield 0.86, Motrail 0.93 of the font's width). Speed
  and unit are 15.7 high on row 30, the drive's letter 21 on row 32.5. The name's shadow, fitted
  to all five plates at once, has two parts: 0.55 dark, 4.75 pixels to the right and 2.6 below,
  soft over 1.8, and 0.30 dark, wide (7.4) round the letters. The drive letter's is hard, 2 each
  way. The gold letters have a dark brown edge, a pixel wide, on the right. The gold loses 28 of
  blue in 100 pixels to the right and 19 from the top of a letter to its foot. The Impreza's name
  stands two rows higher, for the p.

### In the game: options "Lancia Stratos" and "Subaru Impreza"

F12 > Gameplay (`gameplay.stratos`, `gameplay.impreza`), on by default, read at the start, each
for itself. They are **extra cars**: the Stratos is number 5 (`auto6`), the Impreza number 6
(`auto7`), whatever the other option is, because records and replays hold the number. No original
car gives up its place. `extracars.rs` puts them into the game (all patches and hooks for both: two
hooks cannot share an address); `stratos.rs` and `impreza.rs` hold what is a car's own.

| | Stratos | Impreza | both |
|---|---|---|---|
| cars the menus load | 6 | 7 | 7 |
| rows of the list (five are seen at a time) | 6 | 6 | 7 |
| the garage's shadow table (143a5c) | 143a54 | 143a4c | 143a4c |
| added to MENUH.SPR; the list's arrows | 8Ah-8Dh; 8Eh, 8Fh | 8Ah-8Dh; 8Eh, 8Fh | 8Ah-8Dh, 8Eh-91h; 92h, 93h |
| added to GAMEH.SPR | 35h, 36h | 35h, 36h | 35h, 36h; 37h, 38h |

* `CARS102`, `CARS112`, `GRAF2` and `GAME2.DAT` are served from memory: the disc's own bytes
  with the new entries after them (`sr_disc::dat::with_entries`, `vfs::set_extended_files`).
  In the two sprite files the new pictures follow the old ones (MENUH.SPR: picture, grey, plate
  in the disc's unit, small car; GAMEH.SPR: small car, marker). The list's two arrows are last
  (`cars/arrows.spr`).
* 13 operands and 13 hooks make the menus' loops of five loops of six or seven (the tables in
  `extracars.rs`, each with its reason). In the garage the Stratos stands behind the Shield, at
  (-521, 8, 3400), the Impreza in front of it, at (-521, 8, 230).
* **The list scrolls** (`List` in `extracars.rs`). It keeps the places of the game's five rows (44h, 40h
  apart: 77 lines of the screen, for pictures of 68-77 lines), and moves only when the chosen car
  would be outside, by 10h a frame. Above and below, a gold arrow says that there is more. One
  hook at the head of the drawing loop (476fe) gives each row its number, height (esi) and
  pictures (the loop counts them by itself, in [esp+180h] and, for the "?", in ebp). The title is
  drawn after the list and covers the row that leaves. Until 2026-12-26 all six or seven rows stood
  closer together, 67 or 59 lines apart: the cars overlapped, because the 1.2 of the pictures had
  been left out of the sum.
* The menus load `auto1`, `auto2`, ... in order (4ac5a; a missing file ends the program) and step
  through the scene table one entry a car (46f27, 4727f). So with the Impreza alone the Stratos's
  files are served and loaded too, and it is passed over like the locked Shield: in the list
  (without a gap), in the garage and with the keys.
* Parameters: for the Stratos row 5 as the studio left it, a rear-wheel-drive car of 196 km/h;
  for the Impreza a row of our own (section 6), 190 km/h, written when the game has read its
  table (36e8a). Engine sound: samples 5 and 1Eh, 6 and 1Fh, which no other car uses. Number 6's
  are Screamer 2's `M_MONTER.RAW` and `T_MONTER.RAW`, deeper than the others.
* The computer drives them too: with an extra car on, every car of a race is a different one
  (`opponents.rs`). The program has set up the race's records (3c131-3c7ae, the demo race
  43151-431ab), and each car of the computer's that came before in them makes room for the Stratos, the
  Impreza or, in split screen, one of the first four that nobody has. What people chose stays, and
  so does the Shield, which is never added. Which cars follow from the player's, and from the league
  or the track, so a driver keeps one through a championship. With one extra car on, one car
  may still come twice. Races over a link are left as they are.
* What a computer's driver needs is not by car number: the driving (27700, 28bb7) uses the car's own copy
  of its parameter row (38856) and the rows of the chosen skill. By number there are only the
  parameters, the files, the engine sound (a sample of its own for 5 and 6, played on the voice of the
  car's place in the race) and the pictures of the menus and results.
* The chosen car in `CHOICE.DAT` is never number 5 or 6: car 0 is saved in their place, and within
  a session the choice is put back after loading. Switching an option off, or playing the
  original game with the same files, is safe. The choice is therefore forgotten when the program ends.
* Records and replays do keep the numbers, and the records are in `CHOICE.DAT` too. With a car's
  option off, guards (always installed, without effect on the numbers 0-4) show the Shield's small
  picture for such a record and drive such a replay with the Shield. The original game has no
  guards: for such a record it draws the sprite that comes next, the start countdown's "3" and "2"
  (GAMEH.SPR 2Fh, 30h) or the gold arrows (MENUH.SPR 88h, 89h), and a replay asks it for
  `AUTO6` or `AUTO7`, which it does not have.
* The Shield stands in from the track loader's entry on (37c00; the cars are set up at 379e4), so
  F12 > Race conditions looks for the lamps of the car that is driven.
* Playing over a link, both sides would need the car.
* Before anything is changed, every place is compared with the original bytes; on any
  difference the option stays off with a line in the log. If only the Impreza's part does not
  fit, the Stratos still works.

Tests: `cargo test -p sr-runtime extracars`; against the real disc (reads it, opens no window):
`SR_TEST_DISC=<image or folder> cargo test -p sr-runtime --lib -- --ignored with_the_disc`, two
tests, for every combination of the options, on the Italian and the English disc:

* every place holds the expected bytes, all original archive entries stay the same, only row 6 of
  the parameters changes, and every place in the program that draws a small car has its guard;
* the program's own loops run piece by piece with everything installed (`extracars/game_loops.rs`):
  loading and releasing, the list and its keys, the turntable, the plates, the garage, the race's
  cars, the six pages with small cars, the marker; and an executable that differs in one byte;
* the program's own drawing code places every part of every car (from 300 random places of car,
  camera and wheels) where this version's renderer does, the round wheels among them.

## 8. Not seen yet

The Stratos has been driven once, on the Rally Japan track. Of the rest nothing is reported yet, and the closed
model has only been seen in our own pictures. The Impreza has not been in the running game at all, nor
have the round wheels (section 4). To look at:

0. the closed model from the chase view, and the wheel openings on bumps and with the wheels turned;
1. the arcade list scrolling, with six and with seven cars, its arrows, and the new pictures and
   plates (all of it has been computed and drawn with the game's own numbers, not seen running);
2. the garage: the cars' places (the Impreza's between the Shield and the front wall), the camera
   around them, the way left and right past a locked Shield;
3. the drive: rear-wheel drive with row 5's grip (0.80, the lowest) was never balanced for
   this game; another row of numbers is an easy change;
4. a race in the last championship, with six different cars;
5. the small pictures in the results and the records;
6. the headlight beams at night on a hilly road;
7. how the Impreza drives (its parameters are chosen by comparison only), and its engine sound,
   Screamer 2's deep samples 6 and 1Fh;
8. day, night and fog switched during a race with the Impreza;
9. the round wheels while they turn and steer, in this version's renderer and in the original one.
