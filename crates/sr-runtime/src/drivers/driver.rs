//! How the new drivers drive.
//!
//! The 1997 driver (`273a4`, once per car and step) aims at a point of the AI line about 1.5 s
//! ahead. It does not know the walls or what a corner takes, brakes only when it slides already,
//! and on Rally Japan's narrow, twisting road every car hit a wall about a dozen times a lap. Here the
//! game's own routine runs as ever (it keeps the state others read: overtaking, the pace that
//! follows the player), and right before its end ([`DECIDED`]) steering, throttle and brake are
//! decided anew for a car on the way planned for the track (`sr_track::drive`). The game's
//! physics drives it, like every car. Where there is no way (`super::ways`) nothing is changed.
//!
//! What a car does was measured (`docs/07-rally-japan.md`, "The computer's cars"): its course
//! turns by [`FOLLOW`] times the sine of the angle between nose and course, at any speed, and the
//! nose turns with the steering. So from the bend of the way and the distance to it follows how
//! fast the course has to turn, from that the angle to slide at, and from that the steering.
//!
//! Everything here is worked out from the game's own memory and the track, step by step, with no
//! clock and no chance in it: a replay drives the same race again.

use std::sync::{Arc, Mutex};

use sr_track::drive::{Point, Way};

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{Site, observer};

/// The driver's end, where all its ways meet: ecx = the car, [`BRAKE`] = the brake to go to.
const DECIDED: u32 = 0x28e88;
const BRAKE: u32 = 0x280;
/// Race state: 20h racing (after the start).
pub(super) const RACE_STATE: u32 = 0x13146c;
pub(super) const RACING: u32 = 0x20;
const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
const COUNT: u32 = 0x1435bc;
/// The simulation step, seconds; the race's time.
const STEP: u32 = 0x1469c4;
const TIME: u32 = 0x1469d0;

// The car record: how much the computer holds back (0-7.5, from the skill and the player's
// place), the steering's lock, turning rate, heading and course of the body, places on it.
const HIT: u32 = 0x30;
const YAW_RATE: u32 = 0x44;
const HOLD_BACK: u32 = 0x48;
const LOCK: u32 = 0x6c;
const THROTTLE: u32 = 0x1ec;
const HEADING: u32 = 0x4e8;
const COURSE: u32 = 0x508;
const GROUND: u32 = 0x510;
const POS: u32 = 0x52c;
const VEL: u32 = 0x55c;
const STEER: u32 = 0x660;

/// The race's records (2Ch each): the car's number; its tyres' set-up, which the game makes 4 for the
/// computer's cars in all but arcade races (`2535d`). The difficulty (0 the hardest, 2 the easiest).
const RACE_MODEL: u32 = 0x1435d0;
const RACE_RECORD: u32 = 0x2c;
const RACE_TYRES: u32 = 0x1435e0;
const DIFFICULTY: u32 = 0x143718;

/// Game units per metre.
const UNIT: f64 = 300.0;

/// The race's step (s), and how the cars answer, by speed (m/s), measured in the game: a course
/// turns by [`FOLLOW`] x the sine of the slide (the angle from the course to the nose); how fast
/// the nose turns grows by [`NOSE`]'s `steer` x steering - `slide` x sine of the slide - `rest` x
/// itself, per second.
const TICK: f64 = 0.033;
const FOLLOW: f64 = 1.2;
struct Nose {
    speed: f64,
    steer: f64,
    slide: f64,
    rest: f64,
}
const NOSE: [Nose; 6] = [
    Nose { speed: 11.0, steer: 1.55, slide: 0.50, rest: 0.55 },
    Nose { speed: 18.0, steer: 2.20, slide: 0.58, rest: 0.67 },
    Nose { speed: 26.0, steer: 2.70, slide: 0.82, rest: 0.64 },
    Nose { speed: 34.0, steer: 2.80, slide: 0.88, rest: 0.50 },
    Nose { speed: 42.0, steer: 3.70, slide: 1.67, rest: 0.50 },
    Nose { speed: 50.0, steer: 5.30, slide: 2.70, rest: 0.97 },
];

