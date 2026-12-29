//! Pictures that stand upright and turn to the eye, for a new track's single people
//! (`docs/06-track-editor.md`, "Pictures that turn"): the statics of the family `sprite`
//! (`native::objects`; a scenery object whose name ends in `|sprite` in the editor). The
//! original tracks have none: their people are flat cards that stand as they were placed.
//!
//! The model is a flat card that stands on the model's own upright axis (x = z = 0). It gets a
//! copy with [`sr_scene::Material::upright`] materials, whose vertex normals tell the
//! renderer where each corner is beside that axis. Everything else (what is in view, what
//! stands on the ground) goes by the card as it was placed.

use std::collections::HashMap;

use sr_scene::{Cull, Material, SceneData};

pub const FAMILY: &str = "sprite";

/// What [`turn`] added at the end of the scene's lists: what each new mesh and each new
/// material was copied from, and how many statics turn.
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    pub meshes: Vec<u32>,
    pub materials: Vec<u32>,
    pub statics: usize,
}

/// Makes the statics whose name (per static) is of the family turn to the eye.
pub fn turn(scene: &mut SceneData, names: &[&str]) -> Added {
    let mut added = Added::default();
    let mut copies: HashMap<u32, u32> = HashMap::new();
    let mut turned: HashMap<u32, u32> = HashMap::new();
    for i in 0..scene.statics.len() {
        if super::objects::family_of(names[i]).0 != FAMILY {
            continue;
        }
        let from = scene.statics[i].mesh;
        let copy = match copies.get(&from) {
            Some(&c) => c,
            None => {
                let mut mesh = scene.meshes[from as usize].clone();
                let Some(right) = right_side(&mesh) else { continue };
                for v in mesh.vertices.iter_mut() {
                    v.normal = [v.pos[0], v.pos[0] * right[0] + v.pos[2] * right[1], v.pos[2]];
                }
                for r in mesh.ranges.iter_mut() {
                    r.material = *turned.entry(r.material).or_insert_with(|| {
                        let m = scene.materials[r.material as usize];
                        scene.materials.push(Material { upright: true, cull: Cull::None, ..m });
                        added.materials.push(r.material);
                        scene.materials.len() as u32 - 1
                    });
                }
                scene.meshes.push(mesh);
                added.meshes.push(from);
                copies.insert(from, scene.meshes.len() as u32 - 1);
                scene.meshes.len() as u32 - 1
            }
        };
        scene.statics[i].mesh = copy;
        added.statics += 1;
    }
    added
}

/// The way to the right (x, z) for someone who looks at the card's front, the side its first
/// triangle with an area shows.
fn right_side(mesh: &sr_scene::Mesh) -> Option<[f32; 2]> {
    mesh.indices.chunks_exact(3).find_map(|t| {
        let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[t[k] as usize].pos);
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        // towards who sees it: (b - a) x (c - a), the world's winding (`extract.md`, "Culling")
        let n = [u[1] * v[2] - u[2] * v[1], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1]).sqrt();
        // the eye looks along -n; turned a quarter as the shader does: (d.z, -d.x)
        (l > 0.0).then(|| [-n[1] / l, n[0] / l])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_scene::{Instance, Mesh, MeshRange, Transform, Vertex};

    /// A card that shows its front to -z is seen with its +x corner to the right (the game's
    /// axes: x to the right of who looks along +z); two objects of one model share the copy,
    /// another family stays as it is.
    #[test]
    fn a_named_card_turns() {
        let at = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], ..Default::default() };
        let mesh = Mesh { vertices: vec![at(-50.0, 0.0), at(-50.0, 300.0), at(50.0, 300.0), at(50.0, 0.0)], indices: vec![0, 1, 2, 0, 2, 3], ranges: vec![MeshRange { material: 0, indices: 0..6 }] };
        let mut s = SceneData { meshes: vec![mesh], materials: vec![Material::default()], ..Default::default() };
        for _ in 0..3 {
            s.statics.push(Instance::new(0, Transform::at([0.0; 3])));
        }
        let added = turn(&mut s, &["a12sprite", "a13casa", "a12sprite"]);
        assert_eq!(added, Added { meshes: vec![0], materials: vec![0], statics: 2 });
        assert_eq!(s.statics.iter().map(|i| i.mesh).collect::<Vec<_>>(), [1, 0, 1]);
        assert!(s.materials[s.meshes[1].ranges[0].material as usize].upright && !s.materials[0].upright);
        let side: Vec<f32> = s.meshes[1].vertices.iter().map(|v| v.normal[1]).collect();
        assert_eq!(side, [-50.0, -50.0, 50.0, 50.0]);
    }
}
