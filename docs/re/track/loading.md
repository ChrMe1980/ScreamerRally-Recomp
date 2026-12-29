# Loading, reloading and choosing a track (STRT3FX)

How the game loads, plays, restarts and unloads a race, how a track is chosen, and what the
track editor's runtime needs to reload a race on new files, start a race on a track from
code and (later) add an eighth track. Link-time addresses (`docs/re/strt3fx.md`); disassembly
`work/game_dis.txt`. **Verified** = seen in the code and in a run; **code** = from the
disassembly only. Runs, scripts and logs: `work/agents/track-loading/` (2026-11-26, Italian
CD image, data folder `work/agents/track-loading-data`; `run.sh`, `swap.sh`, `mon.sh`,
`mkdat.py` = the archive writer of `sr-disc` in Python, `le.py` = the image's initialised
data with fixups).

## Summary

* **One race = one call of `345d0`**: it loads everything (`371f8(1)`), runs the race loop,
  restarts in place without loading (`371f8(0)`, the pause menu's Ricomincia) and, when the
  race state's bit 1 is set (Esci, end of race), **frees everything it loaded** (`3a090`) and
  returns. The next race loads again from scratch. Nothing of a track survives a race.
* **No file cache**: every archive entry is opened with `fopen` and its directory read again
  (`52ec9`); the engine's set cache (`53fda`, keyed by set name + archive file name) is
  emptied by `3a090`. Verified: a `DATA\MAP3.DAT` replaced between two races is read anew
  by the second load (its new `TRACK_DATA` values seen in memory); the restart re-reads
  nothing but that archive's directory. Pool and set slots return to the same counts after
  every race (no leak over 4 loads).
* **Reload on demand** (recommended, two runtime sites): at a race frame set
  `[13146c] |= 3` (exactly the pause menu's Esci); hook `4137c` (the return of
  `41377: call 345d0`) and, when a reload is pending, resume at `41366` (loading screen and
  `345d0` again) instead of the post-race menus. The set-up block `1435bc` (car, condition,
  transmission, laps, tool mode's one car) is kept as it is; swap the memory files in between.
  Not built here (no source edits): the experiment for it is described below; the
  game-side half (Esci, then a new `345d0` reads the new files) is verified.
* **Start a race on a track from code**: observer at `41128` (menu loop, between screens):
  menu mode `[145608]`, the track row `[13b058]` (or the track itself `[1435c0]` after the
  set-up), `[1455c0] = 0`, `[14560c] = 1`; the game's own set-up `3bfd8` and race follow.
* **An eighth track** needs new entries in five shared archives (`SOUND.DAT`,
  `GRAF2.DAT`, `MAPS2.DAT`, `GAME2.DAT` sprites, `GAME.DAT` CD tracks) and code patches for
  tables sized 7 (tyres `252dc`, menu rows `1231fc`, menu models `143a84`, records in
  `CHOICE.DAT`). Section 4.

## 1. The race's lifecycle

### Call tree

```
344d0 game main: pool [12f470] = 52158(new 4Ch, 150 slots); memory test; 36e2c start-up
      (GAME.DAT: CAR_PARAMS, CRUSCOTTI, SKILLS -> 1314b8, CD_TRACKS -> 13149c, DAMAGES, DISTANCER);
      40fe4 menu loop (the whole game); 37138 shut-down
40fe4 menu loop, per pass (4103e):
      [1454f4] = new 20h (menu picture object), resource flags 1454f8.. cleared
      41074 3b56c  CONFIG\CHOICE.DAT -> block 13b03c (8500h; defaults when missing)
      41079        first pass ([1455c0] = 430c0): CD check, intro
      41128..4114d while [1455c0]: call [1455c0]          (one menu screen; each sets the next)
      4114f        [14560c]: 0 no race, -1 replay viewer (41233.. 41265: call 345d0), else:
      412ab call 3bfd8   race set-up from the menu choices (switch on [145608] at 3d849)
      412b0              (tool mode's observer: one car, flags 8, laps 1, mode 4)
      41366 call 3d854   loading screen: GRAF2.DAT LOAD_<track+1>H.BKK + the track's records
      4136b 4b07c(12340c, 0)  the menus free their resources
      41377 call 345d0   the race (load, play, restarts, unload)
      4137c              eax != 0 and != 11D7h: fatal (exit)
      413a9..          camera / volumes -> CHOICE block; 413d1 switch [145608] (table 40fd0):
                       next menu screen; 4152c call 3b934 (CHOICE.DAT saved; tool mode: nops)
      41531            delete [1454f4]; loop unless [145604] (quit)
430c0 attract screen: its own set-up (43104..431ab), 431c9 call 345d0
```

### `345d0`: play a race (verified with observers `SR_OBSERVE=371f8,3a090,53ecb`)

* `345dc..345fa`: saves `[1436fc]`; `[131498] = 0`; `[131464] = ([143700] != 0)`.
* `34604: call 371f8(1)` — **the load**. Non-zero: leave (`3474f`).
* Loop at `34613`: `347d8` = the race loop (`34815..3492f`, one game frame per pass: keys
  `503b0`, input mapper, frame timer `4f780`, race logic `3656c` with the pause menu
  `4eae8`, physics and drawing `34c98`; leaves when `[13146c] & 1`, test at `3492f`).
* After the race loop: time attack with the ghost (flag 4, `3463a`): the ghost file is saved
  (`3af64`). Otherwise **`[13146c] & 2` leaves** (`34682`); the post-race replay
  (`[1466d0]`, `346b4..34725`) plays the race again in place with `371f8(0)` (set-up block
  saved on the stack and put back).
* `3472c..34749`: bit 1 clear: **`call 371f8(0)` — the restart** — and loop.
* Exit `3474f`: `[1436fc]` restored; when `[131460]` (not a replay / demo) a black frame with
  the "loading" sprite (`c0cfe`, `54b4c`, `3bb20(34h, 28h)`, `54b18(2)`); **`347c2: call
  3a090` — the unload**; returns the last `371f8` result (0).

The race state `[13146c]`: 80h set by the load (`37308`); bit 0 ends the race loop; bit 1
(with bit 0) ends `345d0`; 10h while paused (`4eb16`/`4edda`); 20h once racing. Writers of
bits 0/1: pause menu (`3678a: or 1` Ricomincia, `36779: or 3` Esci), post-race menu
(`4c7f9`, `4c802`), link races (`348c6`, `348db`). The frame-start observer the runtime
already has (`4f793`, in the race frame timer called at `3486b`) runs once per race frame
on the guest thread, before the loop's test at `3492f`.

### `371f8(load)`: what a load does, in order (code; file order verified with `SR_IOLOG`)

| Step | Address | Load (1) | Restart (0) |
|---|---|---|---|
| CD audio stopped | `37206: call 50ea8` | yes | yes |
| camera mode `[143734]` kept in 2..6 | `3720b` | yes | yes |
| condition override `[139708]` (always -1 in the game; -1 = keep) | `3722c` | yes | yes |
| replay buffer freed (time attack ghost only) | `37258: call 4ee6c` | — | yes |
| step 0.02 s `[1469c4]`/`[1469c8]`, counters `1466a0..1466b0` cleared | `3725d..372a6` | yes | yes |
| car records `1435cc` (108h): saved to `131520` / put back from it | `372b0..372ee` | save | restore |
| **race state `[13146c]` = 80h** | `37308` | yes | yes |
| ghost name `attack<track>` into `[143700]` (flag 4) | `3731f` | yes | yes |
| replay / ghost file `3b074([143700])`; a replay returns 11D7h | `3735c..37394` | yes | yes |
| texts `STRINGS.TXT` (`3ad50`), sound banks `GAME.DTR` and `AMBIENT<track>.DTR` from `SOUND.DAT` (`bb120`, a missing entry exits) | `373a1..37413` | yes | — |
| set-up block `1435bc` copied to `143738` (17Ch) | `37424` | yes | yes |
| mirror frame `GAME2.DAT MIRROR_H.PKC` (`c040b`) | `37496..374dc` | yes | — |
| `[13669c]` = `map<track+1>`; archive path `%s\gfx\map<n>2.dat` | `374e1..3751c` | yes | yes |
| **`DATA\MAP<n>.DAT` opened for its empty entry `NEW.SR`**: missing = "Invalid track data", exit(-1) | `37574..37598` | yes | yes |
| record / split strings (`407c0`) | `3752a..375f1` | yes | yes |
| **track loader `37c00(path, load)`** (below; with 0 it returns at once) | `37602` | yes | — |
| cameras: `new(AECh)` x 3 -> `[1296bc..1296c4]`, `251dc`: `CAMERAS<n>.MCM` | `37617..376ab` | yes | reset (`234d4`) |
| set `misc` (kind 1) from `MAP<n>2.DAT` | `376f2` | yes | — |
| track objects `39d34`, `398b8`, start lights `39acc` (`aztri`, `az1tri`) | `376f9..3770f` | load | reset |
| cars `379e4`: `382f8` places them (scene table start positions), models from `CARS<m>02.DAT` (`388ce..38a56`), reflection map `ENVP<n><c>2.DAT` (`37b0f..37b57`), replay buffer `4edf0` | `37725` | load | place |
| cameras set up (`23620`, `236a8`, `23610`), scene objects (`20b24`, `20cfc`) | `37732..37893` | yes | yes |
| race music: CD track `[13149c + 4 * track]` (`50d24`) | `3794c..37975` | yes | yes |
| timers cleared, `[50512] = 0`, `[131478] = 1` | `3797a..379d0` | yes | yes |

**Track loader `37c00(gfx path, load)`** (with `load` = 0 it returns at once, `37c14`):

1. `202d8(path, path)`: the current archive (`[128e24]`, `[128e58]`) = `C:\SR\gfx\map<n>2.dat`.
2. `39e80` text tables from `DATA\MAP<n>.DAT` `MAP<n>DAT.DTR` (each opens the archive
   again): `TRACK_DATA` -> `136520` (far distance, background, smoke colours `136534`,
   `136540`, tyre pressures `13654c`, six road kinds `136558` copied to `12eb70 + 24h * id`,
   `37cf8`), `OSTACLES` -> `138f94` (24h a row; count `[136a10]`), `ANIMATIONS` -> `13910c`
   (4Ch a row; count `[139108]`; with any, `39b6c` loads `MAP<n>.PTH` -> `[139104]`).
3. Splines `3ab00`: `<map>opp` -> `[139700]` (measured, `37e21`), `<map>ost` (only with
   obstacles) -> `[136a08]`, `<map>dir` -> `[1396fc]` (pool blocks `GAMESPLINE`).
4. `53fda("map<n>", kind 1 or 9 when the 16 MB version, `[13151c]`)`: the track's set
   (`MAP<n>.MLB` textures, `.HIC`, materials).
5. `53fda("map<n><c & 1>", 2)`: the backdrop `MAP<n><c>.BCK`, into texture memory.
6. `5340e("map<n>H"/"L")`: the world, `MAP<n>H.UNR` (pool `UNR_FILE`, `OBJ_LST`) and
   `MAP<n>H.MMP` (`[14729c]`).
7. `546bf`: `DEPTH1.DPT` / `DEPTH2.DPT` (pool `DEPTHTAB`), fog colour `54e99`.
8. Detail 2 only (`38070`): set `misc` again (cache hit), smoke models `asmoke`, `a2smoke`
   (8 + 8 per car).

Files read by an arcade race load on Rally China (6 cars, `SR_IOLOG`, run `r5`, identical
in all three loads): `GRAF2.DAT` (loading screen, 204 KB), `LOCAL.DAT`, `SOUND.DAT`
(715 KB), `GAME2.DAT`, `MAP3.DAT` (24 reads, 41 KB: `NEW.SR`, the `.DTR` three times, `.PTH`,
splines), `MAP32.DAT` (2 230 reads, 9.1 MB), `GAME2.DAT` (HUD), `LOCAL.DAT` (`GAME.TXT`),
`MAP3.DAT` (`CAMERAS3.MCM`), `MAP32.DAT` (`misc`), `CARS102.DAT` (972 KB), `ENVP302.DAT`;
then the runtime's own condition preload (`crate::conditions`: `CARS112`, `ENVP312`,
`map31`). Duration of the game's reads: about 0.3-0.6 s, 0.45-0.65 s with the runtime's
preload (real time, sampled every ~170 ms by `mon.sh`, so coarse).

### Placing the cars (`382f8`, called at `37af7` for every car, load and restart)

Code, and used by the track editor (`crate::keepcar`, verified in the running game):

* `38c34..38c6c` clear the body state (+4D8h, 25Ch bytes) and the previous step's copy
  (+734h). `38ee3..38f3b` clear laps, sectors and progress (+4A8h..+4C0h). `38f87..38f9e` set
  the place along the racing line (+C4h line, +C8h node = the line's start node
  `[[139700] + 20h]`, +CCh / +D0h the place in it as half and fraction) and its coordinates
  (`216e0`).
* `38fa3..390c0`: the first node's x, z (+4, +8; nodes of 38h bytes, count at +1Ch) into the
  query point `[12eb50]`, the nearest road point's direction (`33b6c`, eax = 0 ->
  `[12eb60]`) into the road heading +4C4h and the body heading +4E8h. `3912e..39313`: the
  car's place in the grid, behind and beside it, into the body +4D8h (x), +4E0h (z); the
  height +4DCh is -100 000. `39365..393e4` clear the lap times (+C3Ch, +C40h) and controls.
