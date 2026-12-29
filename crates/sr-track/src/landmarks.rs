//! What on a new track is worth looking at: the buildings, gates, towers, lanterns and bridges among its
//! scenery, for the replay cameras (`crate::tv`).
//!
//! Nothing is asked of the scene's author and no name counts: a landmark is told by its shape
//! ([`Shape::stands`]). It is a piece of scenery of its own, taller than a car and no longer than a
//! large building; most of it are faces without holes (no tree, no people, no fence), many of them
//! upright, looking to all sides and away from its middle (no ground, no wall along the road, no inside of a
//! tunnel). What runs along the road's edge is a border, whatever its shape. Of a piece as long as a
//! railway its parts are looked at, and at a tunnel's mouth a wall that stands across the road is the portal.
//!
//! Large ones are worth more, and those there is only one of ([`Landmark::worth`]).

use crate::geom::UNITS_PER_METRE;
use crate::scene::Scene;
use crate::tv::each;
use crate::world::{Kind, List, TURN, World, special_model};

type V = [f32; 3];
const M: f32 = UNITS_PER_METRE as f32;
/// Metres: lower than this it is a car, a bench, a fence.
const TALL: f32 = 3.0;
/// Up to this height it is a truck when it is much longer than high.
const TRUCK: f32 = 6.0;
/// A piece wider than this is looked at in the parts the converter cut it into.
const WIDE: f32 = 90.0;
/// A border: this much of it lies this near to the road's edge (metres), nothing farther over the road, and it
/// is longer than a gate is wide.
pub const EDGE: f32 = 5.0;
const ALONG: f32 = 0.93;
const POST: f32 = 12.0;
/// The size from which on a landmark is a large one (metres, the cube's of the same volume).
const LARGE: f32 = 25.0;

/// One that can be shown.
#[derive(Clone, Debug)]
pub struct Landmark {
    /// Its objects in the world; the first one's `node` tells its name.
    pub objects: Vec<usize>,
    pub lo: V,
    pub hi: V,
    /// 0.3 to 1: how much a picture gains by it.
    pub worth: f32,
    /// It is the only one of its kind.
    pub once: bool,
    /// Square metres it fills seen from the side (a shop with a car park around it is no larger than the shop).
    pub fills: f32,
    /// Places all over it, to look for from afar.
    pub points: Vec<V>,
}

impl Landmark {
    pub fn middle(&self) -> V {
        std::array::from_fn(|k| (self.lo[k] + self.hi[k]) * 0.5)
    }
}

/// An object's corners in the world: the game turns a model by its heading (docs/re/native/transforms.md),
/// and has whole coordinates.
pub(crate) fn corners(world: &World, object: usize, to: &mut Vec<V>) {
    let o = &world.objects[object];
    let (s, c) = (o.heading as f64 / TURN * std::f64::consts::TAU).sin_cos();
    to.clear();
    to.extend(world.models[o.model].verts.iter().map(|v| {
        let (x, z) = (v[0] as f64, v[2] as f64);
        [(c * x - s * z).round() as i32 + o.pos[0], v[1] as i32 + o.pos[1], (s * x + c * z).round() as i32 + o.pos[2]].map(|v| v as f32)
    }));
}

/// The form of some objects together. Areas in square metres.
#[derive(Clone, Debug)]
struct Shape {
    lo: V,
    hi: V,
    /// Its faces without holes, and those with.
    solid: f32,
    holes: f32,
    /// Its upright faces without holes: their area, the sum of area times level normal n (x, z), and of
    /// area times n n (xx, zz, xz).
    upright: f32,
    sum: [f32; 2],
    ways: [f32; 3],
    /// ... and of area times how far they look away from the middle.
    out: f32,
    /// The same with all of it counted up: far more than `out` when each face is there twice, for its two sides.
    any: f32,
    /// What all its faces fill seen from the side, each from where it is broadest.
    side: f32,
    faces: usize,
    /// Middles of all its faces, and their areas.
    middles: Vec<(V, f32)>,
}

