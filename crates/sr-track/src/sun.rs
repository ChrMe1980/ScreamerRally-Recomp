//! Sun shading of a new track's buildings (`docs/06-track-editor.md`, "Sun shading").
//!
//! The 1997 game has no lighting. Its tracks fake it with a second, darker copy of a picture
//! for the sides of a building that lie in the shade (140 such pairs in the seven tracks; the
//! dark one has 0.55 of the light one's brightness). A new track's models need no second
//! pictures: a scene with the `META` setting `sun` has the `SCENERY` nodes with the prop
//! `shade` shaded by how each face stands to the sun. No cast shadows; everything without the
//! prop is drawn as it is.
//!
//! `sun` = `bearing,height[,dark[,strength]]`: where the sun stands, degrees clockwise from the
//! scene's -Z (Maya; Blender's +Y) and degrees above the horizon, how dark the sides away from it
//! are ([`DARK`]), and how strong it shines (0: not at all, 1: a bright day).
//!
//! `light` = keys along the road, `x,z,part,bearing,height,strength;...`: from each place (scene
//! metres, and its part of the lap, 0 to 1) to the next the light turns as the car drives
//! ([`light_at`]). They take the place of the one light of `sun`.
//!
//! What the light looks like is [`Light::shading`]: warm where the sun falls (golden from a low
//! sun), cooler and bluish where only the sky lights a face, and the ground's colour from below.
//!
//! The game's files carry it as the port's own table `MAP<n>SUN.SR` ([`Sun::to_bytes`]; the
//! 1997 game never opens it); a track without it has none.

use std::collections::{BTreeSet, HashMap};

use crate::geom::cross;
use crate::scene::Scene;
use crate::world::World;

/// The usual darkness of the sides away from the sun: the original tracks' dark pictures have
/// this much of the light ones' brightness, and so has a wall here against one in the sun.
pub const DARK: f32 = 0.55;
/// Faces that look straight away from the sun are this much darker than those just out of it,
/// so that two sides in the shade still differ a little.
const BACK: f32 = 0.15;
/// The light of a day with sunshine: the sun's when it stands high and when it is low (from
/// [`LOW`] degrees up to [`HIGH`] it goes from the one to the other), the sky's from above and what
/// the ground throws back. The pictures were made in an even, rather dark light: in the sun they
/// are drawn brighter than they are.
const SUN: V = [1.14, 1.02, 0.84];
const EVENING: V = [1.34, 0.98, 0.65];
const LOW: f32 = 8.0;
const HIGH: f32 = 40.0;
const SKY: V = [0.66, 0.72, 0.83];
const GROUND: V = [0.73, 0.68, 0.61];
/// Faces that meet in a flatter angle than this are one curved surface, shaded smoothly (a
/// pagoda's roof, a car's body); at a sharper one the edge shows.
const CREASE: f64 = 35.0;

type V = [f32; 3];

/// The heights the sun can have, and its strengths.
pub const HEIGHTS: std::ops::RangeInclusive<f32> = 5.0..=90.0;
pub const STRENGTHS: std::ops::RangeInclusive<f32> = 0.0..=3.0;

/// Where the sun stands (degrees) and how strong it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub bearing: f32,
    pub height: f32,
    pub strength: f32,
}

/// The light at a place on the road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Scene metres (x, z).
    pub at: [f32; 2],
    /// The part of the lap driven there, 0 to 1.
    pub part: f32,
    pub light: Light,
}

/// The day the light falls in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Weather {
    #[default]
    Sun,
    Night,
    Fog,
}

/// The light as the renderer uses it: a face's colour is `ground` to `sky` by how far it looks up,
/// and `direct` times how straight it looks at the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    /// Unit vector towards the sun (game axes).
    pub dir: V,
    pub back: f32,
    pub direct: V,
    pub sky: V,
    pub ground: V,
}

/// The sun, and the models (their names) it shades.
#[derive(Clone, Debug, PartialEq)]
pub struct Sun {
    /// The whole track's light, where there are no keys.
    pub light: Light,
    pub dark: f32,
    /// In the order of the lap.
    pub keys: Vec<Key>,
    pub models: BTreeSet<String>,
}