* From **`393e6`** the car (`[esp + 3d0h]`) is let down where the body is: the wheels' places
  (`2c004`), their ground (`266b8`), the springs at rest on it, the body's height and tilt
  (`2ae44`), both copies, the matrices (`2c630`). Nothing after it depends on the grid, so a
  body put elsewhere at that point stands on the road there.
* After the load the caller clears the clocks (`[1469d0]`.. since the load, `3797e..379ba`);
  the race state is 80h until `[1469d0]` passes 3 s (`34e16`), then + 20h: racing.

### `3a090`: the unload (called once, at `347c2`; code, and verified that it runs per race)

Skipped when `[139a4c]` (a replay that failed to load). Sound and mirror freed (`c0799`,
`ba3a8`, `ba5d0`), `3af50` frees `TEXT`, the three cameras `delete`d (`52d50`), scene table
freed (`20b98`, `20914`), **`53ecb` = engine unload**: `53eef` (`DEPTHTAB`), `53d52` (every
one of the 32 sets of `147420` freed, instance table `1479d4` cleared, `BCK_MTR`), `53e88`
(`OBJ_LST`, `UNR_FILE`, the MMP block `[14729c]`); 2D buffer (`bfbbd`, `c012e`), replay
buffer (`4ee6c`), splines (`3ac60` frees every `GAMESPLINE`), `22648`, CD stopped, volume.

