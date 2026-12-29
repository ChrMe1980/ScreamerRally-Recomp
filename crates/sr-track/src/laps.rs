//! The laps the computer's cars have practised (`tracks/<name>.laps`, made by `tools/perf/practice.py`).
//!
//! What practice learns ([`Learned`]) is how far beside the planned way to drive and how fast, at
//! places evenly spread round the lap, for each car of its own: they turn, brake and hold the road
//! differently. The file also says where those places were. So when the road is changed, what was
//! learned elsewhere still holds; where it was changed the planned way is driven until somebody
//! practises again. For an original track, which is always the same, it only says how many points and
//! metres its planned way has: nothing of the game's road is in our files.
//!
//! Text, a line for each: `laps 1`; `place x y z left right` (metres) for every place, or for an
//! original track `way POINTS METRES`; and per car
//! `car NUMBER SET-UP`, `style` with its numbers, `aside` in cm and `speed` in cm/s for every place.

use std::fmt::Write;

use crate::drive::{Learned, Style, Way};
use crate::geom::UNITS_PER_METRE;

/// One car's lap. `set_up`: 0 as in an arcade race, 1 as in the others (the program gives the
/// computer's cars other tyres and gears there).
#[derive(Clone, Debug, PartialEq)]
pub struct Taught {
    pub car: u32,
    pub set_up: u32,
    pub lap: Learned,
}

/// Where a place of the lap was: x, y, z and the room to the left and right, metres.
type Place = [f64; 5];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laps {
    pub places: Vec<Place>,
    /// Instead of them: how many points the planned way has, and how many metres.
    pub way: Option<(u32, f64)>,
    pub cars: Vec<Taught>,
}

/// A way by its points and metres ([`Laps::way`]).
pub fn measure(way: &Way) -> (u32, f64) {
    (way.points.len() as u32, cm(way.points.len() as f64 * way.step as f64))
}