/// [`NOSE`] at a speed.
fn nose(v: f64) -> Nose {
    let i = NOSE.iter().rposition(|n| n.speed <= v).unwrap_or(0).min(NOSE.len() - 2);
    let (p, q) = (&NOSE[i], &NOSE[i + 1]);
    let t = ((v - p.speed) / (q.speed - p.speed)).clamp(0.0, 1.0);
    let of = |a: f64, b: f64| a + (b - a) * t;
    Nose { speed: v, steer: of(p.steer, q.steer), slide: of(p.slide, q.slide), rest: of(p.rest, q.rest) }
}

/// The speeds there are gains for, and how far the driver looks ahead (steps: 2.4 s).
const SLOWEST: usize = 5;
const FASTEST: usize = 70;
const LOOKS: usize = 72;

/// How to steer at one speed: against the distance from the way, the course's and the nose's
/// angles and the turning (`back`), and for each step ahead by how fast the way turns there.
struct Gains {
    back: [f64; 4],
    bends: [f64; LOOKS],
}

/// The gains for a driver as calm as that (they are worked out once for each).
fn gains(calm: f32) -> Arc<Vec<Gains>> {
    static G: Mutex<Vec<(u32, Arc<Vec<Gains>>)>> = Mutex::new(Vec::new());
    let mut all = G.lock().unwrap();
    if let Some((_, g)) = all.iter().find(|(c, _)| *c == calm.to_bits()) {
        return g.clone();
    }
    let g = Arc::new((SLOWEST..=FASTEST).map(|v| gains_at(v as f64, calm as f64)).collect());
    if all.len() >= 16 {
        all.remove(0);
    }
    all.push((calm.to_bits(), g));
    all.last().unwrap().1.clone()
}

/// The steering that keeps the squares of distance (m) and steering (x `calm`) least over the
/// time to come, for a car as measured whose way ahead is known (a linear-quadratic regulator
/// with preview).
fn gains_at(v: f64, calm: f64) -> Gains {
    type M = [[f64; 4]; 4];
    let Nose { steer, slide, rest, .. } = nose(v);
    let a: M = [
        [1.0, TICK * v, 0.0, 0.0],
        [0.0, 1.0, TICK * FOLLOW, 0.0],
        [0.0, 0.0, 1.0 - TICK * FOLLOW, TICK],
        [0.0, 0.0, -TICK * slide, 1.0 - TICK * rest],
    ];
    let b = [0.0, 0.0, 0.0, TICK * steer];
    let (rows, dot) = (|m: &M, x: &[f64; 4]| -> [f64; 4] { std::array::from_fn(|i| (0..4).map(|k| m[i][k] * x[k]).sum()) }, |x: &[f64; 4], y: &[f64; 4]| (0..4).map(|k| x[k] * y[k]).sum::<f64>());
    let mut p: M = [[0.0; 4]; 4];
    p[0][0] = 1.0;
    let (mut back, mut held) = ([0.0; 4], a);
    for _ in 0..400 {
        let pb = rows(&p, &b);
        let least = calm + dot(&b, &pb);
        back = std::array::from_fn(|j| (0..4).map(|k| pb[k] * a[k][j]).sum::<f64>() / least);
        held = std::array::from_fn(|i| std::array::from_fn(|j| a[i][j] - b[i] * back[j]));
        let ph: M = std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| p[i][k] * held[k][j]).sum()));
        p = std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[k][i] * ph[k][j]).sum::<f64>() + if i + j == 0 { 1.0 } else { 0.0 }));
    }
    let least = calm + dot(&b, &rows(&p, &b));
    // a way that turns by 1 rad/s in a step takes the course that much off it
    let mut m = rows(&p, &[0.0, -TICK, 0.0, 0.0]);
    let bends = std::array::from_fn(|_| {
        let g = -dot(&b, &m) / least;
        m = std::array::from_fn(|i| (0..4).map(|k| held[k][i] * m[k]).sum());
        g
    });
    Gains { back, bends }
}

/// How much more or less than [`NOSE`] and [`FOLLOW`] say a car does: y = value x, least squares,
/// beginning as if it had been 1 for a while.
#[derive(Clone, Copy, Debug)]
struct Fit {
    xx: f64,
    xy: f64,
}

impl Default for Fit {
    fn default() -> Fit {
        Fit { xx: 4.0, xy: 4.0 }
    }
}

impl Fit {
    fn add(&mut self, x: f64, y: f64) {
        const KEEP: f64 = 0.998;
        (self.xx, self.xy) = (self.xx * KEEP + x * x, self.xy * KEEP + x * y);
    }

