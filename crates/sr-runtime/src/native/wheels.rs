//! The wheels on the road, on Rally Japan only (`crate::japan`).
//!
//! The 1997 game draws each wheel at its rest height less the suspension's travel (wheel
//! record +3Ch, +48h; `26734`), and works the travel out from where the body holds the wheel
//! over the ground (`2c004`, `2ae44`). There pitch and roll have the wrong sign: going
//! downhill the front wheels are drawn some 10 cm in the road and the rear ones 10 cm above
//! it; uphill it is the other way round; on the flat all four stand 6 to 7 cm over it. The
//! original tracks have it on 30 to 50 % of a lap; Rally Japan shows it more, with 780 m of
//! descent in one piece. The body itself stands right.
//!
//! So there a wheel is drawn on the ground under it, as far as its travel
//! reaches: in the air it hangs at its stop, as in the game. A replay draws the car between two
//! steps: there each step's travel is worked out where the car was at that step, and the wheel is
//! drawn between the two. The ground is the line between
//! the two contact heights of that side (+44h), the wheel's rest is its model's own place on
//! the body, where it touches the ground the body stands on. Only the drawing state copied
//! from the game is changed: not its memory, the physics, the vibration or the Glide path.
//! The original tracks and the menus stay as they were.

use super::dynamics::InstState;
use super::transforms::{Affine, rotation};
use crate::Machine;
use crate::mem;

/// The race's car count, the car records, the scene table (`crate::conditions`).
const CAR_COUNT: u32 = 0x1435bc;
const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
const SCENE: u32 = 0x12f860;
/// In a car record: its scene table entry, the distance between its axles, the wheels'
/// records (front left, rear left, front right, rear right).
const CAR_ENTRY: u32 = 0xbf0;
const CAR_AXLES: u32 = 0x4d0;
const WHEELS: u32 = 0x574;
const WHEEL_SIZE: u32 = 0x70;
/// The state the car was drawn from (`26734`): its own at +4D8h, or a copy placed between the
/// step before (+734h) and its own (replays, the ghost car), with its own wheels.
const DRAWN: u32 = 0x990;
const STATE: u32 = 0x4d8;
const BEFORE: u32 = 0x734;
/// In a state: the place (whole numbers), the angles (floats, radians: heading +10h), the
/// wheels' records.
const ANGLES: u32 = 0xc;
const STATE_WHEELS: u32 = WHEELS - STATE;

/// A wheel as the last step left it, in the body's units.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wheel {
    /// Its place on the body, at rest (+38h).
    rest: [f64; 3],
    /// The ground at its contact point (+44h): under the axle, at the side of the car.
    ground: f64,
    /// How far it is drawn below its rest (+48h; negative: above it).
    travel: f64,
    /// How far down it can hang (+20h, the one float here: by the car's set-up, 5 units a step).
    stop: f64,
    /// The parts of the model that are drawn with it (+50h, +58h).
    parts: [u32; 2],
}

impl Wheel {
    /// From its record at `w`.
    fn read(w: u32) -> Wheel {
        let rd = |o: u32| unsafe { mem::rd32(w + o) };
        let i = |o: u32| rd(o) as i32 as f64;
        Wheel {
            rest: [i(0x38), i(0x3c), i(0x40)],
            ground: i(0x44),
            travel: i(0x48),
            stop: f32::from_bits(rd(0x20)) as f64,
            parts: [rd(0x50), rd(0x58)],
        }
    }
}

/// A car at one simulation step.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    pos: [f64; 3],
    /// In the instances' units (2048 a turn).
    angles: [f64; 3],
    /// With the contact heights of that step.
    wheels: [Wheel; 4],
}

impl Pose {
    /// From the state at `at`.
    fn read(at: u32) -> Pose {
        let rd = |o: u32| unsafe { mem::rd32(at + o) };
        let angle = |k: u32| f32::from_bits(rd(ANGLES + 4 * k)) as f64 * 1024.0 / std::f64::consts::PI;
        Pose {
            pos: [0, 4, 8].map(|o| rd(o) as i32 as f64),
            angles: [angle(0), angle(1), angle(2)],
            wheels: std::array::from_fn(|k| Wheel::read(at + STATE_WHEELS + WHEEL_SIZE * k as u32)),
        }
    }

