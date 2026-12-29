//! The records on made-up progress blocks, and the original program's own routines on them, with
//! its tables and with ours.

use std::sync::Mutex;

use super::*;
use crate::bench::{Bench, SPRITE};
use crate::cpu::HookFrame;
use crate::guest::EntryRegs;
use crate::hooks::HookResult;

type List = [u8; LIST];

/// Lists of eight tracks: the totals by mode, track and laps, then the laps by mode and track.
const LISTS: usize = SIZE as usize / LIST;

fn total(mode: u32, track: u32, laps: u32) -> usize {
    (mode * 32 + track * 4 + laps) as usize
}

fn lap(mode: u32, track: u32) -> usize {
    (96 + mode * 8 + track) as usize
}

/// The track and mode of a list, and its place in the original block (`None`: Japan's).
fn original_place(list: usize) -> Option<u32> {
    let list = list as u32;
    let (table, mode, track, laps) = if list < 96 { (TOTALS, list / 32, list % 32 / 4, list % 4) } else { (LAPS, (list - 96) / 8, (list - 96) % 8, 0) };
    (track < TRACK).then(|| table.original + mode * 7 * table.track + track * table.track + laps * LIST as u32)
}

/// Lists with nothing twice: times upwards, every name another one.
fn made_up(seed: usize) -> Vec<List> {
    let list = |k: usize| {
        let mut list = [0; LIST];
        for i in 0..15 {
            let n = (seed * LISTS + k) * 15 + i;
            put(&mut list, 4 * i, (60.0 + 40.0 * i as f32 + k as f32 / 8.0 + seed as f32 / 64.0).to_bits());
            list[0x3c + 4 * i..][..4].copy_from_slice(&[b'A' + (n / 676 % 26) as u8, b'A' + (n / 26 % 26) as u8, b'A' + (n % 26) as u8, 0]);
            put(&mut list, 0x78 + 4 * i, if k < 96 { (k + 7 * i) as u32 % 16 } else { 0 });
            put(&mut list, 0xb4 + 4 * i, (k + i) as u32 % 2);
            put(&mut list, 0xf0 + 4 * i, (3 * k + 5 * i) as u32 % 7);
        }
        list
    };
    (0..LISTS).map(list).collect()
}

