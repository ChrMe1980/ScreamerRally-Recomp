//! Practice for the computer's drivers (`SR_PRACTICE=OUT`, `tools/perf/practice.py`): one car drives
//! pieces of the lap over and over with the game's own routines, far faster than a race, and the
//! line and the speeds that prove faster are kept. Not part of a race: without the variable nothing
//! here runs.
//!
//! A step of the race moves a car with a handful of routines ([`MOVES`]) that read the track and
//! write the car's record and a few numbers beside it ([`BESIDE`]). With those put back, a piece of the
//! lap is driven again exactly as before, or on another line, and what comes out is what the race
//! would do.
//!
//! The search: change the line or the speed about one place a little, drive from well before it to
//! well after it, and keep the change if that is faster, also with a restless hand at the wheel
//! ([`Work::unrest`]: what only works by a hair is worth nothing in a race), and without a wall.

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::time::Instant;

use sr_track::drive::{Learned, Style, Way};
use sr_track::laps::Laps;

use crate::Machine;
use crate::mem;

const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
const COUNT: u32 = 0x1435bc;
const RACE_STATE: u32 = 0x13146c;
const STEP: u32 = 0x1469c4;
const TIME: u32 = 0x1469d0;
/// A car's motion, its walls and ground, its wheels, and its clocks: what a step of the race
/// (`34d88`) calls for each car.
const MOVES: [u32; 5] = [0x2a5a0, 0x266b8, 0x2aad8, 0x266cc, 0x26598];
/// What these write outside the car's record (link addresses, from and to).
const BESIDE: [(u32, u32); 6] = [(0x12eb2c, 0x12eb70), (0x12f488, 0x12f4b4), (0x1366b4, 0x1366d4), (0x1465ac, 0x146608), (0x146694, 0x146698), (0x1469d0, 0x1469d4)];

const WALL: u32 = 0x150;
const POS: u32 = 0x52c;
const VEL: u32 = 0x55c;

/// What the driver at work needs to know ([`super::driver`]).
pub struct Work {
    pub way: Way,
    hand: usize,
}

/// Hands at the wheel a change has to work with: a steady one, and restless ones.
const HANDS: usize = 4;

impl Work {
    /// What the hand adds to the steering: the first nothing, the others two slow swings, others in
    /// every round of practice.
    pub fn unrest(&self, time: f64) -> f64 {
        if self.hand == 0 {
            return 0.0;
        }
        let part = |k: usize| ((self.hand * 7919 + k * 104_729 + ROUND.load(Ordering::Relaxed) * 1_299_709) as f64 * 0.618_033_988_75).fract();
        let swing = |k: usize| (time * (1.2 + 4.8 * part(3 * k)) + std::f64::consts::TAU * part(3 * k + 1)).sin();
        0.09 * swing(0) + 0.07 * swing(1)
    }
}

static ROUND: AtomicUsize = AtomicUsize::new(0);
static WORK: AtomicPtr<Work> = AtomicPtr::new(std::ptr::null_mut());
static DONE: AtomicBool = AtomicBool::new(false);

/// This program is there to practise: also a track without laps yet has the new drivers.
pub fn wanted() -> bool {
    std::env::var_os("SR_PRACTICE").is_some() || std::env::var_os("SR_WAY_OUT").is_some()
}

pub fn at_work() -> Option<&'static Work> {
    unsafe { WORK.load(Ordering::Relaxed).as_ref() }
}

fn set(way: Way, hand: usize) {
    let old = WORK.swap(Box::into_raw(Box::new(Work { way, hand })), Ordering::Relaxed);
    if !old.is_null() {
        drop(unsafe { Box::from_raw(old) });
    }
}

/// A car in the middle of a lap.
#[derive(Clone)]
struct Moment {
    words: Vec<u32>,
    drivers: [super::driver::Driver; 8],
    /// The base way's point it is at, seconds since the lap began.
    at: usize,
    time: f64,
    /// When it passed that point, how fast, and the fear since the lap began.
    passed: f64,
    speed: f64,
    fear: f64,
}

struct Ground<'a> {
    m: &'a Machine,
    car: u32,
    number: usize,
    base: Way,
    ranges: Vec<(u32, u32)>,
}

