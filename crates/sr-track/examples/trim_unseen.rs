//! Leaves the faces nobody can see out of a track, as the 1997 tracks do with the backs of their houses:
//!   cargo run --release -p sr-track --example trim_unseen -- <in.srts> <out.srts> [least pixels]
//! The scene is drawn (faces by number, front sides, a depth buffer) from all over the road, at every height an eye can
//! have, all the way round; a scenery face that is never there is dropped. The road keeps all its faces (the car stands
//! on them), so do reflections in water and pictures that turn to the eye. A cut-out hides nothing. A mesh used in
//! several places gets one copy for each set of faces kept.
//! It also lists the objects whose back one can look at: a back is not drawn, one sees through it.
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use sr_track::geom::{Poly, UNITS_PER_METRE as M, cleanup, convex_pieces, det3, fan, to_game};
use sr_track::scene::{Mesh, Role, Scene, transform};

/// Metres between two places along the road, and across it.
const STEP: f64 = 3.0;
const ACROSS: [f64; 7] = [-10.5, -7.0, -3.5, 0.0, 3.5, 7.0, 10.5];
/// The eye above the road: low in a dip or a crash, behind the car, over a jump; and the replay's cameras (5 m).
const EYES: [f64; 3] = [0.9, 2.1, 3.4];
const HIGH: f64 = 5.0;
const FAR: f64 = 500.0;
const NEAR: f64 = 0.15;
/// A picture's side; it looks 90 degrees wide and high.
const N: usize = 512;

type P = [f64; 3];

struct Face {
    p: Vec<P>,
    /// The triangles the game draws of it (the converter's: a face may be bent, hollow, or have a corner in the middle of a side).
    t: Vec<[P; 3]>,
    cut: bool,
    keep: bool,
}

/// The most pixels of an object's back in one picture, from where, which way.
type Hole = (u32, P, usize);

struct Body {
    faces: std::ops::Range<usize>,
    mid: P,
    radius: f64,
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Draws a triangle (screen x, y, 1 / depth); `hit` gets each pixel that is nearer than what is there.
fn raster(t: &[P; 3], depth: &mut [f32], mut hit: impl FnMut(usize, &mut f32, f32)) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let lim = |v: f64| v.clamp(0.0, N as f64) as usize;
    let (x0, x1) = (lim((a[0].min(b[0]).min(c[0]) - 0.5).ceil()), lim((a[0].max(b[0]).max(c[0]) - 0.5).floor() + 1.0));
    let (y0, y1) = (lim((a[1].min(b[1]).min(c[1]) - 0.5).ceil()), lim((a[1].max(b[1]).max(c[1]) - 0.5).floor() + 1.0));
    for y in y0..y1 {
        let py = y as f64 + 0.5;
        for x in x0..x1 {
            let px = x as f64 + 0.5;
            let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
            let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let z = (w0 * a[2] + w1 * b[2] + w2 * c[2]) as f32;
                let i = y * N + x;
                let d = &mut depth[i];
                hit(i, d, z);
            }
        }
    }
}

struct Picture {
    depth: Vec<f32>,
    backs: Vec<(u32, [P; 3])>,
    ids: Vec<u32>,
    count: HashMap<u32, u32>,
}

