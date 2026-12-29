# Track data used by the car physics

What the race simulation of `STRT3FX.EXE` (Italian 3dfx build) reads from a track's files to
decide where a car can drive: ground, walls, road kinds, road direction. Written for the Maya
-> track generator, which has to write these fields so that the original code (loaders,
physics, AI, cameras) works on a new track. Link addresses as in `docs/re/strt3fx.md`; grid,
cell and object layouts in `docs/re/native/world.md`.

Each statement is marked:

* **verified**: read in the disassembly *and* seen at runtime or in an experiment with
  modified track files (below, "Experiments");
* **data**: true of all seven original tracks (offline check of the files);
* **code only**: read in the disassembly, not exercised.

Car record = `1296c8 + n * CC8h` (`strt3fx.md`). All runtime numbers: Rally China (`MAP3`),
deterministic, autopilot, default car.

## Summary

| Data | Where | Read by | Decides |
|---|---|---|---|
| list 0 objects (track sections) | cell +00h / +14h | `32a70` -> `32b08` | ground height, slope, road kind, and "is this point on the track" |
| their model's level-0 slot-0 part: radius, centre, vertex list, order 0, count +14h | `MAPnH.UNR` | `32b08`, `4f958`, `4fb80`, `4fc10`, `4feea` | the collision polygons |
| object +3Ch | list 0 objects | `4fc10` / `4feea` -> wheel +5Ch | road kind of every polygon of the object |
| cell +0Ch records (1Ch bytes): wall lines | `MAPnH.MMP` | `33b6c` mode 1 <- `33150` | where a car point that left the polygons is pushed back to |
| cell +08h records (12 bytes): road direction | `MAPnH.MMP` | `33b6c` mode 0 <- `2aab8`, `390c0` | car +4C4h every step; the cars' start heading and grid |
| ROAD KINDS rows | `MAPnDAT.DTR` | loader `37cf8` | grip, unevenness, smoke, sounds per kind id |
| `opp` spline node 0 | `MAPnOPP.SPL` | `38f87` | where the starting grid is placed |

