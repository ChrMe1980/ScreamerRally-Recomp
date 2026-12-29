//! The flying bits the wheels throw up, as each original track has them: the picture of
//! `A2SMOKE.3DX`, the third 120h texture of the track's `MISC.MLB` (directory entry 80h on
//! all seven; 5 or 6 animation frames). The game loads one set per track, so a track whose
//! kinds come from several originals needs the others' sets (docs/re/track/data.md, "What
//! the wheels throw up"): Wales and Canada blades of grass, Sweden and Italy a spray,
//! China stones, Arizona and the Stadium clods of earth.

/// Side of a converted frame.
pub const SIZE: usize = 64;
/// The bits' material in `MISC.MLB` (the polygons of `A2SMOKE.3DX` name this offset).
const MATERIAL: usize = 0x80;
/// A row of a library's texels.
const PITCH: usize = 256;

/// The animation's frames, [`SIZE`] x [`SIZE`] texels each, row 0 at the top, as the library
/// has them: 0 nothing, 20h-2Fh the bits' colour with the low nibble as alpha.
pub type Bits = Vec<Vec<u8>>;

/// The bits of the track whose graphics archive (`GFX\MAP<n>2.DAT`) is `archive`.
pub fn read(archive: &[u8]) -> Result<Bits, String> {
    let arc = sr_disc::dat::Archive::parse(archive).map_err(|e| e.to_string())?;
    let e = arc.find("MISC.MLB").ok_or("no MISC.MLB")?;
    from_library(&arc.read(e).map_err(|e| e.to_string())?)
}

fn from_library(lib: &[u8]) -> Result<Bits, String> {
    let rd = |o: usize| lib.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("MISC.MLB is too short");
    let (kind, list, w, h) = (rd(MATERIAL)?, rd(MATERIAL + 4)?, rd(MATERIAL + 8)?, rd(MATERIAL + 12)?);
    if kind != 0x120 || list == 0 || !(8..=PITCH).contains(&w) || !(8..=PITCH).contains(&h) {
        return Err(format!("MISC.MLB has no flying bits (type {kind:x}h, {w} x {h})"));
    }
    let (xs, ys) = (resample(w, SIZE), resample(h, SIZE));
    (0..rd(list)?.min(512))
        .map(|i| {
            let at = rd(list + 8 + 4 * i)?;
            ys.iter()
                .flat_map(|&y| xs.iter().map(move |&x| at + PITCH * y + x))
                .map(|o| lib.get(o).copied().ok_or_else(|| "MISC.MLB ends within a picture".to_string()))
                .collect()
        })
        .collect()
}

/// The source texel of each of `to` texels when the game's loader (`db470`) brings `from`
/// texels to that number: 16-bit steps of (the smaller number +- 1) / the larger one.
fn resample(from: usize, to: usize) -> Vec<usize> {
    let step = |n: usize, d: usize| (n << 16) / d;
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => (0..to).collect(),
        // fewer: a source texel is taken where the sum of the steps passes a whole number
        std::cmp::Ordering::Greater => {
            let r = step(to + 1, from);
            (0..from).filter(|i| ((i + 1) * r) >> 16 > (i * r) >> 16).take(to).collect()
        }
        std::cmp::Ordering::Less => {
            let r = step(from - 1, to);
            (0..to).map(|i| ((i + 1) * r) >> 16).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loaders_steps() {
        // the originals' 80 x 60 pictures become 64 x 64
        let (x, y) = (resample(80, 64), resample(60, 64));
        assert_eq!((x.len(), y.len()), (64, 64));
        assert_eq!((x[0], x[63]), (1, 78));
        assert_eq!((y[0], y[1], y[2], y[63]), (0, 1, 2, 59));
        assert_eq!(resample(64, 64), (0..64).collect::<Vec<_>>());
    }

    #[test]
    fn a_library() {
        // one picture of 64 x 64 in two frames, the second one 64 texels to the right
        let mut lib = vec![0u8; 0xc0];
        let mut put = |o: usize, v: u32| lib[o..o + 4].copy_from_slice(&v.to_le_bytes());
        for (i, v) in [0x120, 0xa0, 64, 64].into_iter().enumerate() {
            put(0x80 + 4 * i, v);
        }
        put(0xa0, 2);
        put(0xa8, 0xc0);
        put(0xac, 0xc0 + 64);
        lib.extend((0..256 * 64).map(|i| if i % 256 < 64 { 0x2a } else { 0 }));
        let b = from_library(&lib).unwrap();
        assert_eq!(b.len(), 2);
        assert!(b[0].iter().all(|&t| t == 0x2a) && b[1].iter().all(|&t| t == 0));
        assert!(from_library(&lib[..0x84]).is_err() && from_library(&lib[..0x1000]).is_err());
    }
}
