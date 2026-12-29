//! Changes of the program's code kept as data: every place with its original bytes, so that a
//! feature checks all of its places before the first one is touched, and a test can see that no
//! two features share one.

use crate::Machine;
use crate::hooks::{Handler, hex};
use crate::mem::{self, LoadedImage};

/// What happens at a site.
#[derive(Clone)]
pub enum Change {
    /// These bytes instead (as many as the original ones).
    Patch(Vec<u8>),
    /// The four bytes at this offset become this value (an operand: a table's new address, a
    /// new size); the others stay.
    Operand(u32, u32),
    /// The code replaced by a handler, which says where to go on (at least 5 bytes).
    Hook(Handler),
    /// A handler, then the original code (at least 5 bytes, whole instructions, no branch).
    Observer(Handler),
}

/// A place in the program.
#[derive(Clone)]
pub struct Site {
    pub what: &'static str,
    /// Link-time address.
    pub at: u32,
    /// The original bytes as in the file (absolute operands not relocated).
    pub original: &'static [u8],
    pub change: Change,
}

pub fn patch(what: &'static str, at: u32, original: &'static [u8], new: &[u8]) -> Site {
    Site { what, at, original, change: Change::Patch(new.to_vec()) }
}

pub fn operand(what: &'static str, at: u32, original: &'static [u8], offset: u32, value: u32) -> Site {
    Site { what, at, original, change: Change::Operand(offset, value) }
}

pub fn hook(what: &'static str, at: u32, original: &'static [u8], handler: Handler) -> Site {
    Site { what, at, original, change: Change::Hook(handler) }
}

pub fn observer(what: &'static str, at: u32, original: &'static [u8], handler: Handler) -> Site {
    Site { what, at, original, change: Change::Observer(handler) }
}

impl Site {
    /// The bytes of the program it takes (an observer or a hook at least 5).
    pub fn range(&self) -> (u32, u32) {
        (self.at, self.at + self.original.len() as u32)
    }
}

/// The original bytes of a site in this image, its absolute operands relocated.
fn check(img: &LoadedImage, s: &Site) -> Result<Vec<u8>, String> {
    let len = s.original.len();
    let fits = match &s.change {
        Change::Patch(new) => new.len() == len,
        Change::Operand(offset, _) => *offset as usize + 4 <= len,
        Change::Hook(_) | Change::Observer(_) => len >= 5,
    };
    if !fits {
        return Err(format!("{} at {:#x}: the change does not fit {len} bytes", s.what, s.at));
    }
    let expect = img.relocate_expected(s.at, s.original);
    let actual = unsafe { mem::slice(img.link(s.at), expect.len() as u32) };
    if actual != expect {
        return Err(format!("{} at {:#x}: original bytes differ (expected {}, found {})", s.what, s.at, hex(&expect), hex(actual)));
    }
    Ok(expect)
}

/// Every site is as the original program has it, and no two share a byte.
pub fn check_all(img: &LoadedImage, sites: &[Site]) -> Result<(), String> {
    for s in sites {
        check(img, s)?;
    }
    apart(sites)
}

/// No two sites share a byte.
pub fn apart(sites: &[Site]) -> Result<(), String> {
    let mut all: Vec<&Site> = sites.iter().collect();
    all.sort_by_key(|s| s.at);
    match all.windows(2).find(|w| w[0].range().1 > w[1].at) {
        Some(w) => Err(format!("{} at {:#x} and {} at {:#x} overlap", w[0].what, w[0].at, w[1].what, w[1].at)),
        None => Ok(()),
    }
}

/// Make the changes ([`check_all`] first).
pub fn apply(m: &mut Machine, sites: &[Site]) -> Result<(), String> {
    for s in sites {
        let expect = check(&m.img, s)?;
        match &s.change {
            Change::Patch(new) => unsafe { mem::slice_mut(m.img.link(s.at), new.len() as u32).copy_from_slice(new) },
            Change::Operand(offset, value) => unsafe { mem::wr32(m.img.link(s.at) + offset, *value) },
            Change::Hook(handler) => m.install_hook(s.what, s.at, &expect, *handler)?,
            Change::Observer(handler) => m.install_observer(s.what, s.at, *handler)?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlaps_seen() {
        let a = patch("a", 0x1000, &[1, 2, 3], &[4, 5, 6]);
        let b = patch("b", 0x1003, &[1], &[4]);
        let c = patch("c", 0x1002, &[1], &[4]);
        assert_eq!(apart(&[b.clone(), a.clone()]), Ok(()));
        assert!(apart(&[b, c, a]).is_err());
    }
}
