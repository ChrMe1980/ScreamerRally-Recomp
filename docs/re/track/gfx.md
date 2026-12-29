# Track graphics files: write specification (3dfx build)

What a generator must write so that `STRT3FX.EXE` (Italian 3dfx build, link addresses as in
`docs/re/strt3fx.md`) loads and races a new track from `GFX\MAPn2.DAT` and
`GFX\ENVPn?2.DAT`. Read-level layouts are in `docs/re/native/world.md`, `polygons.md` and
`textures.md`; this document adds the loaders' rules, every field a writer must fill, the
limits, and the compatibility experiments.

**Verified** = read in the disassembly *and* confirmed at run time (I/O log, regenerated
files raced with identical frames, memory peek); **code only** = disassembly only.

Reference writer (Python 3, no dependencies): `work/agents/track-gfx/srgfx.py`
(`write_archive`, `write_mmp`, `write_unr` / `write_model`, `write_mlb`, `write_hic`, with
the matching parsers; `make_part` / `make_model` / `make_object` fill the derived fields
the way the 1997 files do: on 400 China parts they reproduce radius (+-1), flags (all) and
normals (99.5 %, the rest non-planar quads)); experiments:
`work/agents/track-gfx/make_exp.py`, `rt_test.py`.

## Summary for the generator

* **Entries the 3dfx build reads** from `GFX\MAPn2.DAT` (n = track index + 1): `MAPn.HIC`,
  `MAPn.MLB`, `MAPn0.BCK`, `MAPnH.UNR`, `MAPnH.MMP`, `MISC.HIC`, `MISC.MLB`, `ASMOKE.3DX`,
  `A2SMOKE.3DX`, `AZTRI.3DX`, `AZ1TRI.3DX`, `ASHADOW.3DX`; `MAPn1.BCK` for night; `MAPnL.*`
  only at detail BASSO (never in the port). **Never read**: `DEPTH1.DPT`, `DEPTH2.DPT`,
  `MAPn.WLB` (verified: I/O log, and an archive without them raced identically). From
  `GFX\ENVPn02.DAT` (day) / `ENVPn12.DAT` (night): `ENV.HIC`, `ENV.MLB`.
* Every file is loaded as one block and only **offsets** are relocated: any layout, order
  and padding works as long as the offsets are right (verified: regenerated MMP / UNR / 3DX /
  MLB / HIC with a different layout, and with models, materials and palettes in reverse
  order, gave byte-identical frames).
* Archives can be **uncompressed** (flags 0): verified identical.
* Hard rules found on the way (each explained below): visibility lists sorted ascending;
  no zero placement offset; polygons at positive int16 offsets after their part; order 0
  of a drivable part lists all its polygons; frame lists before the first texel; texture
  rows 256 bytes apart, width <= 256; power-of-two sizes 4..256 avoid resampling; aspect
  <= 8:1; colour key = palette entry 0; cell headers and rows never shared; the cell
  +08h / +0Ch blocks are required (removing them broke the race).

## Files, loaders and conditions

The track loader `37c00` (from `37602`; detail `[1435c8]`, condition `[1435c4]`, track
`[1435c0]`) and the race loader `37af7`:

