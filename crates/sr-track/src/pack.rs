//! A scene packed for the game's `tracks` folder: it builds the same files, from a third of the
//! size and in less time. The textures are in it as the converter would make them (palette and
//! indices: [`crate::scene::Converted`]); only the pictures the build works on in full colours
//! stay as they are (the sky's and the reflections'). Nothing in it tells where on the author's
//! computer it was made: no scene file, no texture files. What can be seen from where
//! (`crate::sight`) stays in it when it is there.

use std::collections::HashSet;

use crate::compile;
use crate::scene::{Converted, Props, Role, Scene, Texture};
use crate::texture;
use crate::world;

/// The scene's settings that a packed one keeps: those a build reads, and what it is.
const META: [&str; 5] = ["name", "slot", "areas", "sun", "light"];

/// `scene` (with its textures) as a file that builds the same track. [`Scene::parse`] reads it.
/// A packed scene gives the same file again.
pub fn pack(scene: &Scene) -> Result<Vec<u8>, String> {
    let mut out = scene.clone();
    (out.textures, out.converted) = (Vec::new(), Vec::new());
    out.meta.0.retain(|(k, _)| META.contains(&k.as_str()));

    let drawn: HashSet<u32> = scene
        .nodes
        .iter()
        .filter(|n| matches!(n.role, Role::Road | Role::Scenery | Role::None))
        .filter_map(|n| scene.mesh(n.mesh?))
        .flat_map(|m| m.face_material.iter().copied())
        .collect();
    let sky = compile::sky_material(scene);
    for (i, m) in scene.materials.iter().enumerate().filter(|(_, m)| m.texture != 0) {
        let missing = || format!("material {}: its texture {:016x} is not in the scene", m.name, m.texture);
        let whole = sky == Some(i) || m.props.get("reflection").is_some();
        if whole && out.texture(m.texture).is_none() {
            let t = scene.texture(m.texture).ok_or_else(missing)?;
            out.textures.push(Texture { name: String::new(), ..t.clone() });
        }
        let form = world::texture_form(scene, i);
        if (!whole || drawn.contains(&(i as u32))) && out.converted(m.texture, form).is_none() {
            let picture = match (scene.converted(m.texture, form), scene.texture(m.texture)) {
                (Some(c), _) => c.clone(),
                (None, Some(t)) => texture::convert(&t.rgba, t.width, t.height, form),
                (None, None) => return Err(missing()),
            };
            out.converted.push(Converted { hash: m.texture, max: form.max, picture });
        }
        // whether a picture has holes shows in its alpha only, which the converted one lacks
        if !matches!(m.props.get("kind"), Some("opaque" | "cutout" | "blend")) {
            out.materials[i].props.set("kind", if form.keyed { "cutout" } else { "opaque" });
        }
    }

    for m in &mut out.materials {
        without_folders(&mut m.name, &mut m.props);
    }
    for m in &mut out.meshes {
        without_folders(&mut m.name, &mut Props::default());
    }
    for n in &mut out.nodes {
        without_folders(&mut n.name, &mut n.props);
    }
    for c in &mut out.curves {
        without_folders(&mut c.name, &mut c.props);
    }
    for l in &mut out.locators {
        without_folders(&mut l.name, &mut l.props);
    }
    Ok(out.to_bytes())
}

/// A place on a disk or in a network, as a file's path has it.
fn is_path(text: &str) -> bool {
    text.contains('\\') || text.contains(":/")
}

