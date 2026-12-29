//! Rally Japan, an eighth track made for this version (option `gameplay.rally_japan`;
//! docs/07-rally-japan.md).
//!
//! The game numbers its tracks 0-6 (Wales, Sweden, China, Canada, Italy, Arizona, Stadium) and
//! reads number n from `MAP<n+1>...`. Japan is number 7, files `MAP8...`. In the menus it comes
//! after the six rallies and before the Stadium, which always stays the last one: row 6 is Japan,
//! row 7 the Stadium ([`ROWS`]).
//!
//! * [`files`]: its files are made at every start from our own scene (`tracks/rally_japan.srts`, sent from
//!   Maya) and pieces of the player's own game; the menus' pictures are added to the game's archives.
//!   Nothing is written to disk.
//! * [`records`]: best times and laps of eight tracks in tables of our own; the player's `CHOICE.DAT`
//!   keeps exactly what the original game knows, Japan's own times are in `CONFIG\JAPAN.DAT`.
//! * [`race`]: tyres, music, spectators and the title of a race there.
//! * [`song`]: its own music.
//! * [`menu`]: the lists of tracks and the hall of fame with eight rows.
//! * [`championship`]: the last league has eight races, Japan the seventh.
//! * [`sight`]: what of it is drawn, from where.
//!
//! How the computer's cars drive there: `crate::drivers`.
//!
//! Every place in the program and every file is checked before the first one is touched; if
//! anything differs the game stays as it is, without Japan.
//!
//! The track editor (`crate::trackedit`) puts what Maya sends in Japan's place.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sr_track::areas::Areas;
use sr_track::laps::Laps;
use sr_track::compile::{Build, Dust, Panorama};

use crate::Machine;
use crate::drivers::Ways;
use crate::mem;
use crate::sites::{self, Site};

pub mod championship;
pub mod files;
pub mod menu;
pub mod race;
pub mod records;
pub mod sight;
pub mod song;

/// Its number (`[1435c0]`), and the one in its files' names.
pub const TRACK: u32 = 7;
pub const MAP: u32 = TRACK + 1;
/// The original track whose generic files it uses (China's).
pub const TEMPLATE: u32 = 3;
/// The menus' rows (also the races of the last league): Japan's, and the Stadium's after it.
pub const ROW: u32 = 6;
pub const STADIUM_ROW: u32 = 7;
/// Row -> track, for the program's table at 1231fc (which ends with the Stadium in row 6).
pub const ROWS: [u32; 8] = [2, 3, 4, 5, 1, 0, TRACK, 6];

/// The race's track.
const RACE_TRACK: u32 = 0x1435c0;

/// The numbers of Japan's pictures in the game's archives, as served with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sprites {
    /// `MENUH.SPR`: the lists' plate, lit and grey; the picture beside the list; the panel of the
    /// time attack and of the championship's next race (in the game's language); the league page's
    /// plate.
    pub plate: u32,
    pub plate_grey: u32,
    pub preview: u32,
    pub panel: u32,
    pub league: u32,
    /// `GAMEH.SPR`: the title of the result pages.
    pub title: u32,
}

/// Memory the program is pointed at (addresses there).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tables {
    /// [`ROWS`].
    pub rows: u32,
    /// The championship's conditions by race: [`championship::CONDITIONS`].
    pub conditions: u32,
    /// Best times and laps of eight tracks ([`records`]).
    pub records: u32,
    /// "JAPAN", with a zero after it.
    pub name: u32,
    /// The league page's eighth plate: where it is, then where it goes ([`championship`]).
    pub plate: u32,
}

impl Tables {
    /// In the guest's memory, filled.
    fn new() -> Result<Tables, String> {
        let table = |bytes: &[u8], size: usize| -> Result<u32, String> {
            let at = mem::alloc_guest(size as u32).ok_or("no memory for the tables")?;
            unsafe { mem::slice_mut(at, size as u32) }.fill(0);
            unsafe { mem::slice_mut(at, bytes.len() as u32) }.copy_from_slice(bytes);
            Ok(at)
        };
        let words = |w: &[u32]| w.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        Ok(Tables {
            rows: table(&words(&ROWS), 32)?,
            conditions: table(&words(&championship::CONDITIONS), 32)?,
            records: table(&[], records::SIZE as usize)?,
            name: table(b"JAPAN\0", 16)?,
            plate: table(&[], 24)?,
        })
    }
}

/// The part of the machine's state that is Japan's.
#[derive(Default)]
pub struct Japan {
    /// It is in the game.
    pub on: bool,
    pub sprites: Sprites,
    pub tables: Tables,
    pub records: records::State,
}

/// What the original files have no place for, of the track in place.
pub struct Extras {
    /// Per road kind: what the wheels throw up.
    pub dust: Vec<Dust>,
    /// The sky of a whole turn.
    pub panorama: Option<Panorama>,
    pub areas: Areas,
    /// What can be seen from where ([`sight`]).
    pub sight: Option<Arc<sr_track::sight::Table>>,
    /// How the computer's cars drive (`crate::drivers`).
    pub ways: Arc<Ways>,
}

