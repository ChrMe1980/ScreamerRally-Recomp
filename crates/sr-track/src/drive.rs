//! How a computer's car should drive the track: a racing line inside the walls and the speed for
//! every piece of it (for the port's own driver, `sr_runtime::drivers::driver`; not part of the
//! game's files).
//!
//! The 1997 driver steers at a point of the AI line about 1.5 s ahead and knows neither the walls
//! nor what a corner takes; on the originals' wide bends that mostly works, on a narrow, twisting
//! road it cuts into the inner wall or runs out into the outer one. Here the way is planned
//! ahead: how far the drivable surface reaches to each side of the AI line, in it the line that
//! bends least ([`bend_least`]), and how fast that can be driven ([`speeds`]).
//!
//! What a corner takes was measured in the game (`tools/perf/race.py`): a car turns by sliding,
//! its course follows its nose at about 1.25 rad/s times the sine of the angle between the two,
//! at any speed. So a corner is limited by how fast the course turns, not by the force: speed =
//! rate x radius.

use crate::border::Coverage;
use crate::derive;
use crate::geom::UNITS_PER_METRE;

/// Distance between two points of the line (game units), about: 2 m.
pub const STEP: f64 = 600.0;
/// The middle of a car stays this far from the surface's edge, where the walls stand...
const MARGIN: f64 = 3.8 * UNITS_PER_METRE;
/// ... or on a narrow road this near its middle.
const LEAST: f64 = 0.4 * UNITS_PER_METRE;
/// The farthest the surface is followed to each side.
const REACH: f64 = 22.0 * UNITS_PER_METRE;
/// How fast a course may turn (rad/s) in a planned corner.
const TURN: f64 = 0.62;
/// How fast that may change (rad/s per second): the car swings from one slide into the other.
const SWING: f64 = 0.95;
/// Braking that is planned with (m/s2); cars brake at 8 to 12.
const BRAKING: f64 = 6.5;
/// Where the road falls away the car gets light and turns less: at the speed at which its path
/// would fall by this (m/s2) not at all (it flies, turning on as it did, and lands sideways).
const FALL: f64 = 16.0;
/// No plan is faster (m/s).
const FASTEST: f64 = 70.0;

/// A point of the way. Lengths in game units, angles in radians: a course `a` goes towards
/// (sin a, -cos a) on x and z, like the cars' headings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub at: [f32; 3],
    pub course: f32,
    /// How the course turns, per metre.
    pub bend: f32,
    /// Metres per second.
    pub speed: f32,
    /// As planned: what also does beside the line. (On a planned way the same as `speed`.)
    pub safe: f32,
    /// How far a car's middle may be from the line, towards growing courses (the driver's right)
    /// and the other way.
    pub right: f32,
    pub left: f32,
}

/// A closed way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Way {
    pub points: Vec<Point>,
    /// Metres from one point to the next, the same all the way round.
    pub step: f32,
    pub style: Style,
}

/// What practice changes on a way: how far to the right of it and how fast, at places evenly
/// spread round the lap ([`Way::bent`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Learned {
    /// Metres to the right: a smooth curve is drawn along these, not through them (a cubic B-spline).
    pub aside: Vec<f32>,
    /// Metres per second, evenly from one to the next.
    pub speed: Vec<f32>,
    pub style: Style,
}

/// How a driver handles its car, all round the lap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// The widest slide it steers for (radians).
    pub widest: f32,
    /// How much it would rather steer little than be right on the line.
    pub calm: f32,
    /// How much too fast it may be and keep the throttle open in a slide (m/s).
    pub open: f32,
    /// The slide from which it brakes less, and how much farther it does not brake at all (radians).
    pub fade: [f32; 2],
    /// How far ahead it looks for the speed to go to (seconds).
    pub ahead: f32,
    /// How much slower it goes for each metre beside the line, from the second on.
    pub beside: f32,
}

impl Default for Style {
    fn default() -> Style {
        Style { widest: 0.75, calm: 1.5, open: 2.5, fade: [0.25, 0.35], ahead: 0.12, beside: 0.03 }
    }
}

impl Style {
    pub const NUMBERS: usize = 7;