fn look(eye: P, turn: usize, faces: &[Face], bodies: &[Body], pic: &mut Picture, seen: &[AtomicU32], holes: Option<&[Mutex<Hole>]>) {
    let (s, c) = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][turn];
    let (ahead, right): (P, P) = ([s, 0.0, c], [c, 0.0, -s]);
    pic.depth.fill(0.0);
    pic.ids.fill(u32::MAX);
    pic.count.clear();
    pic.backs.clear();
    let half = N as f64 / 2.0;
    let mut cut: Vec<(u32, [P; 3])> = Vec::new();
    for (bi, b) in bodies.iter().enumerate() {
        let d = sub(b.mid, eye);
        let (z, x, r) = (dot(d, ahead), dot(d, right), b.radius * 1.4143);
        if z < -b.radius || z > FAR + b.radius || x.abs() > z + r || d[1].abs() > z + r {
            continue;
        }
        for f in b.faces.clone() {
            for t in &faces[f].t {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let back = dot(n, sub(eye, t[0])) <= 0.0;
                if back && (holes.is_none() || faces[f].cut || faces[f].keep || z > 60.0) {
                    continue;
                }
                // into the picture's axes, cut at the near side
                let q = t.map(|v| { let d = sub(v, eye); [dot(d, right), d[1], dot(d, ahead)] });
                let mut k: Vec<P> = Vec::with_capacity(4);
                for i in 0..3 {
                    let (a, b) = (q[i], q[(i + 1) % 3]);
                    if a[2] >= NEAR {
                        k.push(a);
                    }
                    if (a[2] >= NEAR) != (b[2] >= NEAR) {
                        let t = (NEAR - a[2]) / (b[2] - a[2]);
                        k.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, NEAR]);
                    }
                }
                if k.len() < 3 || k.iter().all(|v| v[0] > v[2]) || k.iter().all(|v| v[0] < -v[2]) || k.iter().all(|v| v[1] > v[2]) || k.iter().all(|v| v[1] < -v[2]) {
                    continue;
                }
                let s: Vec<P> = k.iter().map(|v| [half + v[0] / v[2] * half, half - v[1] / v[2] * half, 1.0 / v[2]]).collect();
                for i in 1..s.len() - 1 {
                    let t = [s[0], s[i], s[i + 1]];
                    if back {
                        pic.backs.push((bi as u32, t));
                    } else if faces[f].cut {
                        cut.push((f as u32, t));
                    } else {
                        let ids = &mut pic.ids;
                        raster(&t, &mut pic.depth, |i, d, z| {
                            if z > *d {
                                *d = z;
                                ids[i] = f as u32;
                            }
                        });
                    }
                }
            }
        }
    }
    for &i in pic.ids.iter().filter(|&&i| i != u32::MAX) {
        *pic.count.entry(i).or_default() += 1;
    }
    for (f, t) in &cut {
        let mut n = 0;
        raster(t, &mut pic.depth, |_, d, z| n += (z >= *d * 0.9999) as u32);
        if n > 0 {
            *pic.count.entry(*f).or_default() += n;
        }
    }
    // where a back is nearer than everything that is drawn there
    let mut open: HashMap<u32, u32> = HashMap::new();
    for (b, t) in &pic.backs {
        let mut n = 0;
        raster(t, &mut pic.depth, |_, d, z| n += (z > *d * 1.01 + 1e-5) as u32);
        if n > 0 {
            *open.entry(*b).or_default() += n;
        }
    }
    for (b, n) in open {
        let mut h = holes.unwrap()[b as usize].lock().unwrap();
        if n > h.0 {
            *h = (n, eye, turn);
        }
    }
    for (&f, &n) in &pic.count {
        seen[f as usize].fetch_max(n, Relaxed);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let least: u32 = a.get(2).map_or(Ok(1), |v| v.parse())?;
    let mut scene = Scene::parse(&std::fs::read(&a[0])?)?;
    let cutout: Vec<bool> = scene.materials.iter().map(|m| m.props.get("kind").is_some_and(|k| k != "opaque")).collect();
    let (mut faces, mut bodies) = (Vec::new(), Vec::new());
    let mut nodes: Vec<(usize, usize)> = Vec::new(); // (node, body)
    for (i, n) in scene.nodes.iter().enumerate() {
        let Some(m) = n.mesh.and_then(|m| scene.mesh(m)).filter(|_| matches!(n.role, Role::Road | Role::Scenery)) else { continue };
        let keep = n.role == Role::Road || n.name.contains("|lag") || n.name.contains("reflex") || n.name.contains("sprite");
        // as the converter has them: in the game's space (here in metres), so that each face falls into the same triangles
        let pos: Vec<P> = m.positions.iter().map(|p| to_game(transform(&n.matrix, p.map(|v| v as f64))).map(|v| v / M)).collect();
        let from = faces.len();
        for (mat, r) in m.faces() {
            let mut p: Vec<P> = r.map(|c| pos[m.corner_pos[c] as usize]).collect();
            if det3(&n.matrix) > 0.0 {
                p.reverse();
            }
            let whole = cleanup(Poly { uv: vec![[0.0; 2]; p.len()], p: p.iter().map(|q| q.map(|v| v * M)).collect(), mat });
            let pieces = if whole.p.len() < 3 { Vec::new() } else { convex_pieces(whole).into_iter().flat_map(fan).collect() };
            let t = pieces.iter().flat_map(|q| (1..q.p.len() - 1).map(|i| [q.p[0], q.p[i], q.p[i + 1]].map(|v| v.map(|c| (c.round()) / M)))).collect();
            faces.push(Face { p, t, cut: cutout[mat as usize] || n.name.contains("reflex") || n.name.contains("sprite"), keep });
        }
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mid = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let radius = pos.iter().map(|&p| dot(sub(p, mid), sub(p, mid)).sqrt()).fold(0.0, f64::max);
        nodes.push((i, bodies.len()));
        bodies.push(Body { faces: from..faces.len(), mid, radius });
    }

    // the places: where there is road beside the line, about as high as the line
    let road: Vec<&Face> = nodes.iter().filter(|n| scene.nodes[n.0].role == Role::Road).flat_map(|n| &faces[bodies[n.1].faces.clone()]).collect();
    let ground = |x: f64, z: f64, y: f64| -> Option<f64> {
        road.iter()
            .filter_map(|f| {
                let p = &f.p;
                (1..p.len() - 1).find_map(|i| {
                    let (a, b, c) = (p[0], p[i], p[i + 1]);
                    let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
                    let w0 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
                    let w1 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
                    let w2 = 1.0 - w0 - w1;
                    (d.abs() > 1e-9 && w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0).then(|| w0 * a[1] + w1 * b[1] + w2 * c[1])
                })
            })
            .filter(|h| (h - y).abs() < 3.0)
            .min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))
    };
    let line: Vec<P> = scene.curves.iter().find(|c| c.role == Role::AiLine).ok_or("no AI_LINE")?.points.iter().map(|p| to_game(p.map(|v| v as f64)).map(|v| v / M)).collect();
    let (mut eyes, mut backs, mut gone) = (Vec::new(), Vec::new(), STEP); // (backs: the places that also look for backs)
    for i in 0..line.len() {
        let (p, q) = (line[i], line[(i + 1) % line.len()]);
        let d = sub(q, p);
        let l = (d[0] * d[0] + d[2] * d[2]).sqrt();
        gone += l;
        if gone < STEP || l < 1e-6 {
            continue;
        }
        gone = 0.0;
        for across in ACROSS {
            let (x, z) = (p[0] - d[2] / l * across, p[2] + d[0] / l * across);
            if let Some(y) = ground(x, z, p[1]) {
                eyes.extend(EYES.map(|h| [x, y + h, z]));
                backs.extend([false, across == 0.0 || across.abs() == 7.0, false]);
                if across.abs() > 6.0 || across == 0.0 {
                    eyes.push([x, y + HIGH, z]);
                    backs.push(false);
                }
            }
        }
    }

    let seen: Vec<AtomicU32> = (0..faces.len()).map(|_| AtomicU32::new(0)).collect();
    let holes: Vec<Mutex<Hole>> = bodies.iter().map(|_| Mutex::new((0, [0.0; 3], 0))).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(8, |n| n.get().saturating_sub(3).max(1)) {
            s.spawn(|| {
                let mut pic = Picture { depth: vec![0.0; N * N], ids: vec![0; N * N], backs: Vec::new(), count: HashMap::new() };
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    let Some(&eye) = eyes.get(i / 4) else { break };
                    look(eye, i % 4, &faces, &bodies, &mut pic, &seen, backs[i / 4].then_some(&holes[..]));
                }
            });
        }
    });
    let mut open: Vec<(Hole, usize)> = nodes.iter().map(|&(n, b)| (*holes[b].lock().unwrap(), n)).filter(|h| h.0.0 > 60).collect();
    open.sort_by_key(|h| std::cmp::Reverse(h.0.0));
    println!("HOLES {} objects whose back is seen", open.len());
    let start = line[0];
    let mut along = vec![0.0];
    for w in line.windows(2) {
        along.push(along.last().unwrap() + dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt());
    }
    let _ = start;
    for ((n, eye, turn), node) in open.iter().take(60) {
        let i = (0..line.len()).min_by(|&a, &b| dot(sub(line[a], *eye), sub(line[a], *eye)).total_cmp(&dot(sub(line[b], *eye), sub(line[b], *eye)))).unwrap();
        println!("  {n:6} pixels from {:4.0} m, {:.1} m up, looking {}: {}", along[i], eye[1] - line[i][1], ["+z", "+x", "-z", "-x"][*turn], scene.nodes[*node].name);
    }
    let tris = |f: &Face| f.p.len() - 2;
    let all: usize = faces.iter().map(tris).sum();
    for k in [1, 2, 4, 8, 16, 32] {
        let t: usize = faces.iter().zip(&seen).filter(|(f, s)| f.keep || s.load(Relaxed) >= k).map(|(f, _)| tris(f)).sum();
        println!("at least {k} pixels: {t} of {all} triangles");
    }

    // the meshes without them
    let mut copies: HashMap<(u32, Vec<bool>), Option<u32>> = HashMap::new();
    let mut drop = vec![false; scene.nodes.len()];
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut by: std::collections::BTreeMap<String, [usize; 2]> = Default::default();
    for &(i, b) in &nodes {
        let r = bodies[b].faces.clone();
        let mask: Vec<bool> = r.clone().map(|f| faces[f].keep || seen[f].load(Relaxed) >= least).collect();
        let e = by.entry(scene.nodes[i].name.split('/').next().unwrap_or("").to_string()).or_default();
        e[0] += r.clone().map(|f| tris(&faces[f])).sum::<usize>();
        e[1] += r.zip(&mask).filter(|m| *m.1).map(|m| tris(&faces[m.0])).sum::<usize>();
        let id = scene.nodes[i].mesh.unwrap();
        let new = *copies.entry((id, mask.clone())).or_insert_with(|| {
            mask.contains(&true).then(|| {
                let m = scene.mesh(id).unwrap();
                let mut c = Mesh { id: meshes.len() as u32, name: m.name.clone(), ..Default::default() };
                let (mut vp, mut vt) = (HashMap::new(), HashMap::new());
                let mut at = 0;
                for (k, &n) in m.face_sizes.iter().enumerate() {
                    let corners = at..at + n as usize;
                    at += n as usize;
                    if !mask[k] {
                        continue;
                    }
                    c.face_sizes.push(n);
                    c.face_material.push(m.face_material[k]);
                    for j in corners {
                        let (p, t) = (m.corner_pos[j], m.corner_uv[j]);
                        c.corner_pos.push(*vp.entry(p).or_insert_with(|| { c.positions.push(m.positions[p as usize]); c.positions.len() as u32 - 1 }));
                        c.corner_uv.push(if t == sr_track::scene::NO_UV { t } else { *vt.entry(t).or_insert_with(|| { c.uvs.push(m.uvs[t as usize]); c.uvs.len() as u32 - 1 }) });
                    }
                }
                meshes.push(c);
                meshes.len() as u32 - 1
            })
        });
        match new {
            Some(m) => scene.nodes[i].mesh = Some(m),
            None => drop[i] = true,
        }
    }
    // the other nodes' meshes (the sky)
    for i in 0..scene.nodes.len() {
        if !nodes.iter().any(|n| n.0 == i) && let Some(m) = scene.nodes[i].mesh.and_then(|m| scene.mesh(m)) {
            let m = Mesh { id: meshes.len() as u32, ..m.clone() };
            scene.nodes[i].mesh = Some(m.id);
            meshes.push(m);
        }
    }
    for (k, e) in &by {
        println!("{k}: {} of {} triangles kept", e[1], e[0]);
    }
    println!("TRIM {} places, {} meshes instead of {}, {} objects gone", eyes.len(), meshes.len(), scene.meshes.len(), drop.iter().filter(|d| **d).count());
    let mut i = 0;
    scene.nodes.retain(|_| { i += 1; !drop[i - 1] });
    scene.meshes = meshes;
    let out = scene.to_bytes();
    Scene::parse(&out)?;
    std::fs::write(&a[1], out)?;
    Ok(())
}
