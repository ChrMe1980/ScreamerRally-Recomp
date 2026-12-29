//! A scene to the game's files for one track slot (`docs/06-track-editor.md`):
//!
//! * `GFX\MAP<s>2.DAT`: the models and the grid (H and L, the same), the material library,
//!   its palettes, the two skies, and the template track's generic entries (depth tables,
//!   smoke, shadow and tyre-mark models with their library);
//! * `DATA\MAP<s>.DAT`: the AI line, the track's text data (the template's with this track's
//!   road kinds and background colour), pace notes, TV cameras (docs/re/track/data.md);
//! * `GFX\ENVP<s><c><k>.DAT`: the environment maps (car reflections): the template's, or the
//!   scene's own and its tunnels' (`crate::reflection`, `crate::tunnels`).
//! * **the sun** that shades the marked buildings (`crate::sun`).
//!
//! The template is an original track from the user's game (`Templates`); entry names that
//! carry its number are renamed to the slot's.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use crate::bits::Bits;
use crate::border;
use crate::data::{self, RoadKind};
use crate::derive;
use crate::drive;
use crate::geom;
use crate::gfx;
use crate::notes;
use crate::reflection;
use crate::scene::{Role, Scene};
use crate::sight;
use crate::sun::Sun;
use crate::texture;
use crate::tunnels;
use crate::tv;
use crate::world::{Builder, List, TextureCache, World};

/// The template track's archives, by the game's path (`GFX\MAP32.DAT`, `DATA\MAP3.DAT`,
/// `GFX\ENVP301.DAT` ...). The entries a build takes from them are unpacked once.
#[derive(Debug, Default)]
pub struct Templates {
    /// The template's track number (1-7).
    pub track: u32,
    pub files: HashMap<String, Vec<u8>>,
    /// The flying bits of other original tracks ([`RoadKind::bits`]), by track number.
    pub bits: HashMap<u32, Arc<Bits>>,
    /// Unpacked entries by archive (filled at the first use).
    unpacked: std::sync::Mutex<HashMap<String, std::sync::Arc<Vec<(String, Vec<u8>)>>>>,
}

impl Templates {
    pub fn new(track: u32, files: HashMap<String, Vec<u8>>) -> Templates {
        Templates { track, files, ..Default::default() }
    }

    /// The original tracks, other than the template, whose flying bits the road kinds throw.
    pub fn bits_tracks(template: u32) -> Vec<u32> {
        let mut t: Vec<u32> = data::ROAD_KINDS.iter().map(|(_, _, k)| k.bits).filter(|&t| t != 0 && t != template).collect();
        t.sort();
        t.dedup();
        t
    }

    /// Take the flying bits of original track `track` from its graphics archive
    /// (`GFX\\MAP<track>2.DAT`).
    pub fn add_bits(&mut self, track: u32, archive: &[u8]) -> Result<(), String> {
        let bits = crate::bits::read(archive).map_err(|e| format!("GFX\\MAP{track}2.DAT: {e}"))?;
        self.bits.insert(track, Arc::new(bits));
        Ok(())
    }

    /// The entries of one of the template's archives a build uses (not the template's own
    /// models, grid and library, which a build replaces), in their order.
    fn entries(&self, path: &str) -> Result<std::sync::Arc<Vec<(String, Vec<u8>)>>, String> {
        if let Some(e) = self.unpacked.lock().unwrap().get(path) {
            return Ok(e.clone());
        }
        let data = self.files.get(path).ok_or_else(|| format!("the template track's {path} is missing"))?;
        let arc = sr_disc::dat::Archive::parse(data).map_err(|e| format!("{path}: {e}"))?;
        let own = |n: &str| {
            let n = n.to_ascii_uppercase();
            let t = self.track;
            n.ends_with(".UNR") || n.ends_with(".MMP") || n == format!("MAP{t}.MLB") || n == format!("MAP{t}.HIC") || n.ends_with(".WLB") || n.ends_with(".DPT")
        };
        let entries: Vec<(String, Vec<u8>)> = arc
            .entries()
            .iter()
            .filter(|e| !own(&e.name))
            .map(|e| Ok((e.name.clone(), arc.read(e).map_err(|err| format!("{path} {}: {err}", e.name))?)))
            .collect::<Result<_, String>>()?;
        let entries = std::sync::Arc::new(entries);
        self.unpacked.lock().unwrap().insert(path.to_string(), entries.clone());
        Ok(entries)
    }
}

