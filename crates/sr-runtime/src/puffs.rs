//! What the wheels throw up on Rally Japan (`crate::japan`): each surface its own.
//!
//! The game (`2dcf4`, `docs/re/native/dynamics.md`, "Smoke and dust puffs") has two puffs, a
//! cloud and a handful of flying bits, each in one colour per track (`asmoke` / `a2smoke` of
//! the track's data) and the bits with one picture per track (`sr_track::bits`: blades of
//! grass in Wales and Canada, stones in China): on a track with gravel and grass both throw
//! the same bits. It also reads the surface under the front wheels and puts the puff at the rear ones. On
//! Rally Japan:
//!
//! * the surface is read under the rear wheel the puff comes from;
//! * each puff keeps that surface (its road kind id, by the address of its scene instance),
//!   and the native renderer draws it as the original track the road kind comes from does
//!   (`sr_track::compile::Dust`: its colour, its flying bits): the scene build adds the
//!   puffs' meshes once more per road kind, with those textures ([`variants`]).
//!
//! The seven original tracks are left as they were, and so is the Glide path, which draws with
//! the track's two colours.

use std::collections::HashMap;

use sr_scene::{AnimSource, Mipmaps, SceneData, TexAnim, TexFormat, TextureData};
use sr_track::bits::{Bits, SIZE};
use sr_track::compile::Dust;

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

/// The scene table's instance pointers: one per entry of 1Ch bytes.
const SCENE_INSTANCE: u32 = 0x12f86c;
const SCENE_ENTRY: u32 = 0x1c;
/// The road kind id in the record of a front wheel (`ebp` = the car, then + E0h), and in the
/// rear wheel's of the same side, where the puff goes.
const FRONT: u32 = 0x5d0;
const REAR: u32 = 0x640;
/// A row of the road kinds' table.
const ROAD_KIND_SIZE: u32 = 0x24;

/// `imul eax,[ebp+5D0h],24h`, three times in `2dcf4`: is something thrown while driving,
/// which puff, how far it is spread (a slot has been taken by then: `ecx`).
const SITES: [u32; 3] = [0x2dea5, 0x2dd7b, 0x2ddd2];
const SITE: [u8; 7] = [0x6b, 0x85, 0xd0, 0x05, 0x00, 0x00, 0x24];

/// Once, when Japan is in the game.
pub fn install(m: &mut Machine) -> Result<(), String> {
    for (i, at) in SITES.into_iter().enumerate() {
        m.install_hook_arg("puff's surface (Rally Japan)", at, &SITE, surface, i as u32)?;
    }
    Ok(())
}

/// At the track loader's load: the puffs of the race before are gone, with their addresses.
pub fn track_loading(m: &mut Machine) {
    m.native.puff_kinds.clear();
}

/// Which wheel's surface a puff takes: on Japan (`on`) the rear one's when it has one of the
/// table's.
fn kind_of(front: u32, rear: u32, on: bool) -> u32 {
    if on && (rear as usize) < sr_track::data::MAX_ROAD_KINDS { rear } else { front }
}

fn surface(m: &mut Machine, f: &mut HookFrame, site: u32) -> HookResult {
    let on = crate::japan::on();
    let kind = unsafe { kind_of(mem::rd32(f.ebp + FRONT), mem::rd32(f.ebp + REAR), on) };
    f.eax = kind.wrapping_mul(ROAD_KIND_SIZE);
    if on && site as usize == SITES.len() - 1 {
        // a new puff, in the slot at ecx: the slot's first dword is its scene table entry
        let inst = unsafe { mem::rd32(m.img.link(SCENE_INSTANCE) + mem::rd32(f.ecx) * SCENE_ENTRY) };
        let seen = m.native.puff_kinds.values().any(|&k| k as u32 == kind);
        m.native.puff_kinds.insert(inst, kind as u8);
        if !seen {
            crate::debug!("puffs: road kind {kind} (front wheel {}), instance {inst:#x}", unsafe { mem::rd32(f.ebp + FRONT) });
        }
    }
    HookResult::Resume(m.img.link(SITES[site as usize] + SITE.len() as u32))
}

