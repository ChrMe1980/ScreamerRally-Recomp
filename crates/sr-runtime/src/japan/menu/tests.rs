use std::path::PathBuf;

use super::*;
use crate::bench::{Bench, GARAGE_PLATE, PRINT, RELEASE, Run, SCENE_ENTRY, SHOW, SPRITE};
use crate::guest::EntryRegs;
use crate::japan::{ROWS, Sprites};
use crate::sites;

#[test]
fn rows() {
    let all = |won: i32| (0..10).filter(|&r| open(r, won)).collect::<Vec<u32>>();
    assert_eq!([0, 1, 2, 3, 4].map(all), [vec![0, 1, 2, 6], vec![0, 1, 2, 3, 6], vec![0, 1, 2, 3, 4, 6], vec![0, 1, 2, 3, 4, 5, 6], vec![0, 1, 2, 3, 4, 5, 6, 7]]);
    // (a file that says nonsense: a row is found all the same)
    for won in [i32::MIN, -5, -1, 5, i32::MAX] {
        assert!([0, 1, 2, ROW].iter().all(|&r| open(r, won)) && !open(8, won) && !open(u32::MAX, won));
        for r in (0..10).chain([u32::MAX]) {
            assert!(open(open_or_before(r, won), won) && open(open_or_after(r, won), won), "{r}, {won}");
        }
    }
    assert_eq!([(5, 0), (5, 3), (6, 4)].map(|(r, won)| open_or_before(r, won)), [2, 5, 6]);
    assert_eq!([(3, 0), (3, 1), (7, 4)].map(|(r, won)| open_or_after(r, won)), [6, 3, 7]);
    assert_eq!([0, 3, 4].map(last), [ROW, ROW, STADIUM_ROW]);
}

#[test]
fn pictures() {
    let first = PREVIEWS;
    let shown = |japan: u32| std::array::from_fn(|r| first.wrapping_add(picture(r as u32, first, japan)));
    // (wherever Japan's are)
    for japan in [0x8a, 0x100, 0x10] {
        assert_eq!(shown(japan), [0x4f, 0x50, 0x51, 0x52, 0x53, 0x54, japan, 0x55]);
    }
}

/// Every routine replaced, and the bytes of arguments it takes off the stack. (The one that moves
/// things to their places, 3bc24, is the program's own.)
const ROUTINES: &[(u32, u16)] = &[
    (SPRITE, 4),
    (SHOW, 0),
    (SCENE_ENTRY, 0),
    (RELEASE, 0),
    (PRINT, 0),
    (GARAGE_PLATE, 0),
    (PLACE, 0),
    (HIDE, 0),
    (REMOVE, 0),
    (TEXT, 8),
    (CLIP, 4),
    (SOUND, 8),
    // what the pages call besides: loading, the frame's beginning and end, keys, scene, fades
    (0x202d8, 0),
    (0x20b98, 0),
    (0x3a2e0, 0),
    (0x3b9e0, 4),
    (0x3bef4, 0),
    (0x3e534, 0),
    (0x4004c, 0),
    (0x407c0, 4),
    (0x40fc0, 0),
    (0x41570, 0),
    (0x4a918, 0),
    (0x4b07c, 0),
    (0x4f6de, 0),
    (0x503b0, 0),
    (0x50da0, 0),
    (0x53b90, 0),
    (0x53f1d, 0),
    (0x54b4c, 0),
    (0x78d10, 0),
    (0x82338, 0),
    (0xc0193, 12),
    (0xc0265, 4),
    (0xc0393, 16),
    (0xc03db, 0),
    (0xc0a92, 0),
    (0xc0bcd, 4),
    (0xc4281, 0),
];
/// Puts a scene entry (ebx) into the scene; hides it; takes it out.
const PLACE: u32 = 0x20bcc;
const HIDE: u32 = 0x20cfc;
const REMOVE: u32 = 0x20c40;
/// Prints the text at eax. Sets the part of the screen that is drawn on. Plays a sound.
const TEXT: u32 = 0x3ba4c;
const CLIP: u32 = 0xbff2e;
const SOUND: u32 = 0xb9f04;
/// Where a run may end.
const STOPS: &[u32] = &[
    0x3c356, 0x3ca1a, 0x3d3b1, 0x3d5fd, 0x3d713, 0x41256, 0x4311c, 0x45303, 0x45a27, 0x45fa7, 0x47e05, 0x483f8, 0x48e60, 0x48ea9, 0x49017, 0x4916d, 0x4aec8, 0x4b0a5,
];