    /// How far each wheel hangs below its rest to stand on the ground there; `None`: the car
    /// lies on its side or roof.
    fn travels(&self, half: f64) -> Option<[f64; 4]> {
        let body = Affine::new(rotation(self.angles), self.pos);
        let up = body.apply([0.0, 1.0, 0.0])[1] - self.pos[1];
        if half <= 0.0 || up < 0.2 {
            return None;
        }
        Some(std::array::from_fn(|k| {
            let w = &self.wheels[k];
            let (front, rear) = (self.wheels[k & 2].ground, self.wheels[k | 1].ground);
            let [x, _, z] = w.rest;
            let ground = front + (rear - front) * (z + half) / (2.0 * half);
            let room = (body.apply([x, 0.0, z])[1] - ground) / up;
            room.clamp(-UP, w.stop.max(0.0))
        }))
    }
}

/// The wheels of one car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    /// Its instance in the scene.
    inst: u32,
    /// Half the distance between the axles: the contact points lie there.
    half: f64,
    /// As it is drawn.
    wheels: [Wheel; 4],
    /// Drawn between two steps (a replay): those two.
    between: Option<[Pose; 2]>,
}

/// How far the drawn place `p` is on the way from `a` to `b`.
fn on_the_way(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> f64 {
    let dot = |u: [f64; 3], v: [f64; 3]| (0..3).map(|k| u[k] * v[k]).sum::<f64>();
    let (way, done) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| p[k] - a[k]));
    let l = dot(way, way);
    if l < 1.0 { 1.0 } else { (dot(way, done) / l).clamp(0.0, 1.0) }
}

/// The race's cars; none unless the race is on Rally Japan.
pub fn cars(m: &Machine, race: bool) -> Vec<Car> {
    if !race || !crate::japan::on() {
        return Vec::new();
    }
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let l = |a: u32| m.img.link(a);
    (0..rd(l(CAR_COUNT)).min(6))
        .filter_map(|n| {
            let rec = l(CARS) + n * CAR_SIZE;
            let entry = rd(rec + CAR_ENTRY);
            let drawn = rd(rec + DRAWN);
            if entry >= 250 || !mem::readable(drawn, STATE_WHEELS + 4 * WHEEL_SIZE) {
                return None;
            }
            Some(Car {
                inst: rd(l(SCENE) + 28 * entry + 0xc),
                half: rd(rec + CAR_AXLES) as i32 as f64 / 2.0,
                wheels: Pose::read(drawn).wheels,
                between: (drawn != rec + STATE).then(|| [Pose::read(rec + BEFORE), Pose::read(rec + STATE)]),
            })
        })
        .collect()
}

/// `SR_WHEEL_LOG=1` (diagnostics): every car's wheels at every step, on every track: whether it is
/// drawn from its own state, and for each wheel the game's travel, the one drawn, its stop, how high
/// the tyre's lowest point is over the contact heights' line and over the ground as it is drawn.
pub fn log_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("SR_WHEEL_LOG").is_ok_and(|v| v.trim() == "1"))
}

pub fn log<'a>(m: &Machine, frame: u64, insts: impl Fn(u32) -> Option<&'a InstState>, ground: impl Fn([f64; 3]) -> Option<f64>) {
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let l = |a: u32| m.img.link(a);
    for n in 0..rd(l(CAR_COUNT)).min(6) {
        let rec = l(CARS) + n * CAR_SIZE;
        let entry = rd(rec + CAR_ENTRY);
        if entry >= 250 {
            continue;
        }
        let inst = rd(l(SCENE) + 28 * entry + 0xc);
        let Some(s) = insts(inst) else { continue };
        let body = Affine::new(rotation(s.angles), s.pos);
        let own = rd(rec + DRAWN) == rec + STATE;
        let ws: [Wheel; 4] = std::array::from_fn(|k| Wheel::read(rec + WHEELS + WHEEL_SIZE * k as u32));
        let half = rd(rec + CAR_AXLES) as i32 as f64 / 2.0;
        let mut out = String::new();
        for (k, w) in ws.iter().enumerate() {
            let Some((_, at)) = s.parts.get(w.parts[0] as usize) else { continue };
            let foot = body.apply([at[0], at[1] - w.rest[1], at[2]]);
            let (front, rear) = (ws[k & 2].ground, ws[k | 1].ground);
            let line = front + (rear - front) * (w.rest[2] + half) / (2.0 * half);
            let drawn = ground([foot[0], foot[1] + 100.0, foot[2]]).map_or(f64::NAN, |g| foot[1] - g);
            out += &format!(" | {:.0} {:.0} {:.0} {:.1} {:.1}", w.travel, w.rest[1] - at[1], w.stop, foot[1] - line, drawn);
        }
        crate::info!("wheel log {frame} car {n} model {} own {} angles {:.0} {:.0} {:.0} pos {:.0} {:.0} {:.0}{out}", s.model, own as u8, s.angles[0], s.angles[1], s.angles[2], s.pos[0], s.pos[1], s.pos[2]);
    }
}

