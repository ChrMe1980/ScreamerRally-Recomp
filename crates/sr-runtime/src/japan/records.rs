//! Best times and laps of eight tracks, and the progress file kept as the original game knows it.
//!
//! The records lie in the progress block (`crate::unlock`), which the game reads from
//! `CONFIG\CHOICE.DAT` before its menus and writes back at their end, after every race: per mode and
//! track lists of fifteen places, for seven tracks. An eighth track's would fall on the next mode's
//! first track, and in the time attack on the set-up of the race itself. So everything that reads
//! or writes a record, but for that load and that save, is pointed at tables of our own with room
//! for eight ([`sites`]), and at the load and the save the seven tracks' records are carried over
//! ([`loaded`], [`saving`]).
//!
//! What the original game does not know never reaches its file:
//!
//! * Japan's records are in `CONFIG\JAPAN.DAT`, which only this module reads and writes.
//! * The menus' rows (the block keeps the row chosen, not the track): Japan has row 6 and the Stadium
//!   row 7, in the file the Stadium has row 6 and Japan none. Japan is saved as row 0, and
//!   `JAPAN.DAT` remembers that it was chosen.
//! * A championship's race number can be 8 when its last league is over (7 with seven tracks). It
//!   stays: whoever opens the championship's page starts from race 0 (496b3).
//!
//! `JAPAN.DAT`: `SRJAPAN\0`, the version, [`State::fingerprint`] of the track its replays were
//! driven on (8 bytes), which row was Japan (bit 0 in the lists of tracks, bit 1 in the hall of
//! fame), 8 bytes for later, the lists (totals by mode and laps, then laps by mode), and the first
//! 4 bytes of the SHA-256 of all that.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use super::{ROW, STADIUM_ROW, TRACK, Tables};
use crate::Machine;
use crate::mem;
use crate::sites::{self, Site};

/// The progress block: its address and size.
const PROGRESS: u32 = 0x13b03c;
const PROGRESS_SIZE: u32 = 0x8500;
/// Its fields that hold a row of the lists of tracks: the track chosen, the hall of fame's.
const ROW_FIELDS: [u32; 2] = [0x13b058, 0x13b0a0];
/// The Stadium's row in the file.
const STADIUM_IN_FILE: u32 = 6;

/// The modes with records: championship, arcade, time attack.
const MODES: u32 = 3;
/// A list of fifteen places: times (floats), names (3 letters and a zero), numbers of the replays
/// (0 none), two numbers of the car's: 15 x 4 bytes each.
const LIST: usize = 0x12c;
const REPLAYS: std::ops::Range<usize> = 0x78..0xb4;
/// A time that is none.
const NO_TIME: u32 = 0x4560_fffc;

/// A table of records, by mode and track.
#[derive(Clone, Copy)]
struct Table {
    /// The original one's address, with seven tracks.
    original: u32,
    /// Ours from [`Tables::records`], with eight.
    ours: u32,
    /// Bytes of a track in a mode.
    track: u32,
}

/// Best times of a whole race, by the choice of laps (1, 3, 5, 10; the time attack uses the second).
const TOTALS: Table = Table { original: 0x13ba30, ours: 0, track: 4 * LIST as u32 };
/// Best laps.
const LAPS: Table = Table { original: 0x141ca0, ours: MODES * 8 * TOTALS.track, track: LIST as u32 };
/// Where the records begin in the block (they are its rest).
const RECORDS: usize = (TOTALS.original - PROGRESS) as usize;

/// Bytes of the tables: totals `T + 2580h mode + 4B0h track + 12Ch laps`, then laps
/// `T + 7080h + 960h mode + 12Ch track`.
pub const SIZE: u32 = LAPS.ours + MODES * 8 * LAPS.track;