/// Japan's pictures, as if they came after the program's 138.
const SPRITES: Sprites = Sprites { plate: 0x8a, plate_grey: 0x8b, preview: 0x8c, league: 0x8d, panel: 0x8e, title: 0x35 };

const RELIEFS: u32 = 0x143a84;
const SCENE: u32 = 0x12f860;
/// The blinking's clock, the key pressed and that there is one, the hall of fame's row.
const CLOCK: u32 = 0x50516;
const KEY: u32 = 0x14502c;
const ANY_KEY: u32 = 0x145028;
const FAME_ROW: u32 = 0x13b0a0;
const RACE_TRACK: u32 = 0x1435c0;
const ONE: u32 = 1.0f32.to_bits();

/// The program as it was, or with these menus; and what they need to run without the game.
struct Menus {
    b: Bench,
    japan: bool,
}

impl Menus {
    fn new(japan: bool) -> Menus {
        // (an empty drive C: beside the test program)
        let c_root: PathBuf = std::env::current_exe().unwrap().with_file_name(format!("japan-menus-{}", std::process::id()));
        let b = Bench::new(&crate::bench::disc(), &c_root, ROUTINES, STOPS, |m| {
            if japan {
                let tables = Tables::new().unwrap();
                let all = super::sites(&tables);
                sites::check_all(&m.img, &all).unwrap();
                sites::apply(m, &all).unwrap();
                (m.japan.on, m.japan.tables, m.japan.sprites) = (true, tables, SPRITES);
            }
        });
        let _ = std::fs::remove_dir_all(&c_root);
        let factors = mem::alloc_guest(0x400).unwrap();
        (0..0x100).for_each(|i| unsafe { mem::wr32(factors + 4 * i, 0.5f32.to_bits()) });
        // how far things move in a frame, its length; no pause, no network, no fade
        [(0x1364e8, factors), (0x1469c4, 0.02f32.to_bits()), (0x13b090, 1)].iter().for_each(|&(at, v)| b.wr(at, v));
        [0x1316c0, 0x145610, 0x145034, 0x1455c4, 0x1455c8, 0x1455cc].iter().for_each(|&at| b.wr(at, 0));
        Menus { b, japan }
    }

    fn rows(&self) -> u32 {
        if self.japan { 8 } else { 7 }
    }

    fn open(&self, row: u32, won: i32) -> bool {
        if self.japan { open(row, won) } else { row as i32 <= won + 2 }
    }

    fn last(&self, won: i32) -> u32 {
        (0..self.rows()).rev().find(|&r| self.open(r, won)).unwrap()
    }

    /// The row a key leads to: the next open one, or none.
    fn next(&self, row: u32, won: i32, forward: bool) -> u32 {
        let ahead = |r: &u32| self.open(*r, won);
        if forward { (row + 1..self.rows()).find(ahead).unwrap_or(row) } else { (0..row).rev().find(ahead).unwrap_or(row) }
    }

    /// The picture of a row in a series.
    fn picture(&self, row: u32, first: u32, japan: u32) -> u32 {
        match row {
            6 if self.japan => japan,
            7 => first + 6,
            r => first + r,
        }
    }

    fn track(&self, row: u32) -> u32 {
        if self.japan { ROWS[row as usize] } else { [2, 3, 4, 5, 1, 0, 6][row as usize] }
    }
}

/// A picture drawn: its number, its left end, its height in 400 lines.
type Drawn = (u32, i32, i32);

fn drawn(r: &Run) -> Vec<Drawn> {
    assert_eq!(r.esp[0], r.esp[1]);
    r.calls.iter().filter(|c| c.routine == SPRITE).map(|c| (c.ecx, c.edx as i32, c.ebx as i32)).collect()
}

/// The keys the lists know.
const UP: u32 = 1;
const DOWN: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
const ENTER: u32 = 0x10;

impl Menus {
    /// The list opens with this row.
    fn open_list(&self, won: i32, row: u32) {
        self.b.wr(WON, won as u32);
        self.b.wr(CHOSEN, row);
        assert_eq!(self.b.run(0x47cf2, EntryRegs::default(), &[]).stop, 0x47e05);
    }

