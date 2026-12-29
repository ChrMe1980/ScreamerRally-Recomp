//! The menus with eight tracks: the table of rows, the lists, the time attack, the hall of fame.
//!
//! The program's menus count rows, not tracks, and have seven: the six rallies and the Stadium.
//! The first three are open from the start, the others one after the other with every extra track
//! won (`[13b060]`, 0-4). Here row 6 is Japan, always open, and row 7 the Stadium, open when all
//! four are won ([`open`]); the keys pass over a locked row.
//!
//! * The arcade and split-screen list (47c10) shows four rows at a time and scrolls, a "?" for a
//!   locked one. Its local variables hold the places of seven rows and no more: the eighth is
//!   drawn 80 lines below the seventh.
//! * The time attack and practice page (458c0) shows one row: its relief, which turns, and its
//!   panel.
//! * The hall of fame (48c00) goes round the rows; it finds the name by the track's number.
//!
//! The reliefs (`AMAP<n>-VS.3DX`) are in a table by row at 143a84, 8 bytes each. The eighth has
//! the first entry of the table after it, the letters of the name entry (143abc): the name entry
//! gives the reliefs back before it loads its letters, and those back when it ends (its list of
//! what to load is at 123218).
//!
//! What a row shows is a picture's number: the first row's and the row added to it, in
//! `MENUH.SPR`. Japan's pictures are at the end of that file ([`super::Sprites`]), the Stadium's
//! where they were, sixth after the first.

use super::{ROW, STADIUM_ROW, Tables, TRACK};
use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::{Handler, HookResult};
use crate::mem;
use crate::sites::{Site, hook, observer, operand, patch};

/// The chosen row in the progress block, of the lists and the time attack.
const CHOSEN: u32 = 0x13b058;
/// The extra tracks won: 0-4.
const WON: u32 = 0x13b060;
/// The Stadium's row in the original program, and so its place in every series of pictures.
const STADIUM_WAS: u32 = 6;

/// The pictures of row 0: the list's plate, lit and grey; the picture beside the list; the
/// panel of the time attack.
const PLATES: u32 = 0x40;
const GREY_PLATES: u32 = 0x47;
const PREVIEWS: u32 = 0x4f;
const PANELS: u32 = 0x57;

/// The hall of fame's texts: pointers, the tracks' names from number 9 on.
const TEXTS: u32 = 0x13a75c;
const NAMES: u32 = 9;

/// The list's local variables (offsets from ESP): its current height of the seventh row (in
/// units of two lines), the rows it has besides Japan's, the number of the grey plate that comes
/// next, and one that is free while the rows are drawn (the scrolling counts in it before that).
const SEVENTH_Y: u32 = 0xa0;
const ROWS_THERE: u32 = 0xd0;
const NEXT_GREY: u32 = 0xd4;
const FREE: u32 = 0xe0;

