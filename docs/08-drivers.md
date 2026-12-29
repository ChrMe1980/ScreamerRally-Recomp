# New drivers on the original tracks

The computer's cars on Rally Japan have drivers made for this version (docs/07-rally-japan.md, "The
computer's cars"): a way planned round the track, laps practised on it with every car, and a driver that
follows them with the game's own physics. The same driver races on every original track that has a file
of practised laps, `tracks/<name>.laps` (wales, sweden, china, canada, italy, arizona, stadium): all
seven. The option `gameplay.opponents` (new or 1997) gives these tracks their drivers of
1997 back; Japan always has the new ones. Code: `sr_runtime::drivers`.

## The way comes from the player's game

Nothing of an original track is in our files. When a race on it begins, the drivable triangles of the
grid in memory (list 0 of every cell, as the ground test sees them) and the AI line are read, and
`sr_track::drive::plan` makes the way from them beside the game during the countdown (about 0.6 s; kept
for the next race on that track). The laps file says how far beside that way and how fast to drive at
330 places of the lap, and in its `way` line only how many points and metres the planned way has: if
they differ (another road, or a changed planner) the laps are not used and the cars drive as planned.

`SR_WAY_OUT=FILE` writes the road (`t kind x y z ...`, metres) and the way (`p x y z course bend speed
right left`).

## Who drives a race

Replays keep what the player did; the computer's cars are driven anew. So every race on an original
track says who drives it, in the last 4 bytes of the 20 for a replay's name in the set-up block
(`[143710]`; no code reads them, 0 in every replay of the original program). The block goes into the replay
file as it is (`3afaa`, from the copy made at `37424`, where `drivers::begins` sets the number):

* 0: the drivers of 1997. All replays from before are that, and play as they were driven;
* else a number made of the laps file and `drive::VERSION`: the new drivers. After either changed such a
  replay still plays, but its other cars drive as they do today (the log says so).

Races over a link always have the drivers of 1997: both sides have to do the same sums.

## Practice

```
python tools/perf/practice.py learn ScreamerRally.exe <data folder> <work folder> tracks/sweden.laps --track sweden
```

The tool finds the track in the arcade race's list from Rally Japan, the track last raced in that data
folder. `--from plan` begins without any lap; the first one learned is where the other cars begin.

## The cars' set-up

In an arcade race the computer's cars have their set-up in the middle (2 of 0-4; some 1 for the steering).
In all others the 1997 program gives them 4 for steering, gears, front and rear, whatever the track
(`2535d`-`253a3`). On asphalt that is a little faster (docs/07-rally-japan.md), on Sweden's snow it is
much slower: practised for three rounds, the seven cars drove 106-113 s a lap with it and 88-96 s with the
one of the arcade race; the drivers of 1997 lose about 13 s a lap to it too. On the other tracks it makes
little difference before practice, and it is up to some seconds slower on Wales, so all of them practised
with the arcade set-up. Where the laps file has
laps for the arcade set-up only (`car N 0`: all seven), the computer's cars keep that set-up in every race with the
new drivers. A file with both (`car N 1`) leaves the program's choice as it is.

## Sweden

3966 m a lap; the way was planned from three kinds of road. Snow takes corners a little slower than Japan's
road (course by 1.21 x sine of the slide, there 1.36) and the bumps throw a car up more (up and down
4.9 m/s against 3.8), but not further off its course (0.090 rad/s against 0.087): the driver is the same,
and the practice, on the game's own bumps, finds out the rest.

Six cars, three laps from the grid (`tools/perf/race.py`, game's seconds):

| | walls hit, per km and car | best laps of the six (s) | three laps (s) |
|---|---|---|---|
| hardest, 1997 drivers | 2.4 | 100-150 | 308-452 |
| hardest, as planned (no practice) | 0.08 | 101-110 | 307-343 |
| hardest, practised | 0.15 | 87-95 | 266-298 |
| middle, practised | 0.03 | 98-106 | 300-325 |
| easiest, 1997 drivers | 0.9 | 108-120 | 330-368 |
| easiest, practised | 0.17 | 114-119 | 346-366 |
| championship race, hardest, 1997 drivers | 2.9 | 101-116 | 313-365 |
| championship race, hardest, practised | 0.03 | 86-94 | 268-299 |

One race each: from race to race the walls of the practised drivers vary between 0.01 and 0.17. Five
rounds of practice (`practice.py learn`, 180 s a car) were enough: the fifth won 0.1-1.2 s with the cars
that still got faster. Alone, the cars lap in 87.1 s (car 4) to 95.5 s (car 5).

## The other six

Practised the same way: three rounds with every car (Stadium four, `--drivers 18 --set-ups 0`), then the
cars that were behind or still touched a wall twice more from a faster car's lap. Six cars, three laps from
the grid, one race each; walls per km and car, and the range over the six cars of their best laps (s):

| | hardest, 1997 | hardest, new | championship race, hardest, new | middle, new | easiest, 1997 | easiest, new |
|---|---|---|---|---|---|---|
| Wales | 2.8; 85-89 | 0.16; 76-79 | 0.07; 74-79 | 0.09; 87-88 | 1.2; 93-101 | 0.00; 101-102 |
| China | 2.3; 86-94 | 0.08; 77-84 | 0.05; 77-83 | 0.03; 89-92 | 0.6; 98-106 | 0.03; 105-107 |
| Canada | 1.8; 94-99 | 0.04; 85-92 | 0.04; 86-91 | 0.10; 100-102 | 0.9; 104-112 | 0.08; 117-119 |
| Italy | 4.2; 98-104 | 0.25; 89-92 | 0.16; 87-92 | 0.15; 97-101 | 1.6; 104-112 | 0.31; 112-114 |
| Arizona | 3.4; 103-111 | 0.07; 90-96 | 0.10; 91-96 | 0.07; 102-106 | 1.8; 110-118 | 0.04; 118-120 |
| Stadium | 3.6; 79-84 | 0.10; 76-80 | 0.06; 76-80 | 0.35; 88-90 | 1.0; 88-95 | 0.34; 101-103 |

The drivers of 1997 are fast in the Stadium because they lean on its walls; without them the new ones win
only some 4 % there. On the easiest level the new drivers are slower than those of 1997 everywhere (Stadium:
by about a tenth), as on Sweden.

Practice that goes wrong throws cars out of the world. There the engine's pitch had no bounds, and with
`mixing = full` the mixer read past a short loop's end and ended the program (`sr_audio`, fixed); errors
of our own are written to `logs/runtime.log` since.