impl Light {
    /// Unit vector towards the sun (game axes).
    pub fn dir(&self) -> V {
        let (b, h) = ((self.bearing as f64).to_radians(), (self.height as f64).to_radians());
        // the scene's (sin b, -cos b) is the game's (-sin b, -cos b): x the other way
        [-b.sin() * h.cos(), h.sin(), -b.cos() * h.cos()].map(|v| v as f32)
    }

    /// `dark`: how dark the sides away from the sun are ([`DARK`] is the usual).
    pub fn shading(&self, dark: f32, weather: Weather) -> Shading {
        let dir = self.dir();
        let t = ((self.height - LOW) / (HIGH - LOW)).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let sun = [0, 1, 2].map(|k| EVENING[k] + (SUN[k] - EVENING[k]) * t);
        // at night the moon, in fog a light from everywhere
        let (sun, sky, ground) = match weather {
            Weather::Sun => (sun, SKY, GROUND),
            Weather::Night => ([0.40, 0.46, 0.55], SKY, [0.66, 0.68, 0.74]),
            Weather::Fog => ([0.40; 3], [0.80; 3], [0.70; 3]),
        };
        let shade = dark / DARK;
        Shading { dir, back: BACK, direct: sun.map(|c| c * self.strength), sky: sky.map(|c| c * shade), ground: ground.map(|c| c * shade) }
    }
}

impl Shading {
    /// The colour a face's picture is multiplied by; `n`: the unit vector straight out of its
    /// visible side. (The shader's `F_SUN` does the same.)
    pub fn colour(&self, n: V) -> V {
        let d = n[0] * self.dir[0] + n[1] * self.dir[1] + n[2] * self.dir[2];
        let up = n[1] * 0.5 + 0.5;
        [0, 1, 2].map(|k| (self.ground[k] + (self.sky[k] - self.ground[k]) * up) * (1.0 + self.back * d.min(0.0)) + self.direct[k] * d.max(0.0))
    }
}

/// The light at `part` of the lap: between the keys before and after it, turned the short way
/// round, gently out of the one and into the other. `None` without keys.
pub fn light_at(keys: &[Key], part: f32) -> Option<Light> {
    let after = |k: &Key| (k.part - part).rem_euclid(1.0);
    let before = |k: &Key| (part - k.part).rem_euclid(1.0);
    let b = keys.iter().min_by(|a, b| after(a).total_cmp(&after(b)))?;
    let a = keys.iter().min_by(|a, b| before(a).total_cmp(&before(b)))?;
    let span = before(a) + after(b);
    let t = if span > 0.0 { before(a) / span } else { 0.0 };
    let t = t * t * (3.0 - 2.0 * t);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let turn = (b.light.bearing - a.light.bearing + 180.0).rem_euclid(360.0) - 180.0;
    Some(Light { bearing: (a.light.bearing + turn * t).rem_euclid(360.0), height: mix(a.light.height, b.light.height), strength: mix(a.light.strength, b.light.strength) })
}

/// The setting `light`.
pub fn keys_text(keys: &[Key]) -> String {
    let one = |k: &Key| format!("{:.1},{:.1},{:.5},{},{},{:.2}", k.at[0], k.at[1], k.part, k.light.bearing.round(), k.light.height.round(), k.light.strength);
    keys.iter().map(one).collect::<Vec<_>>().join(";")
}

pub fn parse_keys(text: &str) -> Option<Vec<Key>> {
    let mut keys = Vec::new();
    for one in text.split(';').filter(|t| !t.trim().is_empty()) {
        let v: Vec<f32> = one.split(',').map(|n| n.trim().parse().ok().filter(|n: &f32| n.is_finite())).collect::<Option<_>>()?;
        let [x, z, part, bearing, height, strength] = v[..] else { return None };
        let key = Key { at: [x, z], part, light: Light { bearing, height, strength } };
        keys.push(Some(key).filter(sensible)?);
    }
    keys.sort_by(|a, b| a.part.total_cmp(&b.part));
    Some(keys)
}

