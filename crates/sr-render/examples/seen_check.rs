//! Does the table of what can be seen (`sr_track::sight`) leave out anything that shows? The native
//! renderer (on WARP, the software device) draws a new track from many eyes over the road, once with
//! everything and once with the table's objects only; the two pictures must be the same.
//!
//!     srtool track pack track.srts packed.srts <game>
//!     cargo run --release -p sr-render --example seen_check -- packed.srts [seconds (50)] [<folder for the worst pictures>]
//!
//! Prints how many pixels differ, the worst places, and how many triangles the table saves.

use sr_scene::*;
use sr_track::geom::{UNITS_PER_METRE as M, node_world_polys};
use sr_track::scene::Role;
use sr_track::sight::{Sight, order};
use sr_track::{border, derive, world};

#[path = "shared/mod.rs"]
mod shared;
use shared::{PANEL, Pictures, Res, scene_of};

struct Worst {
    pixels: usize,
    at: (f64, f64, f64, f64),
    all: Vec<u32>,
    seen: Vec<u32>,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, rest @ ..] = &args[..] else { return Err("usage: seen_check <packed.srts> [seconds] [<folder>]".into()) };
    let seconds: f64 = rest.first().map_or(Ok(50.0), |v| v.parse())?;
    let track = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let sight = Sight::parse(track.sight.as_deref().ok_or("the scene has no table: srtool track pack")?)?;
    let road: Vec<_> = track.nodes.iter().filter(|n| n.role == Role::Road).filter_map(|n| Some(node_world_polys(track.mesh(n.mesh?)?, &n.matrix))).flatten().collect();
    let cover = border::Coverage::new(&road);
    // as the converter makes it (`sr_track::compile::build`)
    let bridges = border::around(&border::stacked_cells(&road, &cover).0);
    let world = world::Builder::new(&track, &mut Default::default()).split_levels(bridges).build();
    if world.objects.len() != sight.objects {
        return Err(format!("the table is for {} objects, the track has {}", sight.objects, world.objects.len()).into());
    }
    // each static's number in the table
    let mut number = vec![0; world.objects.len()];
    order(&world).into_iter().enumerate().for_each(|(n, i)| number[i] = n);
    let (mut s, names) = scene_of(&world);
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    sr_runtime::native::sprites::turn(&mut s, &refs);
    let size: Vec<usize> = s.statics.iter().map(|o| s.meshes[o.mesh as usize].indices.len() / 3).collect();

    let curve = track.curves.iter().find(|c| c.role == Role::AiLine).ok_or("the scene has no AI_LINE")?;
    let flat: Vec<[f64; 2]> = curve.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect();
    let line = derive::resample(&flat, M);
    let ys = border::line_heights(&line, &cover);

    let mut p = Pictures::new(&s)?;
    let started = std::time::Instant::now();
    let (mut n, mut bad, mut missing, mut everything, mut drawn) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut worst: Vec<Worst> = Vec::new();
    // all over the road, no two at the same place: steps of the golden section
    let part = |i: usize, by: f64| (i as f64 * by).fract();
    while started.elapsed().as_secs_f64() < seconds {
        let (m, x, up, turn) = (part(n, 0.618_033_988_75) * line.len() as f64, part(n, 0.414_213_562) * 18.0 - 9.0, 1.0 + part(n, 0.732_050_8) * 2.8, part(n, 0.236_067_977) * std::f64::consts::TAU);
        n += 1;
        let (a, b) = (line[m as usize], line[(m as usize + 3) % line.len()]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let at = [a[0] - (b[1] - a[1]) / l * x * M, a[1] + (b[0] - a[0]) / l * x * M];
        let near = |y: &f64| (y - ys[m as usize]).abs();
        let Some(y) = cover.heights(at).into_iter().filter(|y| near(y) < 3.0 * M).min_by(|a, b| near(a).total_cmp(&near(b))) else { continue };
        let eye = [at[0], y + up * M, at[1]];
        let Some(place) = sight.place(eye) else {
            println!("no place for the eye at {m:.0} m, {x:.1} m beside the line");
            continue;
        };
        let axes = [[turn.cos(), 0.0, -turn.sin()], [0.0, -1.0, 0.0], [turn.sin(), 0.0, turn.cos()]];
        let camera = Camera {
            pos: eye,
            rot: std::array::from_fn(|k| axes[k / 3][k % 3] as f32),
            proj: Projection { center: [320.0, 200.0], scale: [340.0, 408.0], near: 16.0, far: 158_320.0 },
        };
        let mut picture = |fade: Vec<u8>| -> Res<Vec<u32>> {
            let view = View { camera: camera.clone(), viewport: [0.0, 0.0, 640.0, 400.0], mirror: false, clear: Some([255, 0, 255, 255]), fog: None, sky: None };
            p.take(&FrameData { views: vec![view], static_fade: fade, ..Default::default() })
        };
        let fade: Vec<u8> = number.iter().map(|&k| if sight.sees(place, k) { 255 } else { 0 }).collect();
        everything += size.iter().sum::<usize>();
        drawn += size.iter().zip(&fade).filter(|(_, f)| **f > 0).map(|(s, _)| s).sum::<usize>();
        let (all, seen) = (picture(vec![255; number.len()])?, picture(fade)?);
        let far = |a: u32, b: u32| (0..3).any(|k| ((a >> (8 * k)) as u8).abs_diff((b >> (8 * k)) as u8) > 24);
        let pixels = all.iter().zip(&seen).filter(|(a, b)| far(**a, **b)).count();
        missing += pixels;
        bad += (pixels > 0) as usize;
        if pixels > 0 {
            worst.push(Worst { pixels, at: (m, x, up, turn.to_degrees()), all, seen });
            worst.sort_by_key(|w| std::cmp::Reverse(w.pixels));
            worst.truncate(6);
        }
    }
    let total = n as f64 * (PANEL.0 * PANEL.1) as f64;
    println!("{n} views in {:.0} s: {bad} differ, {missing} pixels of {total:.0} ({:.5} %); triangles for the whole turn: {} of {}", started.elapsed().as_secs_f64(), missing as f64 * 100.0 / total, drawn / n, everything / n);
    for w in &worst {
        println!("  {} pixels at {:.0} m, {:.1} m beside the line, {:.1} m up, looking {:.0} degrees", w.pixels, w.at.0, w.at.1, w.at.2, w.at.3);
    }
    if let Some(dir) = rest.get(1).filter(|_| !worst.is_empty()) {
        let (w, h) = (2 * PANEL.0, worst.len() as u32 * PANEL.1);
        let mut px = vec![0xff00_0000u32; (w * h) as usize];
        for (r, v) in worst.iter().enumerate() {
            for (c, from) in [&v.all, &v.seen].into_iter().enumerate() {
                for y in 0..PANEL.1 as usize {
                    let to = (r * PANEL.1 as usize + y) * w as usize + c * PANEL.0 as usize;
                    px[to..to + PANEL.0 as usize].copy_from_slice(&from[y * PANEL.0 as usize..][..PANEL.0 as usize]);
                }
            }
        }
        std::fs::write(std::path::Path::new(dir).join("worst.png"), sr_render::png::encode(w, h, &px))?;
    }
    Ok(())
}