/// A folder of the player's, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::current_exe().unwrap().with_file_name(format!("records-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for sub in ["CONFIG", "REPLAYS"] {
            fs::create_dir_all(folder.join("SR").join(sub)).unwrap();
        }
        Folder(folder)
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join("SR").join(name)
    }
    fn files(&self) -> Files {
        Files { progress: self.at("CONFIG/CHOICE.DAT"), japan: self.at("CONFIG/JAPAN.DAT"), ghost: Some(self.at("REPLAYS/ATTACK7.RPL")) }
    }
    fn config(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.at("CONFIG")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A progress block: every byte another one, but the rows.
fn block(rows: [u32; 2]) -> Vec<u8> {
    let mut block: Vec<u8> = (0..PROGRESS_SIZE).map(|i| (i.wrapping_mul(0x9e37_79b9) >> 11) as u8).collect();
    set_rows(&mut block, rows);
    block
}

fn rows(block: &[u8]) -> [u32; 2] {
    ROW_FIELDS.map(|f| u32_at(block, (f - PROGRESS) as usize))
}

fn set_rows(block: &mut [u8], rows: [u32; 2]) {
    ROW_FIELDS.into_iter().zip(rows).for_each(|(f, row)| put(block, (f - PROGRESS) as usize, row));
}

/// A session of the game: what it has loaded from the progress file.
struct Session {
    state: State,
    block: Vec<u8>,
    tables: Vec<u8>,
}

impl Session {
    fn new(files: &Files, fingerprint: u64, file: &[u8]) -> Session {
        let state = State { fingerprint, ..Default::default() };
        let mut s = Session { state, block: Vec::new(), tables: vec![0xee; SIZE as usize] };
        s.load(files, file);
        s
    }
    fn load(&mut self, files: &Files, file: &[u8]) {
        self.block = file.to_vec();
        self.state.load(files, &mut self.block, &mut self.tables);
    }
    /// What goes to the progress file.
    fn save(&mut self, files: &Files) -> Vec<u8> {
        let mut shadow = self.block.clone();
        self.state.copy_progress(files);
        self.state.save(files, &mut shadow, &self.tables);
        shadow
    }
    fn list(&mut self, list: usize) -> &mut [u8] {
        &mut self.tables[list * LIST..][..LIST]
    }
}

#[test]
fn operands_moved() {
    let at = |t: u32| sites(&Tables { records: t, ..Default::default() });
    // where each points: (site, from the start of our tables)
    for (site, to) in [
        (0x3c31f, 0x2580),
        (0x3cd37, 0),
        (0x3da39, 0x12c),
        (0x3e085, 0),
        (0x3dfd8, 0x7080),
        (0x493a6, 0xb0),
        (0x493b3, 0xec),
        (0x4954b, 0x7080 + 0xec),
        (0x4cf57, 0x2630),
        (0x4cf64, 0x266c),
        (0x4dd41, 0x4cdc),
        (0x4dd4e, 0x4d18),
        (0x4ddaa, 0x4c2c),
        (0x4ddc3, 0x4b00),
    ] {
        let value = |t: u32| match at(t).iter().find(|s| s.at == site).unwrap().change {
            sites::Change::Operand(_, v) => v,
            _ => unreachable!(),
        };
        assert_eq!([value(0), value(0x500_0000)], [to, 0x500_0000 + to], "{site:#x}");
    }
    let sizes = |s: &&Site| matches!(s.change, sites::Change::Operand(_, v) if v < 0x500_0000);
    let strides: Vec<u32> = at(0x500_0000).iter().filter(sizes).map(|s| u32_at(s.original, s.original.len() - 4)).collect();
    assert_eq!((strides.len(), strides.iter().filter(|&&v| v == 0x20d0).count()), (15, 7));
    assert_eq!(sites::apart(&at(0)), Ok(()));
    assert_eq!((SIZE, RECORDS, FILE_SIZE), (0x8ca0, 0x9f4, 0x11b8));
}

/// Whatever is in it: loaded and saved, the progress file is the one it was.
#[test]
fn progress_file_kept() {
    let folder = Folder::new("kept");
    let files = folder.files();
    for (row, hall) in (0..7).flat_map(|r| (0..7).map(move |h| (r, h))) {
        let file = block([row, hall]);
        let mut s = Session::new(&files, 1, &file);
        // the Stadium is behind Japan
        assert_eq!(rows(&s.block), [row, hall].map(|r| if r == 6 { 7 } else { r }));
        for _ in 0..2 {
            assert!(s.save(&files) == file, "row {row}, hall of fame {hall}");
            s.load(&files, &file);
        }
    }
    // a time of the seven tracks comes to its place in the file, and only there
    let file = block([0; 2]);
    let mut s = Session::new(&files, 1, &file);
    for list in 0..LISTS {
        let Some(at) = original_place(list) else { continue };
        s.list(list)[0..4].copy_from_slice(&[1, 2, 3, 4]);
        let mut expect = file.clone();
        expect[(at - PROGRESS) as usize..][..4].copy_from_slice(&[1, 2, 3, 4]);
        assert!(s.save(&files) == expect, "list {list}");
        s.load(&files, &file);
    }
}

#[test]
fn rows_there_and_back() {
    let folder = Folder::new("rows");
    let files = folder.files();
    for (row, hall) in (0..8).flat_map(|r| (0..8).map(move |h| (r, h))) {
        let mut s = Session::new(&files, 1, &block([0; 2]));
        set_rows(&mut s.block, [row, hall]);
        let file = s.save(&files);
        let original = |r: u32| [0, 1, 2, 3, 4, 5, 0, 6][r as usize];
        assert_eq!(rows(&file), [row, hall].map(original));
        // in the same session (after a race), in the next one, and in one after others without
        // Japan, which leave the file as they found it
        s.load(&files, &file);
        assert_eq!(rows(&s.block), [row, hall]);
        assert_eq!(rows(&Session::new(&files, 1, &file).block), [row, hall]);
        // another track chosen without Japan
        let other = Session::new(&files, 1, &block([3, 6])).block;
        assert_eq!(rows(&other), [3, 7]);
        // the first one, which has Japan's row in the file: saved without Japan it is itself
        not_chosen(&files.japan).unwrap();
        let first = Session::new(&files, 1, &block([0, 0])).block;
        assert_eq!(rows(&first), [0, 0]);
        // Japan's file lost: the first track
        fs::remove_file(&files.japan).unwrap();
        let lost = Session::new(&files, 1, &file).block;
        assert_eq!(rows(&lost), [row, hall].map(|r| if r == ROW { 0 } else { r }));
    }
    // no row at all
    assert_eq!([8, 0x100, !0].map(row_in_file), [(0, false); 3]);
    assert_eq!([7, 0x100, !0].map(|r| row_in_game(r, true)), [0; 3]);
}

/// Japan's lists of a session, the others left out.
fn japans_lists(s: &mut Session) -> Vec<Vec<u8>> {
    (0..LISTS).filter(|&k| original_place(k).is_none()).map(|k| s.list(k).to_vec()).collect()
}

fn fill(s: &mut Session, lists: &[List]) {
    lists.iter().enumerate().for_each(|(k, l)| s.list(k).copy_from_slice(l));
}

#[test]
fn japans_records_kept() {
    let folder = Folder::new("own");
    let files = folder.files();
    let file = block([2, 6]);
    let mut s = Session::new(&files, 5, &file);
    let first = japans_lists(&mut s);
    assert_eq!(first, vec![empty().to_vec(); 15]);
    // the first save makes the file
    s.save(&files);
    assert_eq!(folder.config(), ["JAPAN.DAT"]);
    // a race there, the save, the load after it; the next session
    let lists = made_up(1);
    fill(&mut s, &lists);
    let progress = s.save(&files);
    let mine = japans_lists(&mut s);
    assert_ne!(mine, first);
    s.load(&files, &progress);
    assert_eq!(japans_lists(&mut s), mine);
    let good = fs::read(&files.japan).unwrap();
    assert_eq!(good.len(), 0x11b8);
    assert_eq!(japans_lists(&mut Session::new(&files, 5, &progress)), mine);

    // damaged in any way: the game's first records, and the file kept aside
    let mut newer = good.clone();
    newer[8] = 2;
    let sum = checksum(&newer[..FILE_SIZE - 4]);
    newer[FILE_SIZE - 4..].copy_from_slice(&sum);
    let mut bad: Vec<Vec<u8>> = vec![Vec::new(), good[..0x11b7].to_vec(), good[..5].to_vec(), [&good[..], &[0]].concat(), vec![0; 0x11b8], newer];
    for at in [0, 8, 0xc, 0x14, 0x18, 0x20, 0x800, 0x11b3, 0x11b4, 0x11b7] {
        let mut b = good.clone();
        b[at] ^= 0x10;
        bad.push(b);
    }
    for b in bad {
        fs::write(&files.japan, &b).unwrap();
        let mut s = Session::new(&files, 5, &progress);
        assert_eq!((japans_lists(&mut s), folder.config().len()), (first.clone(), 1));
        assert!(s.save(&files) == progress);
        assert_eq!(folder.config(), ["JAPAN.BAD", "JAPAN.DAT"]);
        assert!(fs::read(files.japan.with_extension("BAD")).unwrap() == b);
        assert_eq!(japans_lists(&mut Session::new(&files, 5, &progress)), first);
        // once: the next save leaves it
        fill(&mut s, &lists);
        s.save(&files);
        assert!(fs::read(files.japan.with_extension("BAD")).unwrap() == b && fs::read(&files.japan).unwrap() == good);
        fs::remove_file(files.japan.with_extension("BAD")).unwrap();
    }

    // no place for the file: the session keeps its times all the same
    let nowhere = Files { japan: files.japan.join("JAPAN.DAT"), ..folder.files() };
    let mut s = Session::new(&nowhere, 5, &progress);
    fill(&mut s, &lists);
    assert!(s.save(&nowhere) == progress);
    s.load(&nowhere, &progress);
    assert_eq!(japans_lists(&mut s), mine);
}

/// The track changed: the times stay, the replays go.
#[test]
fn replays_of_another_track() {
    let folder = Folder::new("replays");
    let files = folder.files();
    let (ghost, old) = (folder.at("REPLAYS/ATTACK7.RPL"), folder.at("REPLAYS/ATTACK7.OLD"));
    let progress = block([0; 2]);
    let numbers = |lists: &[Vec<u8>]| lists.iter().any(|l| l[REPLAYS].iter().any(|&b| b != 0));
    let without = |mut lists: Vec<Vec<u8>>| {
        lists.iter_mut().for_each(|l| l[REPLAYS].fill(0));
        lists
    };
    // a ghost without our file is of a track nobody knows
    fs::write(&ghost, "?").unwrap();
    let mut s = Session::new(&files, 5, &progress);
    assert_eq!((ghost.exists(), fs::read(&old).unwrap()), (false, b"?".to_vec()));
    fill(&mut s, &made_up(1));
    let progress = s.save(&files);
    fs::write(&ghost, "5").unwrap();
    let mine = japans_lists(&mut s);
    assert!(numbers(&mine));
    // the same track: everything stays
    for _ in 0..2 {
        s.load(&files, &progress);
        assert_eq!((japans_lists(&mut s), ghost.exists()), (mine.clone(), true));
        s = Session::new(&files, 5, &progress);
        s.save(&files);
    }

    // a tool's session with another track: nothing on the disk changes
    let tool = Files { ghost: None, ..folder.files() };
    let before = fs::read(&files.japan).unwrap();
    for track in [6, 7] {
        s.state.fingerprint = track;
        s.load(&tool, &progress);
        assert_eq!(japans_lists(&mut s), without(mine.clone()));
    }
    assert!(ghost.exists() && fs::read(&files.japan).unwrap() == before);
    let mut s = Session::new(&files, 5, &progress);
    assert_eq!((japans_lists(&mut s), ghost.exists()), (mine.clone(), true));

    // another track in the game, or while it runs (the track editor)
    let mut next = Session::new(&files, 6, &progress);
    assert_eq!((japans_lists(&mut next), fs::read(&old).unwrap()), (without(mine.clone()), b"5".to_vec()));
    fs::write(&ghost, "6").unwrap();
    assert!(next.save(&files) == progress);
    let mut next = Session::new(&files, 6, &progress);
    assert_eq!((japans_lists(&mut next), ghost.exists()), (without(mine.clone()), true));
    fill(&mut next, &made_up(1));
    next.state.fingerprint = 7;
    // (a race on the new track before the next load: the file says what the others were driven on)
    assert!(next.save(&files) == progress);
    assert_eq!(japans_lists(&mut Session::new(&files, 6, &progress)), mine);
    next.load(&files, &progress);
    assert_eq!((japans_lists(&mut next), fs::read(&old).unwrap()), (without(mine), b"6".to_vec()));
}

#[test]
fn progress_file_copied_once_a_session() {
    let folder = Folder::new("copy");
    let files = folder.files();
    let copy = files.progress.with_extension("BAK");
    // no file yet
    let mut s = Session::new(&files, 1, &block([0; 2]));
    s.save(&files);
    assert!(!copy.exists());
    for session in [1, 2] {
        let before = vec![session; PROGRESS_SIZE as usize];
        fs::write(&files.progress, &before).unwrap();
        let mut s = Session::new(&files, 1, &block([0; 2]));
        assert!(session == 2 || !copy.exists());
        for _ in 0..3 {
            s.save(&files);
            assert!(fs::read(&copy).unwrap() == before);
            fs::write(&files.progress, "written by the game").unwrap();
        }
    }
    // one cut short does not take the good one's place
    Session::new(&files, 1, &block([0; 2])).save(&files);
    assert_eq!(fs::read(&copy).unwrap().len(), PROGRESS_SIZE as usize);
}

#[test]
fn progress_file_cut_short() {
    let folder = Folder::new("cut");
    let (files, good) = (folder.files(), vec![7; PROGRESS_SIZE as usize]);
    let (copy, bad) = (files.progress.with_extension("BAK"), files.progress.with_extension("BAD"));
    fs::create_dir_all(files.progress.parent().unwrap()).unwrap();
    // nothing there, or a whole one: nothing to do
    mend(&files.progress);
    assert!(!files.progress.exists());
    fs::write(&files.progress, &good).unwrap();
    mend(&files.progress);
    assert_eq!(fs::read(&files.progress).unwrap(), good);
    for len in [0, 0x200, 0x8000] {
        // without a copy the program starts a new one
        fs::write(&files.progress, &good[..len]).unwrap();
        mend(&files.progress);
        assert!(!files.progress.exists() && fs::read(&bad).unwrap().len() == len);
        fs::write(&files.progress, &good[..len]).unwrap();
        fs::write(&copy, &good).unwrap();
        mend(&files.progress);
        assert_eq!(fs::read(&files.progress).unwrap(), good);
        assert!(!copy.exists());
    }
}

#[test]
fn japans_file_held_by_another_program() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = Folder::new("held");
    let files = folder.files();
    let file = block([2, 6]);
    let mut s = Session::new(&files, 5, &file);
    s.list(LISTS - 1)[0] = 9;
    s.save(&files);
    let kept = fs::read(&files.japan).unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&files.japan).unwrap();
    let mut s = Session::new(&files, 5, &file);
    drop(held);
    s.save(&files);
    assert_eq!(fs::read(&files.japan).unwrap(), kept);
    // back in the menus it can be read, and is saved again
    s.load(&files, &file);
    assert_eq!(s.list(LISTS - 1)[0], 9);
    s.list(LISTS - 1)[0] = 8;
    s.save(&files);
    assert_eq!(Session::new(&files, 5, &file).list(LISTS - 1)[0], 8);
    assert!(!files.japan.with_extension("BAD").exists());
}

