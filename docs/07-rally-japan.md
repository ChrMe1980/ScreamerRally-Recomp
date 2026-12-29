# Rally Japan, the eighth track

Screamer Rally has seven tracks, numbered 0-6 in the program (Wales, Sweden, China, Canada, Italy,
Arizona, Stadium). Rally Japan is number 7 (files `MAP8...`), an option of its own
(`gameplay.rally_japan`, on by default, read at the start). Code: `crates/sr-runtime/src/japan.rs`
and its submodules; the places in the program with their original bytes are in their `sites`.
Addresses are link-time ones of `STRT3FX.EXE` (docs/re/strt3fx.md).

## What is shipped, and what comes from the player's game

`tracks/rally_japan.srts`, next to the program, is a scene: our own meshes, textures and curves
(docs/06-track-editor.md), packed by `sr_track::pack`. At every start `sr_track::compile` turns it
into the game's track files. The generic parts a track needs (smoke and tyre mark models, the
environment maps, the flying bits) are taken from the player's own copy, from China's files.
So nothing of the original is in the package, and nothing is written to disk: the files are served
from memory (`crate::vfs`).

The pictures (`tracks/japan/game/`, made by the scripts in `tracks/japan/tools/`) are added to the
player's archives as they are served: every entry of the original archives stays byte for byte.

| Archive | New |
|---|---|
| `GFX\GRAF2.DAT` | `LOAD_8H.BKK` (loading screen); in `MENUH.SPR` the lists' plate, lit and grey, the picture beside the list, the panel, the league page's plate |
| `GFX\GAME2.DAT` | in `GAMEH.SPR` the title of the result pages |
| `GFX\MAPS2.DAT` | `AMAP8-VS.3DX`, the relief on the time attack page, and its material |

If a file or a place in the program is not as expected, Japan is left out as a whole: one line in
the log, and the menus are the original ones.

## Rows and numbers

The menus know tracks by row, through the table at 1231fc. With Japan (`japan::ROWS`):

| Row | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Track | China 2 | Canada 3 | Italy 4 | Arizona 5 | Sweden 1 | Wales 0 | **Japan 7** | Stadium 6 |

Japan is always open; the Stadium, as before, once it is won. The last league of the championship
races the rows in order, so it has eight races; the first three leagues have 4, 5 and 6 and are
unchanged.

## Saves

`CONFIG\CHOICE.DAT` keeps what the original program knows. It stores the chosen row and the
records of seven tracks in arrays with no room for an eighth, so:

* the program's record routines work on tables of our own with eight tracks; the seven originals
  are copied from and to the file's block at every load and save;
* Japan's records and the choice of Japan are in `CONFIG\JAPAN.DAT`;
* in the file, row 6 is the Stadium as ever.

Before the first save of a session the file is copied to `CHOICE.BAK`.

## The computer's cars

The 1997 driver aims at a point of the AI line about 1.5 s ahead. It knows neither the walls nor what
a corner takes (`docs/re/track/data.md`, "The computer's driving"). On the originals' wide bends that
mostly works; on this road it hit a wall three times a kilometre. Japan's cars have a driver of their
own; so do those on the original tracks that somebody has practised on (docs/08-drivers.md). The game's
physics drives both, nothing is faked.

* **The way** (`sr_track::drive`, planned with the track in about 0.1 s of its own thread): how far the
  drivable surface reaches to each side of the AI line on its own level, 3.8 m less for the car; in that
  room the line that bends least; and the speed at every 2 m of it: what the bend takes, less over a
  crest in a bend (a car in the air turns on but its course does not: it lands sideways), slow enough
  to brake for what comes.
* **The practised laps** (`tracks/rally_japan.laps`, beside the scene; `sr_track::laps`): what the plan
  does not know, each car has found out by driving: how far beside the planned way to go and how fast, at
  336 places of the lap, and a few habits (how wide it slides, how soon it brakes). There is a lap for
  each car, and for its set-up in an arcade race and in the others. Without the file, or for a car
  without a lap, the plan is driven.
