//! HMI SOS 4 digital audio API, replaced at API level (like Glide).
//!
//! The original library loads a sound-card driver from `HMIDRV.386`, and that driver mixes
//! the active voices into a DMA buffer from a 120 Hz timer service. Here the same API is
//! implemented on the native mixer: the game's own sample data, volumes, pans and rates
//! are played as they are, mixed at 44.1 kHz.
//!
//! Voices are the 0F0h-byte sample records the game builds (`ba414`) and passes to
//! `sosDIGIStartSample`; the handle is a voice slot index, as in the original (`d88cd`).
//! Calling convention: Watcom register calls (EAX, EDX, EBX, ECX), result in EAX.
//! Names follow the HMI SOS 4 API where the function's role is verified from its code.

use std::sync::Arc;

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

const SOS_NO_ERROR: u32 = 0;
const SOS_INVALID_HANDLE: u32 = 10;
const VOICES: usize = 32;

/// Sample record fields (offsets into the 0F0h-byte record). Set by the game in `ba414`
/// from its sound list and by `d88cd`; meanings checked against the records and data
/// the game actually plays (rates 9200-11025 Hz, 8-bit unsigned mono data).
pub mod rec {
    pub const DATA: u32 = 0x00;
    pub const CURRENT: u32 = 0x04; // = DATA when started
    pub const SIZE: u32 = 0x0c; // bytes
    pub const ID: u32 = 0x1c; // the game's sample ID
    pub const HANDLE: u32 = 0x28;
    pub const VOLUME: u32 = 0x2c; // left << 16 | right, 0..7FFFh
    pub const LOOPS: u32 = 0x30; // -1 = loop until stopped (engines), 0 = once
    pub const RATE: u32 = 0x34; // Hz
    pub const BITS: u32 = 0x38; // 8 or 16
    pub const CHANNELS: u32 = 0x3c; // 1 or 2
    pub const FORMAT: u32 = 0x40; // 8000h = unsigned samples (game sets it unless told otherwise)
    pub const PAN: u32 = 0x44; // 0..FFFFh, 8000h = center
    pub const BASE: u32 = 0xa8; // the sound list's own volume, 0..7FFFh (a sound in the world: at distance 0)
}

/// Convert sample data to interleaved floats.
fn decode(bytes: &[u8], bits: u32, unsigned: bool) -> Vec<f32> {
    if bits == 16 {
        bytes
            .chunks_exact(2)
            .map(|c| {
                let v = u16::from_le_bytes([c[0], c[1]]);
                let v = if unsigned { v as i32 - 0x8000 } else { v as i16 as i32 };
                v as f32 / 32768.0
            })
            .collect()
    } else {
        bytes.iter().map(|&b| if unsigned { (b as f32 - 128.0) / 128.0 } else { b as i8 as f32 / 128.0 }).collect()
    }
}

struct Voice {
    record: [u8; 0xf0],
    audio_id: u32,
    /// Deterministic mode: frames played so far by virtual time, when last counted, and
    /// the sample's length in frames.
    vpos: std::cell::Cell<f64>,
    vlast: std::cell::Cell<std::time::Duration>,
    frames: u64,
    /// The sample's own loudness (root mean square, 1 = full scale).
    rms: f32,
    /// What the balance of a race makes of the game's volume (`balance`).
    gain: f32,
    stopped: bool,
}

impl Voice {
    fn field(&self, off: u32) -> u32 {
        u32::from_le_bytes(self.record[off as usize..off as usize + 4].try_into().unwrap())
    }
    fn set_field(&mut self, off: u32, v: u32) {
        if off == rec::RATE {
            self.advance();
        }
        self.record[off as usize..off as usize + 4].copy_from_slice(&v.to_le_bytes());
    }
    /// Deterministic mode: count the frames played since the last call at the current rate.
    fn advance(&self) {
        let now = crate::time::uptime();
        let dt = now.saturating_sub(self.vlast.get()).as_secs_f64();
        self.vpos.set(self.vpos.get() + dt * self.field(rec::RATE).max(1) as f64);
        self.vlast.set(now);
    }
    fn playing_virtual(&self) -> bool {
        self.advance();
        !self.stopped && (self.field(rec::LOOPS) == u32::MAX || (self.vpos.get() as u64) < self.frames)
    }
}

