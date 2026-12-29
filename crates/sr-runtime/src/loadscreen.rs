//! The loading screen stays long enough to be read.
//!
//! It shows the track's best times (`3d854`, called at `41366`), and the track then loads
//! behind it (`345d0` -> `371f8(1)`), which now takes a blink. The first frame after it (a black
//! one, at the end of the load) waits until the screen has been up for [`STAY`]; a load that
//! takes longer waits for nothing. Restarts, replays and demos have no loading screen and start at once, as
//! do the editors' races.

use std::time::{Duration, Instant};

use crate::Machine;
use crate::hooks::HookResult;

/// How long the loading screen is up at least.
pub const STAY: Duration = Duration::from_secs(3);

/// After the loading screen was drawn and shown.
const SHOWN: u32 = 0x4136b;

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_observer("loading screen shown", SHOWN, |m, _f, tramp| {
        if let Some(g) = &mut m.glide {
            g.loading_since = Some(Instant::now());
        }
        HookResult::Resume(tramp)
    })
}

/// Before a frame of the game goes to the display: the first one after the loading screen waits.
pub fn hold(since: &mut Option<Instant>) {
    if let Some(t) = since.take() {
        let left = left(t.elapsed(), crate::time::deterministic() || crate::visedit::tool_mode() || crate::trackedit::enabled());
        crate::info!("track loaded in {:.2} s, the loading screen stays {:.2} s more", t.elapsed().as_secs_f64(), left.as_secs_f64());
        std::thread::sleep(left);
    }
}

fn left(up: Duration, at_once: bool) -> Duration {
    if at_once { Duration::ZERO } else { STAY.saturating_sub(up) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_seconds_and_no_more() {
        let s = Duration::from_millis;
        assert_eq!(left(s(400), false), s(2600));
        assert_eq!(left(s(3500), false), s(0));
        assert_eq!(left(s(400), true), s(0));
    }
}
