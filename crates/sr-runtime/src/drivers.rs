//! The computer's drivers, made for this version (`driver`): on Rally Japan always, on the original
//! tracks whose laps have been practised (`tracks/<name>.laps`) if the player wants them
//! (option `gameplay.opponents`; the other choice is the game's own drivers of 1997).
//!
//! A driver follows a way planned for the track (`sr_track::drive`) as it was practised with its
//! car (`practice`, `sr_track::laps`). Japan's way comes with the track. An original track's is
//! planned from the road the game has in memory once the track is loaded: the drivable polygons
//! and the AI line (nothing of them is in our files; a laps file only says how far beside the
//! planned way and how fast to drive).
//!
//! **Saved replays** hold what the player did, not where the cars went: the computer's cars are
//! driven anew. So the race says who drives it, in the set-up block that the game keeps with
//! every replay ([`STAMP`]): 0, as in every replay from before, for the drivers of 1997.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use sr_track::border::Coverage;
use sr_track::drive::{self, Way};
use sr_track::geom::Poly;
use sr_track::laps::Laps;

use crate::Machine;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{self, Site, observer};

pub mod driver;
pub mod practice;

/// The original tracks by number, as their laps files are called.
const NAMES: [&str; 7] = ["wales", "sweden", "china", "canada", "italy", "arizona", "stadium"];

const RACE_TRACK: u32 = 0x1435c0;
const RACE_FLAGS: u32 = 0x1436dc;
/// Race flags: over a serial link or a network (both sides have to do the same sums), time attack
/// (its "replay" is the ghost).
const LINKED: u32 = 0x30;
const TIME_ATTACK: u32 = 4;
/// The last 4 of the 20 bytes for a replay's name in the race's set-up block: no name is that long,
/// and nothing else reads or writes them (0 in the replays of the original game).
const STAMP: u32 = 0x143710;
/// The loader is about to copy the set-up block to where a replay is saved from; a replay to be shown has
/// been read by then ([`IS_REPLAY`]), its set-up block with it.
const SET_UP_COPIED: u32 = 0x37424;
const IS_REPLAY: u32 = 0x131474;
/// Where a car of the computer (its record in ebx, its set-up in ecx) gets, in all but arcade races, one
/// fixed set-up (steering, gears, front and rear: 4 of 0-4, the middle being 2) on every track; on
/// Sweden's snow every car is some 15 s a lap slower with it. [`SET_UP_GIVEN`]: past that.
const SET_UP: u32 = 0x2535d;
const SET_UP_GIVEN: u32 = 0x253a9;

/// The ways of a track: as planned, and as practised (a car's number, its set-up, its way).
#[derive(Default)]
pub struct Ways {
    pub plan: Option<Arc<Way>>,
    pub taught: Vec<(u32, u32, Arc<Way>)>,
}

impl Ways {
    pub fn new(name: &str, plan: Option<Arc<Way>>, laps: Option<&Laps>) -> Ways {
        let (Some(way), Some(laps)) = (&plan, laps) else { return Ways { plan, taught: Vec::new() } };
        let (cars, known) = laps.on(way);
        crate::info!("{name}: {} practised laps, {known} % of the road is as it was then", cars.len());
        // (hardly any of it: another track)
        let taught = if known < 30 { Vec::new() } else { cars.iter().map(|c| (c.car, c.set_up, Arc::new(way.bent(&c.lap)))).collect() };
        Ways { plan, taught }
    }

    /// The lap practised with a car: with its own set-up, or at least with the other one.
    fn taught(&self, car: u32, set_up: u32) -> Option<Arc<Way>> {
        let of = |s: Option<u32>| self.taught.iter().find(|(c, u, _)| *c == car && s.is_none_or(|s| s == *u)).map(|t| t.2.clone());
        of(Some(set_up)).or_else(|| of(None))
    }
}

/// Reads a file of practised laps, with a number that is another one for other laps (0: none).
pub fn read_laps(name: &str, path: &Path) -> (Option<Laps>, u64) {
    let Ok(text) = std::fs::read_to_string(path) else { return (None, 0) };
    match Laps::parse(&text) {
        Ok(laps) => (Some(laps), text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))),
        Err(e) => {
            crate::warn!("{name}: {}: {e}", path.display());
            (None, 0)
        }
    }
}

/// An original track's practised laps, and what races driven with them are stamped with.
struct Practised {
    laps: Laps,
    stamp: u32,
}