/// Somebody wrote to the block's own records: the file keeps what it had.
#[test]
fn original_records_touched() {
    let folder = Folder::new("touched");
    let files = folder.files();
    let file = block([1, 2]);
    for at in [RECORDS, 0x3000, PROGRESS_SIZE as usize - 1] {
        let mut s = Session::new(&files, 1, &file);
        s.block[at] ^= 1;
        fill(&mut s, &made_up(1));
        assert!(s.save(&files) == file, "{at:#x}");
    }
    // (another field is none of ours)
    let mut s = Session::new(&files, 1, &file);
    s.block[RECORDS - 1] ^= 1;
    assert!(s.save(&files) == s.block);
    // saved before anything was loaded
    let mut s = Session { state: State::default(), block: file.clone(), tables: vec![0; SIZE as usize] };
    assert!(s.save(&files) == file);
}

// ---------------------------------------------------------------------------------------
// The original program.

/// Replaced: text of printf, a time, a number; text and small cars drawn; a file looked for,
/// removed, renamed.
const PRINT: u32 = 0x52e12;
const TIME_TEXT: u32 = 0x407c0;
const NUMBER_TEXT: u32 = 0xc4281;
const TEXT: u32 = 0xc0193;
const FIND_FILE: u32 = 0xc3f97;
/// The files' own routines, for the load and the save: open, read, write, close.
const OPEN: u32 = 0xc3934;
const READ: u32 = 0xc39e8;
const WRITE: u32 = 0xc3d06;
const CLOSE: u32 = 0xc3bc3;