/// Names and settings a tool made from a file's path: the file's name alone, and no such setting
/// (a build reads none).
fn without_folders(name: &mut String, props: &mut Props) {
    if is_path(name) {
        *name = name.rsplit(['\\', '/']).next().unwrap_or_default().to_string();
    }
    props.0.retain(|(k, v)| !is_path(k) && !is_path(v));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::{Build, Templates, build};
    use crate::scene::Material;

    /// Stand-ins for the template track's archives: the entries a build cannot do without.
    fn templates() -> Templates {
        let text = b"OSTACLES\r\nEND_LIST\r\nTRACK_DATA\r\n* Background (rgb)\r\n    d1 d2 d3\r\n*--- ROAD KINDS ---\r\nEND_LIST\r\n";
        let file = |entries: &[(&str, &[u8], bool)]| sr_disc::dat::build(entries);
        let day = [120, 160, 248, 255].repeat((crate::reflection::SIDE * crate::reflection::SIDE) as usize);
        let (mlb, hic) = crate::reflection::library(&[day]);
        let env = file(&[("ENV.HIC", &hic, false), ("ENV.MLB", &mlb, false)]);
        Templates::new(
            3,
            [
                ("GFX\\MAP32.DAT".to_string(), file(&[("MAP3H.UNR", b"x", false), ("ASMOKE.3DX", b"smoke", false)])),
                ("DATA\\MAP3.DAT".to_string(), file(&[("MAP3DAT.DTR", text, true)])),
                ("GFX\\ENVP302.DAT".to_string(), env.clone()),
                ("GFX\\ENVP312.DAT".to_string(), env),
            ]
            .into(),
        )
    }

    fn built(s: &Scene) -> Build {
        build(s, &mut Default::default(), &templates(), 8).unwrap()
    }

    /// The sample track as Maya sends it: paths of the author's, a whole-turn sky, pictures for the
    /// windows, one texture in three forms, one of them animated, one larger than the game takes.
    fn scene() -> Scene {
        let mut s = crate::sample::ring();
        s.meta.set("source", "C:/Users/someone/tracks/ring.mb");
        s.meta.set("author", "Some One");
        s.meta.set("slot", "8");
        s.meta.set("sun", "200,45");
        s.meta.set("areas", "1:0,0,0;2:50,0,0");
        s.nodes[0].props.set("file", "D:\\work\\road.obj");
        let sky = s.materials[compile::sky_material(&s).unwrap()].texture;
        let sky = s.textures.iter_mut().find(|t| t.hash == sky).unwrap();
        (sky.width, sky.height) = (1024, 256);
        sky.rgba = (0..1024 * 256u32).flat_map(|i| [(i % 1024 / 4) as u8, (i / 1024) as u8, 200, 255]).collect();
        let noise = |i: u32| i.wrapping_mul(2654435761).rotate_left(9).to_le_bytes();
        s.textures.push(Texture { hash: 99, width: 300, height: 140, has_alpha: true, name: String::new(), rgba: (0..300 * 140).flat_map(noise).collect() });
        s.materials.push(Material { name: "windows".into(), texture: 99, colour: [0; 4], props: Props::parse("reflection=day") });
        s.materials.push(Material { name: "as holes".into(), texture: 99, colour: [0; 4], props: Props::default() });
        s.materials.push(Material { name: "whole".into(), texture: 99, colour: [0; 4], props: Props::parse("kind=opaque\nmaxsize=64") });
        s.materials.push(Material { name: "waving".into(), texture: 99, colour: [0; 4], props: Props::parse("frames=4") });
        let n = s.materials.len() as u32;
        // a wall wears all of them
        let wall = s.meshes.iter_mut().find(|m| m.name == "wall_left").unwrap();
        for (i, f) in wall.face_material.iter_mut().enumerate() {
            *f = n - 1 - i as u32 % 3;
        }
        for t in &mut s.textures {
            t.name = format!("C:\\Users\\someone\\textures\\{:x}.png", t.hash);
        }
        s
    }

    #[test]
    fn builds_the_same_track() {
        let s = scene();
        let bytes = pack(&s).unwrap();
        let p = Scene::parse(&bytes).unwrap();
        let (a, b) = (built(&s), built(&p));
        assert!(a.panorama.is_some() && !a.areas.is_empty(), "the sample has what is to be compared");
        assert_eq!(a.difference(&b), None);
        assert!(bytes.len() < s.to_bytes().len());
        // in full colours: the sky, and the picture in the windows; that one in three forms besides
        assert_eq!(p.textures.len(), 2);
        assert_eq!(p.converted.iter().filter(|c| c.hash == 99).map(|c| (c.form(), c.picture.width, c.picture.height)).collect::<Vec<_>>(), {
            let form = |keyed, max, frames| texture::Form { keyed, max, frames };
            [(form(true, 256, 1), 256, 128), (form(false, 64, 1), 64, 64), (form(true, 256, 4), 256, 32)]
        });
        // the difference is found when there is one
        let mut other = p.clone();
        other.converted[0].picture.palette[1] ^= 1;
        assert_eq!(a.difference(&built(&other)).unwrap(), "GFX\\MAP82.DAT");
    }

    #[test]
    fn packed_twice_is_the_same_file() {
        let once = pack(&scene()).unwrap();
        assert_eq!(pack(&Scene::parse(&once).unwrap()).unwrap(), once);
    }

    #[test]
    fn nothing_of_the_authors_computer() {
        let s = scene();
        let found = |b: &[u8], what: &str| b.windows(what.len()).any(|w| w.eq_ignore_ascii_case(what.as_bytes()));
        let (raw, packed) = (s.to_bytes(), pack(&s).unwrap());
        for what in ["Users", "someone", "Some One", ".png", "C:\\", "C:/", "D:\\"] {
            assert!(found(&raw, what), "{what} is in the sample");
            assert!(!found(&packed, what), "{what}");
        }
        let p = Scene::parse(&packed).unwrap();
        let keys: Vec<&str> = p.meta.0.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["name", "slot", "sun", "areas"]);
        assert_eq!(p.meta.get("sun"), Some("200,45"));
    }

    /// The scene in the repository is a packed one (so it holds no paths: packing takes them out).
    #[test]
    fn rally_japan_is_packed() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tracks/rally_japan.srts")).unwrap();
        let s = Scene::parse(&bytes).unwrap();
        assert_eq!((s.meta.get("name"), s.meta.get("slot")), (Some("Rally Japan"), Some("8")));
        assert!(pack(&s).unwrap() == bytes);
        assert!(s.textures.iter().all(|t| t.name.is_empty()));
        assert!(!bytes.windows(5).any(|w| w.eq_ignore_ascii_case(b"users")));
    }

    #[test]
    fn every_texture_is_needed() {
        let mut s = scene();
        s.textures.retain(|t| t.hash != 99);
        assert_eq!(pack(&s).err().unwrap(), "material windows: its texture 0000000000000063 is not in the scene");
        s.materials.retain(|m| m.name != "windows");
        assert_eq!(pack(&s).err().unwrap(), "material as holes: its texture 0000000000000063 is not in the scene");
        // a packed scene has a texture only as its materials took it
        let mut p = Scene::parse(&pack(&scene()).unwrap()).unwrap();
        p.materials[0].props.set("maxsize", "64");
        assert!(pack(&p).err().unwrap().starts_with("material road: "));
    }
}