    fn value(&self) -> f64 {
        (self.xy / self.xx.max(1e-6)).clamp(0.7, 1.4)
    }
}

/// What is remembered of a car from step to step.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Driver {
    /// The nearest point of the way, and whether that is known.
    at: usize,
    known: bool,
    /// Metres to the right of the way it wants to be, to pass another car.
    aside: f64,
    /// How fast that changes (m/s), and whether it has begun where the car stood.
    drift: f64,
    placed: bool,
    /// What it has learned of its car: how fast the course follows a slide and the nose the
    /// steering (sums for a fit through 0, old ones forgotten).
    follow: Fit,
    nose: Fit,
    /// What its course and its nose turned faster than that lately (rad/s, rad/s2).
    more: [f64; 2],
    /// Course, turning and slide at its last step, for that; none after a crash or in the air.
    last: Option<Car>,
    steer: f64,
    throttle: f64,
    /// The race's time at its last step: an earlier one is another race.
    time: f64,
}

static DRIVERS: Mutex<Option<[Driver; 8]>> = Mutex::new(None);

/// What the drivers remember, to go back to it.
pub(super) fn keep() -> [Driver; 8] {
    DRIVERS.lock().unwrap().unwrap_or_default()
}

pub(super) fn put_back(d: &[Driver; 8]) {
    *DRIVERS.lock().unwrap() = Some(*d);
}

pub fn sites() -> Vec<Site> {
    vec![observer("the computer's drivers", DECIDED, &[0x6a, 0x28, 0x8d, 0x81, 0xe8, 0x01, 0, 0], decided)]
}

fn turn(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// A car as the driver sees it: metres, seconds, radians; x and z.
#[derive(Clone, Copy, Debug, Default)]
struct Car {
    pos: [f64; 3],
    vel: [f64; 2],
    speed: f64,
    heading: f64,
    course: f64,
    yaw_rate: f64,
    /// Wheels on the ground, 0-1, and whether it has just hit something.
    ground: f64,
    hit: bool,
}

fn read(at: u32) -> Car {
    let f = |o: u32| f32::from_bits(unsafe { mem::rd32(at + o) }) as f64;
    let vel = [f(VEL) / UNIT, f(VEL + 8) / UNIT];
    let speed = vel[0].hypot(vel[1]);
    let heading = f(HEADING);
    Car { pos: [f(POS), f(POS + 4), f(POS + 8)].map(|v| v / UNIT), vel, speed, heading, course: if speed > 1.0 { f(COURSE) } else { heading }, yaw_rate: f(YAW_RATE), ground: f(GROUND), hit: unsafe { mem::rd32(at + HIT) != 0 } }
}

/// The point of the way nearest to a place; near `from` when the car was there a step ago.
fn nearest(way: &[Point], p: [f64; 3], from: Option<usize>) -> usize {
    let n = way.len();
    let far = |i: usize| {
        let q = way[i].at.map(|v| v as f64 / UNIT);
        (p[0] - q[0]).powi(2) + (p[2] - q[2]).powi(2) + 4.0 * (p[1] - q[1]).powi(2)
    };
    let least = |it: &mut dyn Iterator<Item = usize>| it.map(|i| (far(i), i)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f64::MAX, 0));
    let near = from.map(|f| least(&mut (0..25).map(|k| (f + n + k - 8) % n)));
    match near {
        Some((d, i)) if d < 25.0 * 25.0 => i,
        _ => least(&mut (0..n)).1,
    }
}

/// Where a car is on the way: the point, metres past it, metres to its right.
fn place(way: &[Point], p: [f64; 3], i: usize) -> (f64, f64) {
    let q = &way[i];
    let d = [p[0] - q.at[0] as f64 / UNIT, p[2] - q.at[2] as f64 / UNIT];
    let (s, c) = (q.course as f64).sin_cos();
    (d[0] * s - d[1] * c, d[0] * c + d[1] * s)
}

/// Another car near by, seen along the way: metres it is ahead (its middle from this one's),
/// metres to the right of the way, now and in a moment, and its speed along it.
#[derive(Clone, Copy, Debug)]
struct Near {
    gap: f64,
    right: f64,
    soon: f64,
    speed: f64,
    closing: f64,
}

/// Two cars side by side need this from middle to middle (both may be sliding), and one behind
/// the other this.
const BESIDE: f64 = 3.3;
const BEHIND: f64 = 7.0;

