//! Sun shading of a new track's buildings (`sr_track::sun`; `docs/06-track-editor.md`, "Sun
//! shading"): once, when the native renderer's scene is made from a loaded track, the objects
//! that the track's table `MAP<n>SUN.SR` names get their own copy of their mesh, with the way
//! each corner faces in its vertex colour and `Combine::Sunlit` materials, which the renderer
//! lights by `FrameData::sun`. A track without the table (the seven original ones) keeps its
//! scene as it is.
//!
//! The light is one for the whole track, or keyed at places along the road: then it turns from the
//! one key to the next with the way the view's car has driven of the lap ([`for_view`]).
//!
//! In the track editor's game the light is made while driving ([`key`]):
//!
//! * Page Up / Page Down turn it around, Home / End move it up and down, F6 / F5 (or + and - of the
//!   number pad) make it stronger and weaker.
//! * Insert keeps it at this place of the road as a key (again within [`SAME`]: the key's new
//!   light); Delete takes back a change that is not kept yet, else the key that is here.
//! * On a track with keys a change holds, wherever the car drives, until one of the two; without
//!   keys it is the whole track's at once.
//!
//! What is chosen is kept in `<data>\\track-editor\\light.txt` ([`Kept`]) and used again for every
//! scene Maya sends, until the scene itself comes with another light. *Save to game* puts it into
//! the track.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sr_scene::{Combine, Mesh, SceneData, SunLight};
use sr_track::sun::{HEIGHTS, Key, Light, STRENGTHS, Sun, Weather, keys_text, parse_keys, parse_sun, sun_text};

use crate::{Machine, mem};

/// The race track's table, if it has one.
pub fn load(m: &Machine) -> Option<Sun> {
    let (entry, table) = crate::tunnels::own_table(m, "SUN")?;
    Sun::parse(&table).map_err(|e| crate::warn!("sun: {entry}: {e}")).ok()
}

/// A key set within this many metres of another one takes its place.
const SAME: f32 = 8.0;
/// Delete takes the nearest key away when it is within this many metres of road.
const REACH: f32 = 60.0;

/// The race track's light.
struct State {
    sun: Sun,
    /// The track's own settings `sun` and `light`.
    own: [String; 2],
    /// Metres of road round the lap.
    length: f32,
    /// Changed by hand on a track with keys, and not kept at a place yet.
    held: Option<Light>,
    /// The main view's car: its place (scene metres), its part of the lap.
    here: Option<([f32; 2], f32)>,
    /// Shown in the window for a moment.
    said: Option<(Instant, String)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What was chosen in the game, for settings `sun` and `light` that a track comes with: each is
/// used while the track's own is the same as then.
#[derive(Debug, Default, PartialEq)]
struct Kept {
    sun: Option<(String, String)>,
    light: Option<(String, String)>,
}

impl Kept {
    fn parse(text: &str) -> Kept {
        let line = |name: &str| {
            let (own, chosen) = text.lines().find_map(|l| l.strip_prefix(name))?.split_once("->")?;
            Some((own.trim().to_string(), chosen.trim().to_string()))
        };
        Kept { sun: line("sun:"), light: line("light:") }
    }

    fn text(own: &[String; 2], sun: &str, light: &str) -> String {
        format!("sun: {} -> {sun}\nlight: {} -> {light}\n", own[0], own[1])
    }

    fn sun(&self, own: &str) -> Option<(Light, f32)> {
        parse_sun(&self.sun.as_ref().filter(|(o, _)| o == own)?.1)
    }

    fn light(&self, own: &str) -> Option<Vec<Key>> {
        parse_keys(&self.light.as_ref().filter(|(o, _)| o == own)?.1)
    }
}

fn file() -> Option<PathBuf> {
    crate::trackedit::dir().map(|d| d.join("light.txt"))
}

fn kept() -> Kept {
    file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Kept::parse(&t)).unwrap_or_default()
}

/// The scene's settings `sun` and `light` as they were made in the track editor's game; `None`
/// when they are the scene's own still.
pub fn chosen_settings(sun: &str, light: Option<&str>) -> Option<(String, String)> {
    chosen(&kept(), sun, light)
}

