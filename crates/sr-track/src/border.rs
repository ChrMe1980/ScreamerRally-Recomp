//! The track's border and road directions for the physics (docs/re/track/physics.md): the
//! cells' +0Ch records (wall lines) and +08h records (road points).
//!
//! * The border is implicit in the game: a car point over no drivable polygon is pushed back
//!   onto the nearest wall line. So the wall lines follow the whole edge of the drivable
//!   surface (every boundary loop of the ROAD polygons: outer and inner edges, holes): one
//!   every [`WALL_STEP`] units, [`WALL_INSET`] units inside the surface, in the direction the
//!   edge has over [`WALL_SMOOTH`] units to either side, its normal towards the road. The
//!   game takes the line whose middle is nearest and moves the point onto it however far it
//!   goes: with long lines a car was thrown up to a metre into the road beside a bend's
//!   corners. Each record lies in the cell of its midpoint.
//! * Road points give the direction of travel wherever a car is (its heading at the start,
//!   the wall response, the AI): every [`POINT_STEP`] units along the AI line, plus one at
//!   [`POINT_STEP`] units of wall with the direction of the nearest line point, so that every
//!   cell a car can reach has one within its 3 x 3 cells.
//! * Bridges: where drivable surfaces lie over one another ([`stacked_cells`]), the game's
//!   searches would mix the levels (they have no heights). Every record knows its height
//!   (the wall's edge, the line's surface followed level by level), and the cells around a
//!   crossing get a level table ([`lev`], `MAPnLEV.SR`) that the port uses to keep each car's
//!   searches on its own level (`crates/sr-runtime/src/bridges.rs`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::TAU;

use crate::derive;
use crate::geom::{self, Poly};
use crate::gfx::CellExtra;

/// From one wall line to the next (game units, half a metre; the originals' lie 3843 apart on
/// average, along much wider bends).
pub const WALL_STEP: f64 = 150.0;
/// A wall line's direction is the edge's from this far before it to this far after it: the
/// corners of the road's polygons are rounded for a car that slides along them.
pub const WALL_SMOOTH: f64 = 400.0;
/// Wall lines lie this far inside the drivable surface (the pushed point lands 2 units
/// further in; the surface must reach past the line, physics.md).
pub const WALL_INSET: f64 = 6.0;
/// Road points along the AI line (the originals: about 700 units apart).
pub const POINT_STEP: f64 = 700.0;
/// Boundary loops shorter than this are cracks, not edges (reported when they have an area).
const MIN_LOOP: f64 = 600.0;
/// A crack with less area than this seen from above (0.2 x 0.2 m) is no hole for a car (the
/// game's ground test tries the point nudged up to 16 units).
const MIN_HOLE_AREA: f64 = 60.0 * 60.0;

/// Area of a closed polyline seen from above (x, z).
fn area_xz(l: &[[f64; 2]]) -> f64 {
    let n = l.len();
    ((0..n).map(|i| l[i][0] * l[(i + 1) % n][1] - l[(i + 1) % n][0] * l[i][1]).sum::<f64>() / 2.0).abs()
}

/// Point-in-surface test over the drivable polygons, seen from above.
pub struct Coverage {
    polys: Vec<Vec<[f64; 2]>>,
    /// The polygons in 3D, for heights.
    full: Vec<Vec<[f64; 3]>>,
    grid: HashMap<(i64, i64), Vec<usize>>,
}

const BUCKET: f64 = 2048.0;

