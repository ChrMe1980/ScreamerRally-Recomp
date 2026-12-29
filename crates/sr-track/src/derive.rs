//! What the scene does not give, derived from what it does: the road's centre line (the AI
//! line when the scene has none), from the edges of the drivable surface.
//!
//! A closed road is a ribbon: its boundary is two loops, the outer and the inner edge. The
//! centre line is the middle between them, sampled along the longer one.

use std::collections::HashMap;

use crate::geom::Poly;

/// Boundary loops of polygons (world game units), longest first: chains of positions in the
/// ground plane (x, z). Vertices closer than `weld` units are one.
pub fn boundary_loops(polys: &[Poly], weld: f64) -> Vec<Vec<[f64; 2]>> {
    boundary_loops_3d(polys, weld).into_iter().map(|l| l.into_iter().map(|p| [p[0], p[2]]).collect()).collect()
}

/// Boundary loops with their heights (x, y, z), longest (seen from above) first.
pub fn boundary_loops_3d(polys: &[Poly], weld: f64) -> Vec<Vec<[f64; 3]>> {
    let key = |p: [f64; 3]| ((p[0] / weld).round() as i64, (p[1] / weld).round() as i64, (p[2] / weld).round() as i64);
    let mut ids: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut pos: Vec<[f64; 3]> = Vec::new();
    // per edge, how often it is passed from its lower to its higher corner, less how often the other way: two faces side
    // by side pass it once each way, and so does a face without width, whose sides fall together
    let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
    for poly in polys {
        let v: Vec<usize> = poly
            .p
            .iter()
            .map(|&p| {
                let n = ids.len();
                *ids.entry(key(p)).or_insert_with(|| {
                    pos.push(p);
                    n
                })
            })
            .collect();
        for i in 0..v.len() {
            let (a, b) = (v[i], v[(i + 1) % v.len()]);
            if a == b {
                continue;
            }
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
        }
    }
    // boundary edges keep the direction their one polygon gives them
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut ends: HashMap<usize, i32> = HashMap::new(); // per corner: edges that leave it less edges that reach it
    let mut open: Vec<(usize, usize)> = edges.iter().filter(|e| e.1.abs() == 1).map(|(&(a, b), &n)| if n > 0 { (a, b) } else { (b, a) }).collect();
    open.sort();
    for (a, b) in open {
        next.entry(a).or_default().push(b);
        *ends.entry(a).or_default() += 1;
        *ends.entry(b).or_default() -= 1;
    }
    let mut loops = Vec::new();
    // an edge that is not closed is followed from its beginning (from elsewhere it would fall into pieces)
    let mut starts: Vec<usize> = next.keys().copied().collect();
    starts.sort_by_key(|s| (ends[s] <= 0, *s));
    for s in starts {
        if next.get(&s).is_none_or(|v| v.is_empty()) {
            continue;
        }
        let mut chain = vec![s];
        let mut cur = s;
        loop {
            let Some(n) = next.get_mut(&cur).and_then(|v| v.pop()) else { break };
            if n == s {
                break;
            }
            chain.push(n);
            cur = n;
            if chain.len() > pos.len() {
                break;
            }
        }
        if chain.len() >= 3 {
            loops.push(chain.into_iter().map(|i| pos[i]).collect::<Vec<_>>());
        }
    }
    let flat = |l: &Vec<[f64; 3]>| length(&l.iter().map(|p| [p[0], p[2]]).collect::<Vec<_>>());
    loops.sort_by(|a, b| flat(b).total_cmp(&flat(a)));
    loops
}

pub fn length(l: &[[f64; 2]]) -> f64 {
    (0..l.len()).map(|i| dist(l[i], l[(i + 1) % l.len()])).sum()
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The height of a 3D loop at a point lying on it seen from above (its nearest segment).
fn height_near(l: &[[f64; 3]], p: [f64; 2]) -> f64 {
    let mut best = (f64::MAX, 0.0);
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let d = [b[0] - a[0], b[2] - a[2]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = if len2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[2]) * d[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
        let e = dist(p, [a[0] + d[0] * t, a[2] + d[1] * t]);
        if e < best.0 {
            best = (e, a[1] + (b[1] - a[1]) * t);
        }
    }
    best.1
}

/// The nearest point to `p` on the closed 3D polyline `l`.
fn nearest_on_3d(l: &[[f64; 3]], p: [f64; 3]) -> [f64; 3] {
    let mut best = (f64::MAX, p);
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let d: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let len2 = d.iter().map(|v| v * v).sum::<f64>();
        let t = if len2 > 0.0 { ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f64>() / len2).clamp(0.0, 1.0) } else { 0.0 };
        let q: [f64; 3] = std::array::from_fn(|k| a[k] + d[k] * t);
        let e = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>();
        if e < best.0 {
            best = (e, q);
        }
    }
    best.1
}