    /// One frame of it, with this key.
    fn list_frame(&self, key: u32, clock: u32) -> Vec<Drawn> {
        self.b.wr(KEY, key);
        self.b.wr(ANY_KEY, (key != 0) as u32);
        self.b.wr(CLOCK, clock);
        let row = self.b.rd(CHOSEN);
        let r = self.b.run(0x47edd, EntryRegs::default(), &[]);
        assert_eq!(r.stop, 0x47e05);
        // a sound when the row changes; the rows are drawn below the title, the rest anywhere
        assert_eq!(r.calls.iter().filter(|c| c.routine == SOUND).count(), (row != self.b.rd(CHOSEN) || key == ENTER) as usize);
        let clips: Vec<usize> = (0..r.calls.len()).filter(|&i| r.calls[i].routine == CLIP).collect();
        assert_eq!((clips.len(), r.calls[clips[0]].ebx, r.calls[clips[1]].ebx), (2, 58, 0));
        assert_eq!(r.calls[clips[0]..clips[1]].iter().filter(|c| c.routine == SPRITE).count(), self.rows() as usize);
        drawn(&r)
    }

    /// The list when nothing moves any more.
    fn list_at_rest(&self, won: i32, row: u32, lit: bool) -> Vec<Drawn> {
        let last = self.rows() - 1;
        let top = if row <= 1 { 0 } else if row >= last - 1 { last - 3 } else { row - 1 };
        let plate = |r: u32| match r {
            _ if !self.open(r, won) => 0x4e,
            _ if r == row && lit => self.picture(r, PLATES, SPRITES.plate),
            _ => self.picture(r, GREY_PLATES, SPRITES.plate_grey),
        };
        let mut all: Vec<Drawn> = (0..=last).map(|r| (plate(r), 36, 84 + 80 * (r as i32 - top as i32))).collect();
        all.extend([(self.picture(row, PREVIEWS, SPRITES.preview), 240, 96), (0x0a, 8, 4), (0x56, 522, 8)]);
        all
    }

    /// From the first row to the last of the first `rows` and back, all frames.
    fn walk(&self, won: i32, rows: u32, frames: u32) -> Vec<Vec<Drawn>> {
        self.open_list(won, 0);
        let mut all = Vec::new();
        for key in [vec![DOWN; rows as usize - 1], vec![UP; rows as usize - 1]].concat() {
            all.push(self.list_frame(key, 0));
            all.extend((1..frames).map(|k| self.list_frame(0, 0x20 * (k & 1))));
        }
        all
    }
}

