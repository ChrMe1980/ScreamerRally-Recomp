//! The reflection maps of the car windows (`GFX\ENVP<s><c>2.DAT`; docs/re/track/gfx.md): a
//! 128 x 128 picture that tiles, slid over the glass by the car's motion (up and down in the
//! picture = along the road). The 1997 files may hold several, one per place: Arizona's
//! second one is the rock of its gorge. A built track has the open air in the first and, when
//! its road runs through a tunnel (`crate::tunnels`), the tunnel in the second.
//!
//! The pictures are the scene's own: materials with the prop `reflection=day`, `night`,
//! `tunnel` or `tunnel_night` (drawn nowhere else). Without them: the template track's open
//! air, and the tunnel of `assets/` (made by `tools/reflection/maps.py`).

use crate::scene::Scene;
use crate::texture::{self, Indexed};

/// Side of a map.
pub const SIDE: u32 = 128;
const TEXELS: usize = (SIDE * SIDE) as usize;
/// Type of a reflection material (docs/re/native/textures.md).
const REFLECTION: u32 = 0xa0;
/// The maps of a track without its own tunnel pictures: by day and by night.
const TUNNEL: [&[u8]; 2] = [include_bytes!("../assets/tunnel_day.bmp"), include_bytes!("../assets/tunnel_night.bmp")];

/// A scene's own maps (RGBA, [`SIDE`] x [`SIDE`]), by day and by night.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maps {
    pub open: [Option<Vec<u8>>; 2],
    pub tunnel: [Option<Vec<u8>>; 2],
}

impl Maps {
    /// The maps a scene brings. One given for the day only serves the night too, darkened
    /// (the tunnel, lit by its lamps, less).
    pub fn of(scene: &Scene, warnings: &mut Vec<String>) -> Maps {
        let mut get = |key: &str| {
            let m = scene.materials.iter().find(|m| m.props.get("reflection").is_some_and(|v| v.eq_ignore_ascii_case(key)))?;
            let Some(t) = scene.texture(m.texture) else {
                warnings.push(format!("material {}: no texture for its reflection map ({key})", m.name));
                return None;
            };
            let mut px = texture::resize(&t.rgba, t.width, t.height, SIDE, SIDE);
            px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            Some(px)
        };
        let (day, night) = (get("day"), get("night"));
        let (tunnel, tunnel_night) = (get("tunnel"), get("tunnel_night"));
        Maps {
            open: [day.clone(), night.or_else(|| day.map(|d| darker(&d, 0.45)))],
            tunnel: [tunnel.clone(), tunnel_night.or_else(|| tunnel.map(|d| darker(&d, 0.8)))],
        }
    }
}

fn darker(px: &[u8], k: f32) -> Vec<u8> {
    px.chunks_exact(4).flat_map(|p| [(p[0] as f32 * k) as u8, (p[1] as f32 * k) as u8, (p[2] as f32 * k) as u8, p[3]]).collect()
}

/// The archive `GFX\ENVP<s><c>2.DAT` of a built track (`night`: c = 1) from the template's:
/// the template's own file when the track needs nothing else.
pub fn archive(template: &[u8], maps: &Maps, tunnel: bool, night: bool) -> Result<Vec<u8>, String> {
    let open = &maps.open[night as usize];
    if open.is_none() && !tunnel {
        return Ok(template.to_vec());
    }
    let open = match open {
        Some(px) => px.clone(),
        None => {
            let arc = sr_disc::dat::Archive::parse(template).map_err(|e| e.to_string())?;
            let read = |n: &str| arc.find(n).ok_or_else(|| format!("no {n}")).and_then(|e| arc.read(e).map_err(|e| e.to_string()));
            first_frame(&read("ENV.MLB")?, &read("ENV.HIC")?).ok_or("its reflection map cannot be read")?
        }
    };
    let mut frames = vec![open];
    if tunnel {
        frames.push(match &maps.tunnel[night as usize] {
            Some(px) => px.clone(),
            None => bmp(TUNNEL[night as usize]).expect("the built-in tunnel map"),
        });
    }
    let (mlb, hic) = library(&frames);
    Ok(sr_disc::dat::build(&[("ENV.HIC", &hic, false), ("ENV.MLB", &mlb, false)]))
}

/// The maps as the game's library of one material: a list of frames with one palette, laid out
/// like the 1997 ones (texel rows 256 bytes apart).
pub fn library(frames: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>) {
    // one palette for all of them: quantised as one tall picture
    let all: Vec<u8> = frames.concat();
    let t: Indexed = texture::quantize(&all, SIDE, SIDE * frames.len() as u32, false);
    let list = 0x40;
    let first = 256;
    let side = SIDE as usize;
    let mut b = vec![0u8; first + 256 * side * frames.len()];
    let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(0, REFLECTION);
    put(4, list as u32);
    put(8, SIDE);
    put(0xc, SIDE);
    // {count, unused, texel offset per frame}; the material after the last one is all 0
    put(list, frames.len() as u32);
    for i in 0..frames.len() {
        put(list + 8 + 4 * i, (first + 256 * side * i) as u32);
    }
    for (y, row) in t.indices.chunks_exact(side).enumerate() {
        b[first + 256 * y..][..side].copy_from_slice(row);
    }
    let mut hic = 512u32.to_le_bytes().to_vec();
    hic.extend_from_slice(&1u32.to_le_bytes());
    t.palette.iter().for_each(|c| hic.extend_from_slice(&c.to_le_bytes()));
    (b, hic)
}

