//! The track editor's live update keeps the car's place (`docs/06-track-editor.md`).
//!
//! A new version of the track comes into the race by loading the race again
//! (`crate::toolmode::request_reload`), and the game puts every car on its start grid at each
//! load (`382f8`, `docs/re/track/loading.md`, "Placing the cars"). For a track sent while
//! driving, player 1's car is put back instead where it was:
//!
//! * [`save`], right before the reload: the body's place and heading, the laps and times, the
//!   race's clocks and state.
//! * [`place`], inside the load: an observer in the game's own placement, right after it has
//!   set the grid place ([`PLACING`]) and before it lets the car down on the road (the wheels'
//!   ground, the body's height and tilt: `393e6..394e4`). The grid place is exchanged for the
//!   saved one, so the game's own code sets the car down on the **new** road at that spot,
//!   at rest. The car's place along the racing line (its laps are counted from it) is the
//!   new line's nearest one.
//! * [`loaded`], at the first frame after it: the race's clocks go on and the start countdown
//!   does not run again.
//!
//! Where the new track has no ground under the old spot (the road was moved away), the car
//! goes to the nearest place of the racing line, if that is within [`REACH`]; farther away it
//! is another track, and the car starts on the grid.
//!
//! While such an update loads, the last picture stays on the screen ([`holding`]: the
//! game's black frame and loading picture are not shown) and the music plays on.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
/// Index of player 1's car record.
const PLAYER1: u32 = 0x1436d4;
/// Race state: 20h racing (after the start).
const RACE_STATE: u32 = 0x13146c;
const RACING: u32 = 0x20;
/// The race's clocks since the load: the frames' and the steps' time, and how far the fixed
/// steps have come (`4f863`, `35050`), four floats.
const CLOCKS: u32 = 0x1469d0;
/// The racing lines (`MAP<n>.PTH` / spline): first line's nodes (+0), their count (+1Ch).
const LINES: u32 = 0x139700;
/// The point the ground searches look at, and the road direction found (`33b6c`).
const QUERY: u32 = 0x12eb50;
const ROAD_HEADING: u32 = 0x12eb60;
const RECORD_QUERY: u32 = 0x33b6c;
/// The state of a place along a line -> its coordinates (`216e0`).
const LINE_POINT: u32 = 0x216e0;

/// In the placement `382f8`: the grid place is set, the car is not yet let down
/// (`mov eax, [esp + 3d0h]`, the car).
const PLACING: u32 = 0x393e6;
const PLACING_CAR: u32 = 0x3d0 / 4;

/// A moved road's car goes to the new line if it is this near (80 m; 300 units = 1 m).
const REACH: f64 = 24_000.0;
/// A car farther out than this has left the world (the grid ends at +-1 048 576).
const WORLD_EDGE: i32 = 1_040_000;

/// Car record fields: the body's place (integers), its heading, the road's heading, laps and
/// sectors, the progress along the line, the race and lap times with the splits.
const BODY: u32 = 0x4d8;
const HEADING: u32 = 0x4e8;
const CAR_ROAD_HEADING: u32 = 0x4c4;
const LAPS: u32 = 0x4a8;
const PROGRESS: u32 = 0x4b8;
const TIMES: u32 = 0xc3c;
/// The place along the racing line: line, node, place in the node's half (0..1), half,
/// coordinates (integers).
const LINE_STATE: u32 = 0xc4;

#[derive(Clone, Debug, PartialEq)]
struct Kept {
    body: [i32; 3],
    heading: u32,
    road: u32,
    laps: [u32; 4],
    times: [u32; 14],
    clocks: [u32; 4],
    racing: bool,
    /// Where in the lap (0..1 of the old line's nodes).
    lap_part: f64,
    /// Laps driven so far, with the part of this one (below 0: not yet over the start line).
    driven: f64,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// An update loads: from the request to the first frame of the new track.
static HOLD: AtomicBool = AtomicBool::new(false);
/// Music played when the update began (decided once: the load's commands to the CD are
/// either all left out or all carried out).
static MUSIC: AtomicBool = AtomicBool::new(false);

/// An update loads now: the last picture stays.
pub fn holding() -> bool {
    HOLD.load(Ordering::Relaxed)
}

/// An update loads now, and the music that was playing plays on.
pub fn holding_music() -> bool {
    holding() && MUSIC.load(Ordering::Relaxed)
}

fn rd(a: u32) -> u32 {
    unsafe { mem::rd32(a) }
}

fn wr(a: u32, v: u32) {
    unsafe { mem::wr32(a, v) }
}

fn f(a: u32) -> f32 {
    f32::from_bits(rd(a))
}

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_observer("car placement (track editor)", PLACING, place)
}