/// The puff meshes `meshes` once more per road kind, with their textures in its colour; by
/// (mesh, road kind id) the new mesh. A kind with another track's bits gets their animation
/// on both puffs' meshes (it throws only one of the two: `RoadKind::smoke`).
pub fn variants(scene: &mut SceneData, meshes: &[u32], dust: &[Dust]) -> HashMap<(u32, u8), u32> {
    let mut out = HashMap::new();
    for (kind, d) in dust.iter().enumerate() {
        // the game keeps 4 bits of each channel (`545d5`)
        let rgb = d.colour.map(|c| (c >> 4) * 17);
        let bits = d.bits.as_ref().filter(|b| !b.is_empty()).map(|b| bits_frames(scene, b, rgb));
        let mut textures: HashMap<u32, u32> = HashMap::new();
        let mut materials: HashMap<u32, u32> = HashMap::new();
        for &src in meshes {
            if out.contains_key(&(src, kind as u8)) {
                continue;
            }
            let Some(mut mesh) = scene.meshes.get(src as usize).cloned() else { continue };
            for r in &mut mesh.ranges {
                r.material = *materials.entry(r.material).or_insert_with(|| material(scene, &mut textures, r.material, rgb, bits));
            }
            out.insert((src, kind as u8), scene.meshes.len() as u32);
            scene.meshes.push(mesh);
        }
    }
    out
}

/// The frames of an original track's flying bits in `rgb`, over the puff's life.
fn bits_frames(scene: &mut SceneData, bits: &Bits, rgb: [u8; 3]) -> TexAnim {
    let first = scene.texture_frames.len() as u32;
    for frame in bits {
        let pixels = frame.iter().flat_map(|&t| if t == 0 { [0; 4] } else { [rgb[0], rgb[1], rgb[2], (t & 15) * 17] }).collect();
        scene.texture_frames.push(scene.textures.len() as u32);
        scene.textures.push(TextureData { width: SIZE as u32, height: SIZE as u32, format: TexFormat::Rgba8, pixels, mipmaps: Mipmaps::None });
    }
    TexAnim { first, count: bits.len() as u32, source: AnimSource::Phase }
}

/// A copy of material `src` with the animation `bits`, or else its own textures (all the
/// animation's frames) in `rgb`.
fn material(scene: &mut SceneData, textures: &mut HashMap<u32, u32>, src: u32, rgb: [u8; 3], bits: Option<TexAnim>) -> u32 {
    let mut m = scene.materials[src as usize].clone();
    if let Some(a) = bits {
        m.texture = Some(scene.texture_frames[a.first as usize]);
        m.anim = Some(a);
        scene.materials.push(m);
        return scene.materials.len() as u32 - 1;
    }
    if let Some(a) = m.anim {
        let frames: Vec<u32> = scene.texture_frames.iter().skip(a.first as usize).take(a.count as usize).copied().collect();
        let first = scene.texture_frames.len() as u32;
        for t in frames {
            let new = texture(scene, textures, t, rgb);
            scene.texture_frames.push(new);
        }
        m.anim = Some(TexAnim { first, ..a });
    }
    m.texture = m.texture.map(|t| texture(scene, textures, t, rgb));
    scene.materials.push(m);
    scene.materials.len() as u32 - 1
}

