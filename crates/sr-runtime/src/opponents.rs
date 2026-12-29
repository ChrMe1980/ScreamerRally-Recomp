//! Every car of a race a different one, with the extra cars (`crate::extracars`) in the game.
//!
//! The program gives the computer the numbers after the player's, round and round among the first
//! four, so that with six cars in a race two come twice. The Shield it puts there itself, where
//! it may drive: in the last league, and at the highest skill once it has been won. Now each car
//! that came before in the race makes room for one that nobody drives ([`unique`]). What people
//! chose stays, also two times the same car in a split-screen race, and so does the first of
//! each of the program's own cars, the Shield among them; none is added.
//!
//! Which cars these are follows from the people's cars and from the league (in a championship)
//! or the track (else), and from nothing else: a driver keeps the car through a championship, as
//! long as the player does, and a race that is started again has the same cars. The program puts
//! them into the race's records before anything reads those, so the race, its results and its
//! replay agree; a replay brings its records with it, and is not touched, nor is the ghost of a
//! time attack. Races over a link stay as they are: both sides would have to have the cars.

use crate::Machine;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{self, Site, hook, observer};

/// The race: the number of cars, the track, and the records of 2Ch bytes, a car's number in each.
const CARS: u32 = 0x1435bc;
const TRACK: u32 = 0x1435c0;
const MODEL: u32 = 0x1435d0;
const RECORD: u32 = 0x2c;
const RECORDS: usize = 6;
/// Its kind.
const KIND: u32 = 0x1436dc;
/// The difficulty: 0 the hardest, 2 the easiest.
const LEVEL: u32 = 0x143718;
const ARCADE: u32 = 1;
const CHAMPIONSHIP: u32 = 2;
const SPLIT_SCREEN: u32 = 0x40;
const DEMO: u32 = 0x80;
/// The place of the car the camera is with.
const CAMERA_CAR: u32 = 0x13148c;
/// Not 0: over a link.
const LINK: u32 = 0x145610;
/// The championship's league.
const LEAGUE: u32 = 0x13b05c;

/// The cars that may take a repeated one's place, in this order: the extra ones, then the game's
/// four, which are only free when two people have chosen others. Never the Shield.
const SPARE: [u32; 6] = [5, 6, 0, 1, 2, 3];

/// `cars` are the race's, those of the `people` first. Every car of the computer's that came before
/// becomes the next of [`SPARE`] that is in the game (`there`) and not in the race; with an odd
/// `turn` the extra cars change places, so that both are met where there is room for one. If none is
/// left it stays.
fn unique(cars: &mut [u32], people: usize, turn: u32, there: impl Fn(u32) -> bool) {
    let mut taken = cars[..people].to_vec();
    let mut repeats = Vec::new();
    for (n, car) in cars.iter().enumerate().skip(people) {
        if taken.contains(car) {
            repeats.push(n);
        } else {
            taken.push(*car);
        }
    }
    let mut spare = SPARE;
    if turn % 2 == 1 {
        spare.swap(0, 1);
    }
    let free = spare.into_iter().filter(|&car| there(car) && !taken.contains(&car));
    for (n, car) in repeats.into_iter().zip(free) {
        cars[n] = car;
    }
}

/// The race that runs by itself shows the extra cars, by turns: the next of them from place `from`
/// on, round and round; without any the car there.
fn next_extra(cars: &[u32], from: usize) -> usize {
    (0..cars.len()).map(|k| (from + k) % cars.len()).find(|&n| SPARE[..2].contains(&cars[n])).unwrap_or(from)
}

fn shown(m: &Machine, from: u32) -> u32 {
    let count = (rd(m, CARS) as usize).min(RECORDS);
    let cars: Vec<u32> = (0..count).map(|n| rd(m, MODEL + RECORD * n as u32)).collect();
    next_extra(&cars, from as usize) as u32
}

fn rd(m: &Machine, link: u32) -> u32 {
    unsafe { mem::rd32(m.img.link(link)) }
}