* There is no other collision: list 1 objects (scenery, trees, houses, banks) are never
  tested (code only: the only readers of the grid `[123720]` in the game code are `32aad` and
  `33b9f`; the engine's are the drawing).
* The track's border is **implicit**: a car point that is not over any list-0 polygon
  triggers the wall code; the cell +0Ch records only say where to push it (verified: without
  them the car leaves the road, "Experiments" E3; a hole in the polygons acts as a barrier,
  E4).
* No height is ever "void": where none of the four wheels finds a polygon, the wheels keep
  their last ground heights (verified, E3).

## The four car points

The physics tests four points per car: car `+514h + 0Ch k` (k = 0..3), floats x, y, z (the
wheel contact points; China's default car: 840 units between front and rear, 462 across;
runtime). Both the ground and the wall test convert x and z to integers by truncation
(`553ac`: `frndint` with rounding control "chop", then `fistp`) into `[12eb50]` (x) and
`[12eb58]` (z) (code only).

Order in a race step (`34e62..34f9b`, code only): for every car `2a5a0` (motion; at its end
`2aab8` reads the road direction), then for every car `266b8` = `33150` (walls) + `32c9c`
(ground), then for every car `2aad8` (wheels and suspension, `2ae44`), then the car-car
collision `303f4`, which may run `266b8` again for all cars. Verified: the ground heights
stored by `32c9c` match the points as peeked after the step (below).

## Ground

### Query `32a70(mode)` (code only, results verified)

Input: `[12eb50]` x, `[12eb58]` z; `mode` 1 = "is any polygon under the point" (`4fb80`),
0 = "height" (`4f958`). Clears `[502a4]`. Returns 1 at the **first** hit:

1. **Cells**, in this order (table `122e80`, 9 entries of 12 bytes: dx at +0, dz at +8): own
   cell, then (col, row) offsets (+1, 0), (-1, 0), (0, +1), (0, -1), (+1, +1), (-1, -1),
   (+1, -1), (-1, +1). A row or cell pointer of -1 is skipped. There is no bound check on the
   index: row or column -1 / 256 reads outside the tables.
2. **Objects** of the cell's list 0 only (`[cell] .. + 40h * [cell+14h]`), in list order
   (`32b08`). Model = `[[147390] + 4 * obj+0]`, part = model + `[model+18h]` (level 0, slot
   0; other slots and levels are never used).
3. **Bounding test**: `(dz - cz)^2 + (dx - cx)^2 <= r^2` with `dx = x - obj.x`, `dz = z -
   obj.z` (world axes, *not* rotated), `r` = part +0 (dword), `cx`, `cz` = part +4, +8
   (int16; +6 is y), 32-bit `imul`.
4. **Query point in model space**: angle `a = obj+18h * pi / 1024` (`fild` of the whole
   dword; constants `120b1c` = 1/1024, `120b20` = pi); `210e0` rotates and truncates:
   `u = trunc(dx cos a + dz sin a)`, `w = trunc(dz cos a - dx sin a)`; the point tested is
   `(u + obj.x, w + obj.z)` against vertices `model vertex + object position` (no rotation of
   the vertices; obj +14h and +1Ch are not read). Inverse of the renderer's placement with
   angles (0, a1, 0) (`world.md`).
5. **Five tries**: the object's polygons are tested with the point, then with the point
   moved by (+4, +4), (+8, +8), (+12, +12), (+16, +16) (model space; `32bbd`). The first try
   that hits ends the search.
6. **Polygons**: `[part+14h]` entries of the **order 0** list `part + [part+28h]`, unsigned
   words (`movzx`) = polygon offset from the part; no end marker is read. Vertex list =
   model + `[part+1Ch]`. Polygon +06h = vertex count: 4 -> quad (`4fc10`), anything else ->
   triangle of its first three vertices (`4feea`). Polygon +08h, +0Ah, +0Ch (+0Eh) =
   unsigned byte offsets of the vertices in the vertex list (x, y, z int16). The polygon's
   stored normal (+14h..+1Ch) and material are not read. While a polygon is tested, `[502f8]`
   = obj +3Ch.

### Point in polygon (`4fc10`, `4feea`; code only, results verified)

* Bounding box of the polygon's 3 or 4 vertices, inclusive on all sides.
* Edge function, for consecutive vertices a -> b: `e(a, b) = (b.z - a.z)(x - a.x) + (a.x -
  b.x)(z - a.z)` (32-bit). Inside the triangle when `e >= 0` for its three edges, so a point on
  an edge or vertex counts.
* Triangle: (v0, v1, v2) -> result 1. Quad: (v0, v1, v2) -> 1, else (v0, v2, v3) -> 2 (the
  diagonal v0-v2, the same split as the renderer's fans).
* **Winding**: only triangles with `((v1 - v0) x (v2 - v0)).y = (v1.z - v0.z)(v2.x - v0.x) -
  (v1.x - v0.x)(v2.z - v0.z) > 0` can contain a point. Example accepted: v0 = (0, 0, 0), v1 =
  (0, 0, 1000), v2 = (1000, 0, 0) (x, y, z). Data: every order-0 triangle of every list-0 part
  of all seven tracks has this winding except 8 slivers on MAP1 / MAP4.

### Height and normal (`4f958`; verified)

For the hit triangle (t0, t1, t2) = (v0, v1, v2) or (v0, v2, v3), all integer, 32-bit
wrapping:

```
a = t0 - t1,  b = t0 - t2                      (vertices in world: model vertex + object position)
N = (a.y b.z - a.z b.y,  a.z b.x - a.x b.z,  a.x b.y - a.y b.x)      -> [502b8..502c0]
if N.y == 0: next polygon
height = t1.y + trunc( -(N.x (x - t1.x) + N.z (z - t1.z)) / N.y )    (cdq; idiv)   -> [502a4]
```

`32b08` then rotates N back by `-a` into world axes (`[502ac]` x, `[502b0]` y, `[502b4]` z).
`32c9c` stores per wheel (wheel = car `+574h + 70h k`): `+08h` = 1, `+44h` = height (int),
`+5Ch` = `[502f8]` (the object's +3Ch), `+64h..+6Ch` = N as floats.

Verified: 783 of 788 wheel samples (frames 1600-1700, 2000-2050, 2400-2450, run `kind1`)
equal this formula evaluated offline on the track files at the peeked wheel points (height
and normal bit-exact); the 5 others are one step where the wall code moved the car in the
same step (-17 units = the push times the slope) and one off by 1 unit.

Range: the numerator is exactly `N.y * (height - t1.y)` (the plane equation), so it fits
when `|N.y| * (height span of the triangle) < 2^31` (beyond it the wheel's height jumps by
multiples of `2^32 / |N.y|` and the suspension throws the car into the air: Rally Japan's
tunnel, December 2026; the port calculates it in 64 bits, `crates/sr-runtime/src/roadheight.rs`,
so there the limit is gone), `|N.y|` = twice the triangle's area
seen from above. Data: largest product 1.6e9 (MAP1), China 5.0e8.

### Overlaps

The first hit in the order above wins, whatever the car's height: own cell before
neighbours, list order, the five tries, order-0 order (code only). A bridge or overpass
over a drivable surface is therefore impossible in the 1997 game (the port supports them on
new tracks: `docs/06-track-editor.md`, "Bridges"). Data: no original track has two list-0
surfaces over one point (sampled every 256 units; only shared edges overlap).

### Wheels without ground (`32c9c`)

Count the wheels with a hit (`3312c`):

* 4: done.
* 1 or 2: the others get `+08h` = 1 and `+44h` = trunc(mean of the found heights)
  (`32d5c`). Verified (hole run: two wheels off, heights 0 and 17 -> 8 for the other two).
* 3: the fourth height is extrapolated on the plane of the three (`32dba..33123`; code only).
* 0: nothing is written: `+08h` = 0 and `+44h` keeps the previous value. The suspension
  (`2ae44`, `2b1cc`: `+08h` = 0 -> bump 0) then works against those stale heights, so the
  car rides on an invisible plane at its last ground height; it never falls. Verified: E3,
  the car off every polygon for 75 steps at y = 108.

The road kind `+5Ch` is updated only for wheels with a hit (code only).

## Walls: cell +0Ch records

### Layout (1Ch bytes; data, use verified)

| Offset | Type | Content | Used |
|---|---|---|---|
| +00h | float | `phi`: direction of the segment, `phi = atan2(B.x - A.x, B.z - A.z)`, in [0, 2 pi) | yes |
| +04h, +08h | i32 | M = midpoint of A and B (x, z), rounded | yes: nearest-record search and the wall line |
| +0Ch, +10h | i32 | A (x, z) | **no** (E5: zeroed on every record, identical race) |
| +14h, +18h | i32 | B (x, z) | **no** |

* Data: M = (A + B) / 2 within 0.5 and `(sin phi, cos phi) = (B - A) / |B - A|` within 1e-6 on
  every record of the seven tracks. Every record is stored in the cell that contains M.
* The records form polylines along both sides of the road (consecutive records share A / B):
  China 656 records, 3 open chains (326 and 328, one per side, and 2); other tracks 1 to 27
  chains. The order of records does not matter to the code.
* Segment length 462-7051 units (China, mean 3843): chords of the curved road edge. At M the
  polygons' edge lies within -250 .. +200 units of the line (China).

### Algorithm (`33150`, the routine at `3314c`'s tail)

1. Clear car `+150h`. For each point k: `32a70(1)`; car `+170h + 20h k` = 1 when no polygon
   is under it; any such point sets `+150h` = 1 (verified: the flag at every wall contact of
   the lap). None -> done (`33b5c`).
2. For each such point (k ascending): `33b6c(1)` finds the record with the **nearest M**
   (squared distance in 32 bits, strictly smaller wins) among the +0Ch records of the 3 x 3
   cells around the point (rows ascending, then columns; no bound check), pointer in
   `[12eb5c]`. Then (`3323d..332af`):
   ```
   theta = normalize(pi - phi)            (25280: into (-pi, pi])
   n = (cos theta, sin theta) = (-cos phi, sin phi)      unit normal of the line A-B
   d = P - M;  u = trunc(d . n);  v = trunc(dz cos theta - dx sin theta)
   push = rotate_back(u := 2, v) - d  ~=  (2 - u) n      (210e0 twice, truncating)
   ```
   stored at `+174h + 20h k` (x), `+17Ch + 20h k` (z), theta at `+180h + 20h k`. The point is
   moved onto the infinite line through M parallel to A-B, 2 units on the n side, from either
   side. If `33b6c` finds no record the point's push fields are **not** written (stale
   values from an earlier step are used).
3. The off point with the largest `|push.x| + |push.z|` (ties: the later k) gives car
   `+154h`, `+15Ch` (push) and `+160h` (theta).
4. **Cancel test** (`3334c..33456`), only if at least one point is on a polygon: with the
   first such point P_on and `b = M - P_on` (M of the record in `[12eb5c]`, i.e. found for
   the *last* off point), the directions of `push` and `b` are compared (`atan` of each,
   quadrant-corrected, `25280`); if they differ by less than 90 degrees, `+150h` = 0 and
   nothing else happens. Effect: an off point that is still on the road side of the wall line
   is ignored while another wheel stands on the polygons (a hole, or polygons that end before
   the line); a point beyond the line is pushed. The test does not depend on which way the
   record's normal points.
5. **Response** (`33458..33b5c`, code only): body position `+4D8h += push.x`, `+4E0h +=
   push.z` (integers; y untouched); `+160h` turned by pi when more than 90 degrees from the
   heading `+4E8h`; then heading, speed and angular speed changes using `+160h`, the road
   direction `+4C4h`, the direction factor `+1F0h`, M and the car's y; damage `29378` and
   the `HIT` / `CRASH` sounds from the impact strength `[ebp+72h]`.

Verified (control run `ctl`, contacts at frames 1960-1971): every contact used the record
whose theta the game stored (`+160h` = theta - pi = -1.9326), and the push recomputed offline
from the peeked point minus the push equals the game's exactly in 2 of 5 contacts ((10, 30),
(3, 4)); in the other 3 the point also moved later in the same step, so its position at the
test is not observable from frame peeks.

### Orientation of the records

Which side n points to only decides on which side of the line (+-2 units) the pushed point
ends; the cancel test and the response do not depend on it (code only). Data (n compared
with the direction to the nearest road point): China 654 of 656 toward the road; MAP4 all
739 away from it; MAP5, 6, 7 toward it on one side of the road, away on the other; MAP1, 2
mixed. Both orientations are in use.

## Road direction: cell +08h records

### Layout (12 bytes; data, use verified)

| Offset | Type | Content |
|---|---|---|
| +00h | float | road direction `psi` in [0, 2 pi): forward = (sin psi, -cos psi) in (x, z) |
| +04h, +08h | i32 | point (x, z) |

* The heading convention is the car's (`+4E8h`): verified at runtime (velocity direction
  atan2(vx, -vz) equals the heading and the road direction within a few hundredths of a
  radian while driving, base run frames 1600-2650). Data: on all seven tracks the direction
  to the next point ahead agrees with psi (median error 0.012-0.026 rad, max 0.13).