* **The driver** (`sr_runtime::drivers::driver`, at `28e88`, the end of the game's own driver): steers
  along the way with 2.4 s of it in view (a linear-quadratic regulator with preview, gains by speed),
  never into a slide wider than its habit, brakes before a bend and keeps the throttle open in it, goes
  round other cars with room to the walls or waits behind them, and turns round slowly when it has been
  thrown across the road. The practised speeds hold on the practised line only: beside it a car drives as
  fast as planned, and it does not pull out to pass where it would have to slow down for that. Each
  learns within seconds how its own car answers.
* **The difficulty**: the game gives each car a value for holding back (car +48h, 0-7.5, its skill table
  by difficulty; more for one that is ahead of the player). On the hardest level a car drives its
  practised lap, at most 1 % slower, also when the player is far behind; on the middle one at 76-81 % of its
  speeds, on the easiest at 57-68 % (`pace`), and these hold back on the straights too.

### Practice

`tools/perf/practice.py learn` (`sr_runtime::drivers::practice`, `SR_PRACTICE`) teaches the laps. It starts
the game without a picture, and from the race's first step on drives pieces of the lap over and over with
the routines a race step calls for a car (`2a5a0`, `266b8`, `2aad8`, `266cc`, `26598`): with the car's
record and the few numbers beside it put back, a piece is driven again exactly as before. That is the
race's own physics to the last digit, with nothing made easier, at some 9 laps a second and processor core.

A try moves the line or the speed about one place a little and drives from well before it to well after it.
It is kept if that is faster with a steady hand and with three restless ones that swing the wheel a little
(what works by a hair is worth nothing in a race); touching a wall costs more than it can win. A team of
programs works on a part of the lap each and puts its finds together every 20 s, one after the other, each
only if whole laps get faster. The laps are as fast as this search gets, not as any player's.

After the road was changed (in Maya, "Save to game") the laps still hold where it is as it was: the file
says where its places were, and where the way now runs elsewhere, and a little before and after, the car
drives as planned. The log says how much of the road it knows. Run the tool again to learn the rest; it
goes on from what is there:

```
python tools/perf/practice.py learn ScreamerRally.exe <data folder> <work folder> tracks/rally_japan.laps
```

### How cars move here

What a car does, measured in recorded races: its course turns by about 1.2 rad/s x the sine of the
slide (the angle from the course to the nose), at any speed; so a bend is limited by speed / radius =
0.6 rad/s, not by a force. With the throttle open it turns a third faster than without, braking costs
most of it. The nose turns by 1.5-5 rad/s2 x steering, more at speed.

| Six cars on Rally Japan, hardest level | the 1997 driver | as planned | practised |
|---|---|---|---|
| walls hit, per km and car | 3.1 | 0.18 | 0.14 |
| cars hit, per km and car | 1.1 | 0.20 | 0.20 |
| best laps of the six (s) | | 106-111 | 88-97 |
| three laps from the grid (s) | | 324-343 | 269-308 |

Times are the game's (its physics runs 1.1 x as fast as its clock, `docs/re/strt3fx.md`; the logs of the
practice have the physics' seconds). On the middle level the best laps are 98-106 s, on the easiest
114-128 s. Alone, a car drives its practised lap to the tenth: 88.6 s (Shield) to 97.1 s (Stratos) in an
arcade race, 87.2 to 91.9 s with the set-up of the others.

(The 1997 driver on its own tracks: 2.7 walls per km on Italy, 1.5 on Sweden.) Measured with
`tools/perf/race.py`, which races without a picture and faster than real time. A recorded race drives
the computer's cars anew, so a change to the driver counts up `drive::VERSION`: older replays of Japan
are dropped like those of another road (below).

## The start and the replays

* **The banner**: as on the seven original tracks two towers (2.1 x 2.0 x 8.7 m) stand beside the
  start line, each with a sign (8.5 x 3.5 m) that hangs over the road, open in the middle. The
  brands on the towers are made up. Pieces `A1_start_tower_L/R`, `A1_start_sign_L/R`.
* **The flags**: eight on poles from 22 m before to 27 m after the line (`A1_flagpole_1..8`,
  `A1_flag_japan_1..8`), all in the same wind. Each is a flat two-sided face with ten painted
  frames, as Rally China's (docs/06-track-editor.md, "Animated textures"); every second one uses a
  strip that begins five frames later, so neighbours do not wave in step.
* **The spectators' cheers**: places the converter finds itself, the 14 largest crowds
  (docs/06-track-editor.md, "Cheers" in the table of what is made from the scene).
* **The replay cameras**: 59, planned by the converter each time the track is made
  (docs/06-track-editor.md, "TV cameras"). Those that stand are at most 3 m above the road and show the
  houses, gates, castles and shrines with the car. `SR_TV_CAMERAS=1` shows a race through them.

## The attract mode

The demonstration race (`430c0`) went through the first three rows of the menu's list; with Japan it is
always there (`430fa`, `japan/menu.rs`). Its music is the track's song in place of the disc's title piece (track 2; `37949`):
the beat that comes with a race's GO! comes with the white flash in which the title appears, and until
then the companies' pictures go by the time, not by the game's steps, which run ahead of it. Every
ten seconds (`36607`) the camera goes on to the next car: now to the next of the Stratos and the Impreza,
and it begins with one of them (`251a6`, `37474`, `opponents.rs`).

The picture below the logo, the last page of the credits and the replays' missing bar are in
`anniversary.rs`; the picture is made by `assets/anniversary/make.py`.

## The music

`tracks/rally_japan.opus`: "Shamisen Breakout" (made with Suno), 3:12, played by
`crates/sr-runtime/src/japan/song.rs` in the place of a piece of the CD, also without a CD. It starts
over when it ends, starts again with a restart, stops where the game stops the CD's music, and follows
the game's own music volume and the one of the settings.

The setting *Audio > Rally Japan music* (`audio.rally_japan_music`), from the next race or restart on:

* `beat` (default): it begins in the countdown, about 11 s into the song, so that the beat at 13.95 s of
  the original file comes with the GO!. The song is kept with the countdown's clock: a pause in the
  countdown does not take them apart. The file's tag `BEAT` (13.565 s) says where the beat is.
* `go`: from its beginning at the GO!; `countdown`: from its beginning with the countdown, as the other
  tracks' music.

Another song: made from any file with

```
ffmpeg -i song.mp3 -map 0:a -c:a libopus -b:a 160k -map_metadata -1 -metadata BEAT=13.565 tracks/rally_japan.opus
```

(this one was also cut: `-af atrim=start=0.39:end=192.75,asetpts=PTS-STARTPTS`, the silence at both
ends). Without `BEAT` it starts at the GO!.

`SR_SONG_LOG=1` writes the countdown, `SR_NO_SOUND=1` with `SR_AUDIO_CAPTURE=file.wav` records the sound
without playing it.

## Trees and colours

* **Crossed trees** (686 of two cards at a right angle) have two pictures, `plant_<kind>` and
  `plant_<kind>_2`, one for each card: with one picture on both a tree is its own mirror image. The two
  share the column of pixels on the axis, where the cards meet, and have the same height and colours.
* **Neighbours** differ: trees near one another of one kind are turned by quarter turns (four different
  sides), some are 6 or 12 % smaller, and each kind of tree group has two pictures as well.
* **The forest** is cedar for the most part, bamboo at the bend of areas 17 and 18 and before the great
  torii. Autumn trees only between the tunnel and the great torii (areas 29 to 41) and round the golden
  pavilion.
* **The colours** are those of the Japanese countryside in summer: muted greens, dark brown wood, blue-grey
  tiles, pale stone, brown earth, and strong colour only on the gates, the blossom, the pavilion and the
  autumn stretch. The textures of the scene are in `RallyJapan_maya_textures/summer`, graded from those
  one folder up; a new one is to be graded once, like them. The people and the food stalls (`people_*`, `Y_*`)
  are not graded: they keep the strong colours of the pictures one folder up.

## Changing the track

`--track-editor` (the developer's build) races in Japan's own place with whatever Maya sends;
"Save to game" writes that scene to `tracks/rally_japan.srts`, from where every later start takes
it (docs/06-track-editor.md). `tools/package.ps1` packs the version saved last.

Best times stay when the track changes. Saved replays and the ghost of the time attack are recorded
steering, which no longer fits another road: the replays are dropped from the lists for good, also if
the older track comes back, and the last ghost is kept as `REPLAYS\ATTACK7.OLD`.