/// The routines and the bytes of arguments they take off the stack.
const ROUTINES: [(u32, u16); 12] = [
    (PRINT, 0),
    (TIME_TEXT, 4),
    (NUMBER_TEXT, 0),
    (TEXT, 12),
    (SPRITE, 4),
    (FIND_FILE, 0),
    (0xc4192, 0),
    (0xc4197, 0),
    (OPEN, 0),
    (READ, 0),
    (WRITE, 0),
    (CLOSE, 0),
];

/// What the program printed and drew: the numbers that come from the records.
static SHOWN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The replay of the last race is there (`temp.rpl`).
static REPLAY: Mutex<bool> = Mutex::new(false);
/// `CHOICE.DAT`, and how far it is read.
static PROGRESS_FILE: Mutex<(Option<Vec<u8>>, usize)> = Mutex::new((None, 0));

/// The formats: a line of a records page (number, name, time), a replay's name with its folder
/// and without.
const LINES: [u32; 8] = [0x121a6b, 0x121a7c, 0x121b15, 0x121b26, 0x12171f, 0x121730, 0x121740, 0x121751];
const REPLAY_FILE: u32 = 0x1212e0;
const REPLAY_NAME: u32 = 0x1212fb;

fn routine(m: &mut Machine, f: &mut HookFrame, arg: u32) -> HookResult {
    let mut shown = SHOWN.lock().unwrap();
    // laps, mode, track and letter of a replay's name; the track's digit less the race's track
    let mut name = |f: &HookFrame, first: u32| {
        let [laps, mode, track, letter] = [0, 1, 2, 3].map(|i| f.stack(first + i));
        shown.extend([laps, mode, track - unsafe { mem::rd32(m.img.link(RACE_TRACK)) }, letter]);
    };
    match arg >> 8 {
        PRINT => match m.img.to_link(f.stack(2)).unwrap_or(0) {
            REPLAY_FILE => name(f, 4),
            REPLAY_NAME => name(f, 3),
            line if LINES.contains(&line) => shown.push(unsafe { mem::rd32(f.stack(4)) }),
            _ => {}
        },
        TIME_TEXT => shown.push(f.stack(1)),
        NUMBER_TEXT => shown.push(f.eax),
        TEXT => shown.extend([f.edx, f.ebx, f.stack(1), f.stack(2)]),
        SPRITE => shown.extend([f.ecx, f.edx, f.ebx]),
        FIND_FILE => f.eax = if *REPLAY.lock().unwrap() { 0 } else { !0 },
        OPEN => {
            let mut file = PROGRESS_FILE.lock().unwrap();
            if unsafe { mem::rd8(f.edx) } == b'w' {
                file.0 = Some(Vec::new());
            }
            file.1 = 0;
            f.eax = file.0.is_some() as u32;
        }
        READ => {
            let file = &mut *PROGRESS_FILE.lock().unwrap();
            let four = file.0.as_ref().unwrap()[file.1..file.1 + 4].try_into().unwrap();
            unsafe { mem::wr32(f.eax, u32::from_le_bytes(four)) };
            file.1 += 4;
        }
        WRITE => PROGRESS_FILE.lock().unwrap().0.as_mut().unwrap().extend(unsafe { mem::rd32(f.eax) }.to_le_bytes()),
        _ => {}
    }
    HookResult::Return(arg as u8 as u16)
}