/// How a piece of the lap went: when each station was passed.
struct Drive {
    end: f64,
    speed: f64,
    /// Seconds added for being too near a wall.
    fear: f64,
    walls: u32,
    crashed: bool,
    /// Where it was then.
    at: usize,
}

/// Between two moments kept on the way round (points of the way).
const EVERY: usize = 16;

impl Ground<'_> {
    fn f(&self, o: u32) -> f64 {
        f32::from_bits(unsafe { mem::rd32(self.car + o) }) as f64
    }

    fn keep(&self, at: usize, time: f64) -> Moment {
        let words = self.ranges.iter().flat_map(|&(a, b)| (a..b).step_by(4)).map(|a| unsafe { mem::rd32(a) }).collect();
        let speed = self.f(VEL).hypot(self.f(VEL + 8)) / 300.0;
        Moment { words, drivers: super::driver::keep(), at, time, passed: time - self.place(at).1 / speed.max(5.0), speed, fear: 0.0 }
    }

    fn back(&self, k: &Moment) {
        self.ranges.iter().flat_map(|&(a, b)| (a..b).step_by(4)).zip(&k.words).for_each(|(a, &w)| unsafe { mem::wr32(a, w) });
        super::driver::put_back(&k.drivers);
    }

    fn step(&self) -> f64 {
        let t = self.m.img.link(TIME);
        let dt = f32::from_bits(unsafe { mem::rd32(self.m.img.link(STEP)) });
        unsafe { mem::wr32(t, (f32::from_bits(mem::rd32(t)) + dt).to_bits()) };
        for f in MOVES {
            unsafe { crate::guest::call_guest(self.m as *const Machine as *mut Machine, self.m.img.link(f), self.car, 0, 0, 0) };
        }
        dt as f64
    }

    /// The base way's point next to the car, from the one it was at; and metres past it, right of it.
    fn place(&self, mut at: usize) -> (usize, f64, f64) {
        let n = self.base.points.len();
        let p = [self.f(POS), self.f(POS + 8)];
        // (thrown out of the world: past everything, which ends the drive)
        if !(p[0].is_finite() && p[1].is_finite()) {
            return (at, 1e6, 0.0);
        }
        loop {
            let q = &self.base.points[at % n];
            let (s, c) = (q.course as f64).sin_cos();
            let d = [(p[0] - q.at[0] as f64) / 300.0, (p[1] - q.at[2] as f64) / 300.0];
            let (past, right) = (d[0] * s - d[1] * c, d[0] * c + d[1] * s);
            if past < self.base.step as f64 || past > 40.0 {
                return (at, past, right);
            }
            at += 1;
        }
    }

    /// Drive from `from` to the base way's point `to` (counted on over the lap's end); `keeps` gets a
    /// moment every [`EVERY`] points.
    fn drive(&self, from: &Moment, to: usize, strict: bool, mut keeps: Option<&mut Vec<Moment>>) -> Drive {
        self.back(from);
        let (mut at, mut time) = (from.at, from.time);
        let mut d = Drive { end: 0.0, speed: 0.0, fear: 0.0, walls: 0, crashed: false, at: 0 };
        let n = self.base.points.len();
        let mut touching = false;
        let most = (to - from.at) as f64 * self.base.step as f64 / 12.0 + 3.0;
        loop {
            let (was, before) = (at, self.place(at).1);
            if let Some(k) = keeps.as_deref_mut()
                && k.last().is_none_or(|l| at / EVERY != l.at / EVERY)
            {
                k.push(Moment { fear: d.fear, ..self.keep(at, time) });
            }
            let dt = self.step();
            let (now, past, right) = self.place(at);
            at = now;
            d.at = at % n;
            time += dt;
            let q = &self.base.points[at % n];
            // (its room ends 3.8 m before the wall)
            let over = (right - q.right as f64).max(-(q.left as f64) - right) - 1.6;
            if over > 0.0 {
                d.fear += 0.3 * over.min(3.0).powi(2) * dt;
            }
            let wall = unsafe { mem::rd32(self.car + WALL) } != 0;
            if wall {
                // (a wall is worth more time than it takes)
                d.fear += if touching { 2.0 * dt } else { 0.7 };
                d.walls += u32::from(!touching);
            }
            touching = wall;
            if strict && (over > 12.0 || d.fear > 20.0) || time - from.time > 2.0 * most || past > 40.0 {
                d.crashed = true;
                return d;
            }
            if at >= to {
                // the moment it passed it, between the two steps
                let step = self.base.step as f64;
                let (a, b) = (was as f64 * step + before, at as f64 * step + past);
                let mark = to as f64 * step;
                d.end = time - dt * ((b - mark) / (b - a).max(1e-6)).clamp(0.0, 1.0);
                d.speed = self.f(VEL).hypot(self.f(VEL + 8)) / 300.0;
                return d;
            }
        }
    }
}

