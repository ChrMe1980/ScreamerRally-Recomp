//! Rally Japan's files, made at every start and served from memory: nothing of them is on disk, and
//! nothing of the player's game is in what this version ships.
//!
//! * The track's own, `MAP8...` and `ENVP8...`: the converter (`sr_track::compile`) makes them from
//!   our scene; the generic pieces every track has (smoke, tyre marks, start lights, the shape of the
//!   text data) come from an original track of the player's game ([`templates`]).
//! * Three archives that hold something for every track are served with Japan's part added
//!   ([`pictures`]): the loading screen and the menus' pictures in `GFX\GRAF2.DAT`, the title of the
//!   result pages in `GFX\GAME2.DAT`, the turning relief beside the menus' list in `GFX\MAPS2.DAT`.
//!   Every entry they had stays as it is.
//!
//! A file or an entry the program asks for and does not find ends the game, so [`make`] looks for all
//! of them ([`needed`]) before anything is changed. What else the program names by the track's
//! number, the list of the spectators' sounds, is one of the originals (`super::race`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use sr_disc::dat;
use sr_track::compile::{self, Build, Templates};
use sr_track::scene::Scene;

use super::{MAP, Sprites};
use crate::extracars::{entry, in_miles};
use crate::spr::append_sprites;

/// Japan's pictures in the game's own formats. For the menus (`MENUH.SPR`): 0 the lists' plate lit,
/// 1 grey, 2 the picture beside the list, 3 the league page's plate, 4 the panel in Italian, 5 in
/// English.
static MENU: &[u8] = include_bytes!("../../../../tracks/japan/game/menu.spr");
/// The title of the result pages (`GAMEH.SPR`).
static TITLE: &[u8] = include_bytes!("../../../../tracks/japan/game/game.spr");
/// The loading screen, Italian and English.
static LOADING: [&[u8]; 2] = [include_bytes!("../../../../tracks/japan/game/load_it.bkk"), include_bytes!("../../../../tracks/japan/game/load_en.bkk")];
/// The relief: its model, whose polygons all name material [`RELIEF_MATERIAL`] of the reliefs'
/// library, and that material's picture (256 x 256 texels, 256 colours).
static RELIEF: &[u8] = include_bytes!("../../../../tracks/japan/game/relief.3dx");
static RELIEF_COLOURS: &[u8] = include_bytes!("../../../../tracks/japan/game/relief.hic");
static RELIEF_TEXELS: &[u8] = include_bytes!("../../../../tracks/japan/game/relief.raw");
/// The next one after the 65 of the disc's `MAPS.MLB`.
const RELIEF_MATERIAL: usize = 65;

/// What [`make`] made.
pub struct Made {
    /// By name below the game's folder.
    pub files: Vec<(String, Arc<[u8]>)>,
    pub sprites: Sprites,
    /// What the files have no place for (its own list of files is empty: they are in `files`).
    pub build: Build,
    /// What a recorded race depends on (`sr_track::compile::Build::fingerprint`): another number,
    /// and replays and ghosts of this track do not fit it any more.
    pub fingerprint: u64,
}

