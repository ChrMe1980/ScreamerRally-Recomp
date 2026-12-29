//! Writers of the track's data files (`DATA\MAPn.DAT` entries): the splines (`.SPL`, the
//! "GAMESPLINE" files: the AI line `MAPnOPP`, docs/re/strt3fx.md "Splines",
//! docs/re/track/data.md) and the track's text data (`MAPnDAT.DTR`: obstacles, animations,
//! track data, road kinds; docs/re/rumble.md "Road kinds").

/// A closed GAMESPLINE in the ground plane (game units). The game's curve is the uniform
/// quadratic B-spline of the handles A0 B0 A1 B1 ... (docs/re/track/data.md, "The curve"):
/// it passes through each node's point P = (A + B) / 2 along B - A, and through (B_i +
/// A_i+1) / 2.
#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    /// (point P, handle A on the previous node's side, handle B on the next node's side), in
    /// the direction of travel.
    pub nodes: Vec<([i32; 2], [i32; 2], [i32; 2])>,
    /// Node +0Ch per node: the AI line's speed cap (percent), a pace note's arrow code.
    pub values: Vec<i32>,
}

/// Node size in the file and in memory.
const NODE: usize = 0x38;

/// The `.SPL` file: node count, 0, then the nodes (+0 1, +4 / +8 P, +0Ch value, +10h the next
/// node's index, the last 0, +14h / +18h handle A, +20h / +24h handle B; the distance +34h is
/// measured by the loader).
pub fn spl(s: &Spline) -> Vec<u8> {
    let n = s.nodes.len();
    let mut b = vec![0u8; 8 + NODE * n];
    b[0..4].copy_from_slice(&(n as u32).to_le_bytes());
    for (i, (p, a, h)) in s.nodes.iter().enumerate() {
        let o = 8 + NODE * i;
        let mut put = |off: usize, v: i32| b[o + off..o + off + 4].copy_from_slice(&v.to_le_bytes());
        put(0x00, 1);
        put(0x04, p[0]);
        put(0x08, p[1]);
        put(0x0c, s.values.get(i).copied().unwrap_or(0));
        put(0x10, if i + 1 == n { 0 } else { i as i32 + 1 });
        put(0x14, a[0]);
        put(0x18, a[1]);
        put(0x20, h[0]);
        put(0x24, h[1]);
    }
    b
}

/// The game's curve at half `h` (0, 1) of node i's span, t in 0..1 (`216e0`, `4f18c`).
fn curve_at(c: &[([f64; 2], [f64; 2], [f64; 2])], i: usize, half: usize, t: f64) -> [f64; 2] {
    let n = c.len();
    let (a0, b0, a1, b1) = (c[i].1, c[i].2, c[(i + 1) % n].1, c[(i + 1) % n].2);
    let (p0, p1, p2) = if half == 0 { (a0, b0, a1) } else { (b0, a1, b1) };
    let (w0, w1, w2) = ((1.0 - t) * (1.0 - t) / 2.0, 0.5 + t - t * t, t * t / 2.0);
    [w0 * p0[0] + w1 * p1[0] + w2 * p2[0], w0 * p0[1] + w1 * p1[1] + w2 * p2[1]]
}

