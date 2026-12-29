//! The last league with eight races: the six rallies, Japan, the Stadium.
//!
//! A league's races are the first rows of the menus' table of tracks ([`super::ROWS`]), as many as
//! its entry in the program's table of leagues says (123064, 1Ch bytes a league). So the leagues
//! with four, five and six races stay as they are, and the last one gets Japan and the Stadium
//! after them. The program keeps no list of races or results that could be too short: only the
//! number of races done and each driver's points.
//!
//! What it has for seven races, besides that table: the condition by race ([`CONDITIONS`]); the
//! name plates on the page where a league is chosen, seven places in the page's local variables,
//! and how they stand for four, five, six and seven races (49a95-49b64); and the picture beside
//! the next race's map (456df).
//!
//! The page moves every plate a bit in each frame from where it is to where it belongs (`3bc24`);
//! those that the league does not have go below the screen. The eighth plate's two places are in
//! [`Tables::plate`], and the page's own code moves and draws it: its loop over the seven is
//! entered once more with them.

use super::{ROW, STADIUM_ROW, Tables};
use crate::Machine;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{Site, hook, observer, operand, patch};

/// By race: -1 night or fog may come, -2 always day.
pub const CONDITIONS: [u32; 8] = [!0, !0, !0, !1, !0, !0, !0, !1];

/// The table of leagues (the first word: races), a league's bytes there, and the chosen league.
const LEAGUES: u32 = 0x123064;
const LEAGUE_SIZE: u32 = 0x1c;
const LEAGUE: u32 = 0x13b05c;
/// Races done in this championship: the next one's number.
const RACE: u32 = 0x13b068;

/// The first of the league page's plates in MENUH.SPR, in the order of the menus' rows; the
/// Stadium's, the last, comes after the six rallies'.
const PLATES: u32 = 0x35;
const STADIUM_PLATE: u32 = PLATES + 6;
/// The first of the panels beside the next race's map; the page adds the race's number.
const PANELS: u32 = 0x57;

/// Where plates go that a league does not have, in the page's units of two lines: below the screen.
const BELOW: [f32; 2] = [162.0, 300.0];
/// In the page's local variables: the seven places that the plates go to; the seven where they
/// are; the address of the one the loop is at.
const PLACE_SIZE: u32 = 0xc;
const PLACES_NOW: u32 = 0x54;
const PLACE_NOW: u32 = 0xb8;

/// Where the plate of race `i` stands when there are eight: two columns with the rows as near to
/// each other as the page has them for five, six and seven races, and the first row as for seven,
/// whose last plate stands alone in the middle.
fn place(i: u32) -> [f32; 2] {
    [(112 + 100 * (i % 2)) as f32, (46 + 38 * (i / 2)) as f32]
}

/// (The third number of a place is moved with the others, but never looked at.)
fn write(at: u32, [x, y]: [f32; 2]) {
    [x, y, 0.0].iter().zip(0..).for_each(|(v, k)| unsafe { mem::wr32(at + 4 * k, v.to_bits()) });
}

fn rd(m: &Machine, link: u32) -> u32 {
    unsafe { mem::rd32(m.img.link(link)) }
}

