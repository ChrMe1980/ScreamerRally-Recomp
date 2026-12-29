//! What can be seen from where, for a new track (`docs/06-track-editor.md`, "What is drawn"): for
//! every few metres of road the objects that show from there, all the way round. The game then
//! leaves out everything else, as the lists do that the original tracks' makers made by hand.
//!
//! It is found by looking: from places all over the road ([`ACROSS`], [`UP`]) the track is drawn
//! into small depth pictures, four ways round, and every object that keeps a pixel is seen. So
//! nothing is left out that shows, however far or near the road's other parts are, and nothing is
//! drawn that a hill, a house or a wall hides.
//!
//! * What hides: the faces of everything, as the game draws them: front sides only, and a picture
//!   with holes (trees, fences) where it has none. People that turn to the eye, and water, hide
//!   nothing.
//! * An object of which less than [`LEAST`] pixels show, as between the leaves of a wood, is not
//!   seen.
//! * A place on the road takes what is seen from anywhere within [`ALONG`] of it, so that things are
//!   there before they come into view; whatever stands near ([`NEAR`]); and large things a little
//!   longer ([`LARGE`]).
//! * The road under a car that shows over a crest counts as seen ([`CAR`]): the game takes a car
//!   away whose ground is not drawn.
//! * TV cameras ([`Place::camera`]) have places of their own; what one that comes along with the car
//!   sees on its way ([`Shot::Comes`]) counts for the places of the road it is near.
//!
//! Looking from everywhere takes some seconds. The result belongs to one state of the track
//! ([`Job::key`]) and is kept in the scene the game makes the track from (`crate::pack`); for a
//! scene that has just come from Maya the game finds it again while it is driven.

#[cfg(target_arch = "x86")]
use std::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use crate::border::{self, Coverage};
use crate::data::{Camera, Shot};
use crate::derive;
use crate::geom::UNITS_PER_METRE;
use crate::texture::Indexed;
use crate::world::{Kind, World};

type V = [f32; 3];

const M: f32 = UNITS_PER_METRE as f32;
/// Metres of road between two places.
pub const STEP: f64 = 5.0;
/// Where the eyes are at a place: metres beside the line (as far as there is road), and above it.
/// The cameras are 1.8 to 2 m above the road, up to 4.5 m behind the car.
const ACROSS: [f64; 9] = [-14.0, -10.5, -7.0, -3.5, 0.0, 3.5, 7.0, 10.5, 14.0];
const UP: [f64; 3] = [1.2, 2.2, 3.6];
/// The road beside the line belongs to the place when it is at most this much higher or lower.
const LEVEL: f64 = 3.0;
/// Pixels along the side of one picture (a quarter of the way round).
const SIDE: usize = 512;
/// Nothing farther away is looked at. The game's far plane is 528 m deep (at its draw distance of
/// 300 %), and what shows at the side of a wide picture is up to twice as far away.
const FAR: f32 = 1300.0 * M;
const CLOSE: f32 = 40.0;
/// A place takes what is seen within this many metres along the road.
const ALONG: f64 = 20.0;
/// Whatever is within this distance of a place is there.
const NEAR: f32 = 30.0 * M;
/// The pictures reach 45 degrees down: under a TV camera whatever is within this many times its
/// height above the road is there too.
const UNDER: f32 = 1.75;
/// Objects of at least this radius: seen within this many metres along the road.
const LARGE: (f32, f64) = (8.0 * M, 60.0);
/// How far above the road something may show that stands on it.
const CAR: f32 = 1.3 * M;
/// Pixels of a picture an object must have to be seen: about 6 of a screen 1280 wide each.
const LEAST: u32 = 3;
/// Counts in the key: another way to look gives other tables.
const VERSION: u64 = 2;

/// How an object is looked for.
enum Shape {
    /// Its triangles.
    Faces,
    /// A picture that turns to the eye: its axis (x, z), half its width, its foot and its top.
    Turns { x: f32, z: f32, half: f32, y: [f32; 2] },
}

/// The picture of a triangle that has holes: which one, and where the corners are in it.
#[derive(Clone, Copy)]
struct Skin {
    picture: u32,
    uv: [[f32; 2]; 3],
}

/// Which texels of a picture are there.
struct Holes {
    width: usize,
    height: usize,
    there: Vec<bool>,
}

impl Holes {
    /// Of an animated picture, the texels that are there in every frame: it hides nothing that
    /// shows now and then. (The first colour is the hole.)
    fn of(t: &Indexed) -> Holes {
        let there = |i: usize| (0..t.frames).all(|f| t.palette[t.frame(f)[i] as usize] != t.palette[0]);
        Holes { width: t.width as usize, height: t.height as usize, there: (0..(t.width * t.height) as usize).map(there).collect() }
    }

    fn at(&self, u: f32, v: f32) -> bool {
        let k = |v: f32, n: usize| ((v - v.floor()) * n as f32) as usize % n;
        self.there[k(v, self.height) * self.width + k(u, self.width)]
    }
}

struct Object {
    solid: std::ops::Range<usize>,
    /// Triangles with holes; their skins from here on.
    holes: std::ops::Range<usize>,
    skins: usize,
    /// Triangles that hide nothing.
    open: std::ops::Range<usize>,
    /// ... and show from both sides (the car's height above the road; water).
    both: bool,
    shape: Shape,
    centre: V,
    radius: f32,
    lo: V,
    hi: V,
}

/// A place on the road or a TV camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// On the road's surface; a camera: where it stands.
    pub at: [i32; 3],
    pub camera: bool,
}

/// The table: per place, one bit for each object.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    pub key: u64,
    /// How many objects, in the order of the grid file (`crate::gfx::mmp`): by row, column, list.
    pub objects: usize,
    pub places: Vec<Place>,
    bits: Vec<u32>,
}

/// All that is needed to find it.
pub struct Job {
    key: u64,
    objects: Vec<Object>,
    tris: Vec<[V; 3]>,
    skins: Vec<Skin>,
    pictures: Vec<Holes>,
    places: Vec<Place>,
    /// Per place: whatever is within this distance is there ([`NEAR`], more for a high camera).
    near: Vec<f32>,
    /// Per place: its eyes.
    eyes: Vec<(u32, V)>,
    /// The water, and what is drawn in it as its reflections.
    water: [Vec<usize>; 2],
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Job({:016x}, {} objects, {} places)", self.key, self.objects.len(), self.places.len())
    }
}

/// The world's objects in the order the grid file has them.
pub fn order(world: &World) -> Vec<usize> {
    let mut o: Vec<usize> = (0..world.objects.len()).collect();
    o.sort_by_key(|&i| (world.objects[i].cell(), world.objects[i].list as usize, i));
    o
}

