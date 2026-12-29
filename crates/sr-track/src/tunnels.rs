//! Tunnels: where the road runs under a roof with walls on both sides (`docs/06-track-editor.md`,
//! "Tunnels"). Inside one a car's windows show the tunnel's reflection map instead of the sky's
//! (`crate::reflection`, `crates/sr-runtime/src/tunnels.rs`).
//!
//! They are found when the track is converted, from the scene alone: along the AI line, every
//! [`SAMPLE`] units, the road is *enclosed* where something solid (any scenery that is not a
//! cut-out) lies over the whole width of the road, [`ROOF`] above it, and stands beside it on
//! both sides at [`WALL_AT`]. An enclosed stretch of at least [`MIN_LENGTH`] is a tunnel. So a
//! bridge over the road is none (too short, and open at the sides), nor is a row of gates or
//! an avenue of trees (gaps between them, cut-outs), nor a gallery open on one side.
//!
//! The game's files carry them as the port's own table `MAP<n>TUN.SR` ([`Tunnels::to_bytes`];
//! the 1997 game never opens it); a track without a tunnel has none.

use std::collections::{HashMap, HashSet};

use crate::areas::Areas;
use crate::border::{Coverage, line_heights};
use crate::derive;
use crate::geom::{self, Poly};
use crate::scene::{Role, Scene};
use crate::world;

/// The road is looked at this often along the AI line (0.5 m).
pub const SAMPLE: f64 = 150.0;
/// A roof lies between these heights over the road (2.5 to 15 m).
pub const ROOF: [f64; 2] = [750.0, 4500.0];
/// Walls are looked for at this height over the road (1.5 m: over a guardrail) ...
pub const WALL_AT: f64 = 450.0;
/// ... up to this far outside the drivable surface (3 m).
pub const WALL_REACH: f64 = 900.0;
/// The shortest tunnel (30 m; a bridge over the road is 10 to 20 m wide).
pub const MIN_LENGTH: f64 = 9000.0;
/// Gaps up to this long inside one are cracks between its pieces (1 m).
const GAP: f64 = 300.0;
/// Two surfaces within this height of the line belong to the same road.
const LEVEL: f64 = 450.0;
/// Widest half road looked at (20 m).
const MAX_HALF: f64 = 6000.0;
/// Points of the kept centre line, about this far apart (5 m).
const PATH_STEP: f64 = 1500.0;
/// Near a mouth, how deep a place lies is measured from the mouth's plane; farther in than
/// this along the road (20 m) it is simply inside (the road may turn back behind the plane).
pub const MOUTH: f64 = 6000.0;

/// One tunnel: the road's centre line from mouth to mouth (game units, on the road), and half
/// the width of the road between its walls.
#[derive(Clone, Debug, PartialEq)]
pub struct Tunnel {
    pub path: Vec<[f32; 3]>,
    pub half: f32,
}

/// How deep places lie behind a tunnel's mouth: `n . p + d` game units (negative: still
/// outside).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depth {
    pub n: [f64; 3],
    pub d: f64,
}

impl Depth {
    /// Deep inside.
    pub const INSIDE: Depth = Depth { n: [0.0; 3], d: 1e9 };

    pub fn at(&self, p: [f64; 3]) -> f64 {
        self.n[0] * p[0] + self.n[1] * p[1] + self.n[2] * p[2] + self.d
    }
}