    pub fn numbers(&self) -> [f32; Self::NUMBERS] {
        [self.widest, self.calm, self.open, self.fade[0], self.fade[1], self.ahead, self.beside]
    }

    pub fn from_numbers(n: [f32; Self::NUMBERS]) -> Style {
        Style { widest: n[0], calm: n[1], open: n[2], fade: [n[3], n[4]], ahead: n[5], beside: n[6] }
    }
}

impl Way {
    /// How far to the right of point `i` the learned way runs, and how fast it is there.
    pub fn learned(&self, l: &Learned, i: usize) -> (f64, f64) {
        let at = |k: usize| {
            let t = i as f64 / self.points.len() as f64 * k as f64;
            ((t as usize).min(k - 1), t.fract())
        };
        let (k, t) = at(l.aside.len());
        let n = l.aside.len();
        let a = |d: usize| l.aside[(k + n + d - 1) % n] as f64;
        let s = 1.0 - t;
        let aside = (s * s * s * a(0) + (3.0 * t * t * t - 6.0 * t * t + 4.0) * a(1) + (3.0 * s * s * s - 6.0 * s * s + 4.0) * a(2) + t * t * t * a(3)) / 6.0;
        let (k, t) = at(l.speed.len());
        (aside, l.speed[k] as f64 * (1.0 - t) + l.speed[(k + 1) % l.speed.len()] as f64 * t)
    }

    /// This way as learned: its points still at equal distances, as many as before. (It may run nearer
    /// to a wall than planned; then there is no more room on that side.)
    pub fn bent(&self, l: &Learned) -> Way {
        let n = self.points.len();
        let new: Vec<([f64; 3], f64, f64)> = (0..n)
            .map(|i| {
                let q = &self.points[i];
                let (aside, speed) = self.learned(l, i);
                let (s, c) = (q.course as f64).sin_cos();
                let o = aside * UNITS_PER_METRE;
                ([q.at[0] as f64 + c * o, q.at[1] as f64, q.at[2] as f64 + s * o], aside, speed)
            })
            .collect();
        let mut to = vec![0.0];
        for i in 0..n {
            let (a, b) = (new[i].0, new[(i + 1) % n].0);
            to.push(to[i] + (b[0] - a[0]).hypot(b[2] - a[2]));
        }
        let gap = to[n] / n as f64;
        let mut i = 0;
        let spots: Vec<(usize, f64)> = (0..n)
            .map(|k| {
                let d = k as f64 * gap;
                while i + 1 < n && to[i + 1] <= d {
                    i += 1;
                }
                (i, ((d - to[i]) / (to[i + 1] - to[i]).max(1e-9)).clamp(0.0, 1.0))
            })
            .collect();
        let mix = |v: &dyn Fn(usize) -> f64| -> Vec<f64> { spots.iter().map(|&(i, t)| v(i) + (v((i + 1) % n) - v(i)) * t).collect() };
        let (x, y, z) = (mix(&|i| new[i].0[0]), mix(&|i| new[i].0[1]), mix(&|i| new[i].0[2]));
        let (right, left, speed) = (mix(&|i| (self.points[i].right as f64 - new[i].1).max(0.0)), mix(&|i| (self.points[i].left as f64 + new[i].1).max(0.0)), mix(&|i| new[i].2));
        let safe = mix(&|i| self.points[i].safe as f64);
        let step = gap / UNITS_PER_METRE;
        let p: Vec<[f64; 2]> = (0..n).map(|i| [x[i], z[i]]).collect();
        let (course, bend) = turning(&p, step);
        let points = (0..n)
            .map(|i| Point { at: [x[i] as f32, y[i] as f32, z[i] as f32], course: course[i] as f32, bend: bend[i] as f32, speed: speed[i] as f32, safe: safe[i] as f32, right: right[i] as f32, left: left[i] as f32 })
            .collect();
        Way { points, step: step as f32, style: l.style }
    }
}

