//! `SR_RACE_LOG=FILE` (diagnostics): what every car of a race does, one line per car and step, to
//! see where the computer's cars leave their line, touch the walls or one another, and stand still
//! (`tools/perf/race.py`). With `SR_DETERMINISTIC=1`, `SR_NO_PICTURE=1` and `SR_AUTOPILOT=1` whole
//! races run in seconds, the same each time.
//!
//! The car record's fields: `docs/re/track/data.md` ("The computer's driving"). Off without the
//! variable; nothing is written to the game.

use std::io::Write;
use std::sync::Mutex;

use crate::Machine;
use crate::mem;

const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
/// Cars in the race.
const COUNT: u32 = 0x1435bc;
/// Index of player 1's car.
const PLAYER1: u32 = 0x1436d4;
/// The simulation step and the race's time, seconds.
const STEP: u32 = 0x1469c4;
const TIME: u32 = 0x1469d0;
/// Mode bits (bit 0: arcade) and difficulty.
const MODE: u32 = 0x1436dc;
const DIFFICULTY: u32 = 0x143718;

/// A field: its name, its place in the record, and whether it is a number with a fraction.
const FIELDS: [(&str, u32, bool); 29] = [
    ("flags", 0x4c, false),
    ("hit", 0x30, true),
    ("wall", 0x150, false),
    ("w", 0x48, true),
    ("top", 0x5c, true),
    ("lock", 0x6c, true),
    ("node", 0xc8, false),
    ("t", 0xcc, true),
    ("half", 0xd0, false),
    ("laps", 0x4a8, false),
    ("progress", 0x4b8, true),
    ("way", 0x4bc, true),
    ("off", 0x4c0, true),
    ("road", 0x4c4, true),
    ("slip", 0x4d4, true),
    ("x", 0x52c, true),
    ("y", 0x530, true),
    ("z", 0x534, true),
    ("vx", 0x55c, true),
    ("vy", 0x560, true),
    ("vz", 0x564, true),
    ("heading", 0x4e8, true),
    ("course", 0x508, true),
    ("speed", 0x500, true),
    ("ground", 0x510, true),
    ("brake", 0x1e8, true),
    ("throttle", 0x1ec, true),
    ("wrong", 0x1f0, false),
    ("steer", 0x660, true),
];

static FILE: Mutex<Option<std::io::BufWriter<std::fs::File>>> = Mutex::new(None);

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let Some(path) = std::env::var_os("SR_RACE_LOG") else { return false };
        match std::fs::File::create(&path) {
            Ok(f) => {
                let mut f = std::io::BufWriter::new(f);
                let names: Vec<&str> = FIELDS.iter().map(|f| f.0).collect();
                let _ = writeln!(f, "time,step,mode,difficulty,player,car,{}", names.join(","));
                *FILE.lock().unwrap() = Some(f);
                true
            }
            Err(e) => {
                crate::warn!("SR_RACE_LOG: {e}");
                false
            }
        }
    })
}

/// The first player's view, and its camera mode in it.
const PLAYER_VIEW: u32 = 0x1296bc;
const CAMERA_MODE: u32 = 0xae4;

/// The game's own drawing of the world in a view (`349b8`: the call of `78d84`), and after it.
const DRAWS_WORLD: u32 = 0x34a88;
const DREW_WORLD: u32 = 0x34a92;

/// `SR_NO_PICTURE=1`: nothing is shown, so the world is not drawn either (most of a frame's time).
pub fn no_picture() -> bool {
    std::env::var_os("SR_NO_PICTURE").is_some()
}

pub fn install(m: &mut Machine) -> Result<(), String> {
    if !no_picture() {
        return Ok(());
    }
    m.install_observer("world not drawn (no picture)", DRAWS_WORLD, |m, _f, _tramp| crate::hooks::HookResult::Resume(m.img.link(DREW_WORLD)))
}

/// `SR_TV_CAMERAS=1`: the player's view is that of the track's TV cameras, as in a replay (the view's camera mode,
/// docs/re/native/camera.md).
fn tv_cameras(m: &Machine) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("SR_TV_CAMERAS").is_some()) {
        let view = unsafe { mem::rd32(m.img.link(PLAYER_VIEW)) };
        if view != 0 {
            unsafe { mem::wr32(view + CAMERA_MODE, 1) };
        }
    }
}

/// Called at the start of every race step (the previous step's physics is complete).
pub fn race_step(m: &Machine) {
    tv_cameras(m);
    if !on() {
        return;
    }
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let g = |a: u32| rd(m.img.link(a));
    let mut file = FILE.lock().unwrap();
    let Some(f) = file.as_mut() else { return };
    for car in 0..g(COUNT).min(8) {
        let base = m.img.link(CARS) + car * CAR_SIZE;
        let _ = write!(f, "{:.4},{:.4},{:x},{},{},{car}", f32::from_bits(g(TIME)), f32::from_bits(g(STEP)), g(MODE), g(DIFFICULTY), g(PLAYER1));
        for (_, at, fraction) in FIELDS {
            let v = rd(base + at);
            let _ = if fraction { write!(f, ",{}", (f32::from_bits(v) as f64 * 1e4).round() / 1e4) } else { write!(f, ",{}", v as i32) };
        }
        let _ = writeln!(f);
    }
    let _ = f.flush();
}