/// What `STAMP` says of races with these laps: never 0.
fn stamp_of(laps: u64) -> u32 {
    let h = (laps ^ drive::VERSION as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (h >> 32) as u32 | 1
}

static PRACTISED: Mutex<[Option<Practised>; 7]> = Mutex::new([const { None }; 7]);
/// The ways of the track loaded last; `None`: its cars have the drivers of 1997.
static RACE: Mutex<Option<Arc<Ways>>> = Mutex::new(None);
/// The new drivers drive this race, if there is a way for them.
static AT_WORK: AtomicBool = AtomicBool::new(false);
/// A track was loaded: its way is still to be planned (its number + 1).
static LOADED: AtomicU32 = AtomicU32::new(0);

fn rd(m: &Machine, link: u32) -> u32 {
    unsafe { mem::rd32(m.img.link(link)) }
}

/// An original track's way, being planned beside the game while its race counts down.
struct Planning {
    track: usize,
    plan: std::thread::JoinHandle<Option<Way>>,
}

static PLANNING: Mutex<Option<Planning>> = Mutex::new(None);
/// The ways of the original track raced last (a track is the same every time).
static LAST: Mutex<Option<(usize, Arc<Ways>)>> = Mutex::new(None);

/// The ways of the race under way, if the new drivers drive it; none before the start.
fn ways(m: &Machine) -> Option<Arc<Ways>> {
    if !AT_WORK.load(Ordering::Relaxed) || rd(m, driver::RACE_STATE) & driver::RACING == 0 {
        return None;
    }
    if let Some(p) = PLANNING.lock().unwrap().take() {
        let name = NAMES[p.track];
        let plan = p.plan.join().ok().flatten();
        if plan.is_none() {
            crate::warn!("{name}: no way for the computer's cars can be planned: they drive as in 1997");
        }
        let long = plan.as_ref().map_or(0.0, |w| w.points.len() as f32 * w.step);
        let ways = Arc::new(Ways::new(name, plan.map(Arc::new), PRACTISED.lock().unwrap()[p.track].as_ref().map(|p| &p.laps)));
        crate::info!("{name}: the computer's cars have a way of {long:.0} m");
        *LAST.lock().unwrap() = Some((p.track, ways.clone()));
        *RACE.lock().unwrap() = Some(ways);
    }
    RACE.lock().unwrap().clone()
}

/// Who drives a race: `mine` is the stamp of the new drivers there (0: there are none), `replay`
/// that of the replay to be shown. Gives whether they drive, and the race's stamp.
fn who(mine: u32, replay: Option<u32>) -> (bool, u32) {
    match replay {
        // (by other laps than today's: they come nearer to it than the old drivers)
        Some(stamp) => (mine != 0 && stamp != 0, stamp),
        None => (mine != 0, mine),
    }
}

/// At every load and restart of a race, before its set-up is kept for the replay.
fn begins(m: &Machine) {
    let (track, flags) = (rd(m, RACE_TRACK), rd(m, RACE_FLAGS));
    if track >= 7 {
        // Japan: its replays are only kept as long as they fit (`japan::records`)
        AT_WORK.store(true, Ordering::Relaxed);
        return;
    }
    let mine = if flags & LINKED != 0 { 0 } else { PRACTISED.lock().unwrap()[track as usize].as_ref().map_or(0, |p| p.stamp) };
    let replay = (rd(m, IS_REPLAY) != 0 && flags & TIME_ATTACK == 0).then(|| rd(m, STAMP));
    let (new, stamp) = who(mine, replay);
    if replay.is_some_and(|s| s != 0 && s != mine) {
        crate::warn!("this replay was driven by other drivers than today's: it will not show the same race");
    }
    AT_WORK.store(new || practice::wanted(), Ordering::Relaxed);
    unsafe { mem::wr32(m.img.link(STAMP), stamp) };
}

/// Whether the computer's cars keep the set-up of an arcade race on this track in the other races too:
/// where the new drivers have practised with that one only.
fn one_set_up(m: &Machine) -> bool {
    let track = rd(m, RACE_TRACK) as usize;
    track < NAMES.len()
        && AT_WORK.load(Ordering::Relaxed)
        && !practice::wanted()
        && PRACTISED.lock().unwrap()[track].as_ref().is_some_and(|p| p.laps.cars.iter().all(|c| c.set_up == 0))
}

/// At the track loader's entry when it loads (not at a restart, which keeps the track).
pub fn track_loading(m: &Machine) {
    let track = rd(m, RACE_TRACK);
    *RACE.lock().unwrap() = if track >= 7 { crate::japan::ways() } else { None };
    LOADED.store(if track < 7 { track + 1 } else { 0 }, Ordering::Relaxed);
}

/// Once per race frame, before its steps: after a load an original track's way is planned, if
/// anybody is to drive it.
pub fn race_frame(m: &Machine) {
    if LOADED.load(Ordering::Relaxed) == 0 || !AT_WORK.load(Ordering::Relaxed) {
        return;
    }
    let track = LOADED.swap(0, Ordering::Relaxed) as usize - 1;
    *PLANNING.lock().unwrap() = None;
    if let Some((_, ways)) = LAST.lock().unwrap().as_ref().filter(|(t, _)| *t == track) {
        *RACE.lock().unwrap() = Some(ways.clone());
        return;
    }
    let Some(line) = crate::road::read(m) else { return };
    let line: Vec<[f64; 2]> = line.iter().map(|p| p.map(|v| v as f64)).collect();
    let road = crate::bridges::road(m);
    *PLANNING.lock().unwrap() = Some(Planning { track, plan: std::thread::spawn(move || plan(&line, &road)) });
}

/// The way round a track with that AI line and road.
fn plan(line: &[[f64; 2]], road: &[Poly]) -> Option<Way> {
    let way = drive::plan(line, &Coverage::new(road));
    // diagnostics: the road (triangles, its kind as material) and the way, in metres
    if let Some(path) = std::env::var_os("SR_WAY_OUT") {
        let mut t = String::new();
        for p in road {
            t += &format!("t {} {}\n", p.mat, p.p.iter().flatten().map(|v| format!("{:.2}", v / 300.0)).collect::<Vec<_>>().join(" "));
        }
        for p in way.iter().flat_map(|w| &w.points) {
            t += &format!("p {} {} {} {} {} {} {} {}\n", p.at[0] / 300.0, p.at[1] / 300.0, p.at[2] / 300.0, p.course, p.bend, p.speed, p.right, p.left);
        }
        let _ = std::fs::write(path, t);
    }
    way
}

pub fn sites() -> Vec<Site> {
    let mut sites = driver::sites();
    sites.push(observer("who drives", SET_UP_COPIED, &[0xb9, 0x7c, 1, 0, 0], |m, _, tramp| {
        begins(m);
        HookResult::Resume(tramp)
    }));
    sites.push(observer("the computer's cars' set-up on snow", SET_UP, &[0xf6, 5, 0xdc, 0x36, 0x14, 0, 1], |m, f, tramp| {
        if !one_set_up(m) {
            return HookResult::Resume(tramp);
        }
        // as in an arcade race: all in the middle, but for the 1 that some cars were just given
        if unsafe { mem::rd32(f.ecx) } != 1 {
            unsafe { mem::wr32(f.ecx, 2) };
        }
        for at in [4, 0xc, 0x10] {
            unsafe { mem::wr32(f.ecx + at, 2) };
        }
        HookResult::Resume(m.img.link(SET_UP_GIVEN))
    }));
    sites
}

/// `laps`: the folder with the practised laps of the original tracks; `None`: those keep their
/// drivers of 1997.
pub fn install(m: &mut Machine, laps: Option<&Path>) -> Result<(), String> {
    let sites = sites();
    if let Err(e) = sites::check_all(&m.img, &sites) {
        crate::warn!("the computer's cars drive as in 1997: {e}");
        return Ok(());
    }
    sites::apply(m, &sites)?;
    let Some(folder) = laps else { return Ok(()) };
    let mut practised = PRACTISED.lock().unwrap();
    for (name, p) in NAMES.iter().zip(practised.iter_mut()) {
        let (laps, number) = read_laps(name, &folder.join(name).with_extension("laps"));
        *p = laps.map(|laps| Practised { laps, stamp: stamp_of(number) });
    }
    let names: Vec<&str> = NAMES.iter().zip(practised.iter()).filter(|(_, p)| p.is_some()).map(|(n, _)| *n).collect();
    crate::info!("new drivers on the original tracks: {}", if names.is_empty() { "none".into() } else { names.join(", ") });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_has_the_drivers_it_was_driven_by() {
        let mine = stamp_of(12345);
        assert!(mine != 0 && mine != stamp_of(12346));
        // a race
        assert_eq!(who(mine, None), (true, mine));
        assert_eq!(who(0, None), (false, 0));
        // a replay from before, and one of today's
        assert_eq!(who(mine, Some(0)), (false, 0));
        assert_eq!(who(mine, Some(mine)), (true, mine));
        // with the drivers of 1997 chosen there is nobody else; what was saved stays in it
        assert_eq!(who(0, Some(mine)), (false, mine));
    }
}