/// Of the files in place, for the next race; and of the race loaded last (the track editor can put
/// a new track in place while the one before it is still raced).
static READY: Mutex<Option<Arc<Extras>>> = Mutex::new(None);
static RACE: Mutex<Option<Arc<Extras>>> = Mutex::new(None);
/// The race loaded last is on Japan.
static ON: AtomicBool = AtomicBool::new(false);

/// The practised laps (`<program>\tracks\rally_japan.laps`).
static LAPS: Mutex<Option<Laps>> = Mutex::new(None);

/// Reads the practised laps; gives a number that is another one for other laps. Without them the
/// computer's cars drive the way as planned.
fn read_laps(scene: &std::path::Path) -> u64 {
    let (laps, number) = crate::drivers::read_laps("Rally Japan", &scene.with_extension("laps"));
    if laps.is_none() {
        crate::info!("Rally Japan: no practised laps: the computer's cars drive as planned");
    }
    *LAPS.lock().unwrap() = laps;
    number
}

/// `build`'s files are in place: races loaded from now on are on it.
pub fn set_ready(build: &Build) {
    let extras = Extras { dust: build.dust.clone(), panorama: build.panorama.clone(), areas: build.areas.clone(), sight: build.sight.clone(), ways: Arc::new(Ways::new("Rally Japan", build.way.clone(), LAPS.lock().unwrap().as_ref())) };
    sight::look(build.sight.clone());
    *READY.lock().unwrap() = Some(Arc::new(extras));
}

/// At the track loader's entry when it loads (not at a restart, which keeps the track).
pub fn track_loading(m: &Machine) {
    let on = m.japan.on && unsafe { mem::rd32(m.img.link(RACE_TRACK)) } == TRACK;
    *RACE.lock().unwrap() = if on { READY.lock().unwrap().clone() } else { None };
    ON.store(on, Ordering::Relaxed);
}

/// The race is on Japan (in the menus: the last one was).
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn race_extras() -> Option<Arc<Extras>> {
    RACE.lock().unwrap().clone()
}

/// How the computer's cars drive on it, if the race is there.
pub fn ways() -> Option<Arc<Ways>> {
    Some(race_extras()?.ways.clone())
}

/// Per road kind id: what the wheels throw up; empty on the original tracks.
pub fn dust() -> Vec<Dust> {
    race_extras().map(|e| e.dust.clone()).unwrap_or_default()
}

/// The race's whole-turn sky, by day or by night: width, height, RGBA.
pub fn panorama(night: bool) -> Option<(u32, u32, Vec<u8>)> {
    race_extras()?.panorama.as_ref().map(|p| (p.width, p.height, p.pixels[night as usize].clone()))
}

/// The numbered area of the race's track at this point.
pub fn area(at: [f32; 3]) -> Option<String> {
    race_extras()?.areas.at(at).map(str::to_string)
}

/// The scene Japan is made from (`<program>\tracks\rally_japan.srts`), where the track editor
/// saves it too.
static SCENE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn scene_path() -> Option<PathBuf> {
    SCENE.lock().unwrap().clone()
}

/// Every place in the program that Japan changes.
pub fn sites(t: &Tables) -> Vec<Site> {
    [records::sites(t), race::sites(t), menu::sites(t), championship::sites(t), song::sites()].concat()
}

/// Put Japan into the game. Must follow `crate::unlock::install` (its redirected save keeps Japan
/// out of the progress file) and `crate::extracars::install` (the archives with the cars in them get
/// Japan's pictures too).
pub fn install(m: &mut Machine, scene: Option<PathBuf>) -> Result<(), String> {
    records::mend_progress(m);
    let Some(scene) = scene else { return Ok(()) };
    *SCENE.lock().unwrap() = Some(scene.clone());
    if let Err(e) = put_in(m, &scene) {
        crate::warn!("Rally Japan is not available: {e}");
    }
    Ok(())
}

fn put_in(m: &mut Machine, scene: &std::path::Path) -> Result<(), String> {
    if !m.unlock.enabled {
        return Err("the progress file cannot be kept clear of it".into());
    }
    let tables = Tables::new()?;
    let sites = sites(&tables);
    sites::check_all(&m.img, &sites)?;
    let read = |name: &str| m.vfs.read_all(&format!("{}\\{name}", crate::vfs::INSTALL_DIR));
    let made = files::make(&read, scene)?;
    // everything is there: from here on nothing can fail
    sites::apply(m, &sites)?;
    crate::vfs::add_extended_files(made.files);
    let laps = read_laps(scene);
    set_ready(&made.build);
    m.japan.on = true;
    song::load(scene);
    m.japan.sprites = made.sprites;
    m.japan.tables = tables;
    // (a recorded race drives the computer's cars anew: with other laps it is another race)
    m.japan.records.fingerprint = made.fingerprint ^ laps;
    crate::info!("Rally Japan: {} ({:?})", made.build.summary, made.sprites);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_apart() {
        let sites = [sites(&Tables::default()), crate::drivers::sites()].concat();
        assert_eq!(sites::apart(&sites), Ok(()));
    }
}