fn near_by(way: &[Point], pace: f64, me: Car, my: usize, past: f64, along: f64, car: &Car, at: usize) -> Option<Near> {
    let n = way.len() as i64;
    let k = (at as i64 - my as i64 + n / 2).rem_euclid(n) - n / 2;
    let (p, right) = place(way, car.pos, at);
    let gap = k as f64 * pace + p - past;
    let (s, c) = (way[at].course as f64).sin_cos();
    let (speed, across) = (car.vel[0] * s - car.vel[1] * c, car.vel[0] * c + car.vel[1] * s);
    let closing = along - speed;
    let sees = 12.0 + closing.max(0.0) * 2.5;
    ((-6.5..sees.min(70.0)).contains(&gap) && (car.pos[1] - me.pos[1]).abs() < 4.0).then_some(Near { gap, right, soon: right + across.clamp(-4.0, 4.0) * 0.4, speed, closing })
}

impl Near {
    /// How much it is in the way of a car at `o`: 1 for one right there or beside, less for one far ahead.
    fn matters(&self) -> f64 {
        if self.gap < BEHIND { 1.0 } else { (1.0 - (self.gap - BEHIND) / (6.0 + self.closing.max(0.0) * 2.5)).clamp(0.1, 1.0) }
    }

    /// The speed not to be run into it: when it is ahead and not passed clearly enough, or beside
    /// and there is no room for both (then the one behind gives way).
    fn limit(&self, right: f64, left: f64, most: f64) -> f64 {
        let apart = (self.right - right).abs().min((self.soon - right).abs());
        let squeezed = self.right + BESIDE > most + 0.8 && self.right - BESIDE < left - 0.8;
        if self.gap > 4.4 && apart < 2.5 {
            self.speed + (self.gap - BEHIND) * 0.9
        } else if self.gap > 0.8 && (squeezed || apart < 2.3) {
            self.speed - 2.0
        } else {
            f64::MAX
        }
    }
}

/// Where to go (metres right of the way) between `left` and `most`, for a car at `right` that
/// was going to `now`: on the way, but clear of the others. Not farther out than it is when it
/// `stays` behind.
fn side(near: &[Near], now: f64, right: f64, left: f64, most: f64, stays: bool) -> f64 {
    let cost = |o: f64| {
        let mut c = 0.12 * o.abs() + 0.10 * (o - now).abs();
        for q in near {
            for r in [q.right, q.soon] {
                c += 1.5 * q.matters() * (BESIDE - (o - r).abs()).max(0.0);
            }
            // (not through a car that is beside)
            if q.gap.abs() < BEHIND && (o - q.right) * (right - q.right) < 0.0 {
                c += 20.0;
            }
        }
        c
    };
    let spots = near.iter().flat_map(|q| [q.right - BESIDE, q.right + BESIDE, q.soon - BESIDE, q.soon + BESIDE]).chain([0.0, now, left, most]);
    let out = if stays { now.abs() } else { f64::MAX };
    spots.map(|o| o.clamp(-out, out).clamp(left, most)).map(|o| (cost(o), o)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| b.1)
}

/// What the driver decides.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pedals {
    steer: f64,
    throttle: f64,
    brake: f64,
}