/// Handles for points P: along the tangent (P_i+1 - P_i-1), a quarter of the mean spacing
/// each side (the CD's proportions).
fn handles(p: &[[f64; 2]]) -> Vec<([f64; 2], [f64; 2], [f64; 2])> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (prev, next) = (p[(i + n - 1) % n], p[(i + 1) % n]);
            let d = [next[0] - prev[0], next[1] - prev[1]];
            let l = d[0].hypot(d[1]).max(1e-9);
            let spacing = (dist(prev, p[i]) + dist(p[i], next)) / 2.0;
            let h = [d[0] / l * spacing / 4.0, d[1] / l * spacing / 4.0];
            (p[i], [p[i][0] - h[0], p[i][1] - h[1]], [p[i][0] + h[0], p[i][1] + h[1]])
        })
        .collect()
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Fit the game's curve to a closed polyline (game units, x z): nodes about `spacing` apart
/// along it, more where the curve strays more than `tolerance` from the line. Node 0 is the
/// polyline's point 0 (the start line).
pub fn fit_closed(points: &[[f64; 2]], spacing: f64, tolerance: f64) -> Spline {
    let n = points.len();
    if n < 3 {
        return Spline { nodes: Vec::new(), values: Vec::new() };
    }
    let mut cum = vec![0.0; n + 1];
    for i in 0..n {
        cum[i + 1] = cum[i] + dist(points[i], points[(i + 1) % n]);
    }
    let total = cum[n];
    let at = |s: f64| -> [f64; 2] {
        let s = s.rem_euclid(total);
        let i = cum.partition_point(|&c| c <= s).saturating_sub(1).min(n - 1);
        let t = if cum[i + 1] > cum[i] { (s - cum[i]) / (cum[i + 1] - cum[i]) } else { 0.0 };
        let (a, b) = (points[i], points[(i + 1) % n]);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    // the polyline's nearest distance to a point, near an arc length
    let off_line = |q: [f64; 2], s_mid: f64, reach: f64| -> f64 {
        let steps = 24;
        (0..=steps).map(|k| dist(q, at(s_mid - reach + 2.0 * reach * k as f64 / steps as f64))).fold(f64::MAX, f64::min)
    };
    let count = ((total / spacing).round() as usize).max(6);
    let mut stations: Vec<f64> = (0..count).map(|i| total * i as f64 / count as f64).collect();
    for _ in 0..6 {
        let c = handles(&stations.iter().map(|&s| at(s)).collect::<Vec<_>>());
        let mut next = Vec::with_capacity(stations.len() * 2);
        let mut changed = false;
        for i in 0..stations.len() {
            let (s0, s1) = (stations[i], if i + 1 == stations.len() { total } else { stations[i + 1] });
            next.push(s0);
            let span = s1 - s0;
            let worst = (0..2)
                .flat_map(|half| (0..4).map(move |k| (half, k as f64 / 4.0)))
                .map(|(half, t)| off_line(curve_at(&c, i, half, t), s0 + span * (half as f64 + t) / 2.0, span))
                .fold(0.0, f64::max);
            if worst > tolerance && span > spacing / 8.0 {
                next.push((s0 + s1) / 2.0);
                changed = true;
            }
        }
        stations = next;
        if !changed {
            break;
        }
    }
    let c = handles(&stations.iter().map(|&s| at(s)).collect::<Vec<_>>());
    let r = |p: [f64; 2]| [p[0].round() as i32, p[1].round() as i32];
    let values = vec![0; c.len()];
    Spline { nodes: c.into_iter().map(|(p, a, b)| (r(p), r(a), r(b))).collect(), values }
}

impl Spline {
    /// The game's curve sampled as a polyline (`per` points per half span).
    pub fn sample(&self, per: usize) -> Vec<[f64; 2]> {
        let f = |p: [i32; 2]| [p[0] as f64, p[1] as f64];
        let c: Vec<_> = self.nodes.iter().map(|(p, a, b)| (f(*p), f(*a), f(*b))).collect();
        let mut out = Vec::with_capacity(c.len() * 2 * per);
        for i in 0..c.len() {
            for half in 0..2 {
                for k in 0..per {
                    out.push(curve_at(&c, i, half, k as f64 / per as f64));
                }
            }
        }
        out
    }
}

/// What a TV camera does, always looking at the car (docs/re/track/data.md, "CAMERASn.MCM").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shot {
    /// Type 1: it stands at the record's place.
    Stands,
    /// Type 2, with its k: on the way from the car to the record, so it comes along a little.
    Comes(f32),
    /// Type 3: it circles the car, a turn in ten seconds, and goes up and down twice meanwhile.
    Rounds,
    /// Type 4: it goes along with the car, always on the same side of it (the record's yaw).
    Goes,
}