/// A copy of texture `src` in `rgb`, alpha kept and the empty texels black as the game has
/// them, which darkens the rims (`src` itself when it has no alpha).
fn texture(scene: &mut SceneData, textures: &mut HashMap<u32, u32>, src: u32, rgb: [u8; 3]) -> u32 {
    if let Some(&t) = textures.get(&src) {
        return t;
    }
    let new = match scene.textures.get(src as usize) {
        Some(t) if matches!(t.format, TexFormat::Argb4444) => {
            let pixels = t.pixels.as_chunks::<2>().0.iter().flat_map(|p| if *p == [0, 0] { [0; 4] } else { [rgb[0], rgb[1], rgb[2], (p[1] >> 4) * 17] }).collect();
            let copy = TextureData { width: t.width, height: t.height, format: TexFormat::Rgba8, pixels, mipmaps: t.mipmaps.clone() };
            scene.textures.push(copy);
            scene.textures.len() as u32 - 1
        }
        _ => src,
    };
    textures.insert(src, new);
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_scene::{AnimSource, Material, Mesh, MeshRange, Mipmaps};

    #[test]
    fn the_rear_wheels_surface() {
        assert_eq!(kind_of(1, 3, true), 3, "the wheel the puff comes from");
        assert_eq!(kind_of(1, 3, false), 1, "an original track: as the game does");
        assert_eq!(kind_of(1, u32::MAX, true), 1, "no surface known under it");
    }

    #[test]
    fn one_mesh_per_surface_in_its_colour() {
        let tex = |v: u16| TextureData { width: 2, height: 1, format: TexFormat::Argb4444, pixels: [v.to_le_bytes(), 0u16.to_le_bytes()].concat(), mipmaps: Mipmaps::None };
        let plain = TextureData { width: 1, height: 1, format: TexFormat::Rgb565, pixels: vec![1, 2], mipmaps: Mipmaps::None };
        let mut s = SceneData {
            textures: vec![plain, tex(0x7edc), tex(0xfedc)],
            texture_frames: vec![0, 1, 2],
            materials: vec![Material::default(), Material { texture: Some(1), anim: Some(TexAnim { first: 1, count: 2, source: AnimSource::Phase }), ..Default::default() }],
            meshes: vec![Mesh { ranges: vec![MeshRange { material: 1, indices: 0..0 }], ..Default::default() }],
            statics: Vec::new(),
        };
        let before = s.clone();
        let dust = |colour: [u8; 3]| Dust { colour, bits: None };
        let v = variants(&mut s, &[0, 0], &[dust([225, 225, 225]), dust([150, 178, 76])]);
        assert_eq!(v.len(), 2);
        for (kind, rgb) in [(0u8, [238u8, 238, 238]), (1, [153, 187, 68])] {
            let mesh = &s.meshes[v[&(0, kind)] as usize];
            let m = &s.materials[mesh.ranges[0].material as usize];
            let a = m.anim.unwrap();
            assert_eq!((a.count, a.source), (2, AnimSource::Phase));
            let frames = &s.texture_frames[a.first as usize..(a.first + a.count) as usize];
            assert_eq!(m.texture, Some(frames[0]));
            for (&t, alpha) in frames.iter().zip([7 * 17, 15 * 17]) {
                let t = &s.textures[t as usize];
                assert!(matches!(t.format, TexFormat::Rgba8));
                assert_eq!(t.pixels, [rgb[0], rgb[1], rgb[2], alpha, 0, 0, 0, 0]);
            }
        }
        // what was there is untouched, and nothing is added without colours
        assert_eq!(s.textures[1].pixels, before.textures[1].pixels);
        assert_eq!((s.textures.len(), s.materials.len(), s.meshes.len(), s.texture_frames.len()), (3 + 4, 2 + 2, 1 + 2, 3 + 4));
        // another track's bits: their own frames, as many as there are
        let mut s = before.clone();
        let bits = std::sync::Arc::new(vec![vec![0u8; SIZE * SIZE], vec![0x2a; SIZE * SIZE], vec![0x20; SIZE * SIZE]]);
        let v = variants(&mut s, &[0], &[Dust { colour: [116, 123, 83], bits: Some(bits) }]);
        let m = &s.materials[s.meshes[v[&(0, 0)] as usize].ranges[0].material as usize];
        let a = m.anim.unwrap();
        assert_eq!((a.count, a.source, m.texture), (3, AnimSource::Phase, Some(s.texture_frames[a.first as usize])));
        let texel = |f: u32| &s.textures[s.texture_frames[(a.first + f) as usize] as usize].pixels[..4];
        assert_eq!((texel(0), texel(1), texel(2)), (&[0, 0, 0, 0][..], &[119, 119, 85, 170][..], &[119, 119, 85, 0][..]));
        let mut s = before.clone();
        assert!(variants(&mut s, &[0], &[]).is_empty());
        assert_eq!((s.textures.len(), s.materials.len(), s.meshes.len()), (3, 2, 1));
    }
}