fn drive(way: &Way, d: &mut Driver, me: Car, others: &[(Car, usize)], pace: f64, dt: f64) -> Pedals {
    let style = way.style;
    let (way, step) = (&way.points[..], way.step as f64);
    let n = way.len();
    let (past, right) = place(way, me.pos, d.at);
    let ahead = |m: f64| &way[(d.at + ((m + past) / step).max(0.0).round() as usize) % n];
    let here = ahead(0.0);
    let along = me.vel[0] * (here.course as f64).sin() - me.vel[1] * (here.course as f64).cos();

    let near: Vec<Near> = others.iter().filter_map(|(car, at)| near_by(way, step, me, d.at, past, along, car, *at)).collect();
    // the road there is for it, also a moment ahead (it takes 16 m to go 1 m aside)
    const RAMP: f64 = 0.06;
    let (mut left, mut most) = (f64::MIN, f64::MAX);
    let mut m = 0.0;
    while m < 30.0 + me.speed * 2.4 {
        let q = ahead(m);
        most = most.min(q.right as f64 + m * RAMP);
        left = left.max(-(q.left as f64) - m * RAMP);
        m += 4.0;
    }
    let (left, most) = if left <= most { (left, most) } else { ((left + most) / 2.0, (left + most) / 2.0) };
    if !d.placed {
        (d.placed, d.aside) = (true, right);
    }
    // the practised speed is for the practised line: beside it the car goes as planned, and it does
    // not leave it to pass where it would have to slow down for that within the next seconds
    let beside = near.iter().any(|q| q.gap < BEHIND);
    let mut stays = !beside && !near.is_empty();
    if stays {
        stays = (0..=(me.speed * 1.8 / 4.0) as usize).any(|k| {
            let q = ahead(4.0 * k as f64);
            (q.safe as f64) < me.speed - 1.0 && q.safe < q.speed
        });
    }
    let want = side(&near, d.aside, right, left, most, stays);
    let limit = near.iter().map(|o| o.limit(right, left, most)).fold(f64::MAX, f64::min);
    // (gently: a wheel yanked over ends in a spin)
    let rate = if near.is_empty() { 1.5 } else { 3.5 };
    let to = ((want - d.aside) * 1.6).clamp(-rate, rate);
    d.drift += (to - d.drift).clamp(-7.0 * dt, 7.0 * dt);
    d.aside += d.drift * dt;
    if d.aside < left || d.aside > most {
        // (back at the pace the road narrows, not in a jump)
        let edge = d.aside.clamp(left, most);
        d.aside += (edge - d.aside).clamp(-5.0 * dt, 5.0 * dt);
        d.drift = if edge > d.aside { d.drift.max(0.0) } else { d.drift.min(0.0) };
    }

    // the steering: back to the way (plus what it goes aside), and along with the bends to come
    let off = right - d.aside;
    let slide = turn(me.heading - me.course);
    if let Some(l) = d.last
        && me.ground == 1.0
        && !me.hit
        && l.speed > 12.0
        && (me.speed - l.speed).abs() < 1.0
    {
        let was = turn(l.heading - l.course);
        if was.abs() < 0.7 && d.throttle > 0.3 {
            d.follow.add(FOLLOW * was.sin(), turn(me.course - l.course) / dt);
            let n = nose(l.speed);
            let nose = (me.yaw_rate - l.yaw_rate) / dt + n.slide * was.sin() + n.rest * l.yaw_rate;
            d.nose.add(n.steer * d.steer, nose);
            let more = [turn(me.course - l.course) / dt - d.follow.value() * FOLLOW * was.sin(), nose - d.nose.value() * n.steer * d.steer];
            for (m, now) in d.more.iter_mut().zip(more) {
                *m = (*m + (now.clamp(-1.0, 1.0) - *m) * dt / 0.4).clamp(-0.25, 0.25);
            }
        }
    }
    let (follow, answer) = (d.follow.value(), d.nose.value());
    let g = &gains(style.calm)[(me.speed.round() as usize).clamp(SLOWEST, FASTEST) - SLOWEST];
    let state = [off.clamp(-4.0, 4.0), turn(me.course - here.course as f64) - d.drift / me.speed.max(8.0), slide * follow, me.yaw_rate * follow];
    let mut steer = -(0..4).map(|i| g.back[i] * state[i]).sum::<f64>();
    let ease = pace * follow.min(1.0);
    let off_line = ((d.aside.abs() - 0.5) / 1.5).clamp(0.0, 1.0);
    // (one who holds back does so on the straights too, where the way's speed is more than the car has)
    let straight = 48.0 + (pace - 0.95).max(0.0) * 600.0;
    let speed_at = |q: &Point| (q.speed as f64 + (q.speed.min(q.safe) - q.speed) as f64 * off_line).min(straight);
    let (mut m, mut v) = (0.0, me.speed);
    for ahead_of in &g.bends {
        // (it will have braked for the bend by then)
        let q = ahead(m);
        v += (speed_at(q) * ease - v).clamp(-9.0 * TICK, 4.0 * TICK);
        m += v * TICK;
        steer += ahead_of * (v * q.bend as f64 / (1.0 - d.aside * q.bend as f64).max(0.5) - d.more[0]);
    }
    let n = nose(me.speed);
    steer = (steer / follow - d.more[1] / n.steer) / answer;
    // but no slide grows wider than one that still turns the car: the steering that has it stop there
    let widens = me.yaw_rate - follow * FOLLOW * slide.sin();
    let hold = |side: f64| ((((side * style.widest as f64 - slide) / 0.40 - widens) / 0.20) + n.slide * slide.sin() + n.rest * me.yaw_rate) / (n.steer * answer);
    steer = steer.max(hold(-1.0)).min(hold(1.0));

    // speed: the way's a moment ahead, less for one who holds back, and less when the car is
    // farther out or slides more than planned
    let plan = ahead(me.speed * style.ahead as f64);
    let wide = slide.abs();
    let mut target = speed_at(plan) * ease;
    if wide > (style.widest + 0.1) as f64 {
        target = target.min(me.speed * 0.9);
    }
    // beside the way a bend is another one, and there is a way back to go
    if plan.speed < 40.0 {
        target *= 1.0 - (style.beside as f64 * (right.abs() - 1.0)).clamp(0.0, 0.25);
    }
    target = target.min(limit).max(5.0);
    let over = me.speed - target;
    let (mut throttle, mut brake) = if over < 0.0 { (1.0, 0.0) } else if over < 0.8 { (0.55, 0.0) } else { (0.0, ((over - 0.8) / 4.0).clamp(0.0, 1.0)) };
    // sliding, a car turns a third faster with the throttle open than without, and by far the
    // worst while braking; the slide itself slows it
    if wide > 0.25 {
        if over < style.open as f64 && limit == f64::MAX {
            (throttle, brake) = (1.0, 0.0);
        }
        brake *= (1.0 - (wide - style.fade[0] as f64) / style.fade[1] as f64).clamp(0.0, 1.0);
    }

    // from standing, and out of a wall: to the way ahead, whatever the nose does
    // (slowly while it still points elsewhere: it turns on the spot, but runs far while turning)
    let q = ahead(12.0);
    let to = [q.at[0] as f64 / UNIT - me.pos[0], q.at[2] as f64 / UNIT - me.pos[2]];
    let round = turn(to[0].atan2(-to[1]) - me.heading);
    if me.speed < 6.0 || me.speed < 14.0 && round.abs() > 0.6 {
        steer = 2.0 * round - 0.5 * me.yaw_rate;
        let most = if round.abs() > 1.0 { 4.0 } else if round.abs() > 0.5 { 7.0 } else { 14.0 };
        (throttle, brake) = if me.speed < most { (1.0, 0.0) } else { (0.0, 0.3) };
    }
    Pedals { steer, throttle, brake }
}