pub struct Digi {
    audio: Option<sr_audio::Audio>,
    voices: Vec<Option<Voice>>,
    master: u32,
    /// Sample data converted to float and its loudness, by (data address, size).
    cache: std::collections::HashMap<(u32, u32, u32, bool, u64), (Arc<Vec<f32>>, f32)>,
    pub starts: u64,
    logged: u32,
}

impl Digi {
    pub fn new(audio: Option<sr_audio::Audio>) -> Digi {
        Digi { audio, voices: (0..VOICES).map(|_| None).collect(), master: 0x7fff, cache: Default::default(), starts: 0, logged: 0 }
    }

    fn playing(&self, h: usize) -> bool {
        if crate::time::deterministic() {
            return self.voices[h].as_ref().is_some_and(|v| v.playing_virtual());
        }
        match (&self.voices[h], &self.audio) {
            (Some(v), Some(a)) => a.is_playing(v.audio_id),
            _ => false,
        }
    }

    fn gains(&self, v: &Voice) -> (f32, f32) {
        let vol = v.field(rec::VOLUME);
        let m = (self.master & 0x7fff) as f32 / 32767.0;
        let l = ((vol >> 16) & 0x7fff) as f32 / 32767.0 * m;
        let r = (vol & 0x7fff) as f32 / 32767.0 * m;
        let pan = (v.field(rec::PAN) & 0xffff) as f32;
        let pl = ((65535.0 - pan) / 32768.0).min(1.0);
        let pr = (pan / 32768.0).min(1.0);
        (l * pl * v.gain, r * pr * v.gain)
    }

    fn update(&self, h: usize) {
        if let (Some(v), Some(a)) = (&self.voices[h], &self.audio) {
            let (l, r) = self.gains(v);
            let rate = v.field(rec::RATE).max(1);
            a.update_voice(v.audio_id, |x| {
                x.left = l;
                x.right = r;
                x.rate = rate;
            });
        }
    }
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
}

fn handle(f: &HookFrame) -> Option<usize> {
    let h = f.edx as usize;
    (h < VOICES).then_some(h)
}

/// `d6c89 sosDIGIInitSystem`, `d6ce5 sosDIGIUnInitSystem`, `d74b3 sosDIGIUnInitDriver`,
/// and the card-detection calls: nothing to do on the native mixer.
pub fn ok(_m: &mut Machine, f: &mut HookFrame, name: u32) -> HookResult {
    crate::debug!("SOS digital: {} -> ok", NAMES.get(name as usize).copied().unwrap_or("?"));
    f.eax = SOS_NO_ERROR;
    HookResult::Return(0)
}

pub const NAMES: &[&str] = &[
    "sosDIGIInitSystem",
    "sosDIGIUnInitSystem",
    "sosDIGIUnInitDriver",
    "sosDetectInitSystem",
    "sosDetectGetSettings",
    "sosDetectUnInitSystem",
    "detection da2bf",
    "detection da4fc",
    "detection da70d",
    "detection da145",
    "detection da88d",
];

/// `d7005 sosDIGIInitDriver(&driver_info, &handle)`: driver 0. The driver's timer service
/// pointer (`info + 108h`, registered by the game at 120 Hz) gets a plain `ret`.
pub fn init_driver(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    let (info, out) = (f.eax, f.edx);
    let ret = m.arena.ret_gadget(0);
    unsafe {
        mem::wr32(out, 0);
        mem::wr32(info + 0x108, ret);
    }
    crate::info!(
        "sosDIGIInitDriver: device {:#x}, rate {} Hz, buffer {:#x} -> native mixer{}",
        unsafe { mem::rd32(info) },
        unsafe { mem::rd32(info + 4) },
        unsafe { mem::rd32(info + 0x44) },
        if m.digi.audio.is_some() { "" } else { " (no audio output)" }
    );
    f.eax = SOS_NO_ERROR;
    HookResult::Return(0)
}

/// `d8267 sosDIGISetMasterVolume(driver, volume)` -> previous volume.
pub fn set_master_volume(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    if crate::interp::in_extra_draw() {
        f.eax = SOS_NO_ERROR;
        return HookResult::Return(0);
    }
    let old = m.digi.master;
    m.digi.master = f.edx & 0x7fff;
    for h in 0..VOICES {
        m.digi.update(h);
    }
    f.eax = old;
    HookResult::Return(0)
}