impl Job {
    /// `line`: the AI line, closed (x, z); `cover`: the road.
    pub fn new(world: &World, line: &[[f64; 2]], cover: &Coverage, cameras: &[Camera]) -> Job {
        let mut hash = Hash::new();
        for v in [VERSION, LEAST as u64, SIDE as u64, STEP.to_bits(), ALONG.to_bits(), LARGE.1.to_bits(), NEAR.to_bits() as u64, FAR.to_bits() as u64] {
            hash.put(v);
        }
        let models: Vec<u64> = world
            .models
            .iter()
            .map(|m| {
                let mut h = Hash::new();
                m.name.bytes().for_each(|b| h.put(b as u64));
                m.verts.iter().flatten().for_each(|&v| h.put(v as u16 as u64));
                m.uvs.iter().flatten().for_each(|&v| h.put(v as u64));
                for p in &m.polys {
                    h.put((p.corners.len() as u64) << 1 | (world.materials[p.material as usize].kind == Kind::Cutout) as u64);
                    p.corners.iter().for_each(|&c| h.put(c as u64));
                }
                h.0
            })
            .collect();
        let pictures: Vec<Holes> = world.textures.iter().map(Holes::of).collect();
        for m in world.materials.iter().filter(|m| m.kind == Kind::Cutout) {
            hash.put(m.texture as u64);
            pictures[m.texture].there.chunks(64).for_each(|c| hash.put(c.iter().fold(0, |a, &b| a << 1 | b as u64)));
            if world.textures[m.texture].frames > 1 {
                hash.put(world.textures[m.texture].frames as u64);
            }
        }
        let (mut objects, mut tris, mut skins, mut water) = (Vec::new(), Vec::new(), Vec::new(), [Vec::new(), Vec::new()]);
        for i in order(world) {
            let o = &world.objects[i];
            let m = &world.models[o.model];
            for v in [models[o.model], o.pos[0] as u32 as u64, o.pos[1] as u32 as u64, o.pos[2] as u32 as u64, o.heading as u64, o.list as u64] {
                hash.put(v);
            }
            // the game turns a model by its heading (docs/re/native/transforms.md)
            let phi = o.heading as f64 / 2048.0 * std::f64::consts::TAU;
            let (c, s) = (phi.cos(), phi.sin());
            let at = |k: u16| -> V {
                let v = m.verts[k as usize].map(|x| x as f64);
                [(c * v[0] - s * v[2] + o.pos[0] as f64) as f32, (v[1] + o.pos[1] as f64) as f32, (s * v[0] + c * v[2] + o.pos[2] as f64) as f32]
            };
            // (the names the game treats specially, numbered or not)
            let special = crate::world::special_model(&m.name);
            let named = |k: &str| special == Some(k);
            let track = o.list == crate::world::List::Track;
            let (mut solid, mut holes, mut open): (Vec<[V; 3]>, Vec<[V; 3]>, Vec<[V; 3]>) = (Vec::new(), Vec::new(), Vec::new());
            let first = skins.len();
            for p in &m.polys {
                let material = &world.materials[p.material as usize];
                let corners = (1..p.corners.len() - 1).map(|i| [p.corners[0], p.corners[i], p.corners[i + 1]]);
                let to = if named("sprite") || named("lag") || named("reflex") {
                    &mut open
                } else if material.kind == Kind::Cutout {
                    if world.textures[material.texture].frames > 1 {
                        // (it hides only with what is there in every frame, but shows wherever any of them may)
                        open.extend(corners.clone().map(|c| c.map(at)));
                    }
                    skins.extend(corners.clone().map(|c| Skin { picture: material.texture as u32, uv: c.map(|k| m.uvs[k as usize].map(|v| v as f32 / 256.0)) }));
                    &mut holes
                } else {
                    &mut solid
                };
                to.extend(corners.map(|c| c.map(at)));
            }
            let all = || solid.iter().chain(&holes).chain(&open).flatten();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in all() {
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(v[k]), hi[k].max(v[k]));
                }
            }
            if lo[0] > hi[0] {
                (lo, hi) = ([0, 1, 2].map(|k| o.pos[k] as f32), [0, 1, 2].map(|k| o.pos[k] as f32));
            }
            let mut shape = Shape::Faces;
            if named("sprite") {
                let (x, z) = (o.pos[0] as f32, o.pos[2] as f32);
                let half = all().map(|v| (v[0] - x).hypot(v[2] - z)).fold(1.0, f32::max);
                shape = Shape::Turns { x, z, half, y: [lo[1], hi[1]] };
                (lo[0], hi[0], lo[2], hi[2]) = (x - half, x + half, z - half, z + half);
                open.clear();
            }
            if track {
                // whoever stands on it
                open.extend(solid.iter().map(|t| t.map(|v| [v[0], v[1] + CAR, v[2]])));
                hi[1] += CAR;
            }
            let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5);
            let radius = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt() * 0.5;
            for (k, list) in ["lag", "reflex"].iter().zip(&mut water) {
                if named(k) {
                    list.push(objects.len());
                }
            }
            let mut put = |t: Vec<[V; 3]>| {
                let from = tris.len();
                tris.extend(t);
                from..tris.len()
            };
            let (solid, holes, open) = (put(solid), put(holes), put(open));
            objects.push(Object { solid, holes, skins: first, open, both: track || named("lag") || named("reflex"), shape, centre, radius, lo, hi });
        }

        // the places and their eyes
        let u = UNITS_PER_METRE;
        let (mut places, mut eyes, mut near) = (Vec::new(), Vec::new(), Vec::new());
        let fine = derive::resample(line, 100.0);
        let heights = border::line_heights(&fine, cover);
        let n = (derive::length(line) / (STEP * u)).round().max(1.0) as usize;
        for i in 0..n {
            let k = i * fine.len() / n;
            let (p, q) = (fine[k], fine[(k + 3) % fine.len()]);
            let l = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-9);
            let side = [-(q[1] - p[1]) / l, (q[0] - p[0]) / l];
            for (j, x) in ACROSS.into_iter().enumerate() {
                let at = [p[0] + side[0] * x * u, p[1] + side[1] * x * u];
                let near = |y: &f64| (y - heights[k]).abs();
                let Some(y) = cover.heights(at).into_iter().filter(|y| near(y) < LEVEL * u).min_by(|a, b| near(a).total_cmp(&near(b))) else { continue };
                // every other one, the ones between at the next place: half the time, and what is
                // seen from the places around is taken too
                let up = UP.iter().enumerate().filter(|(h, _)| (i + j + h) % 2 == 0);
                eyes.extend(up.map(|(_, h)| (places.len() as u32, [at[0] as f32, (y + h * u) as f32, at[1] as f32])));
            }
            places.push(Place { at: [p[0], heights[k], p[1]].map(|v| v.round() as i32), camera: false });
            near.push(NEAR);
        }
        for (i, c) in cameras.iter().enumerate() {
            match c.shot {
                Shot::Stands => {}
                // for every 3 m of the road where it is the nearest one
                Shot::Comes(_) => {
                    for (p, y) in fine.iter().zip(&heights).step_by(9) {
                        let away = |c: &Camera| (p[0] - c.pos[0] as f64).powi(2) + (p[1] - c.pos[2] as f64).powi(2);
                        if (0..cameras.len()).min_by(|&a, &b| away(&cameras[a]).total_cmp(&away(&cameras[b]))) != Some(i) {
                            continue;
                        }
                        let eye = c.eye([p[0], *y, p[1]], 0.0);
                        if let Some(place) = nearest(&places[..n], eye) {
                            eyes.push((place as u32, eye.map(|v| v as f32)));
                        }
                    }
                    continue;
                }
                // (as near to the car as the eyes over the road are)
                Shot::Rounds | Shot::Goes => continue,
            }
            // the road below it, or the nearest there is
            let below = cover.heights([c.pos[0] as f64, c.pos[2] as f64]).into_iter().filter(|y| *y <= c.pos[1] as f64).max_by(f64::total_cmp);
            let away = |p: &&Place| (p.at[0] as f64 - c.pos[0] as f64).hypot(p.at[2] as f64 - c.pos[2] as f64);
            let nearest = places[..n].iter().min_by(|a, b| away(a).total_cmp(&away(b))).map(|p: &Place| p.at[1] as f64);
            let up = below.or(nearest).map_or(0.0, |y| c.pos[1] as f64 - y);
            near.push(NEAR.max(UNDER * up as f32));
            eyes.push((places.len() as u32, c.pos.map(|v| v as f32)));
            places.push(Place { at: c.pos, camera: true });
        }
        for (i, e) in &eyes {
            hash.put(*i as u64);
            e.iter().for_each(|v| hash.put(v.to_bits() as u64));
        }
        Job { key: hash.0, objects, tris, skins, pictures, places, near, eyes, water }
    }

    /// The track (and the way of looking) the table is for.
    pub fn key(&self) -> u64 {
        self.key
    }

    pub fn eyes(&self) -> usize {
        self.eyes.len()
    }

    /// Looks from everywhere, on `threads` threads (each calls `begin` first). `None` when `stop` was
    /// set meanwhile.
    pub fn run(&self, threads: usize, begin: &(dyn Fn() + Sync), stop: &AtomicBool) -> Option<Sight> {
        let words = self.objects.len().div_ceil(32);
        let next = AtomicUsize::new(0);
        let parts: Vec<Vec<u32>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads.max(1))
                .map(|_| {
                    s.spawn(|| {
                        begin();
                        let mut seen = vec![0u32; words * self.places.len()];
                        let mut look = Look::new(self.objects.len());
                        while !stop.load(Relaxed) {
                            let i = next.fetch_add(1, Relaxed);
                            let Some(&(place, eye)) = self.eyes.get(i) else { break };
                            look.around(self, eye);
                            let row = &mut seen[place as usize * words..][..words];
                            for (k, _) in look.count.iter().enumerate().filter(|(_, n)| **n >= LEAST) {
                                row[k / 32] |= 1 << (k % 32);
                            }
                        }
                        seen
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        if stop.load(Relaxed) {
            return None;
        }
        let mut own = vec![0u32; words * self.places.len()];
        for p in &parts {
            own.iter_mut().zip(p).for_each(|(a, b)| *a |= b);
        }
        Some(self.spread(&own))
    }

    /// What is seen from each place alone, to what is drawn there.
    fn spread(&self, own: &[u32]) -> Sight {
        let words = self.objects.len().div_ceil(32);
        let mut large = vec![0u32; words];
        for (i, _) in self.objects.iter().enumerate().filter(|(_, o)| o.radius >= LARGE.0) {
            large[i / 32] |= 1 << (i % 32);
        }
        let road = self.places.iter().filter(|p| !p.camera).count();
        let (near, far) = ((ALONG / STEP).ceil() as usize, (LARGE.1 / STEP).ceil() as usize);
        let mut bits = own.to_vec();
        for (p, place) in self.places.iter().enumerate() {
            let row = &mut bits[p * words..][..words];
            if !place.camera {
                for d in 1..=far.min(road / 2) {
                    for q in [(p + d) % road, (p + road - d) % road] {
                        let other = &own[q * words..][..words];
                        for ((a, b), big) in row.iter_mut().zip(other).zip(&large) {
                            *a |= if d <= near { *b } else { b & big };
                        }
                    }
                }
            }
            let at = place.at.map(|v| v as f32);
            for (i, o) in self.objects.iter().enumerate() {
                let d2: f32 = (0..3).map(|k| (o.centre[k] - at[k]).powi(2)).sum();
                if d2 <= (self.near[p] + o.radius).powi(2) {
                    row[i / 32] |= 1 << (i % 32);
                }
            }
        }
        // the reflections lie under the water, behind its ground: they show wherever it does
        for row in bits.chunks_exact_mut(words.max(1)) {
            if self.water[0].iter().any(|i| row[i / 32] >> (i % 32) & 1 != 0) {
                self.water[1].iter().for_each(|i| row[i / 32] |= 1 << (i % 32));
            }
        }
        Sight { key: self.key, objects: self.objects.len(), places: self.places.clone(), bits }
    }
}

/// A track's table: there from the start (kept in its scene), or to be found.
#[derive(Debug)]
pub struct Table {
    job: Job,
    found: OnceLock<Arc<Sight>>,
    /// One search at a time.
    turn: Mutex<()>,
    stop: AtomicBool,
}

impl Table {
    /// `kept`: the scene's own ([`Sight::to_bytes`]), taken when it is this track's.
    pub fn new(job: Job, kept: Option<&[u8]>) -> Table {
        let found = OnceLock::new();
        if let Some(s) = kept.and_then(|b| Sight::parse(b).ok()).filter(|s| s.key == job.key && s.objects == job.objects.len() && s.places == job.places) {
            let _ = found.set(Arc::new(s));
        }
        Table { job, found, turn: Mutex::new(()), stop: AtomicBool::new(false) }
    }

    pub fn get(&self) -> Option<Arc<Sight>> {
        self.found.get().cloned()
    }

    /// What the table is about, as text for the tools (`srtool track seen`): a line per object
    /// (`o`, its middle x, y, z, its radius, its triangles) and per place (`p`, x, y, z, 1 for a
    /// camera, how many triangles are drawn there, then the numbers of the objects).
    pub fn text(&self, s: &Sight) -> String {
        use std::fmt::Write;
        let mut t = String::new();
        let size = |o: &Object| if matches!(o.shape, Shape::Turns { .. }) { 2 } else { o.solid.len() + o.holes.len() + if o.both && !o.solid.is_empty() { 0 } else { o.open.len() } };
        for o in &self.job.objects {
            let _ = writeln!(t, "o {:.0} {:.0} {:.0} {:.0} {}", o.centre[0], o.centre[1], o.centre[2], o.radius, size(o));
        }
        for (i, p) in s.places.iter().enumerate() {
            let list: Vec<usize> = (0..s.objects).filter(|&k| s.sees(i, k)).collect();
            let _ = write!(t, "p {} {} {} {} {}", p.at[0], p.at[1], p.at[2], p.camera as u8, list.iter().map(|&k| size(&self.job.objects[k])).sum::<usize>());
            list.iter().for_each(|k| {
                let _ = write!(t, " {k}");
            });
            t.push('\n');
        }
        t
    }

    /// The table, looked for now unless it is there ([`Job::run`]); waits for a search that runs.
    pub fn find(&self, threads: usize, begin: &(dyn Fn() + Sync)) -> Option<Arc<Sight>> {
        let _turn = self.turn.lock().unwrap();
        if self.found.get().is_none() {
            let _ = self.found.set(Arc::new(self.job.run(threads, begin, &self.stop)?));
        }
        self.get()
    }

    /// Ends the search: nobody needs it any more.
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
}

/// FNV-1a over whole words.
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf2_9ce4_8422_2325)
    }
    fn put(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x100_0000_01b3);
        self.0 ^= self.0 >> 29;
    }
}