impl Tunnel {
    pub fn length(&self) -> f64 {
        self.path.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    /// For a place in the tunnel or up to [`MOUTH`] in front of it, on its road: how deep it
    /// and the places around it lie behind the nearer mouth.
    pub fn depth(&self, p: [f64; 3]) -> Option<Depth> {
        let n = self.path.len();
        if n < 2 {
            return None;
        }
        let f = |i: usize| self.path[i].map(|v| v as f64);
        // the mouths: where, and the level direction into the tunnel
        let into = |a: usize, b: usize| {
            let (a, b) = (f(a), f(b));
            let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
            let l = dx.hypot(dz).max(1e-9);
            [dx / l, dz / l]
        };
        let mouths = [(f(0), into(0, 1)), (f(n - 1), into(n - 1, n - 2))];
        let len = self.length();
        // the nearest point of the line, lengthened straight out of both mouths
        let out = |m: ([f64; 3], [f64; 2])| [m.0[0] - m.1[0] * MOUTH, m.0[1], m.0[2] - m.1[1] * MOUTH];
        let mut segs = vec![(out(mouths[0]), f(0), -MOUTH, 0.0)];
        let mut s = 0.0;
        for i in 1..n {
            let l = dist(self.path[i - 1], self.path[i]);
            segs.push((f(i - 1), f(i), s, s + l));
            s += l;
        }
        segs.push((f(n - 1), out(mouths[1]), len, len + MOUTH));
        let mut best: Option<(f64, f64)> = None;
        for (a, b, sa, sb) in segs {
            let d = [b[0] - a[0], b[2] - a[2]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = if l2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[2] - a[2]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let off = (p[0] - a[0] - d[0] * t).hypot(p[2] - a[2] - d[1] * t);
            let up = p[1] - a[1] - (b[1] - a[1]) * t;
            // on this road: between its walls, not on a road over or under it
            if off <= self.half as f64 + WALL_REACH && (-ROOF[0]..=ROOF[1]).contains(&up) && best.is_none_or(|(o, _)| off < o) {
                best = Some((off, sa + (sb - sa) * t));
            }
        }
        let s = best?.1;
        let (near, (at, dir)) = if s <= len - s { (s, mouths[0]) } else { (len - s, mouths[1]) };
        if near > MOUTH {
            return Some(Depth::INSIDE);
        }
        Some(Depth { n: [dir[0], 0.0, dir[1]], d: -(dir[0] * at[0] + dir[1] * at[2]) })
    }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f64 {
    (0..3).map(|k| (b[k] as f64 - a[k] as f64).powi(2)).sum::<f64>().sqrt()
}

/// A track's tunnels, in driving order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tunnels(pub Vec<Tunnel>);

impl Tunnels {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// [`Tunnel::depth`] of the tunnel a place belongs to.
    pub fn depth(&self, p: [f64; 3]) -> Option<Depth> {
        self.0.iter().find_map(|t| t.depth(p))
    }

    /// For the build's summary line: how long each is and where (Maya's metres, and the
    /// areas it lies in when the track has any).
    pub fn describe(&self, areas: &Areas) -> String {
        let at = |p: [f32; 3]| format!("x {:.0} z {:.0}", -p[0] as f64 / geom::UNITS_PER_METRE, p[2] as f64 / geom::UNITS_PER_METRE);
        let one = |t: &Tunnel| {
            let mut labels: Vec<&str> = t.path.iter().filter_map(|&p| areas.at(p)).collect();
            labels.dedup();
            let labels = if labels.is_empty() { String::new() } else { format!(", areas {}", labels.join(" ")) };
            format!(", a tunnel of {:.0} m (from {} to {}{labels})", t.length() / geom::UNITS_PER_METRE, at(t.path[0]), at(*t.path.last().unwrap()))
        };
        self.0.iter().map(one).collect()
    }

    /// The table `MAP<n>TUN.SR`:
    ///
    /// ```text
    /// "SRTN"  u32 version (1)  u32 tunnels
    /// per tunnel: f32 half width, u32 points, points x 3 f32 (x, y, z; mouth to mouth)
    /// ```
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = b"SRTN".to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(self.0.len() as u32).to_le_bytes());
        for t in &self.0 {
            b.extend_from_slice(&t.half.to_le_bytes());
            b.extend_from_slice(&(t.path.len() as u32).to_le_bytes());
            t.path.iter().flatten().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        }
        b
    }

    pub fn parse(b: &[u8]) -> Result<Tunnels, String> {
        let word = |o: usize| b.get(o..o + 4).map(|s| <[u8; 4]>::try_from(s).unwrap()).ok_or("truncated");
        if b.get(0..4) != Some(b"SRTN") || u32::from_le_bytes(word(4)?) != 1 {
            return Err("not a version 1 tunnel table".into());
        }
        let mut o = 12;
        let mut out = Vec::new();
        for _ in 0..u32::from_le_bytes(word(8)?) {
            let half = f32::from_le_bytes(word(o)?);
            let n = u32::from_le_bytes(word(o + 4)?) as usize;
            o += 8;
            if n < 2 || n > b.len() / 12 {
                return Err(format!("a tunnel of {n} points"));
            }
            let mut path = Vec::with_capacity(n);
            for _ in 0..n {
                path.push([f32::from_le_bytes(word(o)?), f32::from_le_bytes(word(o + 4)?), f32::from_le_bytes(word(o + 8)?)]);
                o += 12;
            }
            if !half.is_finite() || path.iter().flatten().any(|v| !v.is_finite()) {
                return Err("a tunnel's numbers are not finite".into());
            }
            out.push(Tunnel { path, half });
        }
        Ok(Tunnels(out))
    }
}

/// The polygons that can make a roof or a wall: the scenery near the line, without cut-outs.
struct Solid {
    roof: Coverage,
    tris: Vec<[[f64; 3]; 3]>,
    grid: HashMap<(i64, i64), Vec<usize>>,
}

const BUCKET: f64 = 2048.0;

fn bucket(v: f64) -> i64 {
    (v / BUCKET).floor() as i64
}

/// The buckets a set of points spans, seen from above.
fn buckets(p: &[[f64; 3]]) -> impl Iterator<Item = (i64, i64)> + use<> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in p {
        for (k, v) in [q[0], q[2]].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (bucket(lo[0])..=bucket(hi[0])).flat_map(move |x| (bucket(lo[1])..=bucket(hi[1])).map(move |z| (x, z)))
}

impl Solid {
    fn new(polys: Vec<Poly>) -> Solid {
        let mut tris = Vec::new();
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for p in &polys {
            for k in 1..p.p.len() - 1 {
                let t = [p.p[0], p.p[k], p.p[k + 1]];
                for b in buckets(&t) {
                    grid.entry(b).or_default().push(tris.len());
                }
                tris.push(t);
            }
        }
        Solid { roof: Coverage::new(&polys), tris, grid }
    }