/// `read` gives the game's files by their names below its folder, with the extra cars in them.
///
/// The start of the game waits for this, so what does not depend on each other runs at the same
/// time; `read` is called on this thread only.
pub fn make(read: &dyn Fn(&str) -> Option<Vec<u8>>, scene: &Path) -> Result<Made, String> {
    let started = Instant::now();
    let editor = crate::trackedit::enabled();
    let (mut build, archives, sprites) = std::thread::scope(|s| {
        let scene = s.spawn(move || read_scene(scene, editor));
        let templates = templates(read)?;
        let build = s.spawn(move || {
            let build = |scene: &Scene| compile::build(scene, &mut Default::default(), &templates, MAP).map_err(|e| format!("the track cannot be built: {e}"));
            match scene.join().unwrap().and_then(|scene| build(&scene)) {
                // (the track editor is what puts a good scene in the place of a bad one)
                Err(e) if editor => {
                    crate::warn!("Rally Japan: {e}: the sample track in its place");
                    build(&sr_track::sample::ring())
                }
                built => built,
            }
        });
        let pictures = pictures(read);
        // (the scene's faults first: they are the likelier ones)
        let build = build.join().unwrap()?;
        let (archives, sprites) = pictures?;
        Ok::<_, String>((build, archives, sprites))
    })?;
    for w in &build.warnings {
        crate::warn!("Rally Japan: {w}");
    }
    let mut files: Vec<(String, Arc<[u8]>)> = std::mem::take(&mut build.files).into_iter().map(|(name, data)| (name, data.into())).collect();
    files.extend(archives);
    if let Some(missing) = missing(&files) {
        return Err(format!("{missing} could not be made with this game"));
    }
    crate::info!("Rally Japan: files made in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    Ok(Made { files, sprites, fingerprint: build.fingerprint, build })
}

/// The scene Japan is made from. The track `editor` also starts without one, on the sample track, so
/// that the first scene Maya sends finds its place.
fn read_scene(path: &Path, editor: bool) -> Result<Scene, String> {
    if !path.is_file() {
        if editor {
            crate::info!("Rally Japan: no {} yet, the sample track in its place", path.display());
            return Ok(sr_track::sample::ring());
        }
        return Err(format!("there is no {}", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    Scene::parse(&bytes).map_err(|e| format!("{} is not a scene this version can read: {e}", path.display()))
}

/// The archives and entries the program opens for track file number `map` and for no other
/// (docs/re/track/loading.md): for a race by day or in fog (0) and at night (1), for its loading
/// screen, the menus and the result pages.
fn needed(map: u32) -> Vec<(String, Vec<String>)> {
    let names = |n: &[&str]| n.iter().map(|n| n.replace('#', &map.to_string())).collect::<Vec<String>>();
    let race = [
        "MAP#.HIC", "MAP#.MLB", "MAP#0.BCK", "MAP#1.BCK", "MAP#H.UNR", "MAP#H.MMP", "MAP#L.UNR", "MAP#L.MMP", "MISC.HIC", "MISC.MLB", "ASMOKE.3DX", "A2SMOKE.3DX", "ASHADOW.3DX", "AZTRI.3DX",
        "AZ1TRI.3DX",
    ];
    vec![
        // (NEW.SR is empty: the program only looks whether it is there. Obstacles would ask for
        // MAP8OST.SPL, but the converter's tracks have none; MAP8.PTH has the places of the cheers)
        (format!("DATA\\MAP{map}.DAT"), names(&["NEW.SR", "MAP#DAT.DTR", "MAP#OPP.SPL", "MAP#DIR.SPL", "MAP#.PTH", "CAMERAS#.MCM"])),
        (format!("GFX\\MAP{map}2.DAT"), names(&race)),
        (format!("GFX\\ENVP{map}02.DAT"), names(&["ENV.HIC", "ENV.MLB"])),
        (format!("GFX\\ENVP{map}12.DAT"), names(&["ENV.HIC", "ENV.MLB"])),
        ("GFX\\GRAF2.DAT".into(), names(&["LOAD_#H.BKK", "MENUH.SPR"])),
        ("GFX\\GAME2.DAT".into(), names(&["GAMEH.SPR"])),
        ("GFX\\MAPS2.DAT".into(), names(&["AMAP#-VS.3DX", "MAPS.MLB", "MAPS.HIC"])),
    ]
}

/// The first of [`needed`] that is not in `files`.
fn missing(files: &[(String, Arc<[u8]>)]) -> Option<String> {
    needed(MAP).into_iter().find_map(|(name, entries)| {
        let Some((_, data)) = files.iter().find(|f| f.0 == name) else { return Some(name) };
        let Ok(archive) = dat::Archive::parse(data) else { return Some(name) };
        entries.into_iter().find(|e| archive.find(e).is_none()).map(|e| format!("{e} in {name}"))
    })
}

type Archives = Vec<(String, Arc<[u8]>)>;

/// The game's archives with Japan's pictures in them (in the game's language where there is writing
/// on them), and the new sprites' numbers.
fn pictures(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<(Archives, Sprites), String> {
    let file = |name: &str| read(name).ok_or_else(|| format!("the game's {name} cannot be read"));
    let served = |name: &str, archive: &[u8], entries: &[(&str, &[u8])]| -> Result<(String, Arc<[u8]>), String> {
        Ok((name.to_string(), dat::with_entries(archive, entries).map_err(|e| format!("{name}: {e}"))?.into()))
    };
    let english = in_miles(&file("DATA\\LOCAL.DAT")?)? as usize;
    let mut files = Vec::new();

    let name = "GFX\\GRAF2.DAT";
    let graf = file(name)?;
    let (menu, plate) = append_sprites(&entry(&graf, "MENUH.SPR")?, MENU, &[0, 1, 2, 3, 4 + english]).map_err(|e| format!("MENUH.SPR: {e}"))?;
    files.push(served(name, &graf, &[("MENUH.SPR", &menu), (&format!("LOAD_{MAP}H.BKK"), LOADING[english])])?);

    let name = "GFX\\GAME2.DAT";
    let game = file(name)?;
    let (race, title) = append_sprites(&entry(&game, "GAMEH.SPR")?, TITLE, &[0]).map_err(|e| format!("GAMEH.SPR: {e}"))?;
    files.push(served(name, &game, &[("GAMEH.SPR", &race)])?);

    let name = "GFX\\MAPS2.DAT";
    let maps = file(name)?;
    let own = format!("AMAP{MAP}-VS.3DX");
    let library = entry(&maps, "MAPS.MLB").and_then(|mlb| with_material(&mlb, &entry(&maps, "MAPS.HIC")?, RELIEF_COLOURS, RELIEF_TEXELS));
    files.push(match library {
        Ok((mlb, hic, RELIEF_MATERIAL)) => served(name, &maps, &[("MAPS.MLB", &mlb), ("MAPS.HIC", &hic), (&own, RELIEF)])?,
        other => {
            let why = other.map_or_else(|e| e, |(_, _, n)| format!("{n} materials"));
            crate::warn!("Rally Japan: the reliefs of this game are not the ones known ({why}): Rally China's stands for Japan's");
            served(name, &maps, &[(&own, &entry(&maps, &format!("AMAP{}-VS.3DX", super::TEMPLATE))?)])?
        }
    });
    Ok((files, Sprites { plate, plate_grey: plate + 1, preview: plate + 2, league: plate + 3, panel: plate + 4, title }))
}

/// Side of the texels' pages in a material library: a picture's rows lie this many bytes apart.
const PITCH: usize = 256;
const MATERIAL: usize = 0x20;

/// A material library and its palettes with one opaque material of [`PITCH`] x [`PITCH`] texels
/// behind the last, whose number is given back.
///
/// The library (docs/re/track/gfx.md, "MLB"): the directory {type, frame list, width, height, palette,
/// 0, 0, 0}, ended by an entry of zeros; the frame lists {count, 0, texel offsets}; the texels. The
/// program keeps everything before the first texel, so the new frame list must lie there too: what
/// follows the directory moves down by a page, the new texels go to the end, and nothing of the old
/// materials changes but the offsets.
fn with_material(mlb: &[u8], hic: &[u8], colours: &[u8], texels: &[u8]) -> Result<(Vec<u8>, Vec<u8>, usize), String> {
    let word = |b: &[u8], at: usize| Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().unwrap()) as usize);
    let short = "MAPS.MLB ends too early";
    let mut n = 0;
    // the places of the texel offsets (materials may share a frame list), and the first texel's
    let (mut offsets, mut lists_end, mut texels_at) = (std::collections::BTreeSet::new(), 0, mlb.len());
    loop {
        let [kind, list, w, h] = [0, 4, 8, 12].map(|k| word(mlb, MATERIAL * n + k));
        let (kind, list, w, h) = (kind.ok_or(short)?, list.ok_or(short)?, w.ok_or(short)?, h.ok_or(short)?);
        if [kind, list, w, h] == [0; 4] {
            break;
        }
        n += 1;
        if list == 0 {
            continue;
        }
        let count = word(mlb, list).ok_or(short)?;
        if !(1..=PITCH).contains(&w) || !(1..=2 * PITCH).contains(&h) || !(1..=512).contains(&count) {
            return Err(format!("MAPS.MLB: material {} has {count} pictures of {w} x {h}", n - 1));
        }
        for at in (0..count).map(|k| list + 8 + 4 * k) {
            let texel = word(mlb, at).ok_or(short)?;
            if texel.checked_add(PITCH * (h - 1) + w).is_none_or(|end| end > mlb.len()) {
                return Err(short.into());
            }
            offsets.insert(at);
            lists_end = lists_end.max(at + 4);
            texels_at = texels_at.min(texel);
        }
    }
    let directory = MATERIAL * (n + 1);
    if lists_end > texels_at || offsets.first().is_some_and(|&o| o < directory + 8) {
        return Err("MAPS.MLB: its parts are not in the order known".into());
    }
    let palettes = word(hic, 0).filter(|&p| p % 512 == 0 && p + 8 == hic.len()).ok_or("MAPS.HIC: its size is not the palettes'")?;
    if colours.len() != 512 || texels.len() != PITCH * PITCH {
        return Err(format!("the new picture has {} bytes of colours and {} texels", colours.len(), texels.len()));
    }

    let words = |w: &[usize]| w.iter().flat_map(|&v| (v as u32).to_le_bytes()).collect::<Vec<u8>>();
    let mut out = mlb[..directory].to_vec();
    out.resize(directory + PITCH, 0);
    out.extend_from_slice(&mlb[directory..]);
    // aligned to a page (as the texels of the disc's files)
    out.resize(out.len().next_multiple_of(PITCH), 0);
    let (new_list, new_texels) = (directory + MATERIAL, out.len());
    let mut down = |at: usize| {
        let moved = word(&out, at).unwrap() + PITCH;
        out[at..at + 4].copy_from_slice(&words(&[moved]));
    };
    (0..n).map(|i| MATERIAL * i + 4).filter(|&at| word(mlb, at) != Some(0)).for_each(&mut down);
    offsets.iter().for_each(|&at| down(at + PITCH));
    // the new entry in the place of the zeros, which follow it now
    out[MATERIAL * n..][..20].copy_from_slice(&words(&[0x10, new_list, PITCH, PITCH, palettes]));
    out[new_list..][..12].copy_from_slice(&words(&[1, 0, new_texels]));
    out.extend_from_slice(texels);

    let mut hic = [&words(&[palettes + 512, n + 1]), &hic[8..]].concat();
    hic.extend_from_slice(colours);
    Ok((out, hic, n))
}

/// The template track's archives, as the game would open them: its graphics and data
/// archives (required) and the environment maps there are (the 3dfx build reads
/// `ENVP<n>02` / `ENVP<n>12`; the CD also holds the software build's `ENVP<n>01` / `11`, the
/// DOS game folder does not).
pub fn templates(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Templates, String> {
    let track = super::TEMPLATE;
    let mut files = HashMap::new();
    for name in [format!("GFX\\MAP{track}2.DAT"), format!("DATA\\MAP{track}.DAT")] {
        let data = read(&name).ok_or_else(|| format!("the game's {name} (the template track's files) cannot be read"))?;
        files.insert(name, data);
    }
    for c in 0..2 {
        for k in 1..=2 {
            let name = format!("GFX\\ENVP{track}{c}{k}.DAT");
            if let Some(data) = read(&name) {
                files.insert(name, data);
            }
        }
    }
    let mut t = Templates::new(track, files);
    // the flying bits of the originals the other road kinds come from (a build warns
    // where one it needs is missing)
    for other in Templates::bits_tracks(track) {
        let name = format!("GFX\\MAP{other}2.DAT");
        if let Err(e) = read(&name).ok_or_else(|| format!("{name} cannot be read")).and_then(|d| t.add_bits(other, &d)) {
            crate::warn!("new track: {e}");
        }
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spr::tests::{picture, spr};
    use crate::spr::{MAX_PIXELS, Spr};

    fn word(b: &[u8], at: usize) -> usize {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
    }

    /// A library of `n` materials as the disc's reliefs have it, with one palette less than
    /// materials: number 3 has no picture, 11 has number 10's frame list, 20 has two pictures.
    fn library(n: usize) -> (Vec<u8>, Vec<u8>) {
        let words = |w: &[usize]| w.iter().flat_map(|&v| (v as u32).to_le_bytes()).collect::<Vec<u8>>();
        let (lists, size) = (MATERIAL * (n + 1), |i: usize| (4 + i % 8, 1 + i % 5));
        let texels = (lists + 16 * n).next_multiple_of(PITCH);
        let mut mlb = vec![0; texels];
        for i in 0..n {
            let ((w, h), list) = (size(i), lists + 16 * if i == 11 { 10 } else { i });
            let entry = if i == 3 { [0x10, 0, 0, 0, 0] } else { [0x10, list, w, h, 512 * (i % (n - 1))] };
            mlb[MATERIAL * i..][..20].copy_from_slice(&words(&entry));
            let frames = if i == 20 { 2 } else { 1 };
            mlb[lists + 16 * i..][..8].copy_from_slice(&words(&[frames, 0]));
            for k in 0..frames {
                let at = mlb.len();
                mlb[lists + 16 * i + 8 + 4 * k..][..4].copy_from_slice(&words(&[at]));
                mlb.extend((0..PITCH * 5).map(|t| (t * 7 + i * 31 + k * 100) as u8));
            }
        }
        let mut hic = words(&[512 * (n - 1), n]);
        hic.extend((0..512 * (n - 1)).map(|b| (b * 13 + b / 512) as u8));
        (mlb, hic)
    }

    /// What is seen of each material of a library: its type and size, and its pictures' colours.
    fn materials(mlb: &[u8], hic: &[u8]) -> Vec<([usize; 3], Vec<Vec<u16>>)> {
        assert_eq!((word(hic, 0) + 8, word(hic, 0) % 512), (hic.len(), 0));
        let entries = (0..).map(|i| [0, 4, 8, 12, 16].map(|k| word(mlb, MATERIAL * i + k))).take_while(|e| e[..4] != [0; 4]);
        entries
            .map(|[kind, list, w, h, palette]| {
                let colour = |texel: u8| u16::from_le_bytes(hic[8 + palette + 2 * texel as usize..][..2].try_into().unwrap());
                let frames = if list == 0 { 0 } else { word(mlb, list) };
                let picture = |k: usize| (0..h).flat_map(|y| &mlb[word(mlb, list + 8 + 4 * k) + PITCH * y..][..w]).map(|&t| colour(t)).collect();
                ([kind, w, h], (0..frames).map(picture).collect())
            })
            .collect()
    }

    /// The first texel of a library: the program keeps what is before it.
    fn first_texel(mlb: &[u8]) -> usize {
        let lists = (0..).map(|i| MATERIAL * i).take_while(|&at| mlb[at..at + 16] != [0; 16]).map(|at| word(mlb, at + 4)).filter(|&l| l != 0);
        lists.flat_map(|l| (0..word(mlb, l)).map(move |k| word(mlb, l + 8 + 4 * k))).min().unwrap()
    }

    /// The material each polygon of a model of one part names (docs/re/track/gfx.md, "3DX").
    fn polygon_materials(model: &[u8]) -> Vec<usize> {
        let part = word(model, 0x18);
        let order = part + word(model, part + 0x28);
        let half = |at: usize| u16::from_le_bytes(model[at..at + 2].try_into().unwrap()) as usize;
        (0..word(model, part + 0x14)).map(|i| half(part + half(order + 2 * i) + 4) / MATERIAL).collect()
    }

    #[test]
    fn a_material_more() {
        let (mlb, hic) = library(65);
        let old = materials(&mlb, &hic);
        assert_eq!((old.len(), old[3].1.len(), old[20].1.len()), (65, 0, 2));
        let (new_mlb, new_hic, n) = with_material(&mlb, &hic, RELIEF_COLOURS, RELIEF_TEXELS).unwrap();
        let new = materials(&new_mlb, &new_hic);
        assert_eq!((n, new.len()), (RELIEF_MATERIAL, 66));
        assert!(new[..65] == old[..]);
        let ours: Vec<u16> = RELIEF_TEXELS.iter().map(|&t| u16::from_le_bytes(RELIEF_COLOURS[2 * t as usize..][..2].try_into().unwrap())).collect();
        assert!(new[65] == ([0x10, 256, 256], vec![ours]));
        // the frame lists all lie before the first texel, its own too
        let own = word(&new_mlb, MATERIAL * 65 + 4);
        assert!(own + 12 <= first_texel(&new_mlb));
        assert_eq!((word(&new_mlb, own + 8) % PITCH, word(&new_hic, 4)), (0, 66));
        // and once more
        let (again_mlb, again_hic, n) = with_material(&new_mlb, &new_hic, RELIEF_COLOURS, RELIEF_TEXELS).unwrap();
        assert_eq!(n, 66);
        assert!(materials(&again_mlb, &again_hic)[..66] == new[..]);
    }

    #[test]
    fn another_library() {
        let (mlb, hic) = library(65);
        let add = |mlb: &[u8], hic: &[u8]| with_material(mlb, hic, RELIEF_COLOURS, RELIEF_TEXELS).map(|r| r.2);
        // cut anywhere before its last texel (4 x 5 of them, in the last 5 rows): refused, nothing
        // read beyond the end
        let last = mlb.len() - PITCH + 4;
        assert!(add(&mlb[..last], &hic).is_ok());
        for end in (0..last).step_by(97).chain([last - 1]) {
            assert!(add(&mlb[..end], &hic).is_err(), "{end}");
        }
        assert!(add(&mlb, &hic[..hic.len() - 1]).is_err() && add(&mlb, &[]).is_err());
        let changed = |at: usize, v: u32| {
            let mut m = mlb.clone();
            m[at..at + 4].copy_from_slice(&v.to_le_bytes());
            add(&m, &hic)
        };
        // a wild frame list, size, number of pictures, picture; a list behind the texels
        let list = word(&mlb, MATERIAL * 5 + 4);
        for (at, v) in [(MATERIAL * 5 + 4, u32::MAX - 2), (MATERIAL * 5 + 8, 257), (MATERIAL * 5 + 12, 0), (list, 0), (list, 9000), (list + 8, u32::MAX - 1), (MATERIAL * 5 + 4, mlb.len() as u32 - 2000)] {
            assert!(changed(at, v).is_err(), "{at:#x} {v:#x}");
        }
        assert!(with_material(&mlb, &hic, &[0; 100], RELIEF_TEXELS).is_err());
    }

    /// What ships with this version has the sizes and the form the program expects.
    #[test]
    fn own_files() {
        let sizes = |file: &[u8]| {
            let s = Spr::parse(file).unwrap();
            assert!((0..s.count).all(|i| s.record(i)[2] * s.record(i)[3] <= MAX_PIXELS && s.record(i)[3] <= 400));
            (0..s.count).map(|i| (s.record(i)[2], s.record(i)[3])).collect::<Vec<_>>()
        };
        assert_eq!(sizes(MENU), [(149, 51), (149, 51), (376, 243), (186, 64), (186, 400), (186, 400)]);
        assert_eq!(sizes(TITLE), [(288, 100)]);
        for screen in LOADING {
            assert_eq!(&screen[..4], b"VK56");
            assert_eq!([4, 8, 12, 16, 20].map(|at| word(screen, at)), [256, 640, 400, 640 * 400, 0]);
            assert_eq!(screen.len(), 24 + 512 + 640 * 400);
        }
        assert_eq!((RELIEF_COLOURS.len(), RELIEF_TEXELS.len()), (512, 256 * 256));
        let named = polygon_materials(RELIEF);
        assert!(!named.is_empty() && named.iter().all(|&m| m == RELIEF_MATERIAL));
    }

    /// A small game: what [`make`] reads of the real one, with `materials` reliefs' pictures.
    fn game(speed: &str, materials: usize) -> HashMap<String, Vec<u8>> {
        let pictures = |n| spr(&vec![(2, 2); n]);
        let archive = |names: &[&str]| dat::build(&names.iter().map(|&n| (n, n.as_bytes(), false)).collect::<Vec<_>>());
        let (mlb, hic) = library(materials);
        let dtr = b"OSTACLES\r\nEND_LIST\r\nTRACK_DATA\r\n*--- ROAD KINDS ---\r\nEND_LIST\r\n";
        let track = [
            "MISC.HIC", "MISC.MLB", "MAP3.HIC", "MAP3.MLB", "MAP30.BCK", "MAP31.BCK", "MAP3H.UNR", "MAP3H.MMP", "ASMOKE.3DX", "A2SMOKE.3DX", "ASHADOW.3DX", "AZTRI.3DX", "AZ1TRI.3DX",
        ];
        let files = [
            ("GFX\\MAP32.DAT", archive(&track)),
            ("DATA\\MAP3.DAT", dat::build(&[("MAP3DAT.DTR", dtr, true)])),
            ("GFX\\ENVP302.DAT", archive(&["ENV.HIC", "ENV.MLB"])),
            ("GFX\\ENVP312.DAT", archive(&["ENV.HIC", "ENV.MLB"])),
            ("DATA\\LOCAL.DAT", dat::build(&[("GAME.TXT", format!("A\r\n{speed}\r\n").as_bytes(), true)])),
            ("GFX\\GRAF2.DAT", dat::build(&[("LOAD_3H.BKK", b"3", false), ("MENUH.SPR", &pictures(5), false)])),
            ("GFX\\GAME2.DAT", dat::build(&[("GAMEH.SPR", &pictures(3), false), ("GAMEH.FNT", b"f", false)])),
            ("GFX\\MAPS2.DAT", dat::build(&[("AMAP3-VS.3DX", b"china", false), ("MAPS.MLB", &mlb, false), ("MAPS.HIC", &hic, false)])),
        ];
        files.map(|(name, data)| (name.to_string(), data)).into()
    }

    /// A scene in a file, for as long as it lives.
    struct File(std::path::PathBuf);

    impl File {
        fn new(name: &str, bytes: &[u8]) -> File {
            let path = std::env::temp_dir().join(format!("sr-japan-{}-{name}.srts", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            File(path)
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn made<'a>(made: &'a Made, name: &str) -> &'a [u8] {
        &made.files.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("no {name}")).1
    }

    /// Everything [`make`] gives, from a small game and the sample track.
    #[test]
    fn a_small_game() {
        let ring = File::new("ring", &sr_track::sample::ring().to_bytes());
        for (english, speed) in ["KMH", "MPH"].into_iter().enumerate() {
            let game = game(speed, 65);
            let m = make(&|name| game.get(name).cloned(), &ring.0).unwrap();
            assert_eq!(missing(&m.files), None);
            assert_eq!(m.sprites, Sprites { plate: 5, plate_grey: 6, preview: 7, league: 8, panel: 9, title: 3 });
            assert_eq!(entry(made(&m, "GFX\\GRAF2.DAT"), "LOAD_8H.BKK").unwrap(), LOADING[english]);
            assert_eq!(entry(made(&m, "GFX\\GRAF2.DAT"), "LOAD_3H.BKK").unwrap(), b"3");
            let (menu, own) = (entry(made(&m, "GFX\\GRAF2.DAT"), "MENUH.SPR").unwrap(), Spr::parse(MENU).unwrap());
            assert!(picture(&Spr::parse(&menu).unwrap(), m.sprites.panel as usize) == picture(&own, 4 + english));
            assert_eq!(entry(made(&m, "GFX\\MAPS2.DAT"), "AMAP8-VS.3DX").unwrap(), RELIEF);
            assert_eq!(m.fingerprint, m.build.fingerprint);
            assert!(m.build.files.is_empty() && !m.build.summary.is_empty());
        }
    }

    /// Reliefs other than the ones known stay, and China's stands for Japan's; an archive that
    /// is not there is an error that names it.
    #[test]
    fn another_game() {
        let ring = File::new("another", &sr_track::sample::ring().to_bytes());
        let other = game("KMH", 64);
        let m = make(&|name| other.get(name).cloned(), &ring.0).unwrap();
        let maps = made(&m, "GFX\\MAPS2.DAT");
        assert_eq!(entry(maps, "AMAP8-VS.3DX").unwrap(), b"china");
        assert!(["MAPS.MLB", "MAPS.HIC"].iter().all(|n| entry(maps, n) == entry(&other["GFX\\MAPS2.DAT"], n)));

        let game = game("KMH", 65);
        for name in game.keys() {
            let error = make(&|n| game.get(n).filter(|_| n != name).cloned(), &ring.0).err();
            let named = if let Some(rest) = name.strip_prefix("GFX\\ENVP3") { format!("GFX\\ENVP8{rest}") } else { name.clone() };
            assert!(error.as_ref().is_some_and(|e| e.contains(&named)), "{name}: {error:?}");
        }
    }

    #[test]
    fn the_scene_file() {
        let _one = crate::bench::alone();
        let (none, broken) = (std::env::temp_dir().join("sr-japan-none.srts"), File::new("broken", b"SRTS, but no scene"));
        assert!(read_scene(&none, false).unwrap_err().contains("sr-japan-none.srts"));
        assert!(read_scene(&none, true).is_ok());
        assert!(read_scene(&broken.0, true).unwrap_err().contains("not a scene"));
        let game = game("KMH", 65);
        assert!(make(&|name| game.get(name).cloned(), &none).err().unwrap().contains("there is no"));
        // a scene without a road
        let mut scene = sr_track::sample::ring();
        scene.nodes.retain(|n| n.role != sr_track::scene::Role::Road);
        let bare = File::new("bare", &scene.to_bytes());
        assert!(make(&|name| game.get(name).cloned(), &bare.0).err().unwrap().contains("no road"));
    }

    /// The scene to test with: `SR_TEST_SCENE`, else the shipped one, else the sample track.
    fn scene() -> File {
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tracks/rally_japan.srts");
        let given = std::env::var_os("SR_TEST_SCENE").map(Into::into).or_else(|| shipped.is_file().then_some(shipped));
        let bytes = given.map_or_else(|| sr_track::sample::ring().to_bytes(), |path| std::fs::read(path).unwrap());
        File::new("disc", &bytes)
    }

    /// An empty folder for the game's drive C:, of its own for each test.
    fn c_root(test: &str) -> std::path::PathBuf {
        std::env::current_exe().unwrap().with_file_name(format!("japan-{test}-{}", std::process::id()))
    }

    /// With the real game, for each choice of extra cars: every file is there, what the archives
    /// had stays byte for byte, and the new pictures are where their numbers say.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn with_the_disc() {
        let _one = crate::bench::alone();
        let (disc, scene, c_root) = (crate::bench::disc(), scene(), c_root("files"));
        let mut fingerprints = Vec::new();
        for (cars, first) in [([false, false], [0x8a, 0x35]), ([true, false], [0x90, 0x37]), ([false, true], [0x90, 0x37]), ([true, true], [0x94, 0x39])] {
            let m = crate::bench::machine(&disc, &c_root);
            let read = |m: &crate::Machine, name: &str| m.vfs.read_all(&format!("C:\\SR\\{name}"));
            if cars == [false; 2] {
                // the list of what is needed is right for the original rallies (the Stadium's file has
                // no night sky)
                for (name, entries) in (1..=6).flat_map(needed) {
                    let data = read(m, &name).unwrap_or_else(|| panic!("no {name}"));
                    entries.iter().for_each(|e| assert!(entry(&data, e).is_ok(), "no {e} in {name}"));
                }
            }
            crate::extracars::install(m, cars).unwrap();
            let made = make(&|name| read(m, name), &scene.0).unwrap();
            fingerprints.push(made.fingerprint);
            let s = made.sprites;
            println!("{cars:?}: {s:?}, {:016x}, {}", made.fingerprint, made.build.summary);
            assert_eq!([s.plate, s.title], first.map(|n| n as u32));
            assert_eq!([s.plate_grey, s.preview, s.league, s.panel], [1, 2, 3, 4].map(|k| s.plate + k));

            let english = in_miles(&read(m, "DATA\\LOCAL.DAT").unwrap()).unwrap() as usize;
            let changed = ["MENUH.SPR", "GAMEH.SPR", "MAPS.MLB", "MAPS.HIC"];
            for (name, added) in [("GFX\\GRAF2.DAT", "LOAD_8H.BKK"), ("GFX\\GAME2.DAT", ""), ("GFX\\MAPS2.DAT", "AMAP8-VS.3DX")] {
                let (before, after) = (read(m, name).unwrap(), self::made(&made, name));
                let (before, after) = (dat::Archive::parse(&before).unwrap(), dat::Archive::parse(after).unwrap());
                for (i, e) in before.entries().iter().enumerate() {
                    let now = &after.entries()[i];
                    assert_eq!(now.name, e.name);
                    let same = after.read(now).unwrap() == before.read(e).unwrap();
                    assert_eq!(same, !changed.contains(&e.name.to_ascii_uppercase().as_str()), "{}", e.name);
                }
                let new: Vec<&str> = after.entries()[before.entries().len()..].iter().map(|e| e.name.as_str()).collect();
                assert_eq!(new.join(" "), added);
                // (the program's table of models keeps 11 letters of a name)
                assert!(added.trim_end_matches(".3DX").len() <= 11);
                let old_and_new = |entry: &str| [&before, &after].map(|a| a.read(a.find(entry).unwrap()).unwrap());
                let sprites = |entry: &str, own: &[u8], at: &[(u32, usize)]| {
                    let files = old_and_new(entry);
                    let files = files.each_ref().map(|f| f.as_slice());
                    let [old, new, own] = [files[0], files[1], own].map(|f| Spr::parse(f).unwrap());
                    assert_eq!(new.count, old.count + at.len());
                    (0..old.count).for_each(|i| assert!(picture(&new, i) == picture(&old, i), "{entry} {i}"));
                    at.iter().for_each(|&(i, k)| assert!(picture(&new, i as usize) == picture(&own, k), "{entry} {i:#x}"));
                    assert!((0..new.count).all(|i| new.record(i)[2] * new.record(i)[3] <= MAX_PIXELS));
                };
                match name {
                    "GFX\\GRAF2.DAT" => {
                        sprites("MENUH.SPR", MENU, &[(s.plate, 0), (s.plate_grey, 1), (s.preview, 2), (s.league, 3), (s.panel, 4 + english)]);
                        // the loading screen has the form of an original one
                        let [one, ours] = ["LOAD_1H.BKK", "LOAD_8H.BKK"].map(|n| after.read(after.find(n).unwrap()).unwrap());
                        assert_eq!((ours.len(), &ours[..24]), (one.len(), &one[..24]));
                        assert_eq!(ours, LOADING[english]);
                    }
                    "GFX\\GAME2.DAT" => sprites("GAMEH.SPR", TITLE, &[(s.title, 0)]),
                    _ => {
                        let ([mlb, new_mlb], [hic, new_hic]) = (old_and_new("MAPS.MLB"), old_and_new("MAPS.HIC"));
                        let (old, new) = (materials(&mlb, &hic), materials(&new_mlb, &new_hic));
                        assert!(new.len() == RELIEF_MATERIAL + 1 && new[..RELIEF_MATERIAL] == old[..]);
                        assert_eq!(word(&new_mlb, MATERIAL * RELIEF_MATERIAL + 16), 0x8000);
                        // the model asks for that material, as the others' do for theirs
                        let model = after.read(after.find("AMAP8-VS.3DX").unwrap()).unwrap();
                        assert!(polygon_materials(&model).iter().all(|&m| m == RELIEF_MATERIAL));
                        let china = after.read(after.find("AMAP3-VS.3DX").unwrap()).unwrap();
                        assert!(polygon_materials(&china).iter().all(|&m| m < RELIEF_MATERIAL));
                    }
                }
            }

            // served, the program finds all of it by the names it makes (`c:\sr\gfx\map82.dat`)
            let count = made.files.len();
            crate::vfs::add_extended_files(made.files);
            assert_eq!(count, 9);
            for (name, entries) in needed(MAP) {
                let path = m.vfs.absolute(format!("c:\\sr\\{}", name.to_ascii_lowercase()).as_bytes());
                let data = m.vfs.read_all(&path).unwrap();
                entries.iter().for_each(|e| assert!(!entry(&data, e).unwrap().is_empty() || e == "NEW.SR", "{e} in {name}"));
            }
        }
        assert!(fingerprints.iter().all(|&f| f == fingerprints[0]));
        let _ = std::fs::remove_dir_all(&c_root);
    }

    /// The program's own converter (its size pass cc714, the conversion ccae4) takes the longer
    /// library: the same textures as before, and the new one with its picture's colours.
    #[test]
    #[ignore = "needs the game's disc: SR_TEST_DISC"]
    fn the_program_takes_the_relief() {
        use crate::guest::EntryRegs;
        use crate::hooks::HookResult;
        use crate::mem;

        const LIBRARY: u32 = 0x14739c;
        const PALETTES: u32 = 0x147348;
        const CONVERTED: u32 = 0x1479cc;
        /// Texture records of 38h bytes: the texels' size in bytes at +8, the format at +24h (5: numbers
        /// of colours, whose palette of 1 KB follows the texels), the texels at +28h.
        const RECORDS: u32 = 0x1479d4;
        let stops = [0x5423c, 0x5434c];
        let c_root = c_root("relief");
        let bench = crate::bench::Bench::new(&crate::bench::disc(), &c_root, &[(0x52795, 0), (0x526ce, 0)], &stops, |m| {
            let now = unsafe { mem::slice(m.img.link(0x52330), 5) }.to_vec();
            let allocate = |_: &mut crate::Machine, f: &mut crate::cpu::HookFrame, _: u32| {
                f.eax = mem::alloc_guest(f.ebx).unwrap();
                HookResult::Return(0)
            };
            m.install_hook_arg("allocate", 0x52330, &now, allocate, 0).unwrap();
        });
        let guest = |bytes: &[u8]| {
            let at = mem::alloc_guest(bytes.len() as u32).unwrap();
            unsafe { mem::slice_mut(at, bytes.len() as u32) }.copy_from_slice(bytes);
            at
        };
        // each material's textures: their bytes, all sizes one after the other
        let convert = |mlb: &[u8], hic: &[u8]| -> Vec<Vec<Vec<u8>>> {
            bench.wr(LIBRARY, guest(mlb));
            bench.wr(PALETTES, guest(&hic[8..]));
            bench.wr(0x12374c, 1f32.to_bits());
            let ebp = bench.stack + 0x40000 + 0x400;
            bench.run(0x54234, EntryRegs { ebp, ..Default::default() }, &[]);
            let size = bench.local(0x400 - 0x10);
            assert!(size as usize > first_texel(mlb), "{size:#x}");
            bench.wr(CONVERTED, mem::alloc_guest(size).unwrap());
            bench.run(0x54347, EntryRegs { eax: size, edx: 1, ebp, ..Default::default() }, &[]);
            let converted = bench.rd(CONVERTED);
            let header = unsafe { mem::slice(converted, first_texel(mlb) as u32) };
            let lists = (0..).map(|i| MATERIAL * i).take_while(|&at| header[at..at + 16] != [0; 16]).map(|at| word(header, at + 4));
            lists
                .map(|list| {
                    let records = (0..if list == 0 { 0 } else { word(header, list) }).map(|k| RECORDS + 0x38 * word(header, list + 8 + 4 * k) as u32);
                    records
                        .map(|r| {
                            let (texels, bytes) = (bench.rd(r + 0x28), bench.rd(r + 8) + if bench.rd(r + 0x24) == 5 { 0x400 } else { 0 });
                            assert!(texels >= converted && texels + bytes <= converted + size);
                            unsafe { mem::slice(texels, bytes) }.to_vec()
                        })
                        .collect()
                })
                .collect()
        };
        let maps = bench.m.vfs.read_all("C:\\SR\\GFX\\MAPS2.DAT").unwrap();
        let [mlb, hic] = ["MAPS.MLB", "MAPS.HIC"].map(|n| entry(&maps, n).unwrap());
        let (new_mlb, new_hic, _) = with_material(&mlb, &hic, RELIEF_COLOURS, RELIEF_TEXELS).unwrap();
        let (old, new) = (convert(&mlb, &hic), convert(&new_mlb, &new_hic));
        assert_eq!((old.len(), new.len()), (RELIEF_MATERIAL, RELIEF_MATERIAL + 1));
        assert!(old.iter().flatten().count() >= RELIEF_MATERIAL - 1);
        assert!(new[..RELIEF_MATERIAL] == old[..]);
        // (red, green and blue at the top of a byte each, as the program expands the 16 bits)
        let colours = RELIEF_COLOURS.as_chunks().0.iter().map(|&c| u16::from_le_bytes(c) as u32);
        let colours = colours.flat_map(|c| ((c >> 11) << 19 | (c >> 5 & 0x3f) << 10 | (c & 0x1f) << 3).to_le_bytes());
        assert!(new[RELIEF_MATERIAL] == [RELIEF_TEXELS.iter().copied().chain(colours).collect::<Vec<u8>>()]);
        let _ = std::fs::remove_dir_all(&c_root);
    }
}