/// The race's records with every car of the computer's a different one.
fn records(m: &Machine, people: usize, turn: u32) {
    let at = |n: usize| m.img.link(MODEL + RECORD * n as u32);
    let count = (rd(m, CARS) as usize).min(RECORDS);
    let mut cars: Vec<u32> = (0..count).map(|n| unsafe { mem::rd32(at(n)) }).collect();
    if people >= count {
        return;
    }
    // (diagnostics, for `tools/perf/practice.py`: the race's cars by number and its difficulty)
    if let Ok(wanted) = std::env::var("SR_RACE_CARS") {
        if let Some(v) = std::env::var("SR_RACE_LEVEL").ok().and_then(|v| v.parse().ok()) {
            unsafe { mem::wr32(m.img.link(LEVEL), v) };
        }
        wanted.split(',').filter_map(|c| c.parse().ok()).enumerate().take(count).for_each(|(n, car)| unsafe { mem::wr32(at(n), car) });
        return;
    }
    let turn = cars[..people].iter().fold(turn, |sum, &car| sum.wrapping_add(car));
    unique(&mut cars, people, turn, |car| crate::extracars::exists(m, car));
    cars.iter().enumerate().for_each(|(n, &car)| unsafe { mem::wr32(at(n), car) });
}

/// Every place in the program that this changes.
pub fn sites() -> Vec<Site> {
    let mut sites = vec![
        // the race is set up as the menus say: all kinds of races meet here
        observer("the computer's cars", 0x3c7ae, &[0x83, 0x3d, 0x10, 0x56, 0x14, 0, 1], |m, _, tramp| {
            let kind = rd(m, KIND);
            if kind & (ARCADE | CHAMPIONSHIP | SPLIT_SCREEN) != 0 && rd(m, LINK) == 0 {
                let people = if kind & SPLIT_SCREEN != 0 { 2 } else { 1 };
                records(m, people, rd(m, if kind & CHAMPIONSHIP != 0 { LEAGUE } else { TRACK }));
            }
            HookResult::Resume(tramp)
        }),
        // the race that runs by itself when nobody touches the menu has its own set-up
        observer("the demo race's cars", 0x431ab, &[0x89, 0x2d, 0x20, 0xa5, 0x13, 0], |m, _, tramp| {
            records(m, 0, rd(m, TRACK));
            HookResult::Resume(tramp)
        }),
        // whose race it shows: the car the camera begins with (edx; not in a race of people's)...
        hook("the demo race's first car", 0x37474, &[0x89, 0x15, 0x8c, 0x14, 0x13, 0], |m, f, _| {
            let car = if rd(m, KIND) & DEMO != 0 { shown(m, f.edx) } else { f.edx };
            unsafe { mem::wr32(m.img.link(CAMERA_CAR), car) };
            HookResult::Resume(m.img.link(0x3747a))
        }),
        // ...and the one it goes on to (edx) when the program changes cars, which it does nowhere else
        observer("the demo race's next car", 0x251a6, &[0x69, 0xd2, 0xc8, 0x0c, 0, 0], |m, f, tramp| {
            f.edx = shown(m, f.edx);
            HookResult::Resume(tramp)
        }),
    ];
    // (diagnostics: in an arcade race too the computer's cars get the tyres and gears of the others)
    if std::env::var("SR_RACE_SET_UP").is_ok_and(|v| v == "1") {
        sites.push(sites::patch("the computer's cars' set-up", 0x25364, &[0x75, 0x43], &[0x90, 0x90]));
    }
    sites
}