### Memory

* **One pool, 150 slots**: `[12f470]` and `[14741c]` hold the same handler (created at
  `344eb`, verified: both peek to the same block). `52330(pool, name, size)` takes DOS memory
  below 96000h bytes, DPMI 0501h otherwise; `52795(pool, name)` frees every block of that
  name, `526ce(pool, ptr)` one block. Names: `GAMESPLINE`, `TEXT`, `REPLAY`, `OBJ_LST`,
  `UNR_FILE`, `DEPTHTAB`, `BUFFER TXTR`, `MATERIALS`, `BCK_MTR`, `PCX`, `NET_SPACE`.
  Verified (run `r5`, `SR_PEEK` of the handler every 250 frames): 17h blocks in use during
  each of four races (attract and three arcade loads), 0Dh in the menus, 2-7 in between:
  **no growth from race to race**.
* **Sets** (`147420`, 32 entries of 2Ch: +0 data, +8 name, +18h archive file name,
  +28h flag): `53fda` **reuses a set already loaded with the same name and archive file
  name** (`54066..540f0`) and ends the game with "Aumentare MAXMTRALLOC" when all 32 are
  taken (`540fb`). Freed only by `53d52` (the unload, the menus' `426e1`, `4b3a6`). The
  runtime logs "12 of the 32 set slots in use" at every load (four loads in `r5`).
* **C++ `new`/`delete`** (`5210c`/`52d50`, Watcom `malloc` `c88f0` / `free` `c89d3`):
  the three cameras (`3763a..376a6`, deleted in `3a090`), an LZW decoder of 8490h per open
  compressed entry (`53035`, freed at close `530bb`), whole unpacked text entries
  (`53059`, freed `530aa`).
* **Fixed tables, overwritten at each load** (BSS): `TRACK_DATA` `136520..13662f`, road
  kinds `12eb4c..`, obstacles `138f94` (room for 10 rows before `139104`), animations
  `13910c` (room for 20 rows before `1396fc`), spline headers, scene table `12f860`, car
  records `1296c8` (CC8h each), set-up copy `143738`. `39e80` has **no row limit**: a
  table with more rows overwrites what follows (a limit for the converter).
* **What persists between races**: the start-up data (`GAME.DAT` tables, sound driver,
  Glide), the pool, the set-up block `1435bc` (until the next set-up), the CHOICE block
  (but **reloaded from `CHOICE.DAT` at `41074` after every race**: in tool mode, where the
  save is skipped, the menu choices go back to the file's), the menu loop's variables.

### File layer and caching (verified)

* `52ec9(handle, archive path, entry, mode)`: `fopen` (`c3934`), last dword, then the
  directory read record by record (`52f21`, names XOR 3Ah), entry found by name; flag 2: an
  LZW decoder; flags 3: the entry unpacked whole. `5309d` closes (`fclose`). Watcom stdio
  reads in 4 KB blocks. Nothing is kept between two opens; one load opens `MAP3.DAT` about
  ten times.
* The runtime's VFS looks the path up again at every open (`vfs.rs`, `lookup`; a host
  file in the data folder's `C\SR\...` hides the CD's).
* Experiment `r4` (real time, keys: race on China, Ricomincia, Esci, the menus, a new race;
  `swap.sh` replaced `C\SR\DATA\MAP3.DAT` at 52 s by a rebuilt one whose `TRACK_DATA` has
  the `a2smoke` colour 225 111 99 instead of 225 215 195; observer at `37c92`, which pushes
  `[136548]`/`[136544]`): load 2 (before) `ebx=d7 edx=c3`, the restart reads only
  `MAP3.DAT`'s 4 + 260 bytes (directory, `NEW.SR`), load 3 (after) `ebx=6f edx=63`.
  **A new race load reads the files as they are at that moment.**
* For the runtime: change the files only between loads (no entry is open during a race
  frame: no reads between loads in any run), and as a whole (a load opens each archive
  many times).

## 2. Reloading the race on demand

### Why the obvious shortcuts fail (code)

* `371f8(1)` in place of the restart's `371f8(0)` (`34735`, `mov eax, ebx`): nothing is
  unloaded first, so `53fda` finds every set still loaded under the same name and archive
  and **does not read the new files**; the cameras (`new`) and the world blocks
  (`UNR_FILE`, `OBJ_LST`, `DEPTHTAB`) are allocated again (leak until the next unload).
* `3a090` + `371f8(1)` inside `345d0`: works in principle but skips `345d0`'s exit path
  (`[1436fc]`, the black frame) and needs a code patch inside the race loop's caller.
* Leaving through the menus and starting again from the menu loop (e.g. an observer at
  `41128`): the post-race code runs and `41074` reloads `CHOICE.DAT`, which in tool mode
  holds the session's first choices (car, track row), so the set-up would change.

### Recommended: Esci + hook after `41377`

1. **Trigger** (runtime, guest thread, once): in the race frame start observer (`4f793`,
   where `toolmode::race_frame` runs) `or byte [13146c], 3` — the pause menu's Esci
   (`36779: 80 0d 6c 14 13 00 03`). The frame finishes, the loop ends at `3492f`, `345d0`
   leaves at `34682` (`3472c` with the ghost flag), draws the black frame, **unloads
   (`3a090`)** and returns 0.
2. **Swap the files** at the trigger (as the in-progress `trackedit.rs` does) or in the
   hook below: nothing is open at either point.
3. **Hook at `4137c`**, 10 bytes `89 c2 85 c0 0f 84 23 00 00 00` (`mov edx, eax; test eax,
   eax; je 413a9`), a full replacement (not an observer: the bytes end in a branch):

   ```rust
   fn after_race(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
       f.edx = f.eax;                                     // mov edx, eax
       if f.eax == 0 && RELOAD.swap(false, Relaxed) {
           // optional: another track for the next load
           // wr(m, 0x1435c0, track);
           return HookResult::Resume(m.img.link(0x41366)); // loading screen, 4b07c, call 345d0
           // or m.img.link(0x41377): straight into 345d0, no loading screen
       }
       HookResult::Resume(m.img.link(if f.eax == 0 { 0x413a9 } else { 0x41386 }))
   }
   m.install_hook("race reload", 0x4137c, &[0x89, 0xc2, 0x85, 0xc0, 0x0f, 0x84, 0x23, 0, 0, 0], after_race)?;
   ```

   At `4137c` the menu loop's registers still hold `edi` = 0, `esi` = 1, `ebp` = 2 (`345d0`
   saves them), which `41366..41377` use; `[1454f4]` (the loading screen's picture object)
   is still allocated (deleted only at `41531`); `3d854` loads the menu resources it needs
   itself (`4a918(12340c)`) and `4b07c(12340c, 0)` frees them again.
4. What is kept: the set-up block `1435bc` untouched by the race (`345d0`/`3a090` write only
   `[1436fc]` back, `[1436dd]` bit 0, `[1435c4]` from the never-set override): track, car
   records, transmission, condition, laps, tool mode's one car / flags 8 / mode 4 (the
   `412b0` observer is not run again and need not be). The runtime's per-load observers
   (`37c00`: detail, condition) run again; its per-race state keyed on race state 80h
   (conditions preload, native scene, tool mode log) starts again, as in `r5`.