* Points lie along the road about 700 units apart (China: 1761 points, nearest neighbour
  336-1685); every point is stored in its own cell (data). Only psi is used; the point's
  coordinates only select the nearest (`[12eb64]` / `[12eb68]` are written, never read).

### Reader `33b6c(0)` and users

Nearest point (same 3 x 3 search as the walls) -> `[12eb60]` = psi, plus pi when `[1436fc]`
bit 3 is set (a reverse mode no menu was seen to set; code only), minus 2 pi when >= 2 pi.
**If no point is found `[12eb60]` keeps its previous value** (from whatever car or object was
queried last).

| User | What |
|---|---|
| `2aab8` (every step, every car) | car `+4C4h` = road direction at the body position (`+4D8h`, `+4E0h`). Read by the wall response (`336c2`, `33787`, `337b5`), the right-way factor `+1F0h` (`2ad60`: ramps to +1 while the heading is within 90 degrees of the road direction, to -1 otherwise), the AI's signed distance from its line (`26338` -> `+4C0h`) and `27611` |
| `390c0` (race start) | at the `opp` spline's node 0 (`38f87..39025`): `+4C4h` = `+4E8h` (heading) = psi; the grid slots are then offset from node 0 by the heading (`39182..392eb`) |

Verified (E6, all +08h counts set to 0): the heading at the start was 0 instead of 4.734
(`[12eb60]` never written), the grid was placed rotated (car 0 at (-15209, 45982) instead
of (-6221, 38187)), and the car started sliding before turning onto the road.

