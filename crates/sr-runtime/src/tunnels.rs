//! Tunnels on new tracks: inside one, the cars' windows reflect the tunnel
//! (`docs/06-track-editor.md`, "Tunnels"; `docs/re/native/dynamics.md`, "Reflections").
//!
//! The game has this for one place: in Arizona's gorge (road kind 11 under a car's front
//! wheel) the car's scene instance asks for the second picture of the reflection map, rock
//! instead of sky (`266cc`: car +C84h = 8000h, copied to the instance's +3Ch at
//! `27111`), and the picture slides over the glass 15 times as fast (`[bb7e8]` = 0.03 instead
//! of 0.002). A new track with a tunnel carries a table of where it is (`MAP<n>TUN.SR`, made by
//! `sr_track::tunnels`; the 1997 game never opens it) and the tunnel's picture as the second
//! one of its reflection map, and the same is done there by place instead of by road kind:
//!
//! * in the native renderer for every car by itself, the computer's and those in the mirror
//!   too, and at the mouths the edge of the tunnel crosses the glass from the front of the
//!   car to its rear ([`glass`]);
//! * for the Glide path at the step the car's middle passes the mouth, as in the gorge.
//!
//! On a track without a table (the seven original ones) nothing is read or written here; the
//! pictures the game gives the cars in the gorge are passed on by `native::dynamics`
//! (`own_pictures`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use sr_scene::EnvMix;
use sr_track::tunnels::Tunnels;

use crate::Machine;
use crate::hooks::HookResult;
use crate::mem;

/// `mov eax,[ebx+C84h]`: the reflection picture of the car `ebx`, on its way to its instance.
const PICTURE: u32 = 0x27111;
const CAR_PICTURE: u32 = 0xc84;
/// The car's position (floats), and the road kind that has its own picture in the game.
const CAR_POS: u32 = 0x52c;
const CAR_ROAD_KIND: u32 = 0x6b0;
const GORGE: u32 = 11;
/// The player's car's number (a car's is its first word), the pictures' speed over the glass.
const PLAYER: u32 = 0x13148c;
const SCROLL_RATE: u32 = 0xbb7e8;
const TRACK: u32 = 0x1435c0;

/// The animation values of the two pictures of a reflection map (`count * v >> 16`).
const OPEN: u32 = 0;
const INSIDE: u32 = 0x8000;
/// The game's speeds in the open and in the gorge.
const RATE_OPEN: f32 = 0.002;
const RATE_INSIDE: f32 = 0.03;

/// The pictures pass into each other over this length of the road at a mouth (2 m): an edge
/// that crosses the car's windows, soft enough not to flicker.
pub const EDGE: f64 = 600.0;

static STATE: Mutex<Option<Tunnels>> = Mutex::new(None);
/// The race's track has a table.
static ON: AtomicBool = AtomicBool::new(false);
/// The track loader ran: the next race frame looks for the table.
static LOADED: AtomicBool = AtomicBool::new(false);

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_observer("car's reflection picture (tunnels)", PICTURE, |m, f, tramp| {
        if ON.load(Ordering::Relaxed) {
            picture(m, f.ebx);
        }
        HookResult::Resume(tramp)
    })
}

/// The track loader starts a load: the old table goes.
pub fn track_loading() {
    set(None);
    LOADED.store(true, Ordering::Relaxed);
}

/// Once per race frame: after a load, the track's tunnels (if it has any).
pub fn race_frame(m: &Machine) {
    if LOADED.swap(false, Ordering::Relaxed) {
        let t = load(m);
        if let Some(t) = &t {
            crate::info!("tunnels: {} (the cars' windows reflect them inside)", t.0.len());
        }
        set(t);
    }
}

fn set(t: Option<Tunnels>) {
    let t = t.filter(|t| !t.is_empty());
    ON.store(t.is_some(), Ordering::Relaxed);
    *STATE.lock().unwrap() = t;
}

fn load(m: &Machine) -> Option<Tunnels> {
    let (entry, table) = own_table(m, "TUN")?;
    Tunnels::parse(&table).map_err(|e| crate::warn!("tunnels: {entry}: {e}")).ok()
}

/// The port's own table `MAP<n><kind>.SR` in the graphics archive of the race's track, if it
/// has one (the original tracks have none): its name and its bytes.
pub(crate) fn own_table(m: &Machine, kind: &str) -> Option<(String, Vec<u8>)> {
    let track = unsafe { mem::rd32(m.img.link(TRACK)) } + 1;
    let path = format!("{}\\GFX\\MAP{track}2.DAT", crate::vfs::INSTALL_DIR);
    let entry = format!("MAP{track}{kind}.SR");
    if !m.vfs.archive_names(&path)?.iter().any(|n| n.eq_ignore_ascii_case(&entry)) {
        return None;
    }
    let data = m.vfs.read_all(&path)?;
    let arc = sr_disc::dat::Archive::parse(&data).ok()?;
    let table = arc.read(arc.find(&entry)?).ok()?;
    Some((entry, table))
}

/// The race's track has tunnels.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// What the windows of a car at `pos` reflect: the open air, the tunnel, or at a mouth both,
/// with the edge where the mouth is.
pub fn glass(pos: [f64; 3]) -> EnvMix {
    STATE.lock().unwrap().as_ref().map_or(EnvMix::only(OPEN), |t| mix(t, pos))
}

pub fn mix(t: &Tunnels, pos: [f64; 3]) -> EnvMix {
    match t.depth(pos) {
        None => EnvMix::only(OPEN),
        Some(d) if d == sr_track::tunnels::Depth::INSIDE => EnvMix::only(INSIDE),
        Some(d) => EnvMix { from: OPEN, to: INSIDE, n: d.n.map(|v| v / EDGE), d: d.d / EDGE + 0.5 },
    }
}