fn sensible(k: &Key) -> bool {
    (0.0..=1.0).contains(&k.part) && k.at.iter().all(|v| v.abs() < 1e5) && good(&k.light)
}

fn good(l: &Light) -> bool {
    l.bearing.abs() <= 360.0 && HEIGHTS.contains(&l.height) && STRENGTHS.contains(&l.strength)
}

impl Sun {
    /// The scene's sun, if it has one and something to shade.
    pub fn of(scene: &Scene, world: &World, warnings: &mut Vec<String>) -> Option<Sun> {
        let models: BTreeSet<String> = world.shaded.iter().map(|&i| world.models[i].name.clone()).collect();
        let Some(text) = scene.meta.get("sun").filter(|t| !t.trim().is_empty()) else {
            if !models.is_empty() {
                warnings.push("objects are marked 'shade' but the scene has no 'sun': drawn without shading".into());
            }
            return None;
        };
        let Some((light, dark)) = parse_sun(text) else {
            warnings.push(format!("sun: {text:?} is not 'bearing,height[,dark[,strength]]' (degrees, height 5 to 90, dark 0 to 1, strength 0 to 3): drawn without shading"));
            return None;
        };
        let keys = scene.meta.get("light").map_or(Some(Vec::new()), parse_keys).unwrap_or_else(|| {
            warnings.push("light: not 'x,z,part,bearing,height,strength;...': one light for the whole track".into());
            Vec::new()
        });
        (!models.is_empty()).then_some(Sun { light, dark, keys, models })
    }

    /// The light at `part` of the lap (0 to 1).
    pub fn light_at(&self, part: f32) -> Light {
        light_at(&self.keys, part).unwrap_or(self.light)
    }
}

/// The way every corner of these triangles faces (places in the world, the visible side where
/// `(b - a) x (c - a)` points), smooth over a curved surface. Give all shaded triangles of a
/// track at once: one building may be several models. `None`: a triangle without an area.
pub fn normals(tris: &[[[f64; 3]; 3]]) -> Vec<Option<[[f64; 3]; 3]>> {
    let key = |p: [f64; 3]| p.map(|v| v.round() as i64);
    let normals: Vec<Option<[f64; 3]>> = tris.iter().map(|t| unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))).collect();
    // per place: the faces that meet there, each by its angle (however it is cut into
    // triangles)
    let mut at: HashMap<[i64; 3], Vec<(usize, f64)>> = HashMap::new();
    for (i, t) in tris.iter().enumerate().filter(|(i, _)| normals[*i].is_some()) {
        for k in 0..3 {
            let (a, b) = (unit(sub(t[(k + 1) % 3], t[k])), unit(sub(t[(k + 2) % 3], t[k])));
            let angle = a.zip(b).map_or(0.0, |(a, b)| dot(a, b).clamp(-1.0, 1.0).acos());
            at.entry(key(t[k])).or_default().push((i, angle));
        }
    }
    let same = CREASE.to_radians().cos();
    tris.iter()
        .zip(&normals)
        .map(|(t, n)| {
            let n = (*n)?;
            Some(t.map(|p| {
                let mut sum = [0.0; 3];
                for &(j, angle) in &at[&key(p)] {
                    let m = normals[j].unwrap();
                    if dot(n, m) > same {
                        (0..3).for_each(|k| sum[k] += m[k] * angle);
                    }
                }
                unit(sum).unwrap_or(n)
            }))
        })
        .collect()
}