/// The four pictures around one eye, and how many pixels of each object show in them.
struct Look {
    /// 1 / distance along the view (0: nothing yet).
    depth: Vec<f32>,
    /// The object seen there.
    id: Vec<u32>,
    count: Vec<u32>,
    /// The objects in the picture, near to far.
    order: Vec<(f32, u32)>,
}

const NOTHING: u32 = u32::MAX;

impl Look {
    fn new(objects: usize) -> Look {
        Look { depth: vec![0.0; SIDE * SIDE], id: vec![NOTHING; SIDE * SIDE], count: vec![0; objects], order: Vec::new() }
    }

    fn around(&mut self, job: &Job, eye: V) {
        self.count.fill(0);
        for (s, c) in [(0.0f32, 1.0f32), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
            self.picture(job, eye, s, c);
        }
    }

    /// One picture, a quarter of the way round and as much up and down.
    fn picture(&mut self, job: &Job, eye: V, s: f32, c: f32) {
        let to = |p: V| -> V {
            let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            [d[0] * c - d[2] * s, d[1], d[0] * s + d[2] * c]
        };
        self.depth.fill(0.0);
        self.id.fill(NOTHING);
        self.order.clear();
        for (i, o) in job.objects.iter().enumerate() {
            let q = to(o.centre);
            let out = |x: f32| (x.abs() - q[2]) * std::f32::consts::FRAC_1_SQRT_2 > o.radius;
            if q[2] < -o.radius || q[2] - o.radius > FAR || out(q[0]) || out(q[1]) {
                continue;
            }
            self.order.push((q[2] - o.radius, i as u32));
        }
        self.order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // what hides, near to far; what is behind it already stays out
        let mut kept = 0;
        for j in 0..self.order.len() {
            let (z, i) = self.order[j];
            let o = &job.objects[i as usize];
            if self.hidden(o, &to) {
                continue;
            }
            self.order[kept] = (z, i);
            kept += 1;
            for t in &job.tris[o.solid.clone()] {
                self.triangle(t, None, eye, false, &to, Some(i));
            }
            for (t, s) in job.tris[o.holes.clone()].iter().zip(&job.skins[o.skins..]) {
                self.triangle(t, Some((&job.pictures[s.picture as usize], s.uv)), eye, false, &to, Some(i));
            }
        }
        self.order.truncate(kept);
        for &i in &self.id {
            if i != NOTHING {
                self.count[i as usize] += 1;
            }
        }
        // what hides nothing, against all of it
        for j in 0..self.order.len() {
            let i = self.order[j].1 as usize;
            let o = &job.objects[i];
            let turns = matches!(o.shape, Shape::Turns { .. });
            if self.count[i] >= LEAST || (o.open.is_empty() && !turns) || self.hidden(o, &to) {
                continue;
            }
            let mut n = 0;
            for t in &job.tris[o.open.clone()] {
                n += self.triangle(t, None, eye, o.both, &to, None);
            }
            if let Shape::Turns { x, z, half, y } = o.shape {
                let d = [eye[0] - x, eye[2] - z];
                let l = d[0].hypot(d[1]).max(1.0);
                let r = [-d[1] / l * half, d[0] / l * half];
                let p = [[x - r[0], y[0], z - r[1]], [x + r[0], y[0], z + r[1]], [x + r[0], y[1], z + r[1]], [x - r[0], y[1], z - r[1]]];
                n += self.triangle(&[p[0], p[1], p[2]], None, eye, true, &to, None) + self.triangle(&[p[0], p[2], p[3]], None, eye, true, &to, None);
            }
            self.count[i] += n;
        }
    }