/// Every instruction naming the table row -> track (1231fc): address, original bytes, where the
/// operand is. An eighth entry does not fit there: the program's next table begins.
const ROW_TABLE: &[(u32, &[u8], u32)] = &[
    // the race is set up: arcade (its track, its record), championship, time attack, practice,
    // split screen, a replay, the demonstration
    (0x3c2e2, &[0x8b, 0x04, 0x9d, 0xfc, 0x31, 0x12, 0], 3),
    (0x3c318, &[0x8b, 0x14, 0x9d, 0xfc, 0x31, 0x12, 0], 3),
    (0x3ca08, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x3d39f, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x3d5eb, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x3d701, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x41248, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x4310a, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    // the hall of fame: a replay's file name, the track's name (blinking or not), times, laps
    (0x48e48, &[0x8b, 0x14, 0x95, 0xfc, 0x31, 0x12, 0], 3),
    (0x48fdc, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x48ff9, &[0x8b, 0x04, 0x85, 0xfc, 0x31, 0x12, 0], 3),
    (0x49110, &[0x69, 0x8f, 0xfc, 0x31, 0x12, 0, 0xb0, 0x04, 0, 0], 2),
    (0x492aa, &[0x69, 0x04, 0x85, 0xfc, 0x31, 0x12, 0, 0xb0, 0x04, 0, 0], 3),
    (0x492ee, &[0x69, 0x80, 0xfc, 0x31, 0x12, 0, 0xb0, 0x04, 0, 0], 2),
    (0x49312, &[0x69, 0x80, 0xfc, 0x31, 0x12, 0, 0xb0, 0x04, 0, 0], 2),
    (0x49387, &[0x69, 0x14, 0x85, 0xfc, 0x31, 0x12, 0, 0xb0, 0x04, 0, 0], 3),
    (0x493fd, &[0x69, 0x8f, 0xfc, 0x31, 0x12, 0, 0x2c, 0x01, 0, 0], 2),
    (0x4946a, &[0x69, 0x04, 0x85, 0xfc, 0x31, 0x12, 0, 0x2c, 0x01, 0, 0], 3),
    (0x49494, &[0x69, 0x80, 0xfc, 0x31, 0x12, 0, 0x2c, 0x01, 0, 0], 2),
    (0x494b6, &[0x69, 0x80, 0xfc, 0x31, 0x12, 0, 0x2c, 0x01, 0, 0], 2),
    (0x49529, &[0x69, 0x04, 0x85, 0xfc, 0x31, 0x12, 0, 0x2c, 0x01, 0, 0], 3),
    // the reliefs, and a loader like theirs that nothing calls
    (0x4ae7c, &[0x8b, 0x81, 0xfc, 0x31, 0x12, 0], 2),
    (0x4af36, &[0x8b, 0x81, 0xfc, 0x31, 0x12, 0], 2),
];

/// (what, address, original bytes, new bytes).
type Patch = (&'static str, u32, &'static [u8], &'static [u8]);
const PATCHES: &[Patch] = &[
    // the demonstration (the attract mode) is always there; the program goes through its first three
    // rows (`mov eax, [13b0a4]`, the row; now 6, ROW)
    ("the demonstration's track", 0x430fa, &[0xa1, 0xa4, 0xb0, 0x13, 0], &[0xb8, 0x06, 0, 0, 0]),
    // the reliefs: loaded, given back, and placed in the championship's next race and in the time
    // attack, where the chosen one turns
    ("reliefs loaded", 0x4ae77, &[0x83, 0xf9, 0x1c], &[0x83, 0xf9, 0x20]),
    ("reliefs released", 0x4b31c, &[0x83, 0xff, 0x07], &[0x83, 0xff, 0x08]),
    ("reliefs placed (next race)", 0x4525a, &[0x8d, 0x79, 0x38], &[0x8d, 0x79, 0x40]),
    ("reliefs placed (time attack)", 0x459a9, &[0x8d, 0x7e, 0x38], &[0x8d, 0x7e, 0x40]),
    ("reliefs shown (time attack)", 0x45cd5, &[0x83, 0xf9, 0x07], &[0x83, 0xf9, 0x08]),
    // the list's first row on the screen, when it opens and in each frame: the one before the
    // chosen, but from row 5 on the fourth from the end
    ("track list opens: at the end", 0x47d25, &[0xb8, 0x03, 0, 0, 0], &[0xb8, 0x04, 0, 0, 0]),
    ("track list scrolls: at the end", 0x4809c, &[0xbe, 0x03, 0, 0, 0], &[0xbe, 0x04, 0, 0, 0]),
    // the hall of fame's rows, with the Stadium and without. (Not in the table the numbers come
    // from: its 7 is also the number of names before the page's next text)
    ("hall of fame: rows", 0x48dc7, &[0x8b, 0x80, 0xc0, 0x31, 0x12, 0], &[0xb8, 0x08, 0, 0, 0, 0x90]),
    ("hall of fame: rows without the Stadium", 0x48dcf, &[0x8b, 0x80, 0xc0, 0x31, 0x12, 0, 0x48], &[0xb8, 0x07, 0, 0, 0, 0x66, 0x90]),
];

/// (what, address, the original instructions there, handler).
type Code = (&'static str, u32, &'static [u8], Handler);
/// In the place of the original instructions.
const HOOKS: &[Code] = &[
    // a page opens with the row chosen last if it is not beyond eax + 2, else with the first; edi
    // = the tracks won (in a network game what all players have won)
    ("track list opens", 0x47cf8, &[0xa1, 0x60, 0xb0, 0x13, 0], |m, f, _| {
        f.eax = opens_up_to(rd(m, CHOSEN), f.edi as i32);
        HookResult::Resume(m.img.link(0x47cfd))
    }),
    ("time attack opens", 0x4596f, &[0xa1, 0x60, 0xb0, 0x13, 0], |m, f, _| {
        f.eax = opens_up_to(rd(m, CHOSEN), won(m));
        HookResult::Resume(m.img.link(0x45974))
    }),
    // the down key: only from a row before ecx
    ("track list: last row", 0x47fdd, &[0x8b, 0x8c, 0x24, 0xc8, 0, 0, 0], |m, f, _| {
        f.ecx = last(list_won(f));
        HookResult::Resume(m.img.link(0x47fe4))
    }),
    // the next row (edi, 0Ch * edi in esi) or the end of the rows
    ("track list: eighth row", 0x4820f, &[0x83, 0xff, 0x07, 0x7d, 0x77], |m, f, _| {
        let (y, before) = (f.guest_esp() + SEVENTH_Y, f.guest_esp() + FREE);
        let to = match f.edi {
            0..STADIUM_ROW => 0x48214,
            STADIUM_ROW => {
                // the seventh row's place, 80 lines further down
                unsafe {
                    let seventh = mem::rd32(y);
                    mem::wr32(before, seventh);
                    mem::wr32(y, (f32::from_bits(seventh) + 40.0).to_bits());
                }
                f.esi = 0xc * (STADIUM_ROW - 1);
                0x4822c
            }
            _ => {
                unsafe { mem::wr32(y, mem::rd32(before)) };
                0x4828b
            }
        };
        HookResult::Resume(m.img.link(to))
    }),
    // row edi is drawn, open (4812b: plate ebp, or the grey one) or as the "?" (48239)
    ("track list: row", 0x4822c, &[0x3b, 0xbc, 0x24, 0xd0, 0, 0, 0], |m, f, _| {
        let s = m.japan.sprites;
        let plates = match f.edi {
            ROW => Some((s.plate, s.plate_grey)),
            STADIUM_ROW => Some((PLATES + STADIUM_WAS, GREY_PLATES + STADIUM_WAS)),
            _ => None,
        };
        if let Some((lit, grey)) = plates {
            f.ebp = lit;
            unsafe { mem::wr32(f.guest_esp() + NEXT_GREY, grey) };
        }
        HookResult::Resume(m.img.link(if open(f.edi, list_won(f)) { 0x4812b } else { 0x48239 }))
    }),
    // (two values are on the FPU's stack here)
    ("track list: picture", 0x482d5, &[0x8b, 0x0d, 0x58, 0xb0, 0x13, 0], |m, f, _| {
        f.ecx = picture(rd(m, CHOSEN), PREVIEWS, m.japan.sprites.preview);
        HookResult::Resume(m.img.link(0x482db))
    }),
    // the right key and the right arrow: only from a row before eax + 2
    ("time attack: right key", 0x45bb1, &[0xa1, 0x60, 0xb0, 0x13, 0], |m, f, _| {
        f.eax = last(won(m)) - 2;
        HookResult::Resume(m.img.link(0x45bb6))
    }),
    ("time attack: right arrow", 0x45ed3, &[0xa1, 0x60, 0xb0, 0x13, 0], |m, f, _| {
        f.eax = last(won(m)) - 2;
        HookResult::Resume(m.img.link(0x45ed8))
    }),
    ("time attack: panel", 0x45e87, &[0x8b, 0x0d, 0x58, 0xb0, 0x13, 0], |m, f, _| {
        f.ecx = picture(rd(m, CHOSEN), PANELS, m.japan.sprites.panel);
        HookResult::Resume(m.img.link(0x45e8d))
    }),
    // eax = the text's number: after the original names comes the page's next text
    ("hall of fame: name", 0x4900b, &[0x8b, 0x04, 0x85, 0x5c, 0xa7, 0x13, 0], |m, f, _| {
        f.eax = if f.eax == NAMES + TRACK { m.japan.tables.name } else { rd(m, TEXTS + 4 * f.eax) };
        HookResult::Resume(m.img.link(0x49012))
    }),
];

/// Before the original instruction, which writes the row a key has led to.
const OBSERVERS: &[Code] = &[
    ("track list: up", 0x47fc1, &[0x89, 0x15, 0x58, 0xb0, 0x13, 0], |_, f, tramp| {
        f.edx = open_or_before(f.edx, list_won(f));
        HookResult::Resume(tramp)
    }),
    ("track list: down", 0x48010, &[0x89, 0x35, 0x58, 0xb0, 0x13, 0], |_, f, tramp| {
        f.esi = open_or_after(f.esi, list_won(f));
        HookResult::Resume(tramp)
    }),
    ("time attack: left", 0x45b60, &[0xa3, 0x58, 0xb0, 0x13, 0], |m, f, tramp| {
        f.eax = open_or_before(f.eax, won(m));
        HookResult::Resume(tramp)
    }),
    ("time attack: right", 0x45c04, &[0xa3, 0x58, 0xb0, 0x13, 0], |m, f, tramp| {
        f.eax = open_or_after(f.eax, won(m));
        HookResult::Resume(tramp)
    }),
];

pub fn sites(t: &Tables) -> Vec<Site> {
    let rows = ROW_TABLE.iter().map(|&(at, original, offset)| operand("table of rows", at, original, offset, t.rows));
    let patches = PATCHES.iter().map(|&(what, at, original, new)| patch(what, at, original, new));
    let hooks = HOOKS.iter().map(|&(what, at, original, handler)| hook(what, at, original, handler));
    let observers = OBSERVERS.iter().map(|&(what, at, original, handler)| observer(what, at, original, handler));
    rows.chain(patches).chain(hooks).chain(observers).collect()
}

fn rd(m: &Machine, link: u32) -> u32 {
    unsafe { mem::rd32(m.img.link(link)) }
}

fn won(m: &Machine) -> i32 {
    rd(m, WON) as i32
}

/// The tracks won as the list has them: from when it was opened, and in a network game the
/// smallest number of all players.
fn list_won(f: &HookFrame) -> i32 {
    unsafe { mem::rd32(f.guest_esp() + ROWS_THERE) as i32 }.wrapping_sub(3)
}

/// Row `row` can be chosen with this many extra tracks won.
fn open(row: u32, won: i32) -> bool {
    match row {
        0..=2 | ROW => true,
        STADIUM_ROW => STADIUM_WAS as i32 - 2 <= won,
        _ => row < ROW && row as i32 - 2 <= won,
    }
}

/// The last row that can be chosen.
fn last(won: i32) -> u32 {
    if open(STADIUM_ROW, won) { STADIUM_ROW } else { ROW }
}

/// `row` if it is open, else the next open one before it, or after it.
fn open_or_before(row: u32, won: i32) -> u32 {
    (0..=row.min(STADIUM_ROW)).rev().find(|&r| open(r, won)).unwrap_or(0)
}

fn open_or_after(row: u32, won: i32) -> u32 {
    (row..=STADIUM_ROW).find(|&r| open(r, won)).unwrap_or(ROW)
}

/// What the program adds 2 to when a page opens, to see that `chosen` is not beyond it.
fn opens_up_to(chosen: u32, won: i32) -> u32 {
    if open(chosen, won) { STADIUM_ROW - 2 } else { i32::MIN as u32 }
}

/// What the program adds to the number of a series' first picture for `row`.
fn picture(row: u32, first: u32, japan: u32) -> u32 {
    match row {
        ROW => japan.wrapping_sub(first),
        STADIUM_ROW => STADIUM_WAS,
        _ => row,
    }
}

#[cfg(test)]
mod tests;