impl Coverage {
    pub fn new(polys: &[Poly]) -> Coverage {
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let flat: Vec<Vec<[f64; 2]>> = polys.iter().map(|p| p.p.iter().map(|q| [q[0], q[2]]).collect()).collect();
        for (i, p) in flat.iter().enumerate() {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for q in p {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            for bx in (lo[0] / BUCKET).floor() as i64..=(hi[0] / BUCKET).floor() as i64 {
                for bz in (lo[1] / BUCKET).floor() as i64..=(hi[1] / BUCKET).floor() as i64 {
                    grid.entry((bx, bz)).or_default().push(i);
                }
            }
        }
        Coverage { polys: flat, full: polys.iter().map(|p| p.p.clone()).collect(), grid }
    }

    /// The surface's height at (x, z): the plane of the first polygon covering it.
    pub fn height(&self, p: [f64; 2]) -> Option<f64> {
        let key = ((p[0] / BUCKET).floor() as i64, (p[1] / BUCKET).floor() as i64);
        let i = *self.grid.get(&key)?.iter().find(|&&i| inside(&self.polys[i], p))?;
        let v = &self.full[i];
        let n = geom::newell(v);
        if n[1].abs() < 1e-9 {
            return Some(v[0][1]);
        }
        Some(v[0][1] - (n[0] * (p[0] - v[0][0]) + n[2] * (p[1] - v[0][2])) / n[1])
    }

    /// Some polygon covers the point (x, z) (edges included).
    pub fn covers(&self, p: [f64; 2]) -> bool {
        let key = ((p[0] / BUCKET).floor() as i64, (p[1] / BUCKET).floor() as i64);
        self.grid.get(&key).is_some_and(|ids| ids.iter().any(|&i| inside(&self.polys[i], p)))
    }

    /// The heights of every polygon covering (x, z).
    pub fn heights(&self, p: [f64; 2]) -> Vec<f64> {
        let key = ((p[0] / BUCKET).floor() as i64, (p[1] / BUCKET).floor() as i64);
        let Some(ids) = self.grid.get(&key) else { return Vec::new() };
        ids.iter().filter(|&&i| inside(&self.polys[i], p)).map(|&i| plane_height(&self.full[i], p)).collect()
    }
}

fn plane_height(v: &[[f64; 3]], p: [f64; 2]) -> f64 {
    let n = geom::newell(v);
    if n[1].abs() < 1e-9 {
        return v[0][1];
    }
    v[0][1] - (n[0] * (p[0] - v[0][0]) + n[2] * (p[1] - v[0][2])) / n[1]
}

/// Least height between two drivable surfaces over one another for them to count as stacked
/// (a bridge, an overpass): 1.5 m.
pub const STACK_GAP: f64 = 450.0;

/// Places where drivable surfaces lie over one another, grouped by grid cell: (centre (x, z),
/// lowest and highest surface there). The game's ground test takes the first polygon found
/// under a point whatever its height (docs/re/track/physics.md, "Overlaps"), so a car there
/// can be thrown from one level to the other.
pub fn stacked(polys: &[Poly], cover: &Coverage) -> Vec<([f64; 2], f64, f64)> {
    let mut cells: BTreeMap<(i32, i32), (f64, f64, usize, f64, f64)> = BTreeMap::new();
    for poly in polys {
        let k = poly.p.len() as f64;
        let c = poly.p.iter().fold([0.0; 3], |a, q| [a[0] + q[0] / k, a[1] + q[1] / k, a[2] + q[2] / k]);
        let hs = cover.heights([c[0], c[2]]);
        let (lo, hi) = hs.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)));
        if hs.len() >= 2 && hi - lo > STACK_GAP {
            let e = cells.entry((geom::cell_index(c[2]), geom::cell_index(c[0]))).or_insert((0.0, 0.0, 0, f64::MAX, f64::MIN));
            e.0 += c[0];
            e.1 += c[2];
            e.2 += 1;
            e.3 = e.3.min(lo);
            e.4 = e.4.max(hi);
        }
    }
    cells.values().map(|&(x, z, n, lo, hi)| ([x / n as f64, z / n as f64], lo, hi)).collect()
}

/// Inside a polygon seen from above (any winding; ray crossing).
fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
    }
    c
}

/// A wall line: A to B with the road on the side of n = (-dz, dx) / |B - A|, at height y (the
/// edge's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub y: f64,
}

impl Wall {
    pub fn phi(&self) -> f64 {
        (self.b[0] - self.a[0]).atan2(self.b[1] - self.a[1]).rem_euclid(TAU)
    }

    pub fn mid(&self) -> [f64; 2] {
        [(self.a[0] + self.b[0]) / 2.0, (self.a[1] + self.b[1]) / 2.0]
    }