/// The arcade and split-screen list, as it was and with eight rows.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn track_list_with_the_disc() {
    let runs = |m: &Menus| -> Vec<Vec<Vec<Drawn>>> { (0..5).flat_map(|won| [1, 3, 40].map(|n| m.walk(won, (won as u32 + 3).min(5), n))).collect() };
    let mut before = Vec::new();
    for japan in [false, true] {
        let m = Menus::new(japan);
        for (won, split) in (0..5).flat_map(|w| [(w, 0), (w, 1)]) {
            m.b.wr(0x14561c, split);
            for row in 0..m.rows() + 2 {
                // a row that is not there or locked: the list opens with the first
                m.open_list(won, row);
                let row = if row < m.rows() && m.open(row, won) { row } else { 0 };
                assert_eq!(m.b.rd(CHOSEN), row);
                // (it stands where it will stay; the rows only come in from the left)
                let (first, rest) = (m.list_frame(0, 0), m.list_at_rest(won, row, false));
                assert!(first.iter().zip(&rest).all(|(a, b)| (a.0, a.2) == (b.0, b.2)), "Japan {japan}, won {won}, row {row}: {first:?}");
                (0..60).for_each(|_| _ = m.list_frame(0, 0));
                for clock in [0, 0x20, 0x5f] {
                    assert_eq!(m.list_frame(0, clock), m.list_at_rest(won, row, clock == 0x20), "Japan {japan}, won {won}, row {row}");
                }
                for (key, next) in [(UP, m.next(row, won, false)), (DOWN, m.next(row, won, true))] {
                    m.b.wr(CHOSEN, row);
                    let first = m.list_frame(key, 0);
                    assert_eq!(m.b.rd(CHOSEN), next, "Japan {japan}, won {won}, row {row}, key {key}");
                    // (its picture slides in from the right)
                    let slides = first[m.rows() as usize];
                    assert_eq!((slides.0, slides.1 > 240), (m.picture(next, PREVIEWS, SPRITES.preview), next != row));
                    (0..60).for_each(|_| _ = m.list_frame(0, 0));
                    assert_eq!(m.list_frame(0, 0x20), m.list_at_rest(won, next, true));
                }
                // on to the cars, or to the split screen's race
                m.b.wr(CHOSEN, row);
                m.list_frame(ENTER, 0);
                assert_eq!((m.b.rd(CHOSEN), m.b.rd(0x1455c0) == m.b.at(0x46d80)), (row, split == 0));
                [0x1455c0, 0x1455c4, 0x1455c8, 0x1455cc].iter().for_each(|&at| m.b.wr(at, 0));
                m.b.wr(0x14561c, split);
            }
        }
        m.b.wr(0x14561c, 0);
        if !japan {
            before = runs(&m);
            continue;
        }
        // with one of the first five rows chosen everything is where it was, also on its way:
        // Japan in the Stadium's old place, the Stadium 80 lines below it (below the screen, where
        // a float has fewer digits, it may be rounded one line down on the way)
        for (old, new) in before.iter().flatten().zip(runs(&m).iter().flatten()) {
            let (stadium, x, y) = old[6];
            assert_eq!((&new[..6], &new[8..]), (&old[..6], &old[7..]));
            let below = if y + 80 >= 400 && new[7].2 == y + 81 { 81 } else { 80 };
            assert_eq!(new[6..8], [(SPRITES.plate_grey, x, y), (stadium, x, y + below)]);
        }
        // all eight rows, there and back: evenly apart in every frame
        for frames in [1, 2, 5] {
            for frame in m.walk(4, 8, frames) {
                let steps: Vec<i32> = frame[..8].windows(2).map(|w| w[1].2 - w[0].2).collect();
                assert!(frame[..8].iter().all(|d| d.1 == frame[0].1) && steps.iter().all(|s| (79..=81).contains(s)), "{frame:?}");
            }
        }
        // a network game: the Stadium only if all players have won it (one of them has 3 tracks)
        m.b.wr(WON, 4);
        m.b.wr(CHOSEN, 7);
        m.b.run(0x47cf8, EntryRegs { edi: 3, ..Default::default() }, &[]);
        assert_eq!((m.b.rd(CHOSEN), m.list_frame(0, 0)[7].0), (0, 0x4e));
        m.b.wr(CHOSEN, 6);
        m.list_frame(DOWN, 0);
        assert_eq!(m.b.rd(CHOSEN), 6);
        // what is to be seen: the tracks won, the row chosen, the pictures
        for (won, row) in [(4, 6), (4, 5), (4, 7), (0, 6), (0, 0)] {
            m.open_list(won, row);
            (0..60).for_each(|_| _ = m.list_frame(0, 0));
            println!("list {won} {row} {:?}", m.list_frame(0, 0x20));
        }
    }
}

impl Menus {
    /// The reliefs as loaded: scene entry 16 + row, an instance each.
    fn reliefs(&self) -> impl Fn(u32, u32) -> u32 {
        let instances = mem::alloc_guest(0x2000).unwrap();
        for e in 0..32 {
            self.b.wr(SCENE + 0x1c * e + 0xc, instances + 0x100 * e);
        }
        (0..8).for_each(|r| self.b.wr(RELIEFS + 8 * r, 16 + r));
        move |row, offset| unsafe { mem::rd32(instances + 0x100 * (16 + row) + offset) }
    }

    fn cells(&self, rows: impl IntoIterator<Item = u32>) -> Vec<u32> {
        rows.into_iter().map(|r| self.b.at(RELIEFS) + 8 * r).collect()
    }
}