/// The course at each of the points `step` metres apart, and how it turns per metre.
fn turning(p: &[[f64; 2]], step: f64) -> (Vec<f64>, Vec<f64>) {
    let n = p.len();
    let course: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (p[(i + n - 1) % n], p[(i + 1) % n]);
            (b[0] - a[0]).atan2(-(b[1] - a[1]))
        })
        .collect();
    let raw: Vec<f64> = (0..n).map(|i| turn(course[(i + 1) % n] - course[(i + n - 1) % n]) / (2.0 * step)).collect();
    let bend = (0..n).map(|i| (-2i64..=2).map(|k| raw[(i as i64 + k).rem_euclid(n as i64) as usize] * [3.0, 2.0, 1.0][k.unsigned_abs() as usize]).sum::<f64>() / 9.0).collect();
    (course, bend)
}

/// Counts the changes that have the computer's cars drive another way on the same track (also
/// those of `sr_runtime::drivers::driver`): a recorded race drives them anew, so it is worth
/// nothing after one.
pub const VERSION: u32 = 2;

fn turn(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// The way round the track, or none for a line too short to drive.
pub fn plan(ai: &[[f64; 2]], cover: &Coverage) -> Option<Way> {
    // (a number of points that [`bend_least`] can halve down to one)
    let n = ((derive::length(ai) / STEP / COARSEST as f64).round() as usize).max(1) * COARSEST;
    if n < 2 * COARSEST {
        return None;
    }
    let mut base = derive::resample(ai, derive::length(ai) / n as f64);
    base.truncate(n);
    if base.len() != n {
        return None;
    }
    let y = crate::border::line_heights(&base, cover);
    // to the driver's right of the AI line
    let across: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let (a, b) = (base[(i + n - 2) % n], base[(i + 2) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
            [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
        })
        .collect();
    let mut room: Vec<[f64; 2]> = (0..n).map(|i| [-reach(cover, base[i], y[i], across[i].map(|v| -v)), reach(cover, base[i], y[i], across[i])]).collect();
    // not beyond the middle of a bend, where the ways across meet
    for i in 0..n {
        let (a, b) = (across[(i + n - 3) % n], across[(i + 3) % n]);
        let k = (a[0] * b[1] - a[1] * b[0]) / (6.0 * STEP);
        if k.abs() > 1e-9 {
            let most = 0.8 / k.abs();
            if k > 0.0 { room[i][1] = room[i][1].min(most) } else { room[i][0] = room[i][0].max(-most) }
        }
    }
    // the car is longer than a point: the least room of 6 m each way, less the margin
    let room: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let near = || (0..7).map(|k| room[(i + n + k - 3) % n]);
            let (lo, hi) = (near().map(|r| r[0]).fold(f64::MIN, f64::max), near().map(|r| r[1]).fold(f64::MAX, f64::min));
            let margin = MARGIN.min((hi - lo) / 2.0 - LEAST).max(0.0);
            if hi - lo > 2.0 * LEAST { [lo + margin, hi - margin] } else { [(lo + hi) / 2.0; 2] }
        })
        .collect();
    let off = bend_least(&base, &across, &room);
    let line: Vec<[f64; 2]> = (0..n).map(|i| [base[i][0] + across[i][0] * off[i], base[i][1] + across[i][1] * off[i]]).collect();
    // from here on points at equal distances along it, `n` as before
    let mut to = vec![0.0];
    for i in 0..n {
        let (a, b) = (line[i], line[(i + 1) % n]);
        to.push(to[i] + (b[0] - a[0]).hypot(b[1] - a[1]));
    }
    let gap = to[n] / n as f64;
    let mut i = 0;
    let spots: Vec<(usize, f64)> = (0..n)
        .map(|k| {
            let d = k as f64 * gap;
            while i + 1 < n && to[i + 1] <= d {
                i += 1;
            }
            (i, ((d - to[i]) / (to[i + 1] - to[i]).max(1e-9)).clamp(0.0, 1.0))
        })
        .collect();
    let mix = |v: &dyn Fn(usize) -> f64| -> Vec<f64> { spots.iter().map(|&(i, t)| v(i) + (v((i + 1) % n) - v(i)) * t).collect() };
    let (x, z) = (mix(&|i| line[i][0]), mix(&|i| line[i][1]));
    let p: Vec<[f64; 2]> = x.into_iter().zip(z).map(|(x, z)| [x, z]).collect();
    let (left, right) = (mix(&|i| off[i] - room[i][0]), mix(&|i| room[i][1] - off[i]));
    let step = gap / UNITS_PER_METRE;
    let (course, bend) = turning(&p, step);
    let height = crate::border::line_heights(&p, cover);
    // slower where there is hardly room beside the line
    let turn: Vec<f64> = (0..n).map(|i| TURN * (0.82 + 0.18 * ((left[i] + right[i]) / (6.0 * UNITS_PER_METRE)).min(1.0))).collect();
    let speed = speeds(&bend, &turn, &crests(&height, step), step);
    let points = (0..n)
        .map(|i| Point {
            at: [p[i][0] as f32, height[i] as f32, p[i][1] as f32],
            course: course[i] as f32,
            bend: bend[i] as f32,
            speed: speed[i] as f32,
            safe: speed[i] as f32,
            right: (right[i] / UNITS_PER_METRE) as f32,
            left: (left[i] / UNITS_PER_METRE) as f32,
        })
        .collect();
    Some(Way { points, step: step as f32, style: Style::default() })
}

