//! Pace notes (`MAPnDIR.SPL`): the arrow before every corner, placed for the game's rule.
//!
//! The game (`4b3e0`, docs/re/track/data.md, "`dir`: pace notes") looks at one note at a
//! time: as soon as the car is within 8000 units of it, in a straight line on the ground, its
//! arrow shows for a second and the next note's turn comes. So
//!
//! * a note that lies close to where the previous one is shown comes too early (a hairpin's
//!   other side, two corners in a row): the arrows run into each other and tell the wrong
//!   corner;
//! * a note the car does not come near stops all the later ones.
//!
//! The six rallies' notes (measured against their AI lines) show the arrow about 30 m before
//! its corner (half of them 20-39 m), when the corner before is half driven at least, never
//! less than 44 m after the arrow before it; red from about 75 degrees on. [`pace_notes`]
//! does the same: first where along the line each arrow is to appear ([`schedule`]), then a
//! point for the note which the car comes within 8000 units of right there, wherever it is
//! on the road ([`place`]).

use std::f64::consts::{PI, TAU};

use crate::data::Spline;

/// The game's trigger: the car within this distance of the note (x, z).
pub const TRIGGER: f64 = 8_000.0;

/// One metre: the step the line is looked at in.
const STEP: f64 = 300.0;
/// A corner: the line's radius (over [`SMOOTH`]) below this.
const RADIUS: f64 = 120.0 * STEP;
const SMOOTH: usize = 8;
/// Two bends the same way with less between them are one corner; when neither would get an
/// arrow by itself, also with a little more (a long bend that straightens for a moment).
const SAME: f64 = 8.0 * STEP;
const SAME_SLIGHT: f64 = 25.0 * STEP;
/// Corners that get an arrow: from this angle on, or a smaller one when it is tight.
const ANGLE: f64 = 38.0;
const ANGLE_TIGHT: f64 = 30.0;
const TIGHT: f64 = 40.0 * STEP;
/// Red from this angle on (degrees).
const SHARP: f64 = 75.0;

/// Where the arrow appears, before the corner's start: wanted, at most, at least.
const AHEAD: f64 = 38.0 * STEP;
const AHEAD_MOST: f64 = 60.0 * STEP;
const AHEAD_LEAST: f64 = 8.0 * STEP;
/// Along the line between two arrows: the second each shows for at 45 m/s, and a blink.
const BETWEEN: f64 = 48.0 * STEP;

/// A corner of the line (distances along it in units, the angle in degrees, left positive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub start: f64,
    pub length: f64,
    pub angle: f64,
    pub radius: f64,
}

impl Corner {
    /// The game's arrow: 0 / 1 blue left / right, 2 / 3 red left / right.
    fn arrow(&self) -> i32 {
        (self.angle < 0.0) as i32 + 2 * (self.angle.abs() >= SHARP) as i32
    }

    fn announced(&self) -> bool {
        self.angle.abs() >= ANGLE || self.angle.abs() >= ANGLE_TIGHT && self.radius <= TIGHT
    }
}

/// The closed line in steps of about a metre, with its heading at every point (radians,
/// growing to the left: the game's forward is (sin h, -cos h)).
struct Line {
    p: Vec<[f64; 2]>,
    heading: Vec<f64>,
    step: f64,
}

impl Line {
    fn new(line: &[[f64; 2]]) -> Line {
        let p = crate::derive::resample(line, STEP);
        let n = p.len();
        let step = crate::derive::length(&p) / n.max(1) as f64;
        let heading = (0..n).map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            (b[0] - a[0]).atan2(-(b[1] - a[1]))
        });
        Line { heading: heading.collect(), p, step }
    }

    fn len(&self) -> f64 {
        self.step * self.p.len() as f64
    }

    fn index(&self, s: f64) -> usize {
        ((s.rem_euclid(self.len()) / self.step) as usize).min(self.p.len() - 1)
    }

    /// The point at index i, `off` units to the left of the line.
    fn beside(&self, i: usize, off: f64) -> [f64; 2] {
        let (p, h) = (self.p[i], self.heading[i]);
        [p[0] + off * h.cos(), p[1] + off * h.sin()]
    }
}

fn wrap(d: f64) -> f64 {
    (d + PI).rem_euclid(TAU) - PI
}