/// The time attack and practice page, and the reliefs: loaded, given back, the next race's.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn time_attack_with_the_disc() {
    for japan in [false, true] {
        let m = Menus::new(japan);
        let (b, n, none) = (&m.b, m.rows(), EntryRegs::default());
        let relief = m.reliefs();
        let scene = b.at(SCENE);
        let frame = |key: u32, clock: u32| {
            b.wr(KEY, key);
            b.wr(CLOCK, clock);
            let r = b.run(0x45a8e, EntryRegs { eax: (key != 0) as u32, ebp: scene, ..none }, &[(0x100, 0), (0x104, 0), (0x108, 0)]);
            assert_eq!(r.stop, 0x45a27);
            r
        };
        // (while a relief comes in and the other goes out no key is taken)
        let rest = || (0..).take_while(|_| b.local(0x12c) != ONE).for_each(|_| _ = frame(0, 0));
        for won in 0..5 {
            b.wr(WON, won as u32);
            for row in 0..n + 2 {
                b.wr(CHOSEN, row);
                let r = b.run(0x4596f, none, &[(0x12c, ONE)]);
                assert_eq!((r.stop, r.of(PLACE, |c| c.ebx), r.of(SHOW, |c| c.ebx)), (0x45a27, m.cells(0..n), m.cells(0..n)));
                let row = if row < n && m.open(row, won) { row } else { 0 };
                assert_eq!(b.rd(CHOSEN), row, "Japan {japan}, won {won}");
                for (key, row) in [(0, row), (LEFT, m.next(row, won, false)), (0, row), (RIGHT, m.next(row, won, true))] {
                    let from = b.rd(CHOSEN);
                    let r = frame(key, 0);
                    let to = if key == 0 { from } else { row };
                    assert_eq!((b.rd(CHOSEN), r.of(SOUND, |_| 1).len()), (to, (from != to) as usize), "Japan {japan}, won {won}, row {from}, key {key}");
                    // the one that goes and the one that comes are seen
                    assert_eq!((r.of(HIDE, |c| c.ebx), r.of(SHOW, |c| c.ebx)), (m.cells((0..n).filter(|&r| r != from && r != to)), m.cells([to])));
                    rest();
                    for clock in [0, 0x40] {
                        let turned: Vec<u32> = (0..8).map(|r| relief(r, 0x18)).collect();
                        let r = frame(0, clock);
                        let mut all = vec![(0x0a, 8, 4), (m.picture(to, PANELS, SPRITES.panel), 432, 0)];
                        all.extend((to > 0 && clock == 0).then_some((0x88, 20, 344)));
                        all.extend((to < m.last(won) && clock == 0).then_some((0x89, 596, 344)));
                        assert_eq!(drawn(&r), all, "Japan {japan}, won {won}, row {to}");
                        assert_eq!(r.of(SHOW, |c| c.ebx), m.cells([to]));
                        assert_eq!((0..8).filter(|&r| relief(r, 0x18) != turned[r as usize]).collect::<Vec<_>>(), (0..n).collect::<Vec<_>>());
                    }
                    b.wr(CHOSEN, row);
                    b.run(0x4596f, none, &[(0x12c, ONE)]);
                }
            }
        }

        // the loader (its file's digit is the track's number + 1), and what it is given back
        let digits: Vec<u32> = (0..n).map(|r| 0x31 + m.track(r)).collect();
        if japan {
            assert_eq!(digits, b"34562187".map(u32::from));
        }
        let r = b.run(0x4ae68, none, &[]);
        assert_eq!((r.stop, r.of(PRINT, |c| c.stack3), r.of(SCENE_ENTRY, |c| c.ebx)), (0x4aec8, digits, m.cells(0..n)));
        let r = b.run(0x4b2e5, none, &[]);
        assert_eq!((r.stop, r.of(REMOVE, |c| c.ebx), r.of(RELEASE, |c| c.edx)), (0x4b0a5, m.cells(0..n), m.cells(0..n)));
        // the championship's next race
        for race in 0..n {
            b.wr(0x13b068, race);
            let r = b.run(0x45250, none, &[]);
            assert_eq!((r.stop, r.of(PLACE, |c| c.ebx), r.of(HIDE, |c| c.ebx), r.of(SHOW, |c| c.ebx)), (0x45303, m.cells(0..n), m.cells(0..n), m.cells([race])));
        }
        lists_of_what_to_load(b);
    }
}

