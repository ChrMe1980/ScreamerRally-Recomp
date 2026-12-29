//! The way the computer's cars drive round a scene's track (`sr_track::drive`), one point per
//! line: x, y, z in game units, course, bend per metre, metres per second, metres of room to the
//! left and right. `cargo run --example way <scene.srts> <out.csv>`

use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let [_, scene, out] = a.as_slice() else { return Err("way <scene.srts> <out.csv>".into()) };
    let scene = sr_track::scene::Scene::parse(&std::fs::read(scene)?)?;
    let t = std::time::Instant::now();
    let way = sr_track::compile::way(&scene)?;
    let took = t.elapsed().as_secs_f64() * 1000.0;
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    writeln!(f, "x,y,z,course,bend,speed,left,right")?;
    for p in &way.points {
        writeln!(f, "{},{},{},{},{},{},{},{}", p.at[0], p.at[1], p.at[2], p.course, p.bend, p.speed, p.left, p.right)?;
    }
    println!("{} points in {took:.0} ms", way.points.len());
    Ok(())
}