    /// The record: phi (float), midpoint, A, B (i32).
    pub fn record(&self) -> [u8; 28] {
        let mut r = [0u8; 28];
        r[0..4].copy_from_slice(&(self.phi() as f32).to_le_bytes());
        let m = self.mid();
        let ints = [m[0], m[1], self.a[0], self.a[1], self.b[0], self.b[1]].map(|v| v.round() as i32);
        for (k, v) in ints.iter().enumerate() {
            r[4 + 4 * k..8 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        r
    }
}

/// The wall lines along every edge of the drivable surface; with messages about edges that
/// look wrong.
pub fn walls(polys: &[Poly], cover: &Coverage, notes: &mut Vec<String>) -> Vec<Wall> {
    let mut out = Vec::new();
    let mut cracks: Vec<([f64; 2], f64)> = Vec::new();
    for l3 in derive::boundary_loops_3d(polys, 10.0) {
        let l: Vec<[f64; 2]> = l3.iter().map(|p| [p[0], p[2]]).collect();
        let len = derive::length(&l);
        if len < MIN_LOOP {
            // a hole the car can fall into has an area seen from above; T-junctions (a
            // vertex of one face on the edge of the next, e.g. a gutter's dip) have none
            if area_xz(&l) > MIN_HOLE_AREA {
                let k = l.len() as f64;
                cracks.push((l.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k]), len));
            }
            continue;
        }
        // the edge by its length
        let n = l3.len();
        let mut along = vec![0.0];
        for i in 0..n {
            along.push(along[i] + dist2(l[i], l[(i + 1) % n]).sqrt());
        }
        let total = along[n];
        let at = |s: f64| -> [f64; 3] {
            let s = s.rem_euclid(total);
            let i = along.partition_point(|&v| v <= s).clamp(1, n) - 1;
            let t = (s - along[i]) / (along[i + 1] - along[i]).max(1e-9);
            std::array::from_fn(|k| l3[i][k] + (l3[(i + 1) % n][k] - l3[i][k]) * t)
        };
        let count = (total / WALL_STEP).ceil() as usize;
        let half = total / count as f64 / 2.0;
        for i in 0..count {
            let s = (2 * i + 1) as f64 * half;
            let (p, q, r) = (at(s), at(s - WALL_SMOOTH), at(s + WALL_SMOOTH));
            let y = p[1];
            let d = [r[0] - q[0], r[2] - q[2]];
            let dl = d[0].hypot(d[1]);
            if dl < 1.0 {
                continue;
            }
            let nrm = [-d[1] / dl, d[0] / dl];
            let m = [p[0], p[2]];
            let (a, b) = ([m[0] - d[0] / dl * half, m[1] - d[1] / dl * half], [m[0] + d[0] / dl * half, m[1] + d[1] / dl * half]);
            // which side the surface is on: probe a little to each side
            let probe = |s: f64| cover.covers([m[0] + nrm[0] * s, m[1] + nrm[1] * s]);
            let into = match (probe(40.0), probe(-40.0)) {
                (true, false) => 1.0,
                (false, true) => -1.0,
                // a sliver or a corner: the side with more surface a bit further in
                _ => {
                    let far = |s: f64| (1..=6).filter(|k| probe(s * 80.0 * *k as f64)).count();
                    if far(1.0) >= far(-1.0) { 1.0 } else { -1.0 }
                }
            };
            let shift = [nrm[0] * into * WALL_INSET, nrm[1] * into * WALL_INSET];
            let (a, b) = ([a[0] + shift[0], a[1] + shift[1]], [b[0] + shift[0], b[1] + shift[1]]);
            // the normal towards the road
            out.push(if into > 0.0 { Wall { a, b, y } } else { Wall { a: b, b: a, y } });
        }
    }
    if !cracks.is_empty() {
        // Maya's metres: x = -game x / 300, z = game z / 300
        let places: Vec<String> = cracks
            .iter()
            .take(8)
            .map(|(p, len)| format!("x {:.1} z {:.1} ({:.2} m round)", -p[0] / geom::UNITS_PER_METRE, p[1] / geom::UNITS_PER_METRE, len / geom::UNITS_PER_METRE))
            .collect();
        notes.push(format!(
            "{} small hole(s) in the road surface (a car stops dead there as at a wall) at {}{}: merge the vertices there (Mesh > Merge) or fill the holes",
            cracks.len(),
            places.join("; "),
            if cracks.len() > places.len() { "; ..." } else { "" }
        ));
    }
    out
}

/// A road point: where, the direction of travel there (psi, with forward = (sin psi, -cos psi)
/// in (x, z): the car's heading convention), and the road's height there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadPoint {
    pub p: [f64; 2],
    pub psi: f64,
    pub y: f64,
}