/// How far the drivable surface goes on from `p` (at height `y`) towards `d`: on its own level.
fn reach(cover: &Coverage, p: [f64; 2], mut y: f64, d: [f64; 2]) -> f64 {
    const PACE: f64 = 75.0;
    let mut r = 0.0;
    while r < REACH {
        let q = [p[0] + d[0] * (r + PACE), p[1] + d[1] * (r + PACE)];
        let Some(h) = cover.heights(q).into_iter().min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs())) else { break };
        if (h - y).abs() > 150.0 {
            break;
        }
        y = h;
        r += PACE;
    }
    r
}

/// Points between the first ones that [`bend_least`] moves; a power of two.
const COARSEST: usize = 32;

/// 1 / radius of the circle through three points, more than 0 towards growing courses.
fn bend_of(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let (u, v, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]], [c[0] - a[0], c[1] - a[1]]);
    let l = u[0].hypot(u[1]) * v[0].hypot(v[1]) * w[0].hypot(w[1]);
    if l < 1e-9 { 0.0 } else { 2.0 * (u[0] * v[1] - u[1] * v[0]) / l }
}

/// How far to the right of each point the line runs that bends least within `room`: the bend goes
/// evenly from one point to the next, first with few points far apart, then with twice as many,
/// until all have their place (the method of R. Coulom's K1999).
fn bend_least(base: &[[f64; 2]], across: &[[f64; 2]], room: &[[f64; 2]]) -> Vec<f64> {
    let n = base.len();
    let mut off: Vec<f64> = room.iter().map(|r| 0f64.clamp(r[0], r[1])).collect();
    let at = |i: usize, o: f64| [base[i][0] + across[i][0] * o, base[i][1] + across[i][1] * o];
    let mut step = COARSEST;
    while step > 0 {
        let rounds = 60 * (step as f64).sqrt() as usize + 40;
        for _ in 0..rounds {
            for i in (0..n).step_by(step) {
                let k = |d: i64| (i as i64 + d * step as i64).rem_euclid(n as i64) as usize;
                let (aa, a, b, bb) = (at(k(-2), off[k(-2)]), at(k(-1), off[k(-1)]), at(k(1), off[k(1)]), at(k(2), off[k(2)]));
                let p = at(i, off[i]);
                let (to_a, to_b) = ((p[0] - a[0]).hypot(p[1] - a[1]), (p[0] - b[0]).hypot(p[1] - b[1]));
                let want = (to_b * bend_of(aa, a, p) + to_a * bend_of(p, b, bb)) / (to_a + to_b).max(1e-9);
                // the place on the way across where the bend through both neighbours is that one:
                // on the straight between them, and from there as the bend changes with it
                let (d, e) = ([b[0] - a[0], b[1] - a[1]], across[i]);
                let det = e[0] * d[1] - e[1] * d[0];
                if det.abs() < 1e-9 {
                    continue;
                }
                let straight = ((a[0] - base[i][0]) * d[1] - (a[1] - base[i][1]) * d[0]) / det;
                let change = bend_of(a, at(i, straight + 1.0), b);
                let o = if change.abs() > 1e-15 { straight + want / change } else { straight };
                off[i] = o.clamp(room[i][0], room[i][1]);
            }
        }
        // the points between them: straight on
        if step > 1 {
            let half = step / 2;
            for i in (0..n).step_by(step) {
                let (m, j) = (i + half, (i + step) % n);
                off[m] = ((off[i] + off[j]) / 2.0).clamp(room[m][0], room[m][1]);
            }
        }
        step /= 2;
    }
    off
}