/// A TV / replay camera (`CAMERASn.MCM` record). The game takes the one whose place is nearest to the
/// car seen from above, whatever it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub pos: [i32; 3],
    /// Radians: for [`Shot::Goes`] the side of the car it is on ([`Camera::eye`]), else not used by the game.
    pub yaw: f32,
    pub shot: Shot,
}

impl Camera {
    /// Where it is when the car is at `car` (on the road, where it looks); `turn` (0..1): where in its circle.
    pub fn eye(&self, car: [f64; 3], turn: f64) -> [f64; 3] {
        let at = self.pos.map(|v| v as f64);
        let round = |far: f64, up: f64, a: f64| [car[0] + far * a.cos(), car[1] + up, car[2] - far * a.sin()];
        match self.shot {
            Shot::Stands => at,
            Shot::Comes(k) => std::array::from_fn(|i| car[i] + (at[i] - car[i]) * (0.8 - 0.75 * k as f64)),
            Shot::Rounds => round(1100.0, 440.0 + 220.0 * (2.0 * turn * std::f64::consts::TAU).sin(), turn * std::f64::consts::TAU),
            Shot::Goes => round(1320.0, 550.0, self.yaw as f64 + std::f64::consts::PI),
        }
    }
}

/// The camera file: count, then 20h-byte records {x, y, z, pitch, yaw, roll, type, k}; at
/// most 80.
pub fn mcm(cams: &[Camera]) -> Vec<u8> {
    let cams = &cams[..cams.len().min(80)];
    let mut b = Vec::with_capacity(4 + 32 * cams.len());
    b.extend_from_slice(&(cams.len() as u32).to_le_bytes());
    for c in cams {
        for v in c.pos {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&std::f32::consts::TAU.to_le_bytes());
        b.extend_from_slice(&c.yaw.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        let (kind, k) = match c.shot {
            Shot::Stands => (1i32, 0.0),
            Shot::Comes(k) => (2, k),
            Shot::Rounds => (3, 0.0),
            Shot::Goes => (4, 0.0f32),
        };
        b.extend_from_slice(&kind.to_le_bytes());
        b.extend_from_slice(&k.to_le_bytes());
    }
    b
}

/// A road kind's row in `ROAD KINDS`: grip with slick, rain and snow tyres, unevenness
/// ("sconn."), smoke kind, smoke dispersion, rolling sound, skid sound; and the colour of
/// what the wheels throw up, with the original track whose flying bits they are (0: a cloud,
/// the same on all seven). Neither is in the game's table, which knows one colour and one
/// picture per track: the port draws the puffs by the surface they come from
/// (`sr-runtime`'s `puffs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadKind {
    pub grip: [f32; 3],
    pub bumps: i32,
    pub smoke: i32,
    pub dispersion: i32,
    pub rolling: i32,
    pub skid: i32,
    pub dust: [u8; 3],
    pub bits: u32,
}

