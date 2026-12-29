# Screamer Rally track editor for Maya

Make Rally Japan, the game's eighth track, in Maya 2025: race it in the running game at the
press of a button, and save it to the game with another. Maya collects the scene (road,
scenery, sky, AI line, start, cameras, pace notes) and sends it to `ScreamerRally.exe
--track-editor`; the game converts it into its own track files (`GFX\MAP82.DAT`,
`DATA\MAP8.DAT`, ...), loads them with the original loaders and reloads the race. Maya does no
game-format work. The design is in [docs/06-track-editor.md](../../docs/06-track-editor.md).

## Install

1. Drag `tools/maya/install.mel` into a Maya viewport.

   It writes `srtrack.mod` into your Maya modules folder (`Documents/maya/modules`)
   pointing at this folder (nothing is copied: a `git pull` updates the tool), loads the
   package in the current session, registers the runtime commands and creates the
   **ScreamerRally** shelf: **Panel**, **Send**, **Save** (to the game), **Game** (start the
   game), **Connect**. The panel opens.

   Without drag and drop, in the Script Editor (Python):
   `import runpy; runpy.run_path(r"D:\...\tools\maya\install.py", run_name="__main__")`

2. Next Maya start, everything is there by itself (the module adds the package to Python's
   path; `tools/maya/scripts/userSetup.py` re-registers the runtime commands).

**Updates load by themselves, no Maya restart.** The package watches its own files (every
2 s): when they change (a `git pull`, a fix) and have stopped changing, it reloads in the
running Maya, keeps the log, the game connection (reconnecting at once) and the settings,
rebuilds the panel where it is docked, and adds any new shelf button. The log says *Tool
updated*. An update with an error is refused (*Tool update not loaded* and the reason) and the
running version keeps working until the files are fixed. By hand: `import srtrack;
srtrack.reload()`. A Maya still running a version older than this feature loads it once by
dragging `install.mel` in again.

Uninstall: in the Script Editor
`import runpy; runpy.run_path(r"D:\...\tools\maya\install.py")["uninstall"]()`, then
right-click the ScreamerRally shelf tab > Delete Shelf.

Requires Maya 2025 (Python 3.11, PySide6). Nothing to install in mayapy.

## The panel

**Panel** on the shelf (or `import srtrack; srtrack.show()`) opens *Screamer Rally Track*, a
workspace control you can dock anywhere; Maya reopens it where you left it.

| Part | What it does |
|---|---|
| **Game** | Light and state (grey: not connected, yellow: connecting or waiting for the game, green: connected), the game's address (`127.0.0.1:47820`), **Connect / Disconnect**, **Reconnect automatically** (keep trying while the game is closed or restarting), the game's name and the race status: state (`received`, `compiling`, `loading`, `ready`, `error`), revision, track, compile and load times, warnings. |
| **Start game** | Starts `ScreamerRally.exe --track-editor` and connects to it (retrying while it starts; a scene sent meanwhile goes into its first race). Nothing happens twice: when the game is already connected, it says so. By default it is the game in this checkout's `game` folder with its own data (`game/data`: settings, controls, saves), the same one you play. **…** sets another `ScreamerRally.exe` and data folder (`--data`; empty = the game's own). Without a `game` folder: the release build in `target` with `work/track-editor/editor-data`. Runtime command `SRTrackStartGame`. |
| **Send to game** | Collects `SR_TRACK`, checks it and sends it. Connects first when needed (the scene waits until the game answers). Errors stop the send; warnings do not. In the game the car stays where it is and the race goes on. What is only sent is seen in the editor's game alone. |
| **Save to game** | Keeps the track: the game's Rally Japan is this track from its next start on, also without the editor (`tracks/rally_japan.srts` beside `ScreamerRally.exe`; the one before stays as `.bak`). A scene that changed since it was sent is sent first and saved once it is raced; one with errors, or one the game cannot use, is not saved. The line below the buttons says what the game has: *Sent, not saved yet* or *Saved*. Grey without a connection, or when the running game is too old to save. Runtime command `SRTrackSave`. |
| **Auto-send on save** | Every Ctrl+S sends the track, while connected (it never starts a connection). |
| **Restart race** | Puts the car back on the start line (the only button that does). |
| **Validate** | Every check, everything listed in the log (also notes). Double-click a message to select the objects it is about. |
| **Save .srts...** | Writes exactly what Send transmits to a file (for `srtool track build`, bug reports, tests). |
| **Export game files...** | Asks the game to write the track's game files to a folder. |
| **Create track template** | `SR_TRACK` with every role group and example materials; missing pieces only, existing ones are kept. |
| **Tag selection as** | Role + **Move into group** (parent under that group, world position kept) or **Set srRole** (leave it where it is, the attribute gives the role) or **Clear srRole**. *None (not sent)* keeps reference objects out of the game. |
| **Materials of the selected objects** | Sets `srKind`, `srRoadKind`, `srDoubleSided` on the materials of the selected objects (or on materials selected in the Hypershade / Outliner). |
| **Log** | What happened, newest at the bottom; the game's own LOG lines in blue. Also echoed to the Script Editor. |

