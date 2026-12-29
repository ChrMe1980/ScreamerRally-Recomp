//! Geometry from Maya's terms to the game's: coordinates, polygon winding, texture tiles and
//! the world grid.
//!
//! * Game coordinates: `game = (-x, y, z) * 300` of Maya's metres (y up; the game's world is
//!   left-handed, so the x mirror). A polygon's visible side is where `(v1 - v0) x (v2 - v0)`
//!   points in game coordinates (the record's normal is its opposite, docs/re/native/
//!   polygons.md), so corner order is reversed whenever the whole mapping mirrors.
//! * Textures are clamped by the game (no repeat), so a face whose UVs cover several
//!   texture tiles is cut along whole-tile lines and each piece is moved into one tile.
//! * The grid: cells of 8192 units, boundaries on multiples of 8192. Drivable geometry is cut
//!   along them so that every piece lies inside the cell of its object (the physics looks
//!   only at the 3 x 3 cells around a car, docs/re/native/world.md).
//! * The game draws polygons of 3 or 4 corners: cut pieces are split into a fan of quads.

use crate::scene::{Matrix, Mesh, NO_UV};

/// Game units per metre.
pub const UNITS_PER_METRE: f64 = 300.0;
/// A grid cell's side in game units.
pub const CELL: f64 = 8192.0;
/// Cell index of a coordinate (`(c + 100000h) >> 13`, the game's rule).
pub fn cell_index(c: f64) -> i32 {
    ((c.floor() as i64 + 0x100000) >> 13) as i32
}

/// Maya metres to game units.
pub fn to_game(p: [f64; 3]) -> [f64; 3] {
    [-p[0] * UNITS_PER_METRE, p[1] * UNITS_PER_METRE, p[2] * UNITS_PER_METRE]
}

/// A polygon in game units with texture coordinates in texture units (0..1 across the
/// texture, v down: row 0 of the picture at v = 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Poly {
    pub p: Vec<[f64; 3]>,
    pub uv: Vec<[f64; 2]>,
    /// Scene material index.
    pub mat: u32,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Newell's normal (any polygon, not normalised; length = twice the area).