/// The files of a built track, by the game's path.
#[derive(Clone, Debug, Default)]
pub struct Build {
    pub files: Vec<(String, Vec<u8>)>,
    pub warnings: Vec<String>,
    /// One line: what was built.
    pub summary: String,
    /// The track's numbered areas, for the editor game's display (not part of the files).
    pub areas: crate::areas::Areas,
    /// Per road kind id: what the wheels throw up there (not part of the files: the game has
    /// one colour and one picture per track).
    pub dust: Vec<Dust>,
    /// The sky when its picture is a whole turn of the horizon (not part of the files: the
    /// game's own picture is half a turn, shown twice).
    pub panorama: Option<Panorama>,
    /// Two tracks with the same number drive the same ([`fingerprint`]; not part of the files).
    pub fingerprint: u64,
    /// What can be seen from where, there already or to be found (not part of the files).
    pub sight: Option<Arc<sight::Table>>,
    /// How the computer's cars drive round it (not part of the files).
    pub way: Option<Arc<drive::Way>>,
}

/// What the wheels throw up on one road kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Dust {
    /// [`RoadKind::dust`].
    pub colour: [u8; 3],
    /// The flying bits' picture when the template track has another one ([`RoadKind::bits`]).
    pub bits: Option<Arc<Bits>>,
}

/// A sky picture for the whole turn, so that a landmark in it stands in one direction only.
/// Its left edge lies north (Maya's -Z), then east, south, west; the rows are those of the
/// game's picture (256, the last one at the horizon).
#[derive(Clone, Debug, PartialEq)]
pub struct Panorama {
    pub width: u32,
    pub height: u32,
    /// RGBA by day and by night.
    pub pixels: [Vec<u8>; 2],
}

/// A sky texture this many times as wide as high is a whole turn.
const PANORAMA_ASPECT: u32 = 3;
/// As fine as the originals' skies, which have 256 texels for half a turn (and 16-bit colours).
const PANORAMA_SIZE: (u32, u32) = (512, 256);

impl Build {
    /// Write the files below `dir` (`dir\GFX\MAP82.DAT` ...); returns how many.
    pub fn write_to(&self, dir: &Path) -> std::io::Result<usize> {
        for (name, data) in &self.files {
            let p = name.split('\\').fold(dir.to_path_buf(), |p, part| p.join(part));
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(p, data)?;
        }
        Ok(self.files.len())
    }

    /// The first thing in which another build of the track is not the same (what the game gets;
    /// not the messages for the author).
    pub fn difference(&self, other: &Build) -> Option<String> {
        let names = |b: &Build| b.files.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        if names(self) != names(other) {
            return Some("the list of files".into());
        }
        if let Some(((name, _), _)) = self.files.iter().zip(&other.files).find(|((_, a), (_, b))| a != b) {
            return Some(name.clone());
        }
        let parts = [
            ("the sky", self.panorama == other.panorama),
            ("the dust", self.dust == other.dust),
            ("the areas", self.areas == other.areas),
        ];
        parts.iter().find(|(_, same)| !same).map(|(what, _)| what.to_string())
    }
}

/// Name an entry of the template for the slot: `MAP3H.UNR` -> `MAP8H.UNR`, `CAMERAS3.MCM` ->
/// `CAMERAS8.MCM`; generic names unchanged.
fn rename(name: &str, template: u32, slot: u32) -> String {
    let up = name.to_ascii_uppercase();
    for prefix in ["MAP", "CAMERAS"] {
        let from = format!("{prefix}{template}");
        if let Some(rest) = up.strip_prefix(&from) {
            return format!("{prefix}{slot}{rest}");
        }
    }
    up
}

const NO_ROAD: &str = "the scene has no road: put the drivable surfaces under SR_TRACK|ROAD";

/// What follows from the AI line and the drivable surface.
struct Course {
    ai: data::Spline,
    /// The curve the game makes of it.
    line: Vec<[f64; 2]>,
    walls: Vec<border::Wall>,
    points: Vec<border::RoadPoint>,
    /// The two by cell.
    extra: BTreeMap<(i32, i32), gfx::CellExtra>,
    tunnels: tunnels::Tunnels,
    notes: data::Spline,
    way: Option<drive::Way>,
    warnings: Vec<String>,
}

impl Course {
    fn new(scene: &Scene, road: &[geom::Poly], cover: &border::Coverage) -> Result<Course, String> {
        let mut warnings = Vec::new();
        let ai = ai_line(scene, road, &mut warnings)?;
        let line = ai.sample(8);
        std::thread::scope(|s| {
            // tunnels: the cars' windows reflect them inside (the port's own table and the second
            // reflection map)
            let tunnels = s.spawn(|| tunnels::find(scene, &line, cover));
            // pace notes: the scene's locators when it has any, else made from the line
            let notes = s.spawn(|| scene_notes(scene, &line).unwrap_or_else(|| notes::pace_notes(&line)));
            // the way the computer's cars drive
            let way = s.spawn(|| drive::plan(&ai.sample(16), cover));
            // the physics' border and road directions along the drivable surface
            let walls = border::walls(road, cover, &mut warnings);
            let points = border::road_points(&ai.sample(16), &walls, cover);
            let extra = border::cell_records(&walls, &points);
            let (tunnels, notes, way) = (tunnels.join().unwrap(), notes.join().unwrap(), way.join().unwrap());
            Ok((walls, points, extra, tunnels, notes, way))
        })
        .map(|(walls, points, extra, tunnels, notes, way)| Course { ai, line, walls, points, extra, tunnels, notes, way, warnings })
    }
}