Every scene tool is one undo step.

**Hotkeys**: Hotkey Editor > Runtime Command Editor, category *Custom Scripts.Screamer
Rally*: `SRTrackSend`, `SRTrackSave`, `SRTrackStartGame`, `SRTrackConnect` (toggle),
`SRTrackPanel`, `SRTrackRestart`, `SRTrackValidate`. A good pair: Send on F5, Restart on F6.

## Workflow

1. **Start game** in the panel (or `ScreamerRally.exe --track-editor` yourself). It goes
   straight into a race that you drive (keyboard with the game window focused, or the controller even while
   Maya has the focus), seen from behind the car (F1-F4 change the view; Tab: autopilot).
2. In Maya: **Create track template**, model the road under `SR_TRACK|ROAD`.
3. **Connect**, **Send to game**. The road alone is a complete track: the game derives the AI
   line, start, pace notes, replay cameras and sky.
4. Grow it: scenery, materials and road kinds, the AI line, start, cameras... Send (or save
   with Auto-send on) and drive. Textures travel once: a repeat send is the geometry only.
5. **Save to game** when it is good: Rally Japan, before the Stadium in the menus, is this
   track from the game's next start on.

## Scene conventions

### Units and axes

* **One unit of Maya's current linear unit is one metre** (Preferences > Settings >
  Working Units). With Maya's default centimetres, a 10-unit-wide road is 10 m wide. The
  game's own units and its mirrored axis are the converter's business.
* Y up. The game grid ends at **±3495 m** on x and z: keep the track around the origin.

### Hierarchy and roles

Everything under one group called `SR_TRACK` (any namespace). The role of an object comes
from the topmost role group above it; below that, nesting and names are free
(`SCENERY|forest|pines|pine12`, and a gantry there may be called `start`).

| Group | Role | Contents |
|---|---|---|
| `ROAD` | road | Drivable meshes: the car drives on these only. Required. Each face's material gives its road kind. |
| `SCENERY` | scenery | Everything drawn but not driven on: terrain, walls, buildings, trees, signs. |
| `SKY` | sky | One mesh whose material's texture is the sky panorama: half a turn of the horizon (shown twice), or, at least three times as wide as high, the whole turn (shown once; its left edge is north, -Z). |
| `AI_LINE` | ailine | One closed NURBS curve in the direction of travel (the computer's cars' line, laps, progress). |
| `START` | start | One locator on the start line, **Z axis pointing in the direction of travel**. |
| `CAMERAS` | camera | Locators or cameras: replay / TV camera positions (a camera looks down its -Z, as in Maya). |
| `PACENOTES` | pacenote | Locators with an `srArrow` attribute. |

* An **`srRole`** string attribute (road, scenery, sky, ailine, start, camera, pacenote,
  none) on an object or a group overrides the group's role for everything below it;
  `none` keeps it out of the game. The panel's *Tag selection as* sets it.
* Group names ignore namespaces, case and Maya's duplicate numbers (`ROAD1` is ROAD).
* Not sent: objects outside `SR_TRACK`, objects in no role group (a warning names them),
  hidden objects (visibility, hidden display layers, draw overrides, LOD visibility) and
  intermediate objects. NURBS surfaces are not sent (Validate says so): convert them to
  polygons.
* **Instances**: an instanced shape (Edit > Duplicate Special > Instance) is sent once and
  placed many times, as the original tracks do with trees. Plain duplicates with the same
  geometry and materials are merged the same way. Per-instance material assignments work.
* Deformers, history and pivots are fine: the final shape and the world matrix are sent.

### Meshes

* Any polygons: triangles, quads, n-gons (the converter triangulates).
* The **current UV set** of each mesh. UVs may run beyond 0..1 (the converter cuts faces at
  whole-texture boundaries, because the game clamps).
