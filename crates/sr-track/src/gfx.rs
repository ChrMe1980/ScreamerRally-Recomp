//! Writers of the track's graphics files (`GFX\MAPn2.DAT` entries), laid out as the
//! originals are (docs/re/native/world.md, polygons.md, textures.md, docs/re/track/gfx.md):
//!
//! * `MAPnH.UNR` / `MAPnL.UNR`, the models: `{data size, count, offsets[count]}` then the
//!   models; a model is a C8h-byte header (radius, animation -1, one part, the part's data
//!   at C8h for all three levels) followed by its part: a 78h-byte header, the polygon
//!   records (24h bytes), the vertex list (ends with x = 7FFFh), the texture coordinates
//!   (6 bytes per vertex), the polygon order (one list shared by the 16 view octants) and
//!   the part's placement record.
//! * `MAPnH.MMP` / `MAPnL.MMP`, the grid: 256 row offsets, then per used row its 256 cell
//!   offsets followed by its cells: a 28h-byte header (list 0, list 1, the +08h and +0Ch
//!   record blocks, the visibility list, then their counts) and the blocks.
//! * `MAPn.MLB`, the material library: 20h-byte entries ending with a zero entry, the frame
//!   lists, then the texels in rows 256 bytes apart; `MAPn.HIC`, the RGB565 palettes.
//! * `MAPnx.BCK`, the sky: 512 x 256 RGB565.

use crate::texture::Indexed;
use crate::world::{Kind, List, Model, World};

