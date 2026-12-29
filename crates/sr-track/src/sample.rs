//! A small test track made in code, in the scene's (Maya's) terms: a closed road with curves
//! hills, walls on both sides, ground strips, a few trees and houses, a sky; and a figure of
//! eight whose road crosses over itself on a bridge. Used by the tests and by `srtool track
//! sample` to try the pipeline without Maya. Every texture is generated here.

use crate::scene::{IDENTITY, Locator, Material, Matrix, Mesh, Node, Props, Role, Scene, Texture};

fn texture(hash: u64, name: &str, w: u32, h: u32, alpha: bool, f: impl Fn(u32, u32) -> [u8; 4]) -> Texture {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&f(x, y));
        }
    }
    Texture { hash, width: w, height: h, has_alpha: alpha, name: name.into(), rgba }
}

/// A small deterministic noise in 0..1.
fn noise(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ seed.wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

fn textures() -> Vec<Texture> {
    let grey = |x: u32, y: u32, base: f32, var: f32, seed: u32| -> [u8; 3] {
        let v = (base + var * (noise(x, y, seed) - 0.5)).clamp(0.0, 255.0) as u8;
        [v, v, v]
    };
    vec![
        // asphalt with white edge lines and a dashed centre line (u across the road)
        texture(0x5352_0001, "road.png", 128, 128, false, |x, y| {
            let [r, g, b] = grey(x, y, 92.0, 30.0, 1);
            let line = x < 4 || x > 123 || ((60..68).contains(&x) && y % 64 < 32);
            if line { [225, 225, 215, 255] } else { [r, g, b, 255] }
        }),
        // grass
        texture(0x5352_0002, "grass.png", 64, 64, false, |x, y| {
            let n = noise(x, y, 2);
            [(50.0 + 40.0 * n) as u8, (100.0 + 60.0 * n) as u8, (30.0 + 20.0 * n) as u8, 255]
        }),
        // a stone wall
        texture(0x5352_0003, "wall.png", 64, 32, false, |x, y| {
            let joint = y % 16 == 0 || (x + if (y / 16) % 2 == 0 { 0 } else { 16 }) % 32 == 0;
            let [r, g, b] = grey(x, y, 150.0, 40.0, 3);
            if joint { [70, 66, 60, 255] } else { [r, g.saturating_sub(8), b.saturating_sub(16), 255] }
        }),
        // a tree (cut-out): trunk and a round crown
        texture(0x5352_0004, "tree.png", 64, 128, true, |x, y| {
            let (cx, cy) = (32.0, 44.0);
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) * 0.8).sqrt();
            if d < 30.0 - 4.0 * noise(x, y, 4) {
                let n = noise(x, y, 5);
                [(20.0 + 30.0 * n) as u8, (70.0 + 70.0 * n) as u8, (20.0 + 15.0 * n) as u8, 255]
            } else if (28..36).contains(&x) && y > 70 {
                [90, 60, 30, 255]
            } else {
                [0, 0, 0, 0]
            }
        }),
        // a house wall with windows
        texture(0x5352_0005, "house.png", 64, 64, false, |x, y| {
            let window = (x % 32) >= 8 && (x % 32) < 22 && (y % 32) >= 8 && (y % 32) < 24;
            if window { [40, 60, 90, 255] } else { [210, 190, 150, 255] }
        }),
        // the sky: a gradient with hills along the bottom
        texture(0x5352_0006, "sky.png", 512, 256, false, |x, y| {
            let hill = 200.0 + 18.0 * ((x as f32 / 512.0 * 12.566).sin() + 0.5 * (x as f32 / 512.0 * 37.7).sin());
            if (y as f32) > hill {
                [60, 90, 60, 255]
            } else {
                let t = y as f32 / 256.0;
                [(90.0 + 120.0 * t) as u8, (140.0 + 90.0 * t) as u8, 230, 255]
            }
        }),
    ]
}

fn material(name: &str, tex: u64, props: &str) -> Material {
    Material { name: name.into(), texture: tex, colour: [128, 128, 128, 255], props: Props::parse(props) }
}

/// The road's centre line: a closed loop (metres, x z) with a varying radius, and its height.
fn centre(t: f64) -> ([f64; 2], f64) {
    let a = t * std::f64::consts::TAU;
    let r = 160.0 + 45.0 * (2.0 * a).sin() + 20.0 * (5.0 * a).cos();
    // level at the start line (t = 0), hills elsewhere
    let h = 12.0 * (1.0 - a.cos()) + 6.0 * (1.0 - (3.0 * a).cos());
    ([r * a.cos(), r * a.sin()], h)
}