5. A restart without new files stays the game's own (`or byte [13146c], 1`, Ricomincia):
   cars to the grid, no file read. **Bit 0 alone never reloads** (`371f8(0)`: the track
   loader returns at once, the sets stay). And the race state is 80h after a restart too
   (`37308` runs on both paths): "first frame with state 80h" does not tell a load from a
   restart; an observer on `371f8` (`eax` = 1) or on `37c00` (`edx` = 1) does.

Failure modes (all end the game, so check the files before swapping): a missing archive or
entry (`52e58` "Cannot open main file" / "File %s not present in main file", from `bb120`,
`c07fe`, `39e80`, `53fda`), `NEW.SR` missing ("Invalid track data", `37586`), a missing
set (`53fda` -> `53f38`, "Unknown error in Engine interface"), 32 sets in use, the pool out
of slots or memory (`5220d`).

### Experiment for the user (needs the hook in a build)

With the hook above and a test trigger (e.g. `SR_RELOAD_EVERY=<frames>` setting `RELOAD`
and the Esci bits every N race frames), run `--vis-editor` on China with
`SR_DETERMINISTIC=1 SR_AUTOPILOT=1 SR_IOLOG=io.txt SR_OBSERVE=371f8,3a090,37c92
SR_PEEK="<frame>:*12f470:10,..."`:

