//! Cars made for this version, beside the game's five (docs/re/cars.md, "In the game"): the
//! Lancia Stratos, number 5 (`crate::stratos`, option `gameplay.stratos`), and the Subaru
//! Impreza, number 6 (`crate::impreza`, option `gameplay.impreza`). Each has its own option,
//! applied at the start; a car keeps its number whatever the other option is (records and
//! replays hold it).
//!
//! The game numbers its cars 0-4 (Motrail, Skendell, Kino, Sonell, the bonus car Shield) and
//! loads number n as `auto<n+1>` from `GFX\CARS102.DAT` / `CARS112.DAT` (day / night). The
//! numbers after them are free, and the game has car parameters and engine samples for them,
//! left over from Screamer 2. The computer never picks them by itself: that it drives them too is
//! `crate::opponents`. So:
//!
//! * the disc's own archives are served with the new files added
//!   ([`crate::vfs::set_extended_files`]): the cars' models and textures, and the pictures of
//!   the menus and the results; every byte of the original entries stays as it is;
//! * the menus' loops over five cars become loops over six or seven ([`PATCHES`],
//!   [`OBSERVERS`], [`HOOKS`]): the arcade and split-screen list, which scrolls ([`List`]), the
//!   garage of the championship and the time attack;
//! * the choice is never saved in `CONFIG\CHOICE.DAT` (the original game, or the port with
//!   the option off, would look for a car that is not there): the first car is saved
//!   instead, and the choice is put back when the same session loads the file again
//!   ([`saving`], [`loaded`]).
//!
//! The menus load the cars in order and find them one after the other, so with the Impreza
//! alone the Stratos is loaded all the same; the list and the garage pass it over, as they
//! pass over the Shield until it is won.
//!
//! Records and replays do keep the numbers 5 and 6. With a car's option off, guards stand in
//! ([`GUARDS`]): a replay's car is driven as the Shield, and the result lists show the
//! Shield's picture for it. They change nothing for the numbers 0-4.
//!
//! Every site is checked against the original bytes before the first one is touched; if
//! anything differs the game stays as it is. All sites are here, for both cars: two hooks
//! cannot share an address.

use std::sync::Arc;

use sr_disc::dat;

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::{Handler, HookResult, hex};
use crate::mem::{self, LoadedImage};
use crate::spr::{SPR_PALETTE, append_sprites};

/// What this module has to know of an extra car.
pub struct Car {
    pub name: &'static str,
    /// Its entries in `CARS102.DAT` and `CARS112.DAT`.
    pub day: Files,
    pub night: Files,
    /// Picture, grey picture, plate in km/h, plate in mph, small side view.
    pub menu_sprites: &'static [u8],
    /// Small side view, marker of the order column.
    pub race_sprites: &'static [u8],
    /// Its place on the garage's floor (x -521 is the middle; the floor's z -785 .. 4601).
    pub garage: [i32; 3],
    /// Its row of `CAR_PARAMS` (`None`: the one in the game's data).
    pub parameters: Option<[u32; ROW]>,
}

/// `AUTO<n+1>.HIC`, `.MLB`, `.3DX`: palettes, textures, model.
pub struct Files {
    pub hic: &'static [u8],
    pub mlb: &'static [u8],
    pub model: &'static [u8],
}

/// The extra cars, from number [`FIRST`] on.
static CARS: [&Car; 2] = [&crate::stratos::CAR, &crate::impreza::CAR];
/// Which of them are in the game.
type On = [bool; CARS.len()];

/// The first extra car's number: the Stratos, `auto6`.
const FIRST: u32 = 5;
/// All numbers there can be: 0-6.
const NUMBERS: usize = FIRST as usize + CARS.len();
/// The bonus car, which the list hides until it is won.
const SHIELD: u32 = 4;

const PROGRESS: u32 = 0x13b03c;
/// The current profile (always 0 in practice).
const PROFILE: u32 = 0x13b03c;
const PROFILE_STRIDE: u32 = 0x188;
/// Profile p's car and its bonus car flag.
pub const PROFILE_CAR: u32 = 0x13b100;
const BONUS_CAR: u32 = 0x13b104;
/// The chosen cars in the progress block: the four profiles', the split screen's two.
const CHOICES: [u32; 6] = [
    PROFILE_CAR,
    PROFILE_CAR + PROFILE_STRIDE,
    PROFILE_CAR + 2 * PROFILE_STRIDE,
    PROFILE_CAR + 3 * PROFILE_STRIDE,
    0x13b050,
    0x13b054,
];
/// Race records: 2Ch each, the car's number.
const RACE_MODEL: u32 = 0x1435d0;
const RACE_RECORD: u32 = 0x2c;
/// The garage's car positions (P_1.MCM, second point list: 5 of 15 used), 0Ch each.
const GARAGE_PLACES: u32 = 0x145264;
/// The car parameters (`GAME.DAT`, `CARS.DTR`, section `CAR_PARAMS`): 20 rows of 22 dwords.
const PARAMETERS: u32 = 0x12e378;
pub const ROW: usize = 22;

/// First plate (name, speed, driven wheels) in MENUH.SPR; the menus add the car's number.
const PLATES: u32 = 0x5e;
/// The small side views: MENUH.SPR 83h + car, GAMEH.SPR 2Ah + car.
const MENU_MINI: u32 = 0x83;
const RACE_MINI: u32 = 0x2a;

/// The arcade and split-screen list (47693) keeps the places of the game's five rows, and
/// scrolls when there are more: the first row's height, the distance of two (in the game's 400
/// lines; its pictures are up to 64 high), the rows shown.
const TOP: i32 = 0x44;
const PITCH: i32 = 0x40;
const ROWS: u32 = 5;
/// How far it scrolls in a frame (a row in four).
const SCROLL: i32 = PITCH / 4;
/// The numbers its loop has after the cars' for the arrows "more above", "more below"; their
/// pictures, heights and left end, between the title and the first row, and below the last.
const UP: u32 = NUMBERS as u32;
const DOWN: u32 = UP + 1;
static ARROWS: &[u8] = include_bytes!("../../../cars/arrows.spr");
const ARROW_Y: [i32; 2] = [59, 390];
const ARROW_X: u32 = 95;
/// In that menu's local variables: the chosen car, and the picture of the row to be drawn, which
/// the loop counts (from 2Ah on; the "?" counts in ebp, from 30h on).
const CHOSEN: u32 = 0x17c;
const PICTURE: u32 = 0x180;

/// A car's added sprites' numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sprites {
    picture: u32,
    grey: u32,
    plate: u32,
    menu_mini: u32,
    race_mini: u32,
    marker: u32,
}

impl Default for Sprites {
    /// With the option off: the Shield's, for the records that hold the car.
    fn default() -> Self {
        let mini = |first| first + SHIELD;
        Sprites { picture: 0x2e, grey: 0x33, plate: PLATES + SHIELD, menu_mini: mini(MENU_MINI), race_mini: mini(RACE_MINI), marker: SHIELD }
    }
}

/// Where the list stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct List {
    /// The menu has just been opened: nothing to scroll from.
    opened: bool,
    /// The row at the top.
    first: u32,
    /// How far it has scrolled, on its way to `first`.
    scrolled: i32,
}

/// Car `n`'s row in the list (the locked Shield has one too, a "?").
fn row(n: u32, on: On) -> u32 {
    (0..n).filter(|&c| !missing(c, on)).count() as u32
}

impl List {
    /// A frame begins: far enough up or down for the chosen car, and a step on the way there.
    fn frame(&mut self, chosen: u32, on: On) {
        let row = row(chosen, on);
        self.first = self.first.clamp((row + 1).saturating_sub(ROWS), row);
        let way = self.first as i32 * PITCH - self.scrolled;
        self.scrolled += if self.opened { way } else { way.clamp(-SCROLL, SCROLL) };
        self.opened = false;
    }