    /// Everything the object's box covers is nearer than the box.
    fn hidden(&self, o: &Object, to: &impl Fn(V) -> V) -> bool {
        let (mut lo, mut hi, mut z) = ([f32::MAX; 2], [f32::MIN; 2], f32::MAX);
        let half = SIDE as f32 * 0.5;
        for k in 0..8 {
            let q = to([0, 1, 2].map(|a| if k >> a & 1 == 0 { o.lo[a] } else { o.hi[a] }));
            if q[2] <= CLOSE {
                return false;
            }
            z = z.min(q[2]);
            for (a, p) in [half + q[0] / q[2] * half, half - q[1] / q[2] * half].into_iter().enumerate() {
                (lo[a], hi[a]) = (lo[a].min(p), hi[a].max(p));
            }
        }
        let from = |v: f32| v.floor().clamp(0.0, SIDE as f32) as usize;
        let upto = |v: f32| v.ceil().clamp(0.0, SIDE as f32) as usize;
        let (x0, x1, near) = (from(lo[0]), upto(hi[0]), 1.0 / z);
        x0 >= x1 || (from(lo[1])..upto(hi[1])).all(|y| self.depth[y * SIDE + x0..y * SIDE + x1].iter().all(|&d| d > near))
    }

    /// Draws a triangle as object `id`, or (`None`) counts how many of its pixels nothing hides.
    fn triangle(&mut self, t: &[V; 3], skin: Option<(&Holes, [[f32; 2]; 3])>, eye: V, both: bool, to: &impl Fn(V) -> V, id: Option<u32>) -> u32 {
        // the visible side: where (b - a) x (c - a) points
        let (a, b) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        if !both && (0..3).map(|k| n[k] * (eye[k] - t[0][k])).sum::<f32>() <= 0.0 {
            return 0;
        }
        // x, y, distance, and the place in the picture
        let mut q = t.map(to).map(|p| [p[0], p[1], p[2], 0.0, 0.0]);
        if let Some((_, uv)) = skin {
            (0..3).for_each(|i| (q[i][3], q[i][4]) = (uv[i][0], uv[i][1]));
        }
        // cut off at the near plane
        let (mut v, mut m) = ([[0f32; 5]; 4], 0);
        for i in 0..3 {
            let (a, z) = (q[i], q[(i + 1) % 3]);
            if a[2] >= CLOSE {
                v[m] = a;
                m += 1;
            }
            if (a[2] >= CLOSE) != (z[2] >= CLOSE) {
                let f = (CLOSE - a[2]) / (z[2] - a[2]);
                v[m] = std::array::from_fn(|k| if k == 2 { CLOSE } else { a[k] + (z[k] - a[k]) * f });
                m += 1;
            }
        }
        let v = &v[..m];
        let beside = |k: usize, s: f32| v.iter().all(|p| p[k] * s > p[2]);
        if m < 3 || beside(0, 1.0) || beside(0, -1.0) || beside(1, 1.0) || beside(1, -1.0) || v.iter().all(|p| p[2] > FAR) {
            return 0;
        }
        let half = SIDE as f32 * 0.5;
        let p = |i: usize| {
            let w = 1.0 / v[i][2];
            [half + v[i][0] * w * half, half - v[i][1] * w * half, w, v[i][3] * w, v[i][4] * w]
        };
        (1..m - 1).map(|i| self.fill(p(0), p(i), p(i + 1), skin.map(|s| s.0), id)).sum()
    }