/// The way of the car whose record is at `at`: the lap practised with it (then `true`), or the plan.
fn way_of(m: &Machine, at: u32) -> Option<(Arc<Way>, bool)> {
    let rd = |a: u32| unsafe { mem::rd32(m.img.link(a)) };
    let number = at.wrapping_sub(m.img.link(CARS)) / CAR_SIZE;
    if number >= 8 {
        return None;
    }
    let car = rd(RACE_MODEL + RACE_RECORD * number);
    let set_up = u32::from(rd(RACE_TYRES + RACE_RECORD * number) == 4);
    let ways = super::ways(m)?;
    ways.taught(car, set_up).map(|w| (w, true)).or_else(|| Some((ways.plan.clone()?, false)))
}

/// How fast a car goes along its way, as a share of the way's speeds. The game says how much each
/// holds back: more on the easier levels, for the slower of the six, and when it is ahead of the
/// player. On the hardest level that is next to nothing with a practised lap, however far behind the
/// player is.
fn pace(taught: bool, difficulty: u32, hold_back: f64) -> f64 {
    let h = hold_back.clamp(0.0, 8.0);
    match (taught, difficulty) {
        (false, _) => 1.06 - 0.04 * h,
        (_, 0) => 1.0 - 0.01 * h.min(1.0),
        (_, 1) => 0.82 - 0.015 * h,
        _ => 0.72 - 0.02 * h,
    }
}

fn decided(m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    if let Some(p) = super::practice::at_work() {
        at_the_wheel(m, f, &p.way, true, Some(p));
    } else if let Some((way, taught)) = way_of(m, f.ecx)
        && way.points.len() > 2
    {
        at_the_wheel(m, f, &way, taught, None);
    }
    HookResult::Resume(tramp)
}