    /// What the loop draws at number `n` or after it, and how high: a car, or an arrow.
    fn next(&self, n: u32, on: On) -> Option<(u32, i32)> {
        let more = [self.first > 0, self.first + ROWS < row(NUMBERS as u32, on)];
        (n..=DOWN).find_map(|n| {
            let y = match n {
                UP | DOWN => more[(n - UP) as usize].then_some(ARROW_Y[(n - UP) as usize]),
                _ if missing(n, on) => None,
                // (a row before the first and one after the last only while they move)
                _ => Some(TOP + PITCH * row(n, on) as i32 - self.scrolled).filter(|y| (TOP - PITCH + 1..TOP + PITCH * ROWS as i32).contains(y)),
            };
            Some((n, y?))
        })
    }
}

#[derive(Default)]
pub struct ExtraCars {
    on: On,
    sprites: [Sprites; CARS.len()],
    list: List,
    /// The first of the list's two arrows in MENUH.SPR.
    arrows: u32,
    /// The choices ([`CHOICES`]) saved as another car in this session: which car it was.
    picked: [Option<u32>; 6],
}

impl ExtraCars {
    /// The added sprites of car `n` (`None`: one of the game's own cars).
    fn sprites(&self, n: u32) -> Option<Sprites> {
        extra(n).map(|i| self.sprites[i])
    }
}

/// Car `n`'s place in [`CARS`] (`None`: one of the game's own).
fn extra(n: u32) -> Option<usize> {
    n.checked_sub(FIRST).map(|i| i as usize).filter(|&i| i < CARS.len())
}

/// Car `n` is one of the extra cars, and it is switched off.
fn missing(n: u32, on: On) -> bool {
    extra(n).is_some_and(|i| !on[i])
}

/// How many cars the menus load: all up to the last one that is switched on.
fn count(on: On) -> u32 {
    on.iter().rposition(|&o| o).map_or(FIRST, |i| FIRST + i as u32 + 1)
}

/// (what, address, original bytes, the number's place in them, the new number): operands that
/// do not depend on where the image is loaded.
type Patch = (&'static str, u32, &'static [u8], usize, fn(On) -> u32);
const PATCHES: &[Patch] = &[
    // the menus' cars (143a0c, 8 bytes each): loaded, released
    ("menu cars loaded", 0x4ac5f, &[0x8d, 0x79, 0x28], 2, |on| 8 * count(on)),
    ("menu cars released", 0x4b245, &[0x8d, 0x69, 0x28], 2, |on| 8 * count(on)),
    // the garage's shadows
    ("garage shadows loaded", 0x4aae9, &[0x8d, 0x71, 0x28], 2, |on| 8 * count(on)),
    ("garage shadows released", 0x4b1d3, &[0x8d, 0x79, 0x28], 2, |on| 8 * count(on)),
    ("garage cars placed", 0x433ac, &[0x8d, 0x43, 0x28], 2, |on| 8 * count(on)),
    ("garage shadows moved", 0x43811, &[0x83, 0xff, 0x05], 2, count),
    // the list of the arcade and split-screen menu: the cars and the two arrows
    ("car list rows", 0x476f9, &[0x83, 0xff, 0x05], 2, |_| DOWN + 1),
];

/// The new bytes of a patch.
fn patched((_, _, original, place, number): &Patch, on: On) -> Vec<u8> {
    let mut new = original.to_vec();
    new[*place] = number(on) as u8;
    new
}

/// Every instruction naming the garage's shadow table (143a5c, five entries, the track
/// models right after it): (address, original bytes, where the operand is). The table moves
/// down by an entry for each car more into the unused space after the cars' table (143a34):
/// seven of each fit.
const SHADOW_TABLE: &[(u32, &[u8], u32)] = &[
    (0x43330, &[0xbb, 0x5c, 0x3a, 0x14, 0], 1),
    (0x43385, &[0x8b, 0x15, 0x5c, 0x3a, 0x14, 0], 2),
    (0x4351f, &[0xb9, 0x5c, 0x3a, 0x14, 0], 1),
    (0x43716, &[0x6b, 0x35, 0x5c, 0x3a, 0x14, 0, 0x1c], 2),
    (0x4aadd, &[0xb9, 0x5c, 0x3a, 0x14, 0], 1),
    (0x4b1cd, &[0xb9, 0x5c, 0x3a, 0x14, 0], 1),
];

/// (name, address, the original instruction there, handler).
type Site = (&'static str, u32, &'static [u8], Handler);
/// Run before the original instruction.
const OBSERVERS: &[Site] = &[
    // the extra cars' wheels, in the original renderer (the native one: `native::dynamics`)
    ("round wheels", 0x8276c, &[0x8d, 0xbd, 0xa0, 0, 0, 0], crate::roundwheels::flatten_part),
    // the menu opens
    ("car list count", 0x46e67, &[0x8b, 0x15, 0x0c, 0x3a, 0x14, 0], |m, f, tramp| {
        m.extracars.list = List { opened: true, ..Default::default() };
        f.eax = count(m.extracars.on);
        HookResult::Resume(tramp)
    }),
    ("car list up", 0x473b1, &[0x4a, 0x89, 0x94, 0x24, 0x7c, 1, 0, 0], |m, f, tramp| {
        f.edx = before_up(f.edx, there(m));
        HookResult::Resume(tramp)
    }),
    ("car list down", 0x47464, &[0x43, 0x8b, 0x8c, 0x24, 0x78, 1, 0, 0], |m, f, tramp| {
        f.ebx = before_down(f.ebx, there(m));
        HookResult::Resume(tramp)
    }),
    // edi = the car, ecx = the picture: 2Ah + car, + 5 (in eax) when it is drawn grey; edx = its
    // left end
    ("car list picture", 0x476c5, &[0xb8, 0x34, 0x66, 0x13, 0], |m, f, tramp| {
        if let Some(s) = m.extracars.sprites(f.edi) {
            f.ecx = if f.eax == 0 { s.picture } else { s.grey };
        } else if f.edi >= UP {
            (f.ecx, f.edx) = (m.extracars.arrows + f.edi - UP, ARROW_X);
        }
        HookResult::Resume(tramp)
    }),
    ("car list plate", 0x4778f, &[0xb8, 0x34, 0x66, 0x13, 0], |m, f, tramp| {
        if let Some(s) = m.extracars.sprites(f.ecx) {
            f.ecx = s.plate - PLATES;
        }
        HookResult::Resume(tramp)
    }),
    ("garage places", 0x43301, &[0x8b, 0x94, 0x24, 0x5c, 1, 0, 0], |m, _f, tramp| {
        for n in FIRST..count(m.extracars.on) {
            for (i, v) in CARS[(n - FIRST) as usize].garage.into_iter().enumerate() {
                unsafe { mem::wr32(m.img.link(GARAGE_PLACES + 0xc * n + 4 * i as u32), v as u32) };
            }
        }
        HookResult::Resume(tramp)
    }),
    ("garage plate", 0x440be, &[0x8b, 0x94, 0x24, 0x80, 1, 0, 0], |m, f, tramp| {
        if let Some(s) = m.extracars.sprites(f.eax) {
            f.eax = s.plate - PLATES;
        }
        HookResult::Resume(tramp)
    }),
    // only the first four cars have set-ups: none for these
    ("garage set-up", 0x43a9d, &[0xa3, 0x14, 0x56, 0x14, 0], |m, f, tramp| {
        if extra(rd(m, PROFILE_CAR + PROFILE_STRIDE * rd(m, PROFILE))).is_some() {
            f.eax = u32::MAX;
        }
        HookResult::Resume(tramp)
    }),
];