    /// The pixels whose middle is in the triangle, four at a time (x, y in pixels, 1 / distance,
    /// the place in the picture over the distance).
    fn fill(&mut self, a: [f32; 5], mut b: [f32; 5], mut c: [f32; 5], picture: Option<&Holes>, id: Option<u32>) -> u32 {
        let mut area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area < 0.0 {
            std::mem::swap(&mut b, &mut c);
            area = -area;
        }
        if area < 1e-6 {
            return 0;
        }
        let span = |k: usize| {
            let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
            ((lo - 0.5).ceil().clamp(0.0, SIDE as f32) as usize, ((hi - 0.5).floor() + 1.0).clamp(0.0, SIDE as f32) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        if x0 >= x1 || y0 >= y1 {
            return 0;
        }
        // the edges: x, y, constant; not negative inside
        let edge = |p: [f32; 5], q: [f32; 5]| [p[1] - q[1], q[0] - p[0], p[0] * q[1] - p[1] * q[0]];
        let e = [edge(b, c), edge(c, a), edge(a, b)];
        let plane = |i: usize| -> V { [0, 1, 2].map(|k| (e[0][k] * a[i] + e[1][k] * b[i] + e[2][k] * c[i]) / area) };
        let (w, uv) = (plane(2), if picture.is_some() { [plane(3), plane(4)] } else { [[0.0; 3]; 2] });
        // (a thin triangle's sums must not come out nearer than its corners are)
        let nearest = a[2].max(b[2]).max(c[2]);
        let from = x0 & !3;
        let mut shown = 0;
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row = y * SIDE;
            // SAFETY: SSE2 is part of every target this is built for; `from` and SIDE are multiples
            // of four and x < x1 <= SIDE, so the four pixels are in the picture's row
            unsafe {
                let start = |k: &V| _mm_add_ps(_mm_set1_ps(k[1] * py + k[2] + k[0] * from as f32), _mm_mul_ps(_mm_set1_ps(k[0]), _mm_setr_ps(0.5, 1.5, 2.5, 3.5)));
                let step = |k: &V| _mm_set1_ps(k[0] * 4.0);
                let (mut r0, mut r1, mut r2, mut rw) = (start(&e[0]), start(&e[1]), start(&e[2]), start(&w));
                let (d0, d1, d2, dw) = (step(&e[0]), step(&e[1]), step(&e[2]), step(&w));
                let (zero, most) = (_mm_setzero_ps(), _mm_set1_ps(nearest));
                let mut x = from;
                while x < x1 {
                    let inside = _mm_and_ps(_mm_and_ps(_mm_cmpge_ps(r0, zero), _mm_cmpge_ps(r1, zero)), _mm_cmpge_ps(r2, zero));
                    if _mm_movemask_ps(inside) != 0 {
                        let at = self.depth.as_mut_ptr().add(row + x);
                        let (old, new) = (_mm_loadu_ps(at), _mm_min_ps(rw, most));
                        if let Some(id) = id {
                            let mut m = _mm_and_ps(inside, _mm_cmpgt_ps(new, old));
                            if let Some(p) = picture {
                                let mut there = [0u32; 4];
                                for k in (0..4).filter(|k| _mm_movemask_ps(m) >> k & 1 != 0) {
                                    let at = |c: &V| c[0] * ((x + k) as f32 + 0.5) + c[1] * py + c[2];
                                    let z = 1.0 / at(&w);
                                    there[k] = if p.at(at(&uv[0]) * z, at(&uv[1]) * z) { u32::MAX } else { 0 };
                                }
                                m = _mm_and_ps(m, _mm_loadu_ps(there.as_ptr().cast()));
                            }
                            _mm_storeu_ps(at, _mm_or_ps(_mm_and_ps(m, new), _mm_andnot_ps(m, old)));
                            let to = self.id.as_mut_ptr().add(row + x) as *mut f32;
                            let own = _mm_castsi128_ps(_mm_set1_epi32(id as i32));
                            _mm_storeu_ps(to, _mm_or_ps(_mm_and_ps(m, own), _mm_andnot_ps(m, _mm_loadu_ps(to))));
                        } else {
                            // (what lies in a wall's own plane shows)
                            let m = _mm_and_ps(inside, _mm_cmpge_ps(new, _mm_mul_ps(old, _mm_set1_ps(0.9999))));
                            shown += _mm_movemask_ps(m).count_ones();
                        }
                    }
                    (r0, r1, r2, rw) = (_mm_add_ps(r0, d0), _mm_add_ps(r1, d1), _mm_add_ps(r2, d2), _mm_add_ps(rw, dw));
                    x += 4;
                }
            }
        }
        shown
    }
}

impl Sight {
    fn words(&self) -> usize {
        self.objects.div_ceil(32)
    }