/// The way the computer's cars drive, alone (to look at it).
pub fn way(scene: &Scene) -> Result<drive::Way, String> {
    let road = road_polys(scene);
    let ai = ai_line(scene, &road, &mut Vec::new())?;
    drive::plan(&ai.sample(16), &border::Coverage::new(&road)).ok_or_else(|| "the line is too short to drive".into())
}

/// Build the game's files for `scene` in track slot `slot` (1-8).
pub fn build(scene: &Scene, cache: &mut TextureCache, templates: &Templates, slot: u32) -> Result<Build, String> {
    let t = templates.track;
    // the drivable surface, and where it lies over itself (bridges)
    let road = road_polys(scene);
    if road.is_empty() {
        return Err(NO_ROAD.into());
    }
    let cover = border::Coverage::new(&road);
    let (stacked_cells, least_gap) = border::stacked_cells(&road, &cover);
    let bridge_cells = border::around(&stacked_cells);
    // the long jobs beside each other (with the threads of `Course::new` in less than half the
    // time): the models, and what follows from the AI line
    let (world, course) = std::thread::scope(|s| {
        let world = s.spawn(|| Builder::new(scene, cache).split_levels(bridge_cells.clone()).build());
        let course = Course::new(scene, &road, &cover);
        (world.join().unwrap(), course)
    });
    let mut warnings = world.warnings.clone();
    let track_objects = world.objects.iter().filter(|o| o.list == List::Track).count();
    if track_objects == 0 {
        return Err(NO_ROAD.into());
    }
    let bad: Vec<_> = world.objects.iter().filter(|o| !(0..256).contains(&o.cell().0) || !(0..256).contains(&o.cell().1)).collect();
    if !bad.is_empty() {
        return Err(format!("{} object(s) lie outside the game's world (±3495 m from the origin on x and z)", bad.len()));
    }

    // road kinds
    let mut kinds: Vec<(String, RoadKind)> = Vec::new();
    for name in &world.road_kinds {
        let k = data::road_kind(name).unwrap_or_else(|| {
            warnings.push(format!("road kind {name:?} is unknown: driven as asphalt (known: {})", data::ROAD_KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")));
            data::road_kind("asphalt").unwrap()
        });
        kinds.push((name.clone(), k));
    }
    if kinds.len() > data::MAX_ROAD_KINDS {
        warnings.push(format!("{} road kinds used, the game takes {}: the others drive like the last one", kinds.len(), data::MAX_ROAD_KINDS));
    }
    let mut world = world;
    for o in &mut world.objects {
        o.road_kind = o.road_kind.min(data::MAX_ROAD_KINDS - 1);
    }

    let Course { ai, line, walls, points, extra, tunnels, notes, way, warnings: found } = course?;
    warnings.extend(found);
    // bridges: driven level by level in the port (its level table); checks
    let mut bridges = String::new();
    if !stacked_cells.is_empty() {
        let places: Vec<String> = border::stacked(&road, &cover)
            .iter()
            .take(4)
            // Maya's metres: x = -game x / 300, z = game z / 300
            .map(|(p, lo, hi)| format!("x {:.0} z {:.0} ({:.1} m apart)", -p[0] / geom::UNITS_PER_METRE, p[1] / geom::UNITS_PER_METRE, (hi - lo) / geom::UNITS_PER_METRE))
            .collect();
        bridges = format!(", bridges near {}", places.join("; "));
        if least_gap < border::BRIDGE_CLEARANCE {
            warnings.push(format!(
                "two road surfaces lie only {:.1} m apart at a bridge (near {}): keep at least {:.0} m between them, or a car may be taken from one to the other",
                least_gap / geom::UNITS_PER_METRE,
                places.join("; "),
                border::BRIDGE_CLEARANCE / geom::UNITS_PER_METRE
            ));
        }
        let start = ai.nodes.first().map(|n| (geom::cell_index(n.0[1] as f64), geom::cell_index(n.0[0] as f64)));
        if start.is_some_and(|c| bridge_cells.contains(&c)) {
            warnings.push("the start is within 27 m of a bridge: move the START locator away from it (the grid is placed before a car knows its level)".into());
        }
    }
    let reflections = reflection::Maps::of(scene, &mut warnings);
    let sun = Sun::of(scene, &world, &mut warnings);

    // graphics archive; beside it the TV cameras: the scene's locators when it has any, else planned
    let (cams, unr, mmp, (mlb, hic), sky) = std::thread::scope(|s| {
        let cams = s.spawn(|| scene_cameras(scene, &line).unwrap_or_else(|| tv::cameras(scene, &world, &line, &cover, &tunnels)));
        let (unr, mmp, mlb_hic, sky) = (gfx::unr(&world), gfx::mmp(&world, &BTreeMap::new(), &extra), gfx::mlb_hic(&world), sky(scene));
        (cams.join().unwrap(), unr, mmp, mlb_hic, sky)
    });
    let background = sky.as_ref().map(|s| s.ground);
    let (sky, panorama) = sky.map_or((None, None), |s| (Some(s.bck), s.panorama));
    let gfx_name = format!("GFX\\MAP{t}2.DAT");
    let mut gfx_entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut made: HashMap<String, Vec<u8>> = HashMap::new();
    made.insert(format!("MAP{slot}H.UNR"), unr.clone());
    made.insert(format!("MAP{slot}L.UNR"), unr);
    made.insert(format!("MAP{slot}H.MMP"), mmp.clone());
    made.insert(format!("MAP{slot}L.MMP"), mmp);
    made.insert(format!("MAP{slot}.MLB"), mlb);
    made.insert(format!("MAP{slot}.HIC"), hic);
    if let Some([day, night]) = sky {
        made.insert(format!("MAP{slot}0.BCK"), day);
        made.insert(format!("MAP{slot}1.BCK"), night);
    }
    if !bridge_cells.is_empty() {
        made.insert(format!("MAP{slot}LEV.SR"), border::lev(&bridge_cells, &extra));
    }
    if !tunnels.is_empty() {
        made.insert(format!("MAP{slot}TUN.SR"), tunnels.to_bytes());
    }
    if let Some(sun) = &sun {
        made.insert(format!("MAP{slot}SUN.SR"), sun.to_bytes());
    }
    for (name, bytes) in templates.entries(&gfx_name)?.iter() {
        let (name, bytes) = (name.clone(), bytes.clone());
        let n = rename(&name, t, slot);
        // never read by this build (docs/re/track/gfx.md): the depth tables and WLB
        if n.ends_with(".DPT") || n.ends_with(".WLB") {
            continue;
        }
        let data = made.remove(&n).unwrap_or(bytes);
        gfx_entries.push((n, data));
    }
    let mut rest: Vec<_> = made.into_iter().collect();
    rest.sort();
    gfx_entries.extend(rest);

    // data archive: the AI line, the track's text data (LZW-packed: the game reads text
    // entries only that way), pace notes, TV cameras, the empty marker entry
    let data_name = format!("DATA\\MAP{t}.DAT");
    let template_dtr = templates
        .entries(&data_name)?
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&format!("MAP{t}DAT.DTR")))
        .map(|(_, d)| String::from_utf8_lossy(&d).into_owned())
        .ok_or_else(|| format!("the template track has no MAP{t}DAT.DTR"))?;
    if let Some(k) = notes::shown(&line, &notes, 0.0).iter().position(|s| s.is_none()).filter(|_| notes.nodes.len() > 1) {
        warnings.push(format!("pace note {} of {}: the car never comes within 27 m of it in its turn, so its arrow and all later ones never show", k + 1, notes.nodes.len()));
    }
    // the spectators' cheers, where many stand together
    let crowds = crate::cheer::places(scene, &line);
    let (cheers, cheer_places) = crate::cheer::rows(&crowds);
    let data_entries: Vec<(String, Vec<u8>, bool)> = vec![
        (format!("MAP{slot}OPP.SPL"), data::spl(&ai), false),
        (format!("MAP{slot}DAT.DTR"), data::dtr(&template_dtr, &kinds, background, &cheers).into_bytes(), true),
        (format!("MAP{slot}.PTH"), cheer_places, false),
        (format!("MAP{slot}DIR.SPL"), data::spl(&notes), false),
        (format!("CAMERAS{slot}.MCM"), data::mcm(&cams), false),
        ("NEW.SR".to_string(), Vec::new(), false),
    ];
    let pack = |entries: &[(String, Vec<u8>)]| {
        let refs: Vec<(&str, &[u8], bool)> = entries.iter().map(|(n, d)| (n.as_str(), d.as_slice(), false)).collect();
        sr_disc::dat::build(&refs)
    };
    let data_refs: Vec<(&str, &[u8], bool)> = data_entries.iter().map(|(n, d, c)| (n.as_str(), d.as_slice(), *c)).collect();
    let mut files = vec![(format!("GFX\\MAP{slot}2.DAT"), pack(&gfx_entries)), (format!("DATA\\MAP{slot}.DAT"), sr_disc::dat::build(&data_refs))];
    for c in 0..2 {
        for k in 1..=2 {
            if let Some(env) = templates.files.get(&format!("GFX\\ENVP{t}{c}{k}.DAT")) {
                // k = 2: the 3dfx build's; the software build's (k = 1) stays the template's
                let own = if k == 2 { reflection::archive(env, &reflections, !tunnels.is_empty(), c == 1) } else { Ok(env.clone()) };
                let data = own.unwrap_or_else(|e| {
                    warnings.push(format!("the template track's ENVP{t}{c}{k}.DAT: {e}: its reflections are kept"));
                    env.clone()
                });
                files.push((format!("GFX\\ENVP{slot}{c}{k}.DAT"), data));
            }
        }
    }

    let areas = crate::areas::Areas::from_meta(&scene.meta).unwrap_or_else(|e| {
        warnings.push(e);
        Default::default()
    });
    let polys: usize = world.models.iter().map(|m| m.polys.len()).sum();
    let lap = derive::length(&line) / geom::UNITS_PER_METRE;
    let summary = format!(
        "{} models, {} objects ({} track sections), {} polygons, {} textures, {} road kind(s), AI line {:.0} m in {} nodes, {} wall lines, {} road points, {} pace notes, {} cameras, {} cheering crowds{}{}{}",
        world.models.len(),
        world.objects.len(),
        track_objects,
        polys,
        world.textures.len(),
        kinds.len(),
        lap,
        ai.nodes.len(),
        walls.len(),
        points.len(),
        notes.nodes.len(),
        cams.len(),
        crowds.len(),
        bridges,
        tunnels.describe(&areas),
        sun.as_ref().map_or(String::new(), |s| format!(", {} models shaded by the sun", s.models.len()))
    );
    let dust = kinds
        .iter()
        .take(data::MAX_ROAD_KINDS)
        .map(|(name, k)| {
            let other = k.bits != 0 && k.bits != t;
            let bits = templates.bits.get(&k.bits).filter(|_| other).cloned();
            if other && bits.is_none() {
                warnings.push(format!("what the wheels throw up on {name}: original track {}'s picture could not be read, the template track's is used", k.bits));
            }
            Dust { colour: k.dust, bits }
        })
        .collect();
    let fingerprint = fingerprint(&world, &kinds, &ai, &extra, &bridge_cells);
    let sight = sight::Table::new(sight::Job::new(&world, &ai.sample(16), &cover, &cams), scene.sight.as_deref());
    Ok(Build { files, warnings, summary, areas, dust, panorama, fingerprint, sight: Some(Arc::new(sight)), way: way.map(Arc::new) })
}

