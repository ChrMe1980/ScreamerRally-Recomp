//! TV / replay cameras for a new track that has none of its own (`docs/06-track-editor.md`, "TV
//! cameras"): where they stand and what each does, planned like the pictures of a race on television.
//!
//! The game shows the car from the record nearest to it, seen from above
//! (docs/re/track/data.md, "CAMERASn.MCM"): each camera has its *stretch* of road, and only the places
//! of all of them together say which. So the planner
//!
//! * looks along the whole road for places beside it, never higher than a man on a ladder films from
//!   ([`BESIDE`], [`UP`]): over ground, not in a tree or a house, [`CLEAR`] of everything;
//! * finds what each shows ([`Spot::shows`]): rays to the car on every piece of road around, against all the
//!   track's faces from both sides, trees and people as if they had no holes; how large the car is
//!   in the picture, and how fast it goes by ([`shown`]);
//! * and what is in the picture with it ([`Plan::picture`]): the buildings, gates and bridges
//!   (`crate::landmarks`), how large each is and how much of it is not hidden, best when the car goes by; and
//!   what looks odd: the land's end, a face from behind, the top of a tree;
//! * takes along the lap the row of cameras that shows the car best ([`Plan::row`]), with a value for what makes
//!   it television: the start, the outside of a corner, a tunnel's mouth, changes of height
//!   and side. Every third or fourth one goes with the car, as a third of the originals do; and where no
//!   place shows a landmark, all of them, so much does one cost that stands and shows none ([`BARE`]);
//! * then asks for every place of the road which record is really the nearest (hairpins, a road
//!   over another), and changes what is wrong or can be better ([`Plan::better`]): there each landmark
//!   that the track has only once is worth a camera that shows it ([`ONCE`]).
//!
//! The same track gives the same cameras on every PC: whole coordinates, plain arithmetic and square
//! roots only, and the threads' results in a fixed order.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::border::{self, Coverage};
use crate::data::{Camera, Shot};
use crate::geom::UNITS_PER_METRE;
use crate::landmarks::{self, EDGE, Landmark, Place};
use crate::scene::Scene;
use crate::tunnels::Tunnels;
use crate::world::{Kind, List, World};

type V = [f32; 3];

const M: f32 = UNITS_PER_METRE as f32;
/// Metres of road between two places the car is looked for at.
const STEP: f32 = 4.0;
/// A camera may stand beside every so many of them.
const EVERY: usize = 3;
/// Metres beside the line, and above the road: never higher, or the picture shows what the track was not made
/// to show (the land's end, trees from above).
const BESIDE: [f32; 7] = [6.5, 8.5, 10.5, 13.0, 16.0, 20.0, 24.0];
const UP: [f32; 4] = [1.2, 1.7, 2.3, 2.9];
/// Up to this height a camera is low; and up to this far beside the line it is near.
const LOW: f32 = 1.7;
const NEAR: f32 = 10.5;
/// What each metre above the low ones costs.
const HIGH: f32 = 1.5;
/// Over another part of the road than the one it stands beside it is no higher than this (metres), and this much more
/// per metre it is away.
const OVER: [f32; 2] = [3.0, 0.06];
/// No face is nearer to a camera than this (metres).
const CLEAR: f32 = 1.0;
/// The ground is at most this far below one (metres): beyond a bridge's edge, not beyond the track's.
const GROUND: f32 = 40.0;
/// Nor does it stand nearer than this to the line the cars drive along ...
const APART: f32 = 5.0;
/// ... or, lower than this over it, on ground that can be driven on, or this near to it: a car that
/// runs wide would drive through the picture (metres).
const OVER_CARS: f32 = 2.2;
const AWAY: f32 = 1.2;
/// Places of the road a camera is judged for, before and after the one it stands beside.
const AROUND: usize = 16;
/// Farther away than this (metres) the car is a dot, and is not looked for.
const FAR: f32 = 56.0;
/// The car's size (metres): length, width, height.
pub const CAR: [f32; 3] = [4.0, 1.7, 1.4];
/// The game's focal length for a picture 640 wide; its zoom never changes.
const FOCAL: f32 = 256.0;
/// Metres a second: how fast the car goes by.
const SPEED: f32 = 33.0;
/// What a place of the road is worth whose car is hidden (1: large and clear).
const HIDDEN: f32 = -1.0;
/// Per camera, in places of the road: each change of the picture has its price. Shorter than
/// [`SHORT`] places it costs more.
const CUT: f32 = 4.8;
const SHORT: usize = 11;
/// At most this many records (the game's list).
const MOST: usize = 80;
/// The grid and the start line, in places of the road from the line on: all of it from one camera that stands, and
/// what stands at the line in its picture.
const GRID: [usize; 2] = [9, 4];
/// The game's circling camera: metres from the car, and lowest and highest above the road.
const ROUND: f32 = 1100.0 / M;
/// How high it is over the car on the side `d` (one of [`TURNS`]), as in `Camera::eye`: lowest on two sides of the
/// world, always the same, and highest on the two between.
fn round_up(d: [f32; 2]) -> f32 {
    (440.0 - 440.0 * d[0] * d[1]) / M
}
/// How far from the middle of the road a car may be that a camera goes with (metres): it runs wide, onto the grass.
const WIDE: [f32; 3] = [-4.5, 0.0, 4.5];
/// One that moves is worth this much more: so every third or fourth one does. The next one that moves costs this much when
/// one stands between them, and when none does (more when both do the same).
const MOVES: f32 = 3.0;
const SOON: [f32; 2] = [5.0, 6.0];
const SAME: f32 = 12.0;
/// Farther away than this (metres) no landmark is looked for, and not more than this many from one place.
const VIEW: f32 = 160.0;
const MARKS: usize = 9;
/// What a place of the road is worth more whose picture is full of landmarks, and less when all of it is odd (counted
/// from what is usual on the track, [`Plan::usual`]) ...
const LAND: f32 = 0.6;
const ODD: f32 = 3.0;
/// ... of which this much is left at least: a car in plain view is still better than a hidden one.
const SEEN: f32 = HIDDEN + 0.3;
/// What a camera that stands costs which shows no landmark; none when they fill this part of what they could.
const BARE: f32 = 20.0;
const NEED: f32 = 0.15;
/// What it is worth to show one that there is only once, and for how many places of the road (or for most of what
/// any camera can show of it).
const ONCE: f32 = 8.0;
const LONG: f32 = 4.0;
/// (no more than so many are counted)
const ONLY: usize = 64;
/// The picture (its half width and what it shows above and below its middle, as parts of the distance): that of a
/// screen 4:3, a wider one shows more.
const FRAME: [f32; 3] = [1.2, 1.0, 0.52];
/// Directions around a camera that are looked at, and how much of them one picture shows (its half: cosine).
const WAYS: usize = TURNS.len();
const HALF: f32 = 0.6;
/// Directions all around (x, z): the camera that goes along beside the car is tried in them.
const TURNS: [[f32; 2]; 12] = [[1.0, 0.0], [0.866, 0.5], [0.5, 0.866], [0.0, 1.0], [-0.5, 0.866], [-0.866, 0.5], [-1.0, 0.0], [-0.866, -0.5], [-0.5, -0.866], [0.0, -1.0], [0.5, -0.866], [0.866, -0.5]];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V, k: f32) -> V {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// The square of the distance seen from above.
fn plan(a: V, b: V) -> f32 {
    (a[0] - b[0]) * (a[0] - b[0]) + (a[2] - b[2]) * (a[2] - b[2])
}

/// `f` of 0..n on several threads, the results in order. Few threads for a few: on a busy PC
/// each one is waited for longer than it helps.
pub(crate) fn each<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(n / 3).clamp(1, 12);
    let piece = (n / (8 * threads)).max(1);
    let mut parts: Vec<(usize, Vec<T>)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let from = next.fetch_add(piece, Relaxed);
                if from >= n {
                    return mine;
                }
                mine.push((from, (from..(from + piece).min(n)).map(&f).collect()));
            }
        };
        let jobs: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
        let mut all = work();
        jobs.into_iter().for_each(|j| all.extend(j.join().unwrap()));
        all
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

struct Face {
    a: V,
    u: V,
    v: V,
    /// The landmark it belongs to, counted from 1.
    of: u32,
}

impl Face {
    /// Where the way from `o` along `d` meets it (0..1), and whether its front is seen from there.
    fn hit(&self, o: V, d: V) -> Option<(f32, bool)> {
        let h = cross(d, self.v);
        let det = dot(self.u, h);
        if det == 0.0 {
            return None;
        }
        let k = 1.0 / det;
        let s = sub(o, self.a);
        let u = dot(s, h) * k;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = cross(s, self.u);
        let v = dot(d, q) * k;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = dot(self.v, q) * k;
        (t > 0.0 && t < 1.0).then_some((t, det > 0.0))
    }

    /// The square of its distance from a point.
    fn away(&self, p: V) -> f32 {
        let s = sub(p, self.a);
        let (d1, d2) = (dot(self.u, s), dot(self.v, s));
        let (uu, uv, vv) = (dot(self.u, self.u), dot(self.u, self.v), dot(self.v, self.v));
        let det = uu * vv - uv * uv;
        if det > 0.0 {
            let (b, c) = ((vv * d1 - uv * d2) / det, (uu * d2 - uv * d1) / det);
            if b >= 0.0 && c >= 0.0 && b + c <= 1.0 {
                let e = add(add(s, self.u, -b), self.v, -c);
                return dot(e, e);
            }
        }
        // nearest to one of its sides
        let side = |from: V, d: V| {
            let r = sub(s, from);
            let l = dot(d, d);
            let e = add(r, d, -(if l > 0.0 { (dot(r, d) / l).clamp(0.0, 1.0) } else { 0.0 }));
            dot(e, e)
        };
        side([0.0; 3], self.u).min(side([0.0; 3], self.v)).min(side(self.u, sub(self.v, self.u)))
    }
}

/// Everything that stands around the road, by square of the ground.
struct Solid {
    from: [f32; 2],
    size: [usize; 2],
    start: Vec<u32>,
    items: Vec<u32>,
    /// Per square: its lowest and highest corner.
    tall: Vec<[f32; 2]>,
    faces: Vec<Face>,
    /// Trees and people: middle x, z, radius, foot, top. Inside one nothing may stand.
    crowns: Vec<[f32; 5]>,
}

const SQUARE: f32 = 1500.0;