const RACE_TRACK: u32 = 0x1435c0;
const LAPS_CHOICE: u32 = 0x13b07c;
const MODE: u32 = 0x145608;
const RACE_FLAGS: u32 = 0x1436dc;
const CAR_COUNT: u32 = 0x1435bc;
const PLAYER: u32 = 0x131494;
/// The time and the lap to beat, of the race that is set up.
const TO_BEAT: [u32; 2] = [0x1436e0, 0x1436e4];
/// By car: its place among the records.
const PLACES: u32 = 0x146670;
/// The first place a records page shows.
const FIRST_SHOWN: u32 = 0x146690;
const ROW_TABLE: u32 = 0x1231fc;

/// Where a run may end.
const STOPS: [u32; 15] = [
    0x3c356, 0x3cd7f, 0x3d439, 0x3d5b0, 0x3d9c0, 0x3da46, 0x3db24, 0x3dc39, 0x3dcfc, 0x4916d, 0x4d015, 0x4ddee, 0x41128, 0x41531, 0x3cab2,
];
/// Of those, where the routine called returns to.
const RETURN: u32 = 0x3cab2;

/// The program, with our tables or as it was.
struct Program {
    b: Bench,
    ours: Option<u32>,
}

impl Program {
    fn new(disc: &Path, c_root: &Path, japan: Option<u64>) -> Program {
        let mut ours = None;
        let b = Bench::new(disc, c_root, &[], &STOPS, |m| {
            crate::unlock::install(m, false).unwrap();
            if let Some(fingerprint) = japan {
                let tables = Tables { records: mem::alloc_guest(SIZE).unwrap(), ..Default::default() };
                let sites = sites(&tables);
                sites::check_all(&m.img, &sites).unwrap();
                sites::apply(m, &sites).unwrap();
                (m.japan.on, m.japan.tables, m.japan.records.fingerprint) = (true, tables, fingerprint);
                ours = Some(tables.records);
            }
            for (at, bytes) in ROUTINES {
                let now = unsafe { mem::slice(m.img.link(at), 5) }.to_vec();
                m.install_hook_arg("routine", at, &now, routine, at << 8 | bytes as u32).unwrap();
            }
        });
        Program { b, ours }
    }

