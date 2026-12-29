//! Drives round a new track, turns all the way round every few metres and looks for holes: what shows the background
//! although it should not, painted magenta.
//!
//!     cargo run --release -p sr-render --example gaps -- track.srts <out dir> [step=2] [places: from-to,every | m[,across[,up]]] ...
//!
//! The scene is what the converter makes of it (its models in whole game units, its textures with their holes), drawn from
//! the front side only like the game does. A pixel without anything is a hole when it lies below the horizon, or when
//! something stands above it in the same column. `holes.txt` lists them by what lies above and below, with the metres where
//! they show. With places, panoramas (the whole turn, 35 degrees up to 40 down) are written to `<out dir>/pano_*.png`:
//! open sky light blue, holes magenta. With `full=<whole.srts>` it lists instead what that scene shows and this one lacks
//! (after `trim_unseen`).
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use sr_track::geom::{UNITS_PER_METRE as M, node_world_polys};
use sr_track::scene::Role;
use sr_track::world::{self, Kind, List};
use sr_track::{border, derive, texture};

type P = [f64; 3];
/// A picture's side; it looks 90 degrees wide and high.
const N: usize = 512;
const NEAR: f64 = 0.10 * M;
const FAR: f64 = 600.0 * M;
const NONE: u32 = u32::MAX;

struct Tri {
    p: [P; 3],
    t: [[f64; 2]; 3],
    mat: u32,
}

struct Body {
    tris: std::ops::Range<usize>,
    mid: P,
    r: f64,
}

struct Tex {
    w: usize,
    h: usize,
    idx: Vec<u8>,
    rgb: Vec<[u8; 3]>,
    cut: bool,
}

struct Pic {
    z: Vec<f32>,
    body: Vec<u32>,
    col: Vec<[u8; 3]>,
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn axes(turn: usize) -> (P, P) {
    let (s, c) = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][turn];
    ([s, 0.0, c], [c, 0.0, -s])
}

fn look(eye: P, turn: usize, tris: &[Tri], bodies: &[Body], tex: &[Tex], pic: &mut Pic) {
    let (ahead, right) = axes(turn);
    pic.z.fill(0.0);
    pic.body.fill(NONE);
    let half = N as f64 / 2.0;
    for (bi, b) in bodies.iter().enumerate() {
        let d = sub(b.mid, eye);
        let (z, x, r) = (dot(d, ahead), dot(d, right), b.r * 1.4143);
        if z < -b.r || z > FAR + b.r || x.abs() > z + r || d[1].abs() > z + r {
            continue;
        }
        for t in &tris[b.tris.clone()] {
            if dot(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])), sub(eye, t.p[0])) <= 0.0 {
                continue;
            }
            let q: [[f64; 5]; 3] = std::array::from_fn(|i| {
                let d = sub(t.p[i], eye);
                [dot(d, right), d[1], dot(d, ahead), t.t[i][0], t.t[i][1]]
            });
            let mut k: Vec<[f64; 5]> = Vec::with_capacity(4);
            for i in 0..3 {
                let (a, b) = (q[i], q[(i + 1) % 3]);
                if a[2] >= NEAR {
                    k.push(a);
                }
                if (a[2] >= NEAR) != (b[2] >= NEAR) {
                    let u = (NEAR - a[2]) / (b[2] - a[2]);
                    k.push(std::array::from_fn(|j| a[j] + (b[j] - a[j]) * u));
                }
            }
            if k.len() < 3 || k.iter().all(|v| v[0] > v[2]) || k.iter().all(|v| v[0] < -v[2]) || k.iter().all(|v| v[1] > v[2]) || k.iter().all(|v| v[1] < -v[2]) {
                continue;
            }
            // screen x, y, 1 / depth, u / depth, v / depth
            let s: Vec<[f64; 5]> = k.iter().map(|v| [half + v[0] / v[2] * half, half - v[1] / v[2] * half, 1.0 / v[2], v[3] / v[2], v[4] / v[2]]).collect();
            let tx = &tex[t.mat as usize];
            for i in 1..s.len() - 1 {
                let (a, b, c) = (s[0], s[i], s[i + 1]);
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                if area.abs() < 1e-9 {
                    continue;
                }
                let lim = |v: f64| v.clamp(0.0, N as f64) as usize;
                let span = |j: usize| (lim((a[j].min(b[j]).min(c[j]) - 0.5).ceil()), lim((a[j].max(b[j]).max(c[j]) - 0.5).floor() + 1.0));
                let ((x0, x1), (y0, y1)) = (span(0), span(1));
                for y in y0..y1 {
                    let py = y as f64 + 0.5;
                    for x in x0..x1 {
                        let px = x as f64 + 0.5;
                        let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                        let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                        let at = y * N + x;
                        if z as f32 <= pic.z[at] {
                            continue;
                        }
                        let (u, v) = ((w0 * a[3] + w1 * b[3] + w2 * c[3]) / z / 256.0, (w0 * a[4] + w1 * b[4] + w2 * c[4]) / z / 256.0);
                        let (iu, iv) = (((u.rem_euclid(1.0)) * tx.w as f64) as usize % tx.w, ((v.rem_euclid(1.0)) * tx.h as f64) as usize % tx.h);
                        let ix = tx.idx[iv * tx.w + iu] as usize;
                        if tx.cut && ix == 0 {
                            continue;
                        }
                        pic.z[at] = z as f32;
                        pic.body[at] = bi as u32;
                        pic.col[at] = tx.rgb[ix];
                    }
                }
            }
        }
    }
}