| Entry | Loader | When | Notes |
|---|---|---|---|
| `MAPn.HIC`, `MAPn.MLB` | `53fda("mapn", 1 or 9, -1 or track)` at 37f43 -> `54a1d`, `cc714`, `ccae4` | always | flags 9 / scale factor `[123750 + 4 track]` only in the "16 Mb version" (`[13151c]` = 1, 3458f); the port runs the "enhanced" one: factor 1.0 |
| `MAPn0.BCK` / `MAPn1.BCK` | `53fda("mapn" + (cond & 1), 2)` at 37f77 -> `53f38` | always | missing set = fatal "Unknown error in Engine interface" (`52e58`, strt3fx.md) |
| `MAPnH.UNR` / `MAPnL.UNR` | `5340e("mapnH"/"mapnL")` 37fad -> `5343f` | always | `L` when `[1435c8]` = 0 (37f7c); the runtime forces 2 (`lod.rs`) |
| `MAPnH.MMP` / `MAPnL.MMP` | `5340e` -> `535ee`, `53659` | always | same variant rule |
| `depth1.dpt` / `depth2.dpt` | `546bf(.., "depthN.dpt")` 37fdf / 38012 / 38040 | never reads | `546bf` only sets the tint colours `[173fa8..173fb0]`; the 3dfx fog is a table built by `5527a` |
| `MISC.HIC`, `MISC.MLB` | `53fda("misc", 1)` 3808c | detail 2 here, else by the car loader | `ASMOKE` / `A2SMOKE` / `ASHADOW` / `AZTRI` / `AZ1TRI` use its materials |
| `*.3DX` | `20395` ("%s.3DX", from the scene table's names) | race load | one model each, material base = MISC |
| `ENV.HIC`, `ENV.MLB` of `envp<n><cond&1>2.dat` | `53fda("env", 4)` at 37b57 | race load | material 0 = the reflection map `[aa6a8]` |

Verified with `SR_IOLOG` (China, deterministic race; `work/agents/track-gfx/iomap.py` maps the
reads to entries): MAP3.HIC, MAP3.MLB (twice: size pass and conversion), MAP30.BCK,
MAP3H.UNR, MAP3H.MMP, MISC.HIC, MISC.MLB (twice), the five 3DX; ENVP302 and, through the
runtime's condition preload (`crate::conditions`), ENVP312 and MAP31.BCK. No DPT, WLB or
`L` entry was read. Stadium's `MAP72.DAT` has no WLB and no `MAP71.BCK`.

Entry names come from `map%c` with track index + '1' (`map3` = China): a new track
replacing slot n keeps the names `MAPn*`. `L` files: write a copy of `H` (Stadium does;
China's `L` drops 43 cells / 149 objects of scenery).

## Archives (`.DAT`)

Reader `52ec9` / `52f21` / `5315e` (verified; `crates/sr-disc/src/dat.rs`):

```
data blobs (any order, any alignment, from offset 0)
directory: 32-byte records
  +00 name[16]   each byte XOR 3Ah up to and including the NUL; bytes after it free (files: 0)
  +10 offset     +14 stored size     +18 size     +1C flags (0 plain, 2 LZW)
  an empty record (first name byte 3Ah, i.e. NUL) ends the directory
last dword: directory size in bytes (records including the empty one)
```

* The reader seeks to `end - 4 - dirsize` and reads records until the name matches
  (case-insensitive, `55365`) or an empty name. **The empty record is required** (without
  it a missing name reads past the directory). **Names <= 15 characters**: the in-place
  XOR loop (`52f7d`) runs until it produces a 0 byte, past the 16 bytes if there is none,
  into the offset field.
* Flags: bit 1 (2) LZW, bit 0 (1) "text": with flag 1 text reads use a buffer that only
  exists with flag 2 too. Write **flags 0** (stored = size). Reads are clamped to
  `offset + size` (`5315e`).
* Verified: China's `MAP32.DAT` repacked with all 18 entries uncompressed (20.6 MB) races
  identically (experiment A).

## MMP (the grid)

Loader `535ee` (verified): the entry is read whole into one block (`530cc`, "ALFILE", size
+ 4); `[123720]` = block; `53659` relocates.

### Relocation (`53659`, verified)

```
for r in 0..255: row = [block + 4r]; if row != -1: row += block
    for c in 0..255: cell = [row + 4c]; if cell != -1: cell += block
        for k in 0..4: if [cell + 4k] != 0: [cell + 4k] += block
```

So: the **row table at file offset 0** (256 dwords), every other offset relative to the file
start, `-1` = no row / no cell, `0` = no block. A row or cell header referenced twice would
be relocated twice: **never share rows or cell headers**; blocks hold no pointers and may
be shared (not tried). Alignment: none needed (the writer keeps 4).

### Cell header (28h bytes)

| Off | Content | Can be 0 |
|---|---|---|
| +00 | list 0 (drivable sections, 40h per object) | pointer: the files always set it (to the next byte when empty); the drawing reads it without a null test (7a6f6), only with count > 0 |
| +04 | list 1 (other objects) | the files always set it; the drawing skips the list when the pointer is 0 (7a691, 7a77f) |
| +08 | records of 12 bytes (meaning: other agent) | 0 when the count is 0 |
| +0C | records of 1Ch bytes (meaning: other agent) | 0 when the count is 0 |
| +10 | visible cells, dwords (row << 16) + col | 0 when the count is 0 |
| +14, +18, +1C, +20, +24 | counts of the five blocks | |

* The 1997 files: row table; then per row (ascending) its 400h-byte cell table followed by
  its cells (ascending column), each header followed by its blocks in the order +00, +04,
  +08, +0C, +10, no holes. `write_mmp(.., 'original')` reproduces all fourteen original MMP
  files byte for byte except Canada's two (one cell has a visibility pointer with count 0).
* **The +08h / +0Ch blocks are needed**: with both emptied (experiment D) the player's car
  started sideways below the road at frame 1500 (89-93 % of every frame different). Their
  meaning belongs to the physics / track-data agents.
* **Visibility list (+10h / +24h)**: `7a2e4` takes the camera cell's list only if the count
  is > 0 (7a319: `jle` = no list -> every cell of the frustum box, `7a640`); the pointer is
  not tested. `7a52c` walks the list **as a merge with the box's rows**: it advances the list
  while an entry's row is below the current box row and takes entries of that row whose
  column lies in the box. **Entries must be sorted ascending** (`row << 16 | col`); an
  unsorted list silently skips cells (code only; all 3 304 lists of the fourteen 1997 MMP
  files are sorted and include their own cell). Entries may name rows or cells that do not
  exist (skipped: 7a5af, 7a76f).
  **Lists are optional**: Stadium has none (every frame takes the frustum box; verified on
  the original data, the race works).
* The grid index of a coordinate: `(c + 100000h) >> 13` (rows z, columns x); no bound check
  anywhere (7a2e4, 32a70): **the world, the cars and the cameras must stay within
  -1 048 576 .. 1 048 575 on x and z** (the 1997 tracks use rows 104-145, columns 105-153).

### Object (40h bytes, in lists 0 and 1)

| Off | Content (writer value) | Readers |
|---|---|---|
| +00 | model index into the model table | drawing 8253f, physics 32b56 |
| +04 | flags: list 0 = 1, list 1 = 0 in every file; bit 15 = billboard (code only, none on any track); bit 0 is cleared by the cell collection (7a6a5), its reader unknown | 8254f |
| +08, +0C, +10 | position x, y (up), z | drawing, culling, physics |
| +14, +18, +1C | angles a0, a1 (heading), a2, 11 bits | drawing (all three); the physics rotates by +18h only (32be2): **drivable objects must use heading only** |
| +20 | -1 (texture animation follows the global clock `[1473a0]`); >= 0: phase << 2 | 824bf |
| +24 .. +38 | 0 (run-time state of scene instances) | |
| +3C | list 0: 0 / 1 / 2, list 1: 0..57 on China | physics 4fc1a -> `[502f8]` -> contact +5Ch (surface kind: physics agent); drawing: mode-5 frame phase `[7bb98]` |

Object origins must lie in the cell that holds them (true for every 1997 object; the
collection is by cell). An object is collected only while its origin is within `|far| +
8192` of the camera (`82fa4` patches `(far - 2000h)^2 / 8` into 7a6e0 / 7a744 / 7a7ca /
7a82e; `far` = TRACK_DATA `[136520]`, x 0.8 below detail 2, x 3 by the runtime's default
draw distance, clamped to 150 000).

## UNR (track models) and 3DX (one model)

### UNR file (loader `5343f`, verified)

```
+0  data size  (exactly the bytes after the offset table; the loader reads this many)
+4  count
+8  offsets[count]   model offsets, relative to the data start (file offset 8 + 4 count)
    data             the models
```

The loader allocates `count * 4 + 3ECh` for the model table ("OBJ_LST": room for 250
appended models: the 3DX files, the cars, the runtime's night cars), adds the data block's
address to each offset, writes -1 after the last and sets every model's +B4h to the track
library's MATERIALS block `[14739c]`. Nothing inside a model is relocated: every internal
reference is an offset (from the model or from the part). A 3DX file is one model with
offsets from the file start (loader 203ec: the whole entry, +B4h = the current library:
MISC).

### Model header (C8h bytes)

| Off | Content (writer value) | Readers |
|---|---|---|
| +00 | bounding radius around the model origin, >= every vertex's distance (files: the largest vertex distance, rounded, +-1) | object cull 82130 (view z - radius) |
| +04, +08, +0C | 0 (all files) | none found; a zero placement offset would read them as angles |
| +10 | animation frames, -1 = none (every file) | 8258b (frame data, code only) |
| +14 | part count (slots 0 .. count-1; <= 13) | 8256d |
| +18 + 34h L + 4 i | part data of slot i at level L (0..2), offset from the model, 0 = none | 827f8 (level 0: placement, LOD centre), 82a04 / 828c4 (level choice), physics 32b5b (slot 0 level 0) |
| +B4 | 0 in the file (the loader writes the material base) | 82567 |
| +B8, +BC, +C0 | 0, -1, 0 (all files) | none found |
| +C4 | sort bias (dword; the engine subtracts its low word from the object's sort key) | 8225b |

Every 1997 world model has exactly one part (slot 0), present at all three levels (290 on
China share one part data between levels). The runtime draws the highest level present;
the original picks by distance; a generator can point all three levels at one part.

### Part data (78h bytes)

| Off | Content | Notes |
|---|---|---|
| +00 | radius around the centre, >= every vertex's distance | near-plane path choice 7ad27, physics 32bad |
| +04 | centre x, y, z (int16) | 0 in every file; LOD distance 82a15, physics 32b8b |
| +0A | 0 (padding) | |
| +0C | placement record offset from the model | **must not be 0** (0 reads the model header: position (-1, 1, C8h)); read from the level-0 part only; the files point every level at the same record |
| +10 | vertex count | files: equal to the list's length (all 4 187 parts) |
| +14 | polygon count | **the physics walks order 0 for this many entries without a terminator test (4fba3)**: for drivable parts order 0 must list every polygon (true for the 4 615 models of list-0 objects on the seven tracks) |
| +18 | flags: 200h opaque materials present, 800h keyed materials present (A00h both), 2000h reflection coordinates (`bb380`, needs +20h) | only 2000h is read (7acd4); write 200h / 800h as the files do |
| +1C | vertex list offset (model): int16 x, y, z per vertex, then 7FFFh 7FFFh 7FFFh (files: + 8 zero bytes) | the transform stops at x = 7FFFh (7aa00) |
| +20 | normal list offset (model) or -1: {count, 3 floats per vertex} | -1 in every track part; only with flag 2000h |
| +24 | texture coordinates offset (model): per vertex u, v, w int16 (w = 0), 1/256 of the texture; files: then FFFFh x 3 | same index as the vertex |
| +28 + 4 k | order k (k = 0..15), offset from the **part** (dword, signed) | 81eac |
| +68 | name, 16 bytes, NUL-terminated (<= 15 chars) | first char `Z`: 2000h farther for the LOD (82ab5); `i` / `x` for instanced objects (828c4) |

**Polygon orders.** `81eac` picks order k from the camera position in model space: k = 8
if y < 0, plus one of 8 sectors of 45 degrees in x / z (sign of x, sign of z, |x| vs |z|): sector 0
begins at +z and they follow each other towards +x (for a car: from straight behind it round
its left side).
An order is a list of int16 polygon offsets **from the part data**, ended by a value <= 0
(files: FFFFh). So **polygon records must lie at +1 .. +7FFFh after their part** (the files
put them right after it, 24h apart, plus one zero 24h record). Each listed polygon gets the
back-face test `(v0 - camera) . n >= 0` (7adb3); the list's order is the drawing order
inside the part (no depth buffer in 1997). The files' orders differ per sector in 1 680
of China's 4 187 parts (per-sector precomputed culling and order, world.md); the
converter's rule was not analysed.
*All polygons in every order* (experiment C): the race is identical, frames differ in
0-0.44 % of their pixels (Glide path, depth buffer on): crossed keyed tree quads and a
coplanar road strip drawn in another order. Acceptable; better: put coplanar overlays after
their base, and keep the files' per-sector order if the generator can sort.

### Polygon record (24h bytes)

| Off | Content |
|---|---|
| +00 | u16, 0 in 99 % of records (not read) |
| +02 | flat colour RGB565 (material type 80h / 90h only) |
| +04 | material offset (int16) = 20h x directory index of the **track** library (0 .. 1023) |
| +06 | vertex count, 3 or 4 |
| +08 | vertex offsets (u16, 6 x index), n + 1 entries: **the loop is closed** (entry n = entry 0); a triangle's +10h = 0. The list builder reads +08..+0E for triangles too (7aeb5..) |
| +12 | 0 |
| +14 | face normal, 3 x i32, Q14 (length 16384), pointing **away from** the visible side |
| +20 | near-test margin d (i32), see below |

* World objects are never back-face culled on screen (`[aa6b4]` = 0 at 82aa8): the normal
  test is their only culling, so a zero normal makes a polygon double-sided (code only).
  Visible side: front faces clockwise on screen (polygons.md).
* **+20h** (code + peek): used only when the part's sphere crosses the near plane (7ae87):
  a vertex counts as inside when `z - d < 0` and `|x| <= T[z - d] + d` (likewise |y|); if
  no vertex is inside the polygon is dropped. `T` (aa3a4, filled at run time, peeked) is
  the view's half width at depth `-k`: `T[-k] = 0.6328 (128 + k)`, valid for k <= 39 145
  (below 84000h lies code). So d must be at least the polygon's size (else large polygons
  crossing the view vanish near the camera) and `2 x part radius + d` must stay under
  39 000. Files: d >= the polygon's diameter almost always (ratio 0.6-4.5), 17 % exactly
  2 x part radius. Writer: `d = 2 x part radius`, parts with radius <= 9 000.

### Placement record (28h bytes at model + part +0Ch)

`+00` 1 (all files), `+04 / +08 / +0C` angles, `+10 / +14 / +18` position (part in model
space), `+1C..+27` 0. Read by 827d8 (angles and position). Animated models (model +10h >=
0) keep 30h-byte frames from +1Ch (code only, none on any track).

## MLB (material library) and HIC (palettes)

### HIC (loader `54a1d`, verified)

```
+0  size of the palette data (bytes)        +4  material count (stored to [1479c0], never read)
+8  palettes, 256 x RGB565 each (200h bytes)
```

Read into a 200h-aligned buffer ("HI PAL"); a material's +10h is a byte offset into the
palette data (files: multiples of 200h; any palette can be shared by any number of
materials).

### MLB layout

```
directory: 20h-byte entries from offset 0, ended by an entry whose dwords +00..+0C are 0
frame lists
texels: 8-bit palette indices, a texture's row y at (its offset + 256 y)
```

| Directory | Content |
|---|---|
| +00 | type (below) |
| +04 | frame list offset (file), 0 = no texture (type 80h) |
| +08, +0C | width, height of the source texels (overwritten with the converted size) |
| +10 | palette offset in the HIC data |
| +14..+1F | 0 |

Frame list: `{count, unused dword (files 0..255; write 0), texel offsets[count]}`; the
offsets are file offsets of the texels' first row, any byte alignment (China's are odd).

Loading (`53fda` -> `cc714` size pass, `ccae4` conversion; verified by the experiments):

* The whole file is read; the **header** = everything before the smallest texel offset of
  any frame list, rounded up to 32, is copied to the "MATERIALS" block, and the converted
  textures follow it. So **all frame lists must lie before the first texel byte**; entries
  after the terminator are ignored.
* Per frame-list entry: texels copied row by row (`w` bytes, rows 256 apart: **w <= 256**,
  `w x h <= 128 KB`), resampled nearest-neighbour (`db470`; identity when the size is
  already a power of two) to `p2(w) x p2(h)` with `p2`: >= E0h -> 256, >= 70h -> 128,
  >= 38h -> 64, >= 1Ah -> 32, >= 0Ch -> 16, >= 6 -> 8, else 4 (times the factor 1.0); a
  16:1 result has its long side halved once; anything beyond 16:1 gives an invalid aspect
  (table 123930 / 12390c read out of range): **keep 4..256 power-of-two sizes, aspect <= 8:1**.
  The files use sizes like 254 x 254 (-> 256), 100 x 40 (-> 64 x 32) and UV 0..254.
* Entries of one frame list with the same texel offset share one texture record; other
  lists never do (cc9f7). The frame list entries become record ids.
* Records: global table `1479d4`, BF8h (3 064) entries ("Superato limite texture cache").
* Formats and colour key (record +14h = palette entry 0 through the tables 12378c / 12380c):

| Type | Polygon mode | Converted to | Index 0 / key |
|---|---|---|---|
| 10h | 0 opaque | P8 (> 1024 texels: texels + 1 KB palette) or RGB565 | none |
| 40h | 1 colour-keyed | P8 / RGB565 likewise | key = colour of palette entry 0; any texel with that colour is transparent (P8: entry 0 is expanded by the table, the others by shifting, so other black entries also match a black key); RGB565 (<= 32 x 32) with green 6-bit value 40 never matches (table quirk) |
| 20h, 00h, 140h, 150h | 0 | RGB565 | |
| 30h, 50h-70h | 1 | RGB565 | key = palette entry 0 |
| E0h | 3 keyed, dst = src + dst x src (code only) | RGB565 | key = palette entry 0 |
| 100h | 6 alpha blend | ARGB4444: index 0 transparent, indices >= F0h alpha 6/15, others opaque | |
| 120h | 7 decal | ARGB4444, special ranges (textures.md; colours from TRACK_DATA) | |
| A0h, B0h, 160h-1F0h | 5 reflection | RGB565 | the polygon draws ENV material 0 instead; needs part flag 2000h and a normal list (code only for world parts) |
| C0h, D0h | 4 (= mode 0 in the builder, code only) | RGB565 | |
| 80h, 90h | 2 flat colour (polygon +02h) | no texture (frame list 0) | |

  Only the exact types 10h / 40h get P8, E0h keeps index 0, 100h / 120h become ARGB4444;
  every other value (e.g. 110h, 130h: modes 6 / 7) converts to plain RGB565.

  Track polygons in the 1997 files: 10h (133 materials on China) and 40h (60). Water in
  1997 is opaque 10h geometry plus reflection cards drawn by sort order (`water.md`).
* **Animated textures**: frame = `count x p >> 14`; world objects have +20h = -1, so p =
  `[1473a0] & 3FFFh`, `[1473a0]` = 65535 x phase, phase += 0.3 per simulated second
  (4f8a0): one cycle of the frame list every 0.83 simulated seconds (China's flags: 10
  frames). Frame list counts up to 512 (the converter's stack copy, cc995).

### Textures in TMU memory (code `cb6af` .. `cbf90`; textures.md)

* No mipmaps: one level per record (small LOD = large LOD); bilinear; clamp (wrap for mode 5
  and the sky).
* The manager downloads a record when first bound into a ring from `[173f80] + 20000h`
  (after the sky) to `grTexMaxAddress` (4 MB in the runtime, 2 MB on a 1997 Voodoo); when
  the ring is full it wraps and evicts. Exceeding memory is slow on hardware, harmless in
  the port. **Slot limit**: the slot table holds 400h entries (171814 + 8 n); on the path
  that appends without a wrap the 1024th download aborts ("Aumentare MAXCACHE", cbf69);
  the wrap path (cbdfc..cbeee) stores at the slot index without that check (code only).
  Keep the track's texture records well under 1024 minus the other libraries (MISC 12,
  four cars about 100, ENV 1-3): **<= 900**. China: 213 records, 3.45 MB converted.

## BCK (sky)

`53f38` reads up to 40000h bytes; `543bf..5447b` keeps the low word of each of 65 536
dwords: the file is a **512 x 256 RGB565 picture of which only the even columns are used**
(a 256 x 256 texture, row 0 at the top). Downloaded once to `[173f80]` (GrTexInfo 173fd4:
LOD 256, aspect 1:1, RGB565), drawn wrapped: 256 texels = 1024 heading units = 180
degrees, so the picture repeats twice around the horizon and must tile left-right.
Row 255 lies on the horizon (polygons.md, "Sky"). Write 262 144 bytes.

## ENVPn02.DAT / ENVPn12.DAT (reflection map)

Archive with `ENV.HIC` (one palette, HIC count 1) and `ENV.MLB` (one material, type A0h,
128 x 128, 1-3 frames chosen per car by instance +3Ch, `count x phase >> 16`). Every
`envp*.dat` / `envm12.dat` in `GFX` has this form. Loaded with kind 4 (`[aa6a8]`); used by every mode-5
polygon (car windows). A generator can copy another track's. Both are required for the
condition the race uses (the night one only if night is offered).

The file of the 3dfx build ends in 2 (`ENVPn01` / `n11` are the software build's). `ENV.MLB`
is 33 612, 67 152 or 100 692 bytes for 1, 2 or 3 pictures: the material (10h: type, frame
list offset, width, height; +10h palette offset in the HIC), the frame list `{count, 0,
texel offset per picture}`, then the pictures, 128 rows of 128 indices **256 bytes apart**
(the other 128 bytes of each row hold left-over data that is not part of the picture). `ENV.HIC` (520 bytes): `{200h,
1}` and 256 RGB565 colours shared by all the pictures.

**Which way up**: the glass shows it as a view from above (`docs/re/native/polygons.md`,
"Mode 5"): across the picture is across the road (the middle column is straight up, the left
and right edges the horizon beside the car), up and down is along the road, and the car's
motion slides it along that way. Seen from behind, a car's rear window covers columns 40-88,
its side windows 100-112 (or 16-28). Both directions repeat.

What they show (`n` the track, all seven; mean colour of the first picture):

| File | Pictures | What |
|---|---|---|
| `ENVP102` | 1 | grey storm clouds (122, 129, 127) |
| `ENVP202`, `302`, `402`, `502`, `602` | 1 (602: 2) | the same blue sky with white clouds (139, 173, 188) |
| `ENVP112`, `312`, `412`, `512`, `612` | 1, 3, 2, 1, 2 | the same dark greenish clouds (76, 90, 85) |
| `ENVP212` | 1 | dark blue with white lamp glows (63, 76, 91) |
| `ENVP702`, `712` (Stadium) | 2 | grey streaks of light; the second cyan neon streaks (the same by day and night) |
| `ENVM12` (menus) | 1 | black with white spots |

The second and third pictures: Arizona (602) brown rock (78, 73, 67), by night (612) a dark
wall with four white lamps in two rows, by turns left and right; China by night (312) a dark wall with two
streaks of lamps, and a dark brick wall; 412 dark walls with big white lamps. **Only
Arizona's are ever shown** (the road kind that asks for them, 11, is on no other track:
`docs/re/native/dynamics.md`, "Reflections"); the others are leftovers, seemingly of tunnels
that lost their own picture.

A built track's are made by `sr_track::reflection`: the template's file as it is, or the
scene's own pictures and, with a tunnel, the tunnel's as the second one
(`docs/06-track-editor.md`, "Tunnels").

## MISC.MLB / MISC.HIC / the 3DX models

Smoke, dust and shadows: MISC holds 2 x 8 x 8 (10h) and three 120h textures; the 3DX
models reference its materials by offset (AZ1TRI 0, AZTRI 20h, ASMOKE 40h, ASHADOW 60h,
A2SMOKE 80h): **copy MISC and the five 3DX together from one 1997 track** (identical
layouts on all seven). Their colours are baked at load from TRACK_DATA (`545d5`).

## DPT and WLB

Not read by the 3dfx build (`546bf` ignores its file name; no `.WLB` name in the
executable): omit them. (196 608-byte DPTs and the WLB belong to the software build's
`MAPn1.DAT` lineage.)

## Limits

| Limit | Value | Where | Original maximum (7 tracks) |
|---|---|---|---|
| world extent (x, z) | -1 048 576 .. 1 048 575 (256 x 256 cells of 8192) | grid index, no checks | rows 104-145 |
| cells | 65 536 (memory only) | | 730 (Arizona) |
| objects per cell | memory only | | 21 |
| objects collected per frame | 1 600 original, 12 800 runtime | 57d90 (enlarged 8x by `widescreen.rs`) | |
| objects after the sphere cull | 640 original, 5 120 runtime | 5af90 | |
| object draw distance | origin within abs(far) + 8192 | 82fa4 | |
| models | UNR count + 250 appended | 5343f table | 1 735 |
| parts per model | 13 slots x 3 levels | | 1 |
| vertices per part | <= 1 000 (screen positions 6ed94 + 6 n run into 7050c) | 7aa00 | 134 |
| polygons per part | <= 999 kept per frame (list 67088..68fc8, 8 bytes each) | 7ac50 | 98 |
| polygon vertices | 3 or 4 | set-ups | |
| vertex index in a polygon | u16 offsets (10 922), engine 1 000 | | |
| polygon offset from its part | +1 .. +7FFFh | int16 orders | |
| part radius / near margin | `2 radius + d < 39 000` | table aa3a4 | radius 12 978 |
| distance of a part from the camera | about 122 000 (Q14 product overflow at long draw distances) | 79638, world.md | |
| materials addressed by polygons | 1 024 (int16 offset / 20h) | | 255 |
| texture size | 4..256 per side, power of two, aspect <= 8:1; source width <= 256, w x h <= 128 KB | ccae4 | |
| frames per frame list | 512 | cc995 | 128 (cars) |
| texture records | BF8h (3 064) all libraries; keep the track <= 900 (TMU slots) | cd0c5, cbf69 | 255 |
| library slots | 32 | 540fb "Aumentare MAXMTRALLOC" | |
| archive entry name | 15 characters | 52f7d | |

## Compatibility experiments

Deterministic China races (`SR_DETERMINISTIC=1 SR_AUTOPILOT=1 SR_INTERP_STEPS=1`, the game's
Glide path `SR_NATIVE=0`, keys `12:ENTER,16:ENTER,20:ENTER,24:ENTER,28:ENTER,32:ENTER,36:F2,46:M`,
62 s, screenshots `SR_SHOT=<dir>,@1500+...+2400`, 10 race frames with the mirror on);
the modified `MAP32.DAT` laid over the CD through `<data>\C\SR\GFX\MAP32.DAT`; scripts
`work/agents/track-gfx/{make_exp.py, run_set.ps1, pngcmp.py}`, runs in
`work/agents/track-gfx/runs/`. Without `SR_INTERP_STEPS=1` the presented frames are
interpolated by real time and two runs of the same data differ (first attempt: 4-80 % of
the pixels), so frame comparisons need it.

| Run | Archive | Result |
|---|---|---|
| base2 | original (repeat) | 10 / 10 frames byte-identical to base: the method is deterministic |
| A | all 18 entries repacked uncompressed (flags 0) | 10 / 10 identical |
| B | regenerated by `srgfx`: MMP ('shuffled': cells in reverse order, headers first, blocks reversed and padded, rows at the end), UNR and 3DX ('shuffled': lists and placements first, parts reversed, padding, shared orders), MLB re-packed from the parsed texels (shelf packing, new offsets), HIC rewritten; no DPT, WLB or `L` entries; directory in reverse order | 10 / 10 identical; also with the native renderer (`SR_NATIVE=1`): 10 / 10 identical to its own base |
| C | as B, every order = all polygons in index order | race identical; frames differ in 0 to 0.44 % of the pixels (draw order inside parts, see "Polygon orders") |
| D | original, cell +08h / +0Ch blocks removed | broken: the car starts misplaced below the road (89-93 % of every frame differs) |
| E | models, materials and palettes in reverse order, every reference remapped (object model indices, polygon material offsets, material palette offsets), texels repacked one texture per row band | 10 / 10 identical |

Offline (`rt_test.py`, all seven tracks): every MMP, UNR, 3DX, MLB and HIC parses and
re-writes in both layouts to structurally equal data; MMP 'original' is byte-identical
(12 of 14 files; Canada's differ by one empty visibility pointer); HIC byte-identical.

## What the loaders silently depend on

* Archive: the empty terminating record; names <= 15 characters; flags not 1 alone.
* MMP: row table at offset 0; -1 for missing rows / cells (0 would be relocated); 0 for
  missing blocks; no shared rows or cell headers; sorted visibility lists; coordinates in
  range; the +08h / +0Ch blocks present for the track's cells.
* UNR: the data size field exact (the loader reads that many bytes); offsets relative to
  the data start; non-zero placement offset; positive int16 polygon offsets; closed
  vertex loops; the vertex terminator; order 0 complete with the count at +14h for
  drivable parts; radii that enclose the vertices (culling, near-plane path); a sane +20h.
* MLB: the 16-byte zero terminator; frame lists before the first texel; rows 256 apart;
  frame count >= 1 for any material a polygon uses (a 0-count list reads entry 0 anyway);
  power-of-two sizes for exact texels; palette 0 colour unique for keyed types.
* The order of loading: the UNR's material base is the MLB loaded just before it, the 3DX
  models' is MISC; MISC must match the 3DX.

## Open questions

* Meaning of the cell +08h / +0Ch records and of object +3Ch (physics / track-data agents);
  object +04h bit 0's reader.
* Polygon +20h's exact derivation in the 1997 converter (a margin of at least the polygon's
  diameter; 17 % equal 2 x part radius). The original data read the table out of range for
  parts of radius > ~9 700 near the camera (harmless garbage decisions?) - not measured.
* Modes 3 (E0h), 5 (A0h with flag 2000h) and 6 (100h) on world parts, flag-8000h billboard
  world objects and animated models (+10h >= 0): code only, none in the 1997 tracks.
* The unsorted-visibility-list behaviour and a zero polygon normal (double-sided) were read
  in the code, not run.
* MAPn1.DAT (software build) and the DPT / WLB formats were not studied (not used by the
  3dfx build).