* each reload logs `observe 0x3a090` then `observe 0x371f8 ... eax=1` (a load, not 0) with
  return address `<34609>`, and no menu screen between them in the shots;
* `io.txt` shows the full read sequence of section 1 for every reload;
* replace `C\SR\DATA\MAP3.DAT` between reloads by `work/agents/track-loading/ext/MAP3_B.DAT`
  (`a2smoke` 225 111 99): the next `37c92` shows `ebx=6f edx=63`;
* the pool count at the same race frame after each reload stays 17h (tool mode: fewer cars,
  so another constant), the log keeps "12 of the 32 set slots" (fewer with one car);
* the car, condition and one-car free laps stay (`SR_TOOLMODE_LOG`: `cars 1 flags 0x8`).

Deterministic mode works for this (no pause menu involved). Note: **the pause menu stops
virtual time** (`--keys` after it never arrive in deterministic runs; `SR_DETERMINISTIC=0`
still turns it on: the runtime only tests that the variable exists), and `SR_OBSERVE` on a
shallow function (`345d0`, `3bfd8`) crashes a real-time run (the observer reads 40 stack
dwords past the guest stack's top).

## 3. Starting a race on a track from code

The game does it itself in the attract screen (`430c0`): `[143700] = 0`, condition
`[1435c4] = 0`, cars `[1435bc] = 6`, track `[1435c0] = [1231fc + 4 * [13b0a4]]`, volumes,
`[1436dc] = 80h` (demo), detail, six car records (+0 = 0, +4 = model `n % 4`, +14h..+28h =
2 except +1Ch = -1), then `431c9: call 345d0`. A player race needs more (records' names,
player index `[1436d4]`, human players `[1436d8]`, best times, laps, flags), which the
menus' set-up `3bfd8` fills from the CHOICE block. So the robust way is to let `3bfd8` run:

* **Menu choices read by `3bfd8`**: `[13b03c]` profile p, `[13b100 + 188h * p]` the
  profile's car, `[13b048]` transmission, `[13b058]` **track row** (track =
  `[1231fc + 4 * row]`: rows 0-6 = tracks 2 3 4 5 1 0 6; track -> row 5 4 0 1 2 3 6),
  `[13b07c]` laps choice (`1231d0`: 1 3 5 10), `[13b080]` opponents' skill, `[13b084]`
  split-screen opponents, `[13b088]` time attack ghost; menu mode `[145608]` (0
  championship with `[13b068]`, 1 arcade, 2/4 time attack, 3 split screen); link `[145610]`
  = 0.