/// The figure of eight's centre line (a lemniscate of Gerono, 440 x 220 m): it crosses itself at
/// the origin, at t = 1/4 on the ground and at t = 3/4 on a bridge 8 m up; the start (t = 0)
/// is at the eastern end, 4 m up.
fn eight(t: f64) -> ([f64; 2], f64) {
    let a = t * std::f64::consts::TAU;
    let h = 4.0 * (1.0 - (a - std::f64::consts::FRAC_PI_2).cos());
    ([220.0 * a.cos(), 220.0 * a.sin() * a.cos()], h)
}

/// A ribbon along the centre line between the offsets `o0` and `o1` (metres, positive to the
/// right of the direction of travel), at heights `y0`, `y1` above the road; `along`: metres
/// per texture repeat along the road.
fn ribbon(id: u32, name: &str, samples: usize, o0: f64, o1: f64, y0: f64, y1: f64, mat: u32, along: f64) -> Mesh {
    ribbon_on(&centre, id, name, samples, o0, o1, y0, y1, mat, along)
}

#[allow(clippy::too_many_arguments)]
fn ribbon_on(centre: &dyn Fn(f64) -> ([f64; 2], f64), id: u32, name: &str, samples: usize, o0: f64, o1: f64, y0: f64, y1: f64, mat: u32, along: f64) -> Mesh {
    let mut m = Mesh { id, name: name.into(), ..Default::default() };
    let mut dist = 0.0;
    let mut prev: Option<[f64; 2]> = None;
    for i in 0..=samples {
        let t = i as f64 / samples as f64;
        let (p, h) = centre(t);
        let (q, _) = centre(t + 1e-4);
        let d = [q[0] - p[0], q[1] - p[1]];
        let l = d[0].hypot(d[1]);
        // right of the direction of travel, seen from above with y up (Maya: x right, z towards you)
        let right = [-d[1] / l, d[0] / l];
        if let Some(pp) = prev {
            dist += (p[0] - pp[0]).hypot(p[1] - pp[1]);
        }
        prev = Some(p);
        for (o, y) in [(o0, y0), (o1, y1)] {
            m.positions.push([(p[0] + right[0] * o) as f32, (h + y) as f32, (p[1] + right[1] * o) as f32]);
        }
        m.uvs.push([0.0, (dist / along) as f32]);
        m.uvs.push([1.0, (dist / along) as f32]);
    }
    for i in 0..samples as u32 {
        // near o0, near o1, far o1, far o0: counter-clockwise seen from above (o0 < o1) or
        // facing the road (walls)
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2);
        m.face_sizes.push(4);
        m.face_material.push(mat);
        m.corner_pos.extend([a, b, c, d]);
        m.corner_uv.extend([a, b, c, d]);
    }
    m
}

/// A box (metres), each face textured whole.
fn boxed(id: u32, name: &str, w: f32, h: f32, d: f32, mat: u32) -> Mesh {
    let (x, z) = (w / 2.0, d / 2.0);
    let c = [[-x, 0.0, -z], [x, 0.0, -z], [x, 0.0, z], [-x, 0.0, z], [-x, h, -z], [x, h, -z], [x, h, z], [-x, h, z]];
    // faces counter-clockwise seen from outside
    let faces = [[0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0], [4, 7, 6, 5]];
    let mut m = Mesh { id, name: name.into(), positions: c.to_vec(), uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], ..Default::default() };
    for f in faces {
        m.face_sizes.push(4);
        m.face_material.push(mat);
        m.corner_pos.extend(f);
        m.corner_uv.extend([0, 3, 2, 1]);
    }
    m
}

/// Two crossed quads (a tree card), 4 x 8 m.
fn tree(id: u32, mat: u32) -> Mesh {
    let mut m = Mesh { id, name: "tree".into(), uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], ..Default::default() };
    for (dx, dz) in [(2.0f32, 0.0f32), (0.0, 2.0)] {
        let b = m.positions.len() as u32;
        m.positions.extend([[-dx, 0.0, -dz], [dx, 0.0, dz], [dx, 8.0, dz], [-dx, 8.0, -dz]]);
        for quad in [[b, b + 1, b + 2, b + 3], [b + 1, b, b + 3, b + 2]] {
            m.face_sizes.push(4);
            m.face_material.push(mat);
            m.corner_pos.extend(quad);
            m.corner_uv.extend(if quad[0] == b { [0, 1, 2, 3] } else { [1, 0, 3, 2] });
        }
    }
    m
}

fn at(x: f64, y: f64, z: f64, yaw: f64) -> Matrix {
    let (c, s) = (yaw.cos() as f32, yaw.sin() as f32);
    [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, x as f32, y as f32, z as f32, 1.0]
}

/// The sample track.
pub fn ring() -> Scene {
    ring_variant(0)
}