/// The seven tracks' part of each table and mode: its place in the block, in our tables, its length.
fn originals() -> impl Iterator<Item = (usize, usize, usize)> {
    let parts = |t: Table| {
        (0..MODES).map(move |mode| {
            let (from, to) = (t.original - PROGRESS + mode * 7 * t.track, t.ours + mode * 8 * t.track);
            (from as usize, to as usize, 7 * t.track as usize)
        })
    };
    parts(TOTALS).chain(parts(LAPS))
}

/// Japan's part of each table and mode, in our tables.
fn japans() -> impl Iterator<Item = std::ops::Range<usize>> {
    let parts = |t: Table| {
        (0..MODES).map(move |mode| {
            let at = t.ours + (mode * 8 + TRACK) * t.track;
            at as usize..(at + t.track) as usize
        })
    };
    parts(TOTALS).chain(parts(LAPS))
}

/// Every instruction with an address in the original tables or the size of a mode in them, but for
/// the defaults' (3b5a4..3b8c0, before the load): address, bytes, where the operand is.
#[rustfmt::skip]
const OPERANDS: [(u32, &[u8], u32); 46] = [
    (0x3c2cc, &[0x69, 0xf6, 0x34, 8, 0, 0], 2),
    (0x3c31f, &[0xd9, 0x84, 1, 0, 0xdb, 0x13, 0], 3),
    (0x3c33f, &[0xd9, 0x84, 6, 0xa0, 0x1c, 0x14, 0], 3),
    (0x3ccfd, &[0x69, 0xdf, 0xd0, 0x20, 0, 0], 2),
    (0x3cd37, &[0xd9, 0x84, 3, 0x30, 0xba, 0x13, 0], 3),
    (0x3cd3e, &[0x69, 0xdf, 0x34, 8, 0, 0], 2),
    (0x3cd72, &[0x8b, 0x94, 3, 0xa0, 0x1c, 0x14, 0], 3),
    (0x3d3b6, &[0x69, 0xde, 0xd0, 0x20, 0, 0], 2),
    (0x3d3bc, &[0x69, 0xf6, 0x34, 8, 0, 0], 2),
    (0x3d406, &[0xd9, 0x84, 3, 0x30, 0xba, 0x13, 0], 3),
    (0x3d42c, &[0x8b, 0x94, 6, 0xa0, 0x1c, 0x14, 0], 3),
    (0x3d53d, &[0x69, 0xd9, 0xd0, 0x20, 0, 0], 2),
    (0x3d577, &[0xd9, 0x84, 3, 0x30, 0xba, 0x13, 0], 3),
    (0x3d57e, &[0x69, 0xd9, 0x34, 8, 0, 0], 2),
    (0x3d5a3, &[0x8b, 0x94, 3, 0xa0, 0x1c, 0x14, 0], 3),
    (0x3d988, &[0x69, 0xda, 0xd0, 0x20, 0, 0], 2),
    (0x3d9b2, &[0x8b, 0x84, 3, 0x30, 0xba, 0x13, 0], 3),
    (0x3da39, &[0x8b, 0x83, 0x5c, 0xbb, 0x13, 0], 2),
    (0x3dad9, &[0x69, 5, 8, 0x56, 0x14, 0, 0xd0, 0x20, 0, 0], 6),
    (0x3dae3, &[0xbb, 0x30, 0xba, 0x13, 0], 1),
    (0x3dc08, &[0x69, 0x1d, 8, 0x56, 0x14, 0, 0x34, 8, 0, 0], 6),
    (0x3dc2b, &[0x8b, 0x84, 3, 0xa0, 0x1c, 0x14, 0], 3),
    (0x3dccc, &[0x69, 5, 8, 0x56, 0x14, 0, 0x34, 8, 0, 0], 6),
    (0x3dcd6, &[0xbb, 0xa0, 0x1c, 0x14, 0], 1),
    (0x3dfd2, &[0x69, 0xc0, 0x34, 8, 0, 0], 2),
    (0x3dfd8, &[0xba, 0xa0, 0x1c, 0x14, 0], 1),
    (0x3dfed, &[0x69, 0xc6, 0xd0, 0x20, 0, 0], 2),
    (0x3e085, &[0xba, 0x30, 0xba, 0x13, 0], 1),
    (0x4911d, &[0x69, 0xce, 0xd0, 0x20, 0, 0], 2),
    (0x49123, &[0xbf, 0x30, 0xba, 0x13, 0], 1),
    (0x492c8, &[0xff, 0xb4, 7, 0x30, 0xba, 0x13, 0], 3),
    (0x493a6, &[0x8b, 0x94, 7, 0xe0, 0xba, 0x13, 0], 3),
    (0x493b3, &[0x8b, 0x8c, 7, 0x1c, 0xbb, 0x13, 0], 3),
    (0x4940a, &[0x69, 0xce, 0x34, 8, 0, 0], 2),
    (0x49413, &[0xbf, 0xa0, 0x1c, 0x14, 0], 1),
    (0x49478, &[0xff, 0xb4, 7, 0xa0, 0x1c, 0x14, 0], 3),
    (0x4953e, &[0x8b, 0x94, 7, 0x50, 0x1d, 0x14, 0], 3),
    (0x4954b, &[0x8b, 0x8c, 7, 0x8c, 0x1d, 0x14, 0], 3),
    (0x4cf57, &[0x8b, 0x94, 7, 0xb0, 0xdb, 0x13, 0], 3),
    (0x4cf64, &[0x8b, 0x8c, 7, 0xec, 0xdb, 0x13, 0], 3),
    (0x4cfc9, &[0xff, 0xb4, 7, 0, 0xdb, 0x13, 0], 3),
    (0x4cfec, &[0x81, 0xc2, 0, 0xdb, 0x13, 0], 2),
    (0x4dd41, &[0x8b, 0x94, 7, 0xac, 0xfd, 0x13, 0], 3),
    (0x4dd4e, &[0x8b, 0x8c, 7, 0xe8, 0xfd, 0x13, 0], 3),
    (0x4ddaa, &[0xff, 0xb4, 7, 0xfc, 0xfc, 0x13, 0], 3),
    (0x4ddc3, &[5, 0xd0, 0xfb, 0x13, 0], 1),
];