/// Road kinds by name, from the original tracks' `ROAD KINDS` (track and row in brackets).
/// `smoke`: bits 0-1 the puff, 1 a cloud (tyre smoke, dust), 2 flying bits (stones, clods);
/// bit 2: also while driving, not only while sliding. Colours and pictures are the original
/// tracks' own (`asmoke` / `a2smoke` of their `TRACK_DATA`, [`crate::bits`]): asphalt as in
/// Wales, worn asphalt Italy, snow Sweden, gravel, dirt and cobbles China, grass Canada
/// (Wales has the same blades, in 108 106 60), earth and sand Arizona.
pub const ROAD_KINDS: &[(&str, &str, RoadKind)] = &[
    ("asphalt", "Asfalto (Canada)", RoadKind { grip: [1.4, 1.3, 1.2], bumps: 0, smoke: 1, dispersion: 63, rolling: 0, skid: 1, dust: [225, 225, 225], bits: 0 }),
    ("asphalt_worn", "Asfalto rovinato (Italy)", RoadKind { grip: [1.3, 1.2, 1.1], bumps: 0, smoke: 1, dispersion: 63, rolling: 0, skid: 1, dust: [225, 215, 195], bits: 0 }),
    ("asphalt_snow", "Asfalto con neve (Sweden)", RoadKind { grip: [0.8, 1.1, 1.2], bumps: 0, smoke: 1, dispersion: 63, rolling: 0, skid: 1, dust: [252, 252, 255], bits: 0 }),
    ("gravel", "Ghiaia (China)", RoadKind { grip: [0.9, 1.3, 1.4], bumps: 1, smoke: 6, dispersion: 63, rolling: 4, skid: 3, dust: [225, 215, 195], bits: 3 }),
    ("dirt", "Sterrato (China)", RoadKind { grip: [1.2, 1.6, 1.5], bumps: 2, smoke: 5, dispersion: 63, rolling: 0, skid: 3, dust: [225, 215, 195], bits: 0 }),
    ("cobbles", "Lastricato (China)", RoadKind { grip: [1.2, 1.3, 1.25], bumps: 1, smoke: 1, dispersion: 63, rolling: 1, skid: 2, dust: [225, 215, 195], bits: 0 }),
    ("grass", "Erba (Wales)", RoadKind { grip: [0.9, 1.1, 1.2], bumps: 1, smoke: 6, dispersion: 15, rolling: 3, skid: 3, dust: [116, 123, 83], bits: 4 }),
    ("grass_wet", "Erba bagnata (Canada)", RoadKind { grip: [0.9, 1.3, 1.4], bumps: 1, smoke: 2, dispersion: 23, rolling: 3, skid: 3, dust: [116, 123, 83], bits: 4 }),
    ("snow", "Neve piena (Sweden)", RoadKind { grip: [0.6, 0.9, 1.0], bumps: 3, smoke: 2, dispersion: 23, rolling: 5, skid: 3, dust: [217, 222, 219], bits: 2 }),
    ("earth", "Terra (Arizona)", RoadKind { grip: [1.2, 1.6, 1.5], bumps: 1, smoke: 6, dispersion: 63, rolling: 0, skid: 3, dust: [85, 70, 57], bits: 6 }),
    ("sand", "Sabbia (Arizona)", RoadKind { grip: [0.8, 1.1, 1.2], bumps: 1, smoke: 5, dispersion: 127, rolling: 4, skid: 3, dust: [219, 175, 134], bits: 0 }),
    ("wood", "Ponte legno (Stadium)", RoadKind { grip: [1.7, 1.5, 1.4], bumps: 2, smoke: 0, dispersion: 63, rolling: 2, skid: 0, dust: [225, 225, 225], bits: 0 }),
];

/// Rows the game's table holds.
pub const MAX_ROAD_KINDS: usize = 6;

pub fn road_kind(name: &str) -> Option<RoadKind> {
    let name = name.to_ascii_lowercase();
    let name = match name.as_str() {
        "mud" => "earth",
        "tarmac" => "asphalt",
        "void" => "asphalt",
        n => n,
    };
    ROAD_KINDS.iter().find(|(n, _, _)| *n == name).map(|(_, _, k)| *k)
}