impl Sun {
    /// `"SRSU"`, version 3, the light (bearing, height, strength: 3 f32), the dark side's
    /// brightness (f32), the number of models, their names (length u8, bytes), the number of keys
    /// and per key its place (x, z), its part of the lap and its light (6 f32).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = b"SRSU".to_vec();
        let float = |b: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&VERSION.to_le_bytes());
        float(&mut b, &[self.light.bearing, self.light.height, self.light.strength, self.dark]);
        b.extend_from_slice(&(self.models.len() as u32).to_le_bytes());
        for n in &self.models {
            b.push(n.len() as u8);
            b.extend_from_slice(n.as_bytes());
        }
        b.extend_from_slice(&(self.keys.len() as u32).to_le_bytes());
        for k in &self.keys {
            float(&mut b, &[k.at[0], k.at[1], k.part, k.light.bearing, k.light.height, k.light.strength]);
        }
        b
    }

    pub fn parse(b: &[u8]) -> Result<Sun, String> {
        let word = |o: usize| b.get(o..o + 4).map(|s| <[u8; 4]>::try_from(s).unwrap()).ok_or("truncated");
        let int = |o: usize| word(o).map(u32::from_le_bytes);
        let f = |o: usize| word(o).map(f32::from_le_bytes);
        if b.get(0..4) != Some(b"SRSU") || int(4)? != VERSION {
            return Err(format!("not a version {VERSION} sun table"));
        }
        let (light, dark) = (Light { bearing: f(8)?, height: f(12)?, strength: f(16)? }, f(20)?);
        if !(good(&light) && (0.0..=1.0).contains(&dark)) {
            return Err("the sun's numbers make no sense".into());
        }
        let mut o = 28;
        let mut models = BTreeSet::new();
        for _ in 0..int(24)? {
            let n = *b.get(o).ok_or("truncated")? as usize;
            let name = b.get(o + 1..o + 1 + n).ok_or("truncated")?;
            models.insert(String::from_utf8_lossy(name).into_owned());
            o += 1 + n;
        }
        let mut keys = Vec::new();
        for i in 0..int(o)? as usize {
            let v = |k: usize| f(o + 4 + 24 * i + 4 * k);
            let key = Key { at: [v(0)?, v(1)?], part: v(2)?, light: Light { bearing: v(3)?, height: v(4)?, strength: v(5)? } };
            keys.push(Some(key).filter(sensible).ok_or("a light key makes no sense")?);
        }
        Ok(Sun { light, dark, keys, models })
    }
}

/// The table goes from the converter to the game inside one program: only its own version.
const VERSION: u32 = 3;

/// The setting `sun`: the light and the dark side's brightness.
pub fn parse_sun(text: &str) -> Option<(Light, f32)> {
    let v: Vec<f32> = text.split(',').map(|n| n.trim().parse().ok().filter(|n: &f32| n.is_finite())).collect::<Option<_>>()?;
    let (bearing, height, dark, strength) = match v[..] {
        [b, h] => (b, h, DARK, 1.0),
        [b, h, d] => (b, h, d, 1.0),
        [b, h, d, s] => (b, h, d, s),
        _ => return None,
    };
    let light = Light { bearing, height, strength };
    (good(&light) && (0.0..=1.0).contains(&dark)).then_some((light, dark))
}