/// A small generator of chance (xorshift).
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        (-2.0 * self.next().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()
    }
}

fn read(path: &str) -> Option<Learned> {
    let t = std::fs::read_to_string(path).ok()?;
    let mut l = Learned::default();
    for line in t.lines() {
        if let Some(numbers) = line.strip_prefix("# style ") {
            let n: Vec<f32> = numbers.split(' ').filter_map(|v| v.parse().ok()).collect();
            l.style = Style::from_numbers(n.try_into().ok()?);
            continue;
        }
        let (a, v) = line.split_once(' ')?;
        l.aside.push(a.parse().ok()?);
        l.speed.push(v.parse().ok()?);
    }
    (l.aside.len() > 8).then_some(l)
}

pub fn race_step(m: &Machine) {
    let Ok(out) = std::env::var("SR_PRACTICE") else { return };
    let number = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    if DONE.load(Ordering::Relaxed) || unsafe { mem::rd32(m.img.link(RACE_STATE)) } & 0x20 == 0 {
        return;
    }
    // (not the race that runs by itself behind the menus)
    if super::rd(m, super::RACE_FLAGS) & 0x80 != 0 {
        return;
    }
    let Some(base) = super::ways(m).and_then(|w| w.plan.clone()) else { return };
    DONE.store(true, Ordering::Relaxed);
    let car = (number("SR_PRACTICE_CAR", 0.0) as u32).min(unsafe { mem::rd32(m.img.link(COUNT)) } - 1);
    let at = m.img.link(CARS) + car * CAR_SIZE;
    let ranges = std::iter::once((at, at + CAR_SIZE)).chain(BESIDE.iter().map(|&(a, b)| (m.img.link(a), m.img.link(b)))).collect();
    let g = Ground { m, car: at, number: car as usize, base: (*base).clone(), ranges };
    let mut log = std::fs::File::create(format!("{out}.log")).unwrap();
    learn(&g, &out, &mut log, &number);
    let _ = log.flush();
    std::process::exit(0);
}