/// What an operand becomes: the same mode, track, laps and field in the tables at `records`, or the
/// size of a mode in them.
fn moved(operand: u32, records: u32) -> u32 {
    for t in [TOTALS, LAPS] {
        let (seven, eight) = (7 * t.track, 8 * t.track);
        let into = operand.wrapping_sub(t.original);
        if operand == seven {
            return eight;
        } else if into < MODES * seven {
            return records + t.ours + into / seven * eight + into % seven;
        }
    }
    unreachable!("{operand:#x} is not of the records")
}

pub fn sites(t: &Tables) -> Vec<Site> {
    let site = |&(at, original, offset): &(u32, &'static [u8], u32)| {
        let operand = u32_at(original, offset as usize);
        sites::operand("records of eight tracks", at, original, offset, moved(operand, t.records))
    };
    OPERANDS.iter().map(site).collect()
}

/// What a session keeps of the records and their files.
#[derive(Default)]
pub struct State {
    /// The track as it is now: a number that changes with everything a replay depends on (its
    /// ground, walls, start). Set where its files are put in place.
    pub fingerprint: u64,
    /// The one Japan's replays in the tables were driven on.
    driven: Option<u64>,
    /// Japan is what the block's row 0 stands for ([`ROW_FIELDS`]).
    chosen: [bool; 2],
    /// The block's own records as loaded last.
    loaded: Option<Vec<u8>>,
    /// `JAPAN.DAT` as it is on the disk.
    file: Option<Vec<u8>>,
    /// It is no such file: put aside before a new one is written.
    damaged: bool,
    /// It is there, but could not be read: it stays as it is until it can be, at a later load.
    unreadable: bool,
    /// The progress file was copied.
    copied: bool,
}