fn put32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put16(b: &mut Vec<u8>, v: i16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn set32(b: &mut [u8], at: usize, v: i32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn align(b: &mut Vec<u8>, to: usize) {
    b.resize(b.len().div_ceil(to) * to, 0);
}

/// Model header size; the part's data follows it.
const MODEL_HEADER: usize = 0xc8;
/// Part header size; the polygon records follow it.
const PART_HEADER: usize = 0x78;
const POLY_SIZE: usize = 0x24;
/// Size of the material directory's entries.
const MATERIAL_SIZE: usize = 0x20;

/// One model's bytes (offsets relative to the model's start). `keyed`: per material, whether
/// it is colour-keyed.
pub fn model_bytes(m: &Model, keyed: &[bool]) -> Vec<u8> {
    let (centre, radius) = m.bounds();
    let mut b = vec![0u8; MODEL_HEADER];
    set32(&mut b, 0x00, radius);
    set32(&mut b, 0x10, -1); // not animated
    set32(&mut b, 0x14, 1); // one part
    for level in 0..3 {
        set32(&mut b, 0x18 + 0x34 * level, MODEL_HEADER as i32);
    }
    set32(&mut b, 0xbc, -1);
    let part = b.len();
    b.resize(part + PART_HEADER, 0);
    // polygon records
    let polys_at = b.len();
    for p in &m.polys {
        let rec = b.len();
        b.resize(rec + POLY_SIZE, 0);
        b[rec + 4..rec + 6].copy_from_slice(&((p.material as i32 * MATERIAL_SIZE as i32) as i16).to_le_bytes());
        b[rec + 6..rec + 8].copy_from_slice(&(p.corners.len() as u16).to_le_bytes());
        // vertex offsets (6 x index), the loop closed by repeating the first
        for (k, &c) in p.corners.iter().chain(std::iter::once(&p.corners[0])).enumerate() {
            b[rec + 8 + 2 * k..rec + 10 + 2 * k].copy_from_slice(&(c * 6).to_le_bytes());
        }
        let n = m.normal(p);
        for k in 0..3 {
            set32(&mut b, rec + 0x14 + 4 * k, n[k]);
        }
        // the near test's margin: at least the polygon's size; 2 x the part's radius
        // (docs/re/track/gfx.md, polygon +20h)
        set32(&mut b, rec + 0x20, 2 * radius);
    }
    let _ = polys_at;
    // vertex list
    let verts_at = b.len();
    for v in &m.verts {
        v.iter().for_each(|&x| put16(&mut b, x));
    }
    put16(&mut b, 0x7fff);
    put16(&mut b, 0);
    put16(&mut b, 0);
    align(&mut b, 4);
    // texture coordinates
    let uvs_at = b.len();
    for t in &m.uvs {
        put16(&mut b, t[0]);
        put16(&mut b, t[1]);
        put16(&mut b, 0);
    }
    align(&mut b, 4);
    // the polygon order: every polygon, for each of the 16 view octants
    let order_at = b.len();
    for i in 0..m.polys.len() {
        put16(&mut b, (PART_HEADER + i * POLY_SIZE) as i16);
    }
    put16(&mut b, 0);
    align(&mut b, 4);
    // the part's placement: none
    let placement_at = b.len();
    put32(&mut b, 1);
    b.resize(b.len() + 0x24, 0);
    // the part header
    set32(&mut b, part, radius);
    b[part + 4..part + 6].copy_from_slice(&centre[0].to_le_bytes());
    b[part + 6..part + 8].copy_from_slice(&centre[1].to_le_bytes());
    b[part + 8..part + 10].copy_from_slice(&centre[2].to_le_bytes());
    set32(&mut b, part + 0x0c, placement_at as i32);
    set32(&mut b, part + 0x10, m.verts.len() as i32);
    set32(&mut b, part + 0x14, m.polys.len() as i32);
    // 200h: opaque materials, 800h: colour-keyed ones (as the 1997 files; not read)
    let flags = m.polys.iter().fold(0, |f, p| f | if keyed.get(p.material as usize).copied().unwrap_or(false) { 0x800 } else { 0x200 });
    set32(&mut b, part + 0x18, flags);
    set32(&mut b, part + 0x1c, verts_at as i32);
    set32(&mut b, part + 0x20, -1); // no vertex normals (no reflection)
    set32(&mut b, part + 0x24, uvs_at as i32);
    for k in 0..16 {
        set32(&mut b, part + 0x28 + 4 * k, (order_at - part) as i32);
    }
    let name = m.name.as_bytes();
    let n = name.len().min(15);
    b[part + 0x68..part + 0x68 + n].copy_from_slice(&name[..n]);
    align(&mut b, 4);
    b
}

/// The models file.
pub fn unr(world: &World) -> Vec<u8> {
    let keyed: Vec<bool> = world.materials.iter().map(|m| m.kind == Kind::Cutout).collect();
    let models: Vec<Vec<u8>> = world.models.iter().map(|m| model_bytes(m, &keyed)).collect();
    let count = models.len();
    let data: usize = models.iter().map(|m| m.len()).sum();
    let mut b = Vec::with_capacity(8 + 4 * count + data);
    put32(&mut b, data as i32);
    put32(&mut b, count as i32);
    let mut at = 0usize;
    for m in &models {
        put32(&mut b, at as i32);
        at += m.len();
    }
    for m in &models {
        b.extend_from_slice(m);
    }
    b
}

/// Records of a cell's +08h and +0Ch blocks, as raw bytes (12 and 1Ch each).
#[derive(Clone, Debug, Default)]
pub struct CellExtra {
    pub rec8: Vec<[u8; 12]>,
    pub rec1c: Vec<[u8; 28]>,
    /// The records' heights (road points, wall lines), in the same order: for the level table
    /// (`crate::border::lev`), not in the grid file.
    pub h8: Vec<i32>,
    pub h1c: Vec<i32>,
}

/// The grid file. `vis`: visibility lists by cell (`row << 16 | col` entries); `extra`: the
/// +08h / +0Ch records by cell.
pub fn mmp(world: &World, vis: &std::collections::BTreeMap<(i32, i32), Vec<u32>>, extra: &std::collections::BTreeMap<(i32, i32), CellExtra>) -> Vec<u8> {
    use std::collections::BTreeMap;
    let mut cells: BTreeMap<(i32, i32), [Vec<usize>; 2]> = BTreeMap::new();
    for (i, o) in world.objects.iter().enumerate() {
        let (r, c) = o.cell();
        if !(0..256).contains(&r) || !(0..256).contains(&c) {
            continue;
        }
        cells.entry((r, c)).or_default()[o.list as usize].push(i);
    }
    for &k in vis.keys().chain(extra.keys()) {
        cells.entry(k).or_default();
    }
    let mut b = vec![0xffu8; 1024];
    let rows: std::collections::BTreeSet<i32> = cells.keys().map(|k| k.0).collect();
    for r in rows {
        let row_at = b.len();
        set32(&mut b, 4 * r as usize, row_at as i32);
        b.resize(row_at + 1024, 0xff);
        for (&(_, c), lists) in cells.range((r, 0)..(r, 256)) {
            let cell = b.len();
            set32(&mut b, row_at + 4 * c as usize, cell as i32);
            b.resize(cell + 0x28, 0);
            let field = |b: &mut Vec<u8>, slot: usize, count: usize, always: bool| {
                if count > 0 || always {
                    let at = b.len() as i32;
                    set32(b, cell + 4 * slot, at);
                }
                set32(b, cell + 0x14 + 4 * slot, count as i32);
            };
            for list in [List::Track, List::Scenery] {
                let objs = &lists[list as usize];
                // the object lists always point at their place, even when empty
                field(&mut b, list as usize, objs.len(), true);
                for &i in objs {
                    let o = &world.objects[i];
                    let at = b.len();
                    b.resize(at + 0x40, 0);
                    set32(&mut b, at, o.model as i32);
                    set32(&mut b, at + 4, if list == List::Track { 1 } else { 0 });
                    for k in 0..3 {
                        set32(&mut b, at + 8 + 4 * k, o.pos[k]);
                    }
                    set32(&mut b, at + 0x18, o.heading);
                    set32(&mut b, at + 0x20, -1); // animation: the global clock
                    set32(&mut b, at + 0x3c, if list == List::Track { o.road_kind as i32 } else { 0 });
                }
            }
            let ex = extra.get(&(r, c));
            let rec8 = ex.map_or(&[][..], |e| &e.rec8[..]);
            field(&mut b, 2, rec8.len(), false);
            rec8.iter().for_each(|r| b.extend_from_slice(r));
            let rec1c = ex.map_or(&[][..], |e| &e.rec1c[..]);
            field(&mut b, 3, rec1c.len(), false);
            rec1c.iter().for_each(|r| b.extend_from_slice(r));
            let list = vis.get(&(r, c)).map_or(&[][..], |v| &v[..]);
            field(&mut b, 4, list.len(), false);
            list.iter().for_each(|&e| put32(&mut b, e as i32));
        }
    }
    b
}

/// The material library and its palettes (`MLB`, `HIC`).
pub fn mlb_hic(world: &World) -> (Vec<u8>, Vec<u8>) {
    let n = world.materials.len();
    let dir = MATERIAL_SIZE * (n + 1);
    let mut b = vec![0u8; dir];
    // frame lists: {count, unknown byte value, each frame's texel offset}, one per material (the
    // engine writes over them: two materials must not share one)
    let mut lists = Vec::with_capacity(n);
    for m in &world.materials {
        lists.push(b.len());
        b.resize(b.len() + 8 + 4 * world.textures[m.texture].frames as usize, 0);
    }
    align(&mut b, 256);
    // texels: shelves of rows 256 bytes apart, narrow textures side by side
    let mut tex_at: Vec<Vec<usize>> = world.textures.iter().map(|t| vec![0; t.frames as usize]).collect();
    let mut order: Vec<(usize, u32)> = world.textures.iter().enumerate().flat_map(|(i, t)| (0..t.frames).map(move |f| (i, f))).collect();
    order.sort_by_key(|&(i, _)| std::cmp::Reverse((world.textures[i].height, world.textures[i].width)));
    let (mut shelf, mut shelf_h, mut x) = (b.len(), 0usize, 0usize);
    for &(i, f) in &order {
        let t = &world.textures[i];
        let (w, h, texels) = (t.width as usize, t.height as usize, t.frame(f));
        if x + w > 256 || (shelf_h > 0 && h > shelf_h) {
            shelf += 256 * shelf_h;
            shelf_h = 0;
            x = 0;
        }
        if shelf_h == 0 {
            shelf_h = h;
            b.resize(shelf + 256 * h, 0);
        }
        let at = shelf + x;
        for y in 0..h {
            b[at + 256 * y..at + 256 * y + w].copy_from_slice(&texels[w * y..w * y + w]);
        }
        tex_at[i][f as usize] = at;
        x += w;
    }
    // palettes, one per texture
    let mut hic = Vec::with_capacity(8 + 512 * world.textures.len());
    put32(&mut hic, (512 * world.textures.len()) as i32);
    put32(&mut hic, world.textures.len() as i32);
    for t in &world.textures {
        t.palette.iter().for_each(|&c| hic.extend_from_slice(&c.to_le_bytes()));
    }
    for (k, m) in world.materials.iter().enumerate() {
        let t: &Indexed = &world.textures[m.texture];
        let e = MATERIAL_SIZE * k;
        set32(&mut b, e, match m.kind {
            Kind::Opaque => 0x10,
            Kind::Cutout => 0x40,
        });
        let list = lists[k];
        set32(&mut b, e + 4, list as i32);
        set32(&mut b, e + 8, t.width as i32);
        set32(&mut b, e + 0xc, t.height as i32);
        set32(&mut b, e + 0x10, (512 * m.texture) as i32);
        set32(&mut b, list, t.frames as i32);
        for (f, &at) in tex_at[m.texture].iter().enumerate() {
            set32(&mut b, list + 8 + 4 * f, at as i32);
        }
    }
    (b, hic)
}

/// A sky picture for `MAPnx.BCK`: RGB565, 512 x 256, rows top to bottom.
pub fn bck(rgb565: &[u16]) -> Vec<u8> {
    rgb565.iter().flat_map(|c| c.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{GameMaterial, ModelPoly, Object};

    fn world() -> World {
        let t = crate::texture::quantize(&[10, 20, 30, 255].repeat(64 * 32), 64, 32, false);
        let k = crate::texture::quantize(&[200, 20, 30, 255].repeat(256 * 8), 256, 8, true);
        let model = Model {
            name: "ax0s".into(),
            verts: vec![[-100, 0, -100], [100, 0, -100], [100, 0, 100], [-100, 0, 100], [0, 50, 0]],
            uvs: vec![[0, 0], [256, 0], [256, 256], [0, 256], [128, 128]],
            polys: vec![ModelPoly { material: 0, corners: vec![0, 3, 2, 1] }, ModelPoly { material: 1, corners: vec![0, 1, 4] }],
        };
        World {
            materials: vec![GameMaterial { name: "a".into(), kind: Kind::Opaque, texture: 0 }, GameMaterial { name: "b".into(), kind: Kind::Cutout, texture: 1 }],
            textures: vec![t, k],
            models: vec![model.clone(), Model { name: "a1tree".into(), ..model }],
            objects: vec![
                Object { list: List::Track, model: 0, pos: [100, 0, 100], heading: 0, road_kind: 2, node: 0 },
                Object { list: List::Scenery, model: 1, pos: [9000, 10, 50], heading: 300, road_kind: 0, node: 1 },
            ],
            road_kinds: vec!["gravel".into()],
            ..Default::default()
        }
    }

    fn i32at(b: &[u8], o: usize) -> i32 {
        i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
    }

    fn i16at(b: &[u8], o: usize) -> i16 {
        i16::from_le_bytes(b[o..o + 2].try_into().unwrap())
    }

    #[test]
    fn models_read_back_as_the_game_reads_them() {
        let w = world();
        let u = unr(&w);
        let count = i32at(&u, 4) as usize;
        assert_eq!(count, 2);
        let base = 8 + 4 * count;
        assert_eq!(i32at(&u, 0) as usize, u.len() - base);
        let m = base + i32at(&u, 8) as usize;
        assert_eq!(i32at(&u, m + 0x10), -1);
        assert_eq!(i32at(&u, m + 0x14), 1);
        let p = m + i32at(&u, m + 0x18) as usize;
        assert_eq!(i32at(&u, m + 0x18 + 0x34), i32at(&u, m + 0x18));
        // vertices through the part's list
        let vl = m + i32at(&u, p + 0x1c) as usize;
        let verts: Vec<[i16; 3]> = (0..).map(|k| [i16at(&u, vl + 6 * k), i16at(&u, vl + 6 * k + 2), i16at(&u, vl + 6 * k + 4)]).take_while(|v| v[0] != 0x7fff).collect();
        assert_eq!(verts, w.models[0].verts);
        assert_eq!(i32at(&u, p + 0x10), 5);
        // polygons through octant order 0, as the physics walks them (count at +14h)
        let n = i32at(&u, p + 0x14) as usize;
        assert_eq!(n, 2);
        let order = p + i32at(&u, p + 0x28) as usize;
        let uv = m + i32at(&u, p + 0x24) as usize;
        for k in 0..n {
            let rec = p + i16at(&u, order + 2 * k) as usize;
            let nv = i16at(&u, rec + 6) as usize;
            let corners: Vec<u16> = (0..nv).map(|j| i16at(&u, rec + 8 + 2 * j) as u16 / 6).collect();
            assert_eq!(corners, w.models[0].polys[k].corners);
            assert_eq!(i16at(&u, rec + 8 + 2 * nv), i16at(&u, rec + 8));
            assert_eq!(i16at(&u, rec + 4) as usize, w.models[0].polys[k].material as usize * 0x20);
            // the first polygon faces up: its normal points down
            if k == 0 {
                assert_eq!(i32at(&u, rec + 0x18), -16384);
            }
            let c = corners[1] as usize;
            assert_eq!([i16at(&u, uv + 6 * c), i16at(&u, uv + 6 * c + 2)], w.models[0].uvs[c]);
        }
        assert!(i16at(&u, order + 2 * n) <= 0);
        assert_eq!(&u[p + 0x68..p + 0x6c], b"ax0s");
    }

    #[test]
    fn grid_reads_back() {
        let w = world();
        let mut vis = std::collections::BTreeMap::new();
        vis.insert((128, 128), vec![128 << 16 | 128, 128 << 16 | 129]);
        let g = mmp(&w, &vis, &Default::default());
        let row = i32at(&g, 4 * 128) as usize;
        assert_eq!(i32at(&g, 4 * 127), -1);
        let cell = i32at(&g, row + 4 * 128) as usize;
        assert_eq!(i32at(&g, cell + 0x14), 1); // one track section
        assert_eq!(i32at(&g, cell + 0x18), 0);
        let o = i32at(&g, cell) as usize;
        assert_eq!(i32at(&g, o + 8), 100);
        assert_eq!(i32at(&g, o + 0x3c), 2);
        assert_eq!(i32at(&g, o + 4), 1);
        assert_eq!(i32at(&g, cell + 0x24), 2);
        let v = i32at(&g, cell + 0x10) as usize;
        assert_eq!(i32at(&g, v + 4), 128 << 16 | 129);
        // the scenery object at x 9000: column 129
        let cell2 = i32at(&g, row + 4 * 129) as usize;
        assert_eq!(i32at(&g, cell2 + 0x18), 1);
        assert_eq!(i32at(&g, i32at(&g, cell2 + 4) as usize + 0x18), 300);
        assert_eq!(i32at(&g, cell2 + 8), 0);
    }

    #[test]
    fn library_reads_back() {
        let mut w = world();
        // a flag of three frames, in two materials, before a still picture
        let strip: Vec<u8> = (0..64 * 32 * 3u32).flat_map(|i| [(i / 64 * 2) as u8, 90, 30, if i % 7 == 0 { 0 } else { 255 }]).collect();
        w.textures.insert(1, crate::texture::convert(&strip, 64, 96, crate::texture::Form { keyed: true, max: 256, frames: 3 }));
        let flag = |name: &str| GameMaterial { name: name.into(), kind: Kind::Cutout, texture: 1 };
        w.materials[1].texture = 2;
        w.materials.splice(1..1, [flag("flag"), flag("flag too")]);
        let (b, hic) = mlb_hic(&w);
        assert_eq!([0, 0x20, 0x40, 0x60].map(|e| i32at(&b, e)), [0x10, 0x40, 0x40, 0x40]);
        assert_eq!(&b[0x80..0x90], &[0u8; 16]);
        assert_eq!([0, 0x20, 0x40, 0x60].map(|e| i32at(&b, e + 4)), [0xa0, 0xac, 0xc0, 0xd4], "a list each, one after the other");
        let mut places = std::collections::BTreeSet::new();
        for (k, m) in w.materials.iter().enumerate() {
            let (e, t) = (0x20 * k, &w.textures[m.texture]);
            let list = i32at(&b, e + 4) as usize;
            assert_eq!(i32at(&b, list) as u32, t.frames);
            let (wd, ht) = (i32at(&b, e + 8) as usize, i32at(&b, e + 12) as usize);
            assert_eq!((wd as u32, ht as u32), (t.width, t.height), "one frame's size");
            for f in 0..t.frames {
                let at = i32at(&b, list + 8 + 4 * f as usize) as usize;
                places.insert(at);
                for y in 0..ht {
                    assert_eq!(&b[at + 256 * y..at + 256 * y + wd], &t.frame(f)[wd * y..wd * (y + 1)]);
                }
            }
            let pal = 8 + i32at(&b, e + 0x10) as usize;
            assert_eq!(u16::from_le_bytes([hic[pal + 2], hic[pal + 3]]), t.palette[1]);
        }
        assert_eq!(places.len(), 5, "every frame once");
        assert_eq!(i32at(&hic, 4), 3);
    }
}