/// In the place of the original instruction.
const HOOKS: &[Site] = &[
    // the list's next row (edi = 0 in each frame's first): its number, its height (esi) and its
    // pictures; the "?" or the Shield goes on at 47703, any other at 47717
    ("car list row", 0x476fe, &[0x83, 0xff, 0x04, 0x75, 0x14], |m, f, _| {
        let on = m.extracars.on;
        if f.edi == 0 {
            m.extracars.list.frame(unsafe { mem::rd32(f.guest_esp() + CHOSEN) }, on);
        }
        let to = match m.extracars.list.next(f.edi, on) {
            Some((n, y)) => {
                (f.edi, f.esi, f.ebp) = (n, y as u32, 0x30 + n);
                unsafe { mem::wr32(f.guest_esp() + PICTURE, 0x2a + n) };
                if n == SHIELD { 0x47703 } else { 0x47717 }
            }
            None => 0x4772d,
        };
        HookResult::Resume(m.img.link(to))
    }),
    // the garage shows its cars (edi = the number, esi / ecx = car and shadow): all but those
    // that are not there
    ("garage cars shown", 0x43556, &[0x69, 0x05, 0x3c, 0xb0, 0x13, 0, 0x88, 1, 0, 0], |m, f, _| {
        let cars = count(m.extracars.on);
        while f.edi < cars && !there(m)[f.edi as usize] {
            f.edi += 1;
            f.esi += 8;
            f.ecx += 8;
        }
        HookResult::Resume(m.img.link(if f.edi < cars { 0x4352d } else { 0x4356d }))
    }),
    // eax = 188h * the profile
    ("garage left", 0x43b2d, &[0x8b, 0x90, 0, 0xb1, 0x13, 0], |m, f, _| {
        step_choice(m, f.eax, -1);
        HookResult::Resume(m.img.link(0x43b5e))
    }),
    ("garage right", 0x43c3f, &[0xff, 0x80, 0, 0xb1, 0x13, 0], |m, f, _| {
        step_choice(m, f.eax, 1);
        HookResult::Resume(m.img.link(0x43c71))
    }),
    // the order column in a race: marker n for car n
    ("order marker", 0x4b679, &[0x8b, 0x89, 0xd0, 0x35, 0x14, 0], |m, f, _| {
        let model = unsafe { mem::rd32(m.img.link(RACE_MODEL).wrapping_add(f.ecx)) };
        f.ecx = m.extracars.sprites(model).map_or(model, |s| s.marker);
        HookResult::Resume(m.img.link(0x4b67f))
    }),
];

/// More observers, only with the Impreza on: with the Stratos alone nothing calls for them.
const IMPREZA_OBSERVERS: &[Site] = &[
    // the car parameters have just been read from GAME.DAT, once for all (36e83)
    ("car parameters", 0x36e8a, &[0xb9, 0x0c, 0x67, 0x13, 0], |m, _f, tramp| {
        write_parameters(&m.img, m.extracars.on);
        HookResult::Resume(tramp)
    }),
];

fn observers(on: On) -> impl Iterator<Item = &'static Site> {
    OBSERVERS.iter().chain(if on[1] { IMPREZA_OBSERVERS } else { &[] })
}

/// Installed whether an option is on or not: what records and replays with the extra cars
/// would upset.
const GUARDS: &[Site] = &[
    ("small car (race results)", 0x4d735, &[0xb8, 0x34, 0x66, 0x13, 0], race_mini),
    ("small car (final results)", 0x4d87d, &[0xb8, 0x34, 0x66, 0x13, 0], race_mini),
    ("small car (records)", 0x4cf75, &[0xba, 0x0c, 1, 0, 0], race_mini),
    ("small car (hall of fame)", 0x493c7, &[0xba, 0x0c, 1, 0, 0], menu_mini),
    ("small car (hall of fame, track)", 0x4955f, &[0xba, 0x0c, 1, 0, 0], menu_mini),
    // the page after a time attack of three laps
    ("small car (time attack records)", 0x4dd5f, &[0xba, 0x0c, 1, 0, 0], race_mini),
    // the race's cars are set up from its records
    ("race cars known", 0x379e4, &[0x53, 0x51, 0x56, 0x57, 0x55], |m, _f, tramp| {
        replace_missing(m);
        HookResult::Resume(tramp)
    }),
];

/// The race's records may name a car that is switched off (a replay's or a ghost's): the Shield
/// in its place. Also called where the race's cars are first asked for, before they are set up
/// (`crate::conditions`).
pub fn replace_missing(m: &Machine) {
    for n in 0..6 {
        let at = m.img.link(RACE_MODEL + RACE_RECORD * n);
        let car = unsafe { mem::rd32(at) };
        if missing(car, m.extracars.on) {
            let name = CARS[(car - FIRST) as usize].name;
            crate::info!("car {n} of this race is the {name}, which is switched off: the Shield instead");
            unsafe { mem::wr32(at, SHIELD) };
        }
    }
}

fn race_mini(m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    if let Some(s) = m.extracars.sprites(f.ecx.wrapping_sub(RACE_MINI)) {
        f.ecx = s.race_mini;
    }
    HookResult::Resume(tramp)
}

fn menu_mini(m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    if let Some(s) = m.extracars.sprites(f.ecx.wrapping_sub(MENU_MINI)) {
        f.ecx = s.menu_mini;
    }
    HookResult::Resume(tramp)
}

/// Car `n` is in the game (the Shield also while it is locked).
pub fn exists(m: &Machine, n: u32) -> bool {
    n < FIRST || extra(n).is_some_and(|i| m.extracars.on[i])
}

fn rd(m: &Machine, link: u32) -> u32 {
    unsafe { mem::rd32(m.img.link(link)) }
}

/// The cars to choose from, by number.
type There = [bool; NUMBERS];

fn which(shield: bool, on: On) -> There {
    std::array::from_fn(|n| if n as u32 == SHIELD { shield } else { !missing(n as u32, on) })
}

/// (The Shield only if it is won, or unlocked by the option.)
fn there(m: &Machine) -> There {
    which(rd(m, BONUS_CAR + PROFILE_STRIDE * rd(m, PROFILE).min(3)) != 0, m.extracars.on)
}

/// The arcade list steps from row `sel` with one subtraction or addition of its own, not
/// beyond the ends: the row to start from so that it passes over the cars that are not there.
fn before_up(sel: u32, there: There) -> u32 {
    (0..sel.min(NUMBERS as u32)).rev().find(|&n| there[n as usize]).map_or(sel, |n| n + 1)
}

fn before_down(sel: u32, there: There) -> u32 {
    (sel + 1..NUMBERS as u32).find(|&n| there[n as usize]).map_or(sel, |n| n - 1)
}

/// The garage's next car to the left or right, round the end, past those that are not there.
fn next_car(car: u32, by: i32, there: There) -> u32 {
    let step = |c: u32| (c as i32 + by).rem_euclid(NUMBERS as i32) as u32;
    let mut next = step(car.min(NUMBERS as u32 - 1));
    while !there[next as usize] {
        next = step(next);
    }
    next
}

fn step_choice(m: &Machine, profile_offset: u32, by: i32) {
    let at = m.img.link(PROFILE_CAR).wrapping_add(profile_offset);
    unsafe { mem::wr32(at, next_car(mem::rd32(at), by, there(m))) };
}

/// The rows of `CAR_PARAMS` of the cars that bring their own.
fn write_parameters(img: &LoadedImage, on: On) {
    for (i, row) in CARS.iter().enumerate().filter(|(i, _)| on[*i]).filter_map(|(i, c)| Some((i, c.parameters?))) {
        let at = img.link(PARAMETERS + (FIRST + i as u32) * 4 * ROW as u32);
        for (k, v) in row.into_iter().enumerate() {
            unsafe { mem::wr32(at + 4 * k as u32, v) };
        }
    }
}

/// The progress block is about to be saved from its copy at `shadow` (`crate::unlock`): a
/// chosen extra car is saved as the first one.
pub fn saving(m: &mut Machine, shadow: u32) {
    for (i, choice) in CHOICES.into_iter().enumerate() {
        let at = shadow + (choice - PROGRESS);
        let car = unsafe { mem::rd32(at) };
        m.extracars.picked[i] = extra(car).map(|_| car);
        if m.extracars.picked[i].is_some() {
            unsafe { mem::wr32(at, 0) };
        }
    }
}

/// The progress block was loaded: the choices of this session put back.
pub fn loaded(m: &mut Machine) {
    for (i, choice) in CHOICES.into_iter().enumerate() {
        let at = m.img.link(choice);
        let car = unsafe { mem::rd32(at) };
        if let Some(car) = after_load(car, m.extracars.on, m.extracars.picked[i]) {
            unsafe { mem::wr32(at, car) };
        }
    }
}

/// What a loaded choice becomes (`None`: it stays).
fn after_load(car: u32, on: On, picked: Option<u32>) -> Option<u32> {
    match (car, picked) {
        (0, Some(p)) if !missing(p, on) => Some(p),
        (c, _) if missing(c, on) => Some(0),
        _ => None,
    }
}