/// Heights of a closed line's points on the drivable surface, followed level by level: where
/// surfaces are stacked, the one nearest the previous point's height (the line goes on along
/// its own road). The line starts on a single level (the start is never on a bridge).
pub fn line_heights(line: &[[f64; 2]], cover: &Coverage) -> Vec<f64> {
    let mut out = Vec::with_capacity(line.len());
    let mut last: Option<f64> = None;
    for &p in line {
        let hs = cover.heights(p);
        let h = match (last, hs.is_empty()) {
            (_, true) => last.unwrap_or(0.0),
            (None, false) => hs.iter().cloned().fold(f64::MAX, f64::min),
            (Some(prev), false) => hs.iter().cloned().min_by(|a, b| (a - prev).abs().total_cmp(&(b - prev).abs())).unwrap(),
        };
        last = Some(h);
        out.push(h);
    }
    out
}

/// Road points: every [`POINT_STEP`] along the line, and as often along the walls, a step
/// inside the road from them.
pub fn road_points(line: &[[f64; 2]], walls: &[Wall], cover: &Coverage) -> Vec<RoadPoint> {
    let mut out = Vec::new();
    let n = line.len();
    if n < 2 {
        return out;
    }
    let dense = derive::resample(line, POINT_STEP);
    let heights = line_heights(&dense, cover);
    let m = dense.len();
    let psi = |i: usize| {
        let (p, q) = (dense[(i + m - 1) % m], dense[(i + 1) % m]);
        (q[0] - p[0]).atan2(-(q[1] - p[1])).rem_euclid(TAU)
    };
    for i in 0..m {
        out.push(RoadPoint { p: dense[i], psi: psi(i), y: heights[i] });
    }
    for w in walls.iter().step_by((POINT_STEP / WALL_STEP) as usize) {
        let c = w.mid();
        // the direction of the nearest line point on the wall's level
        let j = (0..m)
            .min_by(|&a, &b| {
                let da = dist2(dense[a], c) + ((heights[a] - w.y) * 4.0).powi(2);
                let db = dist2(dense[b], c) + ((heights[b] - w.y) * 4.0).powi(2);
                da.total_cmp(&db)
            })
            .unwrap();
        // a step inside the road from the wall
        let d = [w.b[0] - w.a[0], w.b[1] - w.a[1]];
        let dl = d[0].hypot(d[1]).max(1e-9);
        out.push(RoadPoint { p: [c[0] - d[1] / dl * 100.0, c[1] + d[0] / dl * 100.0], psi: psi(j), y: w.y });
    }
    out
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// The road point record: psi (float), x, z (i32).
pub fn point_record(p: [f64; 2], psi: f64) -> [u8; 12] {
    let mut r = [0u8; 12];
    r[0..4].copy_from_slice(&(psi as f32).to_le_bytes());
    r[4..8].copy_from_slice(&(p[0].round() as i32).to_le_bytes());
    r[8..12].copy_from_slice(&(p[1].round() as i32).to_le_bytes());
    r
}

/// Both kinds of records by cell, with their heights.
pub fn cell_records(walls: &[Wall], points: &[RoadPoint]) -> BTreeMap<(i32, i32), CellExtra> {
    let mut cells: BTreeMap<(i32, i32), CellExtra> = BTreeMap::new();
    let cell = |p: [f64; 2]| (geom::cell_index(p[1]), geom::cell_index(p[0]));
    for w in walls {
        let m = [w.mid()[0].round(), w.mid()[1].round()];
        let e = cells.entry(cell(m)).or_default();
        e.rec1c.push(w.record());
        e.h1c.push(w.y.round() as i32);
    }
    for r in points {
        let q = [r.p[0].round(), r.p[1].round()];
        let e = cells.entry(cell(q)).or_default();
        e.rec8.push(point_record(r.p, r.psi));
        e.h8.push(r.y.round() as i32);
    }
    cells
}

/// Least clearance between two stacked drivable surfaces the port tells apart (5 m): a car
/// keeps to the surfaces from 2 m above its wheels to 4 m below them
/// (`crates/sr-runtime/src/bridges.rs`).
pub const BRIDGE_CLEARANCE: f64 = 1500.0;

/// Where drivable surfaces lie over one another: the cells that hold such places, and the
/// smallest height between two stacked surfaces found.
pub fn stacked_cells(polys: &[Poly], cover: &Coverage) -> (BTreeSet<(i32, i32)>, f64) {
    let mut cells = BTreeSet::new();
    let mut least = f64::MAX;
    for poly in polys {
        let k = poly.p.len() as f64;
        let c = poly.p.iter().fold([0.0; 3], |a, q| [a[0] + q[0] / k, a[1] + q[1] / k, a[2] + q[2] / k]);
        let mut hs = cover.heights([c[0], c[2]]);
        hs.sort_by(|a, b| a.total_cmp(b));
        let gaps = hs.windows(2).map(|w| w[1] - w[0]).filter(|&g| g > STACK_GAP);
        let mut any = false;
        for g in gaps {
            least = least.min(g);
            any = true;
        }
        if any {
            cells.insert((geom::cell_index(c[2]), geom::cell_index(c[0])));
        }
    }
    (cells, least)
}

/// The cells within one of `cells` (the 3 x 3 searches around any point near a crossing
/// reach them).
pub fn around(cells: &BTreeSet<(i32, i32)>) -> BTreeSet<(i32, i32)> {
    cells.iter().flat_map(|&(r, c)| (-1..=1).flat_map(move |dr| (-1..=1).map(move |dc| (r + dr, c + dc)))).collect()
}

/// The level table (`MAPnLEV.SR`, the port's own entry; the 1997 game never opens it): for
/// every cell near a crossing, the heights of its road points (+08h records) and wall lines
/// (+0Ch records) in the grid file's order.
///
/// ```text
/// "SRLV"  u32 version (1)  u32 cells
/// per cell: u16 row, u16 column, u32 road points, u32 wall lines, i32 heights (points, then walls)
/// ```
pub fn lev(cells: &BTreeSet<(i32, i32)>, extra: &BTreeMap<(i32, i32), CellExtra>) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"SRLV");
    b.extend_from_slice(&1u32.to_le_bytes());
    b.extend_from_slice(&(cells.len() as u32).to_le_bytes());
    let none = CellExtra::default();
    for &(r, c) in cells {
        let e = extra.get(&(r, c)).unwrap_or(&none);
        b.extend_from_slice(&(r as u16).to_le_bytes());
        b.extend_from_slice(&(c as u16).to_le_bytes());
        b.extend_from_slice(&(e.h8.len() as u32).to_le_bytes());
        b.extend_from_slice(&(e.h1c.len() as u32).to_le_bytes());
        for h in e.h8.iter().chain(&e.h1c) {
            b.extend_from_slice(&h.to_le_bytes());
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(r0: f64, r1: f64, n: usize) -> Vec<Poly> {
        let p = |r: f64, i: usize| {
            let a = i as f64 / n as f64 * TAU;
            [r * a.cos(), 0.0, r * a.sin()]
        };
        (0..n).map(|i| Poly { p: vec![p(r0, i), p(r1, i), p(r1, i + 1), p(r0, i + 1)], uv: vec![[0.0; 2]; 4], mat: 0 }).collect()
    }

    #[test]
    fn walls_face_the_road() {
        let polys = ring(40_000.0, 43_600.0, 160);
        let cover = Coverage::new(&polys);
        assert!(cover.covers([41_800.0, 0.0]));
        assert!(!cover.covers([39_000.0, 0.0]));
        let mut notes = Vec::new();
        let w = walls(&polys, &cover, &mut notes);
        assert!(notes.is_empty());
        // both edges, chords of at most the step
        let outer = w.iter().filter(|w| w.mid()[0].hypot(w.mid()[1]) > 41_800.0).count();
        assert!(outer > 150 && w.len() - outer > 150, "{outer} / {}", w.len());
        for wall in &w {
            let d = [wall.b[0] - wall.a[0], wall.b[1] - wall.a[1]];
            let l = d[0].hypot(d[1]);
            assert!(l <= WALL_STEP * 1.05);
            // n = (-cos phi, sin phi) points into the road
            let phi = wall.phi();
            let n = [-phi.cos(), phi.sin()];
            let m = wall.mid();
            assert!(cover.covers([m[0] + n[0] * 50.0, m[1] + n[1] * 50.0]));
            // the line lies inside the surface
            assert!(cover.covers(m));
        }
    }

    #[test]
    fn road_points_follow_travel() {
        // a circle travelled counter-clockwise seen with x right and z up
        let line: Vec<[f64; 2]> = (0..400).map(|i| {
            let a = i as f64 / 400.0 * TAU;
            [41_800.0 * a.cos(), 41_800.0 * a.sin()]
        }).collect();
        let pts = road_points(&line, &[], &Coverage::new(&ring(40_000.0, 43_600.0, 160)));
        assert!(pts.len() > 300);
        for r in pts.iter().take(50) {
            // forward = (sin psi, -cos psi) is the tangent (-z, x) / r of this circle
            let f = [r.psi.sin(), -r.psi.cos()];
            let t = [-r.p[1] / 41_800.0, r.p[0] / 41_800.0];
            assert!(f[0] * t[0] + f[1] * t[1] > 0.99, "{:?} {}", r.p, r.psi);
            assert_eq!(r.y, 0.0);
        }
        let recs = cell_records(&[], &pts);
        let total: usize = recs.values().map(|c| c.rec8.len()).sum();
        assert_eq!(total, pts.len());
        // each in its own cell
        for (&(r, c), e) in &recs {
            for rec in &e.rec8 {
                let x = i32::from_le_bytes(rec[4..8].try_into().unwrap());
                let z = i32::from_le_bytes(rec[8..12].try_into().unwrap());
                assert_eq!((geom::cell_index(z as f64), geom::cell_index(x as f64)), (r, c));
            }
        }
    }

    /// A strip of quads along x (or z when `along_z`), `w` wide, at height y.
    fn strip(along_z: bool, from: f64, to: f64, w: f64, y: f64) -> Vec<Poly> {
        let n = 40;
        (0..n)
            .map(|i| {
                let (s0, s1) = (from + (to - from) * i as f64 / n as f64, from + (to - from) * (i + 1) as f64 / n as f64);
                let q = |s: f64, t: f64| if along_z { [t, y, s] } else { [s, y, t] };
                let p = if along_z { vec![q(s0, -w / 2.0), q(s0, w / 2.0), q(s1, w / 2.0), q(s1, -w / 2.0)] } else { vec![q(s0, -w / 2.0), q(s1, -w / 2.0), q(s1, w / 2.0), q(s0, w / 2.0)] };
                Poly { p, uv: vec![[0.0; 2]; 4], mat: 0 }
            })
            .collect()
    }

    #[test]
    fn bridge_levels() {
        // road A along x on the ground, road B along z 20 m above it
        let mut polys = strip(false, -20_000.0, 20_000.0, 3000.0, 0.0);
        polys.extend(strip(true, -20_000.0, 20_000.0, 3000.0, 6000.0));
        let cover = Coverage::new(&polys);
        let mut hs = cover.heights([0.0, 0.0]);
        hs.sort_by(|a, b| a.total_cmp(b));
        assert_eq!(hs, vec![0.0, 6000.0]);
        let (cells, least) = stacked_cells(&polys, &cover);
        assert!((least - 6000.0).abs() < 1.0, "{least}");
        assert!(cells.contains(&(128, 128)) || cells.contains(&(127, 127)), "{cells:?}");
        assert!(cells.iter().all(|&(r, c)| (126..=129).contains(&r) && (126..=129).contains(&c)), "{cells:?}");
        // a line along B keeps B's height through the crossing; along A, A's
        let along_b: Vec<[f64; 2]> = (0..60).map(|i| [0.0, -15_000.0 + 500.0 * i as f64]).collect();
        assert!(line_heights(&along_b, &cover).iter().all(|&h| h == 6000.0));
        let along_a: Vec<[f64; 2]> = (0..60).map(|i| [-15_000.0 + 500.0 * i as f64, 0.0]).collect();
        assert!(line_heights(&along_a, &cover).iter().all(|&h| h == 0.0));
        // the walls carry their edge's height
        let w = walls(&polys, &cover, &mut Vec::new());
        assert!(w.iter().any(|w| w.y == 6000.0) && w.iter().any(|w| w.y == 0.0));
        // the level table: per cell, the records' heights in the grid's order
        let pts = road_points(&along_b, &w, &cover);
        let extra = cell_records(&w, &pts);
        let near = around(&cells);
        let t = lev(&near, &extra);
        assert_eq!(&t[0..4], b"SRLV");
        assert_eq!(u32::from_le_bytes(t[8..12].try_into().unwrap()) as usize, near.len());
        let (r, c) = *near.iter().next().unwrap();
        assert_eq!((u16::from_le_bytes([t[12], t[13]]) as i32, u16::from_le_bytes([t[14], t[15]]) as i32), (r, c));
        let e = extra.get(&(r, c)).cloned().unwrap_or_default();
        assert_eq!(u32::from_le_bytes(t[16..20].try_into().unwrap()) as usize, e.h8.len());
        assert_eq!(u32::from_le_bytes(t[20..24].try_into().unwrap()) as usize, e.h1c.len());
    }
}