    /// Something lies over (x, z) between two heights.
    fn over(&self, p: [f64; 2], from: f64, to: f64) -> bool {
        self.roof.heights(p).iter().any(|&h| (from..=to).contains(&h))
    }

    /// Something stands between two points.
    fn between(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        buckets(&[a, b]).any(|k| self.grid.get(&k).is_some_and(|ids| ids.iter().any(|&i| crosses(&self.tris[i], a, b))))
    }
}

/// The segment a-b crosses a triangle.
fn crosses(t: &[[f64; 3]; 3], a: [f64; 3], b: [f64; 3]) -> bool {
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (d, e1, e2) = (sub(b, a), sub(t[1], t[0]), sub(t[2], t[0]));
    let h = geom::cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-9 {
        return false;
    }
    let s = sub(a, t[0]);
    let u = dot(s, h) / det;
    let q = geom::cross(s, e1);
    let v = dot(d, q) / det;
    let w = dot(e2, q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&w)
}

/// The tunnels of a scene: `line` is its AI line (closed), `cover` its drivable surface.
pub fn find(scene: &Scene, line: &[[f64; 2]], cover: &Coverage) -> Tunnels {
    // only what stands near the road can enclose it
    let near: HashSet<(i64, i64)> = line.iter().flat_map(|p| (-5..=5).flat_map(move |x| (-5..=5).map(move |z| (bucket(p[0]) + x, bucket(p[1]) + z)))).collect();
    let cutout: Vec<bool> = (0..scene.materials.len()).map(|i| world::is_cutout(scene, i)).collect();
    let solid: Vec<Poly> = scene
        .nodes
        .iter()
        .filter(|n| matches!(n.role, Role::Scenery | Role::None))
        .filter_map(|n| n.mesh.and_then(|id| scene.mesh(id)).map(|m| geom::node_world_polys(m, &n.matrix)))
        .flatten()
        .filter(|p| !cutout[p.mat as usize] && buckets(&p.p).any(|b| near.contains(&b)))
        .collect();
    find_in(line, cover, solid)
}

fn find_in(line: &[[f64; 2]], cover: &Coverage, solid: Vec<Poly>) -> Tunnels {
    if line.len() < 3 || solid.is_empty() {
        return Tunnels::default();
    }
    let solid = Solid::new(solid);
    let pts = derive::resample(line, SAMPLE);
    let ys = line_heights(&pts, cover);
    let n = pts.len();
    // per sample: half the road's width when it is enclosed
    let enclosed: Vec<Option<f64>> = (0..n)
        .map(|i| {
            let (p, y) = (pts[i], ys[i]);
            if !solid.over(p, y + ROOF[0], y + ROOF[1]) {
                return None;
            }
            let (a, b) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
            let side = [-(b[1] - a[1]) / l, (b[0] - a[0]) / l];
            let at = |o: f64| [p[0] + side[0] * o, p[1] + side[1] * o];
            let on_road = |o: f64| cover.heights(at(o)).iter().any(|h| (h - y).abs() < LEVEL);
            let mut half = 0.0f64;
            for s in [1.0, -1.0] {
                let mut edge = 0.0;
                while edge < MAX_HALF && on_road(s * (edge + SAMPLE)) {
                    edge += SAMPLE;
                }
                let (from, to) = (at(0.0), at(s * (edge + SAMPLE + WALL_REACH)));
                if !solid.over(at(s * edge * 0.6), y + ROOF[0], y + ROOF[1]) || !solid.between([from[0], y + WALL_AT, from[1]], [to[0], y + WALL_AT, to[1]]) {
                    return None;
                }
                half = half.max(edge + SAMPLE);
            }
            Some(half)
        })
        .collect();
    let mut out = Vec::new();
    // runs of enclosed road, starting from an open place (a lap all in a tunnel: from 0)
    let first = enclosed.iter().position(|e| e.is_none()).unwrap_or(0);
    let gap = (GAP / SAMPLE) as usize;
    let mut k = 0;
    while k < n {
        let at = |k: usize| enclosed[(first + k) % n];
        if at(k).is_none() {
            k += 1;
            continue;
        }
        let (start, mut end) = (k, k);
        while k < n && k <= end + gap + 1 {
            if at(k).is_some() {
                end = k;
            }
            k += 1;
        }
        if (end - start) as f64 * SAMPLE < MIN_LENGTH {
            continue;
        }
        let half = (start..=end).filter_map(at).fold(0.0, f64::max);
        let steps = (((end - start) as f64 * SAMPLE / PATH_STEP).round() as usize).max(2);
        let path = (0..=steps)
            .map(|s| {
                let i = (first + start + (end - start) * s / steps) % n;
                [pts[i][0] as f32, ys[i] as f32, pts[i][1] as f32]
            })
            .collect();
        out.push(Tunnel { path, half: half as f32 });
    }
    Tunnels(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: f64 = 300.0;

    fn quad(p: [[f64; 3]; 4]) -> Poly {
        Poly { p: p.to_vec(), uv: vec![[0.0; 2]; 4], mat: 0 }
    }

    /// A long road along x and back (12 m wide), its line, and solids along its first leg from
    /// `a` to `b` metres: a roof 7 m up and walls on the sides asked for.
    fn road() -> (Vec<[f64; 2]>, Coverage) {
        let mut polys = Vec::new();
        for z in [0.0, 100.0] {
            for i in 0..60 {
                let (x0, x1) = (i as f64 * 5.0 * M, (i + 1) as f64 * 5.0 * M);
                polys.push(quad([[x0, 0.0, (z - 6.0) * M], [x1, 0.0, (z - 6.0) * M], [x1, 0.0, (z + 6.0) * M], [x0, 0.0, (z + 6.0) * M]]));
            }
        }
        (vec![[0.0, 0.0], [300.0 * M, 0.0], [300.0 * M, 100.0 * M], [0.0, 100.0 * M]], Coverage::new(&polys))
    }

    fn shed(a: f64, b: f64, left: bool, right: bool) -> Vec<Poly> {
        let (a, b) = (a * M, b * M);
        let mut v = vec![quad([[a, 7.0 * M, -7.0 * M], [b, 7.0 * M, -7.0 * M], [b, 7.0 * M, 7.0 * M], [a, 7.0 * M, 7.0 * M]])];
        for (on, z) in [(left, -6.5 * M), (right, 6.5 * M)] {
            if on {
                v.push(quad([[a, 0.0, z], [b, 0.0, z], [b, 7.0 * M, z], [a, 7.0 * M, z]]));
            }
        }
        v
    }

    #[test]
    fn a_roof_with_two_walls_is_a_tunnel() {
        let (line, cover) = road();
        let t = find_in(&line, &cover, shed(100.0, 200.0, true, true));
        assert_eq!(t.0.len(), 1);
        let t = &t.0[0];
        assert!((t.path[0][0] as f64 / M - 100.0).abs() < 1.0 && (t.path.last().unwrap()[0] as f64 / M - 200.0).abs() < 1.0, "{:?}", t.path);
        assert!((t.length() / M - 100.0).abs() < 1.5);
        assert!((5.9..7.1).contains(&(t.half as f64 / M)), "{}", t.half);
    }

    #[test]
    fn bridges_galleries_gates_and_cracks() {
        let (line, cover) = road();
        // a bridge over the road, even one between walls: too short
        assert!(find_in(&line, &cover, shed(100.0, 114.0, false, false)).is_empty());
        assert!(find_in(&line, &cover, shed(100.0, 120.0, true, true)).is_empty());
        // a wide deck with nothing at the sides, a gallery open on one side
        assert!(find_in(&line, &cover, shed(100.0, 160.0, false, false)).is_empty());
        assert!(find_in(&line, &cover, shed(100.0, 160.0, true, false)).is_empty());
        // a row of gates, one every 3 m
        let gates: Vec<Poly> = (0..30).flat_map(|i| shed(100.0 + 3.0 * i as f64, 101.0 + 3.0 * i as f64, true, true)).collect();
        assert!(find_in(&line, &cover, gates).is_empty());
        // two halves with a crack between them are one tunnel
        let mut halves = shed(100.0, 150.0, true, true);
        halves.extend(shed(150.4, 200.0, true, true));
        assert_eq!(find_in(&line, &cover, halves).0.len(), 1);
        // nothing solid at all
        assert!(find_in(&line, &cover, Vec::new()).is_empty());
    }

    #[test]
    fn how_deep_a_place_lies() {
        // a tunnel that turns by 180 degrees, 60 m radius, at height 3000
        let path: Vec<[f32; 3]> = (0..=40).map(|i| {
            let a = std::f64::consts::PI * i as f64 / 40.0;
            [(60.0 * M * a.cos()) as f32, 3000.0, (60.0 * M * a.sin()) as f32]
        }).collect();
        let t = Tunnels(vec![Tunnel { path, half: 1800.0 }]);
        let depth = |p: [f64; 3]| t.depth(p).map(|d| d.at(p) / M);
        // the entrance at (60, 0) m goes towards +z, the way out at (-60, 0) back to -z
        assert!((depth([60.0 * M, 3200.0, -4.0 * M]).unwrap() + 4.0).abs() < 0.3);
        assert!((depth([60.0 * M, 3200.0, 4.0 * M]).unwrap() - 4.0).abs() < 0.3);
        assert!((depth([-62.0 * M, 3200.0, 5.0 * M]).unwrap() - 5.0).abs() < 0.5);
        assert!((depth([-58.0 * M, 3200.0, -15.0 * M]).unwrap() + 15.0).abs() < 1.5);
        // in the middle of the bend: deep inside, whatever the mouths' planes say
        assert_eq!(t.depth([0.0, 3100.0, 60.0 * M]), Some(Depth::INSIDE));
        // far in front, beside it, on a road over it and on one under it: not in it
        assert_eq!(depth([60.0 * M, 3200.0, -30.0 * M]), None);
        assert_eq!(depth([75.0 * M, 3200.0, 10.0 * M]), None);
        assert_eq!(depth([0.0, 3000.0 + 16.0 * M, 60.0 * M]), None);
        assert_eq!(depth([0.0, 3000.0 - 6.0 * M, 60.0 * M]), None);
        assert!(Tunnels::default().depth([0.0; 3]).is_none());
    }

    #[test]
    fn the_table_reads_back() {
        let t = Tunnels(vec![Tunnel { path: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.5]], half: 2100.0 }, Tunnel { path: vec![[0.0; 3], [9.0; 3], [10.0; 3]], half: 1.0 }]);
        let b = t.to_bytes();
        assert_eq!(Tunnels::parse(&b).unwrap(), t);
        assert!(Tunnels::parse(&b[..b.len() - 1]).is_err());
        assert!(Tunnels::parse(b"SRTN").is_err() && Tunnels::parse(b"XXXX").is_err() && Tunnels::parse(&[]).is_err());
        assert_eq!(Tunnels::parse(&Tunnels::default().to_bytes()).unwrap(), Tunnels::default());
    }
}