/// The first map of a library, as RGBA.
pub fn first_frame(mlb: &[u8], hic: &[u8]) -> Option<Vec<u8>> {
    frame(mlb, hic, 0)
}

/// Map `i` of a library of reflection maps, as RGBA.
pub fn frame(mlb: &[u8], hic: &[u8], i: usize) -> Option<Vec<u8>> {
    let word = |at: usize| mlb.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()) as usize);
    let list = word(4)?;
    if word(0)? as u32 != REFLECTION || (word(8)?, word(0xc)?) != (SIDE as usize, SIDE as usize) || i >= word(list)? {
        return None;
    }
    let at = word(list + 8 + 4 * i)?;
    let pal = hic.get(8 + word(0x10)?..)?.get(..512)?;
    let mut out = Vec::with_capacity(4 * TEXELS);
    for y in 0..SIDE as usize {
        for &k in mlb.get(at + 256 * y..)?.get(..SIDE as usize)? {
            let c = texture::rgb888(u16::from_le_bytes([pal[2 * k as usize], pal[2 * k as usize + 1]]));
            out.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    Some(out)
}

/// A 24-bit BMP of [`SIDE`] x [`SIDE`] as RGBA.
fn bmp(b: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| b.get(at..at + 4).map(|s| i32::from_le_bytes(s.try_into().unwrap()));
    let side = SIDE as usize;
    if b.get(..2)? != b"BM" || word(18)? != SIDE as i32 || word(22)? != SIDE as i32 || b.get(28..30)? != [24, 0] || word(30)? != 0 {
        return None;
    }
    let px = b.get(word(10)? as usize..)?.get(..3 * TEXELS)?;
    // rows bottom to top, blue first (3 x 128 bytes need no padding)
    Some(px.chunks_exact(3 * side).rev().flat_map(|row| row.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Material, Props, Texture};

    fn flat(c: [u8; 3]) -> Vec<u8> {
        [c[0], c[1], c[2], 255].repeat(TEXELS)
    }

    fn template(c: [u8; 3]) -> Vec<u8> {
        let (mlb, hic) = library(&[flat(c)]);
        sr_disc::dat::build(&[("ENV.HIC", &hic, true), ("ENV.MLB", &mlb, true)])
    }

    fn frames(archive: &[u8]) -> Vec<Vec<u8>> {
        let arc = sr_disc::dat::Archive::parse(archive).unwrap();
        let read = |n: &str| arc.read(arc.find(n).unwrap()).unwrap();
        let (mlb, hic) = (read("ENV.MLB"), read("ENV.HIC"));
        (0..).map_while(|i| frame(&mlb, &hic, i)).collect()
    }

    fn material(scene: &mut Scene, name: &str, c: [u8; 3]) {
        let hash = 77 + scene.textures.len() as u64;
        scene.textures.push(Texture { hash, width: 64, height: 64, has_alpha: false, name: name.into(), rgba: [c[0], c[1], c[2], 255].repeat(64 * 64) });
        let mut props = Props::default();
        props.set("reflection", name);
        scene.materials.push(Material { name: name.into(), texture: hash, colour: [0; 4], props });
    }

    #[test]
    fn a_track_without_a_tunnel_keeps_the_template() {
        let t = template([120, 160, 248]);
        for night in [false, true] {
            assert_eq!(archive(&t, &Maps::default(), false, night).unwrap(), t);
        }
    }

    #[test]
    fn a_tunnel_adds_the_second_map() {
        let t = template([120, 160, 248]);
        for night in [false, true] {
            let f = frames(&archive(&t, &Maps::default(), true, night).unwrap());
            assert_eq!(f.len(), 2);
            // the template's open air, its colours kept; then the built-in tunnel
            assert!(f[0].chunks_exact(4).all(|p| p[0].abs_diff(120) < 9 && p[1].abs_diff(160) < 5 && p[2].abs_diff(248) < 9), "{:?}", &f[0][..4]);
            let want = bmp(TUNNEL[night as usize]).unwrap();
            let err: u64 = f[1].iter().zip(&want).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            assert!(err / (3 * TEXELS as u64) < 6, "{err}");
        }
        assert!(archive(b"nothing", &Maps::default(), true, false).is_err());
    }

    #[test]
    fn the_scenes_own_maps() {
        let mut s = Scene::default();
        material(&mut s, "day", [40, 200, 80]);
        material(&mut s, "tunnel", [80, 80, 80]);
        material(&mut s, "tunnel_night", [40, 32, 24]);
        let mut warnings = Vec::new();
        let maps = Maps::of(&s, &mut warnings);
        assert!(warnings.is_empty());
        let t = template([0, 0, 255]);
        let near = |px: &[u8], c: [u8; 3]| px.chunks_exact(4).all(|p| (0..3).all(|k| p[k].abs_diff(c[k]) < 9));
        let day = frames(&archive(&t, &maps, true, false).unwrap());
        assert!(near(&day[0], [40, 200, 80]) && near(&day[1], [80, 80, 80]));
        // no map of its own for the open air at night: the day's, darkened
        let night = frames(&archive(&t, &maps, true, true).unwrap());
        assert!(near(&night[0], [18, 90, 36]) && near(&night[1], [40, 32, 24]));
        // without a tunnel only the open air
        assert_eq!(frames(&archive(&t, &maps, false, false).unwrap()).len(), 1);
        // a material whose texture is missing is named
        s.textures.remove(0);
        assert!(Maps::of(&s, &mut warnings).open[0].is_none());
        assert!(warnings[0].contains("day"));
    }
}
