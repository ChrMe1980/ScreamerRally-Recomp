//! The game's sprite files (`.SPR`: the pictures of the menus, `MENUH.SPR` in `GFX\GRAF2.DAT`, and
//! those of a race, `GAMEH.SPR` in `GFX\GAME2.DAT`), and pictures of this version's own added to
//! them (`crate::extracars`, `crate::japan::files`).
//!
//! A file is a header {sprites, palettes, pixel bytes}, 24-byte records {x, y, width, height, pixel
//! offset, palette}, palettes of 256 RGB565 and the 8-bit pixels in record order; pixel 0 is
//! transparent. The program names a sprite by its number, so new ones go behind the last.

pub struct Spr<'a> {
    pub count: usize,
    pub palettes: usize,
    data: &'a [u8],
}

const HEADER: usize = 12;
const RECORD: usize = 24;
/// Bytes of a palette.
pub const SPR_PALETTE: usize = 512;
/// The most pixels a sprite may have: the program unpacks each into a buffer of this size
/// (`bf4b9`).
pub const MAX_PIXELS: u32 = 131_072;

impl<'a> Spr<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Spr<'a>, String> {
        if data.len() < HEADER {
            return Err("sprite file too short".into());
        }
        let n = |i: usize| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
        let (count, palettes, pixels) = (n(0), n(1), n(2));
        if count > 4096 || palettes > 4096 || HEADER + count * RECORD + palettes * SPR_PALETTE + pixels != data.len() {
            return Err(format!("sprite file of {} bytes: {count} sprites, {palettes} palettes, {pixels} pixels do not add up", data.len()));
        }
        let s = Spr { count, palettes, data };
        let mut at = 0;
        for i in 0..count {
            let r = s.record(i);
            if r[4] as usize != at || r[5] as usize >= palettes {
                return Err(format!("sprite {i}: pixels or palette out of place"));
            }
            at += (r[2] * r[3]) as usize;
        }
        if at != pixels {
            return Err(format!("sprites of {at} pixels in {pixels}"));
        }
        Ok(s)
    }

    /// Sprite `i`: x, y, width, height, where its pixels start, its palette.
    pub fn record(&self, i: usize) -> [u32; 6] {
        let at = HEADER + i * RECORD;
        std::array::from_fn(|k| u32::from_le_bytes(self.data[at + k * 4..at + k * 4 + 4].try_into().unwrap()))
    }

    pub fn all_palettes(&self) -> &'a [u8] {
        &self.data[HEADER + self.count * RECORD..][..self.palettes * SPR_PALETTE]
    }

    pub fn all_pixels(&self) -> &'a [u8] {
        &self.data[HEADER + self.count * RECORD + self.palettes * SPR_PALETTE..]
    }
}

/// `spr` with the sprites `pick` of `add` after its own: the new file and the first new
/// number. The sprites it has keep their numbers, pixels and palettes.
pub fn append_sprites(spr: &[u8], add: &[u8], pick: &[usize]) -> Result<(Vec<u8>, u32), String> {
    let (old, new) = (Spr::parse(spr)?, Spr::parse(add)?);
    let mut records = spr[HEADER..HEADER + old.count * RECORD].to_vec();
    let mut palettes = old.all_palettes().to_vec();
    let mut pixels = old.all_pixels().to_vec();
    for (k, &i) in pick.iter().enumerate() {
        if i >= new.count {
            return Err(format!("no sprite {i} among the {} to be added", new.count));
        }
        let [x, y, w, h, at, pal] = new.record(i);
        if w * h > MAX_PIXELS {
            return Err(format!("sprite {i} to be added is too large: {w} x {h}"));
        }
        for v in [x, y, w, h, pixels.len() as u32, (old.palettes + k) as u32] {
            records.extend_from_slice(&v.to_le_bytes());
        }
        palettes.extend_from_slice(&new.all_palettes()[pal as usize * SPR_PALETTE..][..SPR_PALETTE]);
        pixels.extend_from_slice(&new.all_pixels()[at as usize..][..(w * h) as usize]);
    }
    let mut out = Vec::with_capacity(HEADER + records.len() + palettes.len() + pixels.len());
    for v in [old.count + pick.len(), old.palettes + pick.len(), pixels.len()] {
        out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    for part in [records, palettes, pixels] {
        out.extend_from_slice(&part);
    }
    Ok((out, old.count as u32))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A sprite file with pictures of these sizes, each of one colour and with a palette of its
    /// own.
    pub(crate) fn spr(sizes: &[(u32, u32)]) -> Vec<u8> {
        let (mut rec, mut px) = (Vec::new(), Vec::new());
        for (i, (w, h)) in sizes.iter().enumerate() {
            for v in [1, 2, *w, *h, px.len() as u32, i as u32] {
                rec.extend_from_slice(&v.to_le_bytes());
            }
            px.extend(std::iter::repeat_n(i as u8 + 10, (w * h) as usize));
        }
        let mut out: Vec<u8> = [sizes.len() as u32, sizes.len() as u32, px.len() as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
        out.extend(rec);
        (0..sizes.len()).for_each(|i| out.extend([i as u8; SPR_PALETTE]));
        out.extend(px);
        out
    }

    /// What is seen of a sprite: its place and size, colours, pixels.
    pub(crate) fn picture(s: &Spr, i: usize) -> ([u32; 4], Vec<u8>, Vec<u8>) {
        let [x, y, w, h, at, pal] = s.record(i);
        let colours = &s.all_palettes()[pal as usize * SPR_PALETTE..][..SPR_PALETTE];
        ([x, y, w, h], colours.to_vec(), s.all_pixels()[at as usize..][..(w * h) as usize].to_vec())
    }

    #[test]
    fn sprites_appended() {
        let (a, b) = (spr(&[(3, 2), (4, 4)]), spr(&[(1, 1), (5, 2), (2, 2)]));
        let (c, first) = append_sprites(&a, &b, &[1, 2]).unwrap();
        assert_eq!(first, 2);
        let (old, new) = (Spr::parse(&a).unwrap(), Spr::parse(&c).unwrap());
        assert_eq!((new.count, new.palettes), (4, 4));
        assert_eq!((new.record(0), new.record(1)), (old.record(0), old.record(1)));
        assert_eq!(new.record(2), [1, 2, 5, 2, 22, 2]);
        assert_eq!(new.record(3), [1, 2, 2, 2, 32, 3]);
        assert!(new.all_pixels().starts_with(old.all_pixels()) && new.all_palettes().starts_with(old.all_palettes()));
        assert_eq!(&new.all_pixels()[22..], [&[11u8; 10][..], &[12; 4]].concat());
        assert_eq!(new.all_palettes()[2 * SPR_PALETTE], 1);
        assert!(append_sprites(&a[..a.len() - 1], &b, &[0]).is_err());
        assert!(append_sprites(&a, &b, &[3]).is_err());
    }

    #[test]
    fn too_large_a_sprite() {
        let a = spr(&[(1, 1)]);
        assert!(append_sprites(&a, &spr(&[(512, 256)]), &[0]).is_ok());
        assert!(append_sprites(&a, &spr(&[(512, 257)]), &[0]).is_err());
    }
}
