//! Rally Japan's own music (`tracks/rally_japan.opus`, "Shamisen Breakout").
//!
//! The game plays one piece of the CD per track. The loader starts it as the last thing it does
//! (`37916..3797a`), so it plays during the countdown already, and [`50da0`, called in every
//! frame] asks the drive every 0.4 s whether it still plays, and starts the same piece from its
//! beginning when it has ended. Every new load, a restart too, stops it (`37206`) and starts it
//! again; the race's end stops it (`3a133`).
//!
//! Japan's song does the same, with or without the CD (the installed DOS game has no music at
//! all): it stops at the same places and starts over when it has ended. How it begins is its own
//! ([`Start`]). The file says where its first strong beat is (the tag `BEAT`, seconds). The countdown
//! is the race's clock from 0 to 3 s, so the song begins 3 s before that beat, kept with the clock
//! until the GO: a slow picture or a pause in the countdown does not take them apart.
//!
//! The attract mode, whose race is on Japan too (`super::menu`), plays the song instead of the CD's title
//! piece. There is no countdown to be heard there; the white flash in which the title appears has the
//! GO's part, after the two companies' pictures ([`before_title`]).
//!
//! With the CD the pause menu's player works on it as on a piece of the CD: to the game the drive is
//! busy while the song plays (`crate::cdaudio`); another piece chosen there replaces the song.

use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OpusDecoder, Trim};

use crate::Machine;
use crate::hooks::HookResult;
use crate::mem;
use crate::sites::{Site, hook, observer};

/// The player's choice of the music volume, x 128; music at all or not.
const VOLUME_SET: u32 = 0x143728;
const MUSIC_ON: u32 = 0x143730;
const RACE_FLAGS: u32 = 0x1436dc;
const DEMO: u32 = 0x80;
/// `[13146c]`: the race has begun (the GO).
const RACE_STATE: u32 = 0x13146c;
const RACING: u32 = 0x20;
/// The attract mode's pictures: the step (0 none yet, 1 and 2 the companies, 3 the flash, 4 the
/// credits), the seconds of a company's picture so far (f32), and how long each is up (f64).
const TITLE_STEP: u32 = 0x13a518;
const TITLE_TIME: u32 = 0x13a51c;
const COMPANY: u32 = 0x1213c3;
/// The race's clock (s, f32) and its time at the GO.
const CLOCK: u32 = 0x1469d0;
const COUNTDOWN: f64 = 3.0;

/// The file, as it is.
static FILE: Mutex<Option<Arc<[u8]>>> = Mutex::new(None);
/// Its beat for the GO (s).
static BEAT: Mutex<Option<f64>> = Mutex::new(None);

/// How the song begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    /// In the countdown, so that its beat comes with the GO.
    #[default]
    Beat,
    /// From its beginning at the GO.
    Go,
    /// From its beginning with the countdown, as the CD's pieces do.
    Countdown,
}

impl Start {
    pub const ALL: [Start; 3] = [Start::Beat, Start::Go, Start::Countdown];

    /// As the settings file has it.
    pub fn key(self) -> &'static str {
        ["beat", "go", "countdown"][self as usize]
    }

    pub fn parse(s: &str) -> Option<Start> {
        Start::ALL.into_iter().find(|v| s.eq_ignore_ascii_case(v.key()))
    }
}

static START: AtomicU8 = AtomicU8::new(Start::Beat as u8);

/// From the next race on.
pub fn set_start(s: Start) {
    START.store(s as u8, Ordering::Relaxed);
}

fn how() -> Start {
    Start::ALL[START.load(Ordering::Relaxed) as usize]
}

/// Look for the song beside the track. Without it Japan has a piece of the CD, as before.
pub fn load(scene: &Path) {
    let path = scene.with_extension("opus");
    let song = std::fs::read(&path).map_err(|e| e.to_string()).map(Arc::<[u8]>::from).and_then(|b| Piece::new(b.clone()).map(|p| (b, p)));
    match song {
        Ok((b, p)) => {
            *BEAT.lock().unwrap() = p.reader.tags().get("BEAT").and_then(|v| v.parse().ok());
            *FILE.lock().unwrap() = Some(b);
        }
        Err(e) => crate::warn!("Rally Japan's music {}: {e}", path.display()),
    }
}