pub fn newell(p: &[[f64; 3]]) -> [f64; 3] {
    let mut n = [0.0; 3];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// The 3 x 3 part of a Maya matrix's determinant.
pub fn det3(m: &Matrix) -> f64 {
    let e = |i: usize| m[i] as f64;
    e(0) * (e(5) * e(10) - e(6) * e(9)) - e(1) * (e(4) * e(10) - e(6) * e(8)) + e(2) * (e(4) * e(9) - e(5) * e(8))
}

/// A mesh's faces, each corner mapped by `map` (to game units), with Maya's UVs turned to
/// texture units (v down). Corner order is reversed when `reverse` (the mapping mirrors).
/// Faces with fewer than 3 distinct corners are dropped.
pub fn mesh_polys(mesh: &Mesh, map: impl Fn([f64; 3]) -> [f64; 3], reverse: bool) -> Vec<Poly> {
    let pos: Vec<[f64; 3]> = mesh.positions.iter().map(|p| map([p[0] as f64, p[1] as f64, p[2] as f64])).collect();
    let mut out = Vec::with_capacity(mesh.face_sizes.len());
    for (mat, r) in mesh.faces() {
        let mut p = Vec::with_capacity(r.len());
        let mut uv = Vec::with_capacity(r.len());
        for c in r {
            p.push(pos[mesh.corner_pos[c] as usize]);
            let t = mesh.corner_uv[c];
            uv.push(if t == NO_UV {
                [0.0, 0.0]
            } else {
                let q = mesh.uvs[t as usize];
                [q[0] as f64, 1.0 - q[1] as f64]
            });
        }
        if reverse {
            p.reverse();
            uv.reverse();
        }
        let poly = cleanup(Poly { p, uv, mat });
        if poly.p.len() >= 3 {
            out.push(poly);
        }
    }
    out
}

/// The polygons of a scene node in world game units (the node's matrix applied).
pub fn node_world_polys(mesh: &Mesh, m: &Matrix) -> Vec<Poly> {
    let reverse = det3(m) > 0.0; // the x mirror reverses once more
    mesh_polys(mesh, |p| to_game(crate::scene::transform(m, p)), reverse)
}

/// Consecutive duplicate corners removed (exactly equal positions after rounding to the
/// game's integer units).
pub fn cleanup(mut poly: Poly) -> Poly {
    let key = |p: [f64; 3]| [p[0].round() as i64, p[1].round() as i64, p[2].round() as i64];
    let mut i = 0;
    while poly.p.len() >= 2 && i < poly.p.len() {
        let j = (i + 1) % poly.p.len();
        if key(poly.p[i]) == key(poly.p[j]) {
            poly.p.remove(j);
            poly.uv.remove(j);
        } else {
            i += 1;
        }
    }
    poly
}

/// Clip a convex polygon to the side where `f(p, uv) >= 0` (`f` linear along edges).
fn clip(poly: &Poly, f: impl Fn([f64; 3], [f64; 2]) -> f64) -> Poly {
    let n = poly.p.len();
    let mut out = Poly { p: Vec::with_capacity(n + 2), uv: Vec::with_capacity(n + 2), mat: poly.mat };
    let d: Vec<f64> = (0..n).map(|i| f(poly.p[i], poly.uv[i])).collect();
    for i in 0..n {
        let j = (i + 1) % n;
        if d[i] >= 0.0 {
            out.p.push(poly.p[i]);
            out.uv.push(poly.uv[i]);
        }
        if (d[i] >= 0.0) != (d[j] >= 0.0) {
            // the crossing, computed from the edge's ends in a fixed order so that the
            // neighbour sharing the edge gets exactly the same point
            let (a, b, da, db) = if (poly.p[i], d[i]) < (poly.p[j], d[j]) { (i, j, d[i], d[j]) } else { (j, i, d[j], d[i]) };
            let t = da / (da - db);
            out.p.push(std::array::from_fn(|k| poly.p[a][k] + (poly.p[b][k] - poly.p[a][k]) * t));
            out.uv.push(std::array::from_fn(|k| poly.uv[a][k] + (poly.uv[b][k] - poly.uv[a][k]) * t));
        }
    }
    out
}

/// True when a polygon is convex (all turns the same way around its normal).
pub fn is_convex(p: &[[f64; 3]]) -> bool {
    let n = newell(p);
    if len(n) < 1e-9 {
        return false;
    }
    (0..p.len()).all(|i| {
        let (a, b, c) = (p[i], p[(i + 1) % p.len()], p[(i + 2) % p.len()]);
        dot(cross(sub(b, a), sub(c, b)), n) >= -1e-9 * len(n)
    })
}

/// Largest distance of a corner from the polygon's best plane, relative to its size.
pub fn non_planarity(p: &[[f64; 3]]) -> f64 {
    let n = newell(p);
    let l = len(n);
    if l < 1e-9 {
        return 0.0;
    }
    let n = [n[0] / l, n[1] / l, n[2] / l];
    let c = centroid(p);
    let size = p.iter().map(|&q| len(sub(q, c))).fold(0.0, f64::max).max(1e-9);
    p.iter().map(|&q| dot(sub(q, c), n).abs()).fold(0.0, f64::max) / size
}

fn centroid(p: &[[f64; 3]]) -> [f64; 3] {
    let k = p.len() as f64;
    let s = p.iter().fold([0.0; 3], |a, q| [a[0] + q[0], a[1] + q[1], a[2] + q[2]]);
    [s[0] / k, s[1] / k, s[2] / k]
}

/// Convex, nearly planar pieces of any polygon: quads and triangles kept when they already
/// are convex and planar, everything else triangulated (ear clipping in the best plane).
pub fn convex_pieces(poly: Poly) -> Vec<Poly> {
    let n = poly.p.len();
    if n == 3 || (is_convex(&poly.p) && non_planarity(&poly.p) < 0.01) {
        return vec![poly];
    }
    if n == 4 {
        // a bent or concave quad: split along the diagonal that keeps both halves convex
        // (the shorter one when both do)
        let d02 = len(sub(poly.p[0], poly.p[2]));
        let d13 = len(sub(poly.p[1], poly.p[3]));
        let tri = |a: usize, b: usize, c: usize| Poly { p: vec![poly.p[a], poly.p[b], poly.p[c]], uv: vec![poly.uv[a], poly.uv[b], poly.uv[c]], mat: poly.mat };
        let ok02 = is_convex(&[poly.p[0], poly.p[1], poly.p[2]]) && is_convex(&[poly.p[0], poly.p[2], poly.p[3]]);
        let ok13 = is_convex(&[poly.p[1], poly.p[2], poly.p[3]]) && is_convex(&[poly.p[1], poly.p[3], poly.p[0]]);
        return if ok02 && (!ok13 || d02 <= d13) { vec![tri(0, 1, 2), tri(0, 2, 3)] } else { vec![tri(1, 2, 3), tri(1, 3, 0)] };
    }
    ear_clip(poly)
}

fn ear_clip(poly: Poly) -> Vec<Poly> {
    let nrm = newell(&poly.p);
    let mut idx: Vec<usize> = (0..poly.p.len()).collect();
    let mut out = Vec::new();
    let tri = |a: usize, b: usize, c: usize| Poly { p: vec![poly.p[a], poly.p[b], poly.p[c]], uv: vec![poly.uv[a], poly.uv[b], poly.uv[c]], mat: poly.mat };
    let mut guard = 0;
    while idx.len() > 3 && guard < 10000 {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for i in 0..m {
            let (a, b, c) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (pa, pb, pc) = (poly.p[a], poly.p[b], poly.p[c]);
            if dot(cross(sub(pb, pa), sub(pc, pb)), nrm) <= 0.0 {
                continue; // reflex corner
            }
            let inside = idx.iter().any(|&k| k != a && k != b && k != c && in_triangle(poly.p[k], pa, pb, pc, nrm));
            if !inside {
                cut = Some(i);
                break;
            }
        }
        let i = cut.unwrap_or(0);
        out.push(tri(idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]));
        idx.remove(i);
    }
    if idx.len() == 3 {
        out.push(tri(idx[0], idx[1], idx[2]));
    }
    out
}