/// `d88cd sosDIGIStartSample(driver, &record)` -> handle, or -1 if no voice is free.
pub fn start_sample(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    if crate::interp::in_extra_draw() {
        f.eax = u32::MAX;
        return HookResult::Return(0);
    }
    let src = f.edx;
    let d = &mut m.digi;
    let Some(h) = (0..VOICES).find(|&h| !d.playing(h)) else {
        f.eax = u32::MAX;
        return HookResult::Return(0);
    };
    let mut record = [0u8; 0xf0];
    record.copy_from_slice(unsafe { mem::slice(src, 0xf0) });
    let mut v = Voice { record, audio_id: 0, vpos: Default::default(), vlast: std::cell::Cell::new(crate::time::uptime()), frames: 0, rms: 0.0, gain: 1.0, stopped: false };
    v.set_field(rec::CURRENT, v.field(rec::DATA));
    v.set_field(rec::HANDLE, h as u32);
    let (data, size, rate) = (v.field(rec::DATA), v.field(rec::SIZE), v.field(rec::RATE));
    let bits = if v.field(rec::BITS) == 16 { 16 } else { 8 };
    let channels = if v.field(rec::CHANNELS) == 2 { 2 } else { 1 };
    let unsigned = v.field(rec::FORMAT) & 0x8000 != 0;
    v.frames = size as u64 / (bits as u64 / 8 * channels as u64).max(1);
    let loops = v.field(rec::LOOPS);
    d.starts += 1;
    if d.logged < 48 {
        d.logged += 1;
        let words: Vec<String> = (0..0x50).step_by(4).map(|o| format!("{:x}", v.field(o))).collect();
        let head = if data != 0 && size > 0 { unsafe { mem::slice(data, size.min(16)) }.to_vec() } else { Vec::new() };
        crate::info!("sosDIGIStartSample -> {h}: record [{}] +a8={:x} data {:02x?}", words.join(" "), v.field(0xa8), head);
    }
    if data != 0 && size > 0 && size < 64 << 20 {
        // the game may load another sample at the same address: key on the bytes too
        let bytes = unsafe { mem::slice(data, size) };
        let key = (data, size, bits, unsigned, fnv(bytes));
        let (pcm, rms) = d
            .cache
            .entry(key)
            .or_insert_with(|| {
                let pcm = decode(bytes, bits, unsigned);
                let rms = (pcm.iter().map(|x| x * x).sum::<f32>() / pcm.len().max(1) as f32).sqrt();
                (Arc::new(pcm), rms)
            })
            .clone();
        v.rms = rms;
        if let Some(a) = &d.audio {
            if loops != 0 && loops != u32::MAX {
                crate::debug!("sample {:#x}: loop count {loops} played once", v.field(rec::ID));
            }
            let (l, r) = d.gains(&v);
            v.audio_id = a.play(sr_audio::Voice {
                id: 0,
                samples: pcm,
                channels,
                rate: rate.max(1),
                pos: 0.0,
                left: l,
                right: r,
                looping: loops == u32::MAX,
            });
        }
    }
    if let Some(old) = d.voices[h].take() {
        if let Some(a) = &d.audio {
            a.stop(old.audio_id);
        }
    }
    d.voices[h] = Some(v);
    f.eax = h as u32;
    HookResult::Return(0)
}

/// How loud the player's own engine is at distance 0 (root mean square, 1 = full scale).
const OWN_ENGINE: f32 = 0.42;
/// The other cars' engines and the sounds along the track (crowds, ...), against the game's own.
const OTHER_ENGINES: f32 = 0.375;
const TRACK_SOUNDS: f32 = 0.45;