/// What a page needs is in a list: numbers to load, to give back before that, and to give back when
/// the page ends, each closed by -1. The letters (7), whose table begins where the eighth relief
/// is, and the reliefs (9) are never there together.
fn lists_of_what_to_load(b: &Bench) {
    // the instructions naming a list: the name entry's, the time attack's and the championship's
    // next race's, the main menu's, the cars', the lists' and the hall of fame's, the race's
    let list = |at: u32| -> [Vec<u32>; 3] {
        let at = unsafe { mem::rd32(b.at(at) + 1) };
        let mut words = (0..).map(|i| unsafe { mem::rd32(at + 4 * i) });
        std::array::from_fn(|_| words.by_ref().take_while(|&w| w != u32::MAX).collect())
    };
    let mut with = [0; 2];
    for at in [0x4602a, 0x46d44, 0x45903, 0x45fac, 0x45203, 0x458a6, 0x418d5, 0x432a9, 0x44671, 0x46de5, 0x47ddb, 0x48c4c, 0x495dc, 0x4a139, 0x4125b, 0x3d860] {
        let [load, before, end] = list(at);
        if load.contains(&7) {
            with[0] += 1;
            assert!(before.contains(&9) && end.contains(&7) && !load.contains(&9), "{at:#x}");
        }
        if load.contains(&9) {
            with[1] += 1;
        }
    }
    assert_eq!(with, [2, 4]);
}

/// The hall of fame: its rows, the names, whose records it shows, which replay it plays.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn hall_of_fame_with_the_disc() {
    for japan in [false, true] {
        let m = Menus::new(japan);
        let (b, none) = (&m.b, EntryRegs::default());
        // the page's local variables: the item chosen (3, the track), the replay's number
        let locals = mem::alloc_guest(0x1000).unwrap() + 0x800;
        let set = |offset: u32, v: u32| unsafe { mem::wr32(locals + offset, v) };
        set(0x46, 3);
        set(0x7e, 0);
        let regs = EntryRegs { ebp: locals, ..none };
        for won in 0..5 {
            b.wr(WON, won);
            b.wr(FAME_ROW, 0);
            let seen: Vec<u32> = (0..9).map(|_| (b.run(0x48da3, regs, &[]).stop, b.rd(FAME_ROW)).1).collect();
            // (the rallies are there from the start, the Stadium when it is won)
            let count = m.rows() - (won < 4) as u32;
            assert_eq!(seen, (1..10).map(|i| i % count).collect::<Vec<_>>(), "Japan {japan}, won {won}");
        }
        (0..40).for_each(|i| b.wr(TEXTS + 4 * i, 0x1000 + i));
        (0..3).for_each(|i| b.wr(0x13b094 + 4 * i, 0));
        for (row, clock) in (0..m.rows()).flat_map(|r| [(r, 0), (r, 0x20)]) {
            b.wr(FAME_ROW, row);
            b.wr(CLOCK, clock);
            let r = b.run(0x48ebc, regs, &[]);
            let name = match m.track(row) {
                7 => b.m.japan.tables.name,
                t => 0x1000 + 9 + t,
            };
            assert_eq!((r.stop, r.of(TEXT, |c| c.eax)), (0x49017, vec![0x1000, 0x1002, 0x1005, name]), "Japan {japan}, row {row}");
        }
        if japan {
            assert_eq!(unsafe { mem::cstr(b.m.japan.tables.name, 16) }, b"JAPAN");
        }

        // the replay's name, and the race it starts
        let one = mem::alloc_guest(16).unwrap();
        unsafe { mem::wr32(one, 1) };
        set(0x42, one);
        for row in 0..m.rows() {
            b.wr(FAME_ROW, row);
            let r = b.run(0x48e1a, regs, &[]);
            assert_eq!((r.stop, r.esp[0] - r.esp[1]), (0x48e60, 16));
            assert_eq!(unsafe { mem::rd32(r.esp[1] + 8) }, 0x30 + m.track(row));
            assert_eq!((b.run(0x41233, none, &[]).stop, b.rd(RACE_TRACK)), (0x41256, m.track(row)));
        }

        // the records of a row are its track's. (Japan's are not in these tables: `super::records`)
        let (times, laps) = (0x13ba30, 0x141ca0);
        for (mode, track) in (0..3).flat_map(|m| (0..7).map(move |t| (m, t))) {
            for k in 0..15 {
                let car = 100 * mode + 10 * track;
                b.wr(times + 0x20d0 * mode + 0x4b0 * track + 0xb0 + 4 * k, 0);
                b.wr(times + 0x20d0 * mode + 0x4b0 * track + 0xec + 4 * k, 1000 + car);
                b.wr(laps + 0x834 * mode + 0x12c * track + 0xb0 + 4 * k, 0);
                b.wr(laps + 0x834 * mode + 0x12c * track + 0xec + 4 * k, 2000 + car);
            }
        }
        for (row, page, kind) in (0..m.rows()).filter(|&r| m.track(r) != 7).flat_map(|r| (0..3).flat_map(move |p| [(r, p, 0), (r, p, 1)])) {
            // (the first page is mode 1, the second mode 0)
            let (track, mode) = (m.track(row), [1, 0, 2][page as usize]);
            [(FAME_ROW, row), (0x13b098, page), (0x13b094, kind)].iter().for_each(|&(at, v)| b.wr(at, v));
            let r = b.run(0x49098, regs, &[]);
            let car = 0x83 + 1000 * (kind + 1) + 100 * mode + 10 * track;
            assert_eq!((r.stop, r.of(SPRITE, |c| c.ecx)), (0x4916d, vec![car; 6]), "Japan {japan}, row {row}, page {page}, {kind}");
            let table = if kind == 0 { times + 0x20d0 * mode + 0x4b0 * track } else { laps + 0x834 * mode + 0x12c * track };
            assert_eq!(unsafe { mem::rd32(locals + 0x42) }, b.at(table + 0x78));
        }
    }
}