    /// Where the program has a list.
    fn address(&self, list: usize) -> Option<u32> {
        match self.ours {
            Some(tables) => Some(tables + (list * LIST) as u32),
            None => original_place(list).map(|at| self.b.at(at)),
        }
    }
    fn put(&self, lists: &[List]) {
        for (k, list) in lists.iter().enumerate() {
            if let Some(at) = self.address(k) {
                unsafe { mem::slice_mut(at, LIST as u32) }.copy_from_slice(list);
            }
        }
    }
    /// All lists; Japan's in the original program: none.
    fn lists(&self) -> Vec<Option<List>> {
        (0..LISTS).map(|k| self.address(k).map(|at| unsafe { mem::slice(at, LIST as u32) }.try_into().unwrap())).collect()
    }
    /// The block's own records.
    fn block(&self) -> &'static mut [List] {
        unsafe { mem::slice_mut(self.b.at(TOTALS.original), PROGRESS_SIZE - RECORDS as u32) }.as_chunks_mut().0
    }

    /// From `from` to `stop`; what was shown on the way, and the guest's ESP at the end.
    fn run(&self, from: u32, stop: u32, regs: EntryRegs, locals: &[(u32, u32)]) -> (Vec<u32>, u32) {
        SHOWN.lock().unwrap().clear();
        let r = self.b.run(from, regs, locals);
        assert_eq!(r.stop, stop, "from {from:#x}");
        (std::mem::take(&mut *SHOWN.lock().unwrap()), r.esp[1])
    }

    fn race(&self, track: u32, laps: u32, mode: u32) {
        // (the first row is this track)
        for (at, v) in [(ROW_TABLE, track), (0x13b058, 0), (0x13b0a0, 0), (RACE_TRACK, track), (LAPS_CHOICE, laps), (MODE, mode), (PLAYER, 0)] {
            self.b.wr(at, v);
        }
    }

    /// Everything the program reads of a track's records: for a race's set-up, on the loading
    /// screen, on the pages after a race, in the hall of fame.
    fn reads(&self, track: u32, laps: u32, mode: u32) -> Vec<(&'static str, Vec<u32>)> {
        let b = &self.b;
        let none = EntryRegs::default();
        let mut all = Vec::new();
        let mut set_up = |what, from, stop, esi| {
            self.race(track, laps, mode);
            TO_BEAT.iter().for_each(|&at| b.wr(at, 0));
            let (_, esp) = self.run(from, stop, EntryRegs { esi, ..none }, &[]);
            assert_eq!(esp, b.stack + 0x40000);
            all.push((what, TO_BEAT.map(|at| b.rd(at)).to_vec()));
        };
        match mode {
            1 => set_up("arcade", 0x3c2ab, 0x3c356, 1),
            2 => {
                set_up("time attack", 0x3d365, 0x3d439, 2);
                set_up("time attack, again", 0x3d537, 0x3d5b0, 0);
            }
            _ => {}
        }
        if mode != 2 {
            set_up("championship", 0x3ccf7, 0x3cd7f, 0);
        }

        self.race(track, laps, mode);
        let (stop, time) = if mode == 2 { (0x3da46, 0x140) } else { (0x3d9c0, 0x13c) };
        self.run(0x3d969, stop, none, &[]);
        all.push(("loading: time", vec![b.local(time)]));
        self.run(0x3dc08, 0x3dc39, none, &[]);
        all.push(("loading: lap", vec![b.local(0x138)]));
        for (what, from, stop) in [("loading: name", 0x3dad9, 0x3db24), ("loading: lap's name", 0x3dccc, 0x3dcfc)] {
            let (_, esp) = self.run(from, stop, none, &[]);
            all.push((what, vec![unsafe { mem::rd32(mem::rd32(esp)) }]));
        }

        let frame = b.stack + 0x40400;
        let page = EntryRegs { ebp: frame, ..none };
        let pages: &[(&str, u32, u32)] = match mode {
            1 => &[("page after a race", 0x4ce97, 0x4d015)],
            2 => &[("page after a time attack", 0x4dc90, 0x4ddee)],
            _ => &[],
        };
        for (what, from, stop) in pages {
            for first in [0, 6, 12] {
                b.wr(FIRST_SHOWN, first);
                b.wr(PLACES, first + 1);
                let (shown, esp) = self.run(*from, *stop, page, &[]);
                assert_eq!((shown.len(), esp), (10 * (15 - first).min(6) as usize, b.stack + 0x40000));
                all.push((what, shown));
            }
        }
        // the hall of fame: totals and laps, the place in the middle
        b.wr(0x13b098, [1, 0, 2][mode as usize]);
        b.wr(0x13b09c, laps);
        for best_laps in [0, 1] {
            b.wr(0x13b094, best_laps);
            for place in [0, 7, 14] {
                let (mut shown, esp) = self.run(0x49098, 0x4916d, page, &[(0x400 + 0x7e, place)]);
                assert_eq!(esp, b.stack + 0x40000);
                // the chosen place's replay
                let replay = unsafe { mem::rd32(frame + 0x42) };
                let list = if best_laps == 1 { lap(mode, track) } else { total(mode, track, laps) };
                assert_eq!(replay, self.address(list).unwrap() + 0x78 + 4 * place, "hall of fame, {track} {laps} {mode}");
                shown.push(unsafe { mem::rd32(replay) });
                all.push((if best_laps == 1 { "hall of fame: laps" } else { "hall of fame" }, shown));
            }
        }
        all
    }

    /// A race is over: its times go among the records (the program's only writer).
    fn race_over(&self, track: u32, laps: u32, mode: u32, seed: u32) -> Vec<u32> {
        let b = &self.b;
        self.race(track, laps, mode);
        let cars = if mode == 2 { 2 } else { 6 };
        b.wr(CAR_COUNT, cars);
        b.wr(RACE_FLAGS, [2, 1, 4][mode as usize]);
        *REPLAY.lock().unwrap() = seed & 1 == 0;
        let mut random = (seed + 1).wrapping_mul(0x9e37_79b9);
        for i in 0..6 {
            let car = 0x1296c8 + 0xcc8 * i;
            // the first two are people (they have controls), and all have finished
            b.wr(car + 0xb4, if i < 2 { 0x600000 } else { 0 });
            b.wr(car + 0x4c, 3);
            for time in [0xc3c, 0xc44] {
                random = random.wrapping_mul(0x5851_f42d).wrapping_add(0x1405_7b7e);
                b.wr(car + time, (40.0 + (random >> 16) as f32 / 90.0).to_bits());
            }
            b.wr(0x1435cc + 0x2c * i, (i != 0) as u32);
            b.wr(0x1435d0 + 0x2c * i, i);
            b.wr(0x1435d4 + 0x2c * i, u32::from_le_bytes([b'P', b'0' + i as u8, b'A' + (seed % 26) as u8, 0]));
            b.wr(PLACES + 4 * i, 0x5555);
        }
        let (mut shown, esp) = self.run(0x3dfa0, RETURN, EntryRegs { eax: mode, edx: b.at(PLACES), ..EntryRegs::default() }, &[(0, b.at(RETURN))]);
        assert_eq!(esp, b.stack + 0x40004);
        shown.extend((0..6).map(|i| b.rd(PLACES + 4 * i)));
        shown
    }
}