/// The player's files.
struct Files {
    /// `CONFIG\CHOICE.DAT`, the game's own.
    progress: PathBuf,
    /// `CONFIG\JAPAN.DAT`.
    japan: PathBuf,
    /// The time attack's ghost on Japan (`None`: it stays as it is).
    ghost: Option<PathBuf>,
}

impl Files {
    /// Below `C:\SR`, in the folder the game's own writes go to.
    fn new(m: &Machine) -> Files {
        let game = m.vfs.c_root.join("SR");
        // (a tool's session writes nothing of the player's: `crate::toolmode`)
        let ghost = (!crate::visedit::tool_mode()).then(|| game.join("REPLAYS").join(format!("ATTACK{TRACK}.RPL")));
        Files { progress: game.join("CONFIG").join("CHOICE.DAT"), japan: game.join("CONFIG").join("JAPAN.DAT"), ghost }
    }
}

/// The progress block was loaded (`crate::unlock`).
pub fn loaded(m: &mut Machine) {
    if !m.japan.on {
        return;
    }
    let files = Files::new(m);
    let block = unsafe { mem::slice_mut(m.img.link(PROGRESS), PROGRESS_SIZE) };
    let tables = unsafe { mem::slice_mut(m.japan.tables.records, SIZE) };
    m.japan.records.load(&files, block, tables);
}

/// The progress block is about to be saved from its copy at `shadow` (`crate::unlock`).
pub fn saving(m: &mut Machine, shadow: u32) {
    let files = Files::new(m);
    m.japan.records.copy_progress(&files);
    // without Japan there is nothing of it in the block, but this session's rows are the player's
    // choice from now on
    if !m.japan.on {
        if let Err(e) = not_chosen(&files.japan) {
            crate::warn!("{}: {e}", files.japan.display());
        }
        return;
    }
    let shadow = unsafe { mem::slice_mut(shadow, PROGRESS_SIZE) };
    let tables = unsafe { mem::slice(m.japan.tables.records, SIZE) };
    m.japan.records.save(&files, shadow, tables);
}

impl State {
    fn load(&mut self, files: &Files, block: &mut [u8], tables: &mut [u8]) {
        for (from, to, len) in originals() {
            tables[to..to + len].copy_from_slice(&block[from..from + len]);
        }
        // Japan's are read once: from then on the tables have them, even if the disk takes no file
        if self.loaded.is_none() || std::mem::take(&mut self.unreadable) {
            self.read(&files.japan, tables);
        }
        self.loaded = Some(block[RECORDS..].to_vec());
        self.fit(files, tables);
        for (field, chosen) in ROW_FIELDS.into_iter().zip(self.chosen) {
            let at = (field - PROGRESS) as usize;
            put(block, at, row_in_game(u32_at(block, at), chosen));
        }
    }

    fn save(&mut self, files: &Files, shadow: &mut [u8], tables: &[u8]) {
        for (field, chosen) in ROW_FIELDS.into_iter().zip(&mut self.chosen) {
            let at = (field - PROGRESS) as usize;
            let (row, japan) = row_in_file(u32_at(shadow, at));
            put(shadow, at, row);
            *chosen = japan;
        }
        // (nothing loaded, nothing in the tables)
        let Some(loaded) = &self.loaded else { return };
        // nobody uses the block's own records any more. If they are not what was loaded, somebody
        // does: what is in the tables is not all there is, and the file keeps what it had
        if shadow[RECORDS..] == loaded[..] {
            for (to, from, len) in originals() {
                shadow[to..to + len].copy_from_slice(&tables[from..from + len]);
            }
        } else {
            crate::warn!("the progress block's own records were changed: CHOICE.DAT keeps the records it had");
            shadow[RECORDS..].copy_from_slice(loaded);
        }
        if let Err(e) = self.write(&files.japan, tables) {
            crate::warn!("Rally Japan's records cannot be saved: {}: {e}", files.japan.display());
        }
    }