/// A number for what a recorded race depends on: a replay and a ghost are the driver's controls,
/// driven once more, so they go wrong as soon as the cars meet anything else. In it:
///
/// * the road as the wheels find it: every piece's place, heading, road kind and polygons;
/// * each road kind's grip and bumps;
/// * the walls and the road points with their heights, and the cells driven level by level;
/// * the AI line: the start, and the way of the computer's cars.
///
/// Whole numbers and the constants of [`data::ROAD_KINDS`] only, so equal scenes give the same
/// number on every PC. Not in it: textures and their coordinates, scenery, sky, pace notes, TV
/// cameras, and the template's own data (the same in every edition of the game).
fn fingerprint(world: &World, kinds: &[(String, RoadKind)], ai: &data::Spline, extra: &BTreeMap<(i32, i32), gfx::CellExtra>, bridge_cells: &std::collections::BTreeSet<(i32, i32)>) -> u64 {
    // FNV-1a
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |v: i32| v.to_le_bytes().iter().for_each(|&b| h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    // (the computer's cars are part of a recorded race; their way follows from what is below)
    put(drive::VERSION as i32);
    for o in world.objects.iter().filter(|o| o.list == List::Track) {
        let model = &world.models[o.model];
        for v in [o.pos[0], o.pos[1], o.pos[2], o.heading, o.road_kind as i32, model.polys.len() as i32] {
            put(v);
        }
        for p in &model.polys {
            put(p.corners.len() as i32);
            p.corners.iter().flat_map(|&c| model.verts[c as usize]).for_each(|v| put(v as i32));
        }
    }
    for (_, k) in kinds.iter().take(data::MAX_ROAD_KINDS) {
        k.grip.iter().for_each(|g| put(g.to_bits() as i32));
        put(k.bumps);
    }
    for (&(r, c), e) in extra {
        for v in [r, c, e.rec8.len() as i32, e.rec1c.len() as i32] {
            put(v);
        }
        // (a record's first four bytes are its direction, a fraction that follows from the rest)
        let whole = e.rec8.iter().flat_map(|r| &r.as_chunks().0[1..]).chain(e.rec1c.iter().flat_map(|r| &r.as_chunks().0[1..]));
        whole.for_each(|&b| put(i32::from_le_bytes(b)));
        e.h8.iter().chain(&e.h1c).for_each(|&y| put(y));
    }
    for &(r, c) in bridge_cells {
        put(r);
        put(c);
    }
    for (i, (p, a, b)) in ai.nodes.iter().enumerate() {
        [p, a, b].into_iter().flatten().for_each(|&v| put(v));
        put(ai.values.get(i).copied().unwrap_or(0));
    }
    h
}

/// The drivable surface: every ROAD node's polygons in world game units.
pub fn road_polys(scene: &Scene) -> Vec<geom::Poly> {
    scene
        .nodes
        .iter()
        .filter(|n| n.role == Role::Road)
        .filter_map(|n| n.mesh.and_then(|id| scene.mesh(id)).map(|m| geom::node_world_polys(m, &n.matrix)))
        .flatten()
        .collect()
}

/// The AI line: the scene's `AI_LINE` curve, or the road's centre line; starting at the
/// `START` locator (or the line's first point) in its direction.
fn ai_line(scene: &Scene, road: &[geom::Poly], warnings: &mut Vec<String>) -> Result<data::Spline, String> {
    let start = scene.locators.iter().find(|l| l.role == Role::Start);
    let start_xz = start.map(|l| {
        let p = geom::to_game([l.matrix[12] as f64, l.matrix[13] as f64, l.matrix[14] as f64]);
        [p[0], p[2]]
    });
    // the locator's Z axis is the direction of travel
    let start_dir = start.map(|l| {
        let d = geom::to_game([l.matrix[8] as f64, l.matrix[9] as f64, l.matrix[10] as f64]);
        [d[0], d[2]]
    });
    let curves: Vec<_> = scene.curves.iter().filter(|c| c.role == Role::AiLine).collect();
    if curves.len() > 1 {
        warnings.push(format!("{} AI_LINE curves: the first is used", curves.len()));
    }
    let line: Vec<[f64; 2]> = match curves.first() {
        Some(c) => {
            if !c.closed {
                warnings.push(format!("AI line {} is not closed: closed between its ends", c.name));
            }
            let mut pts: Vec<[f64; 2]> = c.points.iter().map(|p| {
                let g = geom::to_game([p[0] as f64, p[1] as f64, p[2] as f64]);
                [g[0], g[2]]
            }).collect();
            pts.dedup();
            if pts.len() > 2 && pts.first() == pts.last() {
                pts.pop();
            }
            if pts.len() < 3 {
                return Err(format!("AI line {} has fewer than 3 points", c.name));
            }
            let s = start_xz.unwrap_or(pts[0]);
            derive::orient(pts, s, start_dir)
        }
        None => {
            let line = derive::centre_line(road)?;
            if start.is_none() {
                warnings.push("no START locator: the race starts at the road's first edge and the direction of travel is a guess".into());
            }
            let s = start_xz.unwrap_or(line[0]);
            derive::orient(line, s, start_dir)
        }
    };
    Ok(data::fit_closed(&line, 15_000.0, 300.0))
}

/// Where a point lies along a closed line: the index of the line's nearest point.
fn along(line: &[[f64; 2]], p: [f64; 2]) -> usize {
    (0..line.len()).min_by(|&a, &b| ((line[a][0] - p[0]).hypot(line[a][1] - p[1])).total_cmp(&(line[b][0] - p[0]).hypot(line[b][1] - p[1]))).unwrap_or(0)
}

/// A locator's position (game units).
fn locator_pos(m: &crate::scene::Matrix) -> [f64; 3] {
    geom::to_game([m[12] as f64, m[13] as f64, m[14] as f64])
}

/// The scene's pace notes (`PACENOTES` locators, `arrow` 0-4), in lap order.
fn scene_notes(scene: &Scene, line: &[[f64; 2]]) -> Option<data::Spline> {
    let mut notes: Vec<(usize, [i32; 2], i32)> = scene
        .locators
        .iter()
        .filter(|l| l.role == Role::PaceNote)
        .map(|l| {
            let p = locator_pos(&l.matrix);
            let arrow = l.props.get_f64("arrow").unwrap_or(0.0) as i32;
            (along(line, [p[0], p[2]]), [p[0].round() as i32, p[2].round() as i32], arrow.clamp(0, 4))
        })
        .collect();
    if notes.is_empty() {
        return None;
    }
    notes.sort_by_key(|n| n.0);
    Some(data::Spline { nodes: notes.iter().map(|n| (n.1, n.1, n.1)).collect(), values: notes.iter().map(|n| n.2).collect() })
}

/// The scene's TV cameras (`CAMERAS` locators and cameras), in lap order (the game picks the
/// one nearest the car).
fn scene_cameras(scene: &Scene, line: &[[f64; 2]]) -> Option<Vec<data::Camera>> {
    let mut cams: Vec<(usize, data::Camera)> = scene
        .locators
        .iter()
        .filter(|l| l.role == Role::Camera)
        .map(|l| {
            let p = locator_pos(&l.matrix);
            // a Maya camera looks down its -Z
            let d = geom::to_game([-l.matrix[8] as f64, -l.matrix[9] as f64, -l.matrix[10] as f64]);
            let yaw = d[0].atan2(-d[2]) as f32;
            (along(line, [p[0], p[2]]), data::Camera { pos: p.map(|v| v.round() as i32), yaw, shot: data::Shot::Stands })
        })
        .collect();
    if cams.is_empty() {
        return None;
    }
    cams.sort_by_key(|c| c.0);
    Some(cams.into_iter().map(|c| c.1).collect())
}

/// What the sky's picture gives.
struct SkyPicture {
    /// The game's picture by day and by night (`MAPn0.BCK`, `MAPn1.BCK`): 512 x 256 RGB565.
    bck: [Vec<u8>; 2],
    /// The colour of the bottom rows (under the sky's horizon).
    ground: [u8; 3],
    panorama: Option<Panorama>,
}

/// The material whose texture is the sky's picture: the first `SKY` node's.
pub(crate) fn sky_material(scene: &Scene) -> Option<usize> {
    let node = scene.nodes.iter().find(|n| n.role == Role::Sky)?;
    let mesh = node.mesh.and_then(|id| scene.mesh(id))?;
    mesh.face_material.first().map(|&i| i as usize)
}

/// The sky: the texture of [`sky_material`]. Half a turn of the horizon like
/// the game's, or (at least three times as wide as high) the whole turn: then the game's own
/// picture is the half from north over east to south, made to tile.
fn sky(scene: &Scene) -> Option<SkyPicture> {
    let t = scene.texture(scene.materials[sky_material(scene)?].texture)?;
    // the game uses the even columns of the 512 x 256 picture: 256 x 256 for 180 degrees
    let (px, panorama) = if t.width >= PANORAMA_ASPECT * t.height {
        let (width, height) = PANORAMA_SIZE;
        let day = texture::resize(&t.rgba, t.width, t.height, width, height);
        let pixels = [bits16(&day), bits16(&by_night(&day, width))];
        (half_turn(&day), Some(Panorama { width, height, pixels }))
    } else {
        (texture::resize(&t.rgba, t.width, t.height, 256, 256), None)
    };
    let bck = |px: &[u8]| gfx::bck(&px.chunks_exact(4).flat_map(|p| [texture::rgb565(p[0], p[1], p[2]); 2]).collect::<Vec<u16>>());
    let bottom = &px[256 * 4 * 248..];
    let k = (bottom.len() / 4) as u32;
    let ground = std::array::from_fn(|c| (bottom.chunks_exact(4).map(|p| p[c] as u32).sum::<u32>() / k) as u8);
    Some(SkyPicture { bck: [bck(&px), bck(&by_night(&px, 256))], ground, panorama })
}

/// RGBA as the game's 16-bit pictures show it.
fn bits16(px: &[u8]) -> Vec<u8> {
    px.chunks_exact(4)
        .flat_map(|p| {
            let c = texture::rgb565(p[0], p[1], p[2]);
            let (r, g, b) = ((c >> 11) as u8, (c >> 5 & 63) as u8, (c & 31) as u8);
            [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, p[3]]
        })
        .collect()
}

/// The left half of a 512 x 256 RGBA picture of the whole turn; its last 32 columns fade
/// into those left of its first one, so that it tiles.
fn half_turn(px: &[u8]) -> Vec<u8> {
    const FADE: usize = 32;
    let mut out = Vec::with_capacity(256 * 256 * 4);
    for row in px.chunks_exact(512 * 4) {
        for x in 0..256 {
            let k = (x + FADE + 1).saturating_sub(256);
            let before = (x + 256) % 512;
            out.extend((0..4).map(|c| ((row[4 * x + c] as usize * (FADE - k) + row[4 * before + c] as usize * k) / FADE) as u8));
        }
    }
    out
}

/// An RGBA sky picture as the original tracks have it at
/// night: the day's one, at half its brightness at the top and a quarter from the hills down
/// (China's two pictures).
fn by_night(px: &[u8], width: u32) -> Vec<u8> {
    let mut out = px.to_vec();
    for (y, row) in out.chunks_exact_mut(4 * width as usize).enumerate() {
        let k = 0.5 - 0.26 * (y as f32 / 170.0).min(1.0);
        for p in row.chunks_exact_mut(4) {
            for c in &mut p[..3] {
                *c = (*c as f32 * k) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample scene's sky with a picture of `w` x `h`: its colour tells the column.
    fn with_sky(w: u32, h: u32) -> Scene {
        let mut scene = crate::sample::ring();
        let node = scene.nodes.iter().find(|n| n.role == Role::Sky).unwrap();
        let mat = scene.mesh(node.mesh.unwrap()).unwrap().face_material[0] as usize;
        let id = scene.materials[mat].texture;
        let t = scene.textures.iter_mut().find(|t| t.hash == id).unwrap();
        (t.width, t.height) = (w, h);
        t.rgba = (0..w * h).flat_map(|i| [(i % w * 256 / w) as u8, 100, 200, 255]).collect();
        scene
    }

    #[test]
    fn a_wide_sky_is_the_whole_turn() {
        let half = sky(&with_sky(512, 256)).unwrap();
        assert!(half.panorama.is_none());
        let wide = sky(&with_sky(2048, 512)).unwrap();
        let p = wide.panorama.unwrap();
        assert_eq!((p.width, p.height, p.pixels[0].len()), (512, 256, 512 * 256 * 4));
        // north at the left edge, south in the middle; darker by night
        assert_eq!((p.pixels[0][0], p.pixels[0][4 * 256]), (0, 132));
        assert_eq!(&p.pixels[1][..3], &[0, 48, 99]);
        assert_eq!(p.pixels[1][4 * 512 * 255 + 2], 49);
        // the game's own picture: the first half, its end fading into its start
        let red = |x: usize| u16::from_le_bytes([wide.bck[0][4 * x], wide.bck[0][4 * x + 1]]) >> 11;
        assert_eq!((red(0), red(128)), (0, 8));
        assert_eq!(wide.bck[0].len(), 512 * 256 * 2);
        assert_eq!(red(255), 255 >> 3);
    }

    #[test]
    fn renames() {
        assert_eq!(rename("MAP3H.UNR", 3, 8), "MAP8H.UNR");
        assert_eq!(rename("MAP30.BCK", 3, 8), "MAP80.BCK");
        assert_eq!(rename("CAMERAS3.MCM", 3, 8), "CAMERAS8.MCM");
        assert_eq!(rename("map3dat.dtr", 3, 8), "MAP8DAT.DTR");
        assert_eq!(rename("DEPTH1.DPT", 3, 8), "DEPTH1.DPT");
        assert_eq!(rename("ASMOKE.3DX", 3, 8), "ASMOKE.3DX");
    }

    /// The fingerprint tells tracks that drive differently apart, and only those.
    #[test]
    fn fingerprints() {
        let dtr = b"OSTACLES\r\nEND_LIST\r\nTRACK_DATA\r\n*--- ROAD KINDS ---\r\nEND_LIST\r\n";
        let files = [("GFX\\MAP32.DAT", sr_disc::dat::build(&[("ASMOKE.3DX", b"", false)])), ("DATA\\MAP3.DAT", sr_disc::dat::build(&[("MAP3DAT.DTR", dtr, true)]))];
        let templates = Templates::new(3, files.map(|(n, d)| (n.to_string(), d)).into());
        let of = |scene: &Scene| build(scene, &mut Default::default(), &templates, 8).unwrap().fingerprint;
        let changed = |change: &dyn Fn(&mut Scene)| {
            let mut scene = crate::sample::ring();
            change(&mut scene);
            of(&scene)
        };
        let ring = of(&crate::sample::ring());
        assert_eq!(of(&Scene::parse(&crate::sample::ring().to_bytes()).unwrap()), ring);
        // another picture on the road and higher walls beside it; a tree less; no sky
        assert_eq!(of(&crate::sample::ring_variant(1)), ring);
        assert_eq!(changed(&|s| drop(s.nodes.remove(s.nodes.iter().position(|n| n.name.contains("tree")).unwrap()))), ring);
        assert_eq!(changed(&|s| s.nodes.retain(|n| n.role != Role::Sky)), ring);
        // a corner of the road 10 cm higher; another surface; another start
        let road = |s: &Scene| s.nodes.iter().position(|n| n.role == Role::Road).unwrap();
        let mut all = vec![
            ring,
            changed(&|s| {
                let mesh = s.nodes[road(s)].mesh.unwrap();
                s.meshes.iter_mut().find(|m| m.id == mesh).unwrap().positions[40][1] += 0.1;
            }),
            changed(&|s| s.materials[0].props.set("roadkind", "gravel")),
            changed(&|s| {
                let start = &mut s.locators[0].matrix;
                (start[12], start[14]) = (start[12] + 20.0 * start[8], start[14] + 20.0 * start[10]);
            }),
        ];
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4);
    }
}
