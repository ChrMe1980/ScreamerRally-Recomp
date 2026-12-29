//! The 30th anniversary edition's own touches to the game's opening, and to its replays.
//!
//! * Under the game's logo in the attract mode a second picture says what edition this is
//!   (`assets/anniversary/logo.spr`, made by `make.py` beside it). The logo is the one of the player's
//!   disc, untouched: the game has another name in some countries (Bleifuss Rally in Germany). The
//!   picture goes behind the last one of `ATTRACTH.SPR` (`GFX\GAME2.DAT`) and is drawn right after the
//!   logo, below it, whatever its size.
//! * One more page at the end of the credits (`ATTRACT.TXT` in `DATA\LOCAL.DAT`).
//! * The bar with the camera's name at the bottom of a replay (EXTERNAL, INCAR, ...) is gone.
//!
//! The race behind it all, Rally Japan, is `crate::japan::menu`'s.
//!
//! The attract screen (`430c0`) plays a race without a player; its pictures are drawn by the code
//! before `40fc0` in steps (`[13a518]`): 1 and 2 the companies, 3 the logo out of a white screen, 4
//! the logo and the credits.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use sr_disc::dat;

use crate::Machine;
use crate::extracars::entry;
use crate::hooks::{HookResult, jmp_rel32};
use crate::sites::{self, Site, observer, patch};
use crate::spr::{Spr, append_sprites};

static PICTURE: &[u8] = include_bytes!("../../../assets/anniversary/logo.spr");

/// The page of the credits: a heading and a name, as the others have it.
const PAGE: [&str; 5] = ["", "30TH ANNIVERSARY", "EDITION", "", "CLAUDE"];
/// The credits' lines are kept in a table (13acf4) that ends where the program's next variable is (13aed4).
const LINES: usize = (0x13aed4 - 0x13acf4) / 4;

/// The logo is this one of `ATTRACTH.SPR`, drawn at this height, in a picture of 640 x 400; the
/// credits begin at 200.
const LOGO: usize = 3;
const LOGO_Y: u32 = 8;
const CREDITS_Y: u32 = 200;
/// The screen the sprites go to.
const SCREEN: u32 = 0x136634;
const DRAW_SPRITE: u32 = 0xbfcae;

/// The picture's number in the file, its place, and a routine that draws a sprite with its last argument, which
/// goes over the stack.
static NUMBER: AtomicU32 = AtomicU32::new(0);
static PLACE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static DRAW: AtomicU32 = AtomicU32::new(0);

/// The replays' bar.
fn bar() -> Vec<Site> {
    vec![patch("the camera's name in replays", 0x4c023, &[0xe8, 0x74, 0, 0, 0], &[0x90; 5])]
}

/// After the logo is drawn, on the white screen and with the credits.
fn logo() -> Vec<Site> {
    vec![
        observer("anniversary (logo appears)", 0x40b81, &[0x83, 0x3d, 0x60, 0x14, 0x13, 0, 0], |m, _, tramp| draw(m, tramp)),
        observer("anniversary (credits)", 0x40c5d, &[0xf7, 0x05, 0x20, 0xa5, 0x13, 0, 0xff, 0xff, 0xff, 0x7f], |m, _, tramp| draw(m, tramp)),
    ]
}

pub fn sites() -> Vec<Site> {
    [bar(), logo()].concat()
}

/// Where the picture goes: in the middle, close below a logo of this height, clear of the credits.
fn place(logo_bottom: u32, [w, h]: [u32; 2]) -> [u32; 2] {
    [(640 - w) / 2 & !1, (logo_bottom + 3).min(CREDITS_Y - 2 - h)]
}

fn draw(m: &mut Machine, tramp: u32) -> HookResult {
    let get = |v: &AtomicU32| v.load(Ordering::Relaxed);
    unsafe { crate::guest::call_guest(m, get(&DRAW), m.img.link(SCREEN), get(&PLACE[0]), get(&PLACE[1]), get(&NUMBER)) };
    HookResult::Resume(tramp)
}

