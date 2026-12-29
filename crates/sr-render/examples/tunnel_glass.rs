//! The cars' windows at a track's tunnel, drawn to a picture without the game or a window
//! (`docs/06-track-editor.md`, "Tunnels"): outside, at the mouth, inside; by day and by night;
//! a second car ahead, and the same two in the rear-view mirror's view.
//!
//! The windows are the port's own work from end to end: the tunnel and the reflection maps
//! from the built track's files, the pictures and their speed from `sr_runtime::tunnels`, the
//! game's reflection formula and the edge at the mouth from the native renderer's shader (on
//! WARP, the software device). Around them, plainly: the track from its scene file, and the
//! cars' models from the user's game (nothing of the game is kept). Not shown: the game's own
//! placing of cars and camera, shadows, smoke, fog; the night is the day's scenery darkened.
//!
//!     srtool track build track.srts <game> <built> 3 3
//!     cargo run --release -p sr-render --example tunnel_glass -- track.srts <built> <game> out.png [strip]
//!
//! `strip`: one car every two metres inside instead (the lamps pass over its windows).

use std::path::Path;

use sr_runtime::tunnels;
use sr_scene::*;
use sr_track::geom::{UNITS_PER_METRE as M, node_world_polys};
use sr_track::scene::Role;
use sr_track::tunnels::Tunnels;
use sr_track::{border, derive, reflection, texture, world};

#[path = "shared/mod.rs"]
mod shared;
use shared::{PANEL, Res, indexed, render};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}

// ---- the game's files ----

fn archive(bytes: &[u8], names: &[&str]) -> Res<Vec<Vec<u8>>> {
    let arc = sr_disc::dat::Archive::parse(bytes)?;
    names.iter().map(|n| Ok(arc.read(arc.find(n).ok_or_else(|| format!("no {n}"))?)?)).collect()
}

fn i16_at(b: &[u8], o: usize) -> i32 {
    i16::from_le_bytes([b[o], b[o + 1]]) as i32
}
fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// Builds the scene's lists.
#[derive(Default)]
struct Build {
    scene: SceneData,
}

impl Build {
    fn material(&mut self, t: TextureData, keyed: bool) -> u32 {
        let key = match &t.format {
            TexFormat::Indexed8 { palette } => palette[0],
            _ => 0,
        };
        self.scene.textures.push(t);
        let i = self.scene.textures.len() as u32 - 1;
        self.scene.materials.push(Material { bilinear: true, cull: Cull::CounterClockwise, ..if keyed { Material::chroma_key(i, key) } else { Material::opaque(i) } });
        self.scene.materials.len() as u32 - 1
    }

    /// Triangle fans grouped by material.
    fn mesh(&mut self, mut faces: Vec<(u32, Vec<Vertex>)>) -> u32 {
        faces.sort_by_key(|f| f.0);
        let mut m = Mesh::default();
        for (mat, v) in faces {
            let (base, from) = (m.vertices.len() as u32, m.indices.len() as u32);
            for k in 1..v.len() as u32 - 1 {
                m.indices.extend([base, base + k, base + k + 1]);
            }
            m.vertices.extend(v);
            let to = m.indices.len() as u32;
            match m.ranges.last_mut().filter(|r| r.material == mat) {
                Some(r) => r.indices.end = to,
                None => m.ranges.push(MeshRange { material: mat, indices: from..to }),
            }
        }
        self.scene.meshes.push(m);
        self.scene.meshes.len() as u32 - 1
    }