impl Solid {
    /// What is within `reach` of the road.
    fn new(world: &World, marks: &[Landmark], road: &Road, reach: f32) -> Solid {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &road.at {
            for (k, v) in [p[0], p[2]].into_iter().enumerate() {
                (lo[k], hi[k]) = (lo[k].min(v - reach), hi[k].max(v + reach));
            }
        }
        let mut owner = vec![0; world.objects.len()];
        marks.iter().zip(1..).for_each(|(m, n)| m.objects.iter().for_each(|&o| owner[o] = n));
        const PART: usize = 32;
        let part = |part: usize| {
            let (mut faces, mut crowns) = (Vec::new(), Vec::new());
            let mut corners: Vec<V> = Vec::new();
            for (i, o) in world.objects.iter().enumerate().skip(part * PART).take(PART) {
                let m = &world.models[o.model];
                // (the names the game treats specially, numbered or not: `crate::world`)
                let name = m.name.trim_end_matches(|c: char| c.is_ascii_digit());
                if name.ends_with("reflex") {
                    continue;
                }
                landmarks::corners(world, i, &mut corners);
                let (mut a, mut b) = ([f32::MAX; 3], [f32::MIN; 3]);
                for v in &corners {
                    for k in 0..3 {
                        (a[k], b[k]) = (a[k].min(v[k]), b[k].max(v[k]));
                    }
                }
                if corners.is_empty() || b[0] < lo[0] || b[2] < lo[1] || a[0] > hi[0] || a[2] > hi[1] {
                    continue;
                }
                let half = (b[0] - a[0]).max(b[2] - a[2]) * 0.5;
                if name.ends_with("sprite") {
                    // a picture that turns to the eye: two that cross stand for it
                    let (x, z, w) = (o.pos[0] as f32, o.pos[2] as f32, half);
                    for d in [[w, 0.0], [0.0, w]] {
                        let u = [2.0 * d[0], 0.0, 2.0 * d[1]];
                        let p = [x - d[0], a[1], z - d[1]];
                        let up = [0.0, b[1] - a[1], 0.0];
                        faces.push(Face { a: p, u, v: up, of: 0 });
                        faces.push(Face { a: add(add(p, u, 1.0), up, 1.0), u: u.map(|v| -v), v: up.map(|v| -v), of: 0 });
                    }
                    crowns.push([x, z, w, a[1], b[1]]);
                    continue;
                }
                if o.list == List::Scenery && b[1] - a[1] > 1.2 * M && half < 8.0 * M && m.polys.iter().any(|p| world.materials[p.material as usize].kind == Kind::Cutout) {
                    crowns.push([(a[0] + b[0]) * 0.5, (a[2] + b[2]) * 0.5, half, a[1], b[1]]);
                }
                for p in &m.polys {
                    for k in 1..p.corners.len() - 1 {
                        let t = [p.corners[0], p.corners[k], p.corners[k + 1]].map(|i| corners[i as usize]);
                        faces.push(Face { a: t[0], u: sub(t[1], t[0]), v: sub(t[2], t[0]), of: owner[i] });
                    }
                }
            }
            (faces, crowns)
        };
        let (mut faces, mut crowns) = (Vec::new(), Vec::new());
        for (f, c) in each(world.objects.len().div_ceil(PART), part) {
            faces.extend(f);
            crowns.extend(c);
        }
        Solid::of(faces, crowns, lo, hi)
    }

    fn of(faces: Vec<Face>, crowns: Vec<[f32; 5]>, lo: [f32; 2], hi: [f32; 2]) -> Solid {
        let size = [0, 1].map(|k| ((hi[k] - lo[k]) / SQUARE) as usize + 1);
        let mut s = Solid { from: lo, size, start: vec![0; size[0] * size[1] + 1], items: Vec::new(), tall: vec![[f32::MAX, f32::MIN]; size[0] * size[1]], faces, crowns };
        let spans: Vec<Option<([usize; 4], [f32; 2])>> = each(s.faces.len(), |i| {
            let f = &s.faces[i];
            let p = [[0.0; 3], f.u, f.v];
            let of = |k: usize| (f.a[k] + p.iter().map(|q| q[k]).fold(f32::MAX, f32::min), f.a[k] + p.iter().map(|q| q[k]).fold(f32::MIN, f32::max));
            let ((x0, x1), (y0, y1), (z0, z1)) = (of(0), of(1), of(2));
            if x1 < lo[0] || z1 < lo[1] || x0 > hi[0] || z0 > hi[1] {
                return None;
            }
            Some(([s.square(0, x0), s.square(0, x1), s.square(1, z0), s.square(1, z1)], [y0, y1]))
        });
        let cells = |c: [usize; 4]| (c[2]..=c[3]).flat_map(move |z| (c[0]..=c[1]).map(move |x| z * size[0] + x));
        for (c, y) in spans.iter().flatten() {
            for i in cells(*c) {
                s.start[i + 1] += 1;
                s.tall[i] = [s.tall[i][0].min(y[0]), s.tall[i][1].max(y[1])];
            }
        }
        for i in 1..s.start.len() {
            s.start[i] += s.start[i - 1];
        }
        let mut fill = s.start.clone();
        s.items = vec![0; *s.start.last().unwrap() as usize];
        for (k, span) in spans.iter().enumerate() {
            for i in span.iter().flat_map(|(c, _)| cells(*c)) {
                s.items[fill[i] as usize] = k as u32;
                fill[i] += 1;
            }
        }
        s
    }

    fn square(&self, k: usize, v: f32) -> usize {
        (((v - self.from[k]) / SQUARE).max(0.0) as usize).min(self.size[k] - 1)
    }

    fn within(&self, i: usize) -> impl Iterator<Item = &Face> {
        self.items[self.start[i] as usize..self.start[i + 1] as usize].iter().map(|&f| &self.faces[f as usize])
    }

    /// The faces on the way from `a` to `b`, square by square: `meets` takes each with its place on the way (0..1)
    /// and whether its front is seen, and says how far on it is still to be looked.
    fn way(&self, a: V, b: V, mut meets: impl FnMut(&Face, f32, bool) -> f32) {
        let d = sub(b, a);
        let (mut x, mut z) = (self.square(0, a[0]), self.square(1, a[2]));
        let to = (self.square(0, b[0]), self.square(1, b[2]));
        // how far along the way the next square begins, each way
        let next = |k: usize, i: usize, d: f32, o: f32| if d == 0.0 { f32::MAX } else { (self.from[k] + (i + (d > 0.0) as usize) as f32 * SQUARE - o) / d };
        let (mut tx, mut tz) = (next(0, x, d[0], a[0]), next(1, z, d[2], a[2]));
        let (sx, sz) = (if d[0] == 0.0 { f32::MAX } else { SQUARE / d[0].abs() }, if d[2] == 0.0 { f32::MAX } else { SQUARE / d[2].abs() });
        let (mut t, mut on) = (0.0, 1.0);
        for _ in 0..self.size[0] + self.size[1] + 2 {
            let end = tx.min(tz).min(1.0);
            let i = z * self.size[0] + x;
            let (y0, y1) = (a[1] + d[1] * t, a[1] + d[1] * end);
            if y0.min(y1) <= self.tall[i][1] + 1.0 && y0.max(y1) >= self.tall[i][0] - 1.0 {
                for f in self.within(i) {
                    if let Some(h) = f.hit(a, d).filter(|h| h.0 < on) {
                        on = meets(f, h.0, h.1);
                        if on <= 0.0 {
                            return;
                        }
                    }
                }
            }
            if (x, z) == to || end >= on {
                break;
            }
            t = end;
            if tx < tz {
                x = if d[0] > 0.0 { x + 1 } else { x.wrapping_sub(1) };
                tx += sx;
            } else {
                z = if d[2] > 0.0 { z + 1 } else { z.wrapping_sub(1) };
                tz += sz;
            }
            if x >= self.size[0] || z >= self.size[1] {
                break;
            }
        }
    }

    /// The first face on the way from `a` to `b` (0..1; seen from its front).
    fn first(&self, a: V, b: V) -> Option<(f32, bool)> {
        let mut best = None;
        self.way(a, b, |_, t, front| {
            best = Some((t, front));
            t
        });
        best
    }

    /// Nothing is on the way, but for the faces of one landmark.
    fn free_but(&self, a: V, b: V, of: u32) -> bool {
        let mut free = true;
        self.way(a, b, |f, _, _| {
            free = of != 0 && f.of == of;
            free as u8 as f32
        });
        free
    }

    fn free(&self, a: V, b: V) -> bool {
        self.free_but(a, b, 0)
    }

    /// What the game draws at the end of a way that goes down: 0 a face; 1 nothing, there the land ends; less when what
    /// stands before it is seen from its back, which is not drawn (a house open behind, a wall).
    fn odd(&self, a: V, b: V) -> f32 {
        let (mut front, mut back) = (1.0f32, 1.0f32);
        self.way(a, b, |_, t, f| {
            if f {
                front = t;
            } else {
                back = back.min(t);
            }
            front
        });
        // (the two sides of one face are at the same place)
        if front == 1.0 { 1.0 } else if back < front - 0.004 { 0.35 } else { 0.0 }
    }

    /// No face is within `r` of a place.
    fn clear(&self, p: V, r: f32) -> bool {
        let (x, z) = ([self.square(0, p[0] - r), self.square(0, p[0] + r)], [self.square(1, p[2] - r), self.square(1, p[2] + r)]);
        (z[0]..=z[1]).all(|z| (x[0]..=x[1]).all(|x| self.within(z * self.size[0] + x).all(|f| f.away(p) >= r * r)))
    }

    /// A camera can stand there: the ground's upper side is below, nothing is near, and it is in no tree.
    fn stands(&self, p: V, crowns: &[[f32; 5]]) -> bool {
        self.first(p, add(p, [0.0, -1.0, 0.0], GROUND * M)).is_some_and(|(_, front)| front)
            && crowns.iter().all(|c| p[1] < c[3] || p[1] > c[4] + 0.5 * M || (p[0] - c[0]) * (p[0] - c[0]) + (p[2] - c[1]) * (p[2] - c[1]) > (c[2] + 0.8 * M) * (c[2] + 0.8 * M))
            && self.clear(p, CLEAR * M)
    }
}

/// The road the car takes: a place every [`STEP`] metres of the AI line.
struct Road {
    at: Vec<V>,
    /// The way it goes there, and the way to the right of it (x, z).
    ahead: Vec<[f32; 2]>,
    /// How much it turns from 20 m before to 20 m after (the sine of it; to the right: more than 0).
    bend: Vec<f32>,
    inside: Vec<bool>,
}