/// There is a song for the race being loaded: the CD is not to play.
fn here() -> bool {
    super::on() && FILE.lock().unwrap().is_some()
}

/// How long it is until the flash (s), in this step and so far into it; none: it is there.
fn before_title(step: u32, time: f64, company: f64) -> Option<f64> {
    match step {
        0 => Some(2.0 * company),
        1 => Some(2.0 * company - time),
        2 => Some(company - time),
        _ => None,
    }
}

/// The places in the program. The game's functions are watched, not only the CD's requests:
/// without a CD it sends none, but still calls these.
pub fn sites() -> Vec<Site> {
    vec![
        // the attract mode's piece of the CD starts (eax = 2, edx = 1)
        hook("Japan's song (attract mode, no CD)", 0x37949, &[0xba, 1, 0, 0, 0], |m, f, _| {
            f.edx = 1;
            HookResult::Resume(m.img.link(if here() { 0x3796b } else { 0x3794e }))
        }),
        // eax = the track: its piece of the CD starts (`50d24`, up to 3796b)
        hook("Japan's song (no CD)", 0x37955, &[0xa1, 0xc0, 0x35, 0x14, 0], |m, f, _| {
            f.eax = unsafe { mem::rd32(m.img.link(super::RACE_TRACK)) };
            HookResult::Resume(m.img.link(if here() { 0x3796b } else { 0x3795a }))
        }),
        // the track is loaded and its music, if any, has started
        observer("Japan's song (track loaded)", 0x3797e, &[0x89, 0x15, 0xe4, 0x69, 0x14, 0], |m, _, tramp| {
            loaded(m);
            HookResult::Resume(tramp)
        }),
        // the end of `50ea8`, which stops the drive twice
        observer("music stops", 0x50eb2, &[0xc7, 0x05, 0x8e, 0x10, 0x05, 0, 0, 0, 0, 0], |m, _, tramp| {
            if !crate::keepcar::holding_music() {
                m.cd.end_song();
            }
            HookResult::Resume(tramp)
        }),
        // eax, edx = left, right, 0-255 (always the same); the function starts with a pushad
        observer("music volume", 0x50f31, &[0x0f, 0xba, 0x25, 0x86, 0x10, 0x05, 0, 0], |m, f, tramp| {
            m.cd.song_volume(f.eax);
            HookResult::Resume(tramp)
        }),
    ]
}

/// A company's picture's time so far when it is `left` until the flash: [`before_title`] the other way.
fn picture_time(step: u32, left: f64, company: f64) -> Option<f64> {
    matches!(step, 1 | 2).then(|| ((3 - step) as f64 * company - left).max(0.0))
}

/// When the title appears ([`crate::time::uptime`], f64).
static TITLE_AT: AtomicU64 = AtomicU64::new(0);

/// The countdown's clock a frame ago (f64).
static LAST: AtomicU64 = AtomicU64::new(0);

fn loaded(m: &mut Machine) {
    let rd = |a| unsafe { mem::rd32(m.img.link(a)) };
    // (a new track under the car, track editor: the song plays on)
    if crate::keepcar::holding_music() || rd(MUSIC_ON) == 0 || !here() {
        return;
    }
    let volume = rd(VOLUME_SET) >> 7;
    m.cd.song_volume(volume);
    LAST.store(0, Ordering::Relaxed);
    if how() == Start::Countdown {
        start(m, 0.0, "as the track is loaded");
    } else {
        m.cd.song = Playing::Waiting;
    }
}