/// Every way from a row to a race's track.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn races_with_the_disc() {
    for japan in [false, true] {
        let m = Menus::new(japan);
        let (b, none) = (&m.b, EntryRegs::default());
        // nothing names the old table any more: none of the places the program's file lists as
        // addresses (any four bytes of the image could look like one, by where it was loaded)
        let exe = b.m.vfs.read_all(&format!("{}\\START0\\STRT3FX.EXE", crate::vfs::INSTALL_DIR)).unwrap();
        let le = sr_le::LeImage::parse(&exe).unwrap();
        let old = b.at(0x1231fc)..b.at(0x123218);
        let fields = le.fixups.iter().filter(|f| f.kind == sr_le::FixupKind::Offset32);
        let named = fields.filter(|f| {
            let object = &le.objects[f.src_object as usize - 1];
            (0..object.virtual_size as i64 - 3).contains(&f.src_offset) && old.contains(&b.rd(object.link_base + f.src_offset as u32))
        });
        assert_eq!(named.count(), if japan { 0 } else { ROW_TABLE.len() });

        // the best time and lap the arcade race is to beat
        let (time, lap) = (|t: u32| (100.0 + t as f32).to_bits(), |t: u32| (20.0 + t as f32).to_bits());
        b.wr(0x13b07c, 0);
        (0..8).for_each(|t| (b.wr(0x13db00 + 0x4b0 * t, time(t)), b.wr(0x141ca0 + 0x12c * t, lap(t))).0);
        for row in 0..m.rows() {
            let track = m.track(row);
            // arcade, time attack, practice, split screen
            for (from, to) in [(0x3c2d7, 0x3c356), (0x3d39a, 0x3d3b1), (0x3d5e6, 0x3d5fd), (0x3d6fc, 0x3d713)] {
                b.wr(CHOSEN, row);
                b.wr(RACE_TRACK, 99);
                assert_eq!((b.run(from, none, &[]).stop, b.rd(RACE_TRACK)), (to, track), "Japan {japan}, row {row}, {from:#x}");
            }
            assert_eq!((b.rd(0x1436e0), b.rd(0x1436e4)), (time(track), lap(track)));
            // the championship's race of this number
            b.wr(0x13b068, row);
            assert_eq!((b.run(0x3ca03, none, &[]).stop, b.rd(RACE_TRACK)), (0x3ca1a, track));
        }
        // the demonstration goes through the first three rows; with Japan it is always there
        for row in 0..3 {
            b.wr(0x13b0a4, row);
            assert_eq!((b.run(0x430fa, none, &[]).stop, b.rd(RACE_TRACK)), (0x4311c, if japan { TRACK } else { m.track(row) }));
        }
    }
}