fn chosen(kept: &Kept, sun: &str, light: Option<&str>) -> Option<(String, String)> {
    let (own, dark) = parse_sun(sun)?;
    let own = [sun_text(&own, dark), keys_text(&light.and_then(parse_keys).unwrap_or_default())];
    let sun = kept.sun(&own[0]).map_or(own[0].clone(), |(l, d)| sun_text(&l, d));
    let light = kept.light(&own[1]).map_or(own[1].clone(), |k| keys_text(&k));
    (sun != own[0] || light != own[1]).then_some((sun, light))
}

impl State {
    fn new(mut sun: Sun, kept: &Kept, line: &[[f64; 2]]) -> State {
        let own = [sun_text(&sun.light, sun.dark), keys_text(&sun.keys)];
        if let Some((light, dark)) = kept.sun(&own[0]) {
            (sun.light, sun.dark) = (light, dark);
        }
        if let Some(keys) = kept.light(&own[1]) {
            sun.keys = keys;
        }
        // the road may have been moved since: each key at the part of the lap nearest to its place
        for k in &mut sun.keys {
            if let Some(part) = crate::keepcar::part_of(line, [-k.at[0] as f64 * METRE, k.at[1] as f64 * METRE], k.part as f64) {
                k.part = part as f32;
            }
        }
        sun.keys.sort_by(|a, b| a.part.total_cmp(&b.part));
        let length: f64 = (0..line.len()).map(|i| (line[i], line[(i + 1) % line.len()])).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum();
        State { sun, own, length: (length / METRE) as f32, held: None, here: None, said: None }
    }

    /// The light for a car at `part` of the lap.
    fn at(&self, part: f32) -> Light {
        self.held.unwrap_or_else(|| self.sun.light_at(part))
    }

    /// Metres of road between two parts of the lap.
    fn apart(&self, a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(1.0);
        d.min(1.0 - d) * self.length
    }