/// The original bytes of `site` in this image, its absolute operand relocated.
fn check(img: &LoadedImage, what: &str, link: u32, original: &[u8]) -> Result<Vec<u8>, String> {
    let expect = img.relocate_expected(link, original);
    let actual = unsafe { mem::slice(img.link(link), expect.len() as u32) };
    if actual != expect {
        return Err(format!("{what} at {link:#x}: original bytes differ (expected {}, found {})", hex(&expect), hex(actual)));
    }
    Ok(expect)
}

/// All sites as the original program has them.
fn check_all(img: &LoadedImage, on: On) -> Result<(), String> {
    for (what, at, original, ..) in PATCHES {
        check(img, what, *at, original)?;
    }
    for (at, original, _) in SHADOW_TABLE {
        check(img, "garage shadow table", *at, original)?;
    }
    for (what, at, original, _) in observers(on).chain(HOOKS) {
        check(img, what, *at, original)?;
    }
    Ok(())
}

/// The material type of the pictures the windows reflect.
const REFLECTION: u32 = 0xa0;

/// Where a car's library (MLB) keeps the picture its windows reflect.
struct Reflection {
    /// Its frame list ({count, colours, texel offset per frame}), and the texels' offset:
    /// rows 256 bytes apart, the same block for every frame.
    list: usize,
    texels: usize,
    width: usize,
    height: usize,
    /// Its 512 bytes in the car's palettes (HIC).
    palette: usize,
}

fn find_reflection(mlb: &[u8], hic: &[u8]) -> Option<Reflection> {
    let word = |at: usize| mlb.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    // the directory: 20h bytes per material (type, frame list, width, height, palette, ...),
    // then one with the first four words 0
    let mut at = 0;
    while word(at)? != REFLECTION {
        if (0..4).all(|k| word(at + 4 * k) == Some(0)) {
            return None;
        }
        at += 0x20;
    }
    let [list, width, height, palette] = [4, 8, 0xc, 0x10].map(|k| word(at + k).map_or(usize::MAX, |v| v as usize));
    if list >= mlb.len() || !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let texels = word(list + 8)? as usize;
    let one = (0..word(list)? as usize).all(|k| word(list + 8 + 4 * k) == Some(texels as u32));
    mlb.get(texels..texels.checked_add(256 * (height - 1) + width)?)?;
    let palette = palette.checked_add(8)?;
    hic.get(palette..palette.checked_add(SPR_PALETTE)?)?;
    one.then_some(Reflection { list, texels, width, height, palette })
}

/// The car's library and palettes with the clouds that another car's windows reflect: the 1997
/// cars all carry the same picture, and with it the extra cars' windows match theirs in the
/// menus (in a race the game puts the track's picture there). `None` if the two do not fit.
fn with_reflection_of(mlb: &[u8], hic: &[u8], other_mlb: &[u8], other_hic: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (to, from) = (find_reflection(mlb, hic)?, find_reflection(other_mlb, other_hic)?);
    if (to.width, to.height) != (from.width, from.height) {
        return None;
    }
    let (mut mlb, mut hic) = (mlb.to_vec(), hic.to_vec());
    for y in 0..to.height {
        mlb[to.texels + 256 * y..][..to.width].copy_from_slice(&other_mlb[from.texels + 256 * y..][..to.width]);
    }
    mlb[to.list + 4..to.list + 8].copy_from_slice(&other_mlb[from.list + 4..from.list + 8]);
    hic[to.palette..][..SPR_PALETTE].copy_from_slice(&other_hic[from.palette..][..SPR_PALETTE]);
    Some((mlb, hic))
}

/// What is in an archive under this name.
pub fn entry(archive: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let a = dat::Archive::parse(archive).map_err(|e| e.to_string())?;
    let e = a.find(name).ok_or_else(|| format!("no {name}"))?;
    a.read(e).map_err(|e| e.to_string())
}

/// The game speaks English: the texts (`DATA\LOCAL.DAT`) give the speed in miles, the Italian
/// ones in kilometres (docs/re/english.md).
pub fn in_miles(local: &[u8]) -> Result<bool, String> {
    let text = entry(local, "GAME.TXT")?;
    Ok(String::from_utf8_lossy(&text).lines().any(|l| l.trim().eq_ignore_ascii_case("MPH")))
}

/// The disc's four archives with the cars in them, and the numbers of those cars' sprites and of
/// the list's arrows. `read` gives the game's files by their names below its folder.
fn extended(read: &dyn Fn(&str) -> Option<Vec<u8>>, on: On) -> Result<Extended, String> {
    let file = |name: &str| read(name).ok_or_else(|| format!("cannot read {name}"));
    let mut files: Vec<(String, Arc<[u8]>)> = Vec::new();
    let mut add = |name: &str, entries: &[(&str, &[u8])]| -> Result<(), String> {
        let data = dat::with_entries(&file(name)?, entries).map_err(|e| format!("{name}: {e}"))?;
        files.push((name.to_string(), data.into()));
        Ok(())
    };
    // the cars: every one the menus load, also one that is switched off and only passed over
    let loaded = &CARS[..(count(on) - FIRST) as usize];
    let sets: [(&str, fn(&Car) -> &Files); 2] = [("GFX\\CARS102.DAT", |c| &c.day), ("GFX\\CARS112.DAT", |c| &c.night)];
    for (name, set) in sets {
        let cars = file(name)?;
        let (other_mlb, other_hic) = (entry(&cars, "AUTO1.MLB")?, entry(&cars, "AUTO1.HIC")?);
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for (car, n) in loaded.iter().zip(FIRST + 1..) {
            let Files { hic, mlb, model } = set(car);
            let clouds = with_reflection_of(mlb, hic, &other_mlb, &other_hic);
            if clouds.is_none() {
                crate::warn!("{name}: the {}'s windows keep their own reflection in the menus", car.name);
            }
            let (mlb, hic) = clouds.unwrap_or_else(|| (mlb.to_vec(), hic.to_vec()));
            entries.extend([(format!("AUTO{n}.HIC"), hic), (format!("AUTO{n}.MLB"), mlb), (format!("AUTO{n}.3DX"), model.to_vec())]);
        }
        add(name, &entries.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect::<Vec<_>>())?;
    }
    // the pictures, only of the cars that are switched on; the plates show the speed in the
    // unit of the game's text
    let mph = in_miles(&file("DATA\\LOCAL.DAT")?)?;
    let mut menu = entry(&file("GFX\\GRAF2.DAT")?, "MENUH.SPR")?;
    let mut race = entry(&file("GFX\\GAME2.DAT")?, "GAMEH.SPR")?;
    let mut sprites = [Sprites::default(); CARS.len()];
    for (i, car) in CARS.iter().enumerate().filter(|(i, _)| on[*i]) {
        let (m0, r0);
        (menu, m0) = append_sprites(&menu, car.menu_sprites, &[0, 1, if mph { 3 } else { 2 }, 4]).map_err(|e| format!("MENUH.SPR, {}: {e}", car.name))?;
        (race, r0) = append_sprites(&race, car.race_sprites, &[0, 1]).map_err(|e| format!("GAMEH.SPR, {}: {e}", car.name))?;
        sprites[i] = Sprites { picture: m0, grey: m0 + 1, plate: m0 + 2, menu_mini: m0 + 3, race_mini: r0, marker: r0 + 1 };
    }
    let arrows;
    (menu, arrows) = append_sprites(&menu, ARROWS, &[0, 1]).map_err(|e| format!("MENUH.SPR, arrows: {e}"))?;
    add("GFX\\GRAF2.DAT", &[("MENUH.SPR", &menu)])?;
    add("GFX\\GAME2.DAT", &[("GAMEH.SPR", &race)])?;
    Ok((files, sprites, arrows))
}

type Extended = (Vec<(String, Arc<[u8]>)>, [Sprites; CARS.len()], u32);

/// The names of the cars, for the log.
fn names(on: On) -> String {
    CARS.iter().zip(on).filter(|(_, o)| *o).map(|(c, _)| format!("the {}", c.name)).collect::<Vec<_>>().join(" and ")
}