/// Must follow `crate::extracars::install`. Without an extra car the game stays as it is: its own
/// four are too few.
pub fn install(m: &mut Machine) -> Result<(), String> {
    if !SPARE[..2].iter().any(|&car| crate::extracars::exists(m, car)) {
        return Ok(());
    }
    let sites = sites();
    if let Err(e) = sites::check_all(&m.img, &sites) {
        crate::warn!("cars may come twice in a race: {e}");
        return Ok(());
    }
    sites::apply(m, &sites)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::{Bench, disc};
    use crate::cpu::HookFrame;
    use crate::guest::EntryRegs;

    const SHIELD: u32 = 4;
    /// The extra cars there may be.
    const ON: [[bool; 2]; 4] = [[true; 2], [true, false], [false, true], [false; 2]];

    fn there(on: [bool; 2]) -> impl Fn(u32) -> bool {
        move |car| car < 5 || on[car as usize - 5]
    }

    /// Only the extra cars are shown, both by turns.
    #[test]
    fn demo_shows_the_extra_cars() {
        let from = |cars: &[u32]| (0..cars.len()).map(|n| next_extra(cars, n)).collect::<Vec<_>>();
        assert_eq!(from(&[0, 1, 2, 3, 6, 5]), [4, 4, 4, 4, 4, 5]);
        assert_eq!(from(&[0, 1, 2, 3, 5, 1]), [4; 6]);
        assert_eq!(from(&[0, 1, 2, 3, 0, 1]), [0, 1, 2, 3, 4, 5]);
    }

    /// Every race there could be: all cars in all places, none, one or two of them people's.
    #[test]
    fn no_car_twice() {
        for n in 0..7u32.pow(6) {
            let before: [u32; 6] = std::array::from_fn(|k| n / 7u32.pow(k as u32) % 7);
            for (people, on, turn) in (0..3).flat_map(|p| ON.map(|on| (p, on, n % 2))) {
                let mut after = before;
                unique(&mut after, people, turn, there(on));
                let mut left = 0;
                for k in 0..6 {
                    // what people chose stays, and the first of each of the computer's
                    let repeat = k >= people && before[..k].contains(&before[k]);
                    if !repeat {
                        assert_eq!(after[k], before[k], "{before:?}, {people}");
                    } else if after[k] == before[k] {
                        left += 1;
                    } else {
                        // another only once, one that is there, and never the Shield
                        assert!(!before.contains(&after[k]) && after.iter().filter(|&&c| c == after[k]).count() == 1);
                        assert!(there(on)(after[k]) && after[k] != SHIELD);
                    }
                }
                // six cars beside the Shield are enough, five leave one twice at the most
                let missing = on.iter().filter(|&&o| !o).count();
                assert!(left <= missing, "{before:?} -> {after:?}, {people}, {on:?}");
            }
        }
    }

    #[test]
    fn both_extra_cars_are_met() {
        // the last league, whose fifth car is the Shield: room for one, by the player's car
        let race = |player: u32, others: [u32; 5], turn| {
            let mut cars = [player, others[0], others[1], others[2], others[3], others[4]];
            unique(&mut cars, 1, turn, |_| true);
            cars
        };
        assert_eq!(race(0, [1, 2, 3, 4, 1], 3), [0, 1, 2, 3, 4, 6]);
        assert_eq!(race(1, [2, 3, 4, 0, 2], 4), [1, 2, 3, 4, 0, 5]);
        // room for both
        assert_eq!(race(0, [1, 2, 3, 1, 2], 0), [0, 1, 2, 3, 5, 6]);
        assert_eq!(race(0, [1, 2, 3, 1, 2], 1), [0, 1, 2, 3, 6, 5]);
        // the player in one of them
        assert_eq!(race(5, [2, 3, 0, 1, 2], 0), [5, 2, 3, 0, 1, 6]);
        // two people in the same car; and the computer in none of theirs
        let mut cars = [2, 2, 2, 3, 1, 2];
        unique(&mut cars, 2, 0, |_| true);
        assert_eq!(cars, [2, 2, 5, 3, 1, 6]);
        let mut cars = [4, 1, 2, 3, 1, 4];
        unique(&mut cars, 2, 0, |_| true);
        assert_eq!(cars, [4, 1, 2, 3, 5, 6]);
    }

    /// The menus' choices that a race's cars could depend on.
    #[derive(Clone, Copy, Debug)]
    struct Menus {
        /// 0 championship, 1 arcade, 2 time attack, 3 split screen, 4 free laps.
        mode: u32,
        player: u32,
        second: u32,
        league: u32,
        /// The race of the championship, or the row in the list of tracks.
        race: u32,
        skill: u32,
        shield_won: u32,
        opponents: u32,
    }

    fn all_menus(on: [bool; 2]) -> Vec<Menus> {
        let mut all = Vec::new();
        for player in (0..7).filter(|&c| there(on)(c)) {
            let m = Menus { mode: 1, player, second: 0, league: 0, race: 0, skill: 0, shield_won: 0, opponents: 1 };
            for (skill, shield_won) in [(0, 0), (1, 1), (2, 0), (2, 1)] {
                let m = Menus { skill, shield_won, ..m };
                all.extend((0..7).flat_map(|race| [1, 2, 4].map(|mode| Menus { mode, race, ..m })));
                all.extend((0..4).flat_map(|league| (0..4 + league).map(move |race| Menus { mode: 0, league, race, ..m })));
                for second in (0..7).filter(|&c| there(on)(c)) {
                    all.extend([(0, 0), (0, 1), (1, 1)].map(|(race, opponents)| Menus { mode: 3, second, race, opponents, ..m }));
                }
            }
        }
        all
    }

    /// The program's own set-up of a race, to where the kinds of races meet: the race's block, its
    /// number of cars and their numbers.
    fn set_up(b: &Bench, m: Menus) -> (Vec<u8>, Vec<u32>) {
        unsafe { mem::slice_mut(b.at(CARS), 0x17c) }.fill(0);
        let values = [
            (0x145608, m.mode),
            (0x13b03c, 0),
            (0x13b100, m.player),
            (0x13b104, m.shield_won),
            (0x13b050, m.player),
            (0x13b054, m.second),
            (0x13b05c, m.league),
            (0x13b068, m.race),
            (0x13b058, m.race),
            (0x13b080, m.skill),
            (0x13b084, m.opponents),
            (0x13b06c, 6),
            // (no night, no set-up of the player's own, no link)
            (0x13b070, 0),
            (0x145614, u32::MAX),
            (LINK, 0),
        ];
        values.into_iter().for_each(|(at, v)| b.wr(at, v));
        let r = b.run(0x3c131, EntryRegs::default(), &[]);
        assert_eq!((r.stop, r.esp[1]), (0x3c7b5, r.esp[0]), "{m:?}");
        let block = unsafe { mem::slice(b.at(CARS), 0x17c) }.to_vec();
        (block, (0..6).map(|n| b.rd(MODEL + RECORD * n)).collect())
    }

    /// The race's block without its cars.
    fn rest(mut block: Vec<u8>) -> Vec<u8> {
        (0..6).for_each(|n| block[(MODEL - CARS + RECORD * n) as usize..][..4].fill(0));
        block
    }

    /// Against the real game: the races it sets up for everything the menus can say, as it is and
    /// with this; the race that runs by itself; and six different cars have all that a day and a
    /// night need.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn races_with_the_disc() {
        let c_root = std::env::current_exe().unwrap().with_file_name(format!("opponents-{}", std::process::id()));
        let bench = |on, this: bool| {
            Bench::new(&disc(), &c_root, &[], &[0x3c7b5, 0x431c9, 0x3747a, 0x251b8], |m| {
                crate::extracars::install(m, on).unwrap();
                if this {
                    install(m).unwrap();
                }
            })
        };
        let demo = |b: &Bench, track: u32| {
            b.wr(TRACK, track);
            b.wr(CARS, 6);
            assert_eq!(b.run(0x43151, EntryRegs::default(), &[]).stop, 0x431c9);
            (0..6).map(|n| b.rd(MODEL + RECORD * n)).collect::<Vec<u32>>()
        };
        let view = mem::alloc_guest(0x1000).unwrap();
        for on in ON {
            let menus = all_menus(on);
            let b = bench(on, false);
            let before: Vec<_> = menus.iter().map(|&m| set_up(&b, m)).collect();
            assert_eq!(demo(&b, 0), [0, 1, 2, 3, 0, 1]);
            drop(b);
            let b = bench(on, true);
            for (&m, (block, cars)) in menus.iter().zip(before) {
                let (now, after) = set_up(&b, m);
                assert!(rest(now) == rest(block), "{m:?}");
                let people = if m.mode == 3 { 2 } else { 1 };
                if on == [false; 2] || matches!(m.mode, 2 | 4) || m.mode == 3 && m.opponents == 0 {
                    assert_eq!(after, cars, "{on:?}, {m:?}");
                    continue;
                }
                let repeats = (people..6).filter(|&k| after[..k].contains(&after[k])).count();
                assert!(repeats <= (on != [true; 2]) as usize, "{on:?}, {m:?}: {cars:?} -> {after:?}");
                assert!((0..6).all(|k| after[k] == cars[k] || cars[..k].contains(&cars[k]) && after[k] != SHIELD), "{on:?}, {m:?}: {cars:?} -> {after:?}");
                // through a championship every driver has one car
                if m.mode == 0 {
                    assert_eq!(after, set_up(&b, Menus { race: 0, ..m }).1, "{m:?}");
                }
                assert_eq!(after, set_up(&b, m).1);
            }
            for track in 0..8 {
                let mut cars = [0, 1, 2, 3, 0, 1];
                if on != [false; 2] {
                    unique(&mut cars, 0, track, there(on));
                }
                assert_eq!(demo(&b, track), cars, "{on:?}");
                // the camera begins with a car and goes from one to the next: the extra ones only;
                // in a race of people's it is where it was
                for (kind, n) in [DEMO, ARCADE].into_iter().flat_map(|k| (0..6).map(move |n| (k, n))) {
                    let expect = if kind == DEMO { next_extra(&cars, n) } else { n } as u32;
                    b.wr(KIND, kind);
                    assert_eq!(b.run(0x37474, EntryRegs { edx: n as u32, ..Default::default() }, &[]).stop, 0x3747a);
                    assert_eq!(b.rd(CAMERA_CAR), expect, "{on:?}, {kind:#x}");
                    if kind == DEMO {
                        assert_eq!(b.run(0x251a6, EntryRegs { edx: n as u32, esi: view, ..Default::default() }, &[]).stop, 0x251b8);
                        assert_eq!(unsafe { mem::rd32(view + 0xadc) }, b.at(0x1296c8 + 0xcc8 * expect));
                    }
                }
            }
            // over a link: both sides' own business
            let cars = [0, 1, 2, 0, 1, 2];
            for (kind, link) in [(0x11, 1), (0x22, 2)] {
                cars.iter().zip(0..).for_each(|(&c, n)| b.wr(MODEL + RECORD * n, c));
                [(CARS, 6), (KIND, kind), (LINK, link)].into_iter().for_each(|(at, v)| b.wr(at, v));
                b.run(0x3c7ae, EntryRegs::default(), &[]);
                assert_eq!([0, 1, 2, 3, 4, 5].map(|n| b.rd(MODEL + RECORD * n)), cars);
            }

            // six different cars at the track loader's entry, on every track
            let folder = crate::vfs::INSTALL_DIR;
            unsafe { mem::slice_mut(b.at(0x1313bc), folder.len() as u32 + 1) }.copy_from_slice(format!("{folder}\0").as_bytes());
            let f = HookFrame { edi: 0, esi: 0, ebp: 0, esp_pushad: 0, ebx: 0, edx: 1, ecx: 0, eax: 0, eflags: 0, slot: 0 };
            for race in 0..7 {
                let (_, cars) = set_up(&b, Menus { mode: 1, player: 0, second: 0, league: 0, race, skill: 0, shield_won: 0, opponents: 1 });
                assert!(on != [true; 2] || (0..7).filter(|&c| cars.contains(&c)).eq([0, 1, 2, 3, 5, 6]));
                crate::conditions::at_track_loader(crate::machine(), &f);
                let lacks = crate::conditions::lacks();
                // (the Stadium has no night)
                assert!(lacks[0].is_none() && lacks[1].is_some() == (b.rd(TRACK) == 6), "{on:?}, {cars:?}: {lacks:?}");
            }
        }
        crate::vfs::set_extended_files([]);
        unsafe { crate::MACHINE = std::ptr::null_mut() };
        let _ = std::fs::remove_dir_all(&c_root);
    }
}