impl Road {
    fn new(line: &[[f64; 2]], cover: &Coverage, tunnels: &Tunnels) -> Road {
        // (not `derive::resample`: it measures with a function that is the PC's own)
        let ways: Vec<f64> = (0..line.len()).map(|i| (line[i], line[(i + 1) % line.len()])).map(|(a, b)| ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()).collect();
        let long: f64 = ways.iter().sum();
        // (a place a metre: the road's height is followed step by step)
        let per = STEP as usize;
        let n = ((long / (STEP * M) as f64).round() as usize).max(2 * AROUND + 8);
        let (mut i, mut before) = (0, 0.0);
        let fine: Vec<[f64; 2]> = (0..n * per)
            .map(|k| {
                let s = long * k as f64 / (n * per) as f64;
                while i + 1 < line.len() && before + ways[i] < s {
                    before += ways[i];
                    i += 1;
                }
                let (a, b) = (line[i], line[(i + 1) % line.len()]);
                let t = if ways[i] > 0.0 { ((s - before) / ways[i]).min(1.0) } else { 0.0 };
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            })
            .collect();
        let y = border::line_heights(&fine, cover);
        let at = (0..n).map(|k| [fine[k * per][0], y[k * per], fine[k * per][1]].map(|v| v.round() as f32)).collect();
        Road::of(at, |p| tunnels.depth(p).is_some_and(|d| d.at(p) > 0.0))
    }

    fn of(at: Vec<V>, inside: impl Fn([f64; 3]) -> bool) -> Road {
        let n = at.len();
        let way = |i: usize, k: usize| {
            let (a, b) = (at[(i + n - k) % n], at[(i + k) % n]);
            let d = [b[0] - a[0], b[2] - a[2]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
            [d[0] / l, d[1] / l]
        };
        let ahead: Vec<[f32; 2]> = (0..n).map(|i| way(i, 2.min(n / 4))).collect();
        let bend = (0..n)
            .map(|i| {
                let (a, b) = (ahead[(i + n - 5) % n], ahead[(i + 5) % n]);
                let sine = a[1] * b[0] - a[0] * b[1];
                if a[0] * b[0] + a[1] * b[1] > 0.0 { sine } else { sine.signum() }
            })
            .collect();
        let inside = at.iter().map(|p| inside(p.map(|v| v as f64))).collect();
        Road { at, ahead, bend, inside }
    }

    fn len(&self) -> usize {
        self.at.len()
    }

    /// Metres to the right of the road's middle, and above it.
    fn beside(&self, i: usize, right: f32, up: f32) -> V {
        let (p, f) = (self.at[i], self.ahead[i]);
        // (the game's x runs the other way than on a map)
        [p[0] + f[1] * right * M, p[1] + up * M, p[2] - f[0] * right * M]
    }

    /// From one place to another the short way round.
    fn between(&self, from: usize, to: usize) -> isize {
        let (n, d) = (self.len() as isize, to as isize - from as isize);
        if d > n / 2 {
            d - n
        } else if d < -(n / 2) {
            d + n
        } else {
            d
        }
    }
}

/// The direction seen from above (x, z).
fn level(d: V) -> [f32; 2] {
    let l = (d[0] * d[0] + d[2] * d[2]).sqrt().max(1.0);
    [d[0] / l, d[2] / l]
}

/// How good the picture of a car is, from its distance (metres) and the sine of the angle between the
/// view and its way: 1 for a large one, 0 for a small one that comes straight on from 44 m; less
/// where it is by before the eye has found it.
fn shown(d: f32, sine: f32) -> f32 {
    let wide = CAR[0] * sine + CAR[1] * (1.0 - sine * sine).max(0.0).sqrt();
    let size = FOCAL * (wide * CAR[2]).sqrt() / d;
    let large = ((size - 9.0) / 17.0).min(1.0) - (12.0 - size).max(0.0) * 0.15;
    large - (SPEED * sine / d - 3.6).max(0.0) * 0.25
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    /// Stands and looks at the car.
    Stands,
    /// Circles it.
    Rounds,
    /// Goes along with it, always on this side of it (one of [`TURNS`]).
    Goes(usize),
}

/// A landmark as it shows from a place.
struct Mark {
    /// Which one.
    of: usize,
    /// The ways to those of its points that nothing hides; and what part of all its points one is.
    seen: Vec<V>,
    part: f32,
    /// 1 when it is large enough to be known at once, 0 for a dot.
    large: f32,
    /// How far away it is.
    away: f32,
}

/// What there is to see from a place, wherever the car is.
struct Look {
    marks: Vec<Mark>,
    /// Per direction (of [`TURNS`]): how much of the ground there is odd.
    odd: [f32; WAYS],
}

/// Sums of what a camera shows at the places of the road, from [`AROUND`] before its own to as many after.
type Sums = [f32; 2 * AROUND + 2];

fn sums(of: &[f32; 2 * AROUND + 1]) -> Sums {
    let mut sums = [0.0; 2 * AROUND + 2];
    of.iter().enumerate().for_each(|(i, v)| sums[i + 1] = sums[i] + v);
    sums
}

/// The sum from place `a` to before `b`, counted from the camera's own; `else_` for each beyond them.
fn part(sums: &Sums, a: isize, b: isize, else_: f32) -> f32 {
    let all = AROUND as isize;
    let (from, to) = (a.max(-all), b.min(all + 1));
    if to <= from {
        return else_ * (b - a) as f32;
    }
    sums[(to + all) as usize] - sums[(from + all) as usize] + else_ * ((b - a) - (to - from)) as f32
}

/// A place a camera could have.
struct Spot {
    at: V,
    /// The place of the road it stands beside.
    road: usize,
    does: Does,
    /// Low (0) or higher (1; 2: it moves); and on which side.
    height: u8,
    right: bool,
    /// What it is worth whatever it shows.
    more: f32,
    /// How good each place of the road is seen, from [`AROUND`] before to as many after, and what of landmarks
    /// is in the picture with the car (0..1); and their sums.
    shows: [f32; 2 * AROUND + 1],
    lands: [f32; 2 * AROUND + 1],
    shown: Sums,
    landed: Sums,
    /// The landmarks there are only once ([`Plan::once`]) with how well each shows.
    once: Vec<(usize, [f32; 2 * AROUND + 1])>,
    /// The same for other parts of the road that are near.
    others: Vec<(u32, f32, f32)>,
    /// How much of each picture is odd, of the places in `shows` and in `others`.
    odd: Vec<f32>,
}

impl Spot {
    fn new(at: V, road: usize, does: Does, height: u8, right: bool, more: f32, shows: [f32; 2 * AROUND + 1], lands: [f32; 2 * AROUND + 1]) -> Spot {
        Spot { at, road, does, height, right, more, shows, lands, shown: sums(&shows), landed: sums(&lands), once: Vec::new(), others: Vec::new(), odd: Vec::new() }
    }

    fn stands(&self) -> bool {
        self.does == Does::Stands
    }

    /// The sum of what it shows from place `a` to before `b`, counted from its own.
    fn sum(&self, a: isize, b: isize) -> f32 {
        part(&self.shown, a, b, HIDDEN)
    }

    /// The same for its half of a stretch, with what it costs when no landmark is in it.
    fn half(&self, a: isize, b: isize, bare: f32) -> f32 {
        self.sum(a, b) - if self.stands() { 0.5 * short_of(bare, part(&self.landed, a, b, 0.0), b - a) } else { 0.0 }
    }

    /// How good it shows a place of the road, and with what of landmarks.
    fn view(&self, road: &Road, place: usize) -> (f32, f32) {
        let k = road.between(self.road, place) + AROUND as isize;
        match self.shows.get(k as usize) {
            Some(v) if k >= 0 => (*v, self.lands[k as usize]),
            _ => self.others.iter().find(|o| o.0 as usize == place).map_or((HIDDEN, 0.0), |o| (o.1, o.2)),
        }
    }
}

/// What a stretch of `long` places costs with this much of landmarks in it.
fn short_of(bare: f32, lands: f32, long: isize) -> f32 {
    bare * (1.0 - (lands / (NEED * long.max(1) as f32)).min(1.0))
}

struct Plan<'a> {
    road: Road,
    solid: Solid,
    marks: Vec<Landmark>,
    /// The number of those there are only once among themselves; and how long each has to be shown.
    once: Vec<Option<usize>>,
    long: Vec<f32>,
    /// [`BARE`]; nothing on a track without any landmark.
    bare: f32,
    /// How high over ground that can be driven on a place is (metres), if it is over any on its level.
    driven: &'a (dyn Fn(V) -> Option<f32> + Sync),
    spots: Vec<Spot>,
    /// The spots beside each [`EVERY`]th place.
    of: Vec<std::ops::Range<usize>>,
}

