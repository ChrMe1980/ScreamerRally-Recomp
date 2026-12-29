//! Pushes a car's four wheel points over the road's edge all round a track and asks the game's own rule
//! (docs/re/track/physics.md, "Walls") where it would put them back:
//!   cargo run --release -p sr-track --example walls_check -- <scene.srts>
//! Good: straight back to the road, about as far as the wheel is out. Bad: not at all ("leak": the car drives out), or
//! much farther or sideways ("kick": it bounces or sticks).
use sr_track::geom::{UNITS_PER_METRE as M, cell_index};
use sr_track::scene::{Role, Scene};
use sr_track::{border, compile, derive};

type P = [f64; 2];
const LEVEL: f64 = 1200.0;

struct Push {
    off: usize,
    v: P,
    cancelled: bool,
}

/// The rule: each wheel over no road is moved onto the nearest wall line; the longest way counts; none if the way back
/// and the way from a wheel on the road to the wall go the same way.
fn push(w: &[P; 4], y: f64, walls: &[border::Wall], cells: &std::collections::HashMap<(i32, i32), Vec<usize>>, on: &dyn Fn(P) -> bool) -> Push {
    let flags = w.map(|p| on(p));
    let mut best = (-1.0, [0.0; 2]);
    let mut last_m = [0.0; 2];
    for k in (0..4).filter(|&k| !flags[k]) {
        let p = w[k].map(|v| v.trunc());
        let (r, c) = (cell_index(p[1]), cell_index(p[0]));
        let mut near: Option<(f64, usize)> = None;
        for dr in -1..=1 {
            for dc in -1..=1 {
                for &i in cells.get(&(r + dr, c + dc)).map_or(&[][..], |v| v) {
                    if (walls[i].y - y).abs() > LEVEL {
                        continue;
                    }
                    let m = walls[i].mid().map(|v| v.round());
                    let d = (m[0] - p[0]).powi(2) + (m[1] - p[1]).powi(2);
                    if near.is_none_or(|n| d < n.0) {
                        near = Some((d, i));
                    }
                }
            }
        }
        let Some((_, i)) = near else { continue };
        let phi = walls[i].phi();
        let (m, n) = (walls[i].mid().map(|v| v.round()), [-phi.cos(), phi.sin()]);
        last_m = m;
        let u = ((p[0] - m[0]) * n[0] + (p[1] - m[1]) * n[1]).trunc();
        let v = [(2.0 - u) * n[0], (2.0 - u) * n[1]];
        let size = v[0].abs() + v[1].abs();
        if size >= best.0 {
            best = (size, v);
        }
    }
    let off = flags.iter().filter(|f| !**f).count();
    let mut cancelled = off > 0 && best.0 < 0.0;
    if let (Some(k), true) = (flags.iter().position(|f| *f), off > 0) {
        let b = [last_m[0] - w[k][0], last_m[1] - w[k][1]];
        cancelled |= b[0] * best.1[0] + b[1] * best.1[1] > 0.0;
    }
    Push { off, v: best.1, cancelled }
}