/// Other tests find the process as it was.
fn no_machine_left() {
    let _one = crate::bench::alone();
    unsafe { crate::MACHINE = std::ptr::null_mut() };
}

/// Every track, number of laps and mode.
fn races() -> impl Iterator<Item = (u32, u32, u32)> {
    (0..7).flat_map(|track| (0..4).flat_map(move |laps| (0..MODES).map(move |mode| (track, laps, mode))))
}

/// The program's record routines on its own tables and on ours: the seven tracks the same to the
/// last bit; Japan's lists do for Japan what another track's do for that one, and no other list is
/// touched.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn record_routines_with_the_disc() {
    let disc = crate::bench::disc();
    let folder = Folder::new("routines");
    const SEEDS: std::ops::Range<u32> = 0..8;
    let lists = made_up(1);
    // the original: what is read, then the races' results and the lists after them
    let expected: Vec<_> = {
        let p = Program::new(&disc, &folder.0, None);
        races()
            .map(|(track, laps, mode)| {
                p.put(&lists);
                let reads = p.reads(track, laps, mode);
                let race = |seed| {
                    p.put(&lists);
                    (p.race_over(track, laps, mode, seed), p.lists())
                };
                (reads, SEEDS.map(race).collect::<Vec<_>>())
            })
            .collect()
    };

    let p = Program::new(&disc, &folder.0, Some(1));
    no_way_to_the_old_tables(&p.b);
    p.block().fill([0xa5; LIST]);
    let (mut runs, mut changed) = (0, 0);
    for ((track, laps, mode), (reads, results)) in races().zip(&expected) {
        let what = format!("track {track}, laps {laps}, mode {mode}");
        p.put(&lists);
        assert_eq!(p.reads(track, laps, mode), *reads, "{what}");
        assert!(p.lists().iter().zip(&lists).all(|(a, b)| a.as_ref() == Some(b)), "{what}: read only");
        for (seed, (shown, after)) in SEEDS.zip(results) {
            p.put(&lists);
            assert_eq!(p.race_over(track, laps, mode, seed), *shown, "{what}");
            for (k, (ours, original)) in p.lists().into_iter().zip(after).enumerate() {
                assert!(ours == Some(original.unwrap_or(lists[k])), "{what}: list {k}");
                changed += (ours != Some(lists[k])) as usize;
            }
        }

        // Japan with this track's lists, and in their place others
        let own: Vec<(usize, usize)> = (0..MODES).flat_map(|m| (0..4).map(move |l| (total(m, track, l), total(m, TRACK, l))).chain([(lap(m, track), lap(m, TRACK))])).collect();
        let mut there = made_up(2);
        own.iter().for_each(|&(from, to)| there[to] = lists[from]);
        p.put(&there);
        assert_eq!(p.reads(TRACK, laps, mode), *reads, "Japan as {what}");
        for (seed, (shown, after)) in SEEDS.zip(results) {
            p.put(&there);
            assert_eq!(p.race_over(TRACK, laps, mode, seed), *shown, "Japan as {what}");
            let mut expect = there.clone();
            own.iter().for_each(|&(from, to)| expect[to] = after[from].unwrap());
            assert!(p.lists().into_iter().zip(expect).all(|(a, b)| a == Some(b)), "Japan as {what}");
        }
        runs += 1;
    }
    assert!(p.block().iter().all(|l| *l == [0xa5; LIST]), "the original's tables were written");
    assert!(changed > runs, "{changed} lists changed in {runs} x 8 races");
    println!("{runs} combinations as in the original, and on Japan; {changed} lists changed");
    drop(p);
    no_machine_left();
}