    /// A car's parts (docs/re/track/gfx.md, "Model header"): meshes and where each sits;
    /// its windows take the material `glass`. Also the height of its lowest point.
    fn car(&mut self, game: &[u8], name: &str, glass: u32) -> Res<(Vec<(u32, [f64; 3])>, f64)> {
        let f = archive(game, &[&format!("{name}.3DX"), &format!("{name}.MLB"), &format!("{name}.HIC")])?;
        let (d, mlb, hic) = (&f[0], &f[1], &f[2]);
        let mut mats: std::collections::HashMap<usize, Option<u32>> = Default::default();
        let mut parts = Vec::new();
        let mut low = f64::MAX;
        for slot in 0..i32_at(d, 0x14) as usize {
            let part = i32_at(d, 0x18 + 4 * slot) as usize;
            if part == 0 {
                continue;
            }
            let place = i32_at(d, part + 0xc) as usize;
            let at = [0, 4, 8].map(|k| i32_at(d, place + 0x10 + k) as f64);
            let (verts, normals, uvs) = (i32_at(d, part + 0x1c) as usize, i32_at(d, part + 0x20), i32_at(d, part + 0x24));
            let order = part + i32_at(d, part + 0x28) as usize;
            let mut faces = Vec::new();
            // every polygon of the 16 orders once (an order may leave out what it cannot see)
            let mut seen = std::collections::BTreeSet::new();
            for k in 0..16 {
                let mut o = if k == 0 { order } else { (part as i32 + i32_at(d, part + 0x28 + 4 * k)) as usize };
                while i16_at(d, o) > 0 {
                    seen.insert(part + i16_at(d, o) as usize);
                    o += 2;
                }
            }
            for p in seen {
                let e = i16_at(d, p + 4) as usize;
                let kind = i32_at(mlb, e) as u32;
                let mat = *mats.entry(e).or_insert_with(|| match kind {
                    0x10 | 0x40 => {
                        let (w, h, pal) = (i32_at(mlb, e + 8) as usize, i32_at(mlb, e + 12) as usize, 8 + i32_at(mlb, e + 16) as usize);
                        let at = i32_at(mlb, i32_at(mlb, e + 4) as usize + 8) as usize;
                        let t = texture::Indexed {
                            width: w as u32,
                            height: h as u32,
                            frames: 1,
                            indices: (0..h).flat_map(|y| mlb[at + 256 * y..][..w].to_vec()).collect(),
                            palette: std::array::from_fn(|i| i16_at(hic, pal + 2 * i) as u16),
                            keyed: kind == 0x40,
                        };
                        Some(self.material(indexed(&t, 0), kind == 0x40))
                    }
                    0xa0 => Some(glass),
                    // shadows, lamps' glow
                    _ => None,
                });
                let Some(mat) = mat else { continue };
                let v = (0..i16_at(d, p + 6) as usize)
                    .map(|j| {
                        let off = i16_at(d, p + 8 + 2 * j) as usize;
                        let pos: [f32; 3] = std::array::from_fn(|k| i16_at(d, verts + off + 2 * k) as f32);
                        low = low.min(pos[1] as f64 + at[1]);
                        let normal = if normals > 0 { std::array::from_fn(|k| f32::from_bits(i32_at(d, normals as usize + 4 + 2 * off + 4 * k) as u32)) } else { [0.0; 3] };
                        let uv = if uvs > 0 { std::array::from_fn(|k| i16_at(d, uvs as usize + off + 2 * k) as f32 / 256.0) } else { [0.0; 2] };
                        Vertex { pos, normal, uv, color: [255; 4] }
                    })
                    .collect();
                faces.push((mat, v));
            }
            if !faces.is_empty() {
                parts.push((self.mesh(faces), at));
            }
        }
        Ok((parts, low))
    }
}

// ---- the road ----

/// The road's centre line every metre from 60 m before the tunnel's first mouth.
struct Way {
    pts: Vec<[f64; 3]>,
}

impl Way {
    fn new(scene: &sr_track::scene::Scene, t: &Tunnels) -> Res<Way> {
        let polys: Vec<_> = scene.nodes.iter().filter(|n| n.role == Role::Road).filter_map(|n| Some(node_world_polys(scene.mesh(n.mesh?)?, &n.matrix))).flatten().collect();
        let curve = scene.curves.iter().find(|c| c.role == Role::AiLine).ok_or("the scene has no AI_LINE")?;
        let flat: Vec<[f64; 2]> = curve.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect();
        let line = derive::resample(&flat, M);
        let ys = border::line_heights(&line, &border::Coverage::new(&polys));
        let mouth = t.0.first().ok_or("the built track has no tunnel")?.path[0].map(|v| v as f64);
        let d = |i: usize| (line[i][0] - mouth[0]).hypot(line[i][1] - mouth[2]);
        let at = (0..line.len()).min_by(|&a, &b| d(a).total_cmp(&d(b))).unwrap();
        let n = line.len();
        Ok(Way { pts: (0..n).map(|i| (at + n - 60 + i) % n).map(|i| [line[i][0], ys[i], line[i][1]]).collect() })
    }