pub fn sun_text(light: &Light, dark: f32) -> String {
    let strength = if light.strength == 1.0 { String::new() } else { format!(",{:.2}", light.strength) };
    format!("{},{},{dark}{strength}", light.bearing.round(), light.height.round())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-9).then(|| a.map(|v| v / l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sun(text: &str) -> Sun {
        let (light, dark) = parse_sun(text).unwrap();
        Sun { light, dark, keys: Vec::new(), models: ["a1house".to_string(), "a2shed".to_string()].into() }
    }

    /// The green of every corner, in hundredths; 255 without a side.
    fn shade(s: &Sun, tris: &[[[f64; 3]; 3]]) -> Vec<[u8; 3]> {
        let look = s.light.shading(s.dark, Weather::Sun);
        normals(tris).iter().map(|n| n.map_or([255; 3], |n| n.map(|n| (look.colour(n.map(|v| v as f32))[1] * 100.0).round() as u8))).collect()
    }

    /// A quad as two triangles.
    fn quad(p: [[f64; 3]; 4]) -> [[[f64; 3]; 3]; 2] {
        [[p[0], p[1], p[2]], [p[0], p[2], p[3]]]
    }

    #[test]
    fn where_the_sun_stands() {
        // north is the scene's -Z = the game's -z; east the scene's +X = the game's -x
        let near = |a: V, b: V| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        let h = 0.5f32.sqrt();
        assert!(near(sun("0,45").light.dir(), [0.0, h, -h]));
        assert!(near(sun("90,45").light.dir(), [-h, h, 0.0]));
        let s = sun("180, 45, 0.4");
        assert!(near(s.light.dir(), [0.0, h, h]) && s.dark == 0.4 && s.light.strength == 1.0);
        for text in ["0,45,0.55", "359,85,0.4", "200,5,0.55,1.35"] {
            let s = sun(text);
            assert_eq!(sun_text(&s.light, s.dark), text);
        }
        for bad in ["", "10", "a,b", "10,0", "10,95", "10,45,2", "10,45,.5,4", "10,45,.5,1,1", "NaN,45"] {
            assert!(parse_sun(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn faces_by_how_they_stand_to_the_sun() {
        let s = sun("180,45");
        let c = |l: Light, n| l.shading(s.dark, Weather::Sun).colour(n);
        let (up, south, west, north, down) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]);
        assert!(c(s.light, up).iter().all(|v| (1.3..1.5).contains(v)), "level faces are in the sun: {:?}", c(s.light, up));
        let [r, g, b] = c(s.light, south);
        assert!(g > 1.3 && r > g && g > b, "a wall in the sun is bright and warm: {r} {g} {b}");
        let [r, shade, b] = c(s.light, west);
        assert!((shade / g - DARK).abs() < 0.08 && b > r, "a wall in the shade is as dark beside it as the originals', and cool: {r} {shade} {b}");
        assert!(c(s.light, north)[1] < c(s.light, west)[1] && c(s.light, down)[1] < c(s.light, north)[1], "darker away from the sun, darkest from below");
        // stronger: what is in the sun gets brighter, the shade stays
        let strong = Light { strength: 1.5, ..s.light };
        assert!(c(strong, south)[1] > g + 0.3 && c(strong, up)[1] > c(s.light, up)[1] + 0.3);
        assert_eq!(c(strong, west), c(s.light, west));
        // a low sun is golden, and does not blow a wall up
        let [r, g, b] = c(Light { height: 8.0, ..s.light }, south);
        assert!(r / b > 1.4 && r / b > 1.2 * c(s.light, south)[0] / c(s.light, south)[2] && r < 2.1 && g < 1.8, "{r} {g} {b}");
        // at night and in fog the sun's side stands out less
        for w in [Weather::Night, Weather::Fog] {
            let l = s.light.shading(s.dark, w);
            assert!(l.colour(south)[1] - l.colour(west)[1] < c(s.light, south)[1] - c(s.light, west)[1]);
        }
    }

    #[test]
    fn the_light_turns_from_key_to_key() {
        let light = |bearing, height, strength| Light { bearing, height, strength };
        let key = |part, l| Key { at: [part * 100.0, -7.5], part, light: l };
        assert_eq!(light_at(&[], 0.5), None);
        let one = [key(0.3, light(200.0, 45.0, 1.0))];
        assert_eq!((light_at(&one, 0.3), light_at(&one, 0.9)), (Some(one[0].light), Some(one[0].light)));
        // the short way round, through north, and round the lap's end
        let keys = [key(0.1, light(350.0, 40.0, 1.0)), key(0.5, light(30.0, 60.0, 2.0)), key(0.9, light(90.0, 20.0, 1.0))];
        let at = |p| light_at(&keys, p).unwrap();
        let near = |a: Light, b: Light| (a.bearing - b.bearing).abs() < 0.01 && (a.height - b.height).abs() < 0.01 && (a.strength - b.strength).abs() < 0.01;
        for k in &keys {
            assert!(near(at(k.part), k.light), "{:?}", at(k.part));
        }
        assert!(near(at(0.3), light(10.0, 50.0, 1.5)), "{:?}", at(0.3));
        assert!(near(at(0.0), light(40.0, 30.0, 1.0)) && near(at(1.0), at(0.0)), "{:?}", at(0.0));
        // no jump anywhere, and at rest at the keys
        for i in 0..2000 {
            let (a, b) = (at(i as f32 / 2000.0), at((i + 1) as f32 / 2000.0));
            let turn = (b.bearing - a.bearing + 180.0).rem_euclid(360.0) - 180.0;
            assert!(turn.abs() < 0.4 && (b.height - a.height).abs() < 0.2, "{i}: {a:?} {b:?}");
        }
        let text = keys_text(&keys);
        assert_eq!(parse_keys(&text).unwrap(), keys);
        assert_eq!(parse_keys(" ").unwrap(), []);
        for bad in ["1,2,3", "0,0,2,100,45,1", "0,0,.5,100,2,1", "0,0,.5,100,45,x"] {
            assert!(parse_keys(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn edges_stay_and_curves_are_smooth() {
        let s = sun("180,45");
        // the visible side of a floor is up
        let floor = quad([[0.0, 0.0, 0.0], [0.0, 0.0, 300.0], [300.0, 0.0, 300.0], [300.0, 0.0, 0.0]]);
        let hundredths = |n| (s.light.shading(s.dark, Weather::Sun).colour(n)[1] * 100.0).round() as u8;
        let (level, dark) = (hundredths([0.0, 1.0, 0.0]), hundredths([0.0, 0.0, -1.0]));
        assert_eq!(shade(&s, &floor), vec![[level; 3]; 2]);
        // with a wall looking north on its far edge: a sharp edge, each keeps its own
        let wall = quad([[0.0, 0.0, 0.0], [300.0, 0.0, 0.0], [300.0, -300.0, 0.0], [0.0, -300.0, 0.0]]);
        let n = unit(cross(sub(wall[0][1], wall[0][0]), sub(wall[0][2], wall[0][0]))).unwrap();
        assert_eq!(n, [0.0, 0.0, -1.0]);
        let both = shade(&s, &[floor, wall].concat());
        assert_eq!(both, [[level; 3], [level; 3], [dark; 3], [dark; 3]]);
        // a slope of 20 degrees down to the north instead: one value along the shared edge,
        // whichever way the quads are cut
        let (c, d) = (20f64.to_radians().cos() * 300.0, -20f64.to_radians().sin() * 300.0);
        let p = [[0.0, 0.0, 0.0], [300.0, 0.0, 0.0], [300.0, d, -c], [0.0, d, -c]];
        for slope in [quad(p), quad([p[1], p[2], p[3], p[0]])] {
            let tris = [floor, slope].concat();
            let v = shade(&s, &tris);
            let on_edge: BTreeSet<u8> = tris.iter().zip(&v).flat_map(|(t, v)| (0..3).filter(|&k| t[k][2] == 0.0).map(|k| v[k])).collect();
            assert_eq!(on_edge.len(), 1, "{v:?}");
            let far = v[2..].iter().flatten().min().unwrap();
            assert!(far < on_edge.first().unwrap() && *on_edge.first().unwrap() < level);
        }
        // both sides of a cut-out: each its own
        let back = wall.map(|t| [t[0], t[2], t[1]]);
        let v = shade(&s, &[wall, back].concat());
        assert!(v[0] == [dark; 3] && v[2].iter().all(|&g| g > 130), "{v:?}");
        // a triangle without an area has no side
        assert_eq!(shade(&s, &[[[0.0; 3]; 3]]), vec![[255; 3]]);
    }

    #[test]
    fn table_round_trip() {
        let mut s = sun("200,45,0.5,1.2");
        s.keys = parse_keys("10.5,-20,0.25,100,45,1;-300,4,0.75,300,20,0.5").unwrap();
        let b = s.to_bytes();
        assert_eq!(Sun::parse(&b).unwrap(), s);
        for n in 0..b.len() {
            assert!(Sun::parse(&b[..n]).is_err(), "{n}");
        }
        let mut bad = b.clone();
        bad[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Sun::parse(&bad).is_err());
    }
}