/// Install the guards, and the cars `wanted` (Stratos, Impreza). Must follow
/// `crate::unlock::install` (its redirected save keeps the cars out of the progress file).
pub fn install(m: &mut Machine, wanted: On) -> Result<(), String> {
    for (name, at, original, handler) in GUARDS {
        if let Err(e) = check(&m.img, name, *at, original).and_then(|_| m.install_observer(name, *at, *handler)) {
            crate::warn!("extra cars: {e}");
        }
    }
    let tries = match wanted {
        [false, false] => vec![],
        // the Stratos without the Impreza, should only the Impreza's part not fit
        [true, true] => vec![wanted, [true, false]],
        one => vec![one],
    };
    for on in tries {
        let ready = if m.unlock.enabled { check_all(&m.img, on) } else { Err("the progress file cannot be kept clear of it".into()) };
        let built = ready.and_then(|()| extended(&|name| m.vfs.read_all(&format!("{}\\{name}", crate::vfs::INSTALL_DIR)), on));
        match built {
            Ok(files) => return put_in(m, on, files),
            Err(e) => crate::warn!("not available with this game: {} ({e})", names(on)),
        }
    }
    Ok(())
}

/// The cars `on` into the game, everything checked before.
fn put_in(m: &mut Machine, on: On, (files, sprites, arrows): Extended) -> Result<(), String> {
    for p @ (what, at, original, ..) in PATCHES {
        m.patch(what, *at, original, &patched(p, on))?;
    }
    for (at, _, operand) in SHADOW_TABLE {
        let at = m.img.link(*at) + operand;
        unsafe { mem::wr32(at, mem::rd32(at) - 8 * (count(on) - FIRST)) };
    }
    for (name, at, _, handler) in observers(on) {
        m.install_observer(name, *at, *handler)?;
    }
    for (name, at, original, handler) in HOOKS {
        let expect = check(&m.img, name, *at, original)?;
        m.install_hook(name, *at, &expect, *handler)?;
    }
    crate::vfs::set_extended_files(files);
    m.extracars.on = on;
    m.extracars.sprites = sprites;
    m.extracars.arrows = arrows;
    crate::info!("extra cars: {} (sprites: {sprites:?})", names(on));
    Ok(())
}