/// How far a point is from an edge, at its height.
fn gap(l: &[[f64; 3]], p: P, y: f64) -> f64 {
    (0..l.len())
        .filter(|&i| (l[i][1] - y).abs() < LEVEL)
        .map(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let d = [b[0] - a[0], b[2] - a[2]];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[2]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
            (p[0] - a[0] - d[0] * t).hypot(p[1] - a[2] - d[1] * t)
        })
        .fold(f64::MAX, f64::min)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scene = Scene::parse(&std::fs::read(std::env::args().nth(1).ok_or("<scene.srts>")?)?)?;
    let road = compile::road_polys(&scene);
    let cover = border::Coverage::new(&road);
    let walls = border::walls(&road, &cover, &mut Vec::new());
    let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
    for (i, w) in walls.iter().enumerate() {
        cells.entry((cell_index(w.mid()[1].round()), cell_index(w.mid()[0].round()))).or_default().push(i);
    }
    let curve = scene.curves.iter().find(|c| c.role == Role::AiLine).ok_or("no AI_LINE")?;
    let flat: Vec<P> = curve.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect();
    let line = derive::resample(&flat, M);
    let heights = border::line_heights(&line, &cover);
    let (mut tests, mut leaks, mut kicks) = (0, 0, 0);
    let mut bad: std::collections::BTreeMap<(usize, &str), (usize, f64, f64)> = Default::default();
    let mut lens: Vec<f64> = walls.iter().map(|w| (w.b[0] - w.a[0]).hypot(w.b[1] - w.a[1])).collect();
    lens.sort_by(f64::total_cmp);
    println!("{} wall lines, {:.1} / {:.1} / {:.1} m (shortest, middle, longest)", walls.len(), lens[0] / M, lens[lens.len() / 2] / M, lens[lens.len() - 1] / M);
    for l3 in derive::boundary_loops_3d(&road, 10.0) {
        let l: Vec<P> = l3.iter().map(|p| [p[0], p[2]]).collect();
        if derive::length(&l) < 600.0 {
            continue;
        }
        println!("edge: {:.0} m in {} pieces", derive::length(&l) / M, l.len());
        for i in 0..l.len() {
            let (a, b) = (l3[i], l3[(i + 1) % l.len()]);
            let d = [b[0] - a[0], b[2] - a[2]];
            let len = d[0].hypot(d[1]);
            if len < 1.0 {
                continue;
            }
            let t = [d[0] / len, d[1] / len];
            let mut steps = 0.0;
            while steps < len {
                let y = a[1] + (b[1] - a[1]) * steps / len;
                let at = [a[0] + t[0] * steps, a[2] + t[1] * steps];
                steps += 100.0;
                let level = |p: P| cover.heights(p).iter().any(|h| (h - y).abs() < LEVEL);
                let mid = [at[0] - t[1] * 60.0, at[1] + t[0] * 60.0];
                let n = if level(mid) { [-t[1], t[0]] } else { [t[1], -t[0]] };
                let on = |p: P| [0.0, 4.0, 8.0, 12.0, 16.0].iter().any(|k| level([p[0] + k, p[1] + k]));
                for way in [1.0, -1.0] {
                    for turn in [0.0f64, 5.0, 15.0, 35.0] {
                        for out in [20.0, 60.0, 150.0] {
                            // ahead: along the edge, turned out of the road; the outer front wheel is `out` beyond the edge
                            let (s, c) = turn.to_radians().sin_cos();
                            let f = [t[0] * way * c - n[0] * s, t[1] * way * c - n[1] * s];
                            let o = [-n[0] * c - t[0] * way * s, -n[1] * c - t[1] * way * s];
                            let front = [at[0] - n[0] * out, at[1] - n[1] * out];
                            let w = [[0.0, 0.0], [462.0, 0.0], [0.0, 840.0], [462.0, 840.0]].map(|q: P| [front[0] - o[0] * q[0] - f[0] * q[1], front[1] - o[1] * q[0] - f[1] * q[1]]);
                            let r = push(&w, y, &walls, &cells, &on);
                            if r.off == 0 {
                                continue;
                            }
                            tests += 1;
                            // how far the worst wheel is out: the way back it needs
                            let need = w.iter().filter(|p| !on(**p)).map(|p| gap(&l3, *p, y)).fold(0.0, f64::max);
                            let size = r.v[0].hypot(r.v[1]);
                            let (back, side) = (r.v[0] * n[0] + r.v[1] * n[1], r.v[0] * t[0] + r.v[1] * t[1]);
                            let what = if r.cancelled && !on(front) && out > 30.0 {
                                leaks += 1;
                                "leak"
                            } else if !r.cancelled && (size > need + 25.0 || back < 0.0) {
                                kicks += 1;
                                "kick"
                            } else {
                                continue;
                            };
                            let near = (0..line.len()).min_by(|&p, &q| {
                                let e = |i: usize| (line[i][0] - at[0]).hypot(line[i][1] - at[1]) + (heights[i] - y).abs() * 4.0;
                                e(p).total_cmp(&e(q))
                            });
                            let e = bad.entry((near.unwrap() / 20 * 20, what)).or_default();
                            *e = (e.0 + 1, e.1.max(size - need), e.2.max(side.abs()));
                        }
                    }
                }
            }
        }
    }
    // a car held against the edge all the way along it, at 60 and 130 km/h (33 steps a second): does it go on evenly?
    for l3 in derive::boundary_loops_3d(&road, 10.0).iter().filter(|l| l.len() > 100) {
        let l: Vec<P> = l3.iter().map(|p| [p[0], p[2]]).collect();
        let n = l.len();
        let mut s = vec![0.0];
        for i in 0..n {
            s.push(s[i] + (l[(i + 1) % n][0] - l[i][0]).hypot(l[(i + 1) % n][1] - l[i][1]));
        }
        let lap = s[n];
        // the place and height of the edge this far along it
        let at = |q: f64| {
            let q = q.rem_euclid(lap);
            let i = s.partition_point(|&v| v <= q).clamp(1, n) - 1;
            let t = (q - s[i]) / (s[i + 1] - s[i]).max(1e-6);
            let (a, b) = (l3[i], l3[(i + 1) % n]);
            [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
        };
        for speed in [152.0, 330.0] {
            for way in [1.0, -1.0] {
                let (mut q, mut gone, mut steps, mut slow, mut thrown, mut lost, mut worst) = (0.0f64, 0.0, 0, 0, 0, 0, 0.0f64);
                let mut centre: Option<P> = None;
                let mut places: std::collections::BTreeMap<(usize, &str), usize> = Default::default();
                while gone < lap {
                    // the body turns with the edge, five degrees towards it, and wants out
                    let (a, b, e) = (at(q - 450.0 * way), at(q + 450.0 * way), at(q));
                    let len = (b[0] - a[0]).hypot(b[2] - a[2]).max(1e-6);
                    let (d, y) = ([(b[0] - a[0]) / len, (b[2] - a[2]) / len], e[1]);
                    let level = |p: P| cover.heights(p).iter().any(|h| (h - y).abs() < LEVEL);
                    let mut nn = [-d[1], d[0]];
                    if !level([e[0] + nn[0] * 90.0, e[2] + nn[1] * 90.0]) {
                        nn = [-nn[0], -nn[1]];
                    }
                    let (sn, c) = 5f64.to_radians().sin_cos();
                    let f = [d[0] * c - nn[0] * sn, d[1] * c - nn[1] * sn];
                    let o = [nn[0] * c + d[0] * sn, nn[1] * c + d[1] * sn];
                    let from = centre.unwrap_or([e[0] + nn[0] * 240.0, e[2] + nn[1] * 240.0]);
                    let to = [from[0] + f[0] * speed, from[1] + f[1] * speed];
                    let w = [[-231.0, 420.0], [231.0, 420.0], [-231.0, -420.0], [231.0, -420.0]].map(|q: P| [to[0] + o[0] * q[0] + f[0] * q[1], to[1] + o[1] * q[0] + f[1] * q[1]]);
                    let on = |p: P| [0.0, 4.0, 8.0, 12.0, 16.0].iter().any(|k| level([p[0] + k, p[1] + k]));
                    let r = push(&w, y, &walls, &cells, &on);
                    let v = if r.off == 0 || r.cancelled { [0.0; 2] } else { r.v };
                    let now = [to[0] + v[0], to[1] + v[1]];
                    let on_by = (now[0] - from[0]) * d[0] + (now[1] - from[1]) * d[1];
                    // where along the edge the car is now: the nearest place a little before and after
                    let step = (-20..=40)
                        .map(|k| k as f64 * speed / 20.0)
                        .min_by(|&x, &z| {
                            let far = |k: f64| { let p = at(q + k * way); (p[0] - now[0]).hypot(p[2] - now[1]) };
                            far(x).total_cmp(&far(z))
                        })
                        .unwrap();
                    let e = at(q + step * way);
                    let out = (e[0] - now[0]).hypot(e[2] - now[1]);
                    worst = worst.max(v[0].hypot(v[1]));
                    for (is, count, what) in [(on_by < speed * 0.7, &mut slow, "held"), (v[0].hypot(v[1]) > speed * sn + 60.0, &mut thrown, "thrown"), (!level(now) || out > 900.0, &mut lost, "off")] {
                        if is {
                            *count += 1;
                            let near = (0..line.len()).min_by(|&p, &r| {
                                let m = |i: usize| (line[i][0] - now[0]).hypot(line[i][1] - now[1]) + (heights[i] - y).abs() * 4.0;
                                m(p).total_cmp(&m(r))
                            });
                            *places.entry((near.unwrap() / 10 * 10, what)).or_default() += 1;
                        }
                    }
                    centre = (out < 900.0).then_some(now);
                    steps += 1;
                    let step = step.max(1.0);
                    gone += step;
                    q += step * way;
                }
                println!("along the edge at {:3.0} km/h {}: {steps} steps, {slow} held back, {thrown} thrown (worst push {:.0}), {lost} off the road", speed * 33.0 / M * 3.6, if way > 0.0 { "one way  " } else { "the other" }, worst);
                for ((s, what), n) in places {
                    print!("  {s} m {what} x{n}");
                }
                println!();
            }
        }
    }
    println!("{tests} tries: {leaks} leaks, {kicks} kicks");
    for ((s, what), (n, back, side)) in &bad {
        println!("{s:5} m  {what} x{n:<5} too far {:5.0}  sideways {:5.0}", back, side);
    }
    Ok(())
}