impl<'a> Plan<'a> {
    fn new(road: Road, solid: Solid, marks: Vec<Landmark>, driven: &'a (dyn Fn(V) -> Option<f32> + Sync)) -> Plan<'a> {
        let stations = road.len() / EVERY;
        let mut count = 0..;
        let once: Vec<Option<usize>> = marks.iter().map(|m| m.once.then(|| count.next().unwrap())).collect();
        let bare = if marks.is_empty() { 0.0 } else { BARE };
        let mut plan = Plan { road, solid, marks, long: vec![0.0; once.iter().flatten().count().min(ONLY)], once, bare, driven, spots: Vec::new(), of: Vec::with_capacity(stations) };
        let mut stand = each(stations, |s| plan.stands(s * EVERY));
        plan.usual(&mut stand);
        for (a, b) in stand.into_iter().zip(plan.moving(stations)) {
            let from = plan.spots.len();
            plan.spots.extend(a.into_iter().chain(b));
            plan.of.push(from..plan.spots.len());
        }
        for (of, v) in plan.spots.iter().flat_map(|s| &s.once).filter(|o| o.0 < ONLY) {
            plan.long[*of] = plan.long[*of].max(0.75 * v.iter().sum::<f32>());
        }
        plan
    }

    /// Takes from what each camera shows what looks odd in it. Where the ground is no more than a strip beside the road,
    /// the land's end is in every picture: only what is more than in half of them counts, or nothing would stand there.
    fn usual(&self, stand: &mut [Vec<Spot>]) {
        let mut all: Vec<f32> = stand.iter().flatten().flat_map(|s| s.shows.iter().zip(&s.odd).filter(|(v, _)| **v > HIDDEN).map(|(_, odd)| *odd)).collect();
        all.sort_by(f32::total_cmp);
        let usual = all.get(all.len() / 2).copied().unwrap_or(0.0);
        for s in stand.iter_mut().flatten() {
            for (v, odd) in s.shows.iter_mut().chain(s.others.iter_mut().map(|o| &mut o.1)).zip(&s.odd).filter(|(v, _)| **v > HIDDEN) {
                *v = (*v - ODD * (odd - usual).max(0.0)).max(SEEN);
            }
            s.shown = sums(&s.shows);
        }
    }

    /// The cameras of the lap, in its order: numbers of [`Plan::spots`].
    fn best(&self) -> Vec<usize> {
        self.turns(self.better(self.fewer(self.row())))
    }

    /// A car may come through a camera at `p`.
    fn in_the_way(&self, p: V) -> bool {
        let near = [[0.0, 0.0], [1.0, 0.0], [0.7, 0.7], [0.0, 1.0], [-0.7, 0.7], [-1.0, 0.0], [-0.7, -0.7], [0.0, -1.0], [0.7, -0.7f32]];
        near.iter().any(|d| (self.driven)([p[0] + d[0] * AWAY * M, p[1], p[2] + d[1] * AWAY * M]).is_some_and(|h| h < OVER_CARS))
    }

    /// The nearest place beside the road at `i` where no car's middle ever is: there is the record of a
    /// camera that goes with the car. (The game leaves out a record that the car is exactly at, and shows
    /// the next one's picture for that step.)
    fn off_the_road(&self, i: usize) -> V {
        let far = |side: f32| (6..60).map(|k| k as f32 * 0.5).find(|x| (self.driven)(self.road.beside(i, side * x, 1.5)).is_none()).unwrap_or(30.0);
        let (left, right) = (far(-1.0), far(1.0));
        self.road.beside(i, if left < right { -left } else { right }, 1.5).map(|v| v.round())
    }

    /// How well a camera at `p` shows the car at a place of the road. In turn the car is low, or
    /// left and right of the line, or a little higher.
    fn sees(&self, p: V, i: usize) -> f32 {
        let good = self.good(p, i);
        let (x, y) = [(0.0, 0.35), (-2.2, 0.8), (0.0, 1.2), (2.2, 0.8)][i % 4];
        if good > HIDDEN && self.solid.free(p, self.road.beside(i, x, y)) { good } else { HIDDEN }
    }

    /// A camera at `p` looks down on this place of another part of the road, a lower leg of a hairpin.
    fn above(&self, p: V, i: usize) -> bool {
        let q = self.road.at[i];
        (p[1] - q[1]) / M > OVER[0] + OVER[1] * plan(p, q).sqrt() / M
    }

    /// How good the picture is with nothing in the way.
    fn good(&self, p: V, i: usize) -> f32 {
        let d = sub(self.road.beside(i, 0.0, 0.7), p);
        let l = dot(d, d).sqrt() / M;
        // (on another level of the road, or from far above)
        if l > FAR || -d[1] / M > 4.0 + 0.12 * l {
            return HIDDEN;
        }
        let f = self.road.ahead[i];
        let along = (d[0] * f[0] + d[2] * f[1]) / (l * M);
        // (from above only where the road falls away)
        let steep = (-d[1] / (l * M) - 0.3).max(0.0) * 2.0;
        (shown(l, (1.0 - along * along).max(0.0).sqrt()) - steep).max(HIDDEN)
    }

    /// What there is to see from `p`: of these landmarks and trees, and of the ground in the directions a picture of
    /// these places of the road shows.
    fn look(&self, p: V, marks: &[usize], crowns: &[[f32; 5]], places: impl Iterator<Item = usize> + Clone) -> Look {
        let ahead = |k: usize| level(sub(self.road.at[k], p));
        let mut near: Vec<(f32, Mark)> = Vec::with_capacity(marks.len());
        for &of in marks {
            let m = &self.marks[of];
            let away = plan(p, m.middle()).sqrt() / M;
            // (in the middle of a gate or on a bridge it is as if some way off)
            let wide = plan(m.lo, m.hi).sqrt() / M;
            let seems = m.fills.sqrt() / away.max(0.25 * wide).max(4.0);
            let large = ((seems - 0.08) / 0.32).clamp(0.0, 1.0);
            if large > 0.0 && away < VIEW {
                near.push((large * m.worth, Mark { of, seen: Vec::new(), part: 1.0 / m.points.len() as f32, large, away }));
            }
        }
        near.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.of.cmp(&b.1.of)));
        near.truncate(MARKS);
        let mut marks: Vec<Mark> = near.into_iter().map(|m| m.1).collect();
        marks.retain_mut(|m| {
            let points = &self.marks[m.of].points;
            m.seen = points.iter().filter(|q| self.solid.free_but(p, **q, m.of as u32 + 1)).map(|q| sub(*q, p)).collect();
            // a wall just before the camera is no building
            if points.iter().any(|q| dot(sub(*q, p), sub(*q, p)) < (7.0 * M) * (7.0 * M)) {
                m.large *= 0.4;
            }
            !m.seen.is_empty()
        });
        let mut odd = [0.0; WAYS];
        let up = self.solid.first(p, add(p, [0.0, -1.0, 0.0], GROUND * M)).map_or(GROUND, |h| h.0 * GROUND);
        // level ground is met before the 120 m are over, from however high
        let falls = [(up + 1.0) / 120.0, 0.1f32.max((up + 4.0) / 120.0), 0.3];
        for (i, odd) in odd.iter_mut().enumerate() {
            let d = TURNS[i];
            if !places.clone().any(|k| ahead(k)[0] * d[0] + ahead(k)[1] * d[1] > HALF) {
                continue;
            }
            *odd = falls.iter().map(|f| self.solid.odd(p, add(p, [d[0], -f, d[1]], 120.0 * M))).sum::<f32>() / 3.0;
            // the tops of trees from above: flat cards that cross
            for c in crowns.iter().filter(|c| c[4] < p[1] - 0.7 * M) {
                let to = sub([c[0], c[4], c[1]], p);
                let (l, far) = (level(to), (to[0] * to[0] + to[2] * to[2]).sqrt());
                if l[0] * d[0] + l[1] * d[1] > 0.965 && far < 45.0 * M && -to[1] > 0.1 * far && self.solid.free(p, [c[0], c[4] + 0.2 * M, c[1]]) {
                    *odd = (*odd + 0.5).min(1.0);
                }
            }
        }
        Look { marks, odd }
    }

    /// Of a picture from `p` of a car at a place of the road: how much landmarks fill it (0..1) and how much of it is
    /// odd; `each` is told how well each landmark shows.
    fn picture(&self, look: &Look, p: V, i: usize, mut each: impl FnMut(usize, f32)) -> (f32, f32) {
        // (the game aims at the car's origin, on the road)
        let d = sub(self.road.at[i], p);
        let l = dot(d, d).sqrt().max(1.0);
        let f = d.map(|v| v / l);
        let h = level(d);
        let up = cross([h[1], 0.0, -h[0]], f).map(|v| v * if h[0] * h[0] + h[1] * h[1] > 0.0 { 1.0 } else { 0.0 });
        let up = if up[1] < 0.0 { up.map(|v| -v) } else { up };
        let there = |v: &V| {
            let (x, y, z) = (v[0] * h[1] - v[2] * h[0], dot(*v, up), dot(*v, f));
            z > 0.0 && x.abs() < FRAME[0] * z && (-FRAME[2] * z..FRAME[1] * z).contains(&y)
        };
        let mut left = 1.0;
        for m in &look.marks {
            let part = m.seen.iter().filter(|v| there(v)).count() as f32 * m.part;
            // before the car it is less than behind it
            let before = if m.away * M < 0.8 * l { 0.7 } else { 1.0 };
            let v = m.large * before * (1.3 * part).min(1.0);
            if v > 0.0 {
                each(m.of, v);
                left *= 1.0 - self.marks[m.of].worth * v;
            }
        }
        let (mut sum, mut all) = (0.0, 0.0);
        for (i, odd) in look.odd.iter().enumerate() {
            let d = TURNS[i];
            if d[0] * h[0] + d[1] * h[1] > HALF {
                (sum, all) = (sum + odd, all + 1.0);
            }
        }
        (1.0 - left, sum / f32::max(all, 1.0))
    }

    /// The places for cameras beside place `i` of the road: the best one on each side, low and higher, near and far.
    fn stands(&self, i: usize) -> Vec<Spot> {
        let (road, n) = (&self.road, self.road.len());
        let mut best: [Option<(f32, V)>; 8] = [None; 8];
        // what is near: of the road, of the trees, of landmarks
        let from = road.at[i];
        let round: Vec<V> = road.at.iter().filter(|q| plan(from, **q) < (40.0 * M) * (40.0 * M)).copied().collect();
        let crowns: Vec<[f32; 5]> = self.solid.crowns.iter().filter(|c| plan(from, [c[0], 0.0, c[1]]) < (60.0 * M) * (60.0 * M)).copied().collect();
        let marks: Vec<usize> = (0..self.marks.len()).filter(|&k| plan(from, self.marks[k].middle()) < (VIEW * M) * (VIEW * M)).collect();
        let mut look = |right: f32, up: f32| {
            let p = road.beside(i, right, up).map(|v| v.round());
            // (inside a corner: beside another place)
            let near = |k: usize| plan(p, road.at[k]);
            let own = near(i);
            if [3, 6].iter().any(|k| near((i + k) % n).min(near((i + n - k) % n)) < own) {
                return;
            }
            let apart = (APART * M) * (APART * M);
            if round.iter().any(|q| plan(p, *q) < apart && (p[1] - q[1]).abs() < 4.5 * M) {
                return;
            }
            // (no looking when it would not be better than another even with nothing in the way)
            let slot = &mut best[4 * (up > LOW) as usize + 2 * (right.abs() > NEAR) as usize + (right > 0.0) as usize];
            let least = slot.map_or(0.5, |b| b.0);
            let every = |f: &dyn Fn(usize) -> f32| (0..AROUND).step_by(2).flat_map(|k| [(i + k) % n, (i + n - k) % n]).skip(1).map(f).sum::<f32>();
            if every(&|k| self.good(p, k).max(0.0)) <= least || self.in_the_way(p) || !self.solid.stands(p, &crowns) {
                return;
            }
            // along the road each way until the car is hidden
            let mut sum = self.sees(p, i);
            for ahead in [true, false] {
                let mut gone = 0;
                for k in (2..=AROUND - 2).step_by(2) {
                    let v = self.sees(p, if ahead { (i + k) % n } else { (i + n - k) % n });
                    gone += (v == HIDDEN) as i32;
                    if gone > 1 {
                        break;
                    }
                    sum += v;
                }
            }
            sum -= 0.5 * HIGH * (up - LOW).max(0.0);
            if sum > least {
                *slot = Some((sum, p));
            }
        };
        for side in [-1.0, 1.0] {
            for x in BESIDE {
                UP.iter().for_each(|&y| look(side * x, y));
            }
        }
        best.iter().enumerate().filter_map(|(k, b)| Some(self.spot(i, b.as_ref()?.1, (k / 4) as u8, k % 2 == 1, &marks, &crowns))).collect()
    }

    /// All that a standing camera at `p` shows.
    fn spot(&self, i: usize, p: V, height: u8, right: bool, marks: &[usize], crowns: &[[f32; 5]]) -> Spot {
        let (road, n) = (&self.road, self.road.len());
        let place = |k: usize| (i + n + k - AROUND) % n;
        let mut shows: [f32; 2 * AROUND + 1] = std::array::from_fn(|k| self.sees(p, place(k)));
        // where another part of the road is near, over or under it too
        let reach = (FAR * M) * (FAR * M);
        let mut others: Vec<(u32, f32, f32)> = (0..n).filter(|&k| road.between(i, k).unsigned_abs() > AROUND && plan(p, road.at[k]) < reach).map(|k| (k as u32, if self.above(p, k) { HIDDEN } else { self.sees(p, k) }, 0.0)).collect();
        let sees: Vec<usize> = (0..shows.len()).filter(|&k| shows[k] > HIDDEN).map(place).chain(others.iter().filter(|o| o.1 > HIDDEN).map(|o| o.0 as usize)).collect();
        let look = self.look(p, marks, crowns, sees.iter().copied());
        // landmarks count most when the car goes by
        let with = |car: f32| (0.1 + 0.9 * car).clamp(0.1, 1.0);
        let (mut lands, mut once) = ([0.0; 2 * AROUND + 1], Vec::<(usize, [f32; 2 * AROUND + 1])>::new());
        let mut odds = vec![0.0; shows.len() + others.len()];
        for k in 0..shows.len() {
            if shows[k] > HIDDEN {
                let car = with(shows[k]);
                let (land, odd) = self.picture(&look, p, place(k), |of, v| {
                    if let Some(of) = self.once[of] {
                        let at = once.iter().position(|o| o.0 == of).unwrap_or_else(|| {
                            once.push((of, [0.0; 2 * AROUND + 1]));
                            once.len() - 1
                        });
                        once[at].1[k] = v * car;
                    }
                });
                lands[k] = land * car;
                shows[k] += LAND * lands[k];
                odds[k] = odd;
            }
        }
        for (o, odds) in others.iter_mut().zip(&mut odds[shows.len()..]).filter(|(o, _)| o.1 > HIDDEN) {
            let (land, odd) = self.picture(&look, p, o.0 as usize, |_, _| {});
            o.2 = land * with(o.1);
            o.1 += LAND * o.2;
            *odds = odd;
        }
        // on the outside of a corner, where the car comes towards it; in the inside it stays near anyway
        let bend = (0..5).map(|k| road.bend[(i + n + 3 * k - 6) % n]).fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
        let corner = if bend.abs() > 0.35 && (bend > 0.0) != right { 1.6 } else { 0.0 };
        // before a tunnel's mouth, looking at it
        let mouth = (1..=6).any(|k| road.inside[(i + k) % n] || road.inside[(i + n - k) % n]) && !road.inside[i];
        let mut s = Spot::new(p, i, Does::Stands, height, right, corner + if mouth { 1.0 } else { 0.0 } - HIGH * ((p[1] - road.at[i][1]) / M - LOW).max(0.0), shows, lands);
        (s.once, s.others, s.odd) = (once, others, odds);
        s
    }

    /// The row of cameras, from the one at the start round to it again, that shows the car best when each
    /// shows it from halfway after the one before it.
    fn row(&self) -> Vec<usize> {
        let (n, m) = (self.road.len(), self.of.len());
        // the start: the grid stands up to 37 m before the line
        let begin = |s: &Spot| s.sum(self.road.between(s.road, n - 10), self.road.between(s.road, 0)) + 0.6 * s.sum(self.road.between(s.road, 0), self.road.between(s.road, 0) + 8) + s.more - short_of(self.bare, part(&s.landed, self.road.between(s.road, n - 10), self.road.between(s.road, 8), 0.0), 18);
        let first = (0..6.min(m)).flat_map(|k| self.of[k].clone()).filter(|&i| self.spots[i].stands()).max_by(|&a, &b| begin(&self.spots[a]).total_cmp(&begin(&self.spots[b])).then(b.cmp(&a)));
        let first = first.unwrap_or(self.of[0].start);
        let station = self.spots[first].road / EVERY;
        // per spot and how many stand since the last one that moved (2: or more): the sum so far, and from where
        let mut best = vec![[(f32::MIN, usize::MAX, 0u8); 3]; self.spots.len()];
        best[first][1].0 = 0.0;
        let mut last = (f32::MIN, 0, 0);
        // (cameras stand 8 to 26 places apart)
        let shortest = 8usize.div_ceil(EVERY);
        for k in shortest..=m {
            let here = (station + k) % m;
            let to: Vec<usize> = if k == m { vec![first] } else { self.of[here].clone().collect() };
            for j in to {
                let b = &self.spots[j];
                for back in shortest..=(26 / EVERY).min(k) {
                    let from = (station + k - back) % m;
                    for i in if back == k { first..first + 1 } else { self.of[from].clone() } {
                        if best[i].iter().all(|s| s.0 == f32::MIN) || (i == first) != (back == k) {
                            continue;
                        }
                        let a = &self.spots[i];
                        let far = (b.road + n - a.road - 1) % n + 1;
                        if far > if a.stands() && b.stands() { 22 } else { 27 } {
                            continue;
                        }
                        let its = |x: usize| {
                            let p = self.road.at[(a.road + x) % n];
                            plan(p, b.at) < plan(p, a.at)
                        };
                        let mut cut = far / 2;
                        while cut < far && !its(cut) {
                            cut += 1;
                        }
                        while cut > 1 && its(cut - 1) {
                            cut -= 1;
                        }
                        let cut = cut as isize;
                        let worth = a.half(0, cut, self.bare) + b.half(cut - far as isize, 0, self.bare) + b.more - CUT - self.alike(a, b);
                        for c in 0..3 {
                            let was = best[i][c].0;
                            if was == f32::MIN {
                                continue;
                            }
                            let (now, less) = if b.stands() { ((c + 1).min(2), 0.0) } else { (0, self.soon(c)) };
                            let v = was + worth - less;
                            if k == m {
                                if v > last.0 {
                                    last = (v, i, c);
                                }
                            } else if v > best[j][now].0 {
                                best[j][now] = (v, i, c as u8);
                            }
                        }
                    }
                }
            }
        }
        let mut row = vec![first];
        let (mut i, mut c) = (last.1, last.2);
        while last.0 > f32::MIN && i != first {
            row.push(i);
            (i, c) = (best[i][c].1, best[i][c].2 as usize);
        }
        row[1..].reverse();
        row
    }

    /// What it costs to show two pictures of the same kind one after the other.
    fn alike(&self, a: &Spot, b: &Spot) -> f32 {
        match (a.does, b.does) {
            (Does::Stands, Does::Stands) => (if a.height == b.height { 1.0 } else { 0.0 }) + if a.right == b.right { 1.0 } else { 0.0 },
            (Does::Rounds, Does::Rounds) | (Does::Goes(_), Does::Goes(_)) => SAME,
            _ => 0.0,
        }
    }

    /// What one that moves costs when so many have stood since the last one.
    fn soon(&self, stood: usize) -> f32 {
        // (where there is nothing to show but trees it takes the place of one that stands)
        match stood {
            0 => SOON[0] + SOON[1],
            1 => SOON[0],
            _ => 0.0,
        }
    }

    /// What a row of cameras is really worth: at every place of the road the nearest record shows the car.
    fn worth(&self, near: &[usize], count: usize) -> f32 {
        let n = near.len();
        let begin = (0..n).find(|&k| near[k] != near[(k + n - 1) % n]).unwrap_or(0);
        let mut sum = -CUT * count as f32;
        let (mut k, mut since) = (0, 2);
        let mut once = [0.0f32; ONLY];
        // the start line and the grid before it (up to 37 m): from a camera that stands
        for k in n - GRID[0]..n + GRID[1] {
            let spot = &self.spots[near[k % n]];
            sum += if spot.stands() { 0.6 + spot.view(&self.road, k % n).1 } else { 0.0 } - if near[k % n] != near[(k + 1) % n] { 6.0 } else { 0.0 };
        }
        let mut before: Option<usize> = None;
        let mut had: Vec<usize> = Vec::with_capacity(count);
        let round = |k: usize| if begin + k < n { begin + k } else { begin + k - n };
        while k < n {
            let s = near[round(k)];
            let spot = &self.spots[s];
            let (from, mut long, mut lands) = (round(k), 0, 0.0);
            while k < n && near[round(k)] == s {
                let (good, land) = spot.view(&self.road, round(k));
                (sum, lands) = (sum + good, lands + land);
                long += 1;
                k += 1;
            }
            sum -= SHORT.saturating_sub(long) as f32 * 0.9;
            sum -= long.saturating_sub(if spot.stands() { 24 } else { 30 }) as f32;
            if !had.contains(&s) {
                had.push(s);
                sum += spot.more;
            }
            if let Some(b) = before {
                sum -= self.alike(&self.spots[b], spot);
            }
            if spot.stands() {
                since += 1;
                sum -= short_of(self.bare, lands, long as isize);
                let a = self.road.between(spot.road, from) + AROUND as isize;
                for (of, v) in spot.once.iter().filter(|o| o.0 < ONLY) {
                    let its = |x: isize| x.clamp(0, v.len() as isize) as usize;
                    once[*of] = once[*of].max(v[its(a)..its(a + long as isize)].iter().sum());
                }
            } else {
                sum -= self.soon(since);
                since = 0;
            }
            before = Some(s);
        }
        sum + once.iter().zip(&self.long).map(|(v, long)| ONCE * (v / long.clamp(1.0, LONG)).min(1.0)).sum::<f32>()
    }

    /// The nearest record for each place of the road, as the game finds it (docs/re/track/data.md), and the next one.
    fn nearest(&self, row: &[usize]) -> Vec<[(f32, usize); 2]> {
        self.road
            .at
            .iter()
            .map(|p| {
                let mut two = [(f32::MAX, usize::MAX); 2];
                for &s in row {
                    let d = plan(*p, self.spots[s].at);
                    if d < two[0].0 {
                        two = [(d, s), two[0]];
                    } else if d < two[1].0 {
                        two[1] = (d, s);
                    }
                }
                two
            })
            .collect()
    }

    /// No more than the game's list holds (a lap of more than 5 km): without those that are missed least.
    fn fewer(&self, mut row: Vec<usize>) -> Vec<usize> {
        while row.len() > MOST {
            let near = self.nearest(&row);
            let without = each(row.len(), |i| self.worth(&near.iter().map(|t| if t[0].1 == row[i] { t[1].1 } else { t[0].1 }).collect::<Vec<_>>(), row.len() - 1));
            let mut order: Vec<usize> = (0..row.len()).collect();
            order.sort_by(|&a, &b| without[b].total_cmp(&without[a]).then(a.cmp(&b)));
            // (several at once, none beside another)
            let mut gone: Vec<usize> = Vec::new();
            for i in order {
                if gone.len() < row.len() - MOST && gone.len() < row.len() / 8 && gone.iter().all(|k| k.abs_diff(i) > 1) {
                    gone.push(i);
                }
            }
            row = (0..row.len()).filter(|i| !gone.contains(i)).map(|i| row[i]).collect();
        }
        row
    }

    /// Other cameras in the place of those of the row, one less or one more, as long as that is better.
    fn better(&self, mut row: Vec<usize>) -> Vec<usize> {
        let m = self.of.len();
        let of = |row: &[usize]| self.worth(&self.nearest(row).iter().map(|t| t[0].1).collect::<Vec<_>>(), row.len());
        let mut now = of(&row);
        // (each of them again when something near it has changed)
        let mut again = row.clone();
        for _ in 0..12 {
            let near = self.nearest(&row);
            // for each: how much is won, and what is there instead of it (or as well)
            let mut wins: Vec<(f32, usize, bool, Option<usize>)> = each(again.len(), |i| {
                let old = again[i];
                let here = self.spots[old].road / EVERY;
                let around = |k: std::ops::RangeInclusive<usize>| k.flat_map(|k| self.of[(here + m + k - 3) % m].clone()).filter(|s| !row.contains(s));
                let less = (row.len() > 4).then_some((true, None));
                let more = around(7..=11).filter(|_| row.len() < MOST).map(|s| (false, Some(s)));
                let mut best = (now + 0.05, old, false, None);
                let mut list = vec![0; near.len()];
                for (instead, new) in less.into_iter().chain(around(0..=6).map(|s| (true, Some(s)))).chain(more) {
                    for ((to, t), q) in list.iter_mut().zip(&near).zip(&self.road.at) {
                        let t = if instead && t[0].1 == old { t[1] } else { t[0] };
                        *to = new.filter(|&s| plan(self.spots[s].at, *q) < t.0).unwrap_or(t.1);
                    }
                    let v = self.worth(&list, row.len() + new.is_some() as usize - instead as usize);
                    if v > best.0 {
                        best = (v, old, instead, new);
                    }
                }
                best
            });
            wins.retain(|w| w.2 || w.3.is_some());
            wins.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            // all that are not near one another at once
            let far = |a: usize, b: usize| self.road.between(self.spots[a].road, self.spots[b].road).unsigned_abs() > 45 && plan(self.spots[a].at, self.spots[b].at) > (150.0 * M) * (150.0 * M);
            let mut take: Vec<(f32, usize, bool, Option<usize>)> = Vec::new();
            for w in wins {
                if take.iter().all(|t| far(t.1, w.1)) && row.len() + take.len() < MOST + 1 {
                    take.push(w);
                }
            }
            while !take.is_empty() {
                let mut new: Vec<usize> = row.iter().filter(|s| !take.iter().any(|t| t.2 && t.1 == **s)).copied().collect();
                new.extend(take.iter().filter_map(|t| t.3));
                let v = of(&new);
                if v > now && new.len() <= MOST {
                    (row, now) = (new, v);
                    break;
                }
                take.pop();
            }
            if take.is_empty() {
                break;
            }
            again = row.iter().filter(|s| take.iter().any(|t| !far(t.1, **s))).copied().collect();
            again.sort();
        }
        row.sort_by_key(|&s| (self.spots[s].road, s));
        row
    }

    /// Those that move by turns circle the car and go along with it, where there is room for both.
    fn turns(&self, mut row: Vec<usize>) -> Vec<usize> {
        let near = self.nearest(&row);
        let mut before = false;
        for i in 0..row.len() {
            let old = row[i];
            if self.spots[old].stands() {
                continue;
            }
            let sum = |s: usize| near.iter().enumerate().filter(|(_, t)| t[0].1 == old).map(|(k, _)| self.spots[s].view(&self.road, k).0).sum::<f32>();
            // (how bad its worst place is: below nothing it is in the ground or in a wall there)
            let worst = |s: usize| near.iter().enumerate().filter(|(_, t)| t[0].1 == old).map(|(k, _)| self.spots[s].view(&self.road, k).0).fold(f32::MAX, f32::min);
            let rounds = |s: usize| self.spots[s].does == Does::Rounds;
            let other = self.of[self.spots[old].road / EVERY].clone().find(|&s| !self.spots[s].stands() && s != old);
            if let Some(s) = other.filter(|&s| i > 0 && rounds(old) == before && sum(s) > sum(old) - 3.0 && worst(s) > worst(old).min(0.0) - 0.01) {
                row[i] = s;
            }
            before = rounds(row[i]);
        }
        row
    }

    /// The cameras that go with the car, beside each [`EVERY`]th place: the car is large all the time
    /// wherever they have room.
    fn moving(&self, stations: usize) -> Vec<Vec<Spot>> {
        let (road, solid) = (&self.road, &self.solid);
        let n = road.len();
        // per place: the circle, then each direction
        let all: Vec<[f32; 1 + TURNS.len()]> = each(n, |i| {
            // where a car can be, on the ground that is there
            let cars = WIDE.map(|x| {
                let p = road.beside(i, x, 1.5);
                match (self.driven)(p) {
                    Some(h) => Some([p[0], p[1] - h * M, p[2]]),
                    None => (x == 0.0).then_some(road.at[i]),
                }
            });
            let free = |c: V, d: [f32; 2], r: f32, up: f32| solid.free(add(c, [0.0, 1.0, 0.0], 0.7 * M), [c[0] + d[0] * r * M, c[1] + up * M, c[2] + d[1] * r * M]);
            let shut = TURNS.iter().filter(|d| cars.iter().flatten().any(|&c| !free(c, **d, ROUND + 0.5, round_up(**d) - 0.25))).count();
            std::array::from_fn(|k| {
                if k == 0 {
                    return 0.75 - 0.8 * shut as f32;
                }
                let d = TURNS[k - 1];
                let along = d[0] * road.ahead[i][0] + d[1] * road.ahead[i][1];
                let open = cars.iter().filter(|c| c.is_none_or(|c| free(c, d, 5.0, 1.6))).count();
                // from before it best, from right behind it as the driver has it all the race
                let good = if along < -0.9 { 0.5 } else if along < 0.0 { 0.7 } else { 0.8 };
                if open == 3 { good } else { good - 0.9 * (3 - open) as f32 }
            })
        });
        (0..stations)
            .map(|s| {
                let i = s * EVERY;
                let window = |k: usize| std::array::from_fn(|w| all[(i + n + w - AROUND) % n][k]);
                let sum = |k: usize| (0..25).map(|w| all[(i + n + w - 12) % n][k]).sum::<f32>();
                let at = self.off_the_road(i);
                let turn = (1..=TURNS.len()).max_by(|&a, &b| sum(a).total_cmp(&sum(b)).then(b.cmp(&a))).unwrap();
                [(0, Does::Rounds), (turn, Does::Goes(turn - 1))]
                    .into_iter()
                    .map(|(k, does)| {
                        let mut s = Spot::new(at, i, does, 2, false, MOVES, window(k), [0.0; 2 * AROUND + 1]);
                        s.others = (0..n).filter(|&q| road.between(i, q).unsigned_abs() > AROUND && plan(s.at, road.at[q]) < (FAR * M) * (FAR * M)).map(|q| (q as u32, all[q][k], 0.0)).collect();
                        s
                    })
                    .collect()
            })
            .collect()
    }

    /// The records. Of the cameras that stand far enough away some come along a little, as on the originals: the
    /// car is larger, and what stands before and behind it moves.
    fn records(&self, row: &[usize]) -> Vec<Camera> {
        let near = self.nearest(row);
        let far = |s: usize| self.road.at.iter().map(|p| plan(*p, self.spots[s].at)).fold(f32::MAX, f32::min).sqrt() / M;
        // how much of the way from the car to the record: so that it stays 6.5 m away
        let most = |s: usize| ((0.8 - 6.5 / far(s)) / 0.75 * 10.0).floor().clamp(0.0, 4.0) as i32;
        let free = |s: usize, pull: f32| {
            let part = 0.8 - 0.75 * pull;
            let mine = near.iter().zip(&self.road.at).filter(|(t, _)| t[0].1 == s);
            mine.clone().count() > 0 && mine.into_iter().all(|(_, p)| {
                // (it is lower and nearer than its record)
                let eye = add(*p, sub(self.spots[s].at, *p), part);
                self.solid.clear(eye, 0.7 * M) && !self.in_the_way(eye)
            })
        };
        // (the one that shows the grid and the start line stands, as in `worth`)
        let n = near.len();
        let start = |s: usize| (n - GRID[0]..n + GRID[1]).any(|k| near[k % n][0].1 == s);
        // (as much of it as there is room for)
        let pull = |s: usize| (0..=most(s)).rev().map(|k| k as f32 / 10.0).find(|&k| free(s, k));
        let pulls: Vec<Option<f32>> = row.iter().map(|&s| if !start(s) && self.spots[s].stands() && far(s) > 8.2 { pull(s) } else { None }).collect();
        let mut can: Vec<usize> = (0..row.len()).filter(|&i| pulls[i].is_some()).collect();
        can.sort_by(|&a, &b| far(row[b]).total_cmp(&far(row[a])).then(a.cmp(&b)));
        let mut come: Vec<usize> = Vec::new();
        for i in can {
            if come.len() < row.len() / 6 && !come.iter().any(|&k| k.abs_diff(i) < 2) {
                come.push(i);
            }
        }
        row.iter()
            .enumerate()
            .map(|(i, &s)| {
                let spot = &self.spots[s];
                let to = self.road.at[spot.road];
                let shot = match spot.does {
                    Does::Rounds => Shot::Rounds,
                    Does::Goes(_) => Shot::Goes,
                    Does::Stands if come.contains(&i) => Shot::Comes(pulls[i].unwrap_or(0.0)),
                    Does::Stands => Shot::Stands,
                };
                let yaw = match spot.does {
                    // (`Camera::eye`: where such a camera is)
                    Does::Goes(k) => TURNS[k][1].atan2(-TURNS[k][0]),
                    _ => (to[0] - spot.at[0]).atan2(-(to[2] - spot.at[2])),
                };
                Camera { pos: spot.at.map(|v| v as i32), yaw, shot }
            })
            .collect()
    }
}