fn player(m: &Machine) -> Option<u32> {
    let idx = rd(m.img.link(PLAYER1));
    (idx < 8).then(|| m.img.link(CARS) + idx * CAR_SIZE)
}

/// Remember where the car is, before the race is loaded again on a new track.
pub fn save(m: &mut Machine) {
    MUSIC.store(m.cd.position().is_some() || m.cd.song != crate::japan::song::Playing::No, Ordering::Relaxed);
    let m = &*m;
    let kept = player(m).map(|car| {
        let driven = driven(m, car);
        Kept {
            body: [0, 4, 8].map(|o| rd(car + BODY + o) as i32),
            heading: rd(car + HEADING),
            road: rd(car + CAR_ROAD_HEADING),
            laps: std::array::from_fn(|k| rd(car + LAPS + 4 * k as u32)),
            times: std::array::from_fn(|k| rd(car + TIMES + 4 * k as u32)),
            clocks: std::array::from_fn(|k| rd(m.img.link(CLOCKS) + 4 * k as u32)),
            racing: rd(m.img.link(RACE_STATE)) & RACING != 0,
            lap_part: driven.rem_euclid(1.0),
            driven,
        }
    });
    let kept = kept.filter(|k| k.body[0].abs() <= WORLD_EDGE && k.body[2].abs() <= WORLD_EDGE && f32::from_bits(k.heading).is_finite());
    HOLD.store(true, Ordering::Relaxed);
    *KEPT.lock().unwrap() = kept.map(elsewhere);
}

/// `SR_KEEP_AT=FILE` (diagnostics): a file with `x y z heading lap-part` in game units; an
/// update then treats the car as if it were there (checks of places without driving to them).
fn elsewhere(mut k: Kept) -> Kept {
    let Some(text) = std::env::var_os("SR_KEEP_AT").and_then(|p| std::fs::read_to_string(p).ok()) else { return k };
    let v: Vec<f64> = text.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    if let [x, y, z, heading, part] = v[..] {
        k.body = [x as i32, y as i32, z as i32];
        k.heading = (heading as f32).to_bits();
        k.road = k.heading;
        k.lap_part = part;
        k.driven = k.laps[0] as i32 as f64 + part;
    }
    k
}

/// The race is not loaded again after all (back to the menus).
pub fn forget() {
    HOLD.store(false, Ordering::Relaxed);
    *KEPT.lock().unwrap() = None;
}

/// The racing line's nodes on the ground plane (x, z): 38h bytes each, x at +4, z at +8.
pub(crate) fn line(m: &Machine) -> Vec<[f64; 2]> {
    let lines = rd(m.img.link(LINES));
    if !mem::readable(lines, 0x24) {
        return Vec::new();
    }
    let (nodes, count) = (rd(lines), rd(lines + 0x1c));
    if count > 100_000 || !mem::readable(nodes, count * 0x38) {
        return Vec::new();
    }
    (0..count).map(|k| [rd(nodes + k * 0x38 + 4) as i32 as f64, rd(nodes + k * 0x38 + 8) as i32 as f64]).collect()
}