/// The credits with [`PAGE`] behind the last one. A page ends with a line `#`; another `#` right after
/// it is the end.
fn credits(text: &[u8]) -> Result<Vec<u8>, String> {
    let lines: Vec<&[u8]> = text.split_inclusive(|&b| b == b'\n').collect();
    let read: Vec<usize> = (0..lines.len()).filter(|&i| lines[i][0] != b'*').collect();
    let end = read.windows(2).rev().find(|w| w.iter().all(|&i| lines[i][0] == b'#')).ok_or("the credits do not end as known")?[1];
    if read.len() + PAGE.len() + 1 > LINES {
        return Err(format!("no room behind the credits' {} lines", read.len()));
    }
    let page: String = PAGE.iter().chain(&["#"]).map(|l| format!("{l}\r\n")).collect();
    Ok([lines[..end].concat(), page.into_bytes(), lines[end..].concat()].concat())
}

/// The two archives with the picture and the page in them, the picture's number and its place.
type Files = (Vec<(String, Arc<[u8]>)>, u32, [u32; 2]);
fn files(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Files, String> {
    let with = |name: &str, what: &str, change: &mut dyn FnMut(&[u8]) -> Result<Vec<u8>, String>| -> Result<(String, Arc<[u8]>), String> {
        let archive = read(name).ok_or_else(|| format!("cannot read {name}"))?;
        let new = entry(&archive, what).and_then(|e| change(&e)).map_err(|e| format!("{what}: {e}"))?;
        Ok((name.to_string(), dat::with_entries(&archive, &[(what, &new)]).map_err(|e| format!("{name}: {e}"))?.into()))
    };
    let (mut number, mut at) = (0, [0; 2]);
    let pictures = with("GFX\\GAME2.DAT", "ATTRACTH.SPR", &mut |spr| {
        let old = Spr::parse(spr)?;
        if old.count <= LOGO {
            return Err("no logo".into());
        }
        // (from the file: in memory the program has the heights stretched to its 480 lines)
        let ([_, y, _, h, ..], own) = (old.record(LOGO), Spr::parse(PICTURE)?.record(0));
        at = place(LOGO_Y + y + h, [own[2], own[3]]);
        let (new, n) = append_sprites(spr, PICTURE, &[0])?;
        number = n;
        Ok(new)
    })?;
    let texts = with("DATA\\LOCAL.DAT", "ATTRACT.TXT", &mut credits)?;
    Ok((vec![pictures, texts], number, at))
}

/// Must follow `crate::extracars::install` and `crate::japan::install`: their pictures are in the same
/// archive.
pub fn install(m: &mut Machine) -> Result<(), String> {
    if let Err(e) = sites::check_all(&m.img, &bar()).and_then(|()| sites::apply(m, &bar())) {
        crate::warn!("replays keep the camera's name: {e}");
    }
    if let Err(e) = title(m) {
        crate::warn!("the title stays as it was in 1997: {e}");
    }
    Ok(())
}

fn title(m: &mut Machine) -> Result<(), String> {
    let sites = logo();
    sites::check_all(&m.img, &sites)?;
    let (files, number, at) = files(&|name| m.vfs.read_all(&format!("{}\\{name}", crate::vfs::INSTALL_DIR)))?;
    // push 0; call the program's; ret
    let code_at = m.arena.peek();
    let mut code = vec![0x6a, 0];
    code.extend_from_slice(&jmp_rel32(code_at + 2, m.img.link(DRAW_SPRITE)));
    code[2] = 0xe8;
    code.push(0xc3);
    DRAW.store(m.arena.emit(&code), Ordering::Relaxed);
    NUMBER.store(number, Ordering::Relaxed);
    PLACE.iter().zip(at).for_each(|(p, v)| p.store(v, Ordering::Relaxed));
    sites::apply(m, &sites)?;
    crate::vfs::add_extended_files(files);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem;
    use crate::bench::{Bench, SPRITE, disc};
    use crate::guest::EntryRegs;

    #[test]
    fn page_at_the_end() {
        let old = b"* a note\r\nAND\r\n#\r\nTHANKS\r\n\r\nSOMEBODY\r\n#\r\n#\r\n";
        let new = credits(old).unwrap();
        assert_eq!(String::from_utf8(new).unwrap(), "* a note\r\nAND\r\n#\r\nTHANKS\r\n\r\nSOMEBODY\r\n#\r\n\r\n30TH ANNIVERSARY\r\nEDITION\r\n\r\nCLAUDE\r\n#\r\n#\r\n");
        assert!(credits(b"THANKS\r\n#\r\n").is_err());
        assert!(credits(&[b"A\r\n".repeat(LINES - 7), b"#\r\n#\r\n".to_vec()].concat()).is_err());
        assert!(credits(&[b"A\r\n".repeat(LINES - 8), b"#\r\n#\r\n".to_vec()].concat()).is_ok());
    }

    /// Whatever the logo's height: on the screen, and clear of the credits.
    #[test]
    fn below_the_logo() {
        let [_, _, w, h, ..] = Spr::parse(PICTURE).unwrap().record(0);
        assert_eq!(place(125, [w, h])[1], 128);
        for bottom in 60..240 {
            let [x, y] = place(bottom, [w, h]);
            assert!(x + w <= 640 && x.abs_diff(640 - x - w) <= 2 && y + h < CREDITS_Y, "{bottom}");
        }
    }

    /// Against the real game: the picture comes after the logo, below it, in both steps, and the
    /// program goes on as before; the files have what they had, and the new.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn title_with_the_disc() {
        let c_root = std::env::current_exe().unwrap().with_file_name(format!("anniversary-{}", std::process::id()));
        // (c0393 fades: four words over the stack)
        let b = Bench::new(&disc(), &c_root, &[(SPRITE, 4), (0xc0393, 16)], &[0x40b94, 0x40c69, 0x40c9b], |m| {
            crate::vfs::set_extended_files([]);
            title(m).unwrap();
        });
        let read = |what: &str, name: &str| entry(&b.m.vfs.read_all(&format!("{}\\{name}", crate::vfs::INSTALL_DIR)).unwrap(), what).unwrap();
        let spr = read("ATTRACTH.SPR", "GFX\\GAME2.DAT");
        let spr = Spr::parse(&spr).unwrap();
        assert_eq!(spr.count, 5);
        let text = String::from_utf8_lossy(&read("ATTRACT.TXT", "DATA\\LOCAL.DAT")).into_owned();
        assert!(text.ends_with("\r\n#\r\n\r\n30TH ANNIVERSARY\r\nEDITION\r\n\r\nCLAUDE\r\n#\r\n#\r\n"));

        let records = mem::alloc_guest(24 * 5).unwrap();
        (0..5).for_each(|i| spr.record(i).into_iter().zip(0..).for_each(|(v, k)| unsafe { mem::wr32(records + 24 * i as u32 + 4 * k, v) }));
        b.wr(0x13663c, records);
        for (from, step, stop) in [(0x40b11, 3, 0x40b94), (0x40c04, 4, 0x40c9b)] {
            let r = b.run(from, EntryRegs { edi: step, ..Default::default() }, &[]);
            assert_eq!((r.stop, r.esp[0]), (stop, r.esp[1]));
            assert_eq!(r.of(SPRITE, |c| c.ecx), [3, 4]);
            assert_eq!(r.of(SPRITE, |c| c.ebx), [8, 128]);
            assert!(r.of(SPRITE, |c| c.eax).iter().all(|&s| s == b.at(SCREEN)));
        }
        unsafe { crate::MACHINE = std::ptr::null_mut() };
        let _ = std::fs::remove_dir_all(&c_root);
    }

    /// Against the real game: a replay draws everything it did but the camera's name.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn no_bar_with_the_disc() {
        let c_root = std::env::current_exe().unwrap().with_file_name(format!("replay-bar-{}", std::process::id()));
        for gone in [false, true] {
            let b = Bench::new(&disc(), &c_root, &[(0x4c09c, 0)], &[0x4c028], |m| {
                if gone {
                    sites::check_all(&m.img, &bar()).unwrap();
                    sites::apply(m, &bar()).unwrap();
                }
            });
            b.wr(0x1466d0, 1);
            b.wr(0x1466d4, 1);
            let r = b.run(0x4c008, EntryRegs::default(), &[]);
            assert_eq!((r.stop, r.calls.len()), (0x4c028, !gone as usize));
        }
        unsafe { crate::MACHINE = std::ptr::null_mut() };
        let _ = std::fs::remove_dir_all(&c_root);
    }
}