/// Where a place lies seen from above, on its level of the road.
fn place(cover: &Coverage, p: V) -> Place {
    let driven = |x: f32, z: f32| {
        let at = [(p[0] + x * EDGE * M) as f64, (p[2] + z * EDGE * M) as f64];
        cover.heights(at).iter().any(|h| (-20.0..3.0).contains(&((h - p[1] as f64) / UNITS_PER_METRE)))
    };
    match [[1.0, 0.0], [0.7, 0.7], [0.0, 1.0], [-0.7, 0.7], [-1.0, 0.0], [-0.7, -0.7], [0.0, -1.0], [0.7, -0.7]].iter().filter(|d| driven(d[0], d[1])).count() {
        0 => Place::Away,
        8 => Place::Over,
        _ => Place::Edge,
    }
}

fn landmarks_of(scene: &Scene, world: &World, road: &Road, cover: &Coverage) -> Vec<Landmark> {
    let n = road.len();
    let mouths: Vec<(V, [f32; 2])> = (0..n).filter(|&i| road.inside[i] != road.inside[(i + 1) % n]).map(|i| (road.at[i], road.ahead[i])).collect();
    landmarks::find(scene, world, |p| place(cover, p), &mouths, road.at[0])
}

/// What the cameras are to show (to look at it).
pub fn landmarks(scene: &Scene, world: &World, line: &[[f64; 2]], cover: &Coverage, tunnels: &Tunnels) -> Vec<Landmark> {
    landmarks_of(scene, world, &Road::new(line, cover, tunnels), cover)
}