    /// A place `s` metres after the mouth: the point, and the directions along the road and
    /// up from it.
    fn at(&self, s: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let p = |s: f64| {
            let i = (s + 60.0).clamp(0.0, 400.0);
            let (a, b) = (self.pts[i as usize], self.pts[i as usize + 1]);
            add(a, add(b, a, -1.0), i.fract())
        };
        let f = unit(add(p(s + 2.0), p(s - 2.0), -1.0));
        let up = unit(add([0.0, 1.0, 0.0], f, -f[1]));
        (p(s), f, up)
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    sr_track::geom::cross(a, b)
}

/// What a panel shows.
#[derive(Clone, Copy)]
struct Shot {
    /// The near car's middle, metres after the mouth; the one ahead is this much farther.
    s: f64,
    ahead: f64,
    night: bool,
    mirror: bool,
    /// Camera from the near car: metres back, up, to the right; and how far it zooms in.
    cam: [f64; 3],
    zoom: f32,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, built, game, out, rest @ ..] = &args[..] else { return Err("usage: tunnel_glass <track.srts> <built dir> <game.cue> <out.png> [strip]".into()) };
    let scene = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let built = Path::new(built).join("GFX");
    let disc = sr_disc::Disc::open(game)?;
    let fs = disc.filesystem()?;
    let file = |n: &str| -> Res<Vec<u8>> { Ok(fs.read_file(&fs.lookup(n)?.ok_or("not on the disc")?)?) };
    let map = std::fs::read(built.join("MAP32.DAT"))?;
    let tunnels = Tunnels::parse(&archive(&map, &["MAP3TUN.SR"])?[0])?;
    let way = Way::new(&scene, &tunnels)?;

    let strip = rest.first().is_some_and(|v| v == "strip");
    let near = [5.2, 2.0, 0.9];
    let shots: Vec<Shot> = if strip {
        (0..8).map(|i| Shot { s: 60.0 + 2.0 * i as f64, ahead: 14.0, night: false, mirror: false, cam: near, zoom: 900.0 }).collect()
    } else {
        [false, true].into_iter().flat_map(|night| [-12.0, 0.0, 1.5, 60.0].map(|s| Shot { s, ahead: 8.0, night, mirror: false, cam: near, zoom: 620.0 })).chain([-8.0, 60.0].map(|s| Shot { s, ahead: 6.0, night: s > 0.0, mirror: true, cam: [-5.5, 1.6, 1.2], zoom: 620.0 })).collect()
    };
    let mut panels = Vec::new();
    for night in [false, true] {
        let mut b = Build::default();
        // the glass first: the built track's reflection maps
        let f = archive(&std::fs::read(built.join(format!("ENVP3{}2.DAT", night as u8)))?, &["ENV.MLB", "ENV.HIC"])?;
        for i in 0..2 {
            let pixels = reflection::frame(&f[0], &f[1], i).ok_or("the built track has no tunnel reflection")?;
            b.scene.textures.push(TextureData { width: 128, height: 128, format: TexFormat::Rgba8, pixels, mipmaps: Mipmaps::None });
        }
        b.scene.texture_frames = vec![0, 1];
        b.scene.materials.push(Material {
            anim: Some(TexAnim { first: 0, count: 2, source: AnimSource::Env }),
            texgen: TexGen::Reflection { scale: [1.0; 2], offset: [0.0; 2] },
            wrap: [Wrap::Repeat; 2],
            bilinear: true,
            ..Material::opaque(0)
        });
        // the track around the tunnel
        let dark = |px: &[u8]| -> Vec<u8> { if night { px.chunks_exact(4).flat_map(|p| [(p[0] as f32 * 0.35) as u8, (p[1] as f32 * 0.37) as u8, (p[2] as f32 * 0.45) as u8, p[3]]).collect() } else { px.to_vec() } };
        let origin = way.at(0.0).0;
        let mats: Vec<u32> = (0..scene.materials.len())
            .map(|i| {
                let m = &scene.materials[i];
                let form = texture::Form { max: 256, ..world::texture_form(&scene, i) };
                let t = match scene.texture(m.texture) {
                    Some(t) => texture::convert(&dark(&t.rgba), t.width, t.height, form),
                    None => texture::quantize(&dark(&m.colour.repeat(64)), 8, 8, false),
                };
                b.material(indexed(&t, 0), form.keyed)
            })
            .collect();
        let mut faces = Vec::new();
        for n in scene.nodes.iter().filter(|n| matches!(n.role, Role::Road | Role::Scenery | Role::None)) {
            let Some(mesh) = n.mesh.and_then(|id| scene.mesh(id)) else { continue };
            for p in node_world_polys(mesh, &n.matrix) {
                if p.p.iter().any(|q| (q[0] - origin[0]).hypot(q[2] - origin[2]) < 260.0 * M) {
                    let v = p.p.iter().zip(&p.uv).map(|(q, uv)| Vertex { pos: std::array::from_fn(|k| (q[k] - origin[k]) as f32), uv: uv.map(|v| v as f32), normal: [0.0; 3], color: [255; 4] }).collect();
                    faces.push((mats[p.mat as usize], v));
                }
            }
        }
        let world = b.mesh(faces);
        b.scene.statics.push(Instance::new(world, Transform::at(origin)));
        let cars = file(&format!("GFX\\CARS1{}2.DAT", night as u8))?;
        let models = [b.car(&cars, "AUTO1", 0)?, b.car(&cars, "AUTO3", 0)?];
        for (i, shot) in shots.iter().enumerate().filter(|s| s.1.night == night) {
            panels.push((i, draw(&b.scene, &models, &way, &tunnels, shot)?));
        }
    }
    panels.sort_by_key(|p| p.0);
    let cols = if strip { 4 } else { 4u32.min(panels.len() as u32) };
    let rows = (panels.len() as u32).div_ceil(cols);
    let (w, h) = (cols * PANEL.0, rows * PANEL.1);
    let mut px = vec![0xff00_0000u32; (w * h) as usize];
    for (i, p) in &panels {
        let (x0, y0) = (*i as u32 % cols * PANEL.0, *i as u32 / cols * PANEL.1);
        for y in 0..PANEL.1 {
            for x in 0..PANEL.0 - 4 {
                px[((y0 + y) * w + x0 + x) as usize] = p[(y * PANEL.0 + x) as usize];
            }
        }
    }
    std::fs::write(out, sr_render::png::encode(w, h, &px))?;
    println!("{out}: {} pictures of {} x {}", panels.len(), PANEL.0, PANEL.1);
    Ok(())
}