/// The places of the `ANIMATIONS` list's rows (`MAP<n>.PTH`, game units), one record for each: a
/// path that stays at one point, as the CD's crowds have it (`docs/re/track/data.md`). The records
/// are named after their row's slot, `MV_1pep` for 0; only one character counts (1-9, then a-z).
pub fn pth(places: &[[f64; 3]]) -> Vec<u8> {
    const RECORD: usize = 0x1fc;
    let mut b = vec![0u8; 4 + places.len() * RECORD];
    b[..4].copy_from_slice(&(places.len() as u32).to_le_bytes());
    for (n, (p, r)) in places.iter().zip(b[4..].chunks_exact_mut(RECORD)).enumerate() {
        let mut put = |o: usize, v: u32| r[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let slot = if n < 9 { b'1' + n as u8 } else { b'a' + (n - 9) as u8 };
        put(0x08, u32::from_le_bytes([b'M', b'V', b'_', slot]));
        put(0x0c, u32::from_le_bytes(*b"pep\0"));
        put(0x2c, 1.0f32.to_bits());
        put(0x50, 0x33bb_bd2e);
        put(0x60, 4);
        // three curves with a key at the start and one at the end: x, z, y
        for (k, value) in [p[0], p[2], p[1]].into_iter().enumerate() {
            let track = 0x64 + k * 0x88;
            put(track + 0x1c, 2);
            put(track + 0x20, 1);
            put(track + 0x24, 1);
            put(track + 0x2c, 2);
            for key in 0..2 {
                let o = track + 0x30 + key * 0x2c;
                put(o + 0x08, (key as f32).to_bits());
                put(o + 0x0c, (value as f32).to_bits());
                put(o + 0x1c, 2);
                put(o + 0x28, 1);
            }
        }
    }
    b
}

/// The track's text data: the template track's `MAPnDAT.DTR` with no obstacles (they belong to the
/// template's objects), the `ANIMATIONS` list with these rows only, the given road kinds (ids 0..),
/// padded with void rows to the table's six, and the background colour (under the sky's
/// horizon) when given. Lines end with CR LF as on the disc. The game reads it only from an
/// LZW-packed entry (flags 3, docs/re/track/data.md).
pub fn dtr(template: &str, kinds: &[(String, RoadKind)], background: Option<[u8; 3]>, animations: &[String]) -> String {
    let text = template.replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut section = "";
    let mut background_next = false;
    for line in text.lines() {
        let t = line.trim();
        if t.to_ascii_lowercase().starts_with("* background (rgb)") {
            background_next = background.is_some();
            out.push(line.to_string());
            continue;
        }
        if let (true, Some(c)) = (background_next && !t.is_empty() && !t.starts_with('*'), background) {
            out.push(format!("        d{}     d{}     d{}", c[0], c[1], c[2]));
            background_next = false;
            continue;
        }
        if t == "OSTACLES" || t == "ANIMATIONS" || t == "TRACK_DATA" {
            section = match t {
                "TRACK_DATA" => "",
                "ANIMATIONS" => "animations",
                _ => "list",
            };
            // (the game looks for the lines with the lists' names)
            out.push(line.to_string());
            continue;
        }
        if t.contains("ROAD KINDS") {
            section = "kinds";
            out.push(line.to_string());
            continue;
        }
        if t == "END_LIST" {
            if section == "kinds" {
                out.push("*   id      slick   rain    snow    sconn.  smoke   smoke_dispersion".into());
                out.push("*-------------------------------------------------------------------------".into());
                for (i, (name, k)) in kinds.iter().take(MAX_ROAD_KINDS).enumerate() {
                    out.push(format!("* {name}"));
                    out.push(format!(
                        "    d{i}      f{}    f{}    f{}    d{}      d{}      d{}     d{}      d{}",
                        k.grip[0], k.grip[1], k.grip[2], k.bumps, k.smoke, k.dispersion, k.rolling, k.skid
                    ));
                }
                for _ in kinds.len().min(MAX_ROAD_KINDS)..MAX_ROAD_KINDS {
                    out.push("* Void".into());
                    out.push("    d-1     f0      f0      f0      d0      d0      d0      d0      d0".into());
                }
            }
            if section == "animations" {
                out.extend(animations.iter().cloned());
            }
            section = "";
            out.push(line.to_string());
            continue;
        }
        // rows of the template's lists and road kinds are left out (comments kept)
        if matches!(section, "list" | "animations" | "kinds") && !t.is_empty() && !t.starts_with('*') {
            continue;
        }
        if section == "kinds" {
            continue;
        }
        out.push(line.to_string());
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_records() {
        let car = [1000.0, 50.0, -2000.0];
        let camera = |shot, yaw| Camera { pos: [4000, 1050, -2000], yaw, shot };
        let near = |c: Camera, turn: f64, to: [f64; 3]| c.eye(car, turn).iter().zip(to).all(|(a, b)| (a - b).abs() < 0.01);
        assert!(near(camera(Shot::Stands, 0.0), 0.0, [4000.0, 1050.0, -2000.0]));
        assert!(near(camera(Shot::Comes(0.4), 0.0), 0.0, [2500.0, 550.0, -2000.0]), "half the way");
        assert!(near(camera(Shot::Rounds, 0.0), 0.25, [1000.0, 490.0, -3100.0]));
        // (lowest at 135 and 315 degrees: measured in a race)
        let low = 1100.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(near(camera(Shot::Rounds, 0.0), 0.375, [1000.0 - low, 270.0, -2000.0 - low]));
        assert!(near(camera(Shot::Goes, 0.0), 0.0, [1000.0 - 1320.0, 600.0, -2000.0]));
        assert!(near(camera(Shot::Goes, std::f32::consts::FRAC_PI_2), 0.0, [1000.0, 600.0, -2000.0 + 1320.0]));
        let b = mcm(&[camera(Shot::Comes(0.25), 1.5), camera(Shot::Goes, 2.0)]);
        let word = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
        assert_eq!((b.len(), word(0)), (4 + 2 * 32, 2));
        assert_eq!([1, 2, 3].map(|i| word(i) as i32), [4000, 1050, -2000]);
        assert_eq!((f32::from_bits(word(5)), word(7), f32::from_bits(word(8))), (1.5, 2, 0.25));
        assert_eq!((f32::from_bits(word(13)), word(15), f32::from_bits(word(16))), (2.0, 4, 0.0));
    }

    #[test]
    fn spl_layout() {
        let s = Spline { nodes: vec![([1, 2], [3, 4], [5, 6]), ([7, 8], [9, 10], [11, 12]), ([13, 14], [15, 16], [17, 18])], values: vec![0, 7, 0] };
        let b = spl(&s);
        assert_eq!(b.len(), 8 + 3 * 0x38);
        let rd = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        assert_eq!(rd(0), 3);
        assert_eq!((rd(8 + 4), rd(8 + 8), rd(8 + 0x10), rd(8 + 0x14), rd(8 + 0x24)), (1, 2, 1, 3, 6));
        assert_eq!(rd(8 + 0x38 + 0x0c), 7);
        assert_eq!(rd(8 + 2 * 0x38 + 0x10), 0);
    }

    #[test]
    fn fit_follows_a_circle() {
        let r = 100_000.0;
        let pts: Vec<[f64; 2]> = (0..2000).map(|i| {
            let a = i as f64 / 2000.0 * std::f64::consts::TAU;
            [r * a.cos(), r * a.sin()]
        }).collect();
        let s = fit_closed(&pts, 20_000.0, 300.0);
        assert!(s.nodes.len() >= 30 && s.nodes.len() <= 80, "{} nodes", s.nodes.len());
        assert_eq!(s.nodes[0].0, [100_000, 0]);
        for p in s.sample(16) {
            let d = (p[0].hypot(p[1]) - r).abs();
            assert!(d < 300.0, "{d}");
        }
        // the game's curve passes through every node's point
        let c = s.sample(1);
        assert_eq!(c[0], [100_000.0, 0.0]);
        // direction kept: node 1 is counter-clockwise from node 0 like the input
        assert!(s.nodes[1].0[1] > 0);
    }

    #[test]
    fn every_surface_throws_its_own() {
        // only bits have a picture of their own per track, and every bits has one
        assert!(ROAD_KINDS.iter().all(|(_, _, k)| (k.smoke & 3 == 2) == (k.bits != 0)));
        // what the wheels throw up tells the surfaces apart: the puff (cloud or bits) or its
        // colour differs between any two that can lie side by side on one track
        let all = ["asphalt", "gravel", "dirt", "grass", "snow", "earth"];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let (ka, kb) = (road_kind(a).unwrap(), road_kind(b).unwrap());
                let same = ka.smoke & 3 == kb.smoke & 3 && ka.bits == kb.bits;
                let far = (0..3).map(|c| (ka.dust[c] as i32 - kb.dust[c] as i32).abs()).max().unwrap();
                assert!(!same || far >= 25, "{a} and {b} look the same");
            }
        }
    }

    #[test]
    fn pth_layout() {
        let b = pth(&[[-19_000.0, 650.0, 41_000.0]; 12]);
        let rd = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        assert_eq!((rd(0), b.len()), (12, 4 + 12 * 508));
        assert_eq!((&b[4 + 8..4 + 16], &b[4 + 9 * 508 + 8..4 + 9 * 508 + 16]), (&b"MV_1pep\0"[..], &b"MV_apep\0"[..]));
        // x, z and y, at the start and at the end
        for (o, v) in [(0xa0, -19_000.0f32), (0xcc, -19_000.0), (0x128, 41_000.0), (0x154, 41_000.0), (0x1b0, 650.0), (0x1dc, 650.0)] {
            assert_eq!(rd(4 + o), v.to_bits(), "{o:x}");
        }
        // as many records as the first word says, each as long as its curves' keys ask for
        assert_eq!((rd(4 + 0x80), rd(4 + 0x9c), rd(4 + 0xc8)), (2, 0, 1.0f32.to_bits()));
        assert_eq!(pth(&[]), [0; 4]);
    }

    /// The CD's own records of the crowds are made byte for byte.
    #[test]
    fn pth_like_the_cds() {
        let Some(disc) = std::env::var_os("SR_TEST_DISC") else { return };
        let data = std::fs::read(std::path::Path::new(&disc).join("DATA").join("MAP3.DAT")).unwrap();
        let archive = sr_disc::dat::Archive::parse(&data).unwrap();
        let theirs = archive.read(archive.find("MAP3.PTH").unwrap()).unwrap();
        let at = |r: &[u8], o: usize| f32::from_le_bytes(r[o..o + 4].try_into().unwrap()) as f64;
        let r = &theirs[4..4 + 508];
        assert_eq!(&r[8..16], b"MV_1pep\0");
        assert!(pth(&[[at(r, 0xa0), at(r, 0x1b0), at(r, 0x128)]])[4..] == *r);
    }

    #[test]
    fn dtr_rows() {
        let template = "OSTACLES\r\n*  3dx_name\r\n  abc\r\nEND_LIST\r\n\r\nANIMATIONS\r\n*   name\r\n    s@folla  f30\r\nEND_LIST\r\nTRACK_DATA\r\n* x\r\n    d-50000\r\n*--- ROAD KINDS ---\r\n*   id\r\n* Ghiaia\r\n    d0 f0.9 f1.3 f1.4 d1 d6 d63 d4 d3\r\nEND_LIST\r\n";
        let out = dtr(template, &[("gravel".into(), road_kind("gravel").unwrap()), ("asphalt".into(), road_kind("asphalt").unwrap())], None, &["    s@folla f1".into(), "    s@folla f2".into()]);
        assert!(!out.contains("abc") && !out.contains("s@folla  f30"));
        assert!(out.contains("OSTACLES\r\n*  3dx_name\r\nEND_LIST") && out.contains("ANIMATIONS\r\n*   name\r\n    s@folla f1\r\n    s@folla f2\r\nEND_LIST"));
        assert!(out.contains("d-50000"));
        assert!(out.contains("    d0      f0.9    f1.3    f1.4    d1      d6      d63     d4      d3"));
        assert!(out.contains("    d1      f1.4    f1.3    f1.2    d0      d1      d63     d0      d1"));
        assert_eq!(out.matches("d-1 ").count(), 4);
        assert!(out.ends_with("END_LIST\r\n"));
        assert!(out.contains("\r\n") && !out.replace("\r\n", "").contains('\n'));
    }
}