impl Shape {
    fn of(world: &World, objects: &[usize]) -> Shape {
        let mut s = Shape { lo: [f32::MAX; 3], hi: [f32::MIN; 3], solid: 0.0, holes: 0.0, upright: 0.0, sum: [0.0; 2], ways: [0.0; 3], out: 0.0, any: 0.0, side: 0.0, faces: 0, middles: Vec::new() };
        let mut v = Vec::new();
        // (the box's middle is known at the end: until then from the first corner)
        let (mut from, mut whole) = (None, [0.0f32; 3]);
        for &o in objects {
            corners(world, o, &mut v);
            for v in &v {
                for k in 0..3 {
                    (s.lo[k], s.hi[k]) = (s.lo[k].min(v[k]), s.hi[k].max(v[k]));
                }
            }
            let from = *from.get_or_insert(v[0]);
            for p in &world.models[world.objects[o].model].polys {
                for k in 1..p.corners.len() - 1 {
                    let t = [p.corners[0], p.corners[k], p.corners[k + 1]].map(|i| v[i as usize]);
                    let [u, w]: [V; 2] = [1, 2].map(|i: usize| std::array::from_fn(|k| (t[i][k] - t[0][k]) / M));
                    let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]].map(|v| v * 0.5);
                    let a = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    if a == 0.0 {
                        continue;
                    }
                    let middle: V = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                    s.middles.push((middle, a));
                    if world.materials[p.material as usize].kind == Kind::Cutout {
                        s.holes += a;
                        continue;
                    }
                    s.faces += 1;
                    s.solid += a;
                    s.side += (n[0] * n[0] + n[2] * n[2]).sqrt();
                    if n[1].abs() < 0.6 * a {
                        let l = (n[0] * n[0] + n[2] * n[2]).sqrt();
                        let d = [n[0] / l, n[2] / l];
                        s.upright += a;
                        s.sum = [s.sum[0] + a * d[0], s.sum[1] + a * d[1]];
                        s.ways = [s.ways[0] + a * d[0] * d[0], s.ways[1] + a * d[1] * d[1], s.ways[2] + a * d[0] * d[1]];
                        let out = (0..3).map(|k| n[k] * (middle[k] - from[k]) / M).sum::<f32>();
                        (s.out, s.any) = (s.out + out, s.any + out.abs());
                        (0..3).for_each(|k| whole[k] += n[k]);
                    }
                }
            }
        }
        let from = from.unwrap_or_default();
        s.out += (0..3).map(|k| whole[k] * (from[k] - (s.lo[k] + s.hi[k]) * 0.5) / M).sum::<f32>();
        if s.twice() {
            // (one side of each)
            [&mut s.solid, &mut s.holes, &mut s.upright, &mut s.side].into_iter().for_each(|v| *v *= 0.5);
            s.sum.iter_mut().chain(&mut s.ways).for_each(|v| *v *= 0.5);
        }
        s
    }

    /// Its faces show from both sides: which of them is the outer one cannot be told.
    fn twice(&self) -> bool {
        self.any > 0.0 && self.out.abs() < 0.02 * self.any
    }

    /// Its faces look away from its middle.
    fn outwards(&self) -> bool {
        self.out > 0.0 || self.twice()
    }

    fn size(&self) -> V {
        std::array::from_fn(|k| (self.hi[k] - self.lo[k]) / M)
    }

    fn wide(&self) -> f32 {
        let d = self.size();
        (d[0] * d[0] + d[2] * d[2]).sqrt()
    }

    /// How much of the upright faces looks to one side more than to the other (0..1), and how much of them
    /// looks along the least of two ways across each other (0: a wall; 0.5: as much as the other way).
    fn sides(&self) -> (f32, f32) {
        let up = self.upright.max(1e-6);
        let (half, r) = ((self.ways[0] + self.ways[1]) * 0.5, (self.ways[0] - self.ways[1]) * 0.5);
        ((self.sum[0] * self.sum[0] + self.sum[1] * self.sum[1]).sqrt() / up, (half - (r * r + self.ways[2] * self.ways[2]).sqrt()) / up)
    }

    /// It is a building or the like, by its form alone; a part of a long piece (a railway with its station)
    /// may be more open.
    fn stands(&self, part: bool) -> bool {
        let (h, wide) = (self.size()[1], self.wide());
        let (one, round) = self.sides();
        let (upright, most, least) = if part { (0.15, 0.5, 0.1) } else { (0.25, 0.3, 0.2) };
        (TALL..=WIDE).contains(&h)
            && wide <= WIDE
            && !(h < TRUCK && h < 0.4 * wide)
            && self.solid >= 20.0
            && self.solid >= 0.8 * self.holes
            && self.upright >= upright * self.solid
            && one <= most
            && round >= least
            && self.outwards()
    }

    /// What it fills seen from the side, on the average of all directions; no more than its box does.
    fn fills(&self) -> f32 {
        (self.side / std::f32::consts::PI).min(0.75 * self.wide() * self.size()[1])
    }

    /// Places all over it: the middle of its faces in each third of its height, and in each half of its length when it
    /// is wide.
    fn points(&self) -> Vec<V> {
        let mut sum = [([0.0f32; 3], 0.0f32); 6];
        let (wide, long) = (self.wide() > 12.0, if self.size()[0] > self.size()[2] { 0 } else { 2 });
        for (p, a) in &self.middles {
            let part = |k: usize, n: usize| (((p[k] - self.lo[k]) / (self.hi[k] - self.lo[k]).max(1.0) * n as f32) as usize).min(n - 1);
            let at = &mut sum[2 * part(1, 3) + if wide { part(long, 2) } else { 0 }];
            (0..3).for_each(|k| at.0[k] += p[k] * a);
            at.1 += a;
        }
        sum.iter().filter(|s| s.1 > 0.0).map(|(p, a)| p.map(|v| (v / a).round())).collect()
    }
}