/// Resample a closed polyline every `step` units.
pub fn resample(l: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let total = length(l);
    let n = ((total / step).round() as usize).max(3);
    let mut out = Vec::with_capacity(n);
    let (mut i, mut acc) = (0usize, 0.0);
    for k in 0..n {
        let s = total * k as f64 / n as f64;
        while i < l.len() {
            let seg = dist(l[i], l[(i + 1) % l.len()]);
            if acc + seg >= s {
                let t = if seg > 0.0 { (s - acc) / seg } else { 0.0 };
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                break;
            }
            acc += seg;
            i += 1;
        }
    }
    out
}

/// The centre line of a closed road ribbon (x, z), in the direction of the outer edge's
/// first polygon order; `Err` with a message when the road is not a closed ribbon.
pub fn centre_line(polys: &[Poly]) -> Result<Vec<[f64; 2]>, String> {
    let loops = boundary_loops_3d(polys, 10.0);
    if loops.len() < 2 {
        return Err(format!(
            "the road's edges form {} closed loop(s), a closed road has two (outer and inner edge): add an AI_LINE curve along the road",
            loops.len()
        ));
    }
    let (outer, inner) = (&loops[0], &loops[1]);
    // the outer edge sampled with its heights; each sample's partner on the inner edge is the
    // nearest in 3D, so that where the road passes over itself the line stays on its level
    let flat: Vec<[f64; 2]> = outer.iter().map(|p| [p[0], p[2]]).collect();
    let samples = resample(&flat, 600.0);
    let mid: Vec<[f64; 2]> = samples
        .iter()
        .map(|&p| {
            let y = height_near(outer, p);
            let q = nearest_on_3d(inner, [p[0], y, p[1]]);
            [(p[0] + q[0]) / 2.0, (p[1] + q[2]) / 2.0]
        })
        .collect();
    // light smoothing: the nearest points jump at the inner edge's corners
    let n = mid.len();
    let smooth: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let s = (-3i64..=3).map(|k| mid[((i as i64 + k).rem_euclid(n as i64)) as usize]).fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
            [s[0] / 7.0, s[1] / 7.0]
        })
        .collect();
    Ok(smooth)
}

/// Turn a closed line to run in the direction `dir` (x, z) near `start` and to begin at the
/// point nearest to `start`.
pub fn orient(mut line: Vec<[f64; 2]>, start: [f64; 2], dir: Option<[f64; 2]>) -> Vec<[f64; 2]> {
    if line.is_empty() {
        return line;
    }
    let i = (0..line.len()).min_by(|&a, &b| dist(line[a], start).total_cmp(&dist(line[b], start))).unwrap();
    line.rotate_left(i);
    if let Some(d) = dir {
        let n = line.len();
        let ahead = [line[1 % n][0] - line[n - 1][0], line[1 % n][1] - line[n - 1][1]];
        if ahead[0] * d[0] + ahead[1] * d[1] < 0.0 {
            line[1..].reverse();
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring road: inner radius r0, outer r1, `n` quads.
    fn ring(r0: f64, r1: f64, n: usize) -> Vec<Poly> {
        let p = |r: f64, i: usize| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [r * a.cos(), 0.0, r * a.sin()]
        };
        (0..n).map(|i| Poly { p: vec![p(r0, i), p(r1, i), p(r1, i + 1), p(r0, i + 1)], uv: vec![[0.0; 2]; 4], mat: 0 }).collect()
    }

    #[test]
    fn ring_centre() {
        let polys = ring(90_000.0, 93_000.0, 200);
        let loops = boundary_loops(&polys, 10.0);
        assert_eq!(loops.len(), 2);
        let c = centre_line(&polys).unwrap();
        for p in &c {
            let r = p[0].hypot(p[1]);
            assert!((r - 91_500.0).abs() < 200.0, "{r}");
        }
        // pointing the other way round and starting at a chosen point
        let o = orient(c.clone(), [0.0, 91_500.0], Some([1.0, 0.0]));
        assert!(o[0][1] > 91_000.0);
        assert!(o[1][0] > o[0][0]);
        let o2 = orient(c, [0.0, 91_500.0], Some([-1.0, 0.0]));
        assert!(o2[1][0] < o2[0][0]);
    }

    #[test]
    fn open_road_is_reported() {
        let polys = vec![Poly { p: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0], [0.0, 0.0, 10.0]], uv: vec![[0.0; 2]; 4], mat: 0 }];
        assert!(centre_line(&polys).unwrap_err().contains("AI_LINE"));
    }
}