/// Drives until `SR_PRACTICE_SECS` are over, beginning with a car's lap from the file
/// `SR_PRACTICE_IN` or with the plan; what it learned goes to `out`. With `SR_PRACTICE_TEAM=i/of/PATH` it is one of a team: PATH gets the team's.
fn learn(g: &Ground, out: &str, log: &mut std::fs::File, number: &dyn Fn(&str, f64) -> f64) {
    let n = g.base.points.len();
    let secs = number("SR_PRACTICE_SECS", 60.0);
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15 ^ (number("SR_PRACTICE_SEED", 1.0) as u64 * 0x1234_5677));
    // the laps there are, on the road as it is now; the tool puts what is learned here in among them
    let there = std::env::var("SR_PRACTICE_IN").ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| Laps::parse(&t).ok());
    let knots = there.as_ref().and_then(|l| l.cars.first()).map_or(n / 6, |c| c.lap.aside.len());
    let (cars, known) = there.map_or((Vec::new(), 0), |l| l.on(&g.base));
    // (an original track's file says nothing of its road)
    let ours = super::rd(g.m, super::RACE_TRACK) >= 7;
    let there = if ours { Laps { places: sr_track::laps::places(&g.base, knots), way: None, cars } } else { Laps { places: Vec::new(), way: Some(sr_track::laps::measure(&g.base)), cars } };
    let _ = std::fs::write(format!("{out}.laps"), there.write());
    let from = (number("SR_PRACTICE_FROM_CAR", -1.0), number("SR_PRACTICE_FROM_SET_UP", 0.0));
    let from = there.cars.iter().find(|c| (c.car as f64, c.set_up as f64) == from);
    let _ = writeln!(log, "begins {}; {known} % of the road is known", from.map_or("as planned".into(), |c| format!("with the lap of car {}, set-up {}", c.car, c.set_up)));
    let mut best = from.map_or_else(|| Learned { aside: vec![0.0; knots], speed: (0..knots).map(|k| g.base.points[k * n / knots].speed).collect(), style: Style::default() }, |c| c.lap.clone());


    set(g.base.bent(&best), 0);
    let mut start = g.keep(0, 0.0);
    // (where on the way the car stands)
    let p = [g.f(POS), g.f(POS + 8)];
    start.at = (0..n).min_by(|&a, &b| { let d = |i: usize| (g.base.points[i].at[0] as f64 - p[0]).hypot(g.base.points[i].at[2] as f64 - p[1]); d(a).total_cmp(&d(b)) }).unwrap();
    let _ = writeln!(log, "car {}: top {:.1} lock {:.2}, {n} points, {knots} knots, starts at {}", g.number, g.f(0x5c), g.f(0x6c), start.at);
    let rd = |a: u32| unsafe { mem::rd32(g.m.img.link(a)) };
    for k in 0..rd(COUNT) {
        let r = 0x1435cc + 0x2c * k;
        let c = g.m.img.link(CARS) + k * CAR_SIZE;
        let f = |o: u32| f32::from_bits(unsafe { mem::rd32(c + o) });
        let _ = writeln!(log, "  car {k}: record {:?}, tyres {} top {:.2} lock {:.3} spec {:x} auto {} grip {:?}", (0..11).map(|i| rd(r + 4 * i) as i32).collect::<Vec<_>>(), unsafe { mem::rd32(c + 0x50) }, f(0x5c), f(0x6c), unsafe { mem::rd32(c + 0xb4) }, unsafe { mem::rd32(c + 0x64) }, [0x70, 0x74, 0x78, 0x7c, 0x90, 0x94].map(f));
    }
    // a whole lap with each hand, with moments on the way
    let (crash, walls) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    let lap = |l: &Learned, starts: &[Moment]| -> Option<(f64, Vec<f64>, Vec<Vec<Moment>>)> {
        let way = g.base.bent(l);
        let (mut sum, mut each, mut keeps) = (0.0, Vec::new(), Vec::new());
        walls.set(0);
        for (hand, s) in starts.iter().enumerate() {
            set(way.clone(), hand);
            let mut k = Vec::new();
            let d = g.drive(s, n + EVERY, true, Some(&mut k));
            if d.crashed {
                crash.set(d.at);
                return None;
            }
            sum += d.end + d.fear;
            walls.set(walls.get() + d.walls);
            each.push(d.end);
            keeps.push(k);
        }
        Some((sum, each, keeps))
    };
    // from the grid to the line, and a lap to get going, with each hand
    let begin = |l: &Learned| -> Option<Vec<Moment>> {
        let way = g.base.bent(l);
        (0..HANDS)
            .map(|hand| {
                set(way.clone(), hand);
                let d = g.drive(&start, 2 * n, false, None);
                crash.set(d.at);
                (!d.crashed).then(|| Moment { at: g.place(2 * n).0 - 2 * n, ..g.keep(0, 0.0) })
            })
            .collect()
    };
    let whole = |l: &Learned| begin(l).and_then(|s| lap(l, &s).map(|w| (s, w)));
    let clean = |w: &(f64, Vec<f64>, Vec<Vec<Moment>>)| w.0 - w.1.iter().sum::<f64>() < 3.0;
    // what another car learned may be too fast for this one, or its habits wrong: the best of a few
    let mut first = whole(&best);
    if first.as_ref().is_none_or(|(_, w)| !clean(w)) {
        let given = best.clone();
        for style in [given.style, Style::default(), Style { widest: 1.1, ..given.style }] {
            for slower in [1.0f32, 0.96, 0.92, 0.88, 0.84, 0.8] {
                let l = Learned { speed: given.speed.iter().map(|v| v * slower).collect(), style, ..given.clone() };
                let Some(now) = whole(&l) else { continue };
                let _ = writeln!(log, "x {slower} {:?}: laps {:.1?}, {:.1}", style.numbers(), now.1.1, now.1.0);
                if first.as_ref().is_none_or(|f| now.1.0 < f.1.0) {
                    (first, best) = (Some(now), l);
                }
            }
        }
    }
    let Some((mut starts, (mut score, mut times, mut keeps))) = first else {
        let _ = writeln!(log, "off the road at {:.4} however slow", crash.get() as f64 / n as f64);
        return;
    };
    let begun = Instant::now();
    let _ = writeln!(log, "laps {times:.3?}");
    let (mut tries, mut hopes, mut kept, mut told) = (0u64, 0u64, 0u64, 0.0);
    // the last one that was driven all the way round, and what has changed since
    let (mut sure, mut since, mut most) = (best.clone(), 0, 12);
    // how much of the way is changed in a try, and how far it goes: farther with luck
    let widths: [f64; 4] = [1.0, 2.0, 3.5, 6.0];
    let mut sizes = [[0.4f64; 4], [1.0; 4]];
    let mut again: Option<(Learned, usize, usize)> = None;
    // several at once: each works on its share of the lap for a while, then all put theirs together
    // (every one of them does the same sums, so they agree without a master)
    let team = std::env::var("SR_PRACTICE_TEAM").ok().and_then(|t| {
        let mut t = t.splitn(3, '/');
        Some((t.next()?.parse::<usize>().ok()?, t.next()?.parse::<usize>().ok()?, t.next()?.to_string()))
    });
    let term = number("SR_PRACTICE_TERM", 40.0);
    // the stretch of the lap to work on, as a share of it
    let (mut from, mut to) = (0.0, 1.0);
    let mut common = best.clone();
    let mut round = 0;
    let mut round_begun = begun.elapsed().as_secs_f64();
    if let Some((i, of, _)) = &team {
        (from, to) = (*i as f64 / *of as f64, (*i + 1) as f64 / *of as f64);
    }
    let per = n as f64 / knots as f64;
    let mut habit_size = 1.0f64;
    while begun.elapsed().as_secs_f64() < secs || since > 0 {
        let now = begun.elapsed().as_secs_f64();
        let meet = team.is_some() && now - round_begun >= term && since == 0;
        if let Some((i, of, dir)) = team.as_ref().filter(|_| meet) {
            let file = |i: usize, r: usize| format!("{dir}.{r}.{i}");
            let _ = write_out(&file(*i, round), &sure);
            let waits = Instant::now();
            let mut all: Vec<Option<Learned>> = vec![None; *of];
            while all.iter().any(|a| a.is_none()) && waits.elapsed().as_secs_f64() < 60.0 {
                for (k, a) in all.iter_mut().enumerate().filter(|(_, a)| a.is_none()) {
                    *a = read(&file(k, round));
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            if all.iter().any(|a| a.is_none()) {
                let _ = writeln!(log, "somebody is missing in round {round}");
                break;
            }
            // one after the other, each only if the lap gets faster with it: what was learned here
            // may not go with what was learned before it
            ROUND.store(round + 1, Ordering::Relaxed);
            let Some(l) = lap(&common, &starts) else { break };
            let mut touched = walls.get();
            let mut new = common.clone();
            (score, times, keeps) = l;
            let mut added = 0;
            for turn in 0..2 * *of {
                let Some(a) = &all[(turn + round) % of] else { continue };
                // (in the second round half of what did not go in the first)
                let much = if turn < *of { 1.0 } else { 0.5 };
                let mut next = new.clone();
                for k in 0..knots {
                    next.aside[k] += much * (a.aside[k] - common.aside[k]);
                    next.speed[k] += much * (a.speed[k] - common.speed[k]);
                }
                if a.style != common.style {
                    next.style = a.style;
                }
                if next == new {
                    continue;
                }
                if let Some(l) = lap(&next, &starts)
                    && l.0 < score
                {
                    (score, times, keeps) = l;
                    new = next;
                    touched = walls.get();
                    added += 1;
                    all[(turn + round) % of] = None;
                }
            }
            // the lap begins as the last one ended, if that goes well too
            let next: Vec<Moment> = keeps.iter().filter_map(|k| k.iter().rfind(|m| m.at >= n)).map(|m| Moment { at: m.at - n, time: m.time - m.passed, fear: 0.0, ..m.clone() }).collect();
            if next.len() == HANDS
                && let Some(l) = lap(&new, &next)
            {
                starts = next;
                touched = walls.get();
                (score, times, keeps) = l;
            }
            round += 1;
            if *i == 0 {
                let _ = writeln!(log, "round {round}, {now:.0} s: laps {times:.3?}, {score:.3}, {added} added, {touched} walls");
                let _ = write_out(dir, &new);
                if round >= 2 {
                    (0..*of).for_each(|k| drop(std::fs::remove_file(file(k, round - 2))));
                }
            }
            let shift = [0.0, 0.5, 0.25, 0.75][round % 4];
            (from, to) = ((*i as f64 + shift) / *of as f64, (*i as f64 + 1.0 + shift) / *of as f64);
            (common, sure, best, again) = (new.clone(), new.clone(), new, None);
            round_begun = begun.elapsed().as_secs_f64();
            continue;
        }
        let over = team.is_some() && now - round_begun >= term;
        if since >= most || over || now >= secs {
            since = 0;
            match lap(&best, &starts) {
                Some((sum, each, k)) if sum < score => {
                    // (the next lap begins as this one ended)
                    (score, times, keeps, sure) = (sum, each, k, best.clone());
                    most = (most * 3 / 2).min(40);
                }
                _ => {
                    most = (most / 2).max(2);
                    // what looked good piece by piece was not
                    best = sure.clone();
                    let Some(l) = lap(&best, &starts) else { break };
                    (score, times, keeps) = l;
                }
            }
            let _ = write_out(out, &sure);
            if now - told > 10.0 {
                told = now;
                let _ = writeln!(log, "{now:.0} s: {tries} tries, {hopes} hopes, {kept} kept: laps {times:.3?}, {score:.3}, sizes {sizes:.2?}");
            }
            continue;
        }
        if since == 0 && chance.next() < 0.05 {
            // how the car is handled everywhere, by whole laps
            tries += 1;
            let mut next = best.clone();
            let mut n = next.style.numbers();
            for v in &mut n {
                if chance.next() < 0.4 {
                    *v = (*v as f64 * (0.25 * habit_size * chance.normal()).exp()) as f32;
                }
            }
            next.style = Style::from_numbers(n);
            // (with all speeds a little higher or lower to go with it)
            if chance.next() < 0.5 {
                let f = (0.02 * habit_size * chance.normal()).exp() as f32;
                next.speed.iter_mut().for_each(|v| *v *= f);
            }
            match lap(&next, &starts) {
                Some((sum, each, k)) if sum < score => {
                    (score, times, keeps, sure, best) = (sum, each, k, next.clone(), next);
                    kept += 1;
                    habit_size = (habit_size * 1.3).min(2.0);
                    let _ = writeln!(log, "{now:.0} s: {tries} tries: laps {times:.3?}, {score:.3}, style {:?}", best.style.numbers());
                    let _ = write_out(out, &sure);
                    again = None;
                }
                _ => habit_size = (habit_size * 0.98).max(0.1),
            }
            continue;
        }
        tries += 1;
        let (mut centre, mut w) = (((from + (to - from) * chance.next()) * knots as f64) as usize % knots, (chance.next() * 4.0) as usize);
        let what = (chance.next() * 3.0) as usize;
        let mut next = best.clone();
        if let Some((l, c, wide)) = again.take() {
            // what helped may help more
            (next, centre, w) = (l, c, wide);
        } else {
            let (da, dv) = (sizes[0][w] * chance.normal(), sizes[1][w] * chance.normal());
            let shift = (chance.next() - 0.5) * 2.0;
            let reach = (widths[w] * 2.5).ceil() as i64;
            for d in -reach..=reach {
                let k = (centre as i64 + d).rem_euclid(knots as i64) as usize;
                let bell = (-0.5 * ((d as f64 - shift) / widths[w]).powi(2)).exp();
                if what != 1 {
                    next.aside[k] += (da * bell) as f32;
                }
                if what != 0 {
                    next.speed[k] = (next.speed[k] as f64 + dv * bell).clamp(6.0, 75.0) as f32;
                }
            }
        }
        let reach = (widths[w] * 2.5).ceil() + 3.0;
        // the driver sees 2.4 s ahead; and what a change does shows a while after it
        let begin = (centre as f64 - reach) * per - 65.0;
        let last = ((centre as f64 + reach) * per + 60.0) as usize;
        let whole = begin < 1.0 || last + 120 >= n;
        let way = g.base.bent(&next);
        let mut good = true;
        // first a short piece, then a longer one with new moments; about the line whole laps
        let mut news: Vec<(usize, usize, f64, f64, Vec<Moment>)> = Vec::new();
        if !whole {
            'both: for (more, least) in [(0, 0.0006), (120, 0.0006)] {
                let mut gain = 0.0;
                for hand in 0..HANDS {
                    let k = &keeps[hand];
                    let j = k.iter().rposition(|m| (m.at as f64) < begin).unwrap_or(0);
                    let Some(e) = k.iter().position(|m| m.at > last + more) else {
                        good = false;
                        break 'both;
                    };
                    set(way.clone(), hand);
                    let mut moments = Vec::new();
                    let d = g.drive(&k[j], k[e].at, true, (more > 0).then_some(&mut moments));
                    // against when it was there before
                    let (was, fear) = (&k[e], k[e].fear - k[j].fear);
                    gain += was.passed + fear - d.end - d.fear + 0.02 * (d.speed - was.speed);
                    if d.crashed || gain < -0.02 {
                        good = false;
                        break 'both;
                    }
                    if more > 0 {
                        news.push((j, e, d.end - was.passed, d.fear - fear, moments));
                    }
                }
                if gain < least {
                    good = false;
                    break;
                }
                hopes += u64::from(more == 0);
            }
        } else if chance.next() < 0.4 {
            hopes += 1;
            match lap(&next, &starts) {
                Some((sum, each, k)) if sum < score - 0.0005 && since == 0 => (score, times, keeps, sure) = (sum, each, k, next.clone()),
                _ => good = false,
            }
        } else {
            continue;
        }
        let kinds = [what != 1, what != 0];
        for (i, s) in sizes.iter_mut().enumerate().filter(|(i, _)| kinds[*i]) {
            let (least, most) = [(0.03, 3.0), (0.1, 6.0)][i];
            s[w] = (s[w] * if good { 1.1 } else { 0.985 }).clamp(least, most);
        }
        if !good {
            continue;
        }
        kept += 1;
        if !whole {
            since += 1;
            for (hand, (j, e, later, fear, moments)) in news.into_iter().enumerate() {
                let old = std::mem::take(&mut keeps[hand]);
                let before = old[j].fear;
                let mut new: Vec<Moment> = old[..j].to_vec();
                let end = old[e].at;
                new.extend(moments.into_iter().filter(|m| m.at < end).map(|m| Moment { fear: m.fear + before, ..m }));
                new.extend(old[e..].iter().cloned().map(|m| Moment { time: m.time + later, passed: m.passed + later, fear: m.fear + fear, ..m }));
                keeps[hand] = new;
            }
        }
        let more = Learned { aside: next.aside.iter().zip(&best.aside).map(|(a, b)| 2.0 * a - b).collect(), speed: next.speed.iter().zip(&best.speed).map(|(a, b)| (2.0 * a - b).clamp(6.0, 75.0)).collect(), style: next.style };
        again = Some((more, centre, w));
        best = next;
    }
    let _ = write_out(out, &sure);
    let _ = writeln!(log, "end: {tries} tries, {hopes} hopes, {kept} kept: laps {times:.3?}, {score:.3}");
}

fn write_out(out: &str, l: &Learned) -> std::io::Result<()> {
    let mut text = format!("# style {}\n", l.style.numbers().map(|v| v.to_string()).join(" "));
    text += &l.aside.iter().zip(&l.speed).map(|(a, v)| format!("{a} {v}\n")).collect::<String>();
    std::fs::write(format!("{out}.tmp"), text)?;
    std::fs::rename(format!("{out}.tmp"), out)
}
