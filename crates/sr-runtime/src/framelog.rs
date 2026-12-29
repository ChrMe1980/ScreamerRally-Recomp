//! `SR_FRAME_LOG=FILE` (diagnostics): one line per shown frame, to see where on a track the frame
//! rate falls and why (`tools/perf/lap.py`).
//!
//! `p,number,seconds,gap ms,game frame,extra (1) or the game's own (0),x,y,z of the main camera,
//! views,build ms,submit ms,draws,triangles`: what was drawn since the last shown frame, the
//! game's own hidden drawing included. `g,number,ms`: the graphics card's time for that, written
//! a few frames later. `d,number,frames,refreshes`: how many frames the display had shown when the
//! frame was given to it, and at which refresh the last of them came. Off (and free of cost) without the variable.

use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Default)]
struct Log {
    out: Option<std::io::BufWriter<std::fs::File>>,
    start: Option<Instant>,
    last: Option<Instant>,
    n: u64,
    frame: u64,
    extra: bool,
    cam: [f64; 3],
    views: u32,
    build: f64,
    submit: f64,
    draws: u64,
    triangles: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let Some(path) = std::env::var_os("SR_FRAME_LOG") else { return false };
        match std::fs::File::create(&path) {
            Ok(f) => {
                *LOG.lock().unwrap() = Some(Log { out: Some(std::io::BufWriter::new(f)), ..Default::default() });
                true
            }
            Err(e) => {
                crate::warn!("SR_FRAME_LOG: {e}");
                false
            }
        }
    })
}

/// A view was drawn: `cam` of the main view (slot 0), the seconds to build and to submit it.
pub fn view(slot: usize, extra: bool, cam: [f64; 3], build_s: f64, submit_s: f64, draws: u64, triangles: u64) {
    if !on() {
        return;
    }
    if let Some(l) = LOG.lock().unwrap().as_mut() {
        if slot == 0 {
            l.cam = cam;
            l.extra = extra;
        }
        l.views += 1;
        l.build += build_s * 1000.0;
        l.submit += submit_s * 1000.0;
        l.draws += draws;
        l.triangles += triangles;
    }
}

/// A frame goes to the screen now: its line; returns its number (for [`gpu`]).
pub fn shown(frame: u64) -> u64 {
    let mut log = LOG.lock().unwrap();
    let Some(l) = log.as_mut() else { return 0 };
    let now = Instant::now();
    let t = (now - *l.start.get_or_insert(now)).as_secs_f64();
    let gap = l.last.map_or(0.0, |p| (now - p).as_secs_f64() * 1000.0);
    l.last = Some(now);
    l.n += 1;
    l.frame = frame;
    if l.views > 0 {
        if let Some(o) = l.out.as_mut() {
            let _ = writeln!(o, "p,{},{t:.5},{gap:.3},{},{},{:.0},{:.0},{:.0},{},{:.3},{:.3},{},{}", l.n, l.frame, l.extra as u8, l.cam[0], l.cam[1], l.cam[2], l.views, l.build, l.submit, l.draws, l.triangles);
            let _ = o.flush();
        }
    }
    (l.views, l.build, l.submit, l.draws, l.triangles) = (0, 0.0, 0.0, 0, 0);
    l.n
}

/// What the display has shown so far.
pub fn display(frames: u32, refreshes: u32) {
    if let Some(l) = LOG.lock().unwrap().as_mut() {
        let n = l.n;
        if let Some(o) = l.out.as_mut() {
            let _ = writeln!(o, "d,{n},{frames},{refreshes}");
        }
    }
}

/// The graphics card's time for the frame `n`.
pub fn gpu(n: u64, ms: f64) {
    if let Some(o) = LOG.lock().unwrap().as_mut().and_then(|l| l.out.as_mut()) {
        let _ = writeln!(o, "g,{n},{ms:.3}");
    }
}
