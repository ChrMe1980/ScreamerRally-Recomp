//! What the program looks up by the track's number in a race: tyres, music, spectators, title.
//!
//! There is no more: everything else that differs from track to track is in the track's own files.
//! Japan's are made with Rally China's ([`TEMPLATE`]), and here too it has what China has.

use super::{RACE_TRACK, TEMPLATE, TRACK, Tables};
use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{Site, hook, observer, patch};

/// China's number.
const CHINA: u32 = TEMPLATE - 1;
/// The first of the result pages' titles in GAMEH.SPR; the pages add the track's number.
const TITLES: u32 = 0x23;

pub fn sites(_t: &Tables) -> Vec<Site> {
    let track = &[0xa1, 0xc0, 0x35, 0x14, 0];
    vec![
        // the tyres: 0-6 by a table (252dc); after it the jump that left a higher number without
        // any (-1, and with it the wrong grip) goes to type 2, China's (25319)
        patch("Japan's tyres", 0x2532a, &[0x77, 0x08], &[0x77, 0xed]),
        // eax = the track, an index into the disc's music (13149c, seven entries); only without
        // Japan's own song ([`super::song`])
        observer("Japan's music", 0x3795f, &[0x8b, 0x04, 0x85, 0x9c, 0x14, 0x13, 0], |_, f, tramp| {
            f.eax = as_china(f.eax);
            HookResult::Resume(tramp)
        }),
        // eax = the track, for the name `ambient<n>` (the disc has 0-6, the seven of them alike)
        hook("Japan's spectators", 0x373e0, track, |m, f, _| {
            f.eax = as_china(race_track(m));
            HookResult::Resume(m.img.link(0x373e5))
        }),
        // eax = the track; the title of the three pages after a race
        hook("Japan's title (records)", 0x4cbb6, track, |m, f, _| title(m, f, 0x4cbbb)),
        hook("Japan's title (results)", 0x4d417, track, |m, f, _| title(m, f, 0x4d41c)),
        hook("Japan's title (time attack)", 0x4db2b, track, |m, f, _| title(m, f, 0x4db30)),
    ]
}

fn race_track(m: &Machine) -> u32 {
    unsafe { mem::rd32(m.img.link(RACE_TRACK)) }
}

/// The track whose music and spectators track `n` has.
fn as_china(n: u32) -> u32 {
    if n == TRACK { CHINA } else { n }
}

/// What is added to [`TITLES`]: the track, or what makes the sum the added picture.
fn title(m: &mut Machine, f: &mut HookFrame, on: u32) -> HookResult {
    let track = race_track(m);
    f.eax = if track == TRACK { m.japan.sprites.title.wrapping_sub(TITLES) } else { track };
    HookResult::Resume(m.img.link(on))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::{Bench, GARAGE_PLATE, PRINT, disc};
    use crate::guest::EntryRegs;

    /// Plays a piece of the disc's music: eax = which, edx = 1: again and again.
    const PLAY: u32 = 0x50d24;

    /// Against the real game: what its own code looks up for the seven tracks is as it was, and
    /// Japan's is there.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn by_track_with_the_disc() {
        let c_root = std::env::current_exe().unwrap().with_file_name(format!("japan-race-{}", std::process::id()));
        let none = EntryRegs::default();
        for japan in [false, true] {
            let tables = Tables::default();
            let b = Bench::new(&disc(), &c_root, &[(PLAY, 0), (PRINT, 0), (GARAGE_PLATE, 0)], &[0x25334, 0x3796b, 0x37409, 0x4cbcd, 0x4d429, 0x4db42], |m| {
                if japan {
                    let sites = sites(&tables);
                    crate::sites::check_all(&m.img, &sites).unwrap();
                    crate::sites::apply(m, &sites).unwrap();
                    m.japan.sprites.title = 0x39;
                }
            });
            // as GAME.DAT gives the music
            [3, 7, 5, 8, 2, 4, 9].into_iter().zip(0..).for_each(|(v, k)| b.wr(0x13149c + 4 * k, v));
            b.wr(0x1436dc, 1);
            let car = mem::alloc_guest(0x1000).unwrap();
            for track in 0..if japan { 8 } else { 7 } {
                b.wr(RACE_TRACK, track);
                let of = |all: [u32; 8]| all[track as usize];
                // a car's tyres, its set-up without any of its own (at +8)
                unsafe { mem::wr32(car + 0x800 + 8, u32::MAX) };
                assert_eq!(b.run(0x252ff, EntryRegs { eax: car, edx: car + 0x800, ..none }, &[]).stop, 0x25334);
                assert_eq!(unsafe { mem::rd32(car + 0x50) }, of([1, 2, 2, 1, 1, 2, 1, 2]), "track {track}");
                let r = b.run(0x37955, none, &[]);
                assert_eq!((r.of(PLAY, |c| c.eax), r.of(PLAY, |c| c.edx)), (vec![of([3, 7, 5, 8, 2, 4, 9, 5])], vec![1]));
                let r = b.run(0x373e0, none, &[]);
                assert_eq!(r.of(PRINT, |c| c.stack3), [0x30 + of([0, 1, 2, 3, 4, 5, 6, 2])]);
                for (from, stop) in [(0x4cbb6, 0x4cbcd), (0x4d417, 0x4d429), (0x4db2b, 0x4db42)] {
                    let r = b.run(from, none, &[]);
                    assert_eq!((r.stop, r.of(GARAGE_PLATE, |c| c.eax)), (stop, vec![of([0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x39])]));
                }
            }
        }
        unsafe { crate::MACHINE = std::ptr::null_mut() };
        let _ = std::fs::remove_dir_all(&c_root);
    }
}