    /// The object (a number in the grid file's order) shows from the place.
    pub fn sees(&self, place: usize, object: usize) -> bool {
        self.bits[place * self.words() + object / 32] >> (object % 32) & 1 != 0
    }

    /// The place whose table holds for an eye there: a camera it stands in, or the nearest place on
    /// the road, on the same level of a bridge. `None`: the eye is somewhere nobody looked from.
    pub fn place(&self, eye: [f64; 3]) -> Option<usize> {
        let u = UNITS_PER_METRE;
        let away = |p: &Place| [0, 1, 2].map(|k| (eye[k] - p.at[k] as f64) / u);
        let camera = |p: &Place| p.camera && away(p).iter().all(|d| d.abs() < 0.5);
        if let Some(i) = self.places.iter().position(camera) {
            return Some(i);
        }
        nearest(&self.places, eye)
    }

    /// `"SRSI"`, version 1, the key (u64), the numbers of objects and places, the places (3 i32,
    /// camera u32), then each place's bits as the difference from the one before, packed: a byte
    /// n of bytes without a difference, a byte m, m bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = b"SRSI".to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&self.key.to_le_bytes());
        b.extend_from_slice(&(self.objects as u32).to_le_bytes());
        b.extend_from_slice(&(self.places.len() as u32).to_le_bytes());
        for p in &self.places {
            p.at.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
            b.extend_from_slice(&(p.camera as u32).to_le_bytes());
        }
        let w = self.words();
        let d: Vec<u8> = (0..self.bits.len()).flat_map(|i| (self.bits[i] ^ if i >= w { self.bits[i - w] } else { 0 }).to_le_bytes()).collect();
        let mut i = 0;
        while i < d.len() {
            let same = d[i..].iter().take(255).take_while(|&&v| v == 0).count();
            i += same;
            let other = d[i..].iter().take(255).take_while(|&&v| v != 0).count();
            b.extend_from_slice(&[same as u8, other as u8]);
            b.extend_from_slice(&d[i..i + other]);
            i += other;
        }
        b
    }