/// The line's bends of 20 degrees and more, in the order of the lap.
fn corners(l: &Line) -> Vec<Corner> {
    let n = l.p.len();
    if n < 4 * SMOOTH {
        return Vec::new();
    }
    let raw: Vec<f64> = (0..n).map(|i| wrap(l.heading[i] - l.heading[(i + n - 1) % n]) / l.step).collect();
    let bend: Vec<f64> = (0..n).map(|i| (0..SMOOTH).map(|k| raw[(i + n + k - SMOOTH / 2) % n]).sum::<f64>() / SMOOTH as f64).collect();
    let side = |i: usize| {
        let b = bend[i % n];
        if b.abs() * RADIUS > 1.0 { b.signum() as i32 } else { 0 }
    };
    // from the middle of a straight (a closed line without one is a single bend: none)
    let Some(from) = (0..n).find(|&i| side(i) == 0) else { return Vec::new() };
    let mut runs: Vec<(usize, usize, i32)> = Vec::new();
    let mut i = from;
    while i < from + n {
        let d = side(i);
        let start = i;
        while i < from + n && side(i) == d {
            i += 1;
        }
        if d == 0 {
            continue;
        }
        match runs.last_mut() {
            Some(r) if r.2 == d && (start - r.1) as f64 * l.step < SAME => r.1 = i,
            _ => runs.push((start, i, d)),
        }
    }
    let corner = |&(a, b, _): &(usize, usize, i32)| Corner {
        start: (a % n) as f64 * l.step,
        length: (b - a) as f64 * l.step,
        angle: (a..b).map(|i| bend[i % n]).sum::<f64>().to_degrees() * l.step,
        radius: 1.0 / (a..b).map(|i| bend[i % n].abs()).fold(1e-12, f64::max),
    };
    let mut joined: Vec<(usize, usize, i32)> = Vec::new();
    for r in runs {
        match joined.last_mut() {
            Some(q) if q.2 == r.2 && (r.0 - q.1) as f64 * l.step < SAME_SLIGHT && !corner(q).announced() && !corner(&r).announced() => q.1 = r.1,
            _ => joined.push(r),
        }
    }
    let mut out: Vec<Corner> = joined.iter().map(corner).filter(|c| c.angle.abs() >= 20.0).collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// Where along the line (0..`lap`) the arrow of each corner appears. Corners that leave no
/// room for an arrow each lose the smallest one's.
fn schedule(corners: &[Corner], lap: f64) -> Vec<(f64, Corner)> {
    let mut c: Vec<Corner> = corners.iter().filter(|c| c.announced()).copied().collect();
    'again: while !c.is_empty() {
        let n = c.len();
        // along the lap from the corner after the longest way without one
        let way = |i: usize| (c[i].start - c[(i + n - 1) % n].start).rem_euclid(lap);
        let first = (0..n).max_by(|&a, &b| way(a).total_cmp(&way(b))).unwrap();
        c.rotate_left(first);
        let zero = c[0].start;
        let start: Vec<f64> = c.iter().map(|c| (c.start - zero).rem_euclid(lap)).collect();
        let latest: Vec<f64> = start.iter().map(|s| s - AHEAD_LEAST).collect();
        // not before the corner before is half driven
        let earliest = |i: usize| {
            let half = if i == 0 { start[n - 1] - lap + c[n - 1].length / 2.0 } else { start[i - 1] + c[i - 1].length / 2.0 };
            half.max(start[i] - AHEAD_MOST).min(latest[i])
        };
        let mut soonest: Vec<f64> = Vec::with_capacity(n);
        let mut chain = 0;
        for i in 0..n {
            let own = earliest(i);
            let after = soonest.last().map_or(f64::MIN, |s| s + BETWEEN);
            if own >= after {
                chain = i;
            }
            soonest.push(own.max(after));
            if soonest[i] > latest[i] {
                let least = (chain..=i).min_by(|&a, &b| c[a].angle.abs().total_cmp(&c[b].angle.abs())).unwrap();
                c.remove(least);
                continue 'again;
            }
        }
        let mut last = latest.clone();
        for i in (0..n - 1).rev() {
            last[i] = last[i].min(last[i + 1] - BETWEEN);
        }
        let mut at: Vec<(f64, Corner)> = Vec::with_capacity(n);
        for i in 0..n {
            let from = at.last().map_or(soonest[i], |a| soonest[i].max(a.0 + BETWEEN));
            at.push(((start[i] - AHEAD).max(from).min(last[i]), c[i]));
        }
        for a in &mut at {
            a.0 = (a.0 + zero).rem_euclid(lap);
        }
        // the game begins with the first note after the start line
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        return at;
    }
    Vec::new()
}

/// Cars this far beside the line, and those the note must reach whatever happens.
const BESIDE: [f64; 5] = [0.0, -1_500.0, 1_500.0, -3_000.0, 3_000.0];
const ROAD_EDGE: [f64; 2] = [-3_900.0, 3_900.0];