/// No instruction points into the original tables, nor steps by their modes, but in the routine that
/// loads the progress file (its defaults).
fn no_way_to_the_old_tables(b: &Bench) {
    let routine = 0x3b56c..0x3b934;
    let exe = b.m.vfs.read_all(&format!("{}\\START0\\STRT3FX.EXE", crate::vfs::INSTALL_DIR)).unwrap();
    let le = sr_le::LeImage::parse(&exe).unwrap();
    // (a list's length before and after them too: an address less a field's place)
    let tables = b.at(TOTALS.original - LIST as u32)..b.at(PROGRESS + PROGRESS_SIZE - 1);
    let mut defaults = 0;
    for f in le.fixups.iter().filter(|f| f.kind == sr_le::FixupKind::Offset32) {
        let o = le.object(f.src_object).unwrap();
        let at = (o.link_base as i64 + f.src_offset) as u32;
        if tables.contains(&b.rd(at)) {
            assert!(routine.contains(&at), "{at:#x} -> {:x?}", b.m.img.to_link(b.rd(at)));
            defaults += 1;
        }
    }
    assert_eq!(defaults, 10);
    let mut steps = 0;
    for o in b.m.img.objects.iter().filter(|o| o.code) {
        let code = unsafe { mem::slice(o.addr, o.size) };
        for i in (0..code.len() - 16).filter(|&i| code[i] == 0x69) {
            let ins = iced_x86::Decoder::with_ip(32, &code[i..i + 16], 0, iced_x86::DecoderOptions::NONE).decode();
            if ins.op_count() == 3 && [7 * TOTALS.track, 7 * LAPS.track].contains(&ins.immediate32()) {
                assert!(routine.contains(&(o.link_base + i as u32)), "{:#x}", o.link_base + i as u32);
                steps += 1;
            }
        }
    }
    assert_eq!(steps, 2);
}

/// Loaded and saved by the program itself, race after race: with Japan in the game its progress
/// file is, byte for byte, the one of the same races without.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn load_and_save_with_the_disc() {
    let disc = crate::bench::disc();
    let folder = Folder::new("progress");
    let progress = || PROGRESS_FILE.lock().unwrap().0.clone();
    // as the menus' loop does it: the load, and at its end the save
    let load = |p: &Program| p.run(0x41074, 0x41128, EntryRegs::default(), &[]);
    let save = |p: &Program| p.run(0x4152c, 0x41531, EntryRegs::default(), &[]);
    // no file: the game's first records, and Japan's like the others'
    *PROGRESS_FILE.lock().unwrap() = (None, 0);
    {
        let p = Program::new(&disc, &folder.0, Some(1));
        load(&p);
        assert!(p.lists().iter().all(|l| *l == Some(empty())));
        assert!(p.block().iter().all(|l| *l == empty()));
        save(&p);
    }
    let first = progress().unwrap();
    assert_eq!(first.len(), PROGRESS_SIZE as usize);
    *PROGRESS_FILE.lock().unwrap() = (None, 0);
    {
        let p = Program::new(&disc, &folder.0, None);
        load(&p);
        save(&p);
    }
    assert!(progress().unwrap() == first);
    fs::remove_file(folder.files().japan).unwrap();

    // three sessions of three races after races each, the second without Japan, against nine without
    let races_after_races = |japan: bool| {
        *PROGRESS_FILE.lock().unwrap() = (None, 0);
        let mut files = Vec::new();
        let mut before: Option<([u32; 2], Vec<Option<List>>)> = None;
        for session in 0..3 {
            let on = japan && session != 1;
            let p = Program::new(&disc, &folder.0, on.then_some(1));
            for n in 3 * session..3 * session + 3 {
                load(&p);
                let after_load = p.lists();
                if on {
                    let originals = (0..LISTS).filter(|&k| original_place(k).is_some());
                    assert!(p.block().iter().zip(originals).all(|(l, k)| Some(*l) == after_load[k]));
                }
                if let (true, Some((rows, lists))) = (on, &before) {
                    // Japan's as they were, the others too unless a session without Japan came between
                    let same = |k: &usize| lists[*k] == after_load[*k];
                    assert!((0..LISTS).filter(|&k| original_place(k).is_none()).all(|k| same(&k)));
                    if n % 3 != 0 {
                        assert!((0..LISTS).all(|k| same(&k)));
                        assert_eq!([0x13b058, 0x13b0a0].map(|at| p.b.rd(at)), *rows);
                    }
                }
                for (i, (track, laps, mode)) in races().skip(n as usize).step_by(5).enumerate() {
                    p.race_over(track, laps, mode, 100 * n + i as u32);
                    if on {
                        p.race_over(TRACK, laps, mode, 100 * n + i as u32);
                    }
                }
                // what is chosen in the menus: in ours the Stadium is row 7, and Japan is there
                let rows = [n % 8, (3 * n + 6) % 8];
                let original = |row: u32| [0, 1, 2, 3, 4, 5, 0, 6][row as usize];
                p.b.wr(LAPS_CHOICE, n % 4);
                [0x13b058, 0x13b0a0].into_iter().zip(rows).for_each(|(at, row)| p.b.wr(at, if on { row } else { original(row) }));
                if on {
                    before = Some((rows, p.lists()));
                }
                save(&p);
                files.push(progress().unwrap());
            }
        }
        files
    };
    let (with, without) = (races_after_races(true), races_after_races(false));
    assert_eq!(with.len(), 9);
    assert!(with.windows(2).all(|w| w[0] != w[1]));
    for (n, (a, b)) in with.iter().zip(&without).enumerate() {
        assert!(a == b, "pass {n}");
    }
    assert_eq!(folder.config(), ["JAPAN.DAT"]);
    println!("nine passes: the same progress file with Japan and without");
    no_machine_left();
}