/// The balance of a race: the player's engine stands out.
///
/// The game plays a sound in the world at `list volume x (1 - distance / 50000)^2` of the camera
/// (`ba618`), so a car 10 m away is as loud as the player's own, five of them drown it, and the
/// list's volumes make some cars half as loud as others to the one who drives them. Here the
/// player's engine has one loudness whatever the car, and the rest steps back. No louder than that,
/// or the music is lost in it (the CD's pieces are at about 0.17).
fn balance(source: Source, rms: f32, base: u32) -> f32 {
    match source {
        Source::Own => (OWN_ENGINE / (rms * (base & 0x7fff) as f32 / 32767.0).max(1e-3)).clamp(0.75, 4.0),
        Source::OtherCar => OTHER_ENGINES,
        Source::Track => TRACK_SOUNDS,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    Own,
    OtherCar,
    Track,
}

/// The cars' engines are the channels 0-5 (the car's number), the sounds along the track start
/// at 9 (`35ecd`). In a split screen race both cars are a player's.
fn source(channel: u32, player: u32, two_players: bool) -> Source {
    match channel {
        c if c == player || (two_players && c < 2) => Source::Own,
        0..=5 => Source::OtherCar,
        _ => Source::Track,
    }
}

/// `ba618(sound object, &{channel, position, ...})`: places a sound in the world. The channel's
/// voice handle is at +6164h.
fn place_sound(m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    let channel = unsafe { mem::rd32(f.edx) };
    if channel < 64 {
        let player = unsafe { mem::rd32(m.img.link(PLAYER_CAR)) };
        let two = unsafe { mem::rd32(m.img.link(RACE_FLAGS)) } & 0x40 != 0;
        let h = unsafe { mem::rd32(f.eax + 0x6164 + channel * 4) } as usize;
        if let Some(v) = m.digi.voices.get_mut(h).and_then(|v| v.as_mut()) {
            v.gain = balance(source(channel, player, two), v.rms, v.field(rec::BASE));
        }
    }
    HookResult::Resume(tramp)
}
const PLAYER_CAR: u32 = 0x131494;
const RACE_FLAGS: u32 = 0x1436dc;

/// `d8a4b sosDIGIStopSample(driver, handle)`.
pub fn stop_sample(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    if crate::interp::in_extra_draw() {
        f.eax = SOS_NO_ERROR;
        return HookResult::Return(0);
    }
    let d = &mut m.digi;
    f.eax = match handle(f) {
        Some(h) => {
            if let (Some(v), Some(a)) = (&d.voices[h], &d.audio) {
                a.stop(v.audio_id);
            }
            // (deterministic mode counts by itself: a stopped loop was taken for playing)
            if let Some(v) = d.voices[h].as_mut() {
                v.stopped = true;
            }
            SOS_NO_ERROR
        }
        None => SOS_INVALID_HANDLE,
    };
    HookResult::Return(0)
}

/// `d8826 sosDIGISampleDone(driver, handle)` -> 1 when the voice has finished.
pub fn sample_done(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    f.eax = match handle(f) {
        Some(h) => (!m.digi.playing(h)) as u32,
        None => SOS_INVALID_HANDLE,
    };
    HookResult::Return(0)
}

/// `d86f8 sosDIGIGetSampleID(driver, handle)` -> the record's ID (kept after it ends).
pub fn get_sample_id(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    f.eax = match handle(f).and_then(|h| m.digi.voices[h].as_ref()) {
        Some(v) => v.field(rec::ID),
        None => SOS_INVALID_HANDLE,
    };
    HookResult::Return(0)
}

/// Set (`arg` = field offset) or get (`arg | 0x8000_0000`) one voice field:
/// `d82a0 / d8328` volume, `d848a / d8510` pan, `d8586 / d860c` rate.
pub fn voice_field(m: &mut Machine, f: &mut HookFrame, arg: u32) -> HookResult {
    if crate::interp::in_extra_draw() {
        f.eax = SOS_NO_ERROR;
        return HookResult::Return(0);
    }
    let get = arg & 0x8000_0000 != 0;
    let off = arg & 0xff;
    let Some(h) = handle(f) else {
        f.eax = SOS_INVALID_HANDLE;
        return HookResult::Return(0);
    };
    let d = &mut m.digi;
    f.eax = match d.voices[h].as_mut() {
        Some(v) if get => v.field(off),
        Some(v) => {
            v.set_field(off, f.ebx);
            d.update(h);
            SOS_NO_ERROR
        }
        None => SOS_INVALID_HANDLE,
    };
    HookResult::Return(0)
}

fn log_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SR_SOUND_LOG").is_some())
}

/// `SR_SOUND_LOG=1` (diagnostics): what plays at a race's frame, per voice its id, volume
/// (left, right, of 7FFFh), pan, rate, and how loud it comes out (its samples' level x gain,
/// in thousandths of full scale).
pub fn log(m: &Machine) {
    let frame = m.glide.as_ref().map_or(0, |g| g.frames);
    if !log_on() || frame % 8 != 0 {
        return;
    }
    let mut s = String::new();
    for h in (0..VOICES).filter(|&h| m.digi.playing(h)) {
        let Some(v) = &m.digi.voices[h] else { continue };
        let (vol, (l, r)) = (v.field(rec::VOLUME), m.digi.gains(v));
        s += &format!(" | {:x} vol {} {} pan {:x} rate {} loud {:.1} {:.1}", v.field(rec::ID), vol >> 16, vol & 0xffff, v.field(rec::PAN), v.field(rec::RATE), 1000.0 * v.rms * l, 1000.0 * v.rms * r);
    }
    crate::info!("sound log {frame} master {}{s}", m.digi.master);
}