* The front of a face is the side its normal points to (Maya's winding). The game draws
  one side unless the material is double-sided: Validate warns about road faces facing
  down.
* Big meshes (terrain, long walls, the road) are cut along the game's grid by the converter.

### Bridges and overpasses

The road may pass over itself (a bridge, an overpass, a spiral): each car keeps to its own
level. Keep at least **5 m** between the two road surfaces (deck to road below), and the
`START` locator away from the crossing (30-50 m: the grid is placed before a car knows its
level). The game's status line says where the bridges are. This works in this port; the
1997 game itself cannot tell the levels apart.

### Materials

Any shader. Its colour input gives the texture: `color` (lambert, blinn, phong...),
`baseColor` (standardSurface, aiStandardSurface, openPBRSurface) or `diffuseColor`; a file
(or aiImage) node directly on it, or behind utility nodes. Without a texture the material's
colour is used. Optional attributes (the panel adds them):

| Attribute | Values | Default |
|---|---|---|
| `srKind` | `auto`, `opaque`, `cutout` (alpha < 0.5 is a hole), `blend` (for now drawn as cutout) | auto: cutout when the texture has alpha below 0.5, else opaque |
| `srRoadKind` | asphalt, asphalt_worn, asphalt_snow, gravel, dirt, cobbles, grass, grass_wet, snow, earth (mud), sand, wood | asphalt (road faces only) |
| `srDoubleSided` | on / off: scenery faces show from both sides (a face with another one right behind it stays as it is; the road always has one side) | off |
| `srReflection` | day, night, tunnel, tunnel_night: what the car's windows reflect. The material is drawn nowhere, so no object needs to wear it | none |

On an object (its transform) the panel reads these too:

| Attribute | Meaning |
|---|---|
| `srName` | the name the game knows the object by, for the few it treats specially: `sprite` (a flat picture that turns to the eye), `lag` (water), `reflex` (what hangs mirrored below the water). The Maya name stays free. |
| `srDoubleSided` | on / off for this object, whatever its materials say |
| `srShade` | on: the sun (`srSun` on `SR_TRACK`) shades it |

On a group they count for everything below it that has no such attribute itself. So Extract
and Separate keep them (Maya makes the old object the group of its pieces). **Combine drops
them**: the sun's shading comes back by itself where most objects with the same pictures
have it; otherwise put the result in a group with `srShade` on. To make a picture that turns,
set `srName` to `sprite` on a flat upright card; it turns about its middle.

Any other attribute named `sr<Name>` on a material, an object or `SR_TRACK` goes to the
game as the setting `<name>` (`srArrow` -> `arrow`): new settings need no new tool.

### Textures

Anything Maya's file node reads (PNG, TGA, JPG, TIF, IFF, PSD...), any size: the panel caps
them at 1024 pixels (longest side) and the converter fits them to the game (powers of two,
at most 256 x 256, 256 colours). Paths are found like Maya does: as written, relative to the
project, next to the scene, in `sourceimages`. Textures are read once and sent once; a
changed file (saved again) is read and sent again.

* An animated picture (a waving flag) is a strip of its frames, one below the other, the first
  on top, with their number in an attribute `srFrames` on the material (Attribute Editor >
  Attributes > Add Attributes, integer). The 1024 pixels then count per frame. To see one frame
  in the viewport set the `place2dTexture`'s Repeat V to 1/N and Offset V to 1 - 1/N.
* A missing file is a warning; the faces get the file node's default colour.
* UDIM / UV-tile textures are not supported (one texture per material).
* Maya's image reader loses the colour of fully transparent pixels (they arrive black).
  Irrelevant for cut-outs; for `blend` textures, partly transparent pixels keep their colour.

### SR_TRACK attributes

The template adds `srName` (track name; default: the scene file's name), `srAuthor` and
`srSlot` (the track's number in the game's files, 8: Rally Japan's place, which the editor
always uses).

## Checks

Errors stop a send: no `SR_TRACK` (or several), no road, objects beyond the grid, a road only
a few metres across (scale), NaN coordinates or UVs, more than one AI line or start, an open AI
line, a hidden `SR_TRACK`. Warnings: missing or unreadable textures, textured faces without
UVs, road faces facing down, zero-area faces, a short AI line, several sky meshes, pace
notes without `srArrow`, unknown `srRole` / `srKind` / `srRoadKind` values, NURBS surfaces;
from the game: holes in the road, road surfaces less than 5 m apart at a bridge, the start
next to a bridge;
objects in no role group, meshes in a group for curves or locators; with Validate also
non-manifold edges and faces wound against their neighbours. Notes: n-gons (fine), objects
shaded like the others with their pictures.

## Sample track

```
"C:\Program Files\Autodesk\Maya2025\bin\mayapy.exe" tools\maya\samples\make_test_track.py
```

builds `work/track-editor/sample/test_track.ma` (plus generated textures and
`test_track.srts`): a 1 km closed loop, 10 m wide, with a hairpin, S bends and a 17 m climb
to a crest, a gravel stretch, continuous 2 m walls, terrain banks, instanced cut-out trees,
buildings, a sky panorama, an AI line, a start and four replay cameras. Every texture is
generated by the script. Open it in Maya, Connect, Send.

## From a scene file to Maya

```
"C:\Program Files\Autodesk\Maya2025\bin\mayapy.exe" tools\maya\srts_to_scene.py track.srts track.mb [--place FILE.py] [--fbx] [--force]
```

makes a Maya scene of a track that a script wrote or the game has saved (`.srts`; a saved one
has its pictures as the game shows them, small and without names): the groups and roles, every
object at its own place, shared shapes as instances, materials with their pictures (PNG files
in `<scene>_textures` beside it), the AI line, the start and all `sr*` attributes. Sending it
gives the same track. Back faces that the script made for cut-outs become `srDoubleSided`.
`--place` sorts the objects into groups (example: `RallyJapan/tools/maya_groups.py`). An
existing scene, or a folder that holds pictures already, is only replaced with `--force`.

## Tests

```
"C:\Program Files\Autodesk\Maya2025\bin\mayapy.exe" tools\maya\tests\run_tests.py [-v] [srts|link|collect|import|session|ui|reload|install]
```

Headless (no Maya window): the SRTS format, the link against a mock game server, the
collector on the sample track and on small scenes, the importer (a scene file made into a
Maya scene and collected again), the session end to end, the panel (built
offscreen with a stand-in session), the live update (on a copy of the package) and the
installer (in throwaway preferences). Prints timings.

## Troubleshooting

* **"Cannot reach the game"**: start `ScreamerRally.exe --track-editor`; same port in the
  panel; only one Maya can be connected at a time. With *Reconnect automatically* the panel
  keeps trying and sends a waiting scene as soon as the game is up.
* **"No SR_TRACK group"** / **"No road"**: Create track template, put the road under ROAD.
* **The track is tiny or huge in the game**: check Working Units; 1 unit = 1 m.
* **Black or missing textures in the game**: read the log (missing file, no UVs); a file
  node with UV tiles is not supported.
* **Faces missing in the game**: their normals face away (Mesh Display > Reverse /
  Conform), or make the material double-sided.
* **An object does not arrive**: hidden, intermediate, outside `SR_TRACK`, in no role group,
  or `srRole = none`.
* **All pictures are missing after the scene was moved**: move its folder of pictures with it
  (`<scene>_textures` beside the scene is found by its name).
* **The panel does not open**: run `import srtrack; srtrack.show()` in the Script Editor
  and read the error; check that `srtrack.mod` is in `Documents/maya/modules` and points at
  this folder.
* **After editing the package's code**: nothing to do: the package reloads itself within a
  few seconds, connection and settings kept (`srtrack.reload()` forces it).

* **Save to game is grey**: connect to the game first; a game that was built before it could
  save the track says so below the button.

## Files

```
tools/maya/
  install.mel, install.py     installer (module file, runtime commands, shelf)
  scripts/userSetup.py        start-up: runtime commands
  srtrack/                    the package
    __init__.py               show(), send(), save_to_game(), connect(), reload(), ... (shelf and hotkeys)
    reloader.py               live update: reloads the package when its files change
    conventions.py            names, roles, attributes, limits
    collect.py                Maya scene -> srts.Scene (fast: bulk API calls + numpy)
    textures.py               image files -> RGBA, hash, cache
    srts.py                   SRTS writer / reader
    validate.py               checks
    link.py                   TCP client (background thread)
    session.py                the session: link, cache, settings, actions
    tools.py                  template, tagging, material attributes
    ui.py                     the panel
    commands.py               runtime commands, shelf
  samples/make_test_track.py  sample track generator
  tests/                      run_tests.py and the tests
```