/// Where a place is, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Within [`EDGE`] of the edge of the drivable surface.
    Edge,
    /// Farther in: over the road.
    Over,
    Away,
}

/// The scenery of a track that is worth looking at. `place`: where something lies; `mouths`: the tunnels' mouths
/// and the way (x, z) the road goes there; `start`: the start line.
pub fn find(scene: &Scene, world: &World, place: impl Fn(V) -> Place + Sync, mouths: &[(V, [f32; 2])], start: V) -> Vec<Landmark> {
    // the objects of a node follow one another
    let mut nodes: Vec<Vec<usize>> = Vec::new();
    for (i, o) in world.objects.iter().enumerate() {
        if o.list != List::Scenery || special_model(&world.models[o.model].name).is_some() {
            continue;
        }
        match nodes.last_mut().filter(|n| world.objects[n[0]].node == o.node) {
            Some(n) => n.push(i),
            None => nodes.push(vec![i]),
        }
    }
    let border = |objects: &[usize], s: &Shape| {
        let mut v = Vec::new();
        let (mut near, mut all) = (0, 0);
        for &o in objects.iter().filter(|_| s.wide() > POST) {
            corners(world, o, &mut v);
            for p in v.iter().step_by(v.len().div_ceil(40)) {
                match place(*p) {
                    Place::Edge => near += 1,
                    Place::Over => return false,
                    Place::Away => {}
                }
                all += 1;
            }
        }
        all > 0 && near as f32 >= ALONG * all as f32
    };
    let far = |s: &Shape, p: V| (0..3).step_by(2).map(|k| (s.lo[k] - p[k]).max(p[k] - s.hi[k]).max(0.0)).map(|d| d * d).sum::<f32>().sqrt() / M;
    let portal = |s: &Shape| {
        let across = |d: [f32; 2]| s.ways[0] * d[0] * d[0] + s.ways[1] * d[1] * d[1] + 2.0 * s.ways[2] * d[0] * d[1];
        s.size()[1] > 5.0 && s.solid > 50.0 && s.upright > 0.7 * s.solid && s.outwards() && mouths.iter().any(|(p, d)| far(s, *p) < 12.0 && across(*d) > 0.6 * s.upright)
    };
    let look = |i: usize| -> Vec<(Vec<usize>, Shape)> {
        let objects = &nodes[i];
        let faces = |k: Kind| objects.iter().flat_map(|&o| &world.models[world.objects[o].model].polys).filter(|p| world.materials[p.material as usize].kind == k).take(4).count();
        if faces(Kind::Opaque) < 4 {
            return Vec::new();
        }
        let whole = Shape::of(world, objects);
        if whole.size()[1] < TALL {
            return Vec::new();
        }
        let part = whole.wide() > WIDE;
        let of = if part { objects.iter().map(|&o| (vec![o], Shape::of(world, &[o]))).collect() } else { vec![(objects.clone(), whole)] };
        of.into_iter().filter(|(o, s)| (s.stands(part) && !border(o, s)) || portal(s)).collect()
    };
    let found: Vec<(Vec<usize>, Shape)> = each(nodes.len(), look).into_iter().flatten().collect();
    // (one mesh, or as many faces: a copy of it; and of about the same height)
    let mesh = |o: &[usize]| scene.nodes[world.objects[o[0]].node].mesh;
    let made = |(objects, s): &(Vec<usize>, Shape)| {
        let kin = found.iter().filter(|(o, t)| (mesh(o) == mesh(objects) || s.faces == t.faces) && (0.8..1.25).contains(&(s.size()[1] / t.size()[1]))).count();
        let d = s.size();
        // the cube root (not `cbrt`: that is the PC's own)
        let volume = d[0] * d[1] * d[2];
        let mut size = d[1];
        for _ in 0..8 {
            size = (2.0 * size + volume / (size * size)) / 3.0;
        }
        let rare = 1.0 / (kin as f32).sqrt();
        let mut worth = 0.3 + 0.7 * rare * (size / LARGE).min(1.0);
        // the gate at the start line
        if far(s, start) < 14.0 && d[1] > 5.0 && s.wide() < 20.0 {
            worth = worth.max(0.8);
        }
        Landmark { objects: objects.clone(), lo: s.lo, hi: s.hi, worth, once: kin == 1, fills: s.fills(), points: s.points() }
    };
    found.iter().map(made).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{IDENTITY, Node, Props, Role};
    use crate::world::{GameMaterial, Model, ModelPoly, Object};

    /// A box (metres) that looks to the outside; `sides`: only these of its six (x, y, z from below, then from above).
    fn block(lo: V, hi: V, sides: &[usize], material: u16) -> Model {
        let mut m = Model { name: "m".into(), verts: Vec::new(), uvs: Vec::new(), polys: Vec::new() };
        for &side in sides {
            let (k, far) = (side % 3, side >= 3);
            let corner = |u: bool, v: bool| {
                let mut at = [if far { hi[k] } else { lo[k] }; 3];
                let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                (at[a], at[b]) = (if u { hi[a] } else { lo[a] }, if v { hi[b] } else { lo[b] });
                at.map(|v| (v * M) as i16)
            };
            let n = m.verts.len() as u16;
            m.verts.extend([corner(false, false), corner(true, false), corner(true, true), corner(false, true)]);
            m.polys.push(ModelPoly { material, corners: if far { vec![n, n + 1, n + 2, n + 3] } else { vec![n + 3, n + 2, n + 1, n] } });
        }
        m
    }

    /// Which of these pieces of scenery are landmarks; the road's edge is at x = 0, the start 200 m away.
    fn landmarks(models: Vec<Model>) -> Vec<Landmark> {
        let mut scene = Scene::default();
        let materials = [Kind::Opaque, Kind::Cutout].map(|kind| GameMaterial { name: "a".into(), kind, texture: 0 }).to_vec();
        let mut world = World { materials, ..Default::default() };
        for (i, m) in models.into_iter().enumerate() {
            scene.nodes.push(Node { name: format!("n{i}"), role: Role::Scenery, mesh: Some(i as u32), matrix: IDENTITY, props: Props::default() });
            world.objects.push(Object { list: List::Scenery, model: i, pos: [0; 3], heading: 0, road_kind: 0, node: i });
            world.models.push(m);
        }
        let place = |p: V| if p[0] < 0.0 { Place::Over } else if p[0] < EDGE * M { Place::Edge } else { Place::Away };
        find(&scene, &world, place, &[([0.0, 0.0, 90.0 * M], [0.0, 1.0])], [0.0, 0.0, 200.0 * M])
    }

    const ALL: [usize; 6] = [0, 1, 2, 3, 4, 5];

    #[test]
    fn what_stands_there_is_a_landmark() {
        let house = |z: f32| block([12.0, 0.0, z], [22.0, 7.0, z + 9.0], &ALL, 0);
        let mut tower = block([40.0, 0.0, 0.0], [56.0, 38.0, 16.0], &ALL, 0);
        // (one more face than the houses: another thing)
        tower.polys.push(tower.polys[0].clone());
        let found = landmarks(vec![house(0.0), house(-30.0), house(-60.0), tower]);
        assert_eq!(found.iter().map(|m| m.objects[0]).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(found.iter().map(|m| m.once).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(found[3].worth > 0.8 && found[0].worth < 0.5, "{} {}", found[3].worth, found[0].worth);
        assert!(found[3].fills > 600.0 && found[0].fills > 60.0 && found[0].fills < 100.0, "{} {}", found[3].fills, found[0].fills);
        assert!(found.iter().all(|m| m.points.len() == 6 && m.points.iter().all(|p| (0..3).all(|k| (m.lo[k]..=m.hi[k]).contains(&p[k])))));
    }

    /// Faces that show from both sides are there twice (`Builder::both_sides`).
    #[test]
    fn a_house_with_two_sided_walls_is_one_too() {
        let twice = |mut m: Model| {
            let back: Vec<ModelPoly> = m.polys.iter().map(|p| ModelPoly { material: p.material, corners: p.corners.iter().rev().copied().collect() }).collect();
            m.polys.extend(back);
            m
        };
        let house = || block([12.0, 0.0, 0.0], [22.0, 7.0, 9.0], &ALL, 0);
        let found = landmarks(vec![twice(house()), twice(block([12.0, 0.0, 0.0], [13.0, 6.0, 30.0], &[0], 0))]);
        assert_eq!(found.iter().map(|m| m.objects[0]).collect::<Vec<_>>(), [0], "a house, and a wall");
        assert!((found[0].fills - landmarks(vec![house()])[0].fills).abs() < 1.0);
    }

    #[test]
    fn walls_ground_trees_and_cars_are_none() {
        let none = vec![
            // along the road's edge, 40 m long
            block([1.0, 0.0, 0.0], [3.0, 4.0, 40.0], &ALL, 0),
            // a wall with one side, the ground, a hollow seen from inside, a tree, a truck, a low shed
            block([12.0, 0.0, 0.0], [13.0, 6.0, 30.0], &[0], 0),
            block([12.0, 0.0, 0.0], [60.0, 4.0, 50.0], &[4], 0),
            { let mut m = block([12.0, 0.0, 0.0], [30.0, 8.0, 20.0], &ALL, 0); m.polys.iter_mut().for_each(|p| p.corners.reverse()); m },
            block([12.0, 0.0, 0.0], [18.0, 14.0, 6.0], &ALL, 1),
            block([12.0, 0.0, 0.0], [14.5, 3.8, 12.0], &ALL, 0),
            block([12.0, 0.0, 0.0], [18.0, 2.5, 6.0], &ALL, 0),
        ];
        assert_eq!(landmarks(none).iter().map(|m| m.objects[0]).collect::<Vec<_>>(), [0usize; 0]);
        // a wall across the road is one where a tunnel begins
        let wall = |z: f32| block([-12.0, 0.0, z], [12.0, 9.0, z + 1.0], &[0, 1, 2, 3, 4], 0);
        assert_eq!(landmarks(vec![wall(88.0), wall(20.0)]).iter().map(|m| m.objects[0]).collect::<Vec<_>>(), [0]);
    }
}
