//! What a new track's TV / replay cameras show (`docs/06-track-editor.md`, "TV cameras"), drawn to
//! contact sheets without the game or a window: for each camera three pictures with a car (a red box
//! with a light front, 4 x 1.7 x 1.4 m) at the beginning, where it goes by (for a camera that moves: in the
//! middle) and at the end of the road that is its own, the way the game picks the nearest record and aims (docs/re/track/data.md,
//! "CAMERASn.MCM"), with the game's focal length, 16:10 wide.
//!
//!     srtool track build track.srts <game> <built> 3 3
//!     cargo run --release -p sr-render --example tv_view -- track.srts <built> <folder for the sheets>
//!
//! Prints a line per camera: what it does, where it stands and how high above the road, its stretch, how
//! far away and how large the car is, and how much of the car's outline is not hidden in each picture (1:
//! all of it); below it the landmarks (`sr_track::landmarks`) in each picture with the part of it they
//! fill (percent), and how much of what is below the horizon is empty. At the end which cameras show those
//! landmarks there is only one of. From a packed scene also how many pixels the table of what is drawn
//! (`sr_track::sight`) leaves out.

use std::path::Path;

use sr_runtime::native::sprites;
use sr_scene::*;
use sr_track::data::{self, Shot};
use sr_track::geom::{UNITS_PER_METRE as M, node_world_polys};
use sr_track::scene::Role;
use sr_track::sight::{Sight, order};
use sr_track::{border, derive, geom, tunnels, tv, world};

#[path = "shared/mod.rs"]
mod shared;
use shared::{PANEL, Pictures, Res, scene_of};

/// Cameras on one sheet, two in a row.
const PER_SHEET: usize = 12;
/// 3 x 5 pixels per digit, by rows.
const DIGITS: [u16; 10] = [0o75557, 0o22222, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717];