/// A note whose arrow appears when the car reaches `at` on the line, the one before having
/// appeared at `before`, the next one due at `next`: 8000 units from the line's point there,
/// in the direction that keeps the rest of the way since `before` farther away, for cars on
/// either side of the road too.
fn place(l: &Line, before: f64, at: f64, next: f64) -> [f64; 2] {
    let n = l.p.len();
    let i = l.index(at);
    let steps = |d: f64| (d.rem_euclid(l.len()) / l.step) as i64;
    let back = if before == at { n as i64 - 1 } else { steps(at - before).max(1) };
    let ahead = if next == at { n as i64 - 1 } else { steps(next - at).max(1) };
    let (p, h) = (l.p[i], l.heading[i]);
    let mut best = (f64::MAX, p);
    for k in 0..=30 {
        // straight ahead first
        let turn = (if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 }) as f64 * 5f64.to_radians();
        let q = [p[0] + TRIGGER * (h + turn).sin(), p[1] - TRIGGER * (h + turn).cos()];
        let seen = |off: f64| {
            (-back..ahead).find(|&j| {
                let c = l.beside((i as i64 + j).rem_euclid(n as i64) as usize, off);
                (c[0] - q[0]).hypot(c[1] - q[1]) < TRIGGER - 1.0
            })
        };
        let late = |off: f64| seen(off).map_or(1e6, |j| j.unsigned_abs() as f64);
        let cost = BESIDE.iter().map(|&o| late(o)).fold(0.0, f64::max) + 0.25 * ROAD_EDGE.iter().map(|&o| late(o)).fold(0.0, f64::max) + 0.01 * k as f64;
        if cost < best.0 {
            best = (cost, q);
        }
    }
    best.1
}

/// The pace notes for a closed line in the direction of travel. Without any corner, one note
/// far away (never triggered: the game always tests the next note).
pub fn pace_notes(line: &[[f64; 2]]) -> Spline {
    let l = Line::new(line);
    let at = schedule(&corners(&l), l.len());
    let n = at.len();
    let notes: Vec<([f64; 2], i32)> = if n == 0 {
        vec![([900_000.0, 900_000.0], 0)]
    } else {
        (0..n).map(|i| (place(&l, at[(i + n - 1) % n].0, at[i].0, at[(i + 1) % n].0), at[i].1.arrow())).collect()
    };
    let r = |p: [f64; 2]| [p[0].round() as i32, p[1].round() as i32];
    Spline { nodes: notes.iter().map(|(p, _)| (r(*p), r(*p), r(*p))).collect(), values: notes.iter().map(|n| n.1).collect() }
}

