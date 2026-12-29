# The track data archive `DATA\MAPn.DAT`: AI line, pace notes, crowds, TV cameras, grid

What the game reads from `DATA\MAPn.DAT` (n = track + 1, files `map%c`) and how the start
grid, the start/finish line, laps and splits follow from it, written for a generator of new
tracks. Link addresses as in `docs/re/strt3fx.md` (`work/game_dis.txt`). Related: the world
files and the road-direction / wall records of the MMP grid in `docs/re/track/gfx.md` and
`docs/re/track/physics.md`, the load order in `docs/re/track/loading.md`.

**Verified** = run in the game (deterministic China arcade race, `SR_AUTOPILOT=1`, memory read
with `SR_PEEK`, modified archives in the data folder's `C\SR\DATA` overlay; runs and scripts in
`work/agents/track-data/`, list at the end). **Code** = from the disassembly only.

## The archive

| Entry | Format | Loader | Needed | Purpose |
|---|---|---|---|---|
| `NEW.SR` | anything (0 bytes on the CD) | `371f8` at every race start: `37567..37598` opens it | **yes**: missing = "Invalid track data", exit status 255 (verified) | marks a track archive; content never read |
| `MAPnDAT.DTR` | text, **flags 3** | `39e80` x 3 from `37c00` | **yes** (missing: error and exit, code) | far distance, colours, tyre pressures, road kinds, obstacle models, animations |
| `MAPnOPP.SPL` | GAMESPLINE | `3ab00` at `37dd9` -> `[139700]`, count `[139704]` | **yes** (no spline: null pointer at `38f87`, code) | the AI line = progress, laps, splits, positions, grid base |
| `MAPnDIR.SPL` | GAMESPLINE | `3ab00` at `37f14` -> `[1396fc]` | **yes** (read every frame by `4b3e0`; missing leaves the pointer stale, code) | pace notes (arrows) |
| `MAPnOST.SPL` | GAMESPLINE | `3ab00` at `37ed3`, **only when OSTACLES has rows** | no (MAP2/5/7 have none; MAP1/3/4/6's are never loaded) | obstacle positions |
| `MAPn.PTH` | paths | `39b6c` at `37d88`, **only when ANIMATIONS has rows** | only with animations: missing = "File mapN.pth not present in main file.", exit 254 (verified) | animation / crowd-sound positions |
| `CAMERASn.MCM` | camera records | `251dc` at `3765b`, `37689` (views 0 and 1) | **yes**: missing = "File camerasN.mcm not present", exit 254 (verified); 0 records allowed | TV cameras (attract demo, replays) |

* Archive layout as in `docs/re/english.md` (`52ec9` / `52f21`): entries, then 32-byte
  directory records {name XOR 3Ah up to and including its NUL (later bytes free), offset,
  stored size, size, flags}, **a terminating record whose first byte is 3Ah** (XOR = empty
  name; `52f21` loops until a match or an empty name, so a lookup of a missing name without
  it runs past the directory), then the directory's size (dword). Names are matched without
  case (`55365`). Any entry order.
* **Text entries must have flags 3** (2 = LZW, 1 = unpacked whole into a buffer when opened,
  `52fc9..53083`). Verified: flags 0 -> the DTR is read through `fopen(.., "rt")` reopened at
  the file's start and line reads keep the `\n`, so no section is found: far distance 0, all
  road kinds 0 (no grip), no animations, no crash; flags 1 -> crash in the token reader
  (`5327d`, null buffer). Flags 2 alone reopens the file too (code). A literal-only LZW stream
  is accepted: clear code, every byte as a 9-bit code, a clear code every 200 codes (so the
  width never grows), end code 101h (`work/agents/track-data/bin/mkdat.py`; verified: the
  race is bit-identical to the CD's).
* **Binary entries (SPL, PTH, MCM) stored, flags 0** (`rb`; `3ab00` seeks inside the entry
  (`531c9`), which the on-the-fly LZW path cannot follow; code).
* Reads are clamped to the entry (`5315e`): reading past its end returns 0 / short counts.

## `MAPnDAT.DTR`: syntax

`39e80(archive, entry, section, dest, stride, record_bytes)` (stack args: stride, then bytes
per record) opens the entry anew for each section:

1. **Section search**: whole lines (`5322e` mode 1: up to LF, CR dropped) compared with the
   section name without case (`55365`). The line must be exactly the name: no leading or
   trailing blanks. Sections in any order; a missing section = 0 records. (Verified:
   `track_data` in lower case and LF-only line ends work.)
2. **Values**: tokens separated by space, tab or LF (CR dropped), until a token `END_LIST`
   (any case) or the end. A token that is exactly `*` skips the rest of its line (comment).
   Any other token is a value only if its first character is lower-case `d` (int, `atoi`
   `b9b74`), `f` (float, `atof` `b9d28`), `x` (hex, `sscanf("%x")`) or `s` (string, copied
   verbatim into a 12-byte field: at most 11 characters); every other token is ignored, so
   **comment lines must start with `*` followed by a blank**: in `*text di campo` the word
   `di` would be read as `d` = 0.
3. Values are stored one after the other (d / f / x = 4 bytes, s = 0Ch). When the bytes
   written reach `record_bytes` exactly a record is complete: count + 1, the next value goes
   to the next record (`dest + count * stride`). A record left incomplete at `END_LIST` is
   not counted but its values are written. **No bound check** on the count.
4. The last token before the end of the entry must be followed by a separator (a token cut
   by the end is returned as end of file, `53245`). Keep lines under 256 characters (the
   token buffer is on the stack, no length check, `39e83`).

| Section | dest | stride / record bytes | count -> | Max |
|---|---|---|---|---|
| `TRACK_DATA` | `136520` | 110h / 110h (68 values) | ignored (`37c77`) | **exactly 68 values**: a 69th starts writing at `136630` (the animation switch) and beyond |
| `OSTACLES` | `138f94` | 24h / 24h | `[136a10]` | 10 rows (`138f94 + 10 * 24h` = `1390fc`, the obstacle count) |
| `ANIMATIONS` | `13910c` | 4Ch / 28h | `[139108]` | 20 rows (`13910c + 20 * 4Ch` = `1396fc`; the runtime part of a 21st row would overwrite `[139704]..` and the car name table `13970c`) |

### `TRACK_DATA` (68 values, `136520..13662f`)

| Offset | Values | Used | Meaning |
|---|---|---|---|
| +00 | d | `37cb0` -> `82fa4 set_far(-D)` (x 0.8 below detail 2) | far distance, negative: `d-50000` on every track (verified: `d-40000` -> far plane 40000) |
| +04..+0C | d d d | `38163` (condition 0 only) -> `[81e1c]` as 5:6:5 | background RGB: the colour below the sky picture's horizon (night: 0, fog: view cleared with `BDF7h`) |
| +10 | d | not read by this build | "background 256 (palette entry)", for an 8-bit renderer |
| +14..+1C | d d d | `37c86` -> `545d5` -> `[173f9c]` (4:4:4) | `asmoke` RGB (dust puff tint) |
| +20..+28 | d d d | same -> `[173fa0]` | `a2smoke` RGB |
| +2C..+34 | d d d | `252f8` (car set-up at the race load, `39567`) | best tyre pressure for slick, rain, snow tyres: outside arcade the computer's cars are set to it (`2535d`); every car's grip factor (car +74h) x= 1.1 - 0.05 x abs(best - set pressure) (`253de`; code) |
| +38.. | 6 x 9 values | `37ce4..37d27` | road kinds (below) |

### Road kinds (6 rows of 9 values; row +0 = id)

`37cf8`: each row whose id is not -1 is copied whole (24h bytes) to `12eb70 + 24h * id`;
ids 0..63 (the table ends at `12f470`); rows with id -1 are skipped but must still have 9
values. The id is the road kind of a drivable world object (object +3Ch -> wheel +5Ch,
`docs/re/track/physics.md`). **Every id used by the world needs a row** (the table is never
cleared: missing ids keep zeros, i.e. no grip, or another track's values), so a track has at
most 6 road kinds. Verified on China: the table at `12eb70` holds the file's rows by id.
One id has a meaning in the code: on **11** ("Terra gola", Arizona's gorge) the cars' windows
reflect the second picture of the reflection map (`docs/re/native/dynamics.md`, "Reflections"):
give no other road that id.

| Row | Type | Use (`docs/re/rumble.md`) |
|---|---|---|
| +00 id | d | index, 0..63, or -1 = unused row |
| +04 / +08 / +0C | f | grip with slick / rain / snow tyres (0.6..2.0 on the CD) |
| +10 sconn. | d | unevenness 0..5: bump mask `122e4c[v]` = 0, 15, 31, 63, 127, 3 (`2b1f2`); also summed for the rolling noise (`2a627`) |
| +14 smoke | d | bits 0-1: puff model 0 none, 1 `asmoke`, 2 `a2smoke`, 3 none (`2dd82`); bit 2: puffs also while driving above speed 20 without sliding (`2deac`). The kind is the one under the front wheels (car +5D0h, +6B0h: wheels 0 and 2), the puff appears at the rear wheel of the same side (drawn part 1 or 3, `2de4b`; measured on China: all of 1 611 new puffs nearest to a rear wheel). `asmoke` is a cloud, `a2smoke` a handful of flying bits |
| +18 dispersion | d | random spread of the puffs, `(2v & rnd) - v` (`2ddd9`): use 2^k - 1 (15, 23, 63, 127 on the CD) |
| +1C rolling | d | 0 none, 1..6 = `TIRES1..6` (sample 12h + v, `2a9c5`) |
| +20 skid | d | 0 none, 1..4 = `SKID1..4` (sample 7 + v, `2a97a`) |

### What the wheels throw up

The two puffs of `+14 smoke`, decoded from all seven `MAPn2.DAT` and compared with the
textures of a running race (0 differing texels):

* `asmoke` (cloud): the same six frames on every track.
* `a2smoke` (bits): the model is the same everywhere, its picture is the track's own, the
  third 120h texture of `MISC.MLB` (directory entry 80h, 80 x 60 texels, 5 frames in China,
  6 elsewhere). A road kind chooses cloud or bits, never which bits.

| Track | `asmoke` | `a2smoke` | Bits | Kinds that throw bits |
|---|---|---|---|---|
| Wales | 225 225 225 | 108 106 60 | blades of grass | grass |
| Sweden | 252 252 255 | 217 222 219 | spray | snow (sliding) |
| China | 225 215 195 | 225 215 195 | stones | gravel (no grass kind) |
| Canada | 225 215 195 | 116 123 83 | Wales' blades | grass, wet grass (sliding) |
| Italy | 225 215 195 | 174 152 118 | Sweden's spray | grass |
| Arizona | 219 175 134 | 85 70 57 | clods of earth | earth |
| Stadium | 225 225 225 | 52 149 54 | Arizona's clods | none |

`sr_track::bits` reads the picture; the track editor's game gives each road kind the bits of
the original it comes from (`sr-runtime`'s `puffs`).

### `OSTACLES` (unused by every shipped track; code only)

Row = `s<model>` + 6 values (24h bytes); only the name is read (`399de`: scene instance of
that model by name, `20620`). With rows, the `ost` spline is loaded and `398b8` places one
obstacle per node of spline 0 (records of 3Ch at `136a14`, at most 100 before `138184`): node
+04 / +08 position, node +0Ch = OSTACLES row, height from the ground (`32a70`), heading from
the road direction (`33b6c`). Cars hit and push them (`33d50`, `35704`).

### `ANIMATIONS`

Row (28h bytes) = `s<name> f<speed> f<start> f<range> d<flags> d<path> d<lap> x<sound>`:

| Off | Field | Use |
|---|---|---|
| +00 | name (s, 12) | `@...` (the CD: `@folla`, "crowd"): a sound source only, no model. Other names: a scene instance of that model (`39d8a: 20620`), moved along the path (code) |
| +0C | speed (f) | seconds for the path's time 0..1: phase = (race clock `[1469d0]` - start) / speed (`35fd6`) |
| +10 | start (f) | race time when the phase is 0; flag 1: set when the player comes within range, reset after the end |
| +14 | range (f) | -1 = 52000; trigger distance (abs dx and abs dz < range, player's car) |
| +18 | flags (d) | 1 = triggered by range (restarts when done), 2 = play once (hidden after the end), 4 = keep the instance's angles (no turning along the path; also hidden at placement) (code) |
| +1C | path (d) | PTH slot 0..34 |
| +20 | lap (d) | 0 = every lap; L = only while the player's car is on lap L (`35f2a`: car +4A8h + 1) |
| +24 | sound (x) | 0 = none; else a sample id of `SOUND.DAT AMBIENT<track>.DTR` (CD: 40h `CHEER1`, 41h `CHEER2`) |
| +28.. | runtime | +28 instance, +30 / +34 / +38 position x, y, z, +48 sound on (written by the game) |

* `39d34` (at load) and `35e8c` (every race frame) run **only at detail level 2** (`39d40:
  sete; and; je` returns when the detail is *not* 2; `35e95` skips while `[136630]` = 0). The
  runtime forces detail 2, so they always run. (Correction: `strt3fx.md` "Progression and
  settings" has this the other way round.)
* `39d34` takes an `@` row's position from the first key of its path's three tracks (x =
  track 0, z = track 1, y = track 2: `39dbb..39dfb`).
* `35e8c` walks **as many rows as the PTH has records (`[139104]`)**, not `[139108]`: keep
  one PTH record per row. For an `@` row: active while the player's car is within 52000
  (abs dx and abs dz) and the lap matches; then the sound starts on voice 9 + row (`b9f04`) and
  follows the camera (`ba618`, distance 80000); out of range: stopped (`ba348`). Verified on
  China: CHEER2, CHEER2, CHEER1, CHEER1 start at the race start, the sounds of rows 0..3, the
  crowds within 52000 of the grid.
* Verified: an empty `ANIMATIONS` section and no PTH entry give a bit-identical race (no
  crowd sounds).

## GAMESPLINE files (`.SPL`)

`3ab00(map, "<map>xxx", &table)`: the file is a sequence of splines {dword node count,
dword start node, count x 38h-byte nodes}; it counts them (first pass, seeking), allocates
24h x splines (`GAMESPLINE`), then reads each: count -> entry +1Ch, the second dword -> entry
+20h, nodes -> new block at entry +0. Returns the number of splines (0, table untouched,
when the entry is missing). Every shipped file holds one spline. Only spline 0 is used by
the cars and the pace notes.

| Node off | Field | Read by | Notes |
|---|---|---|---|
| +00 | 1 | nothing found | always 1 on the CD: write 1 |
| +04, +08 | point P (x, z) | opp: node 0 only = grid base (`38f87`); dir: note position (`4b43c`); ost: obstacle position (`399fe`) | opp nodes 1..: never read (verified: moving them 3000 units changes nothing) |
| +0C | value | opp: AI speed cap (`27527`, below), also interpolated as the "y" of the line's points (`216e0` -> cursor +68h); dir: arrow code; ost: OSTACLES row | 0 on every opp |
| +10 | next node index | `216e0`, `363d4` | must be i + 1, the last 0 (the code also uses `i + 1 mod count`) |
| +14, +18 | handle A (x, z) | `216e0` | the handle on the previous node's side |
| +1C | 0 | nothing | |
| +20, +24 | handle B (x, z) | `216e0` | the handle on the next node's side |
| +28, +2C, +30 | 0 | nothing | |
| +34 | distance | written by the loader (opp, `37e21`); progress (`2644a..2649b`) | file value ignored (verified: garbage -> same race) |

Header dword 2 (entry +20h, "start node"): copied into each car's line cursor at load
(`38f93`), but the progress routine sets the cursor's node before it is used (verified: 20
instead of 0 gives a bit-identical race). Write 0.

### The curve: a uniform quadratic B-spline through the handles

`216e0` builds the control points of half `h` (cursor +0Ch) of node i's span:
h = 0: (A_i, B_i, A_i+1), h = 1: (B_i, A_i+1, B_i+1); `4f18c` evaluates
`p(t) = (1-t)^2/2 C0 + (1/2 + t - t^2) C1 + t^2/2 C2` (constants 0.5, `121bd8`). So the line
is the uniform quadratic B-spline of the polygon A_0 B_0 A_1 B_1 ...: it passes through the
midpoints (A_i + B_i) / 2 (node i, half 0, t = 0) and (B_i + A_i+1) / 2 (half 1, t = 0), with
the tangent along B_i - A_i there. **The node point P is not on the game's curve** (the CD's
P lies within 70 units of the midpoint). Verified: a car's cursor point (-24550.20, 38869.83)
at node 0, half 0, t = 0.964271 equals the formula to 0.002; China's lap measured on this
curve is 1 237 006 units, the game's lap 1 237 000 (`road.rs` samples a cubic Bezier
P_i B_i A_i+1 P_i+1 and gets 1 228 000).

### `opp`: the AI line, progress, laps, splits

* **Distances** (`37ded..37e97`, for every opp spline): a cursor steps 100 units at a time
  along the curve (`363d4`, Euler steps of arc length); when it moves into node k+1 it writes
  node k +34h = 100 x steps so far. So node k +34h = arc length from node 0 to node k+1
  rounded up to a multiple of 100, the last node's = the lap length. A span (two halves)
  shorter than one step would be crossed inside a step and keep the file's value: keep nodes
  more than ~200 units apart. Verified: 62 samples of a car's distance over a lap match the
  computed arc lengths rounded up to 100 within 100 units (mean 26).
* **Car progress** (`25668..26597`, every car every step): a hill climb on the line from the
  previous position (`25ac2..260fb`) gives pos = node + fraction (float, node units);
  crossing node 0 backwards / forwards gives a lap delta of -1 / +1 (`26064..260f4`).
  car +C8h node, +CCh t, +D0h half, +D4h / +DCh the point; **+4B8h = (laps + delta) x
  nodes + pos**; **+4BCh = node[n-1].+34 x (1 - f) + node[n].+34 x f + lap length x (laps +
  delta)** (`26405..26516`), the race order; +4C0h the lateral distance (`263f7`).
* **Start/finish line** = node 0 at its half-0 start: the point (A_0 + B_0) / 2, across the
  tangent B_0 - A_0. **Laps** (`2dad4`): +4A8h += delta; a lap counts only above the most
  reached (+4ACh). Cars on the grid start behind the line: their first projection wraps (-1),
  so the start line crossing brings them to 0 and the race is laps x full laps (verified:
  laps -1 at the grid, 0 after the line, the pole car at +4B8h = 0.00007 starts at 0).
* **Splits** ("sectors", `26525..26571`): sector = trunc(+4B8h x 5 / nodes); a change calls
  `2d8ec`, which records a split for a new highest sector. **The five splits are node
  counts, not distances**: on China (76 nodes) the split changed at progress 15.2, 30.4,
  45.6, 60.8 (verified). Even node spacing makes them even fifths of the lap.
* **AI speed cap** (`274e6..275bd`): at the car's own node (+C8h; the look-ahead cursor is moved
  only afterwards, `275ff`), so a cap has to begin where the braking does. c = node +0Ch: arcade (`[1436dc]` bit 0) the computer's car lifts above (1 - c / 100) x top speed, other
  modes above (1 - 0.007 c) and with 0.95 x the look-ahead; 0 = no cap. Verified: c = 50
  on every node slowed the computer's cars (China, frame 2200: car 5 at progress 11.2
  instead of 12.9; the autopilot's car 9.9 instead of 11.4).
* The AI steers at a point of the line (cursor +C4h, advanced by `363d4`) about
  speed x 170 units ahead (`27467..274df`); it knows nothing of the road's edges: the line
  must be drivable.

### The computer's driving (`273a4..28ea8`, ecx = the car, every step)

* **Steering** +660h = 3 x (angle to the point ahead - heading - 2 steps of turning), from where the
  car will be in 1.5 steps; twice that for front-wheel drive, 5 instead of 3 against a rear-wheel
  drive's slide (`28876..28b98`); clamped to the lock +6Ch (0.7-0.96 rad), so it is at the lock from
  about 17 degrees on.
* **Throttle** +1ECh = 1 - 0.3 w S / top x (min(D, 1) + 0.1), D = the angle between the road here and at
  the point ahead (`28bb7..28cda`), less at the lock; over 0.7 it becomes 1. **Brake** = 1 - throttle
  once the throttle is 0.5 or less. Nothing looks at radius, grip or braking distance: with w near 0 it
  never lifts for a corner.
* **w** (+48h, `3689a..36d8a`, about every 8 s, 0 for the first 6): from the skill table `1314b8` + 28 x
  difficulty `[143718]`, seven values: 0 0 0 .2 .5 .8 1.3 / .7 .9 1.1 1.4 1.8 2.8 4 / 1.8 2 2.2 2.4 4.1
  5.6 7.5, at 3 + 1.5e-5 x (own +4BCh - the people's mean): one ahead of the player holds back more.
* **Other cars** (`27901..27c5d`): aims past a slower one ahead at 1.2 x their widths, on the nearer
  side, walls or not. **Walls**: +150h = 1 while one pushes, +30h = 1 s from every contact on.
* All ways meet at `28e88`: +1ECh and +660h are set, `[esp+280]` is the brake to go to (+1E8h follows
  it), also before the start (`[13146c]` bit 20h = racing). In the air the brake stays.

### `dir`: pace notes

`4b3e0` (each player, every race frame; not in the attract race or replays): next note k =
`[14669c + 4p]` (0 at every race start, `3729a`). When the car is within 8000 units of node
k's point (`sqrt((0.01 dx)^2 + (0.01 dz)^2) < 80`, `4b43c..4b480`), the arrow `[1466a4]` =
node +0Ch is shown for 1.0 s (sprite 17h + code, `3bb20`) and k moves on (wrapping at the
count). **Only the next note is tested**: a note the car never passes within 8000 units
blocks all later ones. Handles are not read (the CD's equal the point).

| Code | Arrow (verified, screenshots `work/agents/track-data/shots_*`) |
|---|---|
| 0 | blue, curving left |
| 1 | blue, curving right |
| 2 | red, sharp left |
| 3 | red, sharp right |
| 4 | yellow fork (left and right) |
| 5.. | nothing visible (5 tested) |

On the six rallies the notes lie in lap order within 3200 units of the AI line, the first
21 000-87 000 units after the start; Stadium's (MAP7) are up to 77 000 units off and out of
order, so its first note never triggers (code + data). Verified: notes 0..9 of China
triggered in order (codes 2, 3, 0, 2, 0, 3, 3, 2, 0, 0) at frames 1710..2850, the first when
the car was about 8000 units from it.

### `ost`

Obstacle positions, see OSTACLES; loaded only when that section has rows.

## `MAPn.PTH`: paths (crowd sound positions, animation paths)

`39b6c`: a dword (ignored), then records read until a read of 100 bytes fails:

```
record   = header (100 bytes) + 3 x track
track    = track header (30h) + n x key (2Ch), n = track header +1Ch
```

The slot is taken from **one character**, header +0Bh (the name `MV_<c>...` at +08h):
'1'..'9' -> 0..8, 'a'..'z' (or 'A'..'Z') -> 9..34 (`39c10..39c52`); '0' would give -1.
40 slots (`225bc` clears them at every load). **Two-digit names alias**: `MV_10pep`..
`MV_12pep` of MAP1 and `MV_10pep` of MAP3 land in slot 0 (verified on China: row 0's
position comes from `MV_10pep`; slot 9 stays empty and row 9 reads a null path, position
0, 0, 0). Use `MV_1`..`MV_9`, `MV_a`..`MV_z`.

| Header off | Value on the CD | Use |
|---|---|---|
| +00 | 0 | |
| +04 | 0 | next piece of a multi-piece path (`23354`): **must be 0** |
| +08 | `MV_<c>pep\0` | +0Bh = slot |
| +28 | 0.0 | piece start time (`23376`) |
| +2C | 1.0 | piece end time; must differ from +28 |
| +30..+44 | 0 | output: evaluated x, y, z and their derivative (`233b1..233df`) |
| +50 | 33BBBD2Eh | unknown; copy |
| +54..+5C | 0 | the three track pointers (set by the loader, `2286a..22894`) |
| +60 | 4 | unknown; copy |

Track header (30h): +1Ch key count, +20h 1, +24h 1, +28h 0, +2Ch 2 on the CD (the loader
resets +1Ch and relinks the keys, `2300c`); others 0. Key (2Ch): +00 / +04 links (rebuilt),
+08 time (f, 0..1), +0C value (f), +10 / +14 tangents (Hermite, `230c8`), **+1C = 2**
(anything else: "Illegal interpolation", exit; code), +28 1, others 0. Tracks: 0 = x,
1 = z, 2 = y (`39dbb`, `36071..360a7`). Every CD record is a static point: two keys at time
0 and 1 with the same value, tangents 0 (508 bytes a record).

## `CAMERASn.MCM`: TV cameras

`251dc`: dword count -> view +A60h, then count x 20h bytes -> view +60h; **at most 80
records** (A00h bytes before the count, no check). Loaded for views 0 and 1 (`1296bc`,
`1296c0`). Used by camera mode 1 (TV): the attract demo race and replays (`377d5..37800`;
F9 only with `[1436dd]` bit 0).

| Off | Field | Use |
|---|---|---|
| +00, +04, +08 | x, y, z (int) | the camera's position (types 0, 1), anchor (2); x, z select the record |
| +0C | pitch (f, radians; CD 5.69..6.48 = slightly up / down around 2 pi) | type 0 |
| +10 | yaw (f, radians) | type 0; type 4: direction of the offset |
| +14 | roll (int) | types 0..2 (+5Ch); 0 on the CD |
| +18 | type 0..4 | `23802` jump table `236b0` |
| +1C | k (f) | type 1 dolly, 2 pull, 3 orbit speed, 4 distance (below) |

* Selection (`25050`, every frame): the record whose (x, z) is nearest the followed car's
  body (coordinates / 64, whole numbers). One at the very same place (distance 0) is left out (`250ec`..
  `250fe`): a car that drives over a record is shown from the next nearest one for that step. A change of record with `[view+AE8h]` set moves the camera on to
  the next car (the attract race). View +24h = current record (-1 none).
* Types: 0 `24158` fixed position and angles; 1 `241b4` fixed position looking at the car
  (with k != 0 it then creeps along its view direction, in proportion to k; code); 2
  `242e8` at car + (record - car) x (0.8 - 0.75 k), looking at the car; 3 `243e0` circling
  the car at 1100 units, a = 2 pi x (0.5 k + 0.1) x seconds: at car + 1100 x (cos a, -sin a) in (x, z), height
  440 + 220 sin(2 a), so down and up twice a turn, lowest (220) at a = 135 and 315 degrees (measured in a race); 4 `24518` at
  500 k + 1320 units from the car, height 200 k + 550, looking at the car: at car +
  (500 k + 1320) x (-cos yaw, +sin yaw) in (x, z), always the same side of the world whatever way the
  car goes (not the direction a type 0 camera with that yaw looks in, (sin yaw, -cos yaw)). Look-at:
  `3bef4`, at the car's origin (the road below it); its squares are 32 bit, so no camera may be
  more than about 46 000 units from the car. View +1Ch (zoom) = 400 always.
* The CD: 22..39 records a track, in lap order, about one per 35 000 units (102..157 m). Of all
  seven tracks' 240: type 1 112, type 2 42, type 3 44, type 4 41, type 0 one (China). Type 1
  (10 / 50 / 90 %): 2.2 / 12.8 / 19.9 m off the AI line, 1.0 / 2.8 / 4.7 m above the road, the car
  nearest at 3.8 / 13 / 20 m and farthest at 47 / 60 / 81 m; 57 on the outside of a corner, 31 at
  a straight, 24 inside; half of them see the car all the time, one in ten less than 78 % of it. k:
  type 1 0..0.3, type 2 0..0.6, type 3 0, type 4 mostly 0 (to 0.5). Heights -12 800..32 400 (y up).
* Verified: attract race on China, view 0's record went 1, 2, 2, 3, 4, 4, 5, 6 over frames
  260..600 and at frame 400 (record 3, type 1) the camera stood exactly at the record's
  position (-61148, 945, 21654); record 4 (type 4, yaw 1.669): the camera looked along 354 degrees,
  as the formula above has it. With 0 records the view never selects one (+24h = -1) and
  stays at the world origin with angles 0 (screenshot: a still view of China from (0, 0, 0));
  races are unaffected.

## The start grid

Placed by `382f8` for each car at the race load (`37af7`) and every restart; there is no
start-position file and the `auto%c` scene names only give the car models.

1. Base = opp spline 0 **node 0's point P** (+04, +08) (`38f87..38fb7`), y = -100000 (then
   dropped onto the ground).
2. Heading h = the angle of the MMP road-direction record (cell +08h, 12 bytes {angle, x,
   z}) nearest that point within the 3 x 3 cells around it (`33b6c` mode 0 -> `[12eb60]`;
   + pi when `[1436fc]` bit 3, a set-up field not seen set): `390c0`, car +4C4h / +4E8h.
   Forward direction f = (sin h, -cos h) in (x, z) (`docs/re/track/physics.md`).
3. Slot s = `[1435dc + 2Ch * car]` = cars - 1 - car (`3915d`; player 1 = car 0 is last);
   side = +1 for odd slots, -1 for even (`39187..391bd`).
4. Position (`391e6..392f7`, constants `120ffc` pi/2, `121008` pi, `121000` 1000,
   `12100c` 2000):

   ```
   x = Px + 1000 side cos h - 2000 s sin h        (lateral = side x 1000 x (cos h, sin h))
   z = Pz + 1000 side sin h + 2000 s cos h        (behind = s x 2000 x -f)
   ```
   Time attack with ghost (`[1436dc]` bit 2): the lateral offset only (both cars on the line).

Verified (China, 6 cars, frame 1500, h = 4.733792, P = (-16241, 38973)): cars 0..5 at
(-6221, 38187), (-8264, 40143), (-10220, 38101), (-12263, 40058), (-14219, 38016),
(-16239, 39972): the formula to 1 unit (the pole car 23 units off in x). Moving node 0's P
4000 units in z moved the grid with it (pole car z 39972 -> 35972); cars placed off the
road are pushed back by the wall code. Without MMP direction records h = 0 and the grid is
rotated (`physics.md`, E6).

So a track needs, at node 0: a straight of at least 11 000 units behind P along -f (six
cars, 2000 apart, plus a car length), at least 3000 units of road width, and a road-direction
record near P whose angle is h = atan2(fx, -fz) of the driving direction there.

## Minimal valid set

| Entry | Minimal content | What more content adds |
|---|---|---|
| `NEW.SR` | 0 bytes | — |
| `MAPnDAT.DTR` (flags 3) | `OSTACLES` and `ANIMATIONS` empty, full `TRACK_DATA` (68 values, every road kind id of the world) | crowd sounds / moving objects (ANIMATIONS + PTH), obstacles (OSTACLES + OST) |
| `MAPnOPP.SPL` | one closed spline, >= 3 nodes, node 0 at the start line | AI cars, progress, laps, splits, positions, grid |
| `MAPnDIR.SPL` | one spline with one node far from the road (never triggered) | pace notes |
| `CAMERASn.MCM` | count 0 | attract demo / replay cameras (with 0: a still view from the origin) |
| `MAPn.PTH`, `MAPnOST.SPL` | absent | needed only with ANIMATIONS / OSTACLES rows |

Verified: China with exactly this set (opp from the CD, DTR without animations, dir = one
node at (900000, 900000), MCM count 0, no PTH, no OST) races bit-identically to the CD's
archive (cars' progress at frame 2200). A dir spline with 0 nodes also raced, but the note
code then reads node 0 from an empty block (undefined): use the far node.

## Generating the entries

**AI line (`opp`)**:
1. Take the racing line as a closed curve in the ground plane (x, z), drivable everywhere
   (the AI has no other knowledge of the road), in the driving direction.
2. Place nodes P_0..P_n-1 along it in driving order, 6 000..25 000 units apart (CD: 44..76
   nodes, medians 12 000..27 000), closer in tight corners; nodes > 200 units apart. Even
   spacing gives even splits (fifths of the node count). P_0 = the start/finish line, in the
   middle of the road at the end of a straight of >= 11 000 units.
3. Handles: unit tangent T_i (driving direction), h_i = 0.25 x (|P_i - P_i-1| + |P_i+1 -
   P_i|) / 2 (CD: handle / spacing median 0.20..0.25, symmetric, collinear): A_i = P_i -
   h_i T_i, B_i = P_i + h_i T_i. The game's curve is the quadratic B-spline of A_0 B_0 A_1 B_1
   ..., passing through P_i = (A_i + B_i) / 2 and (B_i + A_i+1) / 2: evaluate it as above and
   add nodes where it strays from the wanted line (it cuts corners when nodes are sparse).
4. Node = {1, Px, Pz, speed cap c (0), (i + 1) mod n, Ax, Az, 0, Bx, Bz, 0, 0, 0, distance}
   (14 dwords, integers); distance may be 0 or the arc length (rewritten); header {n, 0}.
5. Speed caps (optional): c = percent of top speed to shed at that node (arcade), e.g. 20..40
   before hairpins where the computer's cars crash; 0 elsewhere.

Verified: China's line rebuilt from its 76 node points with this recipe (T_i along
P_i+1 - P_i-1; the new curve within 1420 units of the CD's, median 222): the five computer's
cars and the autopilot completed the first lap at the CD line's pace (progress at frame 5200:
81.0..84.4 against 79.2..87.0; `regen.log`, `regen_base.log`).

**Pace notes (`dir`)**: one node per corner, in lap order, on the line (within ~3000 units;
the trigger radius is 8000); +0Ch = 0 / 1 gentle left / right, 2 / 3 sharp left / right, 4
fork; handles = the point, next = i + 1, last 0. Measured on the six rallies' 147 notes
against the corners of their AI lines (radius under 120 m, 20 degrees and more): the arrow
appears 29 m before its corner (half of them 20-39 m, 5-95 %: 9-56 m), the note itself
lying at the corner's start; in the corner before only from its middle on (43 of 147);
never less than 44 m after the arrow before; red for 13 % of the corners of 40-60 degrees,
39 % of 60-80, 69 % of 80-100, 80 % above. Corners of 70 degrees and more nearly all have
one (97 %), of 40-70 degrees three in four, smaller ones one in four. The distance is
straight, not along the road: next to a hairpin a note can be in reach too early.
`sr_track::notes` places a new track's by these figures.

**Cameras (MCM)**: every ~30 000-40 000 units of lap, in lap order: about half type 1 (600..
6000 units beside the line, some 300-1400 above the road, k = 0; pitch / yaw ignored, write 2 pi and
the direction to the road), and a sixth each of type 2 (k 0..0.6: beside the road too), 3 (k 0)
and 4 (k 0; yaw = atan2(z, -x) of the way from the car to the camera), these two on the line.
Two records nearer than about 3000 units are not seen as a cut by the port's smooth frames.
At most 80. `sr_track::tv` plans a new track's. Without records the attract demo and replays show a still view from the origin.

**Crowd sounds (ANIMATIONS + PTH)**: per crowd one row `s@folla f30 f10 f-1 d0 d<slot> d0
x40` (or `x41`) and one PTH record named `MV_<c>pep` with c the slot's character, header as
the table above, three tracks of two keys (time 0 and 1) holding x, z, y. Rows = records,
slots 0..19 in order, at most 20. `AMBIENT<track>.DTR` (track = n - 1) in `SOUND.DAT` must
exist for the track and holds the sound ids (`loading.md`).

**TRACK_DATA**: copy a CD file's layout (comment lines `* text`); the far distance negative;
six road kind rows with the ids the world's drivable objects use (+3Ch), the rest `d-1` rows
with 8 zero values.

## Limits and ordering

| Item | Limit | Source |
|---|---|---|
| `TRACK_DATA` values | exactly 68 (14 + 6 x 9) | `37c55` record 110h |
| road kinds | 6 rows, ids 0..63, every world id listed | `37cf8`, table end `12f470` |
| `OSTACLES` rows / obstacles | 10 / 100 | `1390fc`, `138184` |
| `ANIMATIONS` rows | 20, = PTH records | `1396fc`, `35ea2` |
| PTH slots | 35 usable ('1'..'9', 'a'..'z'), one character | `39c10` |
| MCM records | 80 | view +60h..+A5Fh |
| AI line nodes | no fixed limit (heap); >= 3; spans > 200 units; next = i + 1 | `3ab00`, `37e21` |
| pace note codes | 0..4 | sprite 17h + code |
| DTR strings | 11 characters | 0Ch fields |
| entry names | 15 characters | directory |

Order: node 0 of `opp` is the start/finish line and the lap runs in node order; `dir` notes
in lap order starting with the first corner after the start; MCM records in lap order (the
selection is by distance, the CD keeps lap order); DTR sections in any order, values within
a section in field order.

## Verification runs (`work/agents/track-data/`)

Scripts: `bin/variant.py` (writes a modified `MAP3.DAT` into the data folder's overlay),
`bin/mkdat.py` (archive writer, literal LZW), `bin/std.sh` / `bin/run.sh` (deterministic
China arcade race with the autopilot and `SR_PEEK`), `bin/spl.py`, `bin/pth.py`,
`bin/mcm.py`, `bin/opp_len.py` (dumpers, B-spline lengths). Logs: `<name>.log`.

| Run | Change | Result |
|---|---|---|
| run1..3 | none | TRACK_DATA, road kinds, counts, grid, progress / laps / splits (above) |
| e1_same | archive rebuilt, DTR literal LZW | identical |
| e2_dtr_stored / e_dtr_flag1 | DTR flags 0 / 1 | nothing parsed / crash `5327d` |
| e_no_newsr, e_no_pth, e_no_mcm | entry removed | exit 255 / 254 / 254 with the game's messages |
| e_no_anim, e_mcm0, e_minimal, e_dir0 | as named | race identical |
| e_dist_garbage, e_point_moved, e_start20 | opp +34h garbage, P of nodes 1.. moved, dword 2 = 20 | race identical |
| e_node0_moved | P_0 z - 4000 | grid moved |
| e_aispeed | opp +0Ch = 50 | computer's cars slower |
| regen, regen_base | opp rebuilt by the recipe / CD | all cars finish lap 1 at the same pace |
| e_dtr_variants | lower-case section, LF ends, tab after `*`, far -40000 | parsed, far 40000 |
| pace, dir1 / dir4 / dir5 | note codes | arrow table |
| attract, attract_mcm0 | TV camera | record selection, still view without records |

## Corrections to earlier notes

* `strt3fx.md` "Splines": `ost` is not empty: MAP1/3/4/6 ship 22..53-node `ost` splines
  (+0Ch = 0 / 1), never loaded because no OSTACLES rows exist; MAP2/5/7 have none.
* `strt3fx.md` "Progression and settings" (`39d34` / `35e8c`): the animations are placed
  and animated only **at** detail 2; below it neither runs.
* `strt3fx.md` "Car placement": the grid comes from opp node 0 and the MMP road direction,
  not from scene table positions (`auto%c` is the car model).
* `crates/sr-runtime/src/road.rs` (comments and sampling): the game's line is the quadratic
  B-spline of the handles (above), not the cubic Bezier P_i B_i A_i+1 P_i+1 (on China 0.8 %
  shorter, up to 618 units off, median 119); the `dir` notes are within 3200 units of the
  line on the six rallies (the "47 000 units off" holds for Stadium's stale notes only).

## Open questions

* Node +00 (always 1), track header +20h..+2Ch, PTH header +50h / +60h: no reader found;
  written as on the CD.
* Animations with a model (non-`@` names), obstacles and the flag 4 meaning: code only, no
  shipped track uses them; the models must be loadable by name (`20620`).
* The y of camera records is absolute (y up); the CD's heights over the ground were not
  measured. The look-at routine `3bef4` was not read in detail.
* The tyre-pressure grip factor and the set-up range of pressures: code only.
* The race-order HUD (`367c9`) is said to sort by +4BCh (`strt3fx.md`); not re-checked.
* `strt3fx.md` reports `[139704]` = 0 during a race on Rally Italy; the only writers found
  are the loaders (`37dde`, `3978c`): not investigated.