fn at_the_wheel(m: &Machine, f: &HookFrame, way: &Way, taught: bool, practice: Option<&super::practice::Work>) {
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let g = |a: u32| rd(m.img.link(a));
    let (cars, count) = (m.img.link(CARS), g(COUNT).min(8));
    let number = f.ecx.wrapping_sub(cars) / CAR_SIZE;
    if number >= count || f.ecx != cars + number * CAR_SIZE {
        return;
    }
    let mut all = DRIVERS.lock().unwrap();
    let all = all.get_or_insert_default();
    if g(RACE_STATE) & RACING == 0 {
        // before the start: nothing is known of any car yet
        *all = Default::default();
        return;
    }
    let float = |a: u32| f32::from_bits(rd(a)) as f64;
    let (dt, time) = (f32::from_bits(g(STEP)) as f64, f32::from_bits(g(TIME)) as f64);
    let mut others = Vec::with_capacity(8);
    let me = read(f.ecx);
    for k in 0..count {
        if practice.is_some() && k != number {
            continue;
        }
        let car = if k == number { me } else { read(cars + k * CAR_SIZE) };
        let d = &mut all[k as usize];
        if time < d.time {
            *d = Driver::default();
        }
        // (the others' places are looked up too: people's cars have no driver of their own)
        d.at = nearest(&way.points, car.pos, d.known.then_some(d.at));
        (d.known, d.time) = (true, time);
        if k != number {
            others.push((car, d.at));
        }
    }
    let d = &mut all[number as usize];
    let pace = if practice.is_some() { 1.0 } else { pace(taught, g(DIFFICULTY), float(f.ecx + HOLD_BACK)) };
    let mut p = drive(way, d, me, &others, pace, dt);
    if let Some(w) = practice {
        p.steer += w.unrest(time);
    }
    let lock = float(f.ecx + LOCK).abs();
    (d.last, d.steer, d.throttle) = (Some(me), p.steer.clamp(-lock, lock), p.throttle);
    let put = |a: u32, v: f64| unsafe { mem::wr32(a, (v as f32).to_bits()) };
    put(f.ecx + STEER, p.steer.clamp(-lock, lock));
    put(f.ecx + THROTTLE, p.throttle);
    // (in the air the game holds the brake as it was)
    if float(f.ecx + GROUND) != 0.0 {
        put(f.guest_esp() + BRAKE, p.brake);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_track::border::Coverage;
    use sr_track::geom::Poly;

    /// A flat road, 2 x 11 m wide, round a rectangle with corners of 45 m radius: 780 m.
    fn ring() -> Way {
        let mut line = Vec::new();
        for (cx, cz, from) in [(36_000.0, 18_000.0, 0.0), (-36_000.0, 18_000.0, 90.0), (-36_000.0, -18_000.0, 180.0), (36_000.0, -18_000.0, 270.0f64)] {
            for k in 0..=15 {
                let t = (from + k as f64 * 6.0).to_radians();
                line.push([cx + 13_500.0 * t.cos(), cz + 13_500.0 * t.sin()]);
            }
        }
        let line = sr_track::derive::resample(&line, 500.0);
        let n = line.len();
        let side = |i: usize, s: f64| {
            let (p, q) = (line[(i + n - 1) % n], line[(i + 1) % n]);
            let l = (q[0] - p[0]).hypot(q[1] - p[1]);
            [line[i % n][0] - (q[1] - p[1]) / l * s, 0.0, line[i % n][1] + (q[0] - p[0]) / l * s]
        };
        let road: Vec<Poly> = (0..n).map(|i| Poly { p: vec![side(i, -3300.0), side(i, 3300.0), side((i + 1) % n, 3300.0), side((i + 1) % n, -3300.0)], uv: vec![[0.0; 2]; 4], mat: 0 }).collect();
        sr_track::drive::plan(&line, &Coverage::new(&road)).unwrap()
    }

    /// A car as measured, one that steers `answer` times as well.
    struct Sim {
        car: Car,
        driver: Driver,
        answer: f64,
    }

    impl Sim {
        fn new(way: &Way, at: usize, aside: f64, turned: f64, speed: f64) -> Sim {
            let q = &way.points[at];
            let (s, c) = (q.course as f64).sin_cos();
            let heading = q.course as f64 + turned;
            let pos = [q.at[0] as f64 / UNIT + c * aside, q.at[1] as f64 / UNIT, q.at[2] as f64 / UNIT + s * aside];
            Sim { car: Car { pos, speed, heading, course: heading, ground: 1.0, ..Default::default() }, driver: Driver::default(), answer: 1.0 }
        }

        /// A step of the race; where it is then: metres right of the way and past its room.
        fn step(&mut self, way: &Way, others: &[(Car, usize)]) -> (f64, f64) {
            let (d, c) = (&mut self.driver, &mut self.car);
            d.at = nearest(&way.points, c.pos, d.known.then_some(d.at));
            d.known = true;
            let p = drive(way, d, *c, others, 1.0, TICK);
            let steer = p.steer.clamp(-0.9, 0.9);
            (d.last, d.steer, d.throttle) = (Some(*c), steer, p.throttle);
            let n = nose(c.speed);
            let slide = turn(c.heading - c.course).sin();
            let grip = if p.throttle > 0.3 { 1.0 } else { 0.8 };
            c.course += TICK * FOLLOW * grip * slide;
            c.heading += TICK * c.yaw_rate;
            c.yaw_rate += TICK * (n.steer * self.answer * steer - n.slide * slide - n.rest * c.yaw_rate);
            c.speed = (c.speed + TICK * (p.throttle * 6.0 * (1.0 - c.speed / 50.0) - 10.0 * p.brake - 6.0 * (slide.abs() - 0.4).max(0.0))).max(0.0);
            c.vel = [c.speed * c.course.sin(), -c.speed * c.course.cos()];
            c.pos = [c.pos[0] + TICK * c.vel[0], c.pos[1], c.pos[2] + TICK * c.vel[1]];
            let (_, right) = place(&way.points, c.pos, d.at);
            let q = &way.points[d.at];
            (right, (right - q.right as f64).max(-(q.left as f64) - right))
        }
    }

    #[test]
    fn a_car_keeps_to_the_way() {
        let way = ring();
        for answer in [0.8, 1.0, 1.25] {
            let mut car = Sim { answer, ..Sim::new(&way, 0, 3.0, 0.0, 0.0) };
            let (mut worst, mut metres) = (f64::MIN, 0.0);
            for k in 0..3000 {
                let (_, past) = car.step(&way, &[]);
                metres += car.car.speed * TICK;
                if k > 300 {
                    worst = worst.max(past);
                }
            }
            // (the wall is 3.8 m past the room)
            assert!(worst < 1.6, "{answer}: {worst}");
            assert!(metres > 99.0 * 24.0, "{answer}: {metres}");
        }
    }

    #[test]
    fn the_easier_the_slower() {
        // (the values the game holds back by: its skill table 1314b8, a row for each difficulty)
        let table = [[0.0, 0.0, 0.0, 0.2, 0.5, 0.8, 1.3], [0.7, 0.9, 1.1, 1.4, 1.8, 2.8, 4.0], [1.8, 2.0, 2.2, 2.4, 4.1, 5.6, 7.5]];
        let p = |level: usize, k: usize| pace(true, level as u32, table[level][k]);
        assert!(p(0, 0) == 1.0 && p(0, 6) > 0.97);
        for k in 0..7 {
            assert!(p(0, k) > p(1, k) + 0.02 && p(1, k) > p(2, k) + 0.02 && p(2, k) > 0.5, "{k}");
        }
    }

    #[test]
    fn it_turns_round_and_passes() {
        let way = ring();
        // thrown across the road, nose to the wall or backwards: on its way within seconds
        for turned in [1.6, -1.6, 3.0] {
            let mut car = Sim::new(&way, 20, 0.0, turned, 3.0);
            let worst = (0..500).map(|_| car.step(&way, &[]).1).fold(f64::MIN, f64::max);
            assert!(car.car.speed > 15.0 && turn(car.car.course - way.points[car.driver.at].course as f64).abs() < 0.5, "{turned}: {:?}", car.car);
            // (there is no wall here to stop it)
            assert!(worst < 10.0, "{turned}: {worst}");
        }
        // one that stands on the way is passed with room, without stopping
        let mut car = Sim::new(&way, 0, 0.0, 0.0, 30.0);
        let there = Sim::new(&way, 60, 0.0, 0.0, 0.0).car;
        let (mut close, mut slow) = (f64::MAX, f64::MAX);
        for _ in 0..250 {
            car.step(&way, &[(there, 60)]);
            close = close.min((car.car.pos[0] - there.pos[0]).hypot(car.car.pos[2] - there.pos[2]));
            slow = slow.min(car.car.speed);
        }
        assert!(close > 2.4 && slow > 12.0, "{close} {slow}");
    }
}