fn in_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3], n: [f64; 3]) -> bool {
    let s = |u: [f64; 3], v: [f64; 3]| dot(cross(sub(v, u), sub(p, u)), n);
    s(a, b) >= 0.0 && s(b, c) >= 0.0 && s(c, a) >= 0.0
}

/// The same polygon with its texture coordinates moved by whole tiles, so that they begin in the tile [0, 1]; what
/// reaches past it repeats the picture (the port's renderer wraps it there).
pub fn home_tile(mut poly: Poly) -> Poly {
    for k in 0..2 {
        let least = (poly.uv.iter().map(|t| t[k]).fold(f64::MAX, f64::min) + 1e-6).floor();
        for t in &mut poly.uv {
            t[k] = (t[k] - least).max(0.0);
        }
    }
    poly
}

/// How far a polygon reaches along each axis.
pub fn extent(poly: &Poly) -> [f64; 3] {
    std::array::from_fn(|k| poly.p.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - poly.p.iter().map(|p| p[k]).fold(f64::MAX, f64::min))
}

/// The cell that holds a polygon's centre.
pub fn cell_of(poly: &Poly) -> (i32, i32) {
    let c = centroid(&poly.p);
    (cell_index(c[2]), cell_index(c[0]))
}

/// Cut a convex polygon along the grid's cell lines (x and z): pieces with their cell (row
/// from z, column from x).
pub fn split_cells(poly: Poly) -> Vec<((i32, i32), Poly)> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &poly.p {
        for (k, a) in [0usize, 2].into_iter().enumerate() {
            lo[k] = lo[k].min(p[a]);
            hi[k] = hi[k].max(p[a]);
        }
    }
    let mut pieces = vec![poly];
    for (k, axis) in [0usize, 2].into_iter().enumerate() {
        let (first, last) = ((lo[k] / CELL).floor() as i64 + 1, (hi[k] / CELL).ceil() as i64 - 1);
        for line in first..=last {
            let l = line as f64 * CELL;
            let mut next = Vec::with_capacity(pieces.len() * 2);
            for p in pieces {
                for q in [clip(&p, |q, _| l - q[axis]), clip(&p, |q, _| q[axis] - l)] {
                    let q = cleanup(q);
                    if q.p.len() >= 3 && len(newell(&q.p)) > 1e-3 {
                        next.push(q);
                    }
                }
            }
            pieces = next;
        }
    }
    pieces
        .into_iter()
        .map(|p| {
            let c = centroid(&p.p);
            ((cell_index(c[2]), cell_index(c[0])), p)
        })
        .collect()
}

/// Cut a convex polygon along horizontal planes a cell apart (y = k x [`CELL`]): pieces
/// with their band (k).
pub fn split_bands(poly: Poly) -> Vec<(i32, Poly)> {
    let (lo, hi) = poly.p.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[1]), hi.max(q[1])));
    let mut pieces = vec![poly];
    let (first, last) = ((lo / CELL).floor() as i64 + 1, (hi / CELL).ceil() as i64 - 1);
    for line in first..=last {
        let l = line as f64 * CELL;
        let mut next = Vec::with_capacity(pieces.len() * 2);
        for p in pieces {
            for q in [clip(&p, |q, _| l - q[1]), clip(&p, |q, _| q[1] - l)] {
                let q = cleanup(q);
                if q.p.len() >= 3 && len(newell(&q.p)) > 1e-3 {
                    next.push(q);
                }
            }
        }
        pieces = next;
    }
    pieces.into_iter().map(|p| ((centroid(&p.p)[1] / CELL).floor() as i32, p)).collect()
}

/// A convex polygon as polygons of at most 4 corners (a fan of quads from corner 0).
pub fn fan(poly: Poly) -> Vec<Poly> {
    if poly.p.len() <= 4 {
        return vec![poly];
    }
    let mut out = Vec::new();
    let mut i = 1;
    while i + 1 < poly.p.len() {
        let end = (i + 3).min(poly.p.len());
        let mut ids = vec![0];
        ids.extend(i..end);
        out.push(Poly { p: ids.iter().map(|&k| poly.p[k]).collect(), uv: ids.iter().map(|&k| poly.uv[k]).collect(), mat: poly.mat });
        i = end - 1;
    }
    out
}