    /// The nearest key to `part`: which, and how far.
    fn nearest(&self, part: f32) -> Option<(usize, f32)> {
        (0..self.sun.keys.len()).map(|i| (i, self.apart(self.sun.keys[i].part, part))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The light of the main view.
    fn now(&self) -> Light {
        self.here.map_or(self.held.unwrap_or(self.sun.light), |h| self.at(h.1))
    }

    fn say(&mut self, text: String) {
        crate::info!("sun: {text}");
        self.said = Some((Instant::now(), text));
    }

    fn change(&mut self, by: impl Fn(&mut Light)) {
        let now = self.now();
        if self.sun.keys.is_empty() {
            by(&mut self.sun.light);
        } else {
            by(self.held.get_or_insert(now));
        }
        self.said = Some((Instant::now(), String::new()));
    }

    /// Insert: the light as it is now, kept here.
    fn keep(&mut self) {
        let Some((at, part)) = self.here else { return };
        let light = self.now();
        self.held = None;
        self.sun.keys.retain(|k| {
            let d = (k.part - part).rem_euclid(1.0);
            d.min(1.0 - d) * self.length > SAME
        });
        self.sun.keys.push(Key { at, part, light });
        self.sun.keys.sort_by(|a, b| a.part.total_cmp(&b.part));
        let n = self.sun.keys.iter().position(|k| k.part == part).unwrap_or(0) + 1;
        self.say(format!("LIGHT KEY {n} OF {} SET", self.sun.keys.len()));
    }

    /// Delete: back to the keys, or without the one that is here.
    fn drop(&mut self) {
        if self.held.take().is_some() {
            return self.say("CHANGE TAKEN BACK".into());
        }
        let Some((_, part)) = self.here else { return };
        let now = self.now();
        match self.nearest(part) {
            Some((i, far)) if far <= REACH => {
                self.sun.keys.remove(i);
                if self.sun.keys.is_empty() {
                    self.sun.light = now;
                }
                self.say(format!("LIGHT KEY REMOVED, {} LEFT", self.sun.keys.len()));
            }
            Some((_, far)) => self.say(format!("NO LIGHT KEY HERE, THE NEAREST IS {far:.0} M AWAY")),
            None => self.say("NO LIGHT KEYS ON THIS TRACK".into()),
        }
    }

    fn label(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let said = self.said.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(4)).map(|(_, s)| s);
        let now = self.now();
        if said.is_some() || self.held.is_some() {
            lines.push(format!("LIGHT {:.0}  HEIGHT {:.0}  STRENGTH {:.0}%", now.bearing, now.height, now.strength * 100.0));
        }
        if self.held.is_some() {
            lines.push("INSERT: KEEP IT HERE   DELETE: TAKE IT BACK".into());
        } else if let Some(s) = said.filter(|s| !s.is_empty()) {
            lines.push(s.clone());
        } else if let Some((i, _)) = self.here.and_then(|h| self.nearest(h.1)).filter(|n| n.1 <= SAME) {
            lines.push(format!("LIGHT KEY {} OF {}", i + 1, self.sun.keys.len()));
        }
        lines
    }
}

/// Units of the game per metre of the scene.
const METRE: f64 = sr_track::geom::UNITS_PER_METRE;

/// A race track was loaded: its light, or none.
pub fn set(m: &Machine, sun: Option<&Sun>) {
    let new = sun.map(|sun| {
        let kept = if crate::trackedit::enabled() { kept() } else { Kept::default() };
        let s = State::new(sun.clone(), &kept, &crate::keepcar::line(m));
        crate::info!("sun: {} (dark {}), {} light keys on {:.0} m of road", sun_text(&s.sun.light, s.sun.dark), s.sun.dark, s.sun.keys.len(), s.length);
        s
    });
    let mut state = STATE.lock().unwrap();
    // the same track's again (a new version from Maya, another time of day): a change that is not
    // kept yet holds
    let held = state.as_ref().zip(new.as_ref()).filter(|(old, new)| old.own == new.own).and_then(|(old, _)| old.held);
    *state = new.map(|s| State { held, ..s });
}

/// How far the cars of the three view slots have driven (laps, with the part of this one), at the
/// step before and at the last one.
pub type Driven = [[f64; 2]; 3];

/// The light a view's statics are drawn in: `driven` is the view's (the game's own frame moves it
/// on; `alpha`: a frame between the last two steps).
pub fn for_view(m: &mut Machine, slot: usize, extra: bool, alpha: Option<f32>) -> SunLight {
    if STATE.lock().unwrap().is_none() {
        return SunLight::default();
    }
    let slot = slot.min(2);
    let car = crate::native::camera::followed_record(m, slot);
    if let (false, Some(car)) = (extra, car) {
        let now = crate::keepcar::driven(m, car);
        let d = &mut m.native.driven[slot];
        *d = [d[1], now];
    }
    let [a, b] = m.native.driven[slot];
    // (a car put elsewhere, the first frame: no way between)
    let part = if (b - a).abs() < 0.05 { a + (b - a) * alpha.unwrap_or(1.0) as f64 } else { b };
    let part = if part.is_finite() { part.rem_euclid(1.0) as f32 } else { 0.0 };
    let weather = match unsafe { mem::rd32(m.img.link(crate::conditions::CONDITION)) } {
        1 => Weather::Night,
        2 => Weather::Fog,
        _ => Weather::Sun,
    };
    let mut g = STATE.lock().unwrap();
    let Some(s) = g.as_mut() else { return SunLight::default() };
    let light = s.at(part);
    if slot == 0 {
        s.here = car.map(|c| crate::keepcar::body(c)).map(|p| ([(-p[0] as f64 / METRE) as f32, (p[2] as f64 / METRE) as f32], part));
    }
    scene_light(&light, s.sun.dark, weather)
}

/// The light in the renderer's words.
pub fn scene_light(light: &Light, dark: f32, weather: Weather) -> SunLight {
    let s = light.shading(dark, weather);
    SunLight { dir: s.dir, back: s.back, direct: s.direct, sky: s.sky, ground: s.ground }
}

thread_local! {
    /// The keys come from the controller (its shoulder buttons are Page Up and Page Down in the
    /// menus, and change gear in a race).
    static CONTROLLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f`, in which the controller presses keys.
pub fn from_controller<R>(f: impl FnOnce() -> R) -> R {
    CONTROLLER.set(true);
    let r = f();
    CONTROLLER.set(false);
    r
}

/// A key in the track editor's game (its scancode, `extended`: after E0h): a step per press or
/// repeat; let go of, the light is kept in the file. True: it is not the game's.
pub fn key(sc: u8, extended: bool) -> bool {
    let (up, sc) = (sc & 0x80 != 0, sc & 0x7f);
    let known = if extended { [0x49, 0x51, 0x47, 0x4f, 0x52, 0x53].contains(&sc) } else { [0x3f, 0x40, 0x4a, 0x4e].contains(&sc) };
    if !known || CONTROLLER.get() || !crate::trackedit::enabled() || !crate::japan::on() {
        return false;
    }
    let mut g = STATE.lock().unwrap();
    let Some(s) = g.as_mut() else { return false };
    if once(sc, up, Instant::now()) {
        press(s, sc);
    }
    // (a light key at once: the track may come again before the key is let go of)
    if up || matches!(sc, 0x52 | 0x53) {
        if let Some(f) = file() {
            write(&f, s);
        }
    }
    // (the game knows Page Up and the like)
    !extended || matches!(sc, 0x52 | 0x53)
}

/// Whether an event of a key counts: Insert and Delete once a press, the others also when the
/// keyboard repeats them. A key let go of in another window is not heard of; the keyboard repeats
/// after a second at most.
fn once(sc: u8, up: bool, now: Instant) -> bool {
    static DOWN: Mutex<Option<(u8, Instant)>> = Mutex::new(None);
    if !matches!(sc, 0x52 | 0x53) {
        return !up;
    }
    let before = std::mem::replace(&mut *DOWN.lock().unwrap(), (!up).then_some((sc, now)));
    !up && before.is_none_or(|(k, t)| k != sc || now.saturating_duration_since(t).as_millis() > 1200)
}

fn press(s: &mut State, sc: u8) {
    let around = |s: &mut State, by: f32| s.change(|l| l.bearing = (l.bearing.round() + by).rem_euclid(360.0));
    let height = |s: &mut State, by: f32| s.change(|l| l.height = (l.height.round() + by).clamp(*HEIGHTS.start() + 5.0, *HEIGHTS.end()));
    let strength = |s: &mut State, by: f32| s.change(|l| l.strength = (((l.strength * 20.0).round() + by) / 20.0).clamp(*STRENGTHS.start(), *STRENGTHS.end()));
    match sc {
        0x49 => around(s, 2.0),
        0x51 => around(s, -2.0),
        0x47 => height(s, 2.0),
        0x4f => height(s, -2.0),
        0x40 | 0x4e => strength(s, 1.0),
        0x3f | 0x4a => strength(s, -1.0),
        0x52 => s.keep(),
        0x53 => s.drop(),
        _ => {}
    }
}

/// What is chosen now, into the file; the one before stays beside it when it was for another
/// track's settings.
fn write(file: &std::path::Path, s: &State) {
    let text = Kept::text(&s.own, &sun_text(&s.sun.light, s.sun.dark), &keys_text(&s.sun.keys));
    let was = std::fs::read_to_string(file).unwrap_or_default();
    if was == text {
        return;
    }
    let old = Kept::parse(&was);
    let other = |k: &Option<(String, String)>, own: &str| k.as_ref().is_some_and(|(o, _)| o != own);
    if other(&old.sun, &s.own[0]) || other(&old.light, &s.own[1]) {
        let _ = std::fs::copy(file, file.with_extension("bak"));
    }
    // (the folder comes with the first scene from Maya)
    let made = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = made.and_then(|_| std::fs::write(file, text)) {
        crate::warn!("sun: the light cannot be kept: {e}");
    }
}

/// What the window shows about the light in the track editor's game.
pub fn label() -> Vec<String> {
    if !crate::japan::on() {
        return Vec::new();
    }
    STATE.lock().unwrap().as_ref().map_or_else(Vec::new, |s| s.label())
}

/// What [`shade`] added at the end of the scene's lists: what each new mesh and each new
/// material was copied from.
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    pub meshes: Vec<u32>,
    pub materials: Vec<u32>,
    pub triangles: usize,
}

/// Shades the statics whose name (per static) the sun's table has.
pub fn shade(scene: &mut SceneData, names: &[&str], sun: &Sun) -> Added {
    let mut added = Added::default();
    let picked: Vec<usize> = (0..scene.statics.len()).filter(|&i| sun.models.contains(names[i])).collect();
    // all their triangles in the world at once: a building may be several objects
    let mut tris = Vec::new();
    for &i in &picked {
        let s = &scene.statics[i];
        let mesh = &scene.meshes[s.mesh as usize];
        tris.extend(mesh.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|k| s.transform.apply(mesh.vertices[t[k] as usize].pos))));
    }
    let mut facing = sr_track::sun::normals(&tris).into_iter().flat_map(|n| n.unwrap_or([[0.0, 1.0, 0.0]; 3])).map(sr_scene::pack_normal);
    added.triangles = tris.len();
    let mut lit: HashMap<u32, u32> = HashMap::new();
    for &i in &picked {
        let from = scene.statics[i].mesh;
        let mut mesh = scene.meshes[from as usize].clone();
        colour(&mut mesh, &mut facing);
        for r in mesh.ranges.iter_mut() {
            r.material = *lit.entry(r.material).or_insert_with(|| {
                let m = scene.materials[r.material as usize].clone();
                scene.materials.push(sr_scene::Material { combine: Combine::Sunlit, ..m });
                added.materials.push(r.material);
                scene.materials.len() as u32 - 1
            });
        }
        scene.statics[i].mesh = scene.meshes.len() as u32;
        scene.meshes.push(mesh);
        added.meshes.push(from);
    }
    added
}

/// Gives each corner of the mesh the way it faces; a vertex whose corners differ is split (the
/// first keeps its place in the list).
fn colour(mesh: &mut Mesh, facing: &mut impl Iterator<Item = [u8; 3]>) {
    let mut first: Vec<Option<[u8; 3]>> = vec![None; mesh.vertices.len()];
    let mut split: HashMap<(u32, [u8; 3]), u32> = HashMap::new();
    for v in mesh.indices.iter_mut() {
        let s = facing.next().expect("a normal per corner");
        let old = *v as usize;
        if *first[old].get_or_insert(s) != s {
            *v = *split.entry((*v, s)).or_insert_with(|| {
                mesh.vertices.push(mesh.vertices[old]);
                mesh.vertices.len() as u32 - 1
            });
        }
        let c = &mut mesh.vertices[*v as usize].color;
        *c = [s[0], s[1], s[2], c[3]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_scene::{Instance, Material, MeshRange, Transform, Vertex};

    /// A box's top (facing up) and its side to the north (-z), sharing two vertices.
    fn scene() -> SceneData {
        let v = |p: [f32; 3]| Vertex { pos: p, normal: [0.0; 3], uv: [p[0], p[2]], color: [255; 4] };
        let mesh = Mesh {
            vertices: vec![v([0., 0., 0.]), v([0., 0., 300.]), v([300., 0., 300.]), v([300., 0., 0.]), v([300., -300., 0.]), v([0., -300., 0.])],
            indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5],
            ranges: vec![MeshRange { material: 0, indices: 0..6 }, MeshRange { material: 1, indices: 6..12 }],
        };
        let material = |t| Material { combine: Combine::Replace, ..Material::opaque(t) };
        let at = |x: f64| Instance::new(0, Transform::at([x, 0.0, 0.0]));
        SceneData { materials: vec![material(0), material(1)], meshes: vec![mesh], statics: vec![at(0.0), at(1000.0), at(2000.0)], ..Default::default() }
    }

    fn sun() -> Sun {
        Sun { light: light(180.0, 45.0, 1.0), dark: 0.55, keys: Vec::new(), models: ["a1house".to_string()].into() }
    }

    fn light(bearing: f32, height: f32, strength: f32) -> Light {
        Light { bearing, height, strength }
    }

    /// A square lap of 400 m.
    fn line() -> Vec<[f64; 2]> {
        [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]].map(|p| p.map(|v| v * METRE)).to_vec()
    }

    #[test]
    fn only_the_named_objects_change() {
        let (was, mut now) = (scene(), scene());
        let added = shade(&mut now, &["a0tree", "a1house", "a1house"], &sun());
        assert_eq!(added, Added { meshes: vec![0, 0], materials: vec![0, 1], triangles: 8 });
        // what was there is as it was
        assert_eq!(now.statics[0].mesh, 0);
        assert_eq!(format!("{:?}", now.meshes[0]), format!("{:?}", was.meshes[0]));
        assert_eq!(now.materials[..2], was.materials[..]);
        // the new materials differ by the light alone
        for k in 0..2 {
            assert_eq!(now.materials[2 + k], Material { combine: Combine::Sunlit, ..was.materials[k].clone() });
        }
        for s in &now.statics[1..] {
            let (m, o) = (&now.meshes[s.mesh as usize], &was.meshes[0]);
            assert_eq!(m.ranges.iter().map(|r| r.material).collect::<Vec<_>>(), [2, 3]);
            // the same triangles, the top facing up, the side north
            for (k, (&a, &b)) in m.indices.iter().zip(&o.indices).enumerate() {
                let (a, b) = (m.vertices[a as usize], o.vertices[b as usize]);
                assert_eq!((a.pos, a.uv), (b.pos, b.uv));
                assert_eq!(a.color, if k < 6 { [128, 255, 128, 255] } else { [128, 128, 0, 255] }, "{k}");
            }
            assert_eq!(m.vertices.len(), 8, "the two shared vertices are split");
        }
    }

    #[test]
    fn a_shaded_flag_still_waves() {
        let mut s = scene();
        s.materials[1].anim = Some(sr_scene::TexAnim { first: 0, count: 10, source: sr_scene::AnimSource::Phase });
        shade(&mut s, &["a0tree", "a1house", "a2house"], &sun());
        assert_eq!((s.materials[3].combine, s.materials[3].anim), (Combine::Sunlit, s.materials[1].anim));
        assert!(s.materials[2].anim.is_none());
    }

    #[test]
    fn light_keys_are_made_while_driving() {
        let mut s = State::new(sun(), &Kept::default(), &line());
        assert!((s.length - 400.0).abs() < 0.01);
        let drive = |s: &mut State, part: f32| {
            s.here = Some(([0.0, 0.0], part));
            s.at(part)
        };
        // without keys: the whole track's
        drive(&mut s, 0.1);
        (0..5).for_each(|_| press(&mut s, 0x49));
        press(&mut s, 0x40);
        assert_eq!((s.held, s.at(0.9)), (None, light(190.0, 45.0, 1.05)));
        press(&mut s, 0x52);
        assert_eq!((s.sun.keys.len(), s.label()[1].as_str()), (1, "LIGHT KEY 1 OF 1 SET"));
        // elsewhere: a change holds until it is kept or taken back
        drive(&mut s, 0.6);
        (0..10).for_each(|_| press(&mut s, 0x51));
        (0..5).for_each(|_| press(&mut s, 0x4f));
        assert_eq!(drive(&mut s, 0.7), light(170.0, 35.0, 1.05));
        assert_eq!(s.label(), ["LIGHT 170  HEIGHT 35  STRENGTH 105%", "INSERT: KEEP IT HERE   DELETE: TAKE IT BACK"]);
        press(&mut s, 0x53);
        assert_eq!((drive(&mut s, 0.7), s.sun.keys.len()), (light(190.0, 45.0, 1.05), 1));
        (0..10).for_each(|_| press(&mut s, 0x51));
        press(&mut s, 0x52);
        assert_eq!((s.held, s.sun.keys.len(), s.at(0.7)), (None, 2, light(170.0, 45.0, 1.05)));
        // between the two: between the lights
        assert_eq!(s.at(0.4), light(180.0, 45.0, 1.05));
        // again within 8 m (0.02 of this lap): the same key's new light
        drive(&mut s, 0.71);
        press(&mut s, 0x47);
        press(&mut s, 0x52);
        assert_eq!((s.sun.keys.len(), s.at(0.71).height), (2, 47.0));
        // removed only where it is
        drive(&mut s, 0.4);
        press(&mut s, 0x53);
        assert_eq!((s.sun.keys.len(), s.label()[1].as_str()), (2, "NO LIGHT KEY HERE, THE NEAREST IS 120 M AWAY"));
        for part in [0.72, 0.1] {
            drive(&mut s, part);
            press(&mut s, 0x53);
        }
        assert!(s.sun.keys.is_empty() && s.at(0.5) == light(190.0, 45.0, 1.05), "{:?}", s.sun);
    }

    #[test]
    fn insert_and_delete_do_not_repeat() {
        // Delete held down, let go, pressed again; Page Up held down
        let events = [(0x53, false), (0x53, false), (0x53, false), (0x53, true), (0x53, false), (0x53, true), (0x49, false), (0x49, false), (0x49, true)];
        let t0 = Instant::now();
        let mut ms = 0;
        let mut at = |sc, up, later: u64| {
            ms += later;
            once(sc, up, t0 + Duration::from_millis(ms))
        };
        assert_eq!(events.map(|(sc, up)| at(sc, up, 500)), [true, false, false, false, true, false, true, true, false]);
        // held down for longer than a repeat takes, then let go of in another window
        assert_eq!([0, 900, 40, 40, 5000].map(|later| at(0x52, false, later)), [true, false, false, false, true]);
        assert!(!at(0x52, true, 50) && at(0x53, false, 10) && at(0x52, false, 10));
    }

    #[test]
    fn what_was_chosen_is_used_for_the_same_track_only() {
        let mut s = State::new(sun(), &Kept::default(), &line());
        s.sun.light.strength = 1.5;
        s.sun.keys = vec![Key { at: [-100.0, 50.0], part: 0.3, light: light(90.0, 30.0, 0.8) }];
        let kept = Kept::parse(&Kept::text(&s.own, &sun_text(&s.sun.light, s.sun.dark), &keys_text(&s.sun.keys)));
        let again = State::new(sun(), &kept, &line());
        assert_eq!((again.sun.light, again.sun.keys.len()), (s.sun.light, 1));
        // (its place is 150 m along this road, whatever part it had)
        assert!((again.sun.keys[0].part - 0.375).abs() < 1e-3, "{:?}", again.sun.keys);
        // a track with another sun keeps the keys, one with its own keys keeps its own
        let mut other = sun();
        other.light.bearing = 10.0;
        let s = State::new(other.clone(), &kept, &line());
        assert_eq!((s.sun.light, s.sun.keys.len()), (other.light, 1));
        let mut other = sun();
        other.keys = vec![again.sun.keys[0], Key { part: 0.9, ..again.sun.keys[0] }];
        assert_eq!(State::new(other, &kept, &line()).sun.keys.len(), 2);
        assert_eq!(Kept::parse("nonsense\nsun: 1,2"), Kept::default());
    }

    #[test]
    fn the_chosen_light_as_the_scenes_settings() {
        let kept = Kept::parse("sun: 200,45,0.6 -> 230,36,0.6,1.20\nlight:  -> -10.0,20.0,0.25000,100,30,1.00\n");
        let some = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(chosen(&kept, " 200.2 , 44.9, 0.6", None), some("230,36,0.6,1.20", "-10.0,20.0,0.25000,100,30,1.00"));
        assert_eq!(chosen(&kept, "90,45,0.6", None), some("90,45,0.6", "-10.0,20.0,0.25000,100,30,1.00"));
        assert_eq!(chosen(&kept, "90,45,0.6", Some("0,0,0.5,100,30,1")), None, "both are the scene's own");
        assert_eq!((chosen(&Kept::default(), "200,45,0.6", None), chosen(&kept, "south", None)), (None, None));
    }

    #[test]
    fn nothing_named_nothing_done() {
        let (was, mut now) = (scene(), scene());
        assert_eq!(shade(&mut now, &["a0", "a2", "a3"], &sun()), Added::default());
        assert_eq!(format!("{now:?}"), format!("{was:?}"));
    }
}