/// For each pixel without anything: what lies above it and below it in its column (NONE: nothing), if it is a hole.
fn holes(pic: &Pic, mut hit: impl FnMut(usize, usize, u32, u32)) {
    for x in 0..N {
        let mut above = NONE;
        let mut y = 0;
        while y < N {
            let b = pic.body[y * N + x];
            if b != NONE {
                above = b;
                y += 1;
                continue;
            }
            let from = y;
            while y < N && pic.body[y * N + x] == NONE {
                y += 1;
            }
            let below = if y < N { pic.body[y * N + x] } else { NONE };
            for k in from..y {
                if above != NONE || k > N / 2 + 1 {
                    hit(x, k, above, below);
                }
            }
        }
    }
}

struct Scenery {
    tris: Vec<Tri>,
    bodies: Vec<Body>,
    tex: Vec<Tex>,
    names: Vec<String>,
}

fn load(track: &sr_track::scene::Scene) -> Scenery {
    let w = world::Builder::new(track, &mut Default::default()).build();
    let tex: Vec<Tex> = w.materials.iter().map(|m| {
        let t = &w.textures[m.texture];
        Tex { w: t.width as usize, h: t.height as usize, idx: t.indices.clone(), rgb: t.palette.iter().map(|&c| texture::rgb888(c)).collect(), cut: m.kind == Kind::Cutout }
    }).collect();
    let (mut tris, mut bodies, mut names) = (Vec::new(), Vec::new(), Vec::new());
    for o in &w.objects {
        let m = &w.models[o.model];
        // pictures that turn to the eye and reflections in water never close anything
        if ["|lag", "reflex", "sprite"].iter().any(|k| m.name.contains(k)) {
            continue;
        }
        let (sn, c) = (o.heading as f64 * TAU / world::TURN).sin_cos();
        let pos: Vec<P> = m.verts.iter().map(|v| {
            let v = v.map(|c| c as f64);
            [c * v[0] - sn * v[2] + o.pos[0] as f64, v[1] + o.pos[1] as f64, sn * v[0] + c * v[2] + o.pos[2] as f64]
        }).collect();
        let from = tris.len();
        for p in &m.polys {
            for k in 1..p.corners.len() - 1 {
                let c = [p.corners[0], p.corners[k], p.corners[k + 1]].map(|i| i as usize);
                tris.push(Tri { p: c.map(|i| pos[i]), t: c.map(|i| m.uvs[i].map(|v| v as f64)), mat: p.material as u32 });
            }
        }
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mid = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        bodies.push(Body { tris: from..tris.len(), mid, r: pos.iter().map(|&p| dot(sub(p, mid), sub(p, mid)).sqrt()).fold(0.0, f64::max) });
        names.push(if o.list == List::Track { format!("ROAD {}", m.name) } else { m.name.clone() });
    }
    Scenery { tris, bodies, tex, names }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [scene, out, rest @ ..] = &a[..] else { return Err("usage: gaps <track.srts> <out dir> [step=2] [places] ...".into()) };
    std::fs::create_dir_all(out)?;
    let track = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let Scenery { tris, bodies, tex, names } = load(&track);

    let road: Vec<_> = track.nodes.iter().filter(|n| n.role == Role::Road).filter_map(|n| Some(node_world_polys(track.mesh(n.mesh?)?, &n.matrix))).flatten().collect();
    let curve = track.curves.iter().find(|c| c.role == Role::AiLine).ok_or("the scene has no AI_LINE")?;
    let flat: Vec<[f64; 2]> = curve.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect();
    let line = derive::resample(&flat, M);
    let cover = border::Coverage::new(&road);
    let ys = border::line_heights(&line, &cover);
    // metres along, across (right), above the road
    let place = |s: f64, across: f64, up: f64| -> Option<(P, f64)> {
        let i = (s.round() as i64).rem_euclid(line.len() as i64) as usize;
        let (p, q) = (line[i], line[(i + 4) % line.len()]);
        let a = (q[0] - p[0]).atan2(q[1] - p[1]);
        let x = [p[0] - a.cos() * across * M, p[1] + a.sin() * across * M];
        let y = cover.heights(x).into_iter().filter(|h| (h - ys[i]).abs() < 3.0 * M).min_by(|a, b| (a - ys[i]).abs().total_cmp(&(b - ys[i]).abs()))?;
        Some(([x[0], y + up * M, x[1]], a))
    };
    let new = || Pic { z: vec![0.0; N * N], body: vec![NONE; N * N], col: vec![[0; 3]; N * N] };
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get().saturating_sub(3).max(1));

    let mut step = 2.0;
    let mut full = None;
    let mut panos: Vec<(f64, f64, f64)> = Vec::new();
    for r in rest {
        if let Some(v) = r.strip_prefix("step=") {
            step = v.parse()?;
        } else if let Some(v) = r.strip_prefix("full=") {
            full = Some(load(&sr_track::scene::Scene::parse(&std::fs::read(v)?)?));
        } else if let Some((from, v)) = r.split_once('-').filter(|v| !v.0.is_empty() && !v.0.contains(',')) {
            let v: Vec<f64> = v.split(',').map(|n| n.parse()).collect::<Result<_, _>>()?;
            let (mut s, every) = (from.parse::<f64>()?, v.get(1).copied().unwrap_or(10.0));
            while s <= v[0] {
                panos.push((s, v.get(2).copied().unwrap_or(0.0), v.get(3).copied().unwrap_or(1.95)));
                s += every;
            }
        } else {
            let v: Vec<f64> = r.split(',').map(|n| n.parse()).collect::<Result<_, _>>()?;
            panos.push((v[0], v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(1.95)));
        }
    }
    if !panos.is_empty() {
        const W: usize = 1600;
        const H: usize = 340;
        let next = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    loop {
                        let Some(&(s, across, up)) = panos.get(next.fetch_add(1, Relaxed)) else { break };
                        let Some((eye, a)) = place(s, across, up) else { continue };
                        let pics: Vec<Pic> = (0..4).map(|t| { let mut p = new(); look(eye, t, &tris, &bodies, &tex, &mut p); p }).collect();
                        let hole: Vec<Vec<bool>> = pics.iter().map(|p| { let mut h = vec![false; N * N]; holes(p, |x, y, _, _| h[y * N + x] = true); h }).collect();
                        let mut px = vec![0xff00_0000u32; W * H];
                        for y in 0..H {
                            let e = (35.0 - 75.0 * (y as f64 + 0.5) / H as f64).to_radians();
                            for x in 0..W {
                                // the middle of the picture looks ahead; the game's x runs the other way
                                let h = a - (W as f64 / 2.0 - x as f64 - 0.5) / W as f64 * TAU;
                                let t = ((h / FRAC_PI_2).round() as i64).rem_euclid(4) as usize;
                                let d = h - (h / FRAC_PI_2).round() * FRAC_PI_2;
                                let (u, v) = (d.tan(), e.tan() / d.cos());
                                let (ix, iy) = (((u + 1.0) / 2.0 * N as f64) as usize, ((1.0 - v) / 2.0 * N as f64) as usize);
                                if ix >= N || iy >= N {
                                    continue;
                                }
                                let i = iy * N + ix;
                                let c = if pics[t].body[i] != NONE { pics[t].col[i] } else if hole[t][i] && e < 0.0 { [255, 0, 255] } else if hole[t][i] { [214, 160, 236] } else { [176, 208, 236] };
                                px[y * W + x] = 0xff00_0000 | (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32;
                            }
                        }
                        let name = format!("{out}/pano_{:04}{}.png", s.round() as i64, if across == 0.0 { String::new() } else { format!("_{across:+.0}") });
                        std::fs::write(name, sr_render::png::encode(W as u32, H as u32, &px)).unwrap();
                    }
                });
            }
        });
        println!("{} panoramas", panos.len());
        return Ok(());
    }

    // the whole lap
    let mut places = Vec::new();
    let mut s = 0.0;
    while s < line.len() as f64 {
        for across in [-6.0, 0.0, 6.0] {
            places.extend(place(s, across, 1.95).map(|p| (s, across, p.0)));
        }
        s += step;
    }
    if let Some(full) = full {
        // what the whole scene has where this one shows the background: (object) -> (pixels, most at once, where)
        let all: Mutex<HashMap<u32, (u64, u32, f64, f64)>> = Mutex::new(HashMap::new());
        let next = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    let (mut pic, mut had) = (new(), new());
                    loop {
                        let Some(&(s, across, eye)) = places.get(next.fetch_add(1, Relaxed)) else { break };
                        for t in 0..4 {
                            look(eye, t, &tris, &bodies, &tex, &mut pic);
                            look(eye, t, &full.tris, &full.bodies, &full.tex, &mut had);
                            let mut n: HashMap<u32, u32> = HashMap::new();
                            // (a face left out shows what is behind it, or nothing)
                            for i in 0..N * N {
                                if had.body[i] != NONE && had.z[i] > pic.z[i] * 1.01 {
                                    *n.entry(had.body[i]).or_default() += 1;
                                }
                            }
                            let mut all = all.lock().unwrap();
                            for (b, n) in n {
                                let e = all.entry(b).or_insert((0, 0, 0.0, 0.0));
                                e.0 += n as u64;
                                if n > e.1 {
                                    (e.1, e.2, e.3) = (n, s, across);
                                }
                            }
                        }
                    }
                });
            }
        });
        let mut list: Vec<_> = all.into_inner().unwrap().into_iter().collect();
        list.sort_by_key(|e| std::cmp::Reverse(e.1.1));
        println!("{} objects lack a face one can see, {} pixels in all", list.len(), list.iter().map(|e| e.1.0).sum::<u64>());
        for (b, (n, most, s, across)) in list.iter().take(40) {
            println!("  {most:6} pixels at {s} m, {across:+} across ({n} in all): {} at {:.1?} r {:.1}; here {:?}", full.names[*b as usize], full.bodies[*b as usize].mid.map(|v| v / M), full.bodies[*b as usize].r / M, bodies.iter().enumerate().filter(|q| dot(sub(q.1.mid, full.bodies[*b as usize].mid), sub(q.1.mid, full.bodies[*b as usize].mid)).sqrt() < 3.0 * M).map(|q| (names[q.0].clone(), q.1.tris.len(), full.bodies[*b as usize].tris.len())).collect::<Vec<_>>());
        }
        return Ok(());
    }
    // (above, below) -> for each place the pixels
    type Found = HashMap<(u32, u32), (u64, BTreeMap<i64, u32>)>;
    let all: Mutex<Found> = Mutex::new(HashMap::new());
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let mut pic = new();
                let mut mine: Found = HashMap::new();
                loop {
                    let Some(&(s, _, eye)) = places.get(next.fetch_add(1, Relaxed)) else { break };
                    for t in 0..4 {
                        look(eye, t, &tris, &bodies, &tex, &mut pic);
                        holes(&pic, |_, _, a, b| {
                            let e = mine.entry((a, b)).or_default();
                            e.0 += 1;
                            *e.1.entry(s as i64).or_default() += 1;
                        });
                    }
                }
                let mut all = all.lock().unwrap();
                for (k, v) in mine {
                    let e = all.entry(k).or_default();
                    e.0 += v.0;
                    for (s, n) in v.1 {
                        *e.1.entry(s).or_default() += n;
                    }
                }
            });
        }
    });
    let all = all.into_inner().unwrap();
    let name = |i: u32| if i == NONE { "-".to_string() } else { names[i as usize].clone() };
    let mut by: HashMap<(String, String), (u64, BTreeMap<i64, u32>)> = HashMap::new();
    for ((a, b), v) in all {
        let e = by.entry((name(a), name(b))).or_default();
        e.0 += v.0;
        for (s, n) in v.1 {
            *e.1.entry(s).or_default() += n;
        }
    }
    let mut list: Vec<_> = by.into_iter().collect();
    list.sort_by_key(|e| std::cmp::Reverse(e.1.0));
    let mut text = String::new();
    for ((a, b), (n, at)) in &list {
        let best = at.iter().max_by_key(|e| e.1).unwrap();
        text += &format!("{n}\t{a}\t{b}\t{}-{}\tmost at {} ({})\n", at.keys().next().unwrap(), at.keys().last().unwrap(), best.0, best.1);
    }
    std::fs::write(format!("{out}/holes.txt"), &text)?;
    println!("{} places, {} kinds of holes, {} pixels", places.len(), list.len(), list.iter().map(|e| e.1.0).sum::<u64>());
    Ok(())
}