/// Install the digital API replacement (link addresses of `STRT3FX.EXE`).
pub fn install(m: &mut Machine) -> Result<(), String> {
    const P5: &[u8] = &[0x53, 0x51, 0x56, 0x57, 0x55]; // push ebx, ecx, esi, edi, ebp
    const P5D: &[u8] = &[0x53, 0x51, 0x52, 0x56, 0x57]; // push ebx, ecx, edx, esi, edi
    const P6: &[u8] = &[0x51, 0x56, 0x57, 0x55, 0x89, 0xe5]; // push ecx, esi, edi, ebp; mov ebp, esp
    m.install_observer("sound in the world", 0xba618, place_sound)?;
    m.install_hook_arg("sosDIGIInitSystem", 0xd6c89, P5, ok, 0)?;
    m.install_hook_arg("sosDIGIUnInitSystem", 0xd6ce5, P5D, ok, 1)?;
    m.install_hook_arg("sosDIGIUnInitDriver", 0xd74b3, P6, ok, 2)?;
    m.install_hook_arg("sosDetectInitSystem", 0xd9cf9, P5D, ok, 3)?;
    m.install_hook_arg("sosDetectGetSettings", 0xd9ece, P5, ok, 4)?;
    m.install_hook_arg("sosDetectUnInitSystem", 0xd9e46, P5D, ok, 5)?;
    // the rest of the detection interface used by the game's setup switch (baf34);
    // the device is fixed by SETUP.CFG, nothing is probed
    m.install_hook_arg("detection da2bf", 0xda2bf, P5D, ok, 6)?;
    m.install_hook_arg("detection da4fc", 0xda4fc, P5D, ok, 7)?;
    m.install_hook_arg("detection da70d", 0xda70d, P5D, ok, 8)?;
    m.install_hook_arg("detection da145", 0xda145, P5, ok, 9)?;
    m.install_hook_arg("detection da88d", 0xda88d, P5D, ok, 10)?;
    m.install_hook("sosDIGIInitDriver", 0xd7005, P5, init_driver)?;
    m.install_hook("sosDIGISetMasterVolume", 0xd8267, P5, set_master_volume)?;
    m.install_hook("sosDIGIStartSample", 0xd88cd, P5, start_sample)?;
    m.install_hook("sosDIGIStopSample", 0xd8a4b, P5, stop_sample)?;
    m.install_hook("sosDIGISampleDone", 0xd8826, P5, sample_done)?;
    m.install_hook("sosDIGIGetSampleID", 0xd86f8, P5, get_sample_id)?;
    m.install_hook_arg("sosDIGISetSampleVolume", 0xd82a0, P6, voice_field, rec::VOLUME)?;
    m.install_hook_arg("sosDIGIGetSampleVolume", 0xd8328, P5, voice_field, rec::VOLUME | 0x8000_0000)?;
    m.install_hook_arg("sosDIGISetPanLocation", 0xd848a, P6, voice_field, rec::PAN)?;
    m.install_hook_arg("sosDIGIGetPanLocation", 0xd8510, P5, voice_field, rec::PAN | 0x8000_0000)?;
    m.install_hook_arg("sosDIGISetSampleRate", 0xd8586, P6, voice_field, rec::RATE)?;
    m.install_hook_arg("sosDIGIGetSampleRate", 0xd860c, P5, voice_field, rec::RATE | 0x8000_0000)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_engine_stands_out() {
        // the samples' loudness and the list's volume, as measured in a race
        for (rms, base) in [(0.684, 16500), (0.485, 11300), (0.608, 15000), (0.764, 24000), (0.885, 13500)] {
            let engine = |s| rms * base as f32 / 32767.0 * balance(s, rms, base);
            assert!((engine(Source::Own) - OWN_ENGINE).abs() < 0.01, "{}", engine(Source::Own));
            assert!(engine(Source::OtherCar) < 0.6 * OWN_ENGINE);
        }
        assert_eq!(balance(Source::Own, 0.0, 0), 4.0); // silence stays finite
    }

    #[test]
    fn whose_sound_it_is() {
        assert_eq!(source(0, 5, false), Source::OtherCar);
        assert_eq!(source(5, 5, false), Source::Own);
        assert_eq!((source(0, 0, true), source(1, 0, true)), (Source::Own, Source::Own));
        assert_eq!(source(9, 0, false), Source::Track);
    }
}