## Road kinds

* Object +3Ch = road kind **id** of every polygon of that object (not per polygon):
  `[502f8]` -> wheel `+5Ch` (`32d43`). Verified (E1: every list-0 +3Ch set to 1 -> all 800
  wheel samples read 1, where the unmodified race reads 0, 1 and 2).
* Loader `37ce4..37d27`: the six ROAD KINDS rows of `MAPnDAT.DTR` (24h bytes each at
  `136558`: id, slick, rain, snow grip (floats), unevenness, smoke, dispersion, rolling
  sound, skid sound) are copied whole to `12eb70 + 24h * id`; rows with id -1 are skipped.
  The table has room for ids 0..63 (`12eb70..12f46f`; `12f470` is the next variable). So
  `12eb74 + 24h * id` = slick grip (`rumble.md`). Verified with `SR_PEEK` (frame 1600:
  `12eb70` = 0, 0.9, 1.3, 1.4, 1, 6, 63, 4, 3 = China's `Ghiaia` row, id 0; `12eb94` = id 1).
* Ids are the DTR's own numbers, not row indices: MAP1 uses 3, 8, 23, 36; MAP2 0, 8, 39;
  MAP6 11, 14, 17 (data). An object id without a DTR row reads an unwritten entry (zero
  grip; not tested whether it is cleared between races).
* Unevenness (`+10h` of the row) selects the bump mask `[122e4c + 4 s]` (`2b1ef`): s = 0..5
  -> 0, 0Fh, 1Fh, 3Fh, 7Fh, 3 (MAP7's `Terra` uses 5); higher values read an unrelated table.
* Unused by the physics: object +04h (bit 0 cleared by the drawing's cell walk), +20h, part
  +18h flags (0x200 on every list-0 part), the polygons' normals and materials (code only).

## Other track data read during a race

* `MAPnOPP.SPL` node 0: start grid position (above); the AI's line and the progress / laps
  (`strt3fx.md`, "Splines", "Car record progress fields").
* Obstacles (code only): only when the DTR's `OSTACLES` list names models (`[136a10] > 0`,
  `39835`) the `ost` spline is loaded; its nodes place physical objects (table `136a14`,
  3Ch bytes, count `[1390fc]`) that are dropped on the ground (`39a25`: `32a70(0)`), oriented
  by the road direction (`39a35`), bounce off the walls (`35704`: `32a70(1)`, `33b6c(1)`) and
  collide with cars (`33d50`). All seven tracks have an empty `OSTACLES` list (data) and
  `[1390fc]` = 0 in the race (runtime).
* No respawn: no routine puts a car back on the road during a race (`strt3fx.md`, "Car
  placement").
* Detail: the race reads `MAPnH.*` or `MAPnL.*` (`strt3fx.md`, "Detail level"; the runtime
  forces H). Data: the +08h and +0Ch records are identical in H and L on all seven tracks;
  list 0 is identical in H and L on 4 of 7.

## What a generated track needs

Per list-0 object (one drivable section):

| Field | Value |
|---|---|
| object +00h | model index |
| +04h | 1 (as every original list-0 object) |
| +08h..+10h | position (i32); the cell that stores the object must be within one cell of every polygon point of it (data: always the origin's cell, no vertex outside the 3 x 3) |
| +14h, +18h, +1Ch | 0, 0, 0 (data: all originals). Collision uses only +18h, the renderer all three: a0 / a2 other than 0 draw the section tilted but collide flat; a1 other than 0 is consistent only with part centre x = z = 0 |
| +20h | -1 |
| +24h..+3Bh | 0 |
| +3Ch | road kind id (0..63, with a DTR row) |

Per list-0 model: one part (slot 0) at level 0 (data: all originals have 1 part, all three
levels, zero part placement; the collision ignores the part placement, so it must be zero);
part +0 radius >= the largest distance in x-z of any vertex from (cx, cz), < 46341 (r^2 in 32
bits; data: originals are up to 1 unit short, the truncated distance; the nudged tries are
made only for points that passed this test); +4..+8 centre (0, y, 0 recommended); +14h = number of collision polygons = length of
order 0; order 0 = every ground polygon (data: order 0 = the union of the 16 orders on every
list-0 part); polygon offsets < 65536 from the part, vertex offsets < 65536 in the vertex
list.

Polygons: triangles or quads (planar or split v0-v2), winding as above, no two list-0
surfaces over one point, no gaps (T-junction cracks wider than the 16-unit nudge in +x+z
count as holes), `|N.y| * height span < 2^31` per triangle (originals: edges up to 2769
units, 1700 typical).

Coverage and walls (the border):

* The list-0 polygons must cover everything inside the walls without holes: a hole stops
  the car and throws it toward the nearest wall line (E4).
* Wall lines (+0Ch records) along the whole edge of the coverage, best exactly on it with
  the polygons reaching at least 2-3 units past the line (the pushed point lands 2 units on
  the n side, n toward the road recommended). Polygons ending before the line leave a strip
  without ground; polygons beyond it make the car jump back to the line by that distance.
* Keep segments short enough (originals <= 7051, about the road width) that, for every point
  a wheel can reach just outside the edge, the nearest midpoint within its 3 x 3 cells
  belongs to the wall being crossed, and never to the other side or another stretch of road
  passing nearby; the line is infinite.
* Every cell a car point can be in must have a wall record and a road point within its
  3 x 3 cells (data: true on all originals except 4 + 11 list-0 cells of MAP1 / MAP2 without
  a road point), otherwise stale pushes / directions are used.

Road points (+08h records): about every 700 units along the road, psi = travel direction in
the heading convention (`psi = atan2(dx, -dz) mod 2 pi`), stored in their own cell; one near
`opp` node 0 gives the start heading.

Grid: positions within the 256 x 256 cells with one cell of margin (the 3 x 3 walks read
index -1 / 256 unchecked): coordinates in about -1 040 000 .. +1 040 000.

## Experiments

Archive `GFX\MAP32.DAT` rewritten uncompressed with a modified `MAP3H.MMP`
(`work/agents/track-physics/mod.py`) into a data folder's overlay
(`work/agents/track-physics-<name>/C/SR/GFX/MAP32.DAT`); runs `run.sh` (deterministic,
autopilot, key script `12:ENTER,...,32:ENTER`, China), `SR_PEEK` on the car record every
step; logs `work/agents/track-physics/<name>.log`, peek lists `peek_*.txt`, parser `peek.py`,
offline re-implementation of the queries `game.py`.

| Run | Change | Result |
|---|---|---|
| `ctl` | archive rewritten, nothing changed | same race as the original archive; wall contacts at 1960-1971 |
| E1 `kind1` | every list-0 +3Ch = 1 | every wheel +5Ch = 1 (800 samples); heights bit-exact with `game.py` (783 / 788) |
| E3 `nowalls` | every cell +20h = 0 | at the first contact (1969) the car leaves the polygons, stops (speed 101 -> 1), drives on at y = 108 constant; off every polygon in 106 of 129 samples after 1969 (control: never) |
| E4 `hole` | cell (132, 124) list 0 count = 0 (a 9000-unit gap across the start straight) | the car cannot enter the gap: stuck at x = -24 500 for 90 steps, pushes of up to 2800 units toward the wall lines, cancelled while rear wheels are on the polygons |
| E5 `wallab0` | every wall record's A and B = 0 | identical to `ctl` in all 184 sampled steps (endpoints unused) |
| E6 `nopts` | every cell +1Ch = 0 | start heading 0, grid rotated, `[12eb60]` stays 0 |

## Corrections for other documents

* `strt3fx.md` ("The leader's sector times"): the road kinds table is `12eb70 + 24h * id`
  (ids 0..63, the DTR row copied whole, `+0` = id); rows with id -1 are not stored, and
  `12eb48..12eb6f` are the collision queries' variables (`[12eb48]` / `[12eb4c]` row and cell
  slots, `[12eb50]` / `[12eb54]` / `[12eb58]` query point, `[12eb5c]` wall record,
  `[12eb60..12eb68]` road direction and point, `[12eb6c]` road point record), not "kind -1".
* `rumble.md`: car `+514h..+543h` are the four wheel contact points (12 bytes each); `+52Ch`
  is point 2, not a separate car position.
* `world.md` "Unknowns": cell +08h = road direction points, +0Ch = wall lines, object +3Ch =
  road kind id (this document).

## Open questions

* The wall response (`33458..33b5c`): its exact velocity and heading changes were not
  derived (they depend only on M, theta, `+4C4h` and the car).
* `[1436fc]` bit 3 (road directions turned by pi): what sets it.
* Whether the road kinds table is cleared between races (an id without a DTR row).
* Ground with a1 != 0 (rotated list-0 objects) and the 3-wheel plane extrapolation were not
  exercised.
* Start grid offsets (`39182..392eb`, constants `120ffc`, `121000`, `121008`, `12100c`, slot
  `[1435dc + ...]`) were not derived.