/// The sample track, variant `v`: walls `v` metres taller, the road's centre line yellow
/// (for trying a change through the live link).
pub fn ring_variant(v: u32) -> Scene {
    let mut meta = Props::default();
    meta.set("name", "Sample Ring");
    meta.set("author", "sr-track sample");
    let mut textures = textures();
    if v > 0 {
        // a yellow centre line
        let t = &mut textures[0];
        t.hash ^= v as u64;
        for y in 0..t.height {
            for x in 60..68 {
                let i = ((y * t.width + x) * 4) as usize;
                if y % 64 < 32 {
                    t.rgba[i..i + 3].copy_from_slice(&[240, 200, 40]);
                }
            }
        }
    }
    let road_tex = textures[0].hash;
    let materials = vec![
        material("road", road_tex,"kind=opaque\nroadkind=asphalt"),
        material("verge", 0x5352_0002, "kind=opaque\nroadkind=grass"),
        material("wall", 0x5352_0003, "kind=opaque"),
        material("tree", 0x5352_0004, "kind=cutout"),
        material("house", 0x5352_0005, "kind=opaque"),
        material("sky", 0x5352_0006, "kind=opaque"),
    ];
    let n = 240;
    let meshes = vec![
        ribbon(1, "road", n, -6.0, 6.0, 0.0, 0.0, 0, 12.0),
        ribbon(2, "verge_left", n, -9.0, -6.0, 0.05, 0.0, 1, 6.0),
        ribbon(3, "verge_right", n, 6.0, 9.0, 0.0, 0.05, 1, 6.0),
        ribbon(4, "wall_left", n, -9.0, -9.0, 2.5 + v as f64, 0.0, 2, 8.0),
        ribbon(5, "wall_right", n, 9.0, 9.0, 0.0, 2.5 + v as f64, 2, 8.0),
        tree(6, 3),
        boxed(7, "house", 8.0, 6.0, 10.0, 4),
        boxed(8, "sky", 1.0, 1.0, 1.0, 5),
    ];
    let node = |name: &str, role: Role, mesh: u32, m: Matrix| Node { name: name.into(), role, mesh: Some(mesh), matrix: m, props: Props::default() };
    let mut nodes = vec![
        node("|SR_TRACK|ROAD|road", Role::Road, 1, IDENTITY),
        node("|SR_TRACK|ROAD|verge_left", Role::Road, 2, IDENTITY),
        node("|SR_TRACK|ROAD|verge_right", Role::Road, 3, IDENTITY),
        node("|SR_TRACK|SCENERY|wall_left", Role::Scenery, 4, IDENTITY),
        node("|SR_TRACK|SCENERY|wall_right", Role::Scenery, 5, IDENTITY),
        node("|SR_TRACK|SKY|sky", Role::Sky, 8, IDENTITY),
    ];
    // trees and houses outside the walls
    for i in 0..24 {
        let t = i as f64 / 24.0 + 0.013;
        let (p, h) = centre(t);
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let (q, _) = centre(t + 1e-4);
        let d = [q[0] - p[0], q[1] - p[1]];
        let l = d[0].hypot(d[1]);
        let off = side * (13.0 + 3.0 * (i % 3) as f64);
        let (x, z) = (p[0] - d[1] / l * off, p[1] + d[0] / l * off);
        if i % 6 == 3 {
            nodes.push(node(&format!("|SR_TRACK|SCENERY|house{i}"), Role::Scenery, 7, at(x, h - 0.5, z, d[1].atan2(d[0]))));
        } else {
            nodes.push(node(&format!("|SR_TRACK|SCENERY|tree{i}"), Role::Scenery, 6, at(x, h, z, i as f64 * 0.9)));
        }
    }
    let (p0, h0) = centre(0.0);
    let (p1, _) = centre(1e-4);
    let fwd = [p1[0] - p0[0], p1[1] - p0[1]];
    let l = fwd[0].hypot(fwd[1]);
    let (fx, fz) = (fwd[0] / l, fwd[1] / l);
    // the start locator: Z axis along the direction of travel
    let start = [fz as f32, 0.0, -fx as f32, 0.0, 0.0, 1.0, 0.0, 0.0, fx as f32, 0.0, fz as f32, 0.0, p0[0] as f32, h0 as f32, p0[1] as f32, 1.0];
    Scene {
        meta,
        textures,
        materials,
        meshes,
        nodes,
        locators: vec![Locator { name: "|SR_TRACK|START|start".into(), role: Role::Start, matrix: start, props: Props::default() }],
        ..Default::default()
    }
}