* **Trigger**: an observer at **`41128`** (`a1 70 f4 12 00`, `mov eax, [12f470]`; reached
  after `CHOICE.DAT` is loaded, at start-up after the intro and after every race, just
  before the screen loop `41132..4114d`): write the choices, `[145608]` (4 for the tool's
  free laps), then **`[1455c0] = 0`** (no screen) and **`[14560c] = 1`** (race). Next:
  `4115d`, `412ab: 3bfd8`, `412b0` (tool mode), `41366` loading screen, `41377: 345d0`.
  At start-up this skips the attract race and every menu (none of them is needed: `3bfd8`
  and `3d854` load their own resources with `4a918(12340c)`; `[1454f4]` comes from `4104f`).
* A track the menus cannot name (an eighth, index 7): write `[1435c0]` in the `412b0`
  observer after the set-up (as tool mode writes its fields); the set-up itself reads the
  track only for the records it shows (`[1436e0]`, `[1436e4]`).
* Code only; not run (needs the observer). Key scripts are the alternative without code:
  `12:ENTER,16:ENTER,20:ENTER,24:ENTER,28:ENTER,32:ENTER` (name, Arcade, first row = China,
  car, transmission, race; `docs/re/native/menus.md`), `DOWN` presses in the track list
  for the other rows; slow (about 35 s), tied to timing, and impossible past a pause menu
  in deterministic runs. After Esci in arcade mode the game returns to the track list
  ("Selezione Circuito"); three `ENTER`s start the next race (verified, `r3`-`r5`).