    /// The player's progress as it was before this session's first save, with Japan or without.
    fn copy_progress(&mut self, files: &Files) {
        let path = &files.progress;
        // (a file cut short is no copy to keep in the place of a good one)
        if !std::mem::replace(&mut self.copied, true) && whole(path) && let Err(e) = fs::copy(path, path.with_extension("BAK")) {
            crate::warn!("{} cannot be copied: {e}", path.display());
        }
    }

    /// Japan's records from its file; without one the game's own first ones ([`empty`]).
    fn read(&mut self, path: &Path, tables: &mut [u8]) {
        // (a backup or a virus scanner may have it for a moment)
        let mut file = fs::read(path);
        for _ in 0..10 {
            if !file.as_ref().is_err_and(|e| e.kind() != ErrorKind::NotFound) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            file = fs::read(path);
        }
        let file = match file {
            Ok(file) => Some(file),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => {
                crate::warn!("{} cannot be read: {e}. until it can be, Rally Japan's times are not saved", path.display());
                // (nor is its ghost put aside: nothing says that it is another track's)
                (self.unreadable, self.driven) = (true, Some(self.fingerprint));
                None
            }
        };
        if let Some((driven, chosen, mut records)) = file.as_deref().and_then(parse) {
            for part in japans() {
                let (here, rest) = records.split_at(part.len());
                tables[part].copy_from_slice(here);
                records = rest;
            }
            (self.driven, self.chosen) = (Some(driven), chosen);
            self.file = file;
            return;
        }
        if file.is_some() {
            crate::warn!("{} is damaged: Rally Japan's records start again, the file will be kept as JAPAN.BAD", path.display());
            self.damaged = true;
        }
        for part in japans() {
            tables[part].as_chunks_mut::<LIST>().0.fill(empty());
        }
    }

    /// A replay, and the time attack's ghost, is no film but the driver's controls, which drive
    /// the car once more: on a track that is another one since, it leaves the road. The times stay.
    fn fit(&mut self, files: &Files, tables: &mut [u8]) {
        if self.driven == Some(self.fingerprint) {
            return;
        }
        for part in japans() {
            tables[part].as_chunks_mut::<LIST>().0.iter_mut().for_each(|list| list[REPLAYS].fill(0));
        }
        let Some(ghost) = &files.ghost else { return };
        match put_aside(ghost, "OLD") {
            Ok(()) => {
                if self.driven.is_some() {
                    crate::info!("Rally Japan is another track since: its replays and the ghost are not kept, the times are");
                }
                self.driven = Some(self.fingerprint);
            }
            Err(e) => crate::warn!("the ghost of the track as it was: {}: {e}", ghost.display()),
        }
    }

    /// `JAPAN.DAT`, if it is not what is there. Written beside it first, so that there is always a whole
    /// one.
    fn write(&mut self, path: &Path, tables: &[u8]) -> io::Result<()> {
        if self.unreadable {
            return Ok(());
        }
        let file = self.pack(tables);
        if self.file.as_ref() == Some(&file) {
            return Ok(());
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        if self.damaged {
            put_aside(path, "BAD")?;
            self.damaged = false;
        }
        replace(path, &file)?;
        self.file = Some(file);
        Ok(())
    }

    fn pack(&self, tables: &[u8]) -> Vec<u8> {
        let mut file = MAGIC.to_vec();
        file.extend(VERSION.to_le_bytes());
        file.extend(self.driven.unwrap_or(0).to_le_bytes());
        file.extend((self.chosen[0] as u32 | (self.chosen[1] as u32) << 1).to_le_bytes());
        file.extend([0; 8]);
        japans().for_each(|part| file.extend(&tables[part]));
        file.extend(checksum(&file));
        file
    }
}

const MAGIC: [u8; 8] = *b"SRJAPAN\0";
const VERSION: u32 = 1;
/// Bytes before the lists, and of the whole file.
const HEADER: usize = 0x20;
const FILE_SIZE: usize = HEADER + (MODES * (TOTALS.track + LAPS.track)) as usize + 4;

fn checksum(data: &[u8]) -> [u8; 4] {
    let [a, b, c, d, ..] = sr_disc::sha256::sha256(data);
    [a, b, c, d]
}

/// The track its replays were driven on, whether Japan was chosen, the lists; `None`: damaged, or
/// of another version.
fn parse(file: &[u8]) -> Option<(u64, [bool; 2], &[u8])> {
    let (data, sum) = file.split_at_checked(FILE_SIZE - 4)?;
    if sum != checksum(data) || !data.starts_with(&MAGIC) || u32_at(data, 8) != VERSION {
        return None;
    }
    let driven = u32_at(data, 0xc) as u64 | (u32_at(data, 0x10) as u64) << 32;
    let flags = u32_at(data, 0x14);
    Some((driven, [flags & 1 != 0, flags & 2 != 0], &data[HEADER..]))
}

/// A list nobody is in, as the game makes them for every track when there is no progress file
/// (3b5a4): no times, the makers' name (Milestone), the first four cars.
fn empty() -> [u8; LIST] {
    let mut list = [0; LIST];
    for i in 0..15 {
        put(&mut list, 4 * i, NO_TIME);
        list[0x3c + 4 * i..][..4].copy_from_slice(b"MIL\0");
        put(&mut list, 0xf0 + 4 * i, i as u32 & 3);
    }
    list
}

/// Put a file in the place of the one there, which stays whole until the new one is.
fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let new = path.with_extension("TMP");
    let mut f = File::create(&new)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&new, path)
}