#[cfg(test)]
mod game_loops;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spr::Spr;
    use crate::spr::tests::{picture, spr};

    const STRATOS: On = [true, false];
    const IMPREZA: On = [false, true];
    const BOTH: On = [true, true];

    /// Every combination of the options with a car in it, with the Shield won or not, and the
    /// numbers there are to choose from.
    fn combinations() -> Vec<(On, bool, Vec<u32>)> {
        let all = |on: On, shield: bool| {
            let mut cars = vec![0, 1, 2, 3];
            cars.extend(shield.then_some(4));
            cars.extend(on[0].then_some(5));
            cars.extend(on[1].then_some(6));
            (on, shield, cars)
        };
        [STRATOS, IMPREZA, BOTH].into_iter().flat_map(|on| [all(on, false), all(on, true)]).collect()
    }

    #[test]
    fn cars_there() {
        assert_eq!([[false; 2], STRATOS, IMPREZA, BOTH].map(count), [5, 6, 7, 7]);
        for (on, shield, cars) in combinations() {
            let there = which(shield, on);
            assert_eq!((0..7).filter(|&n| there[n as usize]).collect::<Vec<_>>(), cars);
        }
        assert_eq!([0, 4, 5, 6, 7, u32::MAX].map(extra), [None, None, Some(0), Some(1), None, None]);
    }

    /// The arcade list with the game's own step: up = row - 1, not below 0; down = row + 1, not
    /// beyond the last row.
    #[test]
    fn arcade_list_steps_over_missing_cars() {
        for (on, shield, cars) in combinations() {
            let there = which(shield, on);
            for (i, &car) in cars.iter().enumerate() {
                let up = (before_up(car, there) as i32 - 1).max(0) as u32;
                let down = (before_down(car, there) + 1).min(count(on) - 1);
                assert_eq!(up, cars[i.saturating_sub(1)], "up from {car}, {on:?}, Shield {shield}");
                assert_eq!(down, cars[(i + 1).min(cars.len() - 1)], "down from {car}, {on:?}, Shield {shield}");
            }
            // from a "?" left selected (the Shield locked again)
            assert_eq!(before_up(4, which(false, on)) - 1, 3);
        }
    }

    #[test]
    fn garage_goes_round() {
        for (on, shield, cars) in combinations() {
            let there = which(shield, on);
            for (i, &car) in cars.iter().enumerate() {
                assert_eq!(next_car(car, 1, there), cars[(i + 1) % cars.len()], "right of {car}, {on:?}, Shield {shield}");
                assert_eq!(next_car(car, -1, there), cars[(i + cars.len() - 1) % cars.len()], "left of {car}, {on:?}, Shield {shield}");
            }
        }
    }

    /// What the list draws in a frame, as (number, height).
    fn drawn(list: &List, on: On) -> Vec<(u32, i32)> {
        let (mut all, mut n) = (Vec::new(), 0);
        while let Some((at, y)) = list.next(n, on) {
            all.push((at, y));
            n = at + 1;
        }
        all
    }

    /// The list at rest shows five rows, at the heights of the game's five, with the chosen car
    /// among them; a row for every car, one for the locked Shield, none for a car that is
    /// switched off; and an arrow where there is more.
    #[test]
    fn list_at_rest() {
        let places = [0x44, 0x84, 0xc4, 0x104, 0x144];
        for (on, cars) in [(STRATOS, vec![0, 1, 2, 3, 4, 5]), (IMPREZA, vec![0, 1, 2, 3, 4, 6]), (BOTH, vec![0, 1, 2, 3, 4, 5, 6])] {
            for (i, &chosen) in cars.iter().enumerate() {
                let mut list = List { opened: true, ..Default::default() };
                list.frame(chosen, on);
                let first = i.saturating_sub(4);
                let mut expect: Vec<(u32, i32)> = cars[first..first + 5].iter().copied().zip(places).collect();
                expect.extend((first > 0).then_some((UP, 59)));
                expect.extend((first + 5 < cars.len()).then_some((DOWN, 390)));
                assert_eq!(drawn(&list, on), expect, "{on:?}, car {chosen}");
            }
        }
        // nothing over anything else on the screen: line = 1.2 y + 0.499 (bfcae), pictures up to
        // 64 lines high stretched to 1.2 h + 0.4999; the title's (55 high on the English disc, one
        // more than on the Italian) at 4; 480 lines
        let lines = |y: i32, h: u32| ((1.2 * y as f64 + 0.499) as u32, (1.2 * y as f64 + 0.499) as u32 + (1.2 * h as f64 + 0.4999) as u32);
        let arrow = |i| Spr::parse(ARROWS).unwrap().record(i)[3];
        for car in &CARS {
            let h = Spr::parse(car.menu_sprites).unwrap().record(0)[3];
            assert!(places.windows(2).all(|p| lines(p[0], h).1 <= lines(p[1], h).0), "{}", car.name);
        }
        assert!(lines(59, arrow(0)).0 >= lines(4, 55).1 && lines(59, arrow(0)).1 <= lines(places[0], 64).0);
        assert!(lines(390, arrow(1)).0 >= lines(places[4], 64).1 && lines(390, arrow(1)).1 <= 480);
    }

    /// From one end to the other and back: the list moves only when it must, a quarter of a row a
    /// frame, and comes to rest where it would have been opened at one of the two ends.
    #[test]
    fn list_scrolls() {
        let mut list = List { opened: true, ..Default::default() };
        let mut frames = |chosen: u32| {
            let mut seen = Vec::new();
            loop {
                let before = list;
                list.frame(chosen, BOTH);
                assert!((list.scrolled - before.scrolled).abs() <= 0x10 || before.opened);
                // the chosen car and its neighbours never jump, and none is drawn twice
                let d = drawn(&list, BOTH);
                assert!(d.iter().any(|&(n, _)| n == chosen) || list != before);
                assert!(d.windows(2).all(|w| w[0].0 < w[1].0));
                if list == before {
                    return (seen, list.first);
                }
                seen.push(list.scrolled);
            }
        };
        assert_eq!(frames(0), (vec![0], 0));
        assert!((1..5).all(|car| frames(car) == (vec![], 0)));
        assert_eq!(frames(5), (vec![0x10, 0x20, 0x30, 0x40], 1));
        assert_eq!(frames(6), (vec![0x50, 0x60, 0x70, 0x80], 2));
        assert!((2..6).rev().all(|car| frames(car) == (vec![], 2)));
        assert_eq!(frames(1), (vec![0x70, 0x60, 0x50, 0x40], 1));
        assert_eq!(frames(0), (vec![0x30, 0x20, 0x10, 0], 0));
        // two steps before the first is done
        let mut list = List::default();
        (0..2).for_each(|_| list.frame(5, BOTH));
        // the row that leaves goes on under the title, the one that comes in is there already
        assert_eq!(drawn(&list, BOTH), [(0, 0x24), (1, 0x64), (2, 0xa4), (3, 0xe4), (4, 0x124), (5, 0x164), (UP, 59), (DOWN, 390)]);
        list.frame(6, BOTH);
        assert_eq!((list.first, list.scrolled), (2, 0x30));
    }

    /// The numbers patched in; with the Stratos alone the garage's are those of the time when it was
    /// the only one.
    #[test]
    fn numbers_patched() {
        let new = |on| PATCHES.iter().map(|p| (p.1, patched(p, on))).collect::<Vec<_>>();
        let (six, seven) = (0x30, 0x38);
        let bytes = |size, cars| {
            vec![
                (0x4ac5f, vec![0x8d, 0x79, size]),
                (0x4b245, vec![0x8d, 0x69, size]),
                (0x4aae9, vec![0x8d, 0x71, size]),
                (0x4b1d3, vec![0x8d, 0x79, size]),
                (0x433ac, vec![0x8d, 0x43, size]),
                (0x43811, vec![0x83, 0xff, cars]),
                (0x476f9, vec![0x83, 0xff, 9]),
            ]
        };
        assert_eq!(new(STRATOS), bytes(six, 6));
        assert_eq!(new(IMPREZA), bytes(seven, 7));
        assert_eq!(new(BOTH), bytes(seven, 7));
        // the garage's two tables, 8 bytes a car, between 143a0c and the track models at 143a84
        for on in [STRATOS, IMPREZA, BOTH] {
            let shadows = 0x143a5c - 8 * (count(on) - FIRST);
            assert!(0x143a0c + 8 * count(on) <= shadows && shadows + 8 * count(on) == 0x143a84);
        }
        // the places: the sixth and seventh of 15
        assert_eq!([5, 6].map(|n| GARAGE_PLACES + 0xc * n), [0x1452a0, 0x1452ac]);
        // with the Stratos alone, none of what is there for the Impreza
        assert_eq!([STRATOS, IMPREZA].map(|on| observers(on).count()), [OBSERVERS.len(), OBSERVERS.len() + IMPREZA_OBSERVERS.len()]);
    }

    #[test]
    fn choice_put_back_only_when_it_was_an_extra_car() {
        for on in [[false; 2], STRATOS, IMPREZA, BOTH] {
            for (i, car) in [(0, 5), (1, 6)] {
                // saved as 0, and put back; a number that is in the file all the same stays only
                // if the car is there
                assert_eq!(after_load(0, on, Some(car)), on[i].then_some(car));
                assert_eq!(after_load(car, on, None), (!on[i]).then_some(0));
                // another car chosen since
                assert_eq!(after_load(3, on, Some(car)), None);
            }
            for car in 0..5 {
                assert_eq!(after_load(car, on, None), None);
            }
        }
    }

    /// The small cars of results and records: the cars' own while they are on, else the
    /// Shield's; each for itself.
    #[test]
    fn records_with_a_car_switched_off() {
        let own = |k: u32| Sprites { picture: k, grey: k + 1, plate: k + 2, menu_mini: k + 3, race_mini: k + 4, marker: k + 5 };
        for on in [[false; 2], STRATOS, IMPREZA, BOTH] {
            let mut x = ExtraCars { on, ..Default::default() };
            (0..2).filter(|&i| on[i]).for_each(|i| x.sprites[i] = own(0x100 * (i as u32 + 1)));
            for n in 0..5 {
                assert!(x.sprites(n).is_none() && !missing(n, on));
            }
            for (i, n) in [(0, 5), (1, 6)] {
                let s = x.sprites(n).unwrap();
                assert_eq!(missing(n, on), !on[i]);
                if on[i] {
                    assert_eq!(s, own(0x100 * (i as u32 + 1)));
                } else {
                    assert_eq!((s.menu_mini, s.race_mini, s.marker, s.plate), (0x87, 0x2e, 4, 0x62));
                }
            }
        }
    }

    /// The cars' own files: sizes as the loaders take them, the pictures like the originals'.
    #[test]
    fn own_files() {
        for car in CARS {
            let menu = Spr::parse(car.menu_sprites).unwrap();
            assert_eq!(menu.count, 5);
            let size = |s: &Spr, i: usize| (s.record(i)[2], s.record(i)[3]);
            assert_eq!(size(&menu, 0), size(&menu, 1));
            assert!(size(&menu, 0).0 <= 142 && size(&menu, 0).1 <= 64);
            assert_eq!((size(&menu, 2), size(&menu, 3)), ((374, 44), (374, 44)));
            let race = Spr::parse(car.race_sprites).unwrap();
            assert_eq!((race.count, size(&race, 0), size(&race, 1)), (2, size(&menu, 4), (14, 14)));
            for f in [&car.day, &car.night] {
                assert!([f.hic, f.mlb, f.model].iter().all(|f| f.len() > 1000));
            }
        }
    }

    /// The colours of the picture a car's windows reflect.
    fn reflected(mlb: &[u8], hic: &[u8]) -> Vec<[u8; 2]> {
        let r = find_reflection(mlb, hic).unwrap();
        let row = |y: usize| mlb[r.texels + 256 * y..][..r.width].iter();
        (0..r.height).flat_map(row).map(|&k| hic[r.palette + 2 * k as usize..][..2].try_into().unwrap()).collect()
    }

    /// Bytes `new` differs in from `old`, as (first, last).
    fn changed(old: &[u8], new: &[u8]) -> (usize, usize) {
        assert_eq!(old.len(), new.len());
        let at = |i: &usize| old[*i] != new[*i];
        ((0..old.len()).find(at).unwrap(), (0..old.len()).rev().find(at).unwrap())
    }

    /// Another car: the same with its reflection's texels and colours turned over.
    fn another(Files { hic, mlb, .. }: &Files) -> (Vec<u8>, Vec<u8>) {
        let r = find_reflection(mlb, hic).unwrap();
        let (mut mlb, mut hic) = (mlb.to_vec(), hic.to_vec());
        for y in 0..r.height {
            mlb[r.texels + 256 * y..][..r.width].iter_mut().for_each(|t| *t = !*t);
        }
        hic[r.palette..][..512].iter_mut().for_each(|b| *b ^= 0x5a);
        (mlb, hic)
    }

    /// Taking over another car's reflection changes that picture and its palette only.
    #[test]
    fn reflection_taken_over() {
        for files in CARS.iter().flat_map(|c| [&c.day, &c.night]) {
            let Files { hic, mlb, .. } = files;
            let r = find_reflection(mlb, hic).unwrap();
            assert_eq!((r.width, r.height), (128, 128));
            // no other material uses its palette (the directory's fifth word)
            let word = |at: usize| u32::from_le_bytes(mlb[at..at + 4].try_into().unwrap());
            let users = (0..).map(|k| k * 0x20).take_while(|&at| (0..4).any(|k| word(at + 4 * k) != 0)).filter(|&at| word(at + 4) != 0 && word(at + 0x10) as usize + 8 == r.palette);
            assert_eq!(users.count(), 1);
            let (other, colours) = another(files);
            let (m, h) = with_reflection_of(mlb, hic, &other, &colours).unwrap();
            assert!(reflected(&m, &h) == reflected(&other, &colours) && reflected(&m, &h) != reflected(mlb, hic));
            assert!(m == other && h == colours);
            // files it cannot read leave the car with its own
            assert!(with_reflection_of(mlb, hic, &other[..0x40], &colours).is_none());
            assert!(with_reflection_of(mlb, hic, &other, &colours[..100]).is_none());
            assert!(with_reflection_of(mlb, hic, &[0; 64], &colours).is_none());
        }
    }

    /// The added sprites' numbers after the disc's 8Ah and 35h, for every combination.
    pub(super) fn expected_sprites(on: On) -> [Sprites; 2] {
        let from = |m, r| Sprites { picture: m, grey: m + 1, plate: m + 2, menu_mini: m + 3, race_mini: r, marker: r + 1 };
        let (first, second) = (from(0x8a, 0x35), from(0x8e, 0x37));
        match on {
            STRATOS => [first, Sprites::default()],
            IMPREZA => [Sprites::default(), first],
            _ => [first, second],
        }
    }

    /// What is served, from archives made here: the Stratos's files alone with its own option,
    /// and both cars' with the Impreza (the Stratos is loaded and passed over).
    #[test]
    fn archives_served() {
        for (text, plate) in [("KMH", 2), ("MPH", 3)] {
            let read = |name: &str| {
                let pictures = |n| spr(&vec![(1, 1); n]);
                Some(match name {
                    "GFX\\CARS102.DAT" | "GFX\\CARS112.DAT" => {
                        let (mlb, hic) = another(if name.contains("102") { &CARS[0].day } else { &CARS[0].night });
                        dat::build(&[("AUTO1.HIC", &hic, false), ("AUTO1.MLB", &mlb, false)])
                    }
                    "DATA\\LOCAL.DAT" => dat::build(&[("GAME.TXT", format!("A\r\n{text}\r\n").as_bytes(), true)]),
                    "GFX\\GRAF2.DAT" => dat::build(&[("MENUH.SPR", &pictures(0x8a), false)]),
                    "GFX\\GAME2.DAT" => dat::build(&[("GAMEH.SPR", &pictures(0x35), false)]),
                    _ => return None,
                })
            };
            for on in [STRATOS, IMPREZA, BOTH] {
                let (files, sprites, arrows) = extended(&read, on).unwrap();
                assert_eq!(sprites, expected_sprites(on), "{on:?}");
                let content = |k: usize, name: &str| {
                    let a = dat::Archive::parse(&files[k].1).unwrap();
                    a.find(name).map(|e| a.read(e).unwrap())
                };
                assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["GFX\\CARS102.DAT", "GFX\\CARS112.DAT", "GFX\\GRAF2.DAT", "GFX\\GAME2.DAT"]);
                for (i, car) in CARS.iter().enumerate() {
                    for (k, own) in [&car.day, &car.night].into_iter().enumerate() {
                        let served = (count(on) as usize) > 5 + i;
                        assert_eq!(content(k, &format!("AUTO{}.3DX", 6 + i)).as_deref(), served.then_some(own.model), "{on:?}");
                        if served {
                            let (mlb, hic) = ["MLB", "HIC"].map(|e| content(k, &format!("AUTO{}.{e}", 6 + i)).unwrap()).into();
                            assert!(reflected(&mlb, &hic) == reflected(&content(k, "AUTO1.MLB").unwrap(), &content(k, "AUTO1.HIC").unwrap()));
                        }
                    }
                }
                // each number is the car's own picture
                let (menu, race) = (content(2, "MENUH.SPR").unwrap(), content(3, "GAMEH.SPR").unwrap());
                let (menu, race) = (Spr::parse(&menu).unwrap(), Spr::parse(&race).unwrap());
                assert_eq!((menu.count, race.count), if on == BOTH { (0x94, 0x39) } else { (0x90, 0x37) });
                let same = |a: &Spr, i: u32, b: &Spr, k: usize| picture(a, i as usize) == picture(b, k);
                let own = Spr::parse(ARROWS).unwrap();
                assert!(arrows + 2 == menu.count as u32 && same(&menu, arrows, &own, 0) && same(&menu, arrows + 1, &own, 1));
                for (i, car) in CARS.iter().enumerate().filter(|(i, _)| on[*i]) {
                    let (own, s) = (Spr::parse(car.menu_sprites).unwrap(), sprites[i]);
                    assert!([(s.picture, 0), (s.grey, 1), (s.plate, plate), (s.menu_mini, 4)].iter().all(|&(n, k)| same(&menu, n, &own, k)), "{}", car.name);
                    let own = Spr::parse(car.race_sprites).unwrap();
                    assert!([(s.race_mini, 0), (s.marker, 1)].iter().all(|&(n, k)| same(&race, n, &own, k)), "{}", car.name);
                }
            }
            assert!(extended(&|name| read(name).filter(|_| !name.contains("GAME2")), BOTH).is_err());
        }
    }

    #[test]
    fn sites_apart() {
        // no two sites share bytes (an observer takes at least 5)
        for on in [STRATOS, IMPREZA, BOTH] {
            let mut all: Vec<(u32, u32)> = PATCHES.iter().map(|p| (p.1, p.2.len() as u32)).collect();
            all.extend(SHADOW_TABLE.iter().map(|s| (s.0, s.1.len() as u32)));
            all.extend(observers(on).chain(HOOKS).chain(GUARDS).map(|s| (s.1, s.2.len() as u32)));
            assert!(observers(on).chain(HOOKS).chain(GUARDS).all(|s| s.2.len() >= 5));
            // nor with what else changes the menus and the races
            let others = [crate::japan::sites(&Default::default()), crate::opponents::sites()].concat();
            all.extend(others.iter().map(|s| (s.at, s.range().1 - s.at)));
            all.sort();
            for w in all.windows(2) {
                assert!(w[0].0 + w[0].1 <= w[1].0, "{:#x} and {:#x}", w[0].0, w[1].0);
            }
        }
    }

    /// The rows of `CAR_PARAMS` in the disc's `CARS.DTR` as the game reads them into memory: a
    /// line "f1.5" is a float, "d40" a whole number, "*" starts a comment.
    fn parameter_rows(text: &str) -> Vec<[u32; ROW]> {
        let lines = text.lines().map(str::trim).skip_while(|l| *l != "CAR_PARAMS").skip(1);
        let numbers: Vec<u32> = lines
            .filter(|l| !l.starts_with('*'))
            .flat_map(str::split_whitespace)
            .map_while(|w| match w.split_at(1) {
                ("f", v) => v.parse::<f32>().ok().map(f32::to_bits),
                ("d", v) => v.parse::<i32>().ok().map(|v| v as u32),
                _ => None,
            })
            .collect();
        numbers.chunks_exact(ROW).map(|r| r.try_into().unwrap()).collect()
    }

    /// A `3DX` file's parts (detail level, name) with the mark of a round wheel.
    fn round_parts(model: &[u8]) -> Vec<(usize, String)> {
        let at = |o: usize| u32::from_le_bytes(model[o..o + 4].try_into().unwrap()) as usize;
        let parts = (0..3).flat_map(|level| (0..at(0x14)).map(move |slot| (level, slot)));
        parts
            .map(|(level, slot)| (level, at(0x18 + 0x34 * level + 4 * slot)))
            .filter(|&(_, part)| part != 0 && crate::roundwheels::marked(model[part..].as_ptr() as u32))
            .map(|(level, part)| (level, model[part + 0x68..].iter().take_while(|&&c| c != 0).map(|&c| c as char).collect()))
            .collect()
    }

    /// The extra cars' eight wheel parts and no others are drawn round.
    #[test]
    fn round_wheels() {
        for files in CARS.iter().flat_map(|c| [&c.day, &c.night]) {
            let mut parts = round_parts(files.model);
            parts.sort();
            let wheels = ["blx", "brx", "fli", "flx", "fri", "frx", "rli", "rri"];
            let expect: Vec<_> = [0, 1].iter().flat_map(|&l| wheels.map(|w| (l, w.to_string()))).collect();
            assert_eq!(parts, expect);
        }
    }

    /// Against the real game (`SR_TEST_DISC` = its disc image, or a folder with the disc's
    /// files; nothing is started): every site holds the bytes expected, and the archives
    /// served keep the original entries.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn with_the_disc() {
        let path = std::path::PathBuf::from(std::env::var_os("SR_TEST_DISC").expect("SR_TEST_DISC"));
        let disc = (!path.is_dir()).then(|| sr_disc::Disc::open(&path).unwrap());
        let fs = disc.as_ref().map(|d| d.filesystem().unwrap());
        let read = |name: &str| match &fs {
            Some(fs) => fs.lookup(name).ok().flatten().and_then(|e| fs.read_file(&e).ok()),
            None => std::fs::read(path.join(name.replace('\\', "/"))).ok(),
        };
        let exe = read("START0\\STRT3FX.EXE").expect("START0\\STRT3FX.EXE");
        let le = sr_le::LeImage::parse(&exe).unwrap();
        let img = LoadedImage::load(&le, 0).unwrap();
        for (name, at, original, _) in GUARDS {
            check(&img, name, *at, original).unwrap();
        }
        // every place that makes a small car's sprite number (2Ah or 83h added to the car's and
        // the team's) and then draws it (bfcae) has its guard in between
        let program = img.objects.iter().find(|o| img.contains(o.addr) && (o.link_base..o.link_base + o.size).contains(&0xbfcae)).unwrap();
        let bytes = unsafe { mem::slice(program.addr, program.size) };
        let draws = |i: usize| bytes[i] == 0xe8 && (program.link_base + i as u32 + 5).wrapping_add(u32::from_le_bytes(bytes[i + 1..i + 5].try_into().unwrap())) == 0xbfcae;
        let small_car = |i: usize| matches!(bytes[i..i + 6], [0x83, 0xc0..=0xc7, 0x2a, ..] | [0x81, 0xc0..=0xc7, 0x83, 0, 0, 0]);
        let places = (0..bytes.len() - 0x40).filter(|&i| small_car(i)).filter_map(|i| Some(i..(i..i + 0x20).find(|&k| draws(k))?));
        let mut guarded: Vec<u32> = places
            .map(|p| {
                let p = program.link_base + p.start as u32..program.link_base + p.end as u32;
                let inside: Vec<u32> = GUARDS.iter().map(|g| g.1).filter(|at| p.contains(at)).collect();
                assert_eq!(inside.len(), 1, "small car drawn at {:#x}: guards {inside:x?}", p.end);
                inside[0]
            })
            .collect();
        guarded.sort();
        assert_eq!(guarded, [0x493c7, 0x4955f, 0x4cf75, 0x4d735, 0x4d87d, 0x4dd5f]);
        // the operands moved are the table's
        for (at, original, operand) in SHADOW_TABLE {
            let v = unsafe { mem::rd32(img.link(*at) + operand) };
            assert_eq!(v, img.link(0x143a5c), "{at:#x} {original:x?}");
        }
        // the parameters: read into the table named here, 58h bytes a row, right before the
        // place where the Impreza's row is written; that row and no other
        check(&img, "car parameters read", 0x36e6d, &[0xb9, 0x78, 0xe3, 0x12, 0]).unwrap();
        assert_eq!(unsafe { mem::slice(img.link(0x36e6b), 2) }, [0x6a, 4 * ROW as u8]);
        assert_eq!(unsafe { mem::slice(img.link(0x36e83), 7) }, [0xe8, 0xf8, 0x2f, 0, 0, 0x6a, 0x58]);
        let cars = read("DATA\\GAME.DAT").expect("DATA\\GAME.DAT");
        let cars = dat::Archive::parse(&cars).unwrap();
        let text = cars.read(cars.find("CARS.DTR").unwrap()).unwrap();
        let rows = parameter_rows(&String::from_utf8_lossy(&text));
        assert_eq!(rows.len(), 20);
        let table = unsafe { mem::slice_mut(img.link(PARAMETERS), 20 * 4 * ROW as u32) };
        let bytes: Vec<u8> = rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        for on in [STRATOS, IMPREZA, BOTH] {
            table.copy_from_slice(&bytes);
            write_parameters(&img, on);
            let mut expect = rows.clone();
            if on[1] {
                expect[6] = crate::impreza::CAR.parameters.unwrap();
            }
            let expect: Vec<u8> = expect.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            assert!(*table == expect[..], "{on:?}");
        }
        // what the three four-wheel-drive cars have in common, it has too; what differs among
        // them lies between their lowest and highest
        for (k, v) in crate::impreza::CAR.parameters.unwrap().into_iter().enumerate() {
            let others = [0, 1, 4].map(|r: usize| rows[r][k]);
            let (low, high) = (others.into_iter().min().unwrap(), others.into_iter().max().unwrap());
            assert!((low..=high).contains(&v), "parameter {k}: {v:#x} in {low:#x}..={high:#x}");
        }

        for on in [STRATOS, IMPREZA, BOTH] {
            check_all(&img, on).unwrap();
            // the new bytes decode to the same instruction with the new number
            use iced_x86::{Decoder, DecoderOptions};
            for p in PATCHES {
                let d = |b: &[u8]| Decoder::with_ip(32, b, 0, DecoderOptions::NONE).decode();
                let (old, new) = (p.2, patched(p, on));
                assert_eq!((d(old).code(), d(old).len()), (d(&new).code(), new.len()), "{}", p.0);
            }
            let (files, sprites, arrows) = extended(&read, on).unwrap();
            assert_eq!((sprites, arrows), (expected_sprites(on), if on == BOTH { 0x92 } else { 0x8e }));
            assert_eq!(files.len(), 4);
            for (name, data) in &files {
                let before = read(name).unwrap();
                let (old, new) = (dat::Archive::parse(&before).unwrap(), dat::Archive::parse(data).unwrap());
                for e in old.entries() {
                    let n = new.find(&e.name).unwrap();
                    if e.name.ends_with("H.SPR") && (e.name.starts_with("MENU") || e.name.starts_with("GAME")) {
                        let (a, b) = (old.read(e).unwrap(), new.read(n).unwrap());
                        let (a, b) = (Spr::parse(&a).unwrap(), Spr::parse(&b).unwrap());
                        assert!((0..a.count).all(|i| a.record(i) == b.record(i)));
                        assert!(b.all_pixels().starts_with(a.all_pixels()) && b.all_palettes().starts_with(a.all_palettes()));
                    } else {
                        assert_eq!(e, n);
                        let at = e.offset as usize..(e.offset + e.stored) as usize;
                        assert_eq!(before[at.clone()], data[at]);
                    }
                }
                if name.contains("CARS1") {
                    for n in 1..6 {
                        let model = old.read(old.find(&format!("AUTO{n}.3DX")).unwrap()).unwrap();
                        assert!(round_parts(&model).is_empty(), "{name}: car {n} has the mark of a round wheel");
                    }
                    let added = (count(on) - FIRST) as usize;
                    assert_eq!(new.entries().len(), old.entries().len() + 3 * added);
                    for (i, extra) in CARS[..added].iter().enumerate() {
                        // the car's windows reflect what the 1997 cars' do; nothing else of it changed
                        let car = |n: usize, e: &str| new.read(new.find(&format!("AUTO{n}.{e}")).unwrap()).unwrap();
                        let (mlb, hic) = (car(6 + i, "MLB"), car(6 + i, "HIC"));
                        assert!(reflected(&mlb, &hic) == reflected(&car(1, "MLB"), &car(1, "HIC")));
                        let own = if name.contains("CARS102") { &extra.day } else { &extra.night };
                        assert!(car(6 + i, "3DX") == own.model);
                        let (m, h) = (own.mlb, own.hic);
                        let r = find_reflection(m, h).unwrap();
                        let ((m0, m1), (h0, h1)) = (changed(m, &mlb), changed(h, &hic));
                        assert!(m0 >= r.list && m1 < r.texels + 256 * 128 && h0 >= r.palette && h1 < r.palette + 512);
                        let word1 = |b: &[u8]| b[r.list + 4..r.list + 8].to_vec();
                        assert!((0..m.len()).filter(|&i| m[i] != mlb[i]).all(|i| (r.list + 4..r.list + 8).contains(&i) || i >= r.texels && (i - r.texels) % 256 < 128), "{:?}", word1(&mlb));
                    }
                }
                println!("{on:?} {name}: {} -> {} bytes, {} -> {} entries", before.len(), data.len(), old.entries().len(), new.entries().len());
            }
        }
    }
}