/// Every race frame: the countdown and the GO. `SR_SONG_LOG=1` writes them (diagnostics).
pub fn race_frame(m: &mut Machine) {
    if !matches!(m.cd.song, Playing::Waiting | Playing::ToBeat) {
        return;
    }
    let rd = |a| unsafe { mem::rd32(m.img.link(a)) };
    let seconds = |a| f32::from_bits(rd(a)) as f64;
    // the clock that ends at [`COUNTDOWN`]: the race's, or the time until the title
    let (racing, clock) = if rd(RACE_FLAGS) & DEMO != 0 {
        let (step, company) = (rd(TITLE_STEP), f64::from_bits(rd(COMPANY) as u64 | (rd(COMPANY + 4) as u64) << 32));
        let mut left = before_title(step, seconds(TITLE_TIME), company);
        if let Some(l) = left.as_mut() {
            // the pictures count the game's steps, which are longer than the time that passes: the song
            // would have to jump after them. So while it leads up to the title they go by the time
            let now = crate::time::uptime().as_secs_f64();
            if m.cd.song == Playing::ToBeat {
                *l = (f64::from_bits(TITLE_AT.load(Ordering::Relaxed)) - now).max(0.0);
                if let Some(time) = picture_time(step, *l, company) {
                    unsafe { mem::wr32(m.img.link(TITLE_TIME), (time as f32).to_bits()) };
                }
            } else {
                TITLE_AT.store((now + *l).to_bits(), Ordering::Relaxed);
            }
        }
        (left.is_none(), COUNTDOWN - left.unwrap_or(0.0))
    } else {
        (rd(RACE_STATE) & RACING != 0, seconds(CLOCK))
    };
    let beat = if how() == Start::Beat { *BEAT.lock().unwrap() } else { None };
    // where the song has to be now
    let at = beat.map(|b| (b - COUNTDOWN + clock).max(0.0));
    if std::env::var_os("SR_SONG_LOG").is_some() {
        let c = &m.cd.song_control;
        let frame = m.glide.as_ref().map_or(0, |g| g.frames);
        crate::info!("song: {:.3} s, frame {frame}, clock {clock:.3}, at {:.3}, to be at {:.3}, {} jump(s), go {racing}", crate::time::uptime().as_secs_f64(), c.at(), at.unwrap_or(0.0), c.jumps.load(Ordering::Relaxed));
    }
    match (m.cd.song, racing) {
        (Playing::Waiting, true) => start(m, 0.0, "at the GO"),
        (Playing::Waiting, false) => {
            // (the clock's first steps are long: it catches up with the loading)
            let step = clock - f64::from_bits(LAST.swap(clock.to_bits(), Ordering::Relaxed));
            if let Some(at) = at
                && step > 0.0
                && step < 0.1
            {
                start(m, at, "before the GO");
                m.cd.song = Playing::ToBeat;
            }
        }
        (_, true) => {
            let c = &m.cd.song_control;
            crate::info!("Rally Japan's music: at the GO {:+.0} ms from its beat, set right {} time(s)", (c.at() - beat.unwrap_or(0.0)) * 1000.0, c.jumps.load(Ordering::Relaxed));
            m.cd.song = Playing::Yes;
        }
        _ => m.cd.song_control.keep(at.unwrap_or(0.0)),
    }
}

fn start(m: &mut Machine, at: f64, when: &str) {
    let Some(bytes) = FILE.lock().unwrap().clone() else { return };
    match Song::new(bytes, m.cd.song_control.clone(), at) {
        Ok(s) => {
            crate::info!("Rally Japan's music starts {when}, {at:.2} s into it (volume {} of 255)", m.cd.song_control.volume.load(Ordering::Relaxed));
            m.cd.play_song(Box::new(s));
        }
        Err(e) => crate::warn!("Rally Japan's music: {e}"),
    }
}

/// What the song does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Playing {
    #[default]
    No,
    /// For the GO.
    Waiting,
    Yes,
    /// It plays, kept with the countdown.
    ToBeat,
    /// By the pause menu's CD player.
    Paused,
}

/// What the game has to say to the song that plays, in the mixer's thread.
pub struct Control {
    /// 0-255.
    pub volume: AtomicU32,
    pub held: AtomicBool,
    /// Where it is, and where it has to go (-1: nowhere), in samples of the output.
    at: AtomicI64,
    go_to: AtomicI64,
    jumps: AtomicU32,
}

impl Default for Control {
    fn default() -> Self {
        Control { volume: AtomicU32::new(255), held: AtomicBool::new(false), at: AtomicI64::new(0), go_to: AtomicI64::new(-1), jumps: AtomicU32::new(0) }
    }
}

const RATE: f64 = sr_audio::RATE as f64;
/// The song may be this far from the clock (s): the mixer asks for it in blocks of 10 to 40 ms.
const APART: f64 = 0.06;

impl Control {
    fn at(&self) -> f64 {
        self.at.load(Ordering::Relaxed) as f64 / RATE
    }