/// How fast the picture slides over the windows of a car at `pos` (per unit it moves).
pub fn scroll_rate(pos: [f64; 3]) -> f32 {
    rate(&glass(pos), pos)
}

pub fn rate(m: &EnvMix, pos: [f64; 3]) -> f32 {
    let k = if m.from == INSIDE { 1.0 } else { m.share(pos) as f32 };
    RATE_OPEN + (RATE_INSIDE - RATE_OPEN) * k
}

/// The game's own two values for a car at `pos` whose front wheel is on road kind `kind`:
/// its picture and that picture's speed; `None`: the gorge, left to the game.
fn game_values(t: &Tunnels, kind: u32, pos: [f64; 3]) -> Option<(u32, f32)> {
    if kind == GORGE {
        return None;
    }
    let m = mix(t, pos);
    let inside = pos.iter().all(|v| v.is_finite()) && (m.from == INSIDE || m.share(pos) >= 0.5);
    Some(if inside { (INSIDE, RATE_INSIDE) } else { (OPEN, RATE_OPEN) })
}

/// For the Glide path: the car's picture, and the one speed all cars share by the player's.
fn picture(m: &Machine, car: u32) {
    if !mem::readable(car, CAR_PICTURE + 4) {
        return;
    }
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let pos = [0, 4, 8].map(|k| f32::from_bits(rd(car + CAR_POS + k)) as f64);
    let values = STATE.lock().unwrap().as_ref().and_then(|t| game_values(t, rd(car + CAR_ROAD_KIND), pos));
    let Some((picture, rate)) = values else { return };
    unsafe {
        mem::wr32(car + CAR_PICTURE, picture);
        if rd(car) == rd(m.img.link(PLAYER)) {
            mem::wr32(m.img.link(SCROLL_RATE), rate.to_bits());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_track::tunnels::Tunnel;

    /// 100 m along +x at height 1000, from x = 0.
    fn straight() -> Tunnels {
        Tunnels(vec![Tunnel { path: (0..=20).map(|i| [1500.0 * i as f32, 1000.0, 0.0]).collect(), half: 1500.0 }])
    }

    #[test]
    fn the_game_s_values() {
        // what the 1997 code writes in the gorge and outside it
        assert_eq!(RATE_INSIDE.to_bits(), 0x3cf5_c28f);
        assert_eq!(RATE_OPEN.to_bits(), 0x3b03_126f);
        // two pictures: the first in the open, the second inside
        assert_eq!((2 * OPEN >> 16, 2 * INSIDE >> 16), (0, 1));
    }

    #[test]
    fn the_edge_crosses_the_car() {
        let t = straight();
        // the car's middle at the mouth: its front (2 m ahead) inside, its rear outside
        let m = mix(&t, [0.0, 1100.0, 200.0]);
        assert_eq!((m.from, m.to), (OPEN, INSIDE));
        assert_eq!(m.share([600.0, 1400.0, 0.0]), 1.0);
        assert_eq!(m.share([-600.0, 1400.0, 300.0]), 0.0);
        assert!((m.share([0.0, 1400.0, -300.0]) - 0.5).abs() < 1e-9);
        // at the other mouth, driving out, the rear is the last part inside
        let m = mix(&t, [30_000.0, 1100.0, 0.0]);
        assert_eq!((m.share([30_600.0, 1400.0, 0.0]), m.share([29_400.0, 1400.0, 0.0])), (0.0, 1.0));
        // well inside, well outside, on a road above
        assert_eq!(mix(&t, [15_000.0, 1100.0, 0.0]), EnvMix::only(INSIDE));
        assert_eq!(mix(&t, [-9000.0, 1100.0, 0.0]), EnvMix::only(OPEN));
        assert_eq!(mix(&t, [15_000.0, 7000.0, 0.0]), EnvMix::only(OPEN));
    }

    #[test]
    fn nothing_jumps_along_the_way() {
        // driving through: the share at the car's middle rises once and falls once, in
        // steps no larger than the way made
        let t = straight();
        let at = |x: f64| {
            let p = [x, 1080.0, 120.0];
            let m = mix(&t, p);
            if m.from == INSIDE { 1.0 } else { m.share(p) }
        };
        let step = 50.0;
        let shares: Vec<f64> = (0..1000).map(|i| at(-10_000.0 + step * i as f64)).collect();
        assert!(shares.windows(2).all(|w| (w[1] - w[0]).abs() <= step / EDGE + 1e-9));
        assert_eq!(shares.iter().filter(|&&s| s == 1.0).count(), ((30_000.0 - EDGE) / step) as usize + 1);
    }

    #[test]
    fn the_glide_path_switches_at_the_mouth() {
        let t = straight();
        assert_eq!(game_values(&t, 2, [-10.0, 1000.0, 0.0]), Some((OPEN, RATE_OPEN)));
        assert_eq!(game_values(&t, 2, [10.0, 1000.0, 0.0]), Some((INSIDE, RATE_INSIDE)));
        assert_eq!(game_values(&t, 2, [15_000.0, 1000.0, 0.0]), Some((INSIDE, RATE_INSIDE)));
        assert_eq!(game_values(&t, GORGE, [15_000.0, 1000.0, 0.0]), None);
        assert_eq!(game_values(&t, 2, [f64::NAN, 1000.0, 0.0]), Some((OPEN, RATE_OPEN)));
    }

    #[test]
    fn a_track_without_a_table() {
        assert!(!on());
        set(Some(Tunnels::default()));
        assert!(!on());
    }
}