## 4. What an eighth track needs

Track index 7 means files `map8` (`track + '1'`). Every table found that is indexed by the
track or the menu row (code unless marked):

| What | Where | Now | With track 7 | Needed |
|---|---|---|---|---|
| Track files | `DATA\MAP8.DAT` (`MAP8OPP/DIR/OST.SPL`, `MAP8DAT.DTR`, `MAP8.PTH`, `CAMERAS8.MCM`, `NEW.SR`), `GFX\MAP82.DAT` (`MAP8H/L.MMP/.UNR`, `MAP8.MLB/.WLB/.HIC`, `MAP80/81.BCK`, `DEPTH1/2.DPT`, `MISC.*`, smoke models), `GFX\ENVP8{0,1}{1,2}.DAT` | per track | new files | the converter's output |
| Ambient sounds | `SOUND.DAT AMBIENT<track>.DTR` (`373e0..37413`: `ambient%c`, track + '0'; `bb120` exits when missing) | `AMBIENT0..6` | `AMBIENT7.DTR` missing = exit | new entry in `SOUND.DAT` (its sample ids are the ANIMATIONS' `sound_fx`) |
| Loading screen | `GRAF2.DAT LOAD_<n>H.BKK` (`3d887`, `load_%c%c.bkk`; `c07fe` exits when missing) | `LOAD_1..7 H/L` | exit | `LOAD_8H.BKK` (+`8L`) in `GRAF2.DAT` |
| Track title picture | `GAME2.DAT GAMEH.SPR` sprite `23h + track` (`3bb20` at `4cbc0`, `4d421`, `4db35`: pause / post-race) | sprites 23h..29h (288 x 100) | sprite 2Ah (another picture) | a sprite appended (id 35h) and the three `add eax, 23h` remapped |
| Tyres by track | `252f8`: `cmp eax, 6; ja` (`25327`), jump table `252dc` (7: 1 2 2 1 1 2 1) for a car record's tyre -1 (every set-up writes -1) | 7 | `[ebx+50h]` stays -1: **tyre pressure read from `[136548]`** (a smoke colour) | patch `25327` / the table |
| CD music | `CD_TRACKS` (`GAME.DAT MISC.DTR`, read once at start-up into `13149c`, `36ec4`): 3 7 5 8 2 4 9 | 7 dwords, `SKILLS` follows at `1314b8` | plays CD track `[1314b8]` (a skill value) | an 8th value overwrites `SKILLS[0]` (`39e80` has no limit): move the table or hook `3795f` |
| Menu row -> track | `1231fc` (2 3 4 5 1 0 6), read at `3c2e2`, `3c318`, `3ca08`, `3d39f`, `3d5eb`, `3d701`, `41248`, `4310a`, `48e48`.., `4ae7c`, `4af36` | 7, other data at `123218` | — | move the table (8 entries) |
| Rows shown | `[13b060] + 2` = last row (`47cf8`, `4596f`, `45bb1`, `45ed3`; `3f4ab`, `3f85c`; `48dbe`); unlock sets 4 | 0..6 | — | allow 7 (patch the `+ 2` tests or the field) |
| Track list models | `MAPS2.DAT` (`MAPS1.DAT`) `AMAP<n>-VS.3DX`, loop `4ae68..4ae7a` (`cmp ecx, 1Ch`: 7 rows) into `143a84` (8 bytes a row, `143abc` follows); a second loop `4af2b..` (`a%cplate`, `143a0c`?, `1439d4`) | 7 | — | `AMAP8-VS.3DX`, loop bounds, the row tables moved |
| Track names | `STRINGS.TXT` (`LOCAL.DAT`): WALES .. STADIUM by track (the hall of fame); the track list's names are pictures (`MENUH.SPR`, `GRAF2.DAT`) | 7 lines, then the next section | — | a new line shifts every later string id: append and remap, or a sprite |
| Records | CHOICE block: best totals `13ba30 + 20D0h * mode (0-2) + 4B0h * track + 12Ch * laps choice` (`3d988..3d9b2`; arcade `3c31f` = mode 1 at `13db00`; hall of fame `49110..`), best laps `141ca0 + 834h * mode + 12Ch * track` (`3c33f`); `CHOICE.DAT` is a fixed 8500h-byte block | 7 tracks | track 7 = the next mode's track 0 (time attack's: the best-lap table; the last best laps: past `1432fc`) | keep track 8's records elsewhere (runtime) or extend the block |
| Championship | `[13b068]` race -> `1231fc` (`3ca08`), conditions `1231e0` (7), unlocks `123064` | 7 races | — | only if track 8 joins a championship |
| Attract mode | rows `[13b0a4]` 0..3 (`431f3..43207`) | 4 | — | nothing |
| Time attack ghost | `attack%ld` with the track (`37326`) | per track | `attack7` | nothing |