    fn keep(&self, at: f64) {
        if (self.at() - at).abs() > APART && self.go_to.load(Ordering::Relaxed) < 0 {
            self.go_to.store((at * RATE) as i64, Ordering::Relaxed);
            self.jumps.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// How much louder than its file the song plays: to be heard over the engines about as the CD's
/// pieces were in 1997.
const LOUDER: f32 = 1.4;

/// The rate Opus is decoded at.
const FROM: i32 = 48_000;

/// Decodes the file while it plays, and starts over at its end.
struct Song {
    file: Arc<[u8]>,
    piece: Piece,
    resample: Resample,
    control: Arc<Control>,
    at: i64,
    /// Fades in, 0-1, after a start inside the song and a jump.
    fade: f32,
    fade_step: f32,
}

/// Seconds to fade in after a start inside the song; after a jump.
const FADE_IN: f64 = 0.3;
const FADE_JUMP: f64 = 0.02;

struct Piece {
    reader: OggOpusReader<Cursor<Arc<[u8]>>>,
    decoder: OpusDecoder,
    trim: Trim,
    block: Vec<f32>,
    /// What of `block` is still to be played after [`Self::skip`].
    left: std::ops::Range<usize>,
}

impl Piece {
    fn new(file: Arc<[u8]>) -> Result<Piece, String> {
        let reader = OggOpusReader::new(Cursor::new(file)).map_err(|e| e.to_string())?;
        let head = reader.head();
        if head.channel_count != 2 {
            return Err(format!("{} channel(s), not stereo", head.channel_count));
        }
        let decoder = head.decoder(FROM).map_err(|e| e.to_string())?;
        let trim = Trim::new(head, FROM, 2).map_err(|e| e.to_string())?;
        Ok(Piece { reader, decoder, trim, block: vec![0.0; MAX_PACKET_SAMPLES * 2], left: 0..0 })
    }

    /// To the sample `at` (at [`FROM`]). The decoder gets the packets just before it (each builds on
    /// the ones before); the others are only counted.
    fn skip(&mut self, at: usize) -> Option<()> {
        const BEFORE: usize = FROM as usize / 5;
        let mut from = 0;
        while from < at {
            let p = self.reader.read_packet().ok()??;
            let mut n = opus_pure::packet::samples_48k(&p.data).ok()?;
            if from + n + BEFORE >= at {
                n = self.decoder.decode(&p.data, MAX_PACKET_SAMPLES, &mut self.block).ok()?;
            }
            let kept = self.trim.keep_range(&p, n * 2);
            let next = from + kept.len() / 2;
            if next > at {
                self.left = kept.start + (at - from) * 2..kept.end;
            }
            from = next;
        }
        Some(())
    }

    /// The next stretch of sound; nothing: the end.
    fn next(&mut self) -> Option<&[f32]> {
        if !self.left.is_empty() {
            return self.block.get(std::mem::take(&mut self.left));
        }
        let p = self.reader.read_packet().ok()??;
        let n = self.decoder.decode(&p.data, MAX_PACKET_SAMPLES, &mut self.block).ok()?;
        Some(self.trim.keep(&p, &self.block[..n * 2]))
    }
}

impl Song {
    fn new(file: Arc<[u8]>, control: Arc<Control>, at: f64) -> Result<Song, String> {
        let mut s = Song { piece: Piece::new(file.clone())?, file, resample: Resample::new(), control, at: 0, fade: 1.0, fade_step: 0.0 };
        s.go(at, FADE_IN)?;
        s.control.go_to.store(-1, Ordering::Relaxed);
        s.control.jumps.store(0, Ordering::Relaxed);
        Ok(s)
    }

    fn go(&mut self, at: f64, fade: f64) -> Result<(), String> {
        let mut p = Piece::new(self.file.clone())?;
        if at > 0.0 {
            p.skip((at * FROM as f64) as usize).ok_or("it ends before that")?;
            (self.fade, self.fade_step) = (0.0, (1.0 / (fade * RATE)) as f32);
        }
        (self.piece, self.resample, self.at) = (p, Resample::new(), (at * RATE) as i64);
        self.control.at.store(self.at, Ordering::Relaxed);
        Ok(())
    }
}

impl sr_audio::Stream for Song {
    fn read(&mut self, out: &mut [f32]) -> usize {
        if self.control.held.load(Ordering::Relaxed) {
            out.fill(0.0);
            return out.len() / 2;
        }
        let to = self.control.go_to.load(Ordering::Relaxed);
        if to >= 0 {
            // (past the end: it plays on where it is)
            let _ = self.go(to as f64 / RATE, FADE_JUMP);
            self.control.go_to.store(-1, Ordering::Relaxed);
        }
        let gain = self.control.volume.load(Ordering::Relaxed) as f32 / 255.0 * LOUDER;
        let mut empty = 0;
        for (f, o) in out.chunks_exact_mut(2).enumerate() {
            let s = loop {
                if let Some(s) = self.resample.next() {
                    break s;
                }
                match self.piece.next() {
                    Some(b) => {
                        empty = if b.is_empty() { empty + 1 } else { 0 };
                        self.resample.push(b);
                    }
                    // the end: from the beginning
                    None => {
                        empty += 100;
                        let Ok(p) = Piece::new(self.file.clone()) else { return f };
                        (self.piece, self.at) = (p, 0);
                    }
                }
                // (a file without any sound)
                if empty > 1000 {
                    return f;
                }
            };
            self.fade = (self.fade + self.fade_step).min(1.0);
            o[0] = s[0] * gain * self.fade;
            o[1] = s[1] * gain * self.fade;
            self.at += 1;
        }
        self.control.at.store(self.at, Ordering::Relaxed);
        out.len() / 2
    }
}

/// 48000 -> 44100 Hz: 147 places between two samples, each with its own windowed sinc.
struct Resample {
    /// Stereo frames; the first belongs to the place `at` / 147 before the next output's window.
    input: Vec<[f32; 2]>,
    first: usize,
    at: usize,
    taps: Vec<[f32; TAPS]>,
}
const TAPS: usize = 32;
/// 48000 : 44100 = 160 : 147.
const UP: usize = 147;
const DOWN: usize = 160;

impl Resample {
    fn new() -> Resample {
        let cut = 0.45 * 2.0 * UP as f64 / DOWN as f64 / 0.9 * 0.96; // of the input's half rate
        let taps = (0..UP)
            .map(|p| {
                let mut t = [0f64; TAPS];
                for (k, v) in t.iter_mut().enumerate() {
                    let x = k as f64 - (TAPS / 2 - 1) as f64 - p as f64 / UP as f64;
                    let sinc = if x.abs() < 1e-9 { cut } else { (std::f64::consts::PI * cut * x).sin() / (std::f64::consts::PI * x) };
                    let w = std::f64::consts::PI * x / (TAPS / 2) as f64;
                    *v = sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos());
                }
                let sum: f64 = t.iter().sum();
                t.map(|v| (v / sum) as f32)
            })
            .collect();
        Resample { input: vec![[0.0; 2]; TAPS / 2 - 1], first: 0, at: 0, taps }
    }

    fn push(&mut self, b: &[f32]) {
        self.input.drain(..self.first);
        self.first = 0;
        self.input.extend(b.chunks_exact(2).map(|s| [s[0], s[1]]));
    }

    fn next(&mut self) -> Option<[f32; 2]> {
        let w = self.input.get(self.first..self.first + TAPS)?;
        let mut o = [0f32; 2];
        for (s, t) in w.iter().zip(&self.taps[self.at]) {
            o[0] += s[0] * t;
            o[1] += s[1] * t;
        }
        self.at += DOWN;
        self.first += self.at / UP;
        self.at %= UP;
        Some(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_audio::Stream;

    #[test]
    fn until_the_title() {
        let left = |step, time| before_title(step, time, 3.5);
        assert_eq!([left(0, 0.0), left(1, 0.0), left(1, 3.5), left(2, 0.0), left(2, 3.0)], [7.0, 7.0, 3.5, 3.5, 0.5].map(Some));
        assert_eq!([left(3, 1.0), left(4, 0.0)], [None; 2]);
        for (step, time) in [(1, 0.0), (1, 2.0), (2, 0.0), (2, 3.25)] {
            assert_eq!(picture_time(step, left(step, time).unwrap(), 3.5), Some(time));
        }
        // the next picture's time has come, but not the picture
        assert_eq!(picture_time(1, 3.25, 3.5), Some(3.75));
        assert_eq!([picture_time(0, 7.0, 3.5), picture_time(3, 0.0, 3.5)], [None; 2]);
    }

    #[test]
    fn a_tone_stays_the_tone() {
        for (hz, low, high) in [(1000.0, 0.995, 1.005), (15_000.0, 0.9, 1.01)] {
            let mut r = Resample::new();
            let tone: Vec<f32> = (0..48_000).flat_map(|i| [(i as f64 * hz / 48_000.0 * std::f64::consts::TAU).sin() as f32; 2]).collect();
            tone.chunks(1920).for_each(|b| r.push(b));
            let out: Vec<f32> = std::iter::from_fn(|| r.next()).map(|s| s[0]).collect();
            assert!((44_050..=44_100).contains(&out.len()), "{}", out.len());
            // against the tone at the new rate
            let (mut s, mut c) = (0.0, 0.0);
            for (i, v) in out.iter().enumerate().skip(1000).take(40_000) {
                let a = i as f64 * hz / 44_100.0 * std::f64::consts::TAU;
                s += *v as f64 * a.sin();
                c += *v as f64 * a.cos();
            }
            let level = (s * s + c * c).sqrt() / 20_000.0;
            assert!(level > low && level < high, "{hz}: {level}");
        }
    }

    /// The song of the repository: stereo, about as long as it is, and it starts over.
    #[test]
    fn the_song_plays_again_and_again() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tracks/rally_japan.opus");
        let bytes: Arc<[u8]> = std::fs::read(path).unwrap().into();
        let mut song = Song::new(bytes.clone(), Arc::default(), 0.0).unwrap();
        let mut all = Vec::new();
        let mut buf = vec![0f32; 4410 * 2];
        let length = 192.36;
        while all.len() < ((length + 20.0) * 88_200.0) as usize {
            assert_eq!(song.read(&mut buf), 4410);
            all.extend_from_slice(&buf);
        }
        // from inside, and after a jump, it is the same as played through
        // (at a time that is a whole sample at both rates)
        let control = Arc::<Control>::default();
        for jump in [false, true] {
            let mut song = Song::new(bytes.clone(), control.clone(), if jump { 2.0 } else { 10.56 }).unwrap();
            if jump {
                control.keep(10.56);
            }
            song.read(&mut buf);
            let from = control.at();
            assert!((from - 10.66).abs() < 1e-3, "{from}");
            // (past the fade)
            (0..5).for_each(|_| assert_eq!(song.read(&mut buf), 4410));
            let k = ((from + 0.4) * 44_100.0) as usize;
            let differs = |shift: usize| buf.iter().zip(&all[2 * (k + shift - 50)..]).map(|(a, b)| (a - b).abs()).sum::<f32>();
            let best = (0..100).min_by(|&a, &b| differs(a).total_cmp(&differs(b))).unwrap();
            assert!((best as i32 - 50).abs() <= 2 && differs(best) < 0.1 * buf.iter().map(|v| v.abs()).sum::<f32>(), "{jump}: {best} {}", differs(best));
        }
        // the start again: the shift at which it is the same as at the beginning
        let head = &all[88_200..88_200 * 3];
        let near = (length * 44_100.0) as usize;
        let differs = |shift: usize| head.iter().zip(&all[88_200 + 2 * shift..]).step_by(7).map(|(a, b)| (a - b).abs() as f64).sum::<f64>();
        let best = (near - 3000..near + 3000).min_by(|&a, &b| differs(a).total_cmp(&differs(b))).unwrap();
        assert!(differs(best) < 0.2 * differs(best + 500), "it does not start over");
        assert!((best as f64 / 44_100.0 - length).abs() < 0.05, "{}", best as f64 / 44_100.0);
        // no hole at the seam longer than the game leaves with the CD
        let quiet = all.chunks_exact(882).map(|c| c.iter().all(|v| v.abs() < 1e-4)).collect::<Vec<_>>();
        let longest = quiet.split(|q| !q).map(|r| r.len()).max().unwrap();
        assert!(longest < 40, "{longest} x 10 ms of silence");
    }
}