/// The records of a `CAMERASn.MCM`.
fn records(b: &[u8]) -> Vec<data::Camera> {
    let w = |r: &[u8], k: usize| <[u8; 4]>::try_from(&r[4 * k..4 * k + 4]).unwrap();
    let one = |r: &[u8]| {
        let k = f32::from_le_bytes(w(r, 7));
        let shot = match i32::from_le_bytes(w(r, 6)) {
            2 => Shot::Comes(k),
            3 => Shot::Rounds,
            4 => Shot::Goes,
            _ => Shot::Stands,
        };
        data::Camera { pos: [0, 1, 2].map(|k| i32::from_le_bytes(w(r, k))), yaw: f32::from_le_bytes(w(r, 4)), shot }
    };
    b[4..].chunks_exact(32).map(one).collect()
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, built, out] = &args[..] else { return Err("usage: tv_view <track.srts> <built dir> <folder>".into()) };
    let track = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let file = std::fs::read(Path::new(built).join("DATA").join("MAP3.DAT"))?;
    let arc = sr_disc::dat::Archive::parse(&file)?;
    let cams = records(&arc.read(arc.find("CAMERAS3.MCM").ok_or("no cameras")?)?);

    let road: Vec<_> = track.nodes.iter().filter(|n| n.role == Role::Road).filter_map(|n| Some(node_world_polys(track.mesh(n.mesh?)?, &n.matrix))).flatten().collect();
    let cover = border::Coverage::new(&road);
    // as the converter makes it (`sr_track::compile::build`)
    let w = world::Builder::new(&track, &mut Default::default()).split_levels(border::around(&border::stacked_cells(&road, &cover).0)).build();
    let (mut s, names) = scene_of(&w);
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    sprites::turn(&mut s, &refs);
    // the car: red, its front light, its roof and windows dark
    let colours = [[200u8, 30, 30], [250, 240, 200], [60, 20, 20], [150, 20, 20]];
    let first = s.materials.len() as u32;
    for c in colours {
        s.textures.push(TextureData { width: 1, height: 1, format: TexFormat::Rgba8, pixels: vec![c[0], c[1], c[2], 255], mipmaps: Mipmaps::None });
        s.materials.push(Material { cull: Cull::None, combine: Combine::Replace, ..Material::opaque(s.textures.len() as u32 - 1) });
    }
    let mut car = Mesh::default();
    let (l, h) = ([1.7f32, 4.0].map(|v| v * M as f32 / 2.0), 1.4 * M as f32);
    // x to its left, z to its rear
    let corner = |k: usize| [if k & 1 == 0 { -l[0] } else { l[0] }, if k & 2 == 0 { 40.0 } else { h }, if k & 4 == 0 { -l[1] } else { l[1] }];
    for (m, f) in [(0, [0usize, 2, 6, 4]), (0, [1, 3, 7, 5]), (1, [0, 1, 3, 2]), (2, [2, 3, 7, 6]), (3, [4, 5, 7, 6])] {
        let (v, i) = (car.vertices.len() as u32, car.indices.len() as u32);
        car.vertices.extend(f.map(|k| Vertex { pos: corner(k), uv: [0.5; 2], normal: [0.0; 3], color: [255; 4] }));
        car.indices.extend([0, 1, 2, 0, 2, 3].map(|k| v + k));
        car.ranges.push(MeshRange { material: first + m, indices: i..i + 6 });
    }
    s.meshes.push(car);
    let car = s.meshes.len() as u32 - 1;
    let car_colours = s.textures.len() - colours.len();

    // the AI line, or the road's middle, from the start on, a place a metre
    let flat: Vec<[f64; 2]> = match track.curves.iter().find(|c| c.role == Role::AiLine) {
        Some(c) => c.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect(),
        None => derive::centre_line(&road)?,
    };
    let line = match track.locators.iter().find(|l| l.role == Role::Start) {
        Some(l) => {
            let (p, d) = (geom::to_game([12, 13, 14].map(|k| l.matrix[k] as f64)), geom::to_game([8, 9, 10].map(|k| l.matrix[k] as f64)));
            derive::orient(derive::resample(&flat, M), [p[0], p[2]], Some([d[0], d[2]]))
        }
        None => derive::resample(&flat, M),
    };
    let (ys, n) = (border::line_heights(&line, &cover), line.len());
    // the same scene with every landmark in a colour of its own, everything else nearly black
    let marks = tv::landmarks(&track, &w, &line, &cover, &tunnels::find(&track, &line, &cover));
    let colour = |i: usize| [255, i as u8, 255 - (i >> 8) as u8];
    let mut plain = s.clone();
    for t in &mut plain.textures[..car_colours] {
        if let TexFormat::Indexed8 { palette } = &mut t.format {
            let hole = palette[0];
            palette.iter_mut().filter(|c| **c != hole).for_each(|c| *c = 0x02_0202);
        }
    }
    for (i, m) in marks.iter().enumerate() {
        let c = colour(i);
        plain.textures.push(TextureData { width: 1, height: 1, format: TexFormat::Rgba8, pixels: vec![c[0], c[1], c[2], 255], mipmaps: Mipmaps::None });
        plain.materials.push(Material { cull: Cull::CounterClockwise, combine: Combine::Replace, ..Material::opaque(plain.textures.len() as u32 - 1) });
        for &o in &m.objects {
            let mut mesh = plain.meshes[w.objects[o].model].clone();
            mesh.ranges.iter_mut().for_each(|r| r.material = plain.materials.len() as u32 - 1);
            plain.meshes.push(mesh);
            plain.statics[o].mesh = plain.meshes.len() as u32 - 1;
        }
    }
    let name = |i: usize| track.nodes[w.objects[marks[i].objects[0]].node].name.rsplit(['|', ':']).next().unwrap_or("").to_string();
    // per landmark: the largest part of a picture it fills from a camera that stands, and all cameras that show it
    let mut shown: Vec<Vec<(usize, f64)>> = vec![Vec::new(); marks.len()];
    // whose each place is: coordinates / 64, as the game
    let near = |p: [f64; 2]| {
        let d = |c: &data::Camera| ((c.pos[0] >> 6) as f64 - (p[0] / 64.0).floor()).powi(2) + ((c.pos[2] >> 6) as f64 - (p[1] / 64.0).floor()).powi(2);
        // (one at the car's very place, in 64ths, is left out)
        (0..cams.len()).filter(|&i| d(&cams[i]) > 0.0).min_by(|&a, &b| d(&cams[a]).total_cmp(&d(&cams[b]))).unwrap()
    };
    let whose: Vec<usize> = line.iter().map(|&p| near(p)).collect();

    // each static's number in the table
    let sight = track.sight.as_deref().map(Sight::parse).transpose()?.filter(|t| t.objects == w.objects.len());
    let mut number = vec![0; w.objects.len()];
    order(&w).into_iter().enumerate().for_each(|(n, i)| number[i] = n);
    let mut missing = (0usize, 0usize);

    let mut pictures = Pictures::new(&s)?;
    let mut plains = Pictures::new(&plain)?;
    let mut sheets: Vec<Vec<u32>> = Vec::new();
    let (pw, ph) = (PANEL.0 as usize / 2, PANEL.1 as usize / 2);
    let (sw, sh) = (6 * pw + 12, PER_SHEET / 2 * ph);
    for (i, c) in cams.iter().enumerate() {
        // its stretches: the longest one is shown
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let from = (0..n).find(|&k| whose[k] != whose[(k + n - 1) % n]).unwrap_or(0);
        for k in 0..n {
            let at = (from + k) % n;
            if whose[at] == i {
                match runs.last_mut().filter(|r| (r.0 + r.1) % n == at) {
                    Some(r) => r.1 += 1,
                    None => runs.push((at, 1)),
                }
            }
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.1));
        let kind = match c.shot {
            Shot::Stands => "stands".to_string(),
            Shot::Comes(k) => format!("comes {k:.1}"),
            Shot::Rounds => "rounds".into(),
            Shot::Goes => "goes".into(),
        };
        let (mut text, mut seen_marks) = (String::new(), String::new());
        let sheet = i / PER_SHEET;
        if sheets.len() <= sheet {
            sheets.push(vec![0xff00_0000; sw * sh]);
        }
        let far = |k: usize| (line[k][0] - c.pos[0] as f64).hypot(line[k][1] - c.pos[2] as f64);
        let stands = matches!(c.shot, Shot::Stands | Shot::Comes(_));
        let Some(&(from, long)) = runs.first() else { continue };
        let by = (0..long).min_by(|&a, &b| far((from + a) % n).total_cmp(&far((from + b) % n))).unwrap() as f64 / long as f64;
        for (k, part) in [0.04, if stands { by.clamp(0.15, 0.85) } else { 0.5 }, 0.96].into_iter().enumerate() {
            let j = (from + (long as f64 * part) as usize) % n;
            let (p, q) = (line[(j + n - 2) % n], line[(j + 2) % n]);
            let pos = [line[j][0], ys[j], line[j][1]];
            let l = (q[0] - p[0]).hypot(q[1] - p[1]);
            let f = [(q[0] - p[0]) / l, (ys[(j + 2) % n] - ys[(j + n - 2) % n]) / l, (q[1] - p[1]) / l];
            let unit = |a: [f64; 3]| {
                let l = a.iter().map(|v| v * v).sum::<f64>().sqrt();
                a.map(|v| v / l)
            };
            let f = unit(f);
            // the game's world is left-handed (x is Maya's -x)
            let left = unit(geom::cross(f, [0.0, 1.0, 0.0]));
            let up = geom::cross(left, f);
            let cols = [left, up, f.map(|v| -v)];
            let basis: [f32; 9] = std::array::from_fn(|i| cols[i % 3][i / 3] as f32);
            let eye = c.eye(pos, 0.1 + 0.3 * k as f64);
            let look: [f64; 3] = std::array::from_fn(|a| pos[a] - eye[a]);
            let away = look.iter().map(|v| v * v).sum::<f64>().sqrt();
            let fwd = unit(look);
            let side = unit(geom::cross([0.0, 1.0, 0.0], fwd));
            let axes = [side, geom::cross(side, fwd), fwd];
            // the game's 640 x 400 (its rows 1.2 high) in the middle of a wider picture
            let camera = Camera {
                pos: eye,
                rot: std::array::from_fn(|i| axes[i / 3][i % 3] as f32),
                proj: Projection { center: [320.0, 260.0], scale: [256.0 * 400.0 / 480.0, 256.0], near: 128.0, far: 158_320.0 },
            };
            let dynamics = vec![Instance::new(car, Transform { basis, origin: pos })];
            let view = |fade| FrameData {
                views: vec![View { camera: camera.clone(), viewport: [0.0, 0.0, 640.0, 400.0], mirror: false, clear: Some([112, 160, 214, 255]), fog: None, sky: None }],
                dynamics: dynamics.clone(),
                static_fade: fade,
                ..Default::default()
            };
            let picture = pictures.take(&view(Vec::new()))?;
            if let Some((t, place)) = sight.as_ref().and_then(|t| Some((t, t.place(eye)?))) {
                let seen = pictures.take(&view(number.iter().map(|&k| if t.sees(place, k) { 255 } else { 0 }).collect()))?;
                let differ = picture.iter().zip(&seen).filter(|(a, b)| (0..3).any(|k| ((**a >> (8 * k)) as u8).abs_diff((**b >> (8 * k)) as u8) > 24)).count();
                missing = (missing.0 + 1, missing.1 + differ);
                if differ > 60 {
                    println!("camera {i}, picture {}: the table leaves out {differ} pixels", k + 1);
                }
            }
            // (0xAABBGGRR) the car alone: how much of it the track hides
            let alone = pictures.take(&view(vec![0; names.len()]))?;
            let red = |c: u32| (c & 255) as i32 - (c >> 16 & 255) as i32 > 25 && colours.iter().any(|k| (0..3).all(|b| ((c >> (8 * b)) & 255).abs_diff(k[b] as u32) < 12));
            let all: Vec<usize> = (0..alone.len()).filter(|&x| red(alone[x])).collect();
            let there = all.iter().filter(|&&x| red(picture[x])).count();
            let (lo, hi) = all.iter().fold((usize::MAX, 0), |(a, b), x| (a.min(x % 640), b.max(x % 640)));
            text += &format!("  {:5.1} m {:3} px {:.2}", away / M, if all.is_empty() { 0 } else { hi - lo + 1 }, there as f64 / all.len().max(1) as f64);
            let drawn = plains.take(&view(Vec::new()))?;
            let mut fills: Vec<(usize, f64)> = (0..marks.len())
                .map(|m| {
                    let c = colour(m);
                    let c = 0xff00_0000 | (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32;
                    (m, drawn.iter().filter(|p| **p == c).count() as f64 * 100.0 / drawn.len() as f64)
                })
                .filter(|f| f.1 >= 0.3)
                .collect();
            fills.sort_by(|a, b| b.1.total_cmp(&a.1));
            fills.iter().for_each(|f| match shown[f.0].iter_mut().find(|c| c.0 == i) {
                Some(c) => c.1 = c.1.max(f.1),
                None => shown[f.0].push((i, f.1)),
            });
            // the background's colour where the view goes down
            let down = |p: usize| {
                let (x, y) = ((p % 640) as f64 - 320.0, (p / 640) as f64 - 260.0);
                axes[0][1] * x / 213.0 + axes[1][1] * y / 256.0 + axes[2][1] < -0.01
            };
            let empty = (0..drawn.len()).filter(|&p| drawn[p] & 0xff_ffff == 0xd6_a070 && down(p)).count() as f64 * 100.0 / drawn.len() as f64;
            let all: Vec<String> = fills.iter().take(4).map(|f| format!("{} {:.1}", name(f.0), f.1)).collect();
            let some = fills.iter().map(|f| f.1).sum::<f64>();
            seen_marks += &format!("\n      {} {some:4.1} %: {}{}", ["begin ", if stands { "by    " } else { "middle" }, "end   "][k], if all.is_empty() { "-".into() } else { all.join(", ") }, if empty > 0.05 { format!("; EMPTY {empty:.2} %") } else { String::new() });
            let slot = i % PER_SHEET;
            let (x0, y0) = (slot % 2 * (3 * pw + 12) + k * pw, slot / 2 * ph);
            for y in 0..ph - 3 {
                for x in 0..pw - 3 {
                    let four = [0, 1, 640, 641].map(|o| picture[2 * y * 640 + 2 * x + o]);
                    let c = |b: u32| four.iter().map(|p| p >> b & 255).sum::<u32>() / 4;
                    sheets[sheet][(y0 + y) * sw + x0 + x] = 0xff00_0000 | c(16) << 16 | c(8) << 8 | c(0);
                }
            }
            if k == 0 {
                for (d, digit) in [i / 10, i % 10].into_iter().enumerate() {
                    for (y, x) in (0..28).flat_map(|y| (0..20).map(move |x| (y, x))) {
                        let on = (2..14).contains(&x) && (4..24).contains(&y) && DIGITS[digit] >> (3 * (4 - (y - 4) / 4) + 2 - (x - 2) / 4) & 1 != 0;
                        sheets[sheet][(y0 + y) * sw + x0 + 16 * d + x.min(16)] = if on { 0xff00_ffff } else { 0xff00_0000 };
                    }
                }
            }
        }
        // (beside the road it shows, where another one goes over it)
        let own: Vec<usize> = runs.iter().filter_map(|r| (r.0..r.0 + r.1).map(|k| k % n).min_by(|&a, &b| far(a).total_cmp(&far(b)))).collect();
        let k = own[0];
        let up = |k: usize| (c.pos[1] as f64 - ys[k]) / M;
        let away = far(k) / M;
        for &k in own.iter().filter(|&&k| stands && up(k) > 3.1) {
            println!("camera {i} is {:.1} m above the road at {k} m", up(k));
        }
        let all: Vec<String> = runs.iter().map(|r| format!("{}+{}", r.0, r.1)).collect();
        println!("{i:2} {kind:9} at {k:4} m, {away:4.1} m beside, {:4.1} m up; road {:16}{text}{seen_marks}", up(k), all.join(" "));
    }
    for (i, px) in sheets.iter().enumerate() {
        let to = Path::new(out).join(format!("sheet{}.png", i + 1));
        std::fs::write(&to, sr_render::png::encode(sw as u32, sh as u32, px))?;
    }
    for m in (0..marks.len()).filter(|&m| marks[m].once) {
        shown[m].sort_by(|a, b| b.1.total_cmp(&a.1));
        let by: Vec<String> = shown[m].iter().map(|(c, f)| format!("{c}{} {f:.1} %", if matches!(cams[*c].shot, Shot::Stands | Shot::Comes(_)) { "" } else { " (moves)" })).collect();
        println!("{}: {}", name(m), if by.is_empty() { "NOT SHOWN".into() } else { by.join(", ") });
    }
    if missing.0 > 0 {
        println!("with the table: {} pixels differ in {} pictures", missing.1, missing.0);
    }
    println!("{} cameras for {n} m, {} sheets -> {out}", cams.len(), sheets.len());
    Ok(())
}