/// One panel: both cars where they are, their windows by `sr_runtime::tunnels`.
fn draw(scene: &SceneData, models: &[(Vec<(u32, [f64; 3])>, f64); 2], way: &Way, t: &Tunnels, shot: &Shot) -> Res<Vec<u32>> {
    // the camera: from the near car towards the windows
    let (p, f, up) = way.at(shot.s);
    // the game's world is left-handed (x is Maya's -x)
    let right = cross(up, f);
    let off = |back: f64, u: f64, r: f64| add(add(add(p, f, -back * M), up, u * M), right, r * M);
    let eye = off(shot.cam[0], shot.cam[1], shot.cam[2]);
    let aim = off(shot.cam[0].signum() * -0.9, 1.0, 0.0);
    let fwd = unit(add(aim, eye, -1.0));
    let side = unit(cross(up, fwd));
    let down = cross(side, fwd);
    let axes = [side, down, fwd];
    let camera = Camera {
        pos: eye,
        rot: std::array::from_fn(|i| axes[i / 3][i % 3] as f32),
        proj: Projection { center: [320.0, 200.0], scale: [shot.zoom; 2], near: 16.0, far: 100_000.0 },
    };
    let mut frame = FrameData::default();
    for (k, (parts, low)) in models.iter().enumerate() {
        let s = shot.s + k as f64 * shot.ahead;
        // drive there: the picture slides over the glass at the speed of each place, as the
        // game does it once per step (one step = half a metre here), seen by a camera that
        // follows along the road; view axes x left, z back
        let mut acc = [0.0f64; 2];
        let mut q = -55.0;
        while q < s {
            let (a, b) = (way.at(q).0, way.at(q + 0.5).0);
            let d = add(b, a, -1.0);
            let (_, f, up) = way.at(q - 5.0);
            let rate = tunnels::rate(&tunnels::mix(t, b), b) as f64;
            acc = [acc[0] - rate * dot(d, cross(up, f)), acc[1] - rate * dot(d, f)];
            q += 0.5;
        }
        let (p, f, up) = way.at(s);
        let left = cross(f, up);
        let lane = [0.0, -1.4][k] * M;
        let pos = add(add(p, left, lane), up, -low);
        // a car's model: x to its left, y up, z to its rear
        let cols = [left, up, f.map(|v| -v)];
        let basis: [f32; 9] = std::array::from_fn(|i| cols[i % 3][i / 3] as f32);
        for &(mesh, at) in parts {
            let place = Transform { basis, origin: pos };
            let origin = place.apply(at.map(|v| v as f32));
            frame.dynamics.push(Instance { mesh, transform: Transform { basis, origin }, phase: 0, scroll: acc.map(|v| v.rem_euclid(256.0) as f32) });
            frame.dynamic_env.push(tunnels::mix(t, pos));
        }
    }
    let clear = if shot.night { [14, 24, 44, 255] } else { [96, 150, 220, 255] };
    frame.views.push(View { camera, viewport: [0.0, 0.0, 640.0, 400.0], mirror: shot.mirror, clear: Some(clear), fog: None, sky: None });
    render(scene, &frame)
}