/// Twice the area of a polygon (game units squared).
pub fn area2(p: &[[f64; 3]]) -> f64 {
    len(newell(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x0: f64, z0: f64, x1: f64, z1: f64, u: [f64; 2]) -> Poly {
        Poly { p: vec![[x0, 0.0, z0], [x1, 0.0, z0], [x1, 0.0, z1], [x0, 0.0, z1]], uv: vec![[0.0, 0.0], [u[0], 0.0], [u[0], u[1]], [0.0, u[1]]], mat: 0 }
    }

    #[test]
    fn cells_follow_the_game_rule() {
        assert_eq!(cell_index(0.0), 128);
        assert_eq!(cell_index(-1.0), 127);
        assert_eq!(cell_index(8191.0), 128);
        assert_eq!(cell_index(8192.0), 129);
        assert_eq!(cell_index(-1048576.0), 0);
    }

    #[test]
    fn mirror_reverses_winding() {
        // a Maya floor quad, counter-clockwise from above (+y): visible side up
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            uvs: vec![],
            face_sizes: vec![4],
            face_material: vec![0],
            corner_pos: vec![0, 1, 2, 3],
            corner_uv: vec![NO_UV; 4],
            ..Default::default()
        };
        let maya_n = newell(&mesh.positions.iter().map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect::<Vec<_>>());
        assert!(maya_n[1] > 0.0);
        let polys = mesh_polys(&mesh, to_game, true);
        let p = &polys[0].p;
        let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        assert!(c[1] > 0.0, "in game coordinates the visible side must stay up: {c:?}");
    }

    #[test]
    fn coordinates_begin_in_the_first_tile() {
        let q = home_tile(Poly { p: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]], uv: vec![[-1.5, 2.0], [0.5, 2.25], [0.0, 3.0]], mat: 0 });
        assert_eq!(q.uv, vec![[0.5, 0.0], [2.5, 0.25], [2.0, 1.0]]);
    }

    #[test]
    fn grid_cut() {
        // 2.5 cells across x, inside one row
        let pieces = split_cells(quad(-4096.0, 100.0, 16384.0, 200.0, [1.0, 1.0]));
        let cols: Vec<i32> = pieces.iter().map(|(c, _)| c.1).collect();
        assert_eq!(cols, vec![127, 128, 129]);
        let total: f64 = pieces.iter().map(|(_, p)| area2(&p.p)).sum();
        assert!((total - 2.0 * 20480.0 * 100.0).abs() < 1e-3);
        // shared edges: both sides of a cut get the same point
        let a = split_cells(Poly { p: vec![[-100.0, 0.0, 0.0], [100.0, 5.0, 0.0], [100.0, 0.0, 50.0]], uv: vec![[0.0; 2]; 3], mat: 0 });
        let b = split_cells(Poly { p: vec![[100.0, 5.0, 0.0], [-100.0, 0.0, 0.0], [-100.0, 0.0, -50.0]], uv: vec![[0.0; 2]; 3], mat: 0 });
        let on_line = |v: &Vec<((i32, i32), Poly)>| -> Vec<[f64; 3]> { v.iter().flat_map(|(_, p)| p.p.iter().copied()).filter(|q| q[0] == 0.0).collect() };
        let (pa, pb) = (on_line(&a), on_line(&b));
        assert!(pa.iter().any(|q| pb.contains(q)));
    }

    #[test]
    fn fans_and_pieces() {
        let oct: Vec<[f64; 3]> = (0..8).map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 8.0;
            [a.cos() * 100.0, 0.0, -a.sin() * 100.0]
        }).collect();
        let poly = Poly { uv: vec![[0.0; 2]; 8], p: oct, mat: 0 };
        let parts = fan(poly.clone());
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.p.len() <= 4 && p.p.len() >= 3));
        let total: f64 = parts.iter().map(|p| area2(&p.p)).sum();
        assert!((total - area2(&poly.p)).abs() < 1e-6);
        // a concave L-shape gets triangulated with the same area
        let l = Poly { p: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 0.0, -10.0], [10.0, 0.0, -10.0], [10.0, 0.0, -20.0], [0.0, 0.0, -20.0]], uv: vec![[0.0; 2]; 6], mat: 0 };
        let tris = convex_pieces(l.clone());
        assert_eq!(tris.len(), 4);
        let total: f64 = tris.iter().map(|p| area2(&p.p)).sum();
        assert!((total - area2(&l.p)).abs() < 1e-6);
    }
}