    pub fn parse(b: &[u8]) -> Result<Sight, String> {
        let bytes = |o: usize, n: usize| b.get(o..o + n).ok_or("the table of what is seen is truncated");
        let word = |o: usize| bytes(o, 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
        if b.get(..4) != Some(b"SRSI") || word(4)? != 1 {
            return Err("not a version 1 table of what is seen".into());
        }
        let key = word(8)? as u64 | (word(12)? as u64) << 32;
        let (objects, n) = (word(16)? as usize, word(20)? as usize);
        // (twice the grid's 65536 cells is more than any track has)
        if objects > 1 << 17 || n > 1 << 14 {
            return Err("the numbers in the table of what is seen make no sense".into());
        }
        let mut places = Vec::with_capacity(n);
        for i in 0..n {
            let v = |k: usize| word(24 + 16 * i + 4 * k);
            places.push(Place { at: [v(0)? as i32, v(1)? as i32, v(2)? as i32], camera: v(3)? != 0 });
        }
        let w = objects.div_ceil(32);
        let mut d = Vec::with_capacity(4 * w * n);
        let mut o = 24 + 16 * n;
        while d.len() < 4 * w * n {
            let (same, other) = (bytes(o, 2)?[0] as usize, bytes(o, 2)?[1] as usize);
            d.resize(d.len() + same, 0);
            d.extend_from_slice(bytes(o + 2, other)?);
            o += 2 + other;
            if same + other == 0 {
                return Err("the table of what is seen is broken".into());
            }
        }
        if d.len() != 4 * w * n || o != b.len() {
            return Err("the table of what is seen has a wrong length".into());
        }
        let mut bits: Vec<u32> = d.as_chunks::<4>().0.iter().map(|v| u32::from_le_bytes(*v)).collect();
        for i in w..bits.len() {
            bits[i] ^= bits[i - w];
        }
        Ok(Sight { key, objects, places, bits })
    }
}

/// How far from a place on the road an eye may be: metres beside it, below, above.
const REACH: (f64, f64, f64) = (24.0, -2.0, 7.0);

/// The place on the road nearest to an eye, on the same level of a bridge.
fn nearest(places: &[Place], eye: [f64; 3]) -> Option<usize> {
    let road = places.iter().enumerate().filter(|(_, p)| !p.camera).filter_map(|(i, p)| {
        let [x, y, z] = [0, 1, 2].map(|k| (eye[k] - p.at[k] as f64) / UNITS_PER_METRE);
        (x.hypot(z) < REACH.0 && y > REACH.1 && y < REACH.2).then_some((x * x + z * z + y * y, i))
    });
    road.min_by(|a, b| a.0.total_cmp(&b.0)).map(|v| v.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of solid (or open) triangles facing +z or -z, at `z` metres.
    fn wall(x: [f32; 2], y: [f32; 2], z: f32, front: f32) -> Vec<[V; 3]> {
        let p = |a: usize, b: usize| [x[a] * M, y[b] * M, z * M];
        let t = [[p(0, 0), p(1, 0), p(1, 1)], [p(0, 0), p(1, 1), p(0, 1)]];
        if front > 0.0 { t.to_vec() } else { t.map(|[a, b, c]| [a, c, b]).to_vec() }
    }

    /// Objects of (solid, open, both sides) triangles around places along x.
    fn job(objects: Vec<(Vec<[V; 3]>, Vec<[V; 3]>, bool)>, places: usize) -> Job {
        let mut tris = Vec::new();
        let objects = objects
            .into_iter()
            .map(|(solid, open, both)| {
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for v in solid.iter().chain(&open).flatten() {
                    for k in 0..3 {
                        (lo[k], hi[k]) = (lo[k].min(v[k]), hi[k].max(v[k]));
                    }
                }
                let from = tris.len();
                tris.extend(solid);
                let mid = tris.len();
                tris.extend(open);
                let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5);
                let radius = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt() * 0.5;
                Object { solid: from..mid, holes: 0..0, skins: 0, open: mid..tris.len(), both, shape: Shape::Faces, centre, radius, lo, hi }
            })
            .collect();
        let places: Vec<Place> = (0..places).map(|i| Place { at: [(i as f64 * STEP * UNITS_PER_METRE) as i32, 0, 0], camera: false }).collect();
        let eyes = places.iter().enumerate().map(|(i, p)| (i as u32, [p.at[0] as f32, 2.0 * M, 0.0])).collect();
        Job { key: 7, objects, tris, skins: Vec::new(), pictures: Vec::new(), near: vec![NEAR; places.len()], places, eyes, water: Default::default() }
    }

    fn count(job: &Job, eye: V) -> Vec<u32> {
        let mut l = Look::new(job.objects.len());
        l.around(job, eye.map(|v| v * M));
        l.count
    }

    #[test]
    fn a_wall_hides_what_is_behind_it() {
        let solid = |t| (t, Vec::new(), false);
        let j = job(
            vec![
                solid(wall([-50.0, 50.0], [-10.0, 20.0], 100.0, -1.0)), // 0 a wall that faces the eye
                solid(wall([-5.0, 5.0], [0.0, 10.0], 200.0, -1.0)),     // 1 behind it
                solid(wall([-5.0, 5.0], [0.0, 80.0], 200.0, -1.0)),     // 2 behind it, but higher
                solid(wall([-5.0, 5.0], [0.0, 10.0], 60.0, 1.0)),       // 3 before it, seen from its back
                solid(wall([-5.0, 5.0], [0.0, 10.0], -200.0, 1.0)),     // 4 behind the eye
                solid(wall([-5.0, 5.0], [0.0, 10.0], -1400.0, 1.0)),    // 5 too far
                (Vec::new(), wall([-5.0, 5.0], [0.0, 10.0], 50.0, -1.0), false), // 6 a picture with holes
                solid(wall([-2.0, 2.0], [0.0, 4.0], 90.0, -1.0)),       // 7 behind the picture: shows through
                (Vec::new(), wall([-5.0, 5.0], [0.0, 10.0], 150.0, -1.0), false), // 8 a picture behind the wall
                (Vec::new(), wall([-5.0, 5.0], [0.0, 10.0], 70.0, 1.0), true), // 9 drawn from both sides
            ],
            1,
        );
        let c = count(&j, [0.0, 2.0, 0.0]);
        let seen: Vec<usize> = (0..c.len()).filter(|&i| c[i] > 0).collect();
        assert_eq!(seen, [0, 2, 4, 6, 7, 9], "{c:?}");
        // the wall is 100 m wide at 100 m: half of the picture's 90 degrees each way
        assert!((c[4] as f32 / (SIDE as f32 * 0.025).powi(2) - 1.0).abs() < 0.2, "{c:?}");
    }

    #[test]
    fn a_picture_with_holes_hides_where_it_has_none() {
        let small = |x: f32| (wall([x - 0.5, x + 0.5], [1.0, 3.0], 60.0, -1.0), Vec::new(), false);
        let mut j = job(vec![small(-10.0), small(10.0), (Vec::new(), Vec::new(), false)], 1);
        // a fence 40 m wide before them, its picture twice across: holes in the left half of each
        j.pictures = vec![Holes { width: 4, height: 1, there: vec![false, false, true, true] }];
        let fence = wall([-20.0, 20.0], [0.0, 10.0], 40.0, -1.0);
        let skin = |t: &[V; 3]| Skin { picture: 0, uv: t.map(|v| [(v[0] / M + 20.0) / 20.0, v[1] / M / 10.0]) };
        j.skins = fence.iter().map(skin).collect();
        let from = j.tris.len();
        j.tris.extend(fence);
        let o = &mut j.objects[2];
        (o.holes, o.centre, o.radius, o.lo, o.hi) = (from..from + 2, [0.0, 5.0 * M, 40.0 * M], 21.0 * M, [-20.0 * M, 0.0, 40.0 * M], [20.0 * M, 10.0 * M, 40.0 * M]);
        // holes from -20 to -10 m and from 0 to 10; the eye looks through the fence at two thirds
        // of the way: from the middle at -6.7 and 6.7 m, from -15 m at -11.7 and 1.7, from 15 m at
        // -1.7 and 11.7
        for (x, seen) in [(0.0, [false, true]), (-15.0, [true, true]), (15.0, [false, false])] {
            let c = count(&j, [x, 2.0, 0.0]);
            assert_eq!([c[0] > 0, c[1] > 0], seen, "from {x} m: {c:?}");
        }
        let half = count(&job(vec![(wall([-20.0, 20.0], [0.0, 10.0], 40.0, -1.0), Vec::new(), false)], 1), [0.0, 2.0, 0.0])[0];
        let c = count(&j, [0.0, 2.0, 0.0])[2];
        assert!((c as f32 / half as f32 - 0.5).abs() < 0.02, "half of it is there: {c} of {half}");
    }

    #[test]
    fn a_flag_waves_and_is_no_water() {
        use crate::scene::{IDENTITY, Material, Node, Props, Role, Scene, Texture};
        // two frames of 8 x 8: the left half there, then the lower half
        let there = |i: u32| if i < 64 { i % 8 < 4 } else { i % 64 >= 32 };
        let rgba = (0..128).flat_map(|i| [i as u8, 90, 200, if there(i) { 255 } else { 0 }]).collect();
        let mut s = Scene {
            textures: vec![Texture { hash: 5, width: 8, height: 16, has_alpha: true, name: String::new(), rgba }],
            materials: vec![Material { name: "cloth".into(), texture: 5, colour: [0; 4], props: Props::parse("frames=2") }],
            meshes: vec![crate::scene::Mesh {
                id: 1,
                positions: vec![[0.0, 2.0, 0.0], [2.0, 2.0, 0.0], [2.0, 3.0, 0.0], [0.0, 3.0, 0.0]],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                face_sizes: vec![4],
                face_material: vec![0],
                corner_pos: vec![0, 1, 2, 3],
                corner_uv: vec![0, 1, 2, 3],
                ..Default::default()
            }],
            nodes: vec![Node { name: "|SR_TRACK|SCENERY|start_flag_1".into(), role: Role::Scenery, mesh: Some(1), matrix: IDENTITY, props: Props::default() }],
            ..Default::default()
        };
        let line = [[0.0, 0.0], [9000.0, 0.0], [9000.0, 9000.0], [0.0, 9000.0]];
        let job = |s: &Scene| Job::new(&crate::world::Builder::new(s, &mut Default::default()).build(), &line, &Coverage::new(&[]), &[]);
        let j = job(&s);
        // (what shows in some frame is looked for apart from what hides in all)
        assert_eq!((j.objects[0].holes.len(), j.objects[0].open.len(), j.objects[0].both), (2, 2, false));
        assert!(j.water.iter().all(|w| w.is_empty()));
        let p = &j.pictures[0];
        assert_eq!((p.width, p.height), (8, 8));
        assert_eq!(p.there, (0..64).map(|i| i % 8 < 4 && i >= 32).collect::<Vec<_>>(), "in both frames");
        // seen from its front, though nothing of it is there in both frames; a still picture as empty is not
        let from = |j: &Job| [20.0, -20.0].map(|z| count(j, [0.0, 2.5, z])[0]).into_iter().max().unwrap();
        for (i, p) in s.textures[0].rgba.chunks_mut(4).enumerate() {
            p[3] = if (i % 8 < 4) == (i < 64) { 255 } else { 0 };
        }
        let j = job(&s);
        assert!(j.pictures[0].there.iter().all(|t| !t));
        assert!(from(&j) >= LEAST, "{}", from(&j));
        s.nodes[0].name += "||lag";
        let j = job(&s);
        assert_eq!((j.objects[0].holes.len(), j.objects[0].open.len(), j.objects[0].both, &j.water[0][..]), (0, 2, true, &[0][..]));
    }

    #[test]
    fn all_four_ways_round_and_through_the_near_plane() {
        // a floor under the eye that goes on for 200 m every way
        let p = |x: f32, z: f32| [x * M, 0.0, z * M];
        let floor = vec![[p(-200.0, -200.0), p(-200.0, 200.0), p(200.0, 200.0)], [p(-200.0, -200.0), p(200.0, 200.0), p(200.0, -200.0)]];
        let post = |x: f32, z: f32| {
            let mut t = wall([x - 0.5, x + 0.5], [0.0, 3.0], z, 1.0);
            t.extend(wall([x - 0.5, x + 0.5], [0.0, 3.0], z, -1.0));
            t.extend(t.clone().iter().map(|t| t.map(|v| [x * M + (v[2] - z * M) , v[1], z * M + (v[0] - x * M)])));
            (t, Vec::new(), false)
        };
        let mut o = vec![(floor, Vec::new(), false)];
        o.extend([(60.0, 0.0), (-60.0, 0.0), (0.0, 60.0), (0.0, -60.0), (40.0, 40.0), (-40.0, 40.0)].map(|(x, z)| post(x, z)));
        // under the floor
        o.push(((wall([-5.0, 5.0], [-10.0, -1.0], 50.0, -1.0)), Vec::new(), false));
        let c = count(&job(o, 1), [0.0, 2.0, 0.0]);
        assert!(c[..7].iter().all(|&n| n > 0) && c[7] == 0, "{c:?}");
        // the floor covers the lower half of each picture up to the horizon
        assert!(c[0] as usize > 4 * SIDE * SIDE * 45 / 100 && (c[0] as usize) < 4 * SIDE * SIDE / 2, "{c:?}");
    }

    #[test]
    fn places_take_what_is_seen_a_little_further_on() {
        // small things and a large one beside a road of 40 places (200 m, closed), hidden from
        // everywhere but one place by walls close to the eyes
        let mut own = vec![0u32; 40];
        own[20] = 0b11;
        let mut j = job(vec![(wall([-1.0, 1.0], [0.0, 2.0], 400.0, -1.0), Vec::new(), false), (wall([-9.0, 9.0], [0.0, 12.0], 400.0, -1.0), Vec::new(), false)], 40);
        let s = j.spread(&own);
        let at = |o: usize| (0..40).filter(|&p| s.sees(p, o)).collect::<Vec<_>>();
        assert_eq!(at(0), (16..=24).collect::<Vec<_>>(), "20 m each way");
        assert_eq!(at(1), (8..=32).collect::<Vec<_>>(), "60 m each way");
        // what is near is there
        j.objects[0].centre = [100.0 * M, 0.0, 10.0 * M];
        let s = j.spread(&[0; 40]);
        assert!((15..=25).all(|p| s.sees(p, 0)) && !s.sees(5, 0) && !s.sees(35, 0));
        // a camera high up looks steeply down on more
        j.near[5] = 100.0 * M;
        assert!(j.spread(&[0; 40]).sees(5, 0) && !j.spread(&[0; 40]).sees(4, 0));
        // the reflections show where the water does
        j.water = [vec![1], vec![0]];
        let mut own = vec![0u32; 40];
        own[35] = 0b10;
        assert!(j.spread(&own).sees(35, 0) && !j.spread(&own).sees(10, 0));
    }

    #[test]
    fn a_table_comes_back_as_it_was() {
        let mut rng = 1u32;
        let mut next = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            rng >> 8
        };
        for objects in [0usize, 1, 31, 32, 33, 5309] {
            let places: Vec<Place> = (0..50).map(|i| Place { at: [i * 1500, -20, i * i], camera: i > 45 }).collect();
            let w = objects.div_ceil(32);
            let mut bits: Vec<u32> = (0..w * places.len()).map(|_| if next() % 3 == 0 { next() & next() } else { 0 }).collect();
            // (long runs of the same)
            bits.iter_mut().skip(w * 10).take(w * 20).for_each(|b| *b = 0);
            let s = Sight { key: 0x1234_5678_9abc_def0, objects, places, bits };
            let b = s.to_bytes();
            assert_eq!(Sight::parse(&b).unwrap(), s);
            assert!(Sight::parse(&b[..b.len() - 1]).is_err() && Sight::parse(&[&b[..], &[0]].concat()).is_err());
            for i in (0..b.len()).step_by(7) {
                let mut c = b.clone();
                c[i] ^= 0x55;
                let _ = Sight::parse(&c);
            }
        }
    }

