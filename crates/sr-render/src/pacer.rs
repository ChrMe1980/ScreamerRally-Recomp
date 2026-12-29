//! When frames reach the screen in a window with VSync on, and one frame lent ahead.
//!
//! The game's own step (33 times a second) takes 4 to 8 ms, in which nothing else can be shown; a
//! display at 144 Hz wants a frame every 7 ms. So the last frame before a step may go to the
//! display's queue although the one before it is not on the screen yet ([`Pacer::lend`]): it shows
//! at its own refresh while the step runs. At any other time one frame waits, as ever, so nothing
//! is shown later than before.
//!
//! From the moments the display took a frame ([`Pacer::blank`]) follows when the next one shows
//! ([`Pacer::next`]): a frame drawn late, after a step, is still a picture of the moment it shows.

use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Pacer {
    refresh: Duration,
    /// A refresh of the display.
    blank: Option<Instant>,
    /// When the last frame given to the display shows.
    shows: Option<Instant>,
    /// A frame was given ahead: the display has one more to take before the next.
    lent: bool,
}

impl Pacer {
    /// A new swap chain: nothing is lent.
    pub fn reset(&mut self, refresh: Duration) {
        *self = Pacer { refresh, ..Default::default() };
    }

    /// Another display or mode; a lent frame's place is still to be taken back.
    pub fn set_refresh(&mut self, refresh: Duration) {
        *self = Pacer { refresh, lent: self.lent, ..Default::default() };
    }

    pub fn refresh(&self) -> Duration {
        self.refresh
    }

    pub fn lent(&self) -> bool {
        self.lent
    }

    /// Gives a frame ahead; false when one is already.
    pub fn lend(&mut self) -> bool {
        !std::mem::replace(&mut self.lent, true)
    }

    /// The display took the lent frame's place back.
    pub fn repaid(&mut self) {
        self.lent = false;
    }

    /// The display took a frame just now (seen by waiting for it). The moments vary a little, the
    /// refreshes do not: they are followed slowly.
    pub fn blank(&mut self, now: Instant) {
        let near = self.after(now.checked_sub(self.refresh / 2).unwrap_or(now));
        self.blank = Some(match near {
            Some(b) => {
                let off = if now > b { (now - b).as_secs_f64() } else { -(b - now).as_secs_f64() };
                if off.abs() > self.refresh.as_secs_f64() / 4.0 {
                    now
                } else if off >= 0.0 {
                    b + Duration::from_secs_f64(off * 0.1)
                } else {
                    b - Duration::from_secs_f64(-off * 0.1)
                }
            }
            None => now,
        });
    }

    /// The first refresh after `t`.
    fn after(&self, t: Instant) -> Option<Instant> {
        let (b, r) = (self.blank?, self.refresh.as_secs_f64());
        if r <= 0.0 {
            return None;
        }
        // (what was seen long ago says nothing any more)
        let since = t.checked_duration_since(b).map_or_else(|| -(b - t).as_secs_f64(), |d| d.as_secs_f64());
        if since > 1.0 {
            return None;
        }
        let n = (since / r).floor() + 1.0;
        Some(if n >= 0.0 { b + Duration::from_secs_f64(n * r) } else { b - Duration::from_secs_f64(-n * r) })
    }

    /// When a frame that is ready at `ready` shows: at the next refresh, one after the last frame's.
    pub fn next(&self, ready: Instant) -> Option<Instant> {
        let after = self.shows.map_or(ready, |s| ready.max(s + self.refresh / 4));
        self.after(after)
    }

    /// A frame was given to the display.
    pub fn presented(&mut self, now: Instant) {
        self.shows = self.next(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = 1.0 / 144.0;

    fn pacer(t0: Instant) -> Pacer {
        let mut p = Pacer::default();
        p.reset(Duration::from_secs_f64(R));
        p.blank(t0);
        p
    }

    fn ms(a: Option<Instant>, t0: Instant) -> f64 {
        (a.unwrap() - t0).as_secs_f64() * 1000.0
    }

    #[test]
    fn a_frame_shows_at_the_next_refresh_after_the_last() {
        let t0 = Instant::now() + Duration::from_secs(1);
        let at = |v: f64| t0 + Duration::from_secs_f64(v / 1000.0);
        let r = R * 1000.0;
        let mut p = pacer(t0);
        assert!((ms(p.next(at(0.5)), t0) - r).abs() < 1e-3);
        p.presented(at(0.5));
        // a second one before that refresh waits for the one after it
        assert!((ms(p.next(at(2.0)), t0) - 2.0 * r).abs() < 1e-3);
        p.presented(at(5.0));
        // ready long after: the next refresh there is
        assert!((ms(p.next(at(4.0 * r + 1.0)), t0) - 5.0 * r).abs() < 1e-3);
        // nothing is known without a refresh seen in the last second
        assert_eq!(p.next(at(1500.0)), None);
        assert_eq!(Pacer::default().next(t0), None);
    }

    #[test]
    fn refreshes_are_followed_and_a_jump_is_taken() {
        let t0 = Instant::now() + Duration::from_secs(1);
        let mut p = pacer(t0);
        // seen up to 0.4 ms late: the next refresh is foretold within a fifth of a millisecond
        for i in 1..200 {
            let late = [0.0, 0.4, 0.1, 0.3][i % 4] / 1000.0;
            p.blank(t0 + Duration::from_secs_f64(i as f64 * R + late));
        }
        let next = ms(p.next(t0 + Duration::from_secs_f64(200.5 * R)), t0);
        assert!((next - 201.0 * R * 1000.0 - 0.2).abs() < 0.1, "{next}");
        // another phase at once
        let now = t0 + Duration::from_secs_f64(210.5 * R);
        p.blank(now);
        assert!((ms(p.next(now), t0) - 211.5 * R * 1000.0).abs() < 1e-3);
    }

    #[test]
    fn one_frame_is_lent_at_a_time() {
        let mut p = pacer(Instant::now());
        assert!(!p.lent() && p.lend() && p.lent() && !p.lend());
        p.repaid();
        assert!(!p.lent() && p.lend());
        // another display: the place is still to be taken back; a new swap chain owes nothing
        p.set_refresh(Duration::from_millis(16));
        assert!(p.lent() && p.refresh() == Duration::from_millis(16) && p.next(Instant::now()).is_none());
        p.reset(Duration::from_millis(16));
        assert!(!p.lent());
    }
}