/// The place on a closed line nearest to a point: node, part of the way to the next node,
/// distance. Where the line passes twice within reach of it (a road over a road), the pass
/// whose place in the lap is nearer to `lap_part`.
fn nearest(line: &[[f64; 2]], p: [f64; 2], lap_part: f64) -> Option<(usize, f64, f64)> {
    let n = line.len();
    let on = |k: usize| {
        let (a, b) = (line[k], line[(k + 1) % n]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = if len2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
        (k, t, (a[0] + t * d[0] - p[0]).hypot(a[1] + t * d[1] - p[1]))
    };
    let all: Vec<_> = (0..n).map(on).collect();
    let best = all.iter().map(|c| c.2).min_by(f64::total_cmp)?;
    // within a road's width of the nearest pass
    const WIDTH: f64 = 3_600.0;
    let apart = |c: &(usize, f64, f64)| {
        let d = ((c.0 as f64 + c.1) / n as f64 - lap_part).abs();
        d.min(1.0 - d)
    };
    let near: Vec<_> = all.iter().filter(|c| c.2 <= best + WIDTH).collect();
    let pass = near.iter().min_by(|a, b| apart(a).total_cmp(&apart(b)))?;
    // the nearest place of that pass
    const PASS: f64 = 0.05;
    let same = |c: &&&(usize, f64, f64)| {
        let d = ((c.0 as f64 + c.1) - (pass.0 as f64 + pass.1)).abs() / n as f64;
        d.min(1.0 - d) <= PASS
    };
    near.iter().filter(same).min_by(|a, b| a.2.total_cmp(&b.2)).map(|c| **c)
}

/// The part of the lap (0 to 1) at the place of the line nearest to a point ([`nearest`]).
pub(crate) fn part_of(line: &[[f64; 2]], p: [f64; 2], lap_part: f64) -> Option<f64> {
    nearest(line, p, lap_part).map(|(node, t, _)| ((node as f64 + t) / line.len() as f64).rem_euclid(1.0))
}

/// How far a car (its record) has driven: laps, with the part of this one.
pub(crate) fn driven(m: &Machine, car: u32) -> f64 {
    let lines = rd(m.img.link(LINES));
    let nodes = if mem::readable(lines, 0x20) { rd(lines + 0x1c) } else { 0 };
    f(car + PROGRESS) as f64 / nodes.max(1) as f64
}

/// Where a car's body is.
pub(crate) fn body(car: u32) -> [i32; 3] {
    [0, 4, 8].map(|o| rd(car + BODY + o) as i32)
}

/// The lap count of a car that has driven `driven` laps and is now at `here` (0..1) of the
/// lap: the one that changes its way so far the least. Where the start line has moved over
/// the car, the count goes one up or down with it (no lap is counted for that).
fn laps_at(driven: f64, here: f64) -> i32 {
    if driven.is_finite() { (driven - here).round() as i32 } else { 0 }
}

/// The ground nearest in height to `y` among the surfaces under a point.
fn ground(m: &Machine, x: f64, z: f64, y: f64) -> Option<f64> {
    crate::bridges::surfaces(m, x, z).into_iter().min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))
}

/// In the game's placement of a car: player 1's goes back where it was before the update.
fn place(m: &mut Machine, fr: &mut HookFrame, tramp: u32) -> HookResult {
    let car = fr.stack(PLACING_CAR);
    if player(m) != Some(car) {
        return HookResult::Resume(tramp);
    }
    let Some(kept) = KEPT.lock().unwrap().clone() else { return HookResult::Resume(tramp) };
    // the levels of the new track's bridges, for the ground searches of this placement
    crate::bridges::race_frame(m);
    let (mut x, mut z, y) = (kept.body[0] as f64, kept.body[2] as f64, kept.body[1] as f64);
    let nodes = line(m);
    let Some((node, part, dist)) = nearest(&nodes, [x, z], kept.lap_part) else {
        return start_line(tramp, "the new track has no racing line");
    };
    let (mut heading, mut road) = (kept.heading, kept.road);
    // ground under the car's middle, or at least under two of four points around it
    const AROUND: f64 = 250.0;
    let mut level = ground(m, x, z, y);
    if level.is_none() {
        let around: Vec<f64> = [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]].iter().filter_map(|d| ground(m, x + AROUND * d[0], z + AROUND * d[1], y)).collect();
        level = (around.len() >= 2).then(|| around[0]);
    }
    let mut moved = false;
    if level.is_none() {
        if dist > REACH {
            return start_line(tramp, "the new track does not come near the car's place");
        }
        let (a, b) = (nodes[node], nodes[(node + 1) % nodes.len()]);
        (x, z) = (a[0] + part * (b[0] - a[0]), a[1] + part * (b[1] - a[1]));
        level = ground(m, x, z, y);
        if level.is_none() {
            return start_line(tramp, "the new track has no ground near the car's place");
        }
        // along the road, as the grid does it
        wr(m.img.link(QUERY), x as i32 as u32);
        wr(m.img.link(QUERY) + 4, y as i32 as u32);
        wr(m.img.link(QUERY) + 8, z as i32 as u32);
        if unsafe { crate::guest::call_guest(m, m.img.link(RECORD_QUERY), 0, 0, 0, 0) } != 0 {
            heading = rd(m.img.link(ROAD_HEADING));
            road = heading;
        }
        moved = true;
    }
    let level = level.unwrap_or(y);
    let at = [x as i32, level as i32, z as i32];
    for (k, v) in at.into_iter().enumerate() {
        let k = 4 * k as u32;
        wr(car + BODY + k, v as u32);
        wr(car + LINE_STATE + 0x10 + k, v as u32);
        wr(m.img.link(QUERY) + k, v as u32);
    }
    wr(car + HEADING, heading);
    wr(car + CAR_ROAD_HEADING, road);
    let here = (node as f64 + part) / nodes.len() as f64;
    let laps = laps_at(kept.driven, here);
    for (k, v) in kept.laps.into_iter().enumerate() {
        wr(car + LAPS + 4 * k as u32, if k == 0 { laps as u32 } else { v });
    }
    for (k, v) in kept.times.into_iter().enumerate() {
        wr(car + TIMES + 4 * k as u32, v);
    }
    // the place along the new racing line, and the progress it means
    let state = car + LINE_STATE;
    let half = part >= 0.5;
    wr(state, 0);
    wr(state + 4, node as u32);
    wr(state + 8, ((2.0 * part - half as u32 as f64).min(0.99) as f32).to_bits());
    wr(state + 0xc, half as u32);
    unsafe { crate::guest::call_guest(m, m.img.link(LINE_POINT), rd(m.img.link(LINES)), state, 0, 0) };
    let progress = (laps as f64 * nodes.len() as f64 + node as f64 + part) as f32;
    wr(car + PROGRESS, progress.to_bits());
    crate::info!(
        "track editor: the car stays at x {} z {} (height {} -> {}){}",
        at[0],
        at[2],
        kept.body[1],
        at[1],
        if moved { ", put on the moved road" } else { "" }
    );
    HookResult::Resume(tramp)
}