/// The game's rule for a car that drives the lap `off` units to the left of the line, from
/// the start: per note where its arrow appears, or `None` from the first one on that the car
/// never comes near (the game waits for it).
pub fn shown(line: &[[f64; 2]], notes: &Spline, off: f64) -> Vec<Option<f64>> {
    let l = Line::new(line);
    let mut out = vec![None; notes.nodes.len()];
    let mut k = 0;
    for i in 0..l.p.len() {
        let Some((q, _, _)) = notes.nodes.get(k) else { break };
        let c = l.beside(i, off);
        if (c[0] - q[0] as f64).hypot(c[1] - q[1] as f64) < TRIGGER {
            out[k] = Some(i as f64 * l.step);
            k += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lap from pieces (length in m, degrees to the left), a point every metre.
    fn lap(pieces: &[(f64, f64)]) -> Vec<[f64; 2]> {
        let (mut p, mut h, mut out) = ([0.0f64, 0.0], 0.0f64, Vec::new());
        for &(len, deg) in pieces {
            for _ in 0..len as usize {
                out.push(p);
                h += deg.to_radians() / len;
                p = [p[0] + STEP * h.sin(), p[1] - STEP * h.cos()];
            }
        }

        out
    }

    /// Closes a lap far from its corners (so that the way back has only wide ones).
    fn closed(pieces: &[(f64, f64)]) -> Vec<[f64; 2]> {
        let mut l = lap(pieces);
        let (a, b) = (*l.last().unwrap(), l[0]);
        let prev = l[l.len() - 2];
        let d = [(a[0] - prev[0]) / STEP, (a[1] - prev[1]) / STEP];
        // a cubic from the end (its direction) to the start (heading -z)
        let reach = 400_000.0;
        let (c1, c2) = ([a[0] + d[0] * reach, a[1] + d[1] * reach], [b[0], b[1] + reach]);
        for i in 1..4000 {
            let t = i as f64 / 4000.0;
            let u = 1.0 - t;
            l.push([0, 1].map(|k| u * u * u * a[k] + 3.0 * u * u * t * c1[k] + 3.0 * u * t * t * c2[k] + t * t * t * b[k]));
        }
        l
    }

    fn check(line: &[[f64; 2]], want: &[(f64, i32)]) {
        let notes = pace_notes(line);
        let n = want.len();
        assert_eq!(&notes.values[..n], &want.iter().map(|w| w.1).collect::<Vec<_>>()[..], "{:?}", corners(&Line::new(line)));
        for off in [0.0, -3_000.0, 3_000.0, -3_900.0, 3_900.0] {
            let s = shown(line, &notes, off);
            assert!(s.iter().all(|s| s.is_some()), "{off}: {s:?}");
            for (i, &(corner, _)) in want.iter().enumerate() {
                // measured along the line, whatever the car's side
                let ahead = corner - s[i].unwrap() / STEP;
                assert!((-1.0..=66.0).contains(&ahead), "{off}: note {i} shows {ahead:.0} m before its corner");
                if i > 0 {
                    let gap = (s[i].unwrap() - s[i - 1].unwrap()) / STEP;
                    assert!(gap > 30.0, "{off}: note {i} {gap:.0} m after the one before");
                }
            }
        }
    }

    #[test]
    fn an_arrow_before_every_corner() {
        check(&closed(&[(200.0, 0.0), (60.0, 100.0), (150.0, 0.0), (40.0, -55.0), (200.0, 0.0)]), &[(200.0, 2), (410.0, 1)]);
    }

    #[test]
    fn corners_in_a_row_keep_their_own_arrows() {
        // left, right, left, 60 m apart: the old notes (90 m ahead) told the next one
        check(&closed(&[(150.0, 0.0), (45.0, 90.0), (15.0, 0.0), (45.0, -90.0), (15.0, 0.0), (45.0, 60.0), (200.0, 0.0)]), &[(150.0, 2), (210.0, 3), (270.0, 0)]);
    }

    #[test]
    fn hairpins_do_not_call_the_other_side() {
        // a left hairpin of 12 m radius, 70 m back beside the way up, then a right one
        check(&closed(&[(200.0, 0.0), (38.0, 180.0), (70.0, 0.0), (38.0, -180.0), (200.0, 0.0)]), &[(200.0, 2), (308.0, 3)]);
    }

    #[test]
    fn no_room_drops_the_smaller_corner() {
        let line = closed(&[(200.0, 0.0), (30.0, 100.0), (10.0, 0.0), (15.0, -32.0), (5.0, 0.0), (40.0, 110.0), (300.0, 0.0)]);
        let notes = pace_notes(&line);
        assert_eq!(&notes.values[..2], &[2, 2]);
    }

    #[test]
    fn a_bend_the_same_way_is_one_corner() {
        let line = closed(&[(200.0, 0.0), (30.0, 40.0), (10.0, 0.0), (30.0, 50.0), (300.0, 0.0)]);
        assert_eq!(pace_notes(&line).values[0], 2);
        let c = corners(&Line::new(&line));
        assert!((c[0].angle - 90.0).abs() < 3.0 && (c[0].start / STEP - 200.0).abs() < 6.0, "{c:?}");
    }

    #[test]
    fn a_long_bend_that_straightens_for_a_moment_is_one_corner() {
        let line = closed(&[(200.0, 0.0), (30.0, -25.0), (15.0, 0.0), (30.0, -25.0), (300.0, 0.0)]);
        check(&line, &[(200.0, 1)]);
        // a slight one before a hairpin does not call it earlier
        check(&closed(&[(200.0, 0.0), (30.0, -22.0), (15.0, 0.0), (45.0, -150.0), (300.0, 0.0)]), &[(245.0, 3)]);
    }

    #[test]
    fn two_corners_the_same_way_have_an_arrow_each() {
        check(&closed(&[(200.0, 0.0), (50.0, 80.0), (25.0, 0.0), (50.0, 95.0), (300.0, 0.0)]), &[(200.0, 2), (275.0, 2)]);
        check(&closed(&[(200.0, 0.0), (40.0, -50.0), (20.0, 0.0), (55.0, -140.0), (300.0, 0.0)]), &[(200.0, 1), (260.0, 3)]);
    }

    #[test]
    fn a_line_without_corners_has_one_note_out_of_reach() {
        let r = 200_000.0;
        let line: Vec<[f64; 2]> = (0..4000).map(|i| i as f64 / 4000.0 * TAU).map(|a| [r * a.cos(), r * a.sin()]).collect();
        let notes = pace_notes(&line);
        assert_eq!(notes.nodes.len(), 1);
        assert_eq!(shown(&line, &notes, 0.0), [None]);
    }
}