/// How sharply the road falls away under each point (1 / radius of the crest, per metre), the
/// 8 m behind it included: a car that has left the ground needs that long to come down.
fn crests(height: &[f64], step: f64) -> Vec<f64> {
    let n = height.len();
    let slope = |a: usize| (height[(a + 4) % n] - height[a]) / UNITS_PER_METRE / (4.0 * step);
    let falls: Vec<f64> = (0..n).map(|i| (slope((i + n - 4) % n) - slope(i)) / (4.0 * step)).collect();
    (0..n).map(|i| (0..6).map(|k| falls[(i + n + 1 - k) % n]).fold(0.0, f64::max)).collect()
}

/// The speed at each point (m/s): what the bend allows with a course turning by `turn`, less over a crest, what the change from one bend to the next
/// allows, and slow enough to brake for what comes.
fn speeds(bend: &[f64], turn: &[f64], crest: &[f64], step: f64) -> Vec<f64> {
    let n = bend.len();
    let mut v: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = ((i + n - 3) % n, (i + 3) % n);
            let change = (bend[b] - bend[a]) / (6.0 * step);
            // bend x v <= turn x (1 - crest x v2 / FALL); but a jump where the way hardly bends is fun
            let (t, b) = (turn[i], bend[i].abs().max(1e-6));
            let c = t * crest[i] / FALL;
            let light = if c > 1e-9 { ((b * b + 4.0 * t * c).sqrt() - b) / (2.0 * c) } else { t / b };
            light.max(0.25 * t / b).min((SWING / change.abs().max(1e-9)).sqrt()).min(FASTEST)
        })
        .collect();
    for i in (0..2 * n).rev() {
        let (i, next) = (i % n, (i + 1) % n);
        v[i] = v[i].min((v[next] * v[next] + 2.0 * BRAKING * step).sqrt());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Poly;

    /// A flat road ring: a rounded rectangle's centre line, `half` units to each side.
    fn ring(half: f64) -> (Vec<[f64; 2]>, Coverage) {
        let (a, b, r) = (40_000.0, 20_000.0, 9_000.0);
        let mut line = Vec::new();
        for (cx, cz, from) in [(a, b, 0.0), (-a, b, 90.0), (-a, -b, 180.0), (a, -b, 270.0f64)] {
            for k in 0..=15 {
                let t = (from + k as f64 * 6.0).to_radians();
                line.push([cx + r * t.cos(), cz + r * t.sin()]);
            }
        }
        let line = derive::resample(&line, 500.0);
        let n = line.len();
        let side = |i: usize, s: f64| {
            let (p, q) = (line[(i + n - 1) % n], line[(i + 1) % n]);
            let l = (q[0] - p[0]).hypot(q[1] - p[1]);
            [line[i % n][0] - (q[1] - p[1]) / l * s, 0.0, line[i % n][1] + (q[0] - p[0]) / l * s]
        };
        let polys: Vec<Poly> = (0..n).map(|i| Poly { p: vec![side(i, -half), side(i, half), side((i + 1) % n, half), side((i + 1) % n, -half)], uv: vec![[0.0; 2]; 4], mat: 0 }).collect();
        let cover = Coverage::new(&polys);
        (line, cover)
    }

    #[test]
    fn a_wide_line_inside_the_road() {
        let half = 3_000.0;
        let (line, cover) = ring(half);
        let way = plan(&line, &cover).unwrap();
        let tightest = way.points.iter().map(|p| p.bend.abs()).fold(0.0, f32::max);
        // the road's own bend is 1 / 30 m; the line takes the corner wider
        assert!(tightest < 1.0 / 36.0, "{}", 1.0 / tightest);
        for p in &way.points {
            // (never nearer to the edge than the margin; what is left to both sides is what the road has)
            assert!(p.left > -0.01 && p.right > -0.01, "{p:?}");
            assert!((p.left + p.right - (2.0 * (half - MARGIN) / UNITS_PER_METRE) as f32).abs() < 1.0, "{p:?}");
            assert!(cover.covers([p.at[0] as f64, p.at[2] as f64]));
        }
        // it goes the AI line's way, and slows down for the corners only
        let (slow, fast) = way.points.iter().fold((f32::MAX, 0f32), |(a, b), p| (a.min(p.speed), b.max(p.speed)));
        assert!(slow > 20.0 && slow < 35.0 && fast > 45.0, "{slow} {fast}");
        let p = &way.points;
        let to = [p[1].at[0] - p[0].at[0], p[1].at[2] - p[0].at[2]];
        for i in 0..p.len() {
            let (a, b) = (p[i].at, p[(i + 1) % p.len()].at);
            assert!(((b[0] - a[0]).hypot(b[2] - a[2]) / UNITS_PER_METRE as f32 - way.step).abs() < 0.03, "{i}");
        }
        assert!(to[0] * p[0].course.sin() - to[1] * p[0].course.cos() > 0.0);
    }

    #[test]
    fn a_learned_way_beside_the_planned_one() {
        let (line, cover) = ring(3_000.0);
        let way = plan(&line, &cover).unwrap();
        let k = way.points.len() / 6;
        let speed: Vec<f32> = (0..k).map(|i| way.points[i * way.points.len() / k].speed).collect();
        let near = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).hypot(a[2] - b[2]) / UNITS_PER_METRE as f32) as f64;
        // nothing learned: the same way
        let same = way.bent(&Learned { aside: vec![0.0; k], speed: speed.clone(), style: Style::default() });
        assert!(way.points.iter().zip(&same.points).all(|(a, b)| near(a.at, b.at) < 0.1 && (a.bend - b.bend).abs() < 0.002 && (a.speed - b.speed).abs() < 3.0));
        // a metre to the right everywhere: as many points, as much less room there as there is more on the left
        let right = way.bent(&Learned { aside: vec![1.0; k], speed: vec![20.0; k], style: Style { widest: 1.2, ..Style::default() } });
        assert!(right.points.len() == way.points.len() && right.style.widest == 1.2);
        for p in &right.points {
            let q = way.points.iter().min_by(|a, b| near(a.at, p.at).total_cmp(&near(b.at, p.at))).unwrap();
            assert!((near(q.at, p.at) - 1.0).abs() < 0.5 && p.speed == 20.0, "{p:?} {q:?}");
            assert!((p.left + p.right - q.left - q.right).abs() < 1.2 && p.left >= 0.0 && p.right >= 0.0, "{p:?} {q:?}");
        }
    }

    #[test]
    fn braking_before_the_bend() {
        let mut bend = vec![0.0; 400];
        bend[200..220].fill(0.05);
        let v = speeds(&bend, &[TURN; 400], &[0.0; 400], 2.0);
        assert!((v[205] - TURN / 0.05).abs() < 0.01);
        // 100 m before it: as fast as 100 m of braking allow
        assert!(v[150] < 40.0 && v[150] > 30.0 && v[190] < v[150] && v[230] > v[215]);
        // a crest in the bend slows down more, one on the straight does not
        let mut crest = vec![0.0; 400];
        crest[210] = 0.02;
        crest[20] = 0.02;
        let over = speeds(&bend, &[TURN; 400], &crest, 2.0);
        assert!(over[210] < 0.9 * v[210] && over[20] == v[20], "{} {}", over[210], over[20]);
        // the road's fall: level, then down by 1 in 5 within 16 m
        let mut height = vec![0.0; 400];
        for i in 101..400 {
            height[i] = height[i - 1] - 2.0 * UNITS_PER_METRE * 0.2 * ((i - 100) as f64 / 8.0).min(1.0);
        }
        let c = crests(&height, 2.0);
        assert!((c[106] - 0.2 / 16.0).abs() < 1e-3 && c[90] == 0.0 && c[130] < 1e-6, "{} {}", c[106], c[130]);
    }
}