Risks: the five shared archives (`SOUND.DAT`, `GRAF2.DAT`, `GAME2.DAT`, `MAPS2.DAT`,
`GAME.DAT`) must be served with extra entries for both languages (`GRAF2.DAT` and
`GAME2.DAT` differ between the Italian and English discs, `docs/re/english.md`); every
missing entry ends the game; the fixed-stride record tables corrupt silently. For the live
link alone, reusing an existing slot (as `trackedit.rs` does now, slot 3) avoids all of
this; the eighth slot is a packaging step.

## Open questions

* The reload hook and the start-from-code observer are derived from the code and from the
  key-driven equivalent (Esci, then a new set-up and `345d0`); not run as hooks (no source
  edits in this investigation).
* What the menus' resource ids 1-4 (`12340c`, `4a918` / `4b07c`, table `4b04c`) are; that
  `3d854` and `3bfd8` work with no menu screen run first is inferred from them loading the
  list themselves.
* The second track-list loop (`4aedc..`, `PLATES%c.DAT`, `a%cplate`): the disc has no
  `PLATES*.DAT`; probably unused in this build. `TKG_1..6H.BKK` in `GRAF2.DAT`: no format
  string found in the image (unused?).
* The exact load time per phase (loading screen, game reads, runtime preload) needs a
  timestamped log; the 0.3-0.6 s above comes from coarse sampling.