fn start_line(tramp: u32, why: &str) -> HookResult {
    crate::info!("track editor: {why}: the car starts on the grid");
    *KEPT.lock().unwrap() = None;
    HookResult::Resume(tramp)
}

/// The first race frame after a load: the race goes on (its clocks, no new countdown).
/// True when the car kept its place.
pub fn loaded(m: &Machine) -> bool {
    HOLD.store(false, Ordering::Relaxed);
    let Some(kept) = KEPT.lock().unwrap().take() else { return false };
    for (k, v) in kept.clocks.into_iter().enumerate() {
        wr(m.img.link(CLOCKS) + 4 * k as u32, v);
    }
    if kept.racing {
        let a = m.img.link(RACE_STATE);
        wr(a, rd(a) | RACING);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square lap of 400 nodes, 100 units apart, whose last quarter passes over the first.
    fn crossing() -> Vec<[f64; 2]> {
        let mut v = Vec::new();
        for k in 0..100 {
            v.push([k as f64 * 100.0, 0.0]);
        }
        for k in 0..100 {
            v.push([10_000.0, k as f64 * 100.0]);
        }
        for k in 0..50 {
            v.push([10_000.0 - k as f64 * 100.0, 10_000.0]);
        }
        for k in 0..150 {
            v.push([5_000.0, 10_000.0 - k as f64 * 100.0]);
        }
        v
    }

    #[test]
    fn nearest_place_on_the_line() {
        let line = crossing();
        let (k, t, d) = nearest(&line, [2_030.0, 250.0], 0.05).unwrap();
        assert_eq!((k, (t * 100.0).round() as i32, d.round() as i32), (20, 30, 250));
        // behind the first node: the closing stretch of the lap is far away here
        let (k, _, d) = nearest(&line, [-300.0, 0.0], 0.0).unwrap();
        assert_eq!((k, d.round() as i32), (0, 300));
        assert!(nearest(&[], [0.0, 0.0], 0.0).is_none());
    }

    #[test]
    fn the_start_line_may_move_over_the_car() {
        // nothing moved: on the grid (before the line), in the first and in the third lap
        assert_eq!(laps_at(-0.001, 0.999), -1);
        assert_eq!(laps_at(0.4, 0.4), 0);
        assert_eq!(laps_at(2.9, 0.9), 2);
        // just over the line, the line moves in front of the car; and the other way round
        assert_eq!(laps_at(0.002, 0.998), -1);
        assert_eq!(laps_at(3.002, 0.998), 2);
        assert_eq!(laps_at(-0.002, 0.003), 0);
        // the first frame after a load: the game has not yet counted (0 laps, at 0), the car
        // stands before the line
        assert_eq!(laps_at(0.0, 0.998), -1);
        assert_eq!(laps_at(f64::NAN, 0.5), 0);
    }

    #[test]
    fn a_crossing_keeps_the_road_the_car_is_on() {
        let line = crossing();
        // at the crossing (5000, 0): node 50 of the first road, node 350 of the second
        let (k, ..) = nearest(&line, [5_040.0, 20.0], 50.0 / 400.0).unwrap();
        assert_eq!(k, 50);
        let (k, ..) = nearest(&line, [5_040.0, 20.0], 350.0 / 400.0).unwrap();
        assert!((349..=350).contains(&k), "{k}");
    }
}