pub fn sites(t: &Tables) -> Vec<Site> {
    vec![
        patch("races of the last league", LEAGUES + 3 * LEAGUE_SIZE, &[7, 0, 0, 0], &[8, 0, 0, 0]),
        operand("the races' conditions", 0x3cae0, &[0x8b, 0x98, 0xe0, 0x31, 0x12, 0], 2, t.conditions),
        // the page opens: all plates below the screen
        observer("eighth league plate", 0x4960d, &[0x8b, 0x3d, 0x10, 0x56, 0x14, 0], |m, _, tramp| {
            write(m.japan.tables.plate, BELOW);
            HookResult::Resume(tramp)
        }),
        // a frame: the seven have been told where to go, for eight races not at all
        observer("league plates' places", 0x49b8f, &[0xbd, 0x35, 0, 0, 0], |m, f, tramp| {
            let eighth = m.japan.tables.plate + PLACE_SIZE;
            write(eighth, BELOW);
            if rd(m, LEAGUES + LEAGUE_SIZE * rd(m, LEAGUE)) == 8 {
                (0..7).for_each(|i| write(f.guest_esp() + PLACE_SIZE * i, place(i)));
                write(eighth, place(STADIUM_ROW));
            }
            HookResult::Resume(tramp)
        }),
        // edi = the plate, ecx = its picture
        observer("Japan's league plate", 0x49bfb, &[0x8b, 0x94, 0x24, 0xb0, 0, 0, 0], |m, f, tramp| {
            if f.edi == ROW {
                f.ecx = m.japan.sprites.league;
            }
            HookResult::Resume(tramp)
        }),
        // after the loop (edi = 7): once more for the eighth, then on (edi = 8). It takes where the
        // plate is as esp + ecx + 54h and at esp + b8h, where it goes in esi, its picture in ebp
        observer("eighth league plate drawn", 0x49c22, &[0x6a, 0, 0xb9, 0x17, 0, 0, 0], |m, f, tramp| {
            if f.edi != STADIUM_ROW {
                return HookResult::Resume(tramp);
            }
            let (now, esp) = (m.japan.tables.plate, f.guest_esp());
            f.ecx = now.wrapping_sub(PLACES_NOW).wrapping_sub(esp);
            f.esi = now + PLACE_SIZE;
            f.ebp = STADIUM_PLATE;
            unsafe { mem::wr32(esp + PLACE_NOW, now) };
            HookResult::Resume(m.img.link(0x49ba6))
        }),
        // ecx = the race; its panel
        hook("next race's panel", 0x456df, &[0x8b, 0x0d, 0x68, 0xb0, 0x13, 0], |m, f, _| {
            f.ecx = match rd(m, RACE) {
                ROW => m.japan.sprites.panel.wrapping_sub(PANELS),
                STADIUM_ROW => STADIUM_ROW - 1,
                race => race,
            };
            HookResult::Resume(m.img.link(0x456e5))
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::{Bench, SPRITE, disc};
    use crate::guest::EntryRegs;
    use crate::japan::{ROWS, Sprites};
    use std::path::Path;

    /// The numbers of pictures here.
    const JAPAN_PLATE: u32 = 0x98;
    const JAPAN_PANEL: u32 = 0x97;

    /// The program as it is, or with this (and the race's own look-up in the moved table of rows).
    fn bench(c_root: &Path, japan: bool) -> Bench {
        Bench::new(&disc(), c_root, &[(SPRITE, 4)], &[0x3cb35, 0x49613, 0x49c3d, 0x456ef, 0x4a4eb], |m| {
            if japan {
                let tables = Tables::new().unwrap();
                let mut sites = sites(&tables);
                sites.push(operand("rows", 0x3ca08, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3, tables.rows));
                crate::sites::check_all(&m.img, &sites).unwrap();
                crate::sites::apply(m, &sites).unwrap();
                m.japan.tables = tables;
                m.japan.sprites = Sprites { league: JAPAN_PLATE, panel: JAPAN_PANEL, ..Default::default() };
            }
        })
    }

    /// The league page's pictures (number, x, y), frame by frame: opened with the first of
    /// `leagues`, some frames for each.
    fn page(b: &Bench, leagues: &[u32], frames: u32) -> Vec<Vec<(u32, i32, i32)>> {
        // how much of the way is left after a frame
        let left = mem::alloc_guest(0x200).unwrap();
        unsafe { mem::wr32(left + 4 * 0x5a, 0.75f32.to_bits()) };
        b.wr(0x1364e8, left);
        b.wr(0x50516, 0);
        b.wr(0x145610, 0);
        b.wr(LEAGUE, leagues[0]);
        let none = EntryRegs::default();
        let r = b.run(0x495eb, EntryRegs { ecx: 162f32.to_bits(), esi: 300f32.to_bits(), ..none }, &[]);
        assert_eq!((r.stop, r.esp[1]), (0x49613, r.esp[0]));
        let mut all = Vec::new();
        for &league in leagues {
            b.wr(LEAGUE, league);
            for _ in 0..frames {
                let r = b.run(0x49a0a, EntryRegs { esi: 0x48, ebp: 0x1c, ..none }, &[(0xb0, 3)]);
                assert_eq!((r.stop, r.esp[1]), (0x49c3d, r.esp[0]));
                all.push(r.calls.iter().map(|c| (c.ecx, c.edx as i32, c.ebx as i32)).collect());
            }
        }
        all
    }

    /// Those that are on the screen (400 lines).
    fn seen(frame: &[(u32, i32, i32)]) -> Vec<(u32, i32, i32)> {
        frame.iter().copied().filter(|p| p.2 < 400).collect()
    }

    /// Against the real game: a championship of each league, its pages and its races.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn leagues_with_the_disc() {
        let c_root = std::env::current_exe().unwrap().with_file_name(format!("japan-championship-{}", std::process::id()));
        // the three leagues with nothing new, each opened and then changed among them
        let same = [[0, 1, 2], [1, 0, 2], [2, 1, 0]];
        // (league, race, races at night or in fog left, chance): the track, the condition, what is left
        let races = |b: &Bench, league: u32, race: u32, left: u32, seed: u32| {
            [(0x13b05c, league), (0x13b068, race), (0x13b070, left), (0x1455f8, seed), (0x145610, 0), (0x1435c4, 0)].into_iter().for_each(|(at, v)| b.wr(at, v));
            assert_eq!(b.run(0x3ca03, EntryRegs::default(), &[]).stop, 0x3cb35);
            [0x1435c0, 0x1435c4, 0x13b070].map(|at| b.rd(at))
        };
        let seeds = || (1..200u32).map(|s| s.wrapping_mul(0x9e37_79b9) >> 1);
        let lower = |b: &Bench| {
            let races = |l: u32| (0..4 + l).flat_map(move |r| (0..=l).flat_map(move |left| seeds().map(move |s| races(b, l, r, left, s))));
            (0..3).flat_map(races).collect::<Vec<_>>()
        };
        // after a race: the next one, or the championship is over
        let after = |b: &Bench, league: u32, done: u32| {
            [(0x13b05c, league), (0x13b068, done), (0x145610, 0), (0x145034, 0), (0x1455c0, 0), (0x1455f0, 0), (0x13b03c, 0)].into_iter().for_each(|(at, v)| b.wr(at, v));
            b.run(0x4a323, EntryRegs::default(), &[(0x144, 0)]);
            (b.rd(0x1455c0) == b.at(0x451cc), b.rd(0x1455f0))
        };
        let panel = |b: &Bench, race: u32| {
            b.wr(RACE, race);
            b.run(0x456d3, EntryRegs::default(), &[]).of(SPRITE, |c| c.ecx)
        };

        let b = bench(&c_root, false);
        let pages = same.map(|leagues| page(&b, &leagues, 30));
        let seven = page(&b, &[3, 2, 3], 60);
        let before = lower(&b);
        let over: Vec<_> = (0..3).flat_map(|l| (1..5 + l).map(move |r| (l, r))).map(|(l, r)| after(&b, l, r)).collect();
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(|r| panel(&b, r)[0]), [0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, 0x5d]);
        drop(b);

        let b = bench(&c_root, true);
        for (leagues, old) in same.iter().zip(&pages) {
            for (new, old) in page(&b, leagues, 30).iter().zip(old) {
                assert_eq!(seen(new), seen(old), "{leagues:?}");
            }
        }
        assert!(lower(&b) == before);
        assert_eq!((0..3).flat_map(|l| (1..5 + l).map(move |r| (l, r))).map(|(l, r)| after(&b, l, r)).collect::<Vec<_>>(), over);

        // the last league: the plates at rest, eight in the order of the races, none over another
        let all = page(&b, &[3, 2, 3], 60);
        let at_rest = seen(&all[59]);
        let plates: Vec<_> = at_rest.iter().copied().filter(|p| p.1 >= 200).collect();
        let pictures = [0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, JAPAN_PLATE, STADIUM_PLATE];
        assert_eq!(plates.iter().map(|p| p.0).collect::<Vec<_>>(), pictures);
        for (i, p) in plates.iter().enumerate() {
            // (they come from the middle, and 423.99 is drawn at 423)
            assert_eq!((p.1, p.2), ([224, 423][i % 2], 92 + 76 * (i as i32 / 2)));
        }
        // all the rest is where it was in every frame, also on the way to the league before, where
        // both are gone, and back
        let without = |frame: &[(u32, i32, i32)]| frame.iter().copied().filter(|p| ![JAPAN_PLATE, STADIUM_PLATE].contains(&p.0)).collect::<Vec<_>>();
        assert!(all.iter().zip(&seven).all(|(new, old)| without(new) == without(old)));
        assert_eq!(seen(&all[119]), seen(&seven[119]));
        assert_eq!(seen(&all[179]).len(), at_rest.len());

        let none_or_any = [true, true, true, false, true, true, true, false];
        let mut special = [0; 8];
        for seed in seeds() {
            // a whole championship: three races at night or in fog at the most
            let mut left = 3;
            for race in 0..8 {
                let [track, condition, now] = races(&b, 3, race, left, seed);
                assert_eq!(track, ROWS[race as usize]);
                assert!(condition <= 2 && now == left - (condition != 0) as u32);
                special[race as usize] += (condition != 0) as u32;
                left = now;
            }
        }
        assert_eq!(special.map(|n| n > 0), none_or_any);
        assert!((1..8).all(|done| after(&b, 3, done) == (true, 0)));
        assert_eq!(after(&b, 3, 8), (false, 1));
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7].map(|r| panel(&b, r)[0]), [0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, JAPAN_PANEL, 0x5d]);
        drop(b);
        unsafe { crate::MACHINE = std::ptr::null_mut() };
        let _ = std::fs::remove_dir_all(&c_root);
    }
}