/// Rounded as the file has it.
fn cm(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Where the `count` places are on a way.
pub fn places(way: &Way, count: usize) -> Vec<Place> {
    let n = way.points.len();
    (0..count)
        .map(|k| {
            let p = &way.points[k * n / count];
            let m = |v: f32| cm(v as f64 / UNITS_PER_METRE);
            [m(p.at[0]), m(p.at[1]), m(p.at[2]), cm(p.left as f64), cm(p.right as f64)]
        })
        .collect()
}

/// A place counts as the same one when the way is this near to where it was (metres), and as much
/// room beside it.
const NEAR: f64 = 0.8;
/// So many places before and after a changed one are not trusted either, and over so many more the
/// learned lap goes over into the plan (a car that comes otherwise needs another way through).
const DOUBT: usize = 8;
const BLEND: usize = 6;
/// Braking that a mixed lap is planned with (m/s2).
const BRAKING: f64 = 6.5;

impl Laps {
    pub fn write(&self) -> String {
        let mut t = String::from("laps 1\n");
        for p in &self.places {
            let _ = writeln!(t, "place {}", p.map(|v| cm(v).to_string()).join(" "));
        }
        if let Some((points, metres)) = self.way {
            let _ = writeln!(t, "way {points} {metres}");
        }
        let hundredths = |v: &[f32]| v.iter().map(|v| format!("{:.0}", v * 100.0)).collect::<Vec<_>>().join(" ");
        for c in &self.cars {
            let _ = writeln!(t, "car {} {}\nstyle {}\naside {}\nspeed {}", c.car, c.set_up, c.lap.style.numbers().map(|v| v.to_string()).join(" "), hundredths(&c.lap.aside), hundredths(&c.lap.speed));
        }
        t
    }

    pub fn parse(text: &str) -> Result<Laps, String> {
        let mut laps = Laps::default();
        for (i, line) in text.lines().enumerate() {
            let bad = |what: &str| format!("line {}: {what}", i + 1);
            let (word, rest) = line.split_once(' ').ok_or_else(|| bad("empty"))?;
            let numbers = || rest.split(' ').map(|v| v.parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Option<Vec<f64>>>().ok_or_else(|| bad("not a number"));
            let hundredths = || Ok::<_, String>(numbers()?.into_iter().map(|v| (v / 100.0) as f32).collect::<Vec<f32>>());
            match (word, laps.cars.last_mut()) {
                ("laps", _) if i == 0 && rest == "1" => {}
                _ if i == 0 => return Err(bad("not a file of laps, or a newer one")),
                ("place", _) => laps.places.push(numbers()?.try_into().map_err(|_| bad("five numbers make a place"))?),
                ("way", _) => {
                    let [points, metres] = numbers()?[..] else { return Err(bad("points and metres make a way")) };
                    laps.way = Some((points as u32, metres));
                }
                ("car", _) => {
                    let [car, set_up] = numbers()?[..] else { return Err(bad("a car and its set-up")) };
                    laps.cars.push(Taught { car: car as u32, set_up: set_up as u32, lap: Learned::default() });
                }
                ("style", Some(c)) => {
                    let n: Vec<f32> = numbers()?.into_iter().map(|v| v as f32).collect();
                    c.lap.style = Style::from_numbers(n.try_into().map_err(|_| bad("not a style"))?);
                }
                ("aside", Some(c)) => c.lap.aside = hundredths()?,
                ("speed", Some(c)) => c.lap.speed = hundredths()?,
                _ => return Err(bad("unknown")),
            }
        }
        let n = if laps.way.is_some() { laps.cars.first().map_or(0, |c| c.lap.aside.len()) } else { laps.places.len() };
        if n < 32 || laps.cars.iter().any(|c| c.lap.aside.len() != n || c.lap.speed.len() != n || c.lap.speed.iter().any(|&v| v < 1.0)) {
            return Err("some places or speeds are missing".into());
        }
        Ok(laps)
    }

    /// Every car's lap on `way`, the way as planned for the track now; and how many of a hundred
    /// places are still where they were.
    pub fn on(&self, way: &Way) -> (Vec<Taught>, u32) {
        if let Some((points, metres)) = self.way {
            let now = measure(way);
            return if now.0 == points && (now.1 - metres).abs() < 0.5 { (self.cars.clone(), 100) } else { (Vec::new(), 0) };
        }
        let count = self.places.len();
        let now = places(way, count);
        let near = |a: &Place, b: &Place| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05);
        if now.iter().zip(&self.places).all(|(a, b)| near(a, b)) {
            return (self.cars.clone(), 100);
        }
        // where each place of today was on the lap then, if it was there
        let then: Vec<Option<f64>> = now.iter().map(|p| self.find(p)).collect();
        let known = then.iter().flatten().count();
        // 1 for what was learned, 0 for the plan
        let trust: Vec<f64> = (0..count)
            .map(|k| {
                let far = (0..=DOUBT + BLEND).find(|&d| then[(k + d) % count].is_none() || then[(k + count - d) % count].is_none());
                far.map_or(1.0, |d| (d.saturating_sub(DOUBT) as f64 / (BLEND + 1) as f64).min(1.0))
            })
            .collect();
        let per = way.points.len() as f64 / count as f64;
        let cars = self
            .cars
            .iter()
            .map(|c| {
                let of = |v: &[f32], t: f64| {
                    let (i, f) = (t as usize % count, t.fract());
                    v[i] as f64 * (1.0 - f) + v[(i + 1) % count] as f64 * f
                };
                let mut lap = c.lap.clone();
                for k in 0..count {
                    let plan = way.points[(k as f64 * per) as usize].speed as f64;
                    let (aside, speed) = then[k].map_or((0.0, plan), |t| (of(&c.lap.aside, t), of(&c.lap.speed, t)));
                    lap.aside[k] = (aside * trust[k]) as f32;
                    lap.speed[k] = (plan + (speed - plan) * trust[k]) as f32;
                }
                // it has to slow down in time for what is only planned
                let step = way.step as f64 * per;
                for k in (0..2 * count).rev() {
                    let (k, next) = (k % count, (k + 1) % count);
                    if trust[next] < 1.0 {
                        let most = ((lap.speed[next] as f64).powi(2) + 2.0 * BRAKING * step).sqrt();
                        lap.speed[k] = lap.speed[k].min(most as f32);
                    }
                }
                Taught { lap, ..*c }
            })
            .collect();
        (cars, (known * 100 / count) as u32)
    }

    /// Where on the lap (in places, with a fraction) the way ran through `p` with the same room.
    fn find(&self, p: &Place) -> Option<f64> {
        let count = self.places.len();
        let mut best: Option<(f64, f64)> = None;
        for i in 0..count {
            let (a, b) = (&self.places[i], &self.places[(i + 1) % count]);
            let (d, q) = ([b[0] - a[0], b[2] - a[2]], [p[0] - a[0], p[2] - a[2]]);
            let long = d[0] * d[0] + d[1] * d[1];
            let t = ((q[0] * d[0] + q[1] * d[1]) / long.max(1e-9)).clamp(0.0, 1.0 - 1e-9);
            let mix = |k: usize| a[k] + (b[k] - a[k]) * t;
            let off = (p[0] - mix(0)).hypot(p[2] - mix(2));
            let same = (p[1] - mix(1)).abs() < 1.0 && (p[3] - mix(3)).abs() < 1.2 && (p[4] - mix(4)).abs() < 1.2;
            if off < NEAR && same && best.is_none_or(|(o, _)| off < o) {
                best = Some((off, i as f64 + t));
            }
        }
        best.map(|(_, t)| t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::Point;

    /// A round way of 640 points, 2 m apart, moved out by `out` metres in its first eighth.
    fn round(out: f64) -> Way {
        let n = 640;
        let r = n as f64 * 2.0 / std::f64::consts::TAU;
        let points = (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                let r = r + if i < n / 8 { out * (i as f64 / (n / 8) as f64 * std::f64::consts::PI).sin() } else { 0.0 };
                Point { at: [(r * a.cos() * UNITS_PER_METRE) as f32, 0.0, (r * a.sin() * UNITS_PER_METRE) as f32], course: 0.0, bend: 0.0, speed: 20.0, safe: 20.0, right: 4.0, left: 4.0 }
            })
            .collect();
        Way { points, step: 2.0, style: Style::default() }
    }

    fn laps(way: &Way) -> Laps {
        let lap = Learned { aside: (0..64).map(|k| (k % 5) as f32 * 0.25).collect(), speed: vec![35.0; 64], style: Style { widest: 1.0, ..Style::default() } };
        Laps { places: places(way, 64), way: None, cars: vec![Taught { car: 3, set_up: 1, lap }] }
    }

    #[test]
    fn the_shipped_laps_are_for_the_shipped_track() {
        let file = |name: &str| std::fs::read(format!("{}/../../tracks/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let laps = Laps::parse(&String::from_utf8(file("rally_japan.laps")).unwrap()).unwrap();
        let way = crate::compile::way(&crate::scene::Scene::parse(&file("rally_japan.srts")).unwrap()).unwrap();
        // every car, in an arcade race and in the others
        let mut who: Vec<(u32, u32)> = laps.cars.iter().map(|c| (c.car, c.set_up)).collect();
        who.sort();
        assert_eq!(who, (0..7).flat_map(|c| [(c, 0), (c, 1)]).collect::<Vec<_>>());
        let (_, known) = laps.on(&way);
        assert!(known >= 90, "only {known} % of the road is as it was when the computer's cars practised: run tools/perf/practice.py learn again");
    }

    #[test]
    fn every_car_has_practised_on_the_original_tracks_with_new_drivers() {
        for name in ["wales", "sweden", "china", "canada", "italy", "arizona", "stadium"] {
            let laps = Laps::parse(&std::fs::read_to_string(format!("{}/../../tracks/{name}.laps", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
            let mut who: Vec<(u32, u32)> = laps.cars.iter().map(|c| (c.car, c.set_up)).collect();
            who.sort();
            // (with the set-up of an arcade race only: `sr_runtime::drivers`)
            assert_eq!(who, (0..7).map(|c| (c, 0)).collect::<Vec<_>>(), "{name}");
            // (nothing of the game's road)
            assert!(laps.way.is_some() && laps.places.is_empty(), "{name}");
        }
    }

    #[test]
    fn written_and_read() {
        let l = laps(&round(0.0));
        assert_eq!(Laps::parse(&l.write()).unwrap(), l);
        assert!(Laps::parse("").is_err() && Laps::parse("laps 2\n").is_err());
        assert!(Laps::parse(&l.write().replacen("speed 3500", "speed", 1)).is_err());
    }

    #[test]
    fn an_original_track_is_there_or_not() {
        let way = round(0.0);
        let l = Laps { places: Vec::new(), way: Some(measure(&way)), ..laps(&way) };
        let text = l.write();
        assert!(text.starts_with("laps 1\nway 640 1280\ncar 3 1\n"), "{text}");
        assert_eq!(Laps::parse(&text).unwrap(), l);
        assert_eq!(l.on(&way), (l.cars.clone(), 100));
        assert_eq!(l.on(&Way { step: 2.01, ..way }), (Vec::new(), 0));
        assert!(Laps::parse("laps 1\nway 640 1280\n").is_err());
    }

    #[test]
    fn a_changed_road_is_only_new_where_it_changed() {
        let l = laps(&round(0.0));
        assert_eq!(l.on(&round(0.0)), (l.cars.clone(), 100));
        let (cars, known) = l.on(&round(6.0));
        let speed = &cars[0].lap.speed;
        assert!((85..95).contains(&known), "{known}");
        // there as planned, on the other side as learned, and slow enough in time
        assert!(speed[4] == 20.0 && cars[0].lap.aside[4] == 0.0);
        assert!(speed[30..50].iter().all(|&v| v == 35.0) && cars[0].lap.aside[33..40] == l.cars[0].lap.aside[33..40]);
        for k in 0..64 {
            let (a, b) = (speed[k] as f64, speed[(k + 1) % 64] as f64);
            assert!(a * a <= b * b + 2.0 * BRAKING * 20.0 + 0.1, "{k}: {a} {b}");
        }
    }
}