/// Rows saved without Japan are none of its: a row 0 of theirs is the first track, not Japan.
fn not_chosen(japan: &Path) -> io::Result<()> {
    let mut file = match fs::read(japan) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        file => file?,
    };
    if !parse(&file).is_some_and(|(_, chosen, _)| chosen != [false; 2]) {
        return Ok(());
    }
    put(&mut file, 0x14, 0);
    let sum = checksum(&file[..FILE_SIZE - 4]);
    file[FILE_SIZE - 4..].copy_from_slice(&sum);
    replace(japan, &file)
}

/// The program writes its progress file in place and takes one cut short for a whole one, with
/// anything in the missing part. So before it reads the file: such a one is put aside, and the copy
/// of the last session ([`State::copy_progress`]), if there is one, takes its place.
pub fn mend_progress(m: &Machine) {
    mend(&Files::new(m).progress);
}

fn mend(path: &Path) {
    if !path.exists() || whole(path) {
        return;
    }
    let copy = path.with_extension("BAK");
    let there = whole(&copy);
    match put_aside(path, "BAD").and_then(|()| if there { fs::rename(&copy, path) } else { Ok(()) }) {
        Ok(()) => crate::warn!("{} was cut short (kept as CHOICE.BAD): {}", path.display(), if there { "the copy from the session before is used" } else { "the game starts a new one" }),
        Err(e) => crate::warn!("{} was cut short and cannot be put aside: {e}", path.display()),
    }
}

fn whole(progress: &Path) -> bool {
    fs::metadata(progress).is_ok_and(|f| f.len() == PROGRESS_SIZE as u64)
}


/// Rename a file, if it is there; one put aside earlier makes room.
fn put_aside(path: &Path, extension: &str) -> io::Result<()> {
    match fs::rename(path, path.with_extension(extension)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A row as the original game numbers them, and whether it stands for Japan.
fn row_in_file(row: u32) -> (u32, bool) {
    match row {
        ROW => (0, true),
        STADIUM_ROW => (STADIUM_IN_FILE, false),
        0..ROW => (row, false),
        _ => (0, false),
    }
}

/// A row of the file in our menus; `japan`: it was Japan when it was saved as 0.
fn row_in_game(row: u32, japan: bool) -> u32 {
    match row {
        0 if japan => ROW,
        STADIUM_IN_FILE => STADIUM_ROW,
        0..STADIUM_IN_FILE => row,
        _ => 0,
    }
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

fn put(data: &mut [u8], at: usize, v: u32) {
    data[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[cfg(test)]
#[path = "records_tests.rs"]
mod tests;