/// The most a wheel moves up into the body (twice the game's own travel, so that it stays out
/// of a bump).
const UP: f64 = 60.0;

/// Puts the wheels of `s` on the road, if it is one of `cars`.
pub fn on_the_road(cars: &[Car], s: &mut InstState) {
    let Some(car) = cars.iter().find(|c| c.inst == s.addr) else { return };
    // as the game has it if it lies on its side or roof
    let travels = match &car.between {
        None => Pose { pos: s.pos, angles: s.angles, wheels: car.wheels }.travels(car.half),
        // each step's contact heights belong to the car's place at that step
        Some([a, b]) => a.travels(car.half).zip(b.travels(car.half)).map(|(ta, tb)| {
            let t = on_the_way(a.pos, b.pos, s.pos);
            std::array::from_fn(|k| ta[k] + (tb[k] - ta[k]) * t)
        }),
    };
    let Some(travels) = travels else { return };
    for (w, travel) in car.wheels.iter().zip(travels) {
        let y = w.rest[1];
        for p in w.parts {
            // only what is drawn where these records say
            if let Some((_, at)) = s.parts.get_mut(p as usize).filter(|(_, at)| at[1] == y - w.travel) {
                at[1] = y - travel;
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| crate::info!("wheels: drawn on the road under them (a new track; the game's own travel there {:.0}, now {travel:.0})", w.travel));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: [[f64; 3]; 4] = [[230.0, 109.0, -403.0], [230.0, 109.0, 437.0], [-232.0, 109.0, -403.0], [-232.0, 109.0, 437.0]];

    /// A car whose body stands `over` units above a plane of its own tilt, with these travels:
    /// its record, and the instance as the game draws it (part 0 the body, 1-4 the wheels, 5-8
    /// their hubs).
    fn car(angles: [f64; 3], over: f64, travel: [f64; 4]) -> (Car, InstState) {
        let half = 420.0;
        let pos = [1000.0, 50.0, -7000.0];
        let body = Affine::new(rotation(angles), pos);
        let wheels = std::array::from_fn(|k| {
            let contact = [REST[k][0].signum() * 231.0, 0.0, if k & 1 == 0 { -half } else { half }];
            let k32 = k as u32;
            Wheel { rest: REST[k], ground: body.apply(contact)[1] - over, travel: travel[k], stop: 30.0, parts: [1 + k32, 5 + k32] }
        });
        let mut parts = vec![([0.0; 3], [0.0; 3])];
        for _ in 0..2 {
            parts.extend((0..4).map(|k| ([0.0; 3], [REST[k][0], REST[k][1] - travel[k], REST[k][2]])));
        }
        let s = InstState { addr: 0x5000, model: 3, flags: 0, pos, angles, anim: -1, parts, wheel: Vec::new(), acc: [0.0; 3], env: 0, surface: None };
        (Car { inst: 0x5000, half, wheels, between: None }, s)
    }

    fn heights(s: &InstState) -> Vec<f64> {
        s.parts[1..].iter().map(|(_, at)| at[1]).collect()
    }

    #[test]
    fn a_wheels_record() {
        // as the game keeps it: whole numbers, but the stop is a float
        let mut rec = [0u32; 0x70 / 4];
        for (at, v) in [(0x20, 30f32.to_bits()), (0x38, -232i32 as u32), (0x3c, 109), (0x40, -403i32 as u32), (0x44, -1500i32 as u32), (0x48, -18i32 as u32), (0x50, 7), (0x58, 6)] {
            rec[at / 4] = v;
        }
        let w = Wheel::read(rec.as_ptr() as usize as u32);
        assert_eq!(w, Wheel { rest: [-232.0, 109.0, -403.0], ground: -1500.0, travel: -18.0, stop: 30.0, parts: [7, 6] });
    }

    #[test]
    fn the_wheels_stand_on_the_road() {
        // 1997's travel going downhill: the front wheels at their lowest stop, the rear ones
        // at their highest; uphill the other way round (15 % is 48 angle units); on the flat
        // and leaning: all of them a little high
        for (angles, travel) in [
            ([-48.0, 700.0, 0.0], [30.0, -30.0, 30.0, -30.0]),
            ([48.0, 700.0, 0.0], [-30.0, 30.0, -30.0, 30.0]),
            ([0.0, 100.0, 0.0], [-20.0; 4]),
            ([10.0, 1500.0, 30.0], [-20.0, 30.0, 12.0, -30.0]),
        ] {
            let (c, mut s) = car(angles, 0.0, travel);
            let body = Affine::new(rotation(angles), s.pos);
            on_the_road(&[c], &mut s);
            for (k, (_, at)) in s.parts[1..].iter().enumerate() {
                assert!((at[1] - 109.0).abs() < 0.5, "{angles:?} wheel {k}: {at:?}");
                // the tyre's lowest point (its radius is its rest height) on the body's base
                let foot = body.apply([at[0], at[1] - 109.0, at[2]])[1] - body.apply([at[0], 0.0, at[2]])[1];
                assert!(foot.abs() < 0.5, "{angles:?} wheel {k}: {foot}");
            }
            assert_eq!(s.parts[0], ([0.0; 3], [0.0; 3]));
        }
    }

    #[test]
    fn a_replays_wheels_stand_on_the_road_too() {
        // drawn between two steps: over the top of a hill, 300 units a step
        let travel = [12.0, -30.0, 7.0, 30.0];
        let (up, down) = ([30.0, 500.0, 0.0], [-20.0, 500.0, 4.0]);
        let pose = |angles: [f64; 3], pos: [f64; 3]| {
            let (mut c, _) = car(angles, 0.0, travel);
            // the same car, elsewhere: its contact heights go with it
            c.wheels.iter_mut().for_each(|w| w.ground += pos[1] - 50.0);
            Pose { pos, angles, wheels: c.wheels }
        };
        let (a, b) = (pose(up, [0.0, 100.0, 0.0]), pose(down, [0.0, 140.0, -300.0]));
        for t in [0.0, 0.3, 1.0] {
            let (c, mut s) = car([5.0, 500.0, 2.0], 0.0, travel);
            s.pos = [0, 1, 2].map(|k| a.pos[k] + (b.pos[k] - a.pos[k]) * t);
            on_the_road(&[Car { between: Some([a, b]), ..c }], &mut s);
            assert!(heights(&s).iter().all(|y| (y - 109.0).abs() < 0.5), "{t}: {:?}", heights(&s));
        }
        // standing still
        assert_eq!(on_the_way(a.pos, a.pos, a.pos), 1.0);
        assert_eq!(on_the_way([0.0; 3], [0.0, 0.0, -300.0], [5.0, 0.0, -75.0]), 0.25);
    }

    #[test]
    fn the_travel_has_its_ends() {
        // in the air they hang at their stop, as the game has them; a little over the road
        // they reach it; a body deep in the ground lifts them no further than UP
        for (over, want) in [(200.0, 79.0), (31.0, 79.0), (12.0, 97.0), (-20.0, 129.0), (-500.0, 169.0)] {
            let (c, mut s) = car([0.0, 0.0, 0.0], over, [30.0; 4]);
            on_the_road(&[c], &mut s);
            assert!(heights(&s).iter().all(|y| (y - want).abs() < 0.01), "{over}: {:?}", heights(&s));
        }
    }

    #[test]
    fn only_the_car_itself_and_only_its_wheels() {
        let (c, s) = car([-48.0, 0.0, 0.0], 0.0, [30.0; 4]);
        // another instance, no cars (an original track, the menus)
        for cars in [vec![Car { inst: 0x6000, ..c }], vec![]] {
            let mut t = s.clone();
            on_the_road(&cars, &mut t);
            assert_eq!(s, t);
        }
        // a part that is not drawn where the record says, or that the model does not have
        let mut t = s.clone();
        t.parts[1].1[1] = 12.0;
        t.parts.truncate(5);
        on_the_road(&[c], &mut t);
        assert_eq!(t.parts[1].1[1], 12.0);
        assert!(t.parts[3].1[1] > 100.0 && t.parts.len() == 5);
        // on its roof
        let (c, s) = car([1024.0, 0.0, 0.0], 0.0, [30.0; 4]);
        let mut t = s.clone();
        on_the_road(&[c], &mut t);
        assert_eq!(s, t);
    }
}