/// The figure of eight: the road crosses over itself on a bridge (the port's level table;
/// `crate::border::lev`). Road, verges, walls, a few trees away from the crossing, a sky.
pub fn figure_eight() -> Scene {
    let mut s = ring();
    s.meta.set("name", "Sample Eight");
    let n = 320;
    s.meshes.retain(|m| !(1..=5).contains(&m.id));
    s.meshes.extend([
        ribbon_on(&eight, 1, "road", n, -6.0, 6.0, 0.0, 0.0, 0, 12.0),
        ribbon_on(&eight, 2, "verge_left", n, -9.0, -6.0, 0.05, 0.0, 1, 6.0),
        ribbon_on(&eight, 3, "verge_right", n, 6.0, 9.0, 0.0, 0.05, 1, 6.0),
        ribbon_on(&eight, 4, "wall_left", n, -9.0, -9.0, 1.5, 0.0, 2, 8.0),
        ribbon_on(&eight, 5, "wall_right", n, 9.0, 9.0, 0.0, 1.5, 2, 8.0),
    ]);
    s.meshes.sort_by_key(|m| m.id);
    // trees away from the crossing
    s.nodes.retain(|n| !n.name.contains("|tree") && !n.name.contains("|house"));
    for i in 0..16 {
        let t = i as f64 / 16.0 + 0.03;
        let (p, h) = eight(t);
        if p[0].abs() < 60.0 {
            continue;
        }
        let (q, _) = eight(t + 1e-4);
        let d = [q[0] - p[0], q[1] - p[1]];
        let l = d[0].hypot(d[1]);
        let off = if i % 2 == 0 { 14.0 } else { -14.0 };
        let (x, z) = (p[0] - d[1] / l * off, p[1] + d[0] / l * off);
        s.nodes.push(Node { name: format!("|SR_TRACK|SCENERY|tree{i}"), role: Role::Scenery, mesh: Some(6), matrix: at(x, h, z, i as f64 * 0.9), props: Props::default() });
    }
    let (p0, h0) = eight(0.0);
    let (p1, _) = eight(1e-4);
    let fwd = [p1[0] - p0[0], p1[1] - p0[1]];
    let l = fwd[0].hypot(fwd[1]);
    let (fx, fz) = (fwd[0] / l, fwd[1] / l);
    s.locators[0].matrix = [fz as f32, 0.0, -fx as f32, 0.0, 0.0, 1.0, 0.0, 0.0, fx as f32, 0.0, fz as f32, 0.0, p0[0] as f32, h0 as f32, p0[1] as f32, 1.0];
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Builder, List, TextureCache};

    #[test]
    fn sample_builds() {
        let s = ring();
        let s = Scene::parse(&s.to_bytes()).unwrap();
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        assert!(w.warnings.is_empty(), "{:?}", w.warnings);
        assert!(w.objects.iter().any(|o| o.list == List::Track));
        assert_eq!(w.road_kinds, vec!["asphalt", "grass"]);
        // the road faces up, the walls face the road, the houses outwards
        let mut up = 0;
        for o in w.objects.iter().filter(|o| o.list == List::Track) {
            let m = &w.models[o.model];
            for p in &m.polys {
                // all face up (the hills climb up to ~30 %); slivers cut along cell lines may lean
                let n = m.normal(p);
                let area = crate::geom::area2(&p.corners.iter().map(|&i| m.verts[i as usize].map(|x| x as f64)).collect::<Vec<_>>()) / 2.0;
                assert!(n[1] < 0, "{} {n:?}", m.name);
                if area > 300.0 * 300.0 {
                    assert!(n[1] < -14000, "{} {n:?}", m.name);
                }
                up += 1;
            }
        }
        assert!(up > 400);
        // the road's centre line from its edges (no AI_LINE curve)
        let polys: Vec<crate::geom::Poly> = s.nodes.iter().filter(|n| n.role == Role::Road && n.name.ends_with("road")).flat_map(|n| crate::geom::node_world_polys(s.mesh(n.mesh.unwrap()).unwrap(), &n.matrix)).collect();
        let line = crate::derive::centre_line(&polys).unwrap();
        let len = crate::derive::length(&line) / crate::geom::UNITS_PER_METRE;
        assert!((900.0..1300.0).contains(&len), "{len} m");
    }

    #[test]
    fn eight_has_a_bridge() {
        let s = figure_eight();
        let polys: Vec<crate::geom::Poly> = s.nodes.iter().filter(|n| n.role == Role::Road).flat_map(|n| crate::geom::node_world_polys(s.mesh(n.mesh.unwrap()).unwrap(), &n.matrix)).collect();
        let cover = crate::border::Coverage::new(&polys);
        let (cells, least) = crate::border::stacked_cells(&polys, &cover);
        assert!(!cells.is_empty());
        // 8 m between the decks
        assert!((least / crate::geom::UNITS_PER_METRE - 8.0).abs() < 0.5, "{least}");
        // the centre line follows the road through the crossing on both levels
        let line = crate::derive::centre_line(&polys).unwrap();
        let len = crate::derive::length(&line) / crate::geom::UNITS_PER_METRE;
        assert!((1100.0..1500.0).contains(&len), "{len} m");
    }
}