    #[test]
    fn the_nearest_place_on_the_same_level() {
        let u = UNITS_PER_METRE as i32;
        let place = |x: i32, y: i32, z: i32, camera| Place { at: [x * u, y * u, z * u], camera };
        let s = Sight { key: 0, objects: 0, places: vec![place(0, 0, 0, false), place(5, 0, 0, false), place(3, 8, 2, false), place(4, 4, 6, true)], bits: Vec::new() };
        let at = |x: f64, y: f64, z: f64| s.place([x, y, z].map(|v| v * UNITS_PER_METRE));
        assert_eq!(at(1.0, 2.0, 3.0), Some(0));
        assert_eq!(at(4.0, 2.0, 3.0), Some(1));
        assert_eq!(at(3.0, 10.0, 2.0), Some(2), "on the bridge");
        assert_eq!(at(4.0, 4.0, 6.0), Some(3), "the TV camera");
        assert_eq!(at(4.0, 4.0, 7.0), Some(1), "beside it");
        assert_eq!((at(60.0, 2.0, 0.0), at(0.0, 40.0, 0.0)), (None, None));
    }

    #[test]
    fn a_search_can_be_stopped_and_a_table_is_used_only_for_its_track() {
        let make = || job(vec![(wall([-5.0, 5.0], [0.0, 10.0], 60.0, -1.0), Vec::new(), false)], 30);
        let t = Table::new(make(), None);
        t.stop();
        assert!(t.find(2, &|| {}).is_none() && t.get().is_none());
        let t = Table::new(make(), None);
        let s = t.find(2, &|| {}).unwrap();
        assert!(s.sees(0, 0) && t.get().is_some());
        let b = s.to_bytes();
        assert_eq!(Table::new(make(), Some(&b)).get().as_deref(), Some(&*s));
        let mut other = make();
        other.key = 8;
        assert!(Table::new(other, Some(&b)).get().is_none());
    }
}