/// The cameras of a track, in the lap's order. `line`: the AI line, closed; `cover`: the road.
pub fn cameras(scene: &Scene, world: &World, line: &[[f64; 2]], cover: &Coverage, tunnels: &Tunnels) -> Vec<Camera> {
    if line.len() < 3 {
        return Vec::new();
    }
    let road = Road::new(line, cover, tunnels);
    let marks = landmarks_of(scene, world, &road, cover);
    let solid = Solid::new(world, &marks, &road, 90.0 * M);
    let driven = |p: V| {
        let y = p[1] as f64;
        let over = cover.heights([p[0] as f64, p[2] as f64]).into_iter().map(|h| (y - h) / UNITS_PER_METRE).filter(|h| (-1.0..20.0).contains(h));
        over.min_by(f64::total_cmp).map(|h| h as f32)
    };
    let plan = Plan::new(road, solid, marks, &driven);
    plan.records(&plan.best())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place every 4 m along a closed line of corners (metres: x, y, z).
    fn road(corners: &[V]) -> Road {
        let mut at = Vec::new();
        for (i, a) in corners.iter().enumerate() {
            let d = sub(corners[(i + 1) % corners.len()], *a);
            let k = (dot(d, d).sqrt() / STEP).round();
            at.extend((0..k as usize).map(|j| add(*a, d, j as f32 / k).map(|v| (v * M).round())));
        }
        Road::of(at, |_| false)
    }

    /// A slab between two corners (metres), all its sides to the outside.
    fn slab(a: V, b: V) -> Vec<Face> {
        let (a, b) = (a.map(|v| v * M), b.map(|v| v * M));
        let d = sub(b, a);
        let mut out = Vec::new();
        for k in 0..3 {
            let (mut u, mut v) = ([0.0; 3], [0.0; 3]);
            (u[(k + 1) % 3], v[(k + 2) % 3]) = (d[(k + 1) % 3], d[(k + 2) % 3]);
            let across = |u: V, v: V, a: V| [Face { a, u, v, of: 0 }, Face { a: add(add(a, u, 1.0), v, 1.0), u: u.map(|c| -c), v: v.map(|c| -c), of: 0 }];
            let mut far = a;
            far[k] = b[k];
            out.extend(across(v, u, a).into_iter().chain(across(u, v, far)));
        }
        out
    }

    /// The road on flat ground (y = 0) with other things around it.
    fn plan_of(road: Road, mut faces: Vec<Face>) -> Plan<'static> {
        faces.extend(slab([-600.0, -1.0, -600.0], [600.0, 0.0, 600.0]));
        Plan::new(road, Solid::of(faces, Vec::new(), [-600.0 * M; 2], [600.0 * M; 2]), Vec::new(), &|_| None)
    }

    /// The same with a tower 25 m high in the middle of the first straight's left side, or its right one.
    fn plan_with_tower(z: f32, mut faces: Vec<Face>) -> Plan<'static> {
        let (lo, hi) = ([120.0, 0.0, z - 5.0], [130.0, 25.0, z + 5.0]);
        faces.extend(slab(lo, hi).into_iter().map(|f| Face { of: 1, ..f }));
        faces.extend(slab([-600.0, -1.0, -600.0], [600.0, 0.0, 600.0]));
        let points = (0..8).map(|k| std::array::from_fn(|a| if k >> a & 1 == 0 { lo[a] + 0.5 } else { hi[a] - 0.5 } * M)).collect();
        let tower = Landmark { objects: Vec::new(), lo: lo.map(|v| v * M), hi: hi.map(|v| v * M), worth: 1.0, once: true, fills: 250.0, points };
        Plan::new(road(&RING), Solid::of(faces, Vec::new(), [-600.0 * M; 2], [600.0 * M; 2]), vec![tower], &|_| None)
    }

    const RING: [V; 6] = [[0.0; 3], [250.0, 0.0, 0.0], [300.0, 0.0, 60.0], [250.0, 0.0, 120.0], [0.0, 0.0, 120.0], [-50.0, 0.0, 60.0]];

    /// The record the game takes for each place of the road.
    fn takes(plan: &Plan, cams: &[Camera]) -> Vec<usize> {
        let away = |p: V, c: &Camera| ((p[0] - c.pos[0] as f32) / 64.0).powi(2) + ((p[2] - c.pos[2] as f32) / 64.0).powi(2);
        // (not one at the car's own place, in whole 64ths)
        let same = |p: V, c: &Camera| [0, 2].iter().all(|&k| (p[k] / 64.0).floor() == (c.pos[k] as f32 / 64.0).floor());
        plan.road.at.iter().map(|p| (0..cams.len()).filter(|&i| !same(*p, &cams[i])).min_by(|&a, &b| away(*p, &cams[a]).total_cmp(&away(*p, &cams[b]))).unwrap()).collect()
    }

    /// How many places of the road are hidden from the camera the game shows them from.
    fn hidden(plan: &Plan, cams: &[Camera]) -> usize {
        let see = |i: usize, c: &Camera| {
            let eye = c.eye(plan.road.at[i].map(|v| v as f64), 0.25).map(|v| v as f32);
            plan.solid.free(eye, plan.road.beside(i, 0.0, 0.7))
        };
        takes(plan, cams).iter().enumerate().filter(|&(i, &c)| !see(i, &cams[c])).count()
    }

    #[test]
    fn a_ray_meets_what_is_in_its_way() {
        let solid = Solid::of(slab([-1.0, 0.0, 10.0], [1.0, 3.0, 11.0]), Vec::new(), [-60.0 * M; 2], [60.0 * M; 2]);
        let at = |x: f32, y: f32, z: f32| [x * M, y * M, z * M];
        assert!(!solid.free(at(0.0, 1.0, 0.0), at(0.2, 1.0, 30.0)));
        assert!(solid.free(at(0.0, 1.0, 0.0), at(0.0, 1.0, 9.0)), "it ends before");
        assert!(solid.free(at(0.0, 4.0, 0.0), at(0.0, 4.0, 30.0)), "over it");
        assert!(solid.free(at(-4.0, 1.0, 30.0), at(-4.0, 1.0, 0.0)), "beside it");
        assert_eq!(solid.first(at(0.0, 9.0, 10.5), at(0.0, -1.0, 10.5)).map(|h| ((h.0 * 100.0).round(), h.1)), Some((60.0, true)), "its top, from above");
        assert_eq!(solid.first(at(0.0, 1.0, 10.5), at(0.0, 1.0, 40.0)).map(|h| h.1), Some(false), "from inside");
        assert!(solid.clear(at(2.5, 1.0, 10.5), 1.4 * M) && !solid.clear(at(2.5, 1.0, 10.5), 1.6 * M));
    }

    /// Two walls along the road, 8 m from its middle and as high as a house: no camera behind them.
    #[test]
    fn a_wall_beside_the_road_is_not_in_the_way() {
        let walls = || [slab([20.0, 0.0, -9.0], [230.0, 9.0, -8.0]), slab([20.0, 0.0, 8.0], [230.0, 9.0, 9.0])].into_iter().flatten().collect::<Vec<_>>();
        let (open, plan) = (plan_of(road(&RING), Vec::new()), plan_of(road(&RING), walls()));
        let behind = |c: &&Camera| c.shot != Shot::Rounds && c.shot != Shot::Goes && (30 * 300..220 * 300).contains(&c.pos[0]) && (2400..60 * 300).contains(&c.pos[2].abs());
        let free = open.records(&open.best());
        assert!(free.iter().filter(behind).count() > 0, "without the walls they stand there");
        assert_eq!(hidden(&open, &free), 0);
        let cams = plan.records(&plan.best());
        assert_eq!(cams.iter().filter(behind).count(), 0, "{cams:?}");
        assert_eq!(hidden(&plan, &cams), 0);
        assert!(cams.iter().any(|c| c.shot == Shot::Stands && (30 * 300..220 * 300).contains(&c.pos[0]) && c.pos[2].abs() < 2400), "some stand between them");
    }

    /// Where the road can be driven on 11 m to each side, no camera stands low on it, and no record is where
    /// a car can be: the game leaves that one out for a step. None is higher than 3 m, few higher than 2.4 m.
    #[test]
    fn cars_do_not_drive_through_a_camera() {
        let ring = road(&RING);
        let at = ring.at.clone();
        let driven = move |p: V| at.iter().any(|q| plan(p, *q) < (11.0 * M) * (11.0 * M)).then_some(p[1] / M);
        let ground = slab([-600.0, -1.0, -600.0], [600.0, 0.0, 600.0]);
        let plan = Plan::new(ring, Solid::of(ground, Vec::new(), [-600.0 * M; 2], [600.0 * M; 2]), Vec::new(), &driven);
        let row = plan.best();
        let cams = plan.records(&row);
        for c in &cams {
            let p = c.pos.map(|v| v as f32);
            match c.shot {
                Shot::Stands | Shot::Comes(_) => assert!(p[1] >= 2.2 * M || driven(p).is_none(), "{c:?}"),
                _ => assert!(driven(p).is_none(), "{c:?}"),
            }
        }
        let up: Vec<f32> = cams.iter().filter(|c| matches!(c.shot, Shot::Stands | Shot::Comes(_))).map(|c| c.pos[1] as f32 / M).collect();
        assert!(up.iter().all(|u| (1.0..=3.0).contains(u)) && up.iter().filter(|u| **u > 2.4).count() * 3 < up.len(), "{up:?}");
        let near = takes(&plan, &cams);
        for (q, &c) in plan.road.at.iter().zip(&near).filter(|(_, c)| matches!(cams[**c].shot, Shot::Comes(_))) {
            let eye = cams[c].eye(q.map(|v| v as f64), 0.0).map(|v| v as f32);
            assert!(eye[1] >= 2.19 * M || driven(eye).is_none(), "{:?} is at {:?} m", cams[c], eye.map(|v| v / M));
        }
        // the grid and the start line: from a camera that stands still
        let n = near.len();
        assert!((n - 9..n + 5).all(|k| !matches!(cams[near[k % n]].shot, Shot::Comes(_))));
    }

    /// A road with 9 m of ground to each side and nothing beyond: cameras stand there all the same.
    #[test]
    fn on_a_strip_of_ground_cameras_stand() {
        let ring = road(&RING);
        let ground: Vec<Face> = (0..RING.len())
            .flat_map(|i| {
                let (a, b) = (RING[i], RING[(i + 1) % RING.len()]);
                let d = sub(b, a);
                let l = level(d);
                let side = [-l[1] * 9.0 * M, 0.0, l[0] * 9.0 * M];
                let (from, side, along) = (sub(a.map(|v| v * M), side), side.map(|v| 2.0 * v), d.map(|v| v * M));
                [Face { a: from, u: side, v: along, of: 0 }, Face { a: add(add(from, side, 1.0), along, 1.0), u: side.map(|v| -v), v: along.map(|v| -v), of: 0 }]
            })
            .collect();
        let plan = Plan::new(ring, Solid::of(ground, Vec::new(), [-600.0 * M; 2], [600.0 * M; 2]), Vec::new(), &|_| None);
        let row = plan.best();
        let stand = row.iter().filter(|&&s| plan.spots[s].stands()).count();
        assert!(stand * 2 >= row.len(), "{stand} of {}", row.len());
    }

    /// Two legs 18 m apart, the second one 5 m lower: no camera at the upper one films the lower one from above.
    #[test]
    fn a_lower_leg_is_not_filmed_from_above() {
        let legs = [[0.0, 5.0, 0.0], [200.0, 5.0, 0.0], [240.0, 2.5, 9.0], [200.0, 0.0, 18.0], [0.0, 0.0, 18.0], [-60.0, 0.0, 70.0], [-120.0, 2.0, 30.0], [-60.0, 4.0, -20.0]];
        let plan = plan_of(road(&legs), slab([-5.0, 0.0, -30.0], [205.0, 4.9, 9.0]));
        let row = plan.best();
        for (i, t) in plan.nearest(&row).iter().enumerate() {
            let s = &plan.spots[t[0].1];
            if s.stands() && plan.road.between(s.road, i).unsigned_abs() > AROUND && s.view(&plan.road, i).0 > HIDDEN {
                assert!(!plan.above(s.at, i), "{:?} films {:?}", s.at.map(|v| v / M), plan.road.at[i].map(|v| v / M));
            }
        }
        // (from 7.3 m, and from as high as a camera stands beside it)
        let low = plan.road.at.iter().position(|q| q[1] == 0.0).unwrap();
        let q = plan.road.at[low];
        assert!(plan.above(add(q, [10.0, 7.3, 0.0], M), low) && !plan.above(add(q, [10.0, 2.9, 0.0], M), low));
    }

    /// Two legs of a hairpin 16 m apart, a wall between them: whatever leg the car is on, the record that is the
    /// nearest in the game shows it.
    #[test]
    fn a_stretch_is_where_the_record_is_the_nearest() {
        let pin = [[0.0; 3], [200.0, 0.0, 0.0], [208.0, 0.0, 8.0], [200.0, 0.0, 16.0], [0.0, 0.0, 16.0], [-60.0, 0.0, 60.0], [-60.0, 0.0, -40.0]];
        let plan = plan_of(road(&pin), slab([10.0, 0.0, 7.8], [190.0, 5.0, 8.2]));
        let row = plan.best();
        let near = plan.nearest(&row);
        let cams = plan.records(&row);
        assert_eq!(takes(&plan, &cams), near.iter().map(|t| row.iter().position(|s| *s == t[0].1).unwrap()).collect::<Vec<_>>(), "as the game finds it");
        let n = plan.road.len();
        assert!(hidden(&plan, &cams) * 20 <= n, "{} of {n}", hidden(&plan, &cams));
    }

    /// A road that goes over itself 8 m higher, and a hill beside it: no camera in the hill, in the bridge or in
    /// the ground below.
    #[test]
    fn none_is_under_the_road_or_the_ground() {
        let eight = [[-150.0, 0.0, 0.0], [-40.0, 0.0, 0.0], [40.0, 0.0, 0.0], [150.0, 0.0, 0.0], [150.0, 4.0, 100.0], [0.0, 8.0, 100.0], [0.0, 8.0, -100.0], [-150.0, 4.0, -100.0]];
        let mut things = slab([-5.0, 7.0, -110.0], [5.0, 8.0, 110.0]);
        things.extend(slab([60.0, 0.0, 6.0], [140.0, 6.0, 60.0]));
        let plan = plan_of(road(&eight), things);
        let cams = plan.records(&plan.best());
        assert!(cams.len() > 6);
        for c in cams.iter().filter(|c| matches!(c.shot, Shot::Stands | Shot::Comes(_))) {
            let p = c.pos.map(|v| v as f32);
            assert!(plan.solid.first(p, add(p, [0.0, -1.0, 0.0], 60.0 * M)).is_some_and(|h| h.1), "{c:?}");
            assert!(p[1] >= 0.9 * M && plan.solid.clear(p, 0.99 * M), "{c:?}");
            assert!(plan.road.at.iter().all(|q| plan_view(p, *q) > 4.9 * M || (p[1] - q[1]).abs() > 4.0 * M), "on the road: {c:?}");
        }
    }

    /// The game's circling camera is low on two sides of the world: no place for it where a bank is beside a car that
    /// runs wide, though it would go over it on the sides where it is high.
    #[test]
    fn a_circling_camera_does_not_dip_into_a_bank() {
        let worth = |high: f32, z: [f32; 2]| {
            let bank = slab([20.0, 0.0, z[0]], [230.0, high, z[1]]);
            let mut faces = slab([-600.0, -1.0, -600.0], [600.0, 0.0, 600.0]);
            faces.extend(bank);
            let driven = |p: V| (p[2].abs() < 6.0 * M).then_some(p[1] / M);
            let plan = Plan::new(road(&RING), Solid::of(faces, Vec::new(), [-600.0 * M; 2], [600.0 * M; 2]), Vec::new(), &driven);
            let there = plan.spots.iter().filter(|s| s.does == Does::Rounds && (100.0 * M..150.0 * M).contains(&plan.road.at[s.road][0]) && plan.road.at[s.road][2].abs() < M);
            there.map(|s| s.shows[AROUND]).collect::<Vec<f32>>()
        };
        for z in [[7.0, 20.0], [-20.0, -7.0]] {
            let (bank, step) = (worth(1.0, z), worth(0.4, z));
            assert!(bank.len() > 2 && bank.iter().all(|v| *v < 0.0), "{bank:?}");
            assert!(step.len() > 2 && step.iter().all(|v| *v > 0.7), "{step:?}");
        }
        // as the game has it
        let c = Camera { pos: [0; 3], yaw: 0.0, shot: Shot::Rounds };
        for k in 0..12 {
            let e = c.eye([0.0; 3], k as f64 / 12.0);
            let up = round_up([(e[0] / 1100.0) as f32, (e[2] / 1100.0) as f32]);
            assert!((up * M - e[1] as f32).abs() < 1.0, "{e:?}: {up}");
        }
    }

    fn plan_view(a: V, b: V) -> f32 {
        plan(a, b).sqrt()
    }

    /// The same each time, in the lap's order, never more than the game's list holds, and one in three goes with the car.
    #[test]
    fn the_list_is_the_same_each_time_and_not_too_long() {
        let ring = || plan_of(road(&RING), Vec::new());
        let (a, b) = (ring(), ring());
        let row = a.best();
        assert_eq!(a.records(&row), b.records(&b.best()));
        assert!(row.windows(2).all(|w| a.spots[w[0]].road < a.spots[w[1]].road));
        let moving = row.iter().filter(|&&s| !a.spots[s].stands()).count();
        assert!(moving * 5 >= row.len() && moving * 2 <= row.len(), "{moving} of {}", row.len());
        // a long way to and fro: 9 km
        let legs: Vec<V> = (0..9).flat_map(|k| [[-500.0, 0.0, 50.0 * k as f32 - 200.0], [500.0, 0.0, 50.0 * k as f32 - 175.0]]).collect();
        let long = plan_of(road(&legs), Vec::new());
        assert!(long.row().len() > MOST);
        let cams = long.records(&long.best());
        assert!(cams.len() <= MOST && cams.len() > MOST / 2, "{}", cams.len());
    }
    /// Whatever side the tower is on, the car passes it on that side of a camera, and most of it is in the picture.
    #[test]
    fn a_tower_is_behind_the_car() {
        for z in [-45.0, 45.0] {
            let plan = plan_with_tower(z, Vec::new());
            let row = plan.best();
            let near = plan.nearest(&row);
            let shows = |i: &usize| {
                let spot = &plan.spots[near[*i][0].1];
                let across = (spot.at[2] < plan.road.at[*i][2]) == (z > 0.0);
                spot.stands() && across && spot.view(&plan.road, *i).1 > 0.4
            };
            assert!((26..37).filter(shows).count() >= 4, "{:?}", (26..37).map(|i| (near[i][0].1, plan.spots[near[i][0].1].view(&plan.road, i))).collect::<Vec<_>>());
        }
    }

    /// Between two woods, where nothing else is to be seen, the cameras go with the car; the tower stands on the other
    /// side of one.
    #[test]
    fn in_a_wood_the_cameras_go_with_the_car() {
        let woods = || [slab([-20.0, 0.0, -15.0], [230.0, 40.0, -14.0]), slab([-20.0, 0.0, 14.0], [230.0, 40.0, 15.0])].into_iter().flatten().collect::<Vec<_>>();
        // how much of the road between them is seen from cameras that move
        let moves = |plan: &Plan| {
            let near = plan.nearest(&plan.best());
            (0..58).filter(|&i| !plan.spots[near[i][0].1].stands()).count()
        };
        let (with, without) = (moves(&plan_with_tower(170.0, woods())), moves(&plan_of(road(&RING), woods())));
        assert!(with >= 29 && with > without, "{with}, {without}");
    }

    /// Down there is ground, nothing, or the back of a wall.
    #[test]
    fn what_looks_odd_is_seen() {
        let mut faces = slab([-100.0, -1.0, -50.0], [100.0, 0.0, 50.0]);
        // (a wall with one side only: to the right)
        faces.push(Face { a: [20.0 * M, 0.0, -20.0 * M], u: [0.0, 9.0 * M, 0.0], v: [0.0, 0.0, 90.0 * M], of: 0 });
        let solid = Solid::of(faces, Vec::new(), [-300.0 * M; 2], [300.0 * M; 2]);
        let odd = |x: f32, z: f32| solid.odd([0.0, 2.0 * M, 0.0], [x * M, -2.0 * M, z * M]);
        assert_eq!((odd(-60.0, 0.0), odd(0.0, 200.0)), (0.0, 1.0), "the ground, the land's end");
        assert!(odd(60.0, 0.0) + solid.odd([60.0 * M, 2.0 * M, 0.0], [-60.0 * M, -2.0 * M, 0.0]) == 0.35, "from one side only");
    }
}
