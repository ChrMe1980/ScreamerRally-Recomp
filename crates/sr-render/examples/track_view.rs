//! Places on a new track, drawn to a picture without the game or a window: how its scenery
//! looks from the road, and with its sun's shading (`docs/06-track-editor.md`, "Sun shading")
//! what that changes.
//!
//! The models and objects are the converter's own (`sr_track::world`), the sun is the built
//! track's table, the shading `sr_runtime::native::sun` and the drawing the native renderer
//! (on WARP, the software device). Not shown: cars, the sky's picture, fog; the colours are
//! the day's.
//!
//!     srtool track build track.srts <game> <built> 3 3
//!     cargo run --release -p sr-render --example track_view -- track.srts <built> out.png 40 120,20 2985,-90,3
//!
//! Each place: metres along the AI line from its start [, turned this many degrees to the
//! right [, metres above the road (1.6)]]. One row per place: as the pictures are, and shaded
//! in the light the track has there. `SR_LIGHT=bearing,height[,dark[,strength]]`: in this one.
//! `SR_CLOCK=0..1`: at this moment of the animated textures' round (a waving flag; 0).

use std::path::Path;

use sr_runtime::native::{sprites, sun};
use sr_scene::*;
use sr_track::geom::{UNITS_PER_METRE as M, node_world_polys};
use sr_track::scene::Role;
use sr_track::world;
use sr_track::{border, derive};

#[path = "shared/mod.rs"]
mod shared;
use shared::{PANEL, Res, render, scene_of};

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, built, out, places @ ..] = &args[..] else { return Err("usage: track_view <track.srts> <built dir> <out.png> <metres[,turn[,height]]> ...".into()) };
    let track = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let map = std::fs::read(Path::new(built).join("GFX").join("MAP32.DAT"))?;
    let arc = sr_disc::dat::Archive::parse(&map)?;
    let table = sr_track::sun::Sun::parse(&arc.read(arc.find("MAP3SUN.SR").ok_or("the built track has no sun")?)?)?;

    let road: Vec<_> = track.nodes.iter().filter(|n| n.role == Role::Road).filter_map(|n| Some(node_world_polys(track.mesh(n.mesh?)?, &n.matrix))).flatten().collect();
    let cover = border::Coverage::new(&road);
    // as the converter makes it (`sr_track::compile::build`): the table goes by the models' names
    let world = world::Builder::new(&track, &mut Default::default()).split_levels(border::around(&border::stacked_cells(&road, &cover).0)).build();
    let (mut plain, names) = scene_of(&world);
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let turning = sprites::turn(&mut plain, &refs).statics;
    let mut shaded = plain.clone();
    let added = sun::shade(&mut shaded, &refs, &table);
    println!("{} of {} objects shaded, {} triangles, {} models named, {:?} and {} keys; {turning} pictures turn to the eye", added.meshes.len(), names.len(), added.triangles, table.models.len(), table.light, table.keys.len());
    let mine = std::env::var("SR_LIGHT").ok().map(|t| sr_track::sun::parse_sun(&t).ok_or("SR_LIGHT is not a light")).transpose()?;
    // (as the game's clock counts: `native::frame`)
    let clock = std::env::var("SR_CLOCK").ok().map(|t| t.parse::<f64>()).transpose()?.map_or(0, |v| (v.rem_euclid(1.0) * 16384.0) as u32);

    let curve = track.curves.iter().find(|c| c.role == Role::AiLine).ok_or("the scene has no AI_LINE")?;
    let flat: Vec<[f64; 2]> = curve.points.iter().map(|p| [-p[0] as f64 * M, p[2] as f64 * M]).collect();
    let line = derive::resample(&flat, M);
    let ys = border::line_heights(&line, &cover);

    let mut panels = Vec::new();
    for place in places {
        let v: Vec<f64> = place.split(',').map(|n| n.parse()).collect::<Result<_, _>>()?;
        let i = (v[0] as i64).rem_euclid(line.len() as i64) as usize;
        let (p, q) = (line[i], line[(i + 4) % line.len()]);
        let (turn, up) = (v.get(1).copied().unwrap_or(0.0).to_radians(), v.get(2).copied().unwrap_or(1.6));
        // ahead along the road, then turned to the right (the game's x runs the other way)
        let a = (q[0] - p[0]).atan2(q[1] - p[1]) + turn;
        let axes = [[a.cos(), 0.0, -a.sin()], [0.0, -1.0, 0.0], [a.sin(), 0.0, a.cos()]];
        let camera = Camera {
            pos: [p[0], ys[i] + up * M, p[1]],
            rot: std::array::from_fn(|k| axes[k / 3][k % 3] as f32),
            proj: Projection { center: [320.0, 200.0], scale: [340.0, 408.0], near: 16.0, far: 400_000.0 },
        };
        let (light, dark) = mine.unwrap_or((table.light_at(i as f32 / line.len() as f32), table.dark));
        for s in [&plain, &shaded] {
            let mut frame = FrameData { sun: sun::scene_light(&light, dark, Default::default()), clock, ..Default::default() };
            frame.views.push(View { camera: camera.clone(), viewport: [0.0, 0.0, 640.0, 400.0], mirror: false, clear: Some([112, 160, 214, 255]), fog: None, sky: None });
            panels.push(render(s, &frame)?);
        }
    }
    let (w, h) = (2 * PANEL.0, places.len() as u32 * PANEL.1);
    let mut px = vec![0xff00_0000u32; (w * h) as usize];
    for (i, p) in panels.iter().enumerate() {
        let (x0, y0) = (i as u32 % 2 * PANEL.0, i as u32 / 2 * PANEL.1);
        for y in 0..PANEL.1 - 4 {
            for x in 0..PANEL.0 - 4 {
                px[((y0 + y) * w + x0 + x) as usize] = p[(y * PANEL.0 + x) as usize];
            }
        }
    }
    std::fs::write(out, sr_render::png::encode(w, h, &px))?;
    println!("{out}: {} places", places.len());
    Ok(())
}
