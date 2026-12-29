# 06 — Track editor: Maya to the game, live

Rally Japan, the game's eighth track, is made in Maya (road, barriers, buildings, trees,
structures, sky) and driven in the running game at the press of a button. *Connect* links
Maya to the running game, **Send to game** puts the scene in the game, **Save to game** makes
it the game's Rally Japan for good. The game has its own mesh, texture and track formats
(collisions, road kinds, direction, replay cameras, AI line, ...): the system converts Maya's
scene into exactly those files. A track works with the bare minimum (only the road) and
grows little by little. Maya 2025.

## Principles

* **The game's own files, nothing else.** The converter writes the files a track is made of
  on the disc (`GFX\MAPn2.DAT`, `DATA\MAPn.DAT`, the environment maps), in the game's
  formats, and the original game code loads and uses them: its loaders, physics, AI,
  cameras, renderer. The editor never pokes track data into memory. What the editor game
  plays is byte for byte what a player will get.
* **One converter.** `crates/sr-track` (pure Rust, no Windows code) turns a neutral scene
  description into those files. The editor game links it (live link), `srtool` links it
  (command line builds for packaging, round-trip tests). Maya does no format work: it
  collects the scene and sends it.
* **Bare minimum first, defaults for everything.** Only road geometry is required. Anything
  missing is derived (the AI line from the road's edges, the start from the line, pace
  notes from the line's curvature, replay cameras planned round the lap, the sky, road kinds) and
  every derived item can later be given explicitly in Maya.
* **Fast repeat sends.** Textures travel once per content (hash cache on both sides);
  converted textures are cached by hash; the files are served from memory (no disk);
  only the race is reloaded, not the game.
* **Proven against the game.** Every field the game reads was reverse engineered and checked
  in the running game before the converter relied on it (`docs/re/track/`: `physics.md`,
  `data.md`, `gfx.md`, `loading.md`); the graphics writers' rules were proven by regenerated
  China files racing with byte-identical frames.

## Parts

```
Maya 2025 (tools/maya/srtrack)                 ScreamerRally.exe --track-editor
------------------------------                 ---------------------------------------------
panel: Connect, Send, Save, Validate, Export    link server thread (127.0.0.1:47820)
collect: scene -> SRTS (meshes, nodes,     TCP    receive SRTS -> sr_track::compile
  materials, textures, curves, locators)  ---->     -> {GFX\MAP82.DAT, DATA\MAP8.DAT, ...}
texture cache (hashes the game holds)     <----   vfs memory overlay <- files (no disk)
status / errors / timings                         reload the race (game's own load path)
                                                  status line in the game window
                                                Save: the scene, packed -> tracks\rally_japan.srts
```

`srtool track build <scene.srts> <game> <out dir>` writes the same files to a folder,
`srtool track pack <in.srts> <out.srts> <game>` packs a scene as the game keeps it (below,
"The track the game keeps"), `srtool track send <scene.srts>` sends a scene to the editor game
(tests without Maya), `srtool track sample <out.srts>` writes the built-in sample track,
`srtool track info` describes a scene.

## Coordinates and units

* Maya: Y up, **1 scene unit (in Maya's current linear unit) = 1 metre**, the convention of
  the original tracks' FBX files (`RallyJapan/gamemaps/fbx`). Maya sends metres.
* Game: 300 units per metre, y up, left-handed: `game = (-x, y, z) * 300` of Maya's
  metres. The mirror reverses every polygon's vertex order (the converter does it).
* Grid: 256 x 256 cells of 8 192 units (27.3 m); a track must fit in the grid around the
  origin (±3 495 m on x and z).

## Maya scene conventions

Everything below one root group, `SR_TRACK`. Roles come from the topmost role group a node is
under (any depth; names below it are free); an `srRole` string attribute on a node overrides
its group's role.

| Group | Role | What it is | Required |
|---|---|---|---|
| `ROAD` | `road` | drivable surfaces (the car drives only on these); each face's material gives its road kind | yes |
| `SCENERY` | `scenery` | everything drawn but not driven on: terrain, barriers, buildings, trees, signs | no |
| `SKY` | `sky` | one mesh whose material's texture is the sky panorama: half a turn (square or 2:1, shown twice) or the whole turn (4:1, shown once) | no (the template's sky) |
| `AI_LINE` | `ailine` | one closed NURBS curve in the direction of travel: the line the computer's cars follow, laps and progress | no (from the road's edges) |
| `START` | `start` | a locator on the start line, Z axis pointing in the direction of travel | no (the line's first point) |
| `CAMERAS` | `camera` | locators or cameras: replay / TV camera positions | no (planned: "TV cameras") |
| `PACENOTES` | `pacenote` | locators with an `srArrow` attribute | no (from the line) |

Nodes outside `SR_TRACK`, hidden nodes and intermediate objects are ignored.

**Materials** (any Maya shader; its colour input's file texture is the texture). Extra
attributes, added by the panel's buttons, all optional:

| Attribute | Values | Default |
|---|---|---|
| `srKind` | `opaque`, `cutout` (alpha < 0.5 is a hole: the game's colour key), `blend` (drawn as cut-out for now) | `cutout` when the texture has alpha below 0.5, else `opaque` |
| `srRoadKind` | `asphalt`, `asphalt_worn`, `asphalt_snow`, `gravel`, `dirt`, `cobbles`, `grass`, `grass_wet`, `snow`, `earth` (`mud`), `sand`, `wood` | `asphalt` (road faces only) |
| `srDoubleSided` | bool | false |
| `srFrames` (added by hand: an integer or text) | 1 to 64: the texture is an animation, a strip of this many equal frames, the first on top (below, "Animated textures") | 1 |

A material prop without a button yet, `reflection` (scene files made by a script): the
material's texture is not drawn anywhere but is what the cars' windows reflect: `day`,
`night` (the open air), `tunnel`, `tunnel_night` (below, "Tunnels and reflections").

A node attribute without a button yet, `srShade` (bool; the scene file's node prop `shade`):
the object is shaded by the scene's sun (below, "Sun shading").

**Textures**: any format Maya reads; any size (the converter fits them to the game: powers of
two, at most 256 x 256, 256 colours each). UVs may tile beyond 0..1: the game clamps, so the
converter cuts faces at whole-texture boundaries.

**Animated textures** (a waving flag): one picture with the frames one below the other, the
first on top, and `srFrames` (the scene file's prop `frames`) on its material. The mesh's UVs
run over one frame, 0..1, as for a still picture. Size, aspect and Maya's 1024 pixels count per
frame: ten frames of 128 x 64 are a picture of 128 x 640. The game's own clock plays the strip
once in 0.83 seconds of the race whatever its length (ten frames: 12 a second, as Rally China's
flags), all of them in step, so the last frame should lead back to the first; another strip that
begins with a later frame gives a second flag out of step. China's flags are flat faces, the
wave with its outline (holes, `cutout`) and folds painted into the frames; with `srDoubleSided`
the back shows too. All frames share one palette of 256 colours, and each is one of the about 900
textures a track may have, once for every material that uses it. In Maya's viewport the importer
shows the first frame; for a material made by hand set its `place2dTexture`'s `repeatV` to 1/N and
`offsetV` to 1 - 1/N (what is sent goes by the mesh's UVs alone).

**Instances and props**: a Maya instance (or an identical mesh) placed many times becomes
one game model used by many objects (memory and speed, as the original tracks do). Large
meshes (terrain, long barriers, the road) are cut along the game's grid automatically.

## SRTS: the scene file / message (version 1)

Little-endian. Written by the Maya package, read by `sr_track::scene`.

```
"SRTS"  u32 version (1)  u32 chunk count
chunk*: tag [4 bytes ASCII]  u32 payload size  payload  (zero padding to a multiple of 4)
```

Strings: `u32 byte length` + UTF-8 (no terminator), padded to 4. **Props** (extensible
attributes): a string of `key=value` lines separated by `\n`. Unknown chunks and unknown
props are ignored (forward compatibility); missing props take defaults.

| Tag | Payload |
|---|---|
| `META` | props: `name` (track name), `author`, `source` (Maya file), `units=m`, `up=y`, `client` (e.g. `maya 2025 srtrack 1`), free settings (below) |
| `TEXR` | u64 hash, u32 width, u32 height, u32 flags (bit 0: has alpha), string name (file path, for messages), then `width * height * 4` bytes RGBA8, rows top to bottom |
| `TEXI` | (packed scenes) a texture as the game has it: u64 hash of the picture it was made from, u32 flags (bit 0: cut-out, index 0 is a hole; bits 8 and up: frames of its animation - 1), u32 largest side allowed, u32 width, u32 height (of one frame), `256 x u16` palette (RGB565), `width * height` bytes of indices per frame, rows top to bottom, one frame after the other |
| `MATL` | u32 count, then per material: string name, u64 texture hash (0 = none), u32 colour RGBA8 (used without a texture), props (`kind`, `roadkind`, `double`, `frames`, `reflection`, ...) |
| `MESH` | u32 mesh id, string name, u32 P, u32 U, u32 F, u32 C, then `P x 3 f32` positions (object space, metres), `U x 2 f32` UVs (u right, v up, Maya's), `F x u32` corner counts, `F x u32` material index per face, `C x u32` position index per corner, `C x u32` UV index per corner (`0xFFFFFFFF`: no UV). Corners in Maya's order (counter-clockwise seen from the front) |
| `NODE` | string name (full path), u32 role, i32 mesh id (-1: none), `16 f32` world matrix (Maya's, row vectors: `p_world = p * M`, metres), props |
| `CURV` | string name, u32 role, u32 flags (bit 0 closed), u32 N, `N x 3 f32` points in world space, metres (sampled along the curve, at most 1 m apart), props |
| `LOCR` | string name, u32 role, `16 f32` world matrix, props (e.g. `arrow=3` for a pace note) |

Roles: 0 none, 1 road, 2 scenery, 3 sky, 4 ailine, 5 start, 6 camera, 7 pacenote.

A scene may reference a texture hash without its `TEXR` chunk when the receiver already has
it (the live link tells the client which hashes it holds). Hash: the first 8 bytes of
BLAKE2b (digest size 8) of `width (u32) | height (u32) | RGBA bytes`, as a little-endian u64.

`META` settings: `name`, `author`, `slot` (the track's number in the game's files, 8; the
editor always uses Rally Japan's place), `areas` (optional, numbered areas to talk about
places: points along the road, `label:x,y,z` joined by `;`, metres, about every 5 m; `crates/sr-track/src/areas.rs`),
`sun` (optional, `bearing,height[,dark]`: where the sun stands that shades the objects marked
for it; below, "Sun shading").

## The track the game keeps

The game has Rally Japan as one scene file, `tracks\rally_japan.srts` beside
`ScreamerRally.exe`, and converts it at every start with pieces of the player's own game (so
nothing of the 1997 game is given away with it). That file is **packed**
(`sr_track::pack`): an SRTS scene that builds exactly the same files from a third of the size,
and faster.

* The textures are in it as the converter makes them, palette and indices at the final size
  (`TEXI`). In full colours stay only the pictures the converter still works on: the sky's and
  the reflections'.
* It says nothing of the computer it was made on: no path of the Maya scene or of a texture.
  Of `META` it keeps `name`, `slot`, `areas` and `sun`.
* A scene with a texture missing cannot be packed. A packed scene packed again is the same file.

**Save to game** writes it (the file before stays beside it as `.bak`). By hand:
`srtool track pack <in.srts> <out.srts> <game>` writes the packed scene only when both build
the same files, sky, dust and areas. Rally Japan as of 2026-12-25: 27.8 MB, packed 10.4 MB;
built in about 1.1 s, from the packed file in about 0.9 s (measured while the PC was rendering).

A packed scene can be sent and built like any other, and made into a Maya scene again
(`tools/maya/srts_to_scene.py`); its pictures are then the game's, not the ones the artist
painted.

## The live link protocol

TCP on `127.0.0.1:47820` (the editor game listens; one client at a time). Messages:

```
u32 magic "SRL1"   u32 type   u32 payload length   payload
```

| Type | Name | Direction | Payload |
|---|---|---|---|
| 1 | `HELLO` | both | props: client: `client`, `protocol=1`; server: `server=ScreamerRally <version>`, `protocol=1`, `textures=<hex hash>,<hex hash>,...` (the hashes it holds, in full colours), `save=1` (it can save the track) |
| 2 | `SCENE` | client -> server | an SRTS file |
| 3 | `STATUS` | server -> client | props: `state` (`received`, `compiling`, `loading`, `ready`, `error`, `saved`), `rev` (scene revision), `message`, `warnings` (lines joined with `\|`), `missing=<hex hashes>` (textures to send again), `ms_compile`, `ms_load`, `track` |
| 4 | `PING` | both | empty (keep-alive; answered with `PING`) |
| 5 | `COMMAND` | client -> server | props: `cmd=restart` (back to the start line), `cmd=export` + `path=<folder>` (write the game files there), `cmd=save` (keep the track: "The track the game keeps") |
| 6 | `LOG` | server -> client | one line of text |

A send: the client sends `SCENE` with `TEXR` chunks for every texture whose hash the server
did not list (and has not been sent on this connection). The server answers `STATUS
received`, then `ready` (or `error` with the message, or `missing` hashes: the client sends
the scene again with those textures).

A save: `COMMAND cmd=save` is about the last scene that could be built. The server answers
`STATUS saved` with its `rev`, or `error` with the reason. The client asks only a server that
announced `save=1`, and sends the scene first when it is not the one the game has.

## Using it

1. **Maya**: drag `tools/maya/install.mel` into a Maya 2025 viewport once (shelf
   "ScreamerRally": Panel, Send, Save, Game, Connect; runtime commands `SRTrackSend`,
   `SRTrackSave`, ... for hotkeys). Details: `tools/maya/README.md`.
2. **Game**: **Start game** in the panel, or start `ScreamerRally.exe --track-editor` yourself.
   The panel starts the one game folder of the checkout, `game\ScreamerRally.exe`, with its own
   data (`game\data`: settings, controls, saves) and connects; its **…** button sets another
   program or data folder. It opens windowed on a single monitor (room for Maya beside it) and
   goes **straight into a race** on Rally Japan: the last scene Maya sent (kept in
   `<data>\track-editor\last.srts`), or the game's own Rally Japan the first time (the built-in
   sample ring if there is none). One car,
   free laps, no race end, nothing saved (the visibility editor's tool mode).
   **You drive**: the car of your saved choices (the game's default car on a fresh install),
   with the keyboard (arrows; the game window must have the focus) or the controller (it keeps
   driving while Maya has the focus), seen from the chase view behind the car (F3). F1-F4
   change the view (bumper, near, behind, far) and the choice stays through every reload;
   Tab hands the car to the game's AI and back. Another car: Esc > Esci, then in the menus
   pick the car and Rally Japan: that car stays for every following reload. Started with the
   environment variable `SR_TRACK_CAR` = 1 to 7 it begins in that car (6: the Lancia Stratos,
   7: the Subaru Impreza, each only with its own option in Gameplay on).
3. Panel: *Create track template*, model under `SR_TRACK`, *Connect*, **Send to game**. The
   new track comes under the car at once: **the car stays where it is** (at rest, its heading,
   laps and times kept, no new countdown, the music goes on) and the last picture stays on the
   screen until the new one is ready. If the road was moved away from under the car, it goes
   to the nearest place of the new road (within 80 m; farther away it is another track, and
   the car starts on the grid). *Restart race* puts the car on the start line without
   rebuilding; *Auto-send on save* sends at every save of the Maya scene.
4. **Save to game** when the track is good. What is only sent lives in the editor
   (`<data>\track-editor\last.srts`): the game without `--track-editor` still has the Rally
   Japan saved before. Save writes the track into the game's own file (above, "The track the
   game keeps"), and the next start of the game has it, in arcade, time attack and championship.
   A scene that changed since it was sent is sent first. The panel says which of the two it is:
   *Sent, not saved yet* or *Saved*. The sun as turned in the game (below, "Sun shading") is
   saved with the track.
5. *Export game files...* writes the built files (`GFX\MAP82.DAT`, `DATA\MAP8.DAT`,
   `GFX\ENVP8??.DAT`) to a folder.

The track races in **its own place**: Rally Japan is the game's track 8 (files `MAP8`), in the
menus between the last of the 1997 rallies and the Stadium. The seven original tracks are not
touched. After the pause menu's Esci the menus are the game's: picking Rally Japan races the
editor's track again.

## What the converter makes (`crates/sr-track`)

| Game data | From | How |
|---|---|---|
| Models (`MAP8H/L.UNR`) and the grid (`MAP8H/L.MMP`) | `ROAD`, `SCENERY` meshes | road: baked, one list-0 object per (cell of a polygon's middle, road kind) piece, polygons over 5000 units and all near a bridge cut along the 8192-unit cells and height bands (a picture that repeats across a polygon is not cut: its coordinates go past 256 and the port's renderer wraps it); scenery: one list-1 object per node when its radius fits (instances share a model, the heading is the object's angle), else split by cells, a polygon cut only when larger than a part; at most 900 vertices and 600 polygons per part, radius 9000 |
| Material library and palettes (`MAP8.MLB`, `.HIC`) | materials, textures | powers of two up to 256 x 256, 256 colours per texture (median cut + k-means, RGB565), cut-outs with palette index 0 as a unique key colour; opaque (type 10h) or colour-keyed (40h); a strip of frames: one texture a frame, all in the material's frame list |
| Sky (`MAP80.BCK`, `MAP81.BCK`) | the `SKY` mesh's texture | 256 x 256 (the game uses every other column of 512), 180 degrees of horizon, repeated twice round: make it tile left to right. A texture at least three times as wide as high is the whole turn instead (brought to 512 x 256 in 16-bit colours, as fine as the originals' skies; left edge north = -Z, then east, south, west), so a landmark in it stands in one direction only: the native renderer draws it (`Build::panorama`, `native::frame::sky`), the game's own picture becomes its half from north to south, made to tile. The night picture is the day's one darkened as China's is |
| Road kinds (`MAP8DAT.DTR`, `ROAD KINDS`) | materials' `srRoadKind` | the originals' rows (asphalt, gravel, dirt, ...: grip per tyre, bumps, dust, sounds), at most 6 per track; object +3Ch per road piece |
| Wall lines (cell +0Ch records) | the edge of the `ROAD` surface | pieces of 150 units along every boundary loop of the drivable surface, 6 units inside it, normal towards the road, their direction smoothed over 400 units either side: the game pushes a wheel to the line whose *middle* is nearest, so long lines or sudden turns throw the car (`examples/walls_check.rs` measures it) |
| Road directions (cell +08h records) | the AI line | every 700 units along the line, plus one inside the road at every wall line |
| Cheers (`ANIMATIONS` rows of `MAP8DAT.DTR`, `MAP8.PTH`) | cards and figures in the group `people` | where many stand together near the road, as on the original tracks: the two cheers of the template's ambient sounds, heard within about 100 m (`sr_track::cheer`; at most 20 places, 60 m apart) |
| The computer's cars' way (not in the files) | the `ROAD` surface round the AI line | a racing line within it and the speed at every 2 m (`sr_track::drive`; docs/07-rally-japan.md, "The computer's cars") |
| AI line (`MAP8OPP.SPL`) | `AI_LINE` curve, else the centre between the road's two edges | the game's curve (a quadratic B-spline through the handles) fitted within 300 units; node 0 at `START` (the start/finish line, the grid's base) in its direction |
| Pace notes (`MAP8DIR.SPL`) | `PACENOTES` locators (`srArrow` 0-4), else the line's corners | one arrow per corner (`sr_track::notes`), placed as on the original rallies: it appears about 38 m before the corner, not before the corner before is half driven, at least 48 m after the arrow before it; blue left / right, red from 75 degrees; bends under 38 degrees (30 when tight) get none. The note's point is put where the car comes within the game's 8000 units of it exactly there, so that no arrow comes early in a hairpin or blocks the later ones. Own locators: a warning tells when one is out of reach in its turn |
| TV / replay cameras (`CAMERAS8.MCM`) | `CAMERAS` locators / cameras, else planned ("TV cameras" below) | the scene's own: fixed cameras looking at the car; planned: fixed ones, and some that come along, circle the car or go beside it |
| Background colour (`TRACK_DATA`) | the sky picture's bottom rows | the colour under the horizon |
| Level table (`MAP8LEV.SR` in `MAP82.DAT`, the port's own entry) | where the `ROAD` surface lies over itself | only for tracks with a bridge or overpass: the cells around each crossing and the heights of their road points and wall lines (below, "Bridges") |
| Tunnel table (`MAP8TUN.SR` in `MAP82.DAT`, the port's own entry) | where the `ROAD` runs under a roof between walls | only for tracks with a tunnel (below, "Tunnels and reflections") |
| Sun table (`MAP8SUN.SR` in `MAP82.DAT`, the port's own entry) | the `sun` setting, nodes with `shade` | only for tracks with both (below, "Sun shading") |
| Reflection maps (`ENVP802.DAT`, `ENVP812.DAT`) | materials with `reflection`, the tunnels | the template's files; with own pictures or a tunnel made anew (one palette, one or two pictures) |
| Smoke, shadow and tyre-mark models | the template track (China) of the user's own game | copied |
| What the wheels throw up (the port's own) | materials' `srRoadKind` | clouds (tyre smoke on asphalt and cobbles while sliding, dust on dirt and sand) or flying bits (stones on gravel, grass, earth, snow), each road kind as the original track it comes from throws it: its colour (`sr-track`'s `RoadKind::dust`) and, for the bits, that track's own picture (`RoadKind::bits`, read from the player's game by `sr_track::bits`: Canada's blades of grass, China's stones, Sweden's snow, Arizona's clods), taken from the rear wheel the puff comes out of. The game has one colour and one picture of the bits per track and reads the front wheel: with gravel and grass on one track both threw the same stones. Only on Rally Japan and in the native renderer (`crate::puffs`) |

The game draws the cars' wheels in the road or above it on slopes, the front and rear ones
opposite ways. On a new track the port draws them standing on the road
(`docs/re/native/dynamics.md`, "The wheels on a new track's road"); the original tracks stay
as they were.

## Modelling rules the game imposes (from `docs/re/track/`)

* **The car drives on `ROAD` only, and the edge of `ROAD` is the wall.** The game has no
  collision with scenery: a car leaving the drivable polygons is pushed back onto the wall
  line at their edge. So the drivable width is exactly the `ROAD` surface (put verges and
  run-offs in `ROAD` with a grass or gravel road kind); barriers, fences and walls in
  `SCENERY` are only seen. Barriers look right standing on the edge of the `ROAD` surface.
* No holes or gaps in `ROAD` (a hole acts as a wall).
* Bridges and overpasses work in this port only (below, "Bridges"): keep at least **5 m**
  between the two road surfaces, and the `START` away from the crossing (not in the grid
  cells next to it, about 30-50 m).
* At most **6 road kinds** per track.
* The start (`START`, the AI line's node 0): the grid is placed from it (one car in the
  editor, six in a race of the game: about 37 m of straight road behind it).
* The AI knows only its line: the line must be drivable (it does not see walls).
* Textures do not tile in the game (clamped): the converter cuts faces at every whole-texture
  boundary, so tiling costs polygons; keep road UVs simple (u across, v along).
* The world is about ±3 400 m on x and z around the origin.

## The editor game (`crates/sr-runtime/src/trackedit.rs`)

* The link thread parses the scene, keeps every texture received for the session and every
  converted texture (a texture travels and converts once), builds the files. The converted
  textures of a packed scene (`Scene::converted`) are used as they are; they never count as
  received, so Maya still sends those pictures.
* Files change only between two loads of the race (the game reads a track only while loading
  it, anew at every load: `docs/re/track/loading.md`). During a race the game thread takes a
  new build at its next race frame, puts it in the memory files (`crate::vfs::set_memory_files`,
  hiding the CD's) and reloads: the pause menu's Esci bits, then the hook after the menu's
  `call 345d0` (`4137c`) goes straight back into the race, which unloads and loads everything
  (no leak: the pool and set counts return to the same values). A load (not a restart) is
  seen at the track loader (`37c00`, edx = 1) and reported to Maya.
* **The car keeps its place** (`crate::keepcar`): the car's place, heading, laps, times and
  the race's clocks are saved before the reload; an observer inside the game's own placement
  of the cars (`393e6`, `docs/re/track/loading.md`, "Placing the cars") exchanges the grid
  place for the saved one, with the ground height nearest to the old one (so a car on a
  bridge stays on it), and the game's code lets the car down on the new road. The clocks and
  the "racing" state come back at the first frame (no countdown). While it loads, frames are
  not shown and the CD audio commands are ignored. `SR_KEEP_AT=<file>` (diagnostics: `x y z
  heading lap-part`) treats the car as if it were elsewhere.
* At start-up an observer on the menu loop (`41128`) starts the race the way the menus do
  (track row, menu mode 4, no screen).
* Timings measured (sample tracks, this PC): Maya collects 56 ms, the game builds 220-280 ms
  (textures converted once; the template unpacked once), the race reloads in 90-95 ms: the
  track is on the road 0.3-0.45 s after *Send*.
* A track with `areas` shows the one the player's car is in at the top middle of the picture
  ("AREA 12": the area of the nearest point, heights included, so a bridge and the road under
  it differ), in the settings overlay's font. Only the editor game shows it.

## Bridges (`crates/sr-runtime/src/bridges.rs`)

The 1997 physics has no heights in its searches (`docs/re/track/physics.md`): the ground
test takes the first drivable polygon under a point, the wall and road direction searches
the nearest record in the ground plane. Where the road passes over itself, a car is thrown
between the two levels (Rally Japan's overpass: the car fell through the deck and the game
crashed). No original track has such a place, so the port adds it, for new tracks only.

* **Converter** (`sr_track::border`): finds the places where the drivable surface lies over
  itself (`stacked_cells`: more than 1.5 m between two surfaces over one point), keeps each
  level of the road in separate objects in the cells around them (`world::Builder::
  split_levels`), gives every wall line the height of its edge and every road point the
  height of the road it follows (the line is followed level by level through the crossing:
  `line_heights`), and writes the **level table** `MAP<n>LEV.SR` into the track's graphics
  archive: for every cell within one of a crossing, the heights of its road points and wall
  lines in the grid file's order (`"SRLV"`, version 1, cells; per cell row, column (u16),
  road points, wall lines (u32), their heights (i32)). Warnings: surfaces closer than 5 m,
  the start in the cells next to a bridge. The report says where the bridges are.
* **Runtime**: observers on the two searches (`32a70` ground, `33b6c` nearest wall line or
  road point). After a track load (`37c00`) the first race frame reads the track's level
  table, if it has one, and checks it against the grid in memory (counts per cell). Then,
  for a search near a crossing whose caller's car height is known (the wheel and wall loops
  `32d09`, `331b4`, `33238`: the point's y at `ecx + 518h`; the road direction `2aab8`: the
  body's y, car at the caller's `[esp + 28h]`), the cells around the point keep only what lies
  at the car's level: drivable objects whose surface under the point lies from 4 m below to
  2 m above the wheel (where none is under it, whose height range meets that band), records
  within 4 m of it. The game's own routine then runs on those lists (`call_guest` on the
  trampoline) and the lists are put back; a record found in the cut list is given back as
  the same record of the game's list (`[12eb5c]`). Other callers (the start grid,
  obstacles) and every search away from a crossing run unchanged.
* **Compatibility**: the 1997 game never opens the level table; a track with a bridge is
  still valid data for it, but its cars mix the levels at the crossing. Tracks without a
  bridge are made exactly as before. Original tracks have no table: the observers resume at
  once (verified below).
* The editor's out-of-grid guard (a car thrown out of the world made the searches read past
  their tables) lives in the same observers.

## Tunnels and reflections (`sr_track::tunnels`, `sr_track::reflection`, `crates/sr-runtime/src/tunnels.rs`)

A car's windows show a small picture that slides over the glass as the car moves: all fake,
no mirror of the real scene. The 1997 game swaps that picture in one place, Arizona's gorge
(rock instead of sky, sliding 15 times as fast: `docs/re/native/dynamics.md`,
"Reflections"). A new track's tunnels do the same.

* **Where a tunnel is** is found when the track is converted, from the scene as it is; there
  is nothing to mark. Every half metre along the AI line the road counts as enclosed when
  scenery (no cut-outs) lies over the middle and both sides of the road, 2.5 to 15 m up, and
  stands on both sides 1.5 m above the road, within 3 m of its edge. 30 m of that in a row
  (cracks up to 1 m do not count) are a tunnel. So a bridge over the road is none (too
  short, open at the sides), nor is a gallery open on one side, a row of gates, or trees. The
  build report names each: "a tunnel of 252 m (from x .. z .. to .., areas 28 29)".
* **The table** `MAP<n>TUN.SR` in the track's graphics archive: `"SRTN"`, version 1, the
  number of tunnels; per tunnel half its width (f32), the number of points (u32) and the
  points of the road's centre line from mouth to mouth (3 f32 each). The 1997 game never
  opens it. A track without a tunnel has none, and is made exactly as before.
* **The picture**: the second one of the reflection map (`docs/re/track/gfx.md`,
  "ENVPn02.DAT"). Built in: sooty concrete, pale tiles at the foot of the walls, sodium lamps
  left and right by turns every 7 m, one set by day, a darker one by night
  (`crates/sr-track/assets/tunnel_*.bmp`). A scene can bring its own, and its own open air,
  as materials with the prop `reflection` (any square picture, 128 x 128 in the game; a
  missing night picture is the day's darkened). `tools/reflection/maps.py` makes the
  built-in ones and Rally Japan's open air (from its `sky.png`), always the same.
* **In the game** (native renderer): each car by its own place, the computer's and the ones
  in the mirror too (`FrameData::dynamic_env`). At a mouth the edge between sky and tunnel
  stands in the mouth, 2 m soft, and crosses the car's windows from front to rear (and the
  other way out). The speed of the picture goes with it, 0.002 to 0.03 as in the gorge,
  each car at its own. In the Glide path the car's picture is swapped at once when its
  middle passes the mouth, and the speed is the player's for all, as the game does it.
* A track without a table (the seven original ones): nothing is read or written. The
  renderer's list stays empty, except while Arizona's cars are in and out of the gorge at
  once (`docs/re/native/dynamics.md`, "Reflections").

Not shown in it: which lamps the tunnel really has, and other cars.

## Sun shading (`sr_track::sun`, `crates/sr-runtime/src/native/sun.rs`)

The 1997 game has no lighting. Its tracks fake it with pictures: the side of a building that
lies in the shade wears a darker copy of the same picture. In the seven tracks there are 140
such pairs; the dark copy has 0.55 of the light one's brightness (the middle value; half of
them between 0.48 and 0.56). Rally Japan's structures have one picture for all their sides, so
the port shades them itself, on a new track only and only the objects marked for it.

* **In the scene**: `META` `sun` = `bearing,height[,dark[,strength]]`, in degrees, the bearing
  clockwise from -Z in Maya (+Y in Blender, "north"); `dark` is how dark the sides away from the
  sun are, 0.55 when left out: a wall there has about half the brightness of one in the sun, as
  in the originals' pictures; `strength` is how strong the sun shines, 1 when left out.
  `META` `light` = the light keys (below). Nodes under `SCENERY` with the prop `shade` are shaded:
  the placed structures and the station; the road, its borders, the bridges, the tunnel, trees
  and people are drawn as their pictures are.
* **How it looks** (`Light::shading`): the picture is multiplied by the light of the sky from
  above (a little blue) to the light the ground throws back (a little warm), by how far the face
  looks up, plus the sun's (warm, golden from a low sun) by how straight the face looks at it. The
  pictures were made in an even, rather dark light, so in the sun they are drawn up to one and a
  half times as bright as they are (what would be brighter than white nears it softly, so that
  white plaster keeps its picture), and in the shade at 0.7. Faces that look away from the sun are
  up to 15 % darker still, so that two sides in the shade differ. Surfaces that bend by less than
  35 degrees from face to face (a pagoda's roof, a car's body) are shaded as one curve; at a
  sharper edge the edge shows. At night the light is weaker and cooler, in fog weaker and white.
  No cast shadows.
* **Light keys**: the light can be kept at places along the road, and turns from the one key to the
  next with the way the car has driven of the lap (the short way round, gently out of the one and
  into the other, also over the finish line). Each view goes by the car it follows, so in split
  screen both halves have their own. Standing still, nothing moves. `light` =
  `x,z,part,bearing,height,strength;...`: the place in scene metres, its part of the lap (0 to 1).
  When the road is changed later, each key goes to the part of the lap nearest to its place.
* **Making it while driving** (the track editor's game, `native::sun::key`; the controller's
  buttons do not reach it):

  | Key | |
  |---|---|
  | Page Up / Page Down | turn the light round, 2 degrees a press (hold the key to go on) |
  | Home / End | higher / lower, 2 degrees |
  | F6 / F5, or + / - of the number pad | stronger / weaker, 5 % (0 to 300 %) |
  | Insert | keep the light at this place of the road: a new key, or within 8 m of one its new light |
  | Delete | take back a change that is not kept yet; otherwise remove the key that is here (within 60 m) |

  Without keys a change is the whole track's at once. With keys it holds, wherever the car drives,
  until Insert or Delete; the window says so. All of it is written to `<data>\track-editor\light.txt`
  and used again for every scene Maya sends, until the scene comes with another light of its own
  (the file before is kept as `light.bak` when it was another track's). **Save to game** saves the
  track with it.
* **Where it is computed**: each corner's smoothed normal goes once, at the load, into its
  vertex colour (`Combine::Sunlit`); the vertex shader works out the light from
  `FrameData::sun`. Materials without it do not look at the sun. The log says how many: "sun: 216
  objects shaded (164 of 164 models, ...)". The Glide path draws them unshaded.
* **The table** `MAP<n>SUN.SR` in the track's graphics archive: `"SRSU"`, version 3
  (`Sun::to_bytes`): the light, `dark`, the models' names, the keys. The 1997 game never opens it.
  A track without it (the seven original ones) is made exactly as before.
* `track_view` (an example of `sr-render`) draws places of the track unshaded and shaded, without
  the game; `SR_LIGHT=bearing,height,dark,strength` tries another light.

## TV cameras (`sr_track::tv`)

Replays show the car from the camera whose place is nearest to it, seen from above, at a zoom that
never changes (docs/re/track/data.md, "CAMERASn.MCM"). A scene with `CAMERAS` keeps its own. For
any other the converter plans them, each time it builds the track:

* **Places**: every 12 m of road, on both sides, 6.5 to 24 m from its middle and 1.2, 1.7, 2.3 or
  2.9 m above it; the higher ones cost, so most stand at 1.7 to 2.4 m. Never higher: a track is
  made to be seen from the road, and from above it shows where the land ends, what is open behind,
  and that the trees are crossed cards. Below there has to be ground (or water, or a bridge's
  deck) with its face up; nothing is within 1 m, no tree's crown around it, and the line the cars
  drive along not within 5 m. Over ground that can be driven on, or within 1.2 m of it, it is at
  least 2.2 m up: no car that runs wide goes through the picture.
* **What each shows**: rays to the car every 4 m of road around it, against all the faces of the
  track within 90 m of the road, from both sides, trees and people as if they had no holes. Good
  is a car that is large and does not rush by. Worth more: the outside of a corner and a tunnel's
  mouth.
* **Landmarks** (`sr_track::landmarks`): the buildings, gates, towers, lanterns, bridges and
  tunnel portals of the scenery, told by their shape alone, so names and groups do not matter. A
  landmark is an object of its own from 3 m high and up to 90 m wide, most of it faces without
  holes, a quarter of them or more upright, that look to all sides and outwards (or show from both
  sides). That leaves out
  ground, trees, people, fences, walls with one side, tunnels from inside, cars and trucks, and
  whatever lies along the road's edge. Of a mesh longer than 90 m (a railway with its station) the
  parts it is cut into are looked at. Copies of a mesh and meshes with as many faces are of one
  kind: the more there are the less one is worth, and the smaller the less. For the place of the
  camera and each place of the car: how large the nine best of them are from there, how much of
  each nothing hides (rays to six places on it) and is in the picture, less when it stands before
  the car. It counts most when the car goes by. A picture that shows some is worth up to 1.6 times
  as much; a camera that stands and shows none, or only a little of the way, costs as much as four
  changes of the camera. A landmark that the track has only once is worth another 8 places of
  road, as soon as one camera that stands shows it for some 16 m, or for most of what any place
  allows.
* **Nothing odd**: rays downwards in twelve directions and three slopes. A picture costs the more
  of them meet nothing (there the land ends), the back of a face, which is not drawn, or the top
  of a tree from above. It is counted from what is usual on the track (the middle one of all the
  pictures), so that a track with no more than a strip of ground beside its road gets cameras that
  stand too. And no camera looks down on another part of the road, a hairpin's lower leg, from more
  than 3 m and 6 cm for each metre it is away.
* **The row**: the best one round the lap, a camera every 32 to 104 m, two of the same height or
  side after one another worth less; the grid and the start line from one camera that stands. Then
  every place of the road is given to the record that is really the nearest, so that hairpins and
  a road over another are right, and cameras are moved, added and taken away while that is better.
* **What they do**: every third or fourth one goes with the car, by turns round it (type 3) and
  beside it (type 4, on the side with the most room, rather before it than behind). One soon after
  another costs, so they are spread over the lap; but in a wood or a tunnel, where no camera that
  stands has anything to show, several follow one another. The game puts them where the car is, not
  where the road is: the circling one 3.7 m away and 0.7 to 2.2 m up, always lowest on the same two
  sides of the world, the other 4.4 m away and 1.8 m up. So the way from the car to each such place is
  looked at from the middle of the road and from 4.5 m to each side, at the height the ground has
  there: one that would be in a bank, under the ground or in a wall costs more than any other
  camera. Their records stand just off the road:
  the game leaves out one that the car is exactly at, which would show another camera's picture
  for that step. Of those that stand up to one in six of all come along a little (type 2), as
  far as such a one stays clear of everything and at least 2.2 m over ground that cars drive on
  (it is nearer and lower than its record). On the original tracks 35 % and 17 %.
* At most 80 (the game's list), in the lap's order. The same scene gives the same cameras on every
  PC.
* The table of what is drawn (next section) is found for these cameras too, and goes by their
  places: when a change to the planner moves them, a packed scene's table has to be found again.

**Look at them** without the game: `tv_view`, an example of `sr-render`, draws every camera's
picture at the beginning, where the car goes by (of one that moves: in the middle) and at the end
of its stretch with a car-sized box, on contact sheets. It prints how high the camera is above the
road, how large the car is and how much of it is hidden, which landmarks are in each picture and
how many percent of it they fill, and at the end by which cameras each landmark that there is only
once is shown.

Rally Japan as of 27 December 2026 has 59 cameras, 68 m of road each: 41 stand, 13 go beside the car
and 5 round it; none comes along, nowhere is there room for it clear of the drivable ground. Those
that stand are 1.7 to 3.1 m above the road, 29 of them no more than 2.4 m (before landmarks counted:
up to 8.5 m, 19 of 44 above 5 m). Each but 40, in the wood after the tunnel, has a landmark in one of
its three pictures or more; when the car goes by they fill 11 % on the average. The least have 4, 10,
34 and 42 (1 to 2 % when it goes by) and 22, 24 and 43 (1 to 3 % at one end of the stretch, trees when
it goes by; 48 has its torii only at the beginning too, but large). All eleven landmarks that the
track has once are shown by one that stands: the torii after the start (1, 2), the station (4), the
convenience store (5), the golden pavilion (12, 13), the tall thatched house (15, 16), the sea torii
(23, 24), the white castle (26), the dark castle (31, 33), the pagoda (42, 43, 44, 46), the high
bridge (42, 44, 46) and the large torii before the shrine (47, 48). The car shows in all 177 pictures,
76 % of it or more; smallest it is 8 to 12 pixels wide of 640, at one end of a stretch. In four laps
of a race seen through them (15,785 pictures) the game's camera was in the ground or behind a wall in
9, the drawn one never (`docs/re/native/camera.md`).

## What is drawn (`sr_track::sight`, `crates/sr-runtime/src/japan/sight.rs`)

The original tracks have lists, made by hand, of the grid cells that are drawn from each cell
(`docs/05-visibility-editor.md`). A new track's list is found by looking: from every 5 m of the
road, at nine places across it and three heights, and from every TV camera, the track is drawn all
the way round into small depth pictures, and an object that keeps at least three pixels is seen.

* **What hides**: the faces of everything as the game draws them, front sides only; trees and
  fences where their picture has no hole. Water, people and the ground a car stands on hide
  nothing.
* **What is kept**: what is seen from anywhere within 20 m along the road (large things 60 m), so
  that it is there before it comes into view; everything within 30 m (more under a camera that
  stands high); mirrored things wherever the water shows; the road under a car that shows over a
  crest.
* **In the game** each view draws what the place nearest to its camera sees (`frame.rs`,
  `seen_visibility`), object by object and not by cell, with the fades and the hand-made edits of
  the visibility editor on top (nothing fades in when the replay cuts to another camera): there a cell counts as drawn when anything of it shows, and a cell
  drawn by hand is drawn whole. A camera that is nowhere near the road draws everything. The
  original tracks go their own way as before. `SR_NATIVE_SIGHT=0` turns it off.
* **Where the table is**: in the packed scene (chunk `SEEN`, about 60 kB, only for exactly the track
  it was made for: `Job::key`). `srtool track pack` puts it in (about 30 s). In the track
  editor's game it is found in the background after each scene from Maya, on half the
  processor's threads and behind everything else; until it is there everything is drawn. **Save to
  game** waits for it, and tells Maya so meanwhile.
* `srtool track seen <scene> <game> <out.txt>` lists it; `seen_check` (an example of `sr-render`)
  draws views with everything and with the table and counts the pixels that differ.
* **Measured** (Rally Japan with the new underpass, 27 December 2026): 248 views, 305 of 63
  million pixels differ, the worst view 46; 15,900 of 114,700 triangles are drawn on average (all
  the way round).
* **The frame rate round a lap**: `tools/perf/lap.py` starts a game program with `SR_FRAME_LOG` and
  reports it for every 50 m of road.

## Verified

* **The packed scene** (2026-12-26): Rally Japan as last sent and its packed file, built with the
  Italian and with the English disc: all six files byte-identical, and the sky, the dust, the
  areas, the warnings and the summary the same (`srtool track pack` checks it each time). No
  path, user or file name is left in any of its 4446 texts.
* **Save to game, Maya's side** (2026-12-26, headless, against a stand-in for the game): sent
  first when changed and not sent twice, textures asked for again, refusals, a lost connection,
  a game that cannot save; and the running version of the tool updated to this one.
* **Sun shading** (2026-12-20, without opening the game; **not yet seen in the running
  game**): `cargo run --release -p sr-render --example track_view -- <track.srts> <built
  folder> <out.png> <metres[,turn[,height]]> ...` draws places on a built track before and
  after, with the converter's world, the built table, the game's shading function and the real
  renderer (software Direct3D, no window). Looked at on Rally Japan: start, old town, shop,
  station, golden pavilion, both castles, pagoda, gates, stalls, lanterns. **Unchanged**,
  against the build before (7aa2408): the sample ring, the figure of eight and Rally Japan
  without a sun convert to identical files; with a sun the only difference is the new entry.
* The sample ring (`srtool track sample`) and the Maya package's sample
  (`tools/maya/samples/make_test_track.py`: walls, banks, buildings, trees, cloud sky, a
  gravel stretch, 4 cameras) build, load and race: the autopilot laps them (sample ring: lap
  1 at frame ~1100, lap 2 at ~2000, splits, pace note arrows), the wheels find the road
  (heights and road kinds peeked), walls push back, the grid and heading are right.
* The live link from headless Maya (`srtrack` session) to the running game: connect, send,
  build, reload, ready.
* **Driving by the player** (no autopilot; keyboard input from a script, peeked car record,
  Maya sample track): the car starts on the grid, accelerates under the accelerate key (0 to
  ~100 in about 4 s), turns with the steering keys (an A/B pair of runs: with LEFT held for
  0.8 s the heading swings by 0.8 rad, without it stays put), scrapes and is pushed back by
  the walls, and counts sectors and laps; after a live reload mid-drive the chosen view is
  kept.
* **Updates under the car** (2026-12-20, Rally Japan, car record read from outside): at 11
  places round the lap, on a verge, and on both levels of the overpass the car is within 1
  unit (3 mm) of its old place with its heading, on the right level (heights within 5 units
  of the racing line's), the lap clock goes on and no frame of the loading is shown; from a
  place 40 m off the road it goes to the road, from another world to the grid. Sent at full
  throttle the car stops where it was and drives on. 800 ms build (the race runs on), about
  140 ms load.
* **Tunnels and reflections** (2026-12-20, without opening the game; **not yet seen in the
  running game**): Rally Japan's tunnel is found, alone, with its mouths 2 156 m and 2 406 m
  after the start (areas 28 and 29), its road bridge at areas 37-40 is not; the sample ring
  and the figure of eight have none. `cargo run --release -p sr-render --example tunnel_glass --
  <track.srts> <built folder> <game.cue> <out.png> [strip]` draws two of the game's cars on
  the built track before, at and behind the mouth, by day and by night, in the main and the
  mirror view, with the real renderer, the real table and `crate::tunnels`' own mixing
  (software Direct3D, no window; the cars' and the camera's places are the example's, the
  night scenery is the day's darkened). **Original tracks unchanged**, against the build
  before (7a130af): the windows of a car on each of the seven tracks, day and night, both
  animation values, six directions, main and mirror view: 336 pictures, all identical; the
  sample ring and the figure of eight converted by both: all files identical.
* **Bridges** (autopilot, `SR_TOOLMODE_LOG`): the figure of eight (`srtool track sample
  <out> eight`: 1348 m, the road crossing itself 8 m up): 4 laps in 130 s, every pass of
  the crossing at the right level (y 21-23 under the bridge, 2428-2429 on it) at an unchanged
  ~127 speed. Rally Japan (the user's scene, 4 km, an overpass 22 m above the road under it,
  which crashed the game before): a full lap and more, over the deck at y 25034 and under it
  at 18487, never thrown out. Original tracks unchanged: Rally China, `SR_DETERMINISTIC=1
  SR_AUTOPILOT=1`, the build before bridges (60a35e7) and with them: 23 of 23 race frames
  byte-identical, the six cars' positions identical at 13 frames (the observers ran 90 864
  times).

## Not done yet

* Visibility lists (none are generated: the engine draws every cell in view, like Stadium).
* Alpha-blended materials (`blend` is drawn as cut-out), water reflections, obstacles, the game
  window showing the editor's status line.
