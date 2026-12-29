//! The cheers of the spectators: the game's own crowd sounds, found from the people that stand in
//! the scene.
//!
//! The 1997 tracks have a sound without a figure (`s@folla`, "crowd") in the middle of each larger
//! crowd: a row in the text data's `ANIMATIONS` list and its place in `MAP<n>.PTH`
//! (`docs/re/track/data.md`). The game plays them near the car, louder the nearer the camera is.
//! Here the rows are made from the scenery under a group named [`GROUP`], so that the cheers follow
//! the people when these are moved.

use crate::data;
use crate::geom::{self, UNITS_PER_METRE};
use crate::scene::{Role, Scene, transform};

/// The people's group: a part of the nodes' paths.
pub const GROUP: &str = "people";
/// People stand together this near to one another's middle (metres).
const REACH: f64 = 15.0;
/// So many are a crowd that is heard. (The CD's have about 40 to 60, and at least 21.)
const CROWD: u32 = 45;
/// The next crowd that is heard is at least this far away (metres).
const APART: f64 = 60.0;
/// Rows the game's list holds; it walks as many as the paths' file has.
const MOST: usize = 20;

/// The people of one picture: their middle in game units, and how many they are.
#[derive(Clone, Copy, Debug)]
struct Picture {
    at: [f64; 3],
    people: u32,
}

/// How many people a picture of this width (metres) shows: the strips of a crowd, small groups, one.
fn people(width: f64) -> u32 {
    match width {
        w if w >= 5.0 => 15,
        w if w >= 2.5 => 6,
        _ => 1,
    }
}

fn pictures(scene: &Scene) -> Vec<Picture> {
    let group = |name: &str| name.split('|').any(|part| part.rsplit(':').next().is_some_and(|p| p.eq_ignore_ascii_case(GROUP)));
    let of = |node: &crate::scene::Node| {
        let mesh = scene.mesh(node.mesh?)?;
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &mesh.positions {
            let p = transform(&node.matrix, p.map(|v| v as f64));
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo[0] <= hi[0]).then(|| Picture { at: geom::to_game([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)), people: people((hi[0] - lo[0]).hypot(hi[2] - lo[2])) })
    };
    scene.nodes.iter().filter(|n| n.role == Role::Scenery && group(&n.name)).filter_map(of).collect()
}

/// The places the cheers come from, in lap order along `line`: the largest crowd first, then the
/// largest one away from it, and so on.
pub fn places(scene: &Scene, line: &[[f64; 2]]) -> Vec<[f64; 3]> {
    let mut left = pictures(scene);
    let far = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() / UNITS_PER_METRE;
    let mut found: Vec<[f64; 3]> = Vec::new();
    while found.len() < MOST {
        let near = |c: &Picture| left.iter().filter(|p| far(p.at, c.at) <= REACH).copied().collect::<Vec<_>>();
        // (of crowds of one size the first)
        let Some((size, crowd)) = left.iter().map(near).map(|c| (c.iter().map(|p| p.people).sum::<u32>(), c)).reduce(|a, b| if b.0 > a.0 { b } else { a }) else { break };
        if size < CROWD {
            break;
        }
        let middle = [0, 1, 2].map(|k| crowd.iter().map(|p| p.at[k] * p.people as f64).sum::<f64>() / size as f64);
        left.retain(|p| far(p.at, middle) > APART);
        // (what was picked is gone from the list also when its middle lies elsewhere)
        left.retain(|p| !crowd.iter().any(|c| c.at == p.at));
        found.push(middle);
    }
    let along = |p: &[f64; 3]| (0..line.len()).min_by(|&a, &b| (line[a][0] - p[0]).hypot(line[a][1] - p[2]).total_cmp(&(line[b][0] - p[0]).hypot(line[b][1] - p[2]))).unwrap_or(0);
    found.sort_by_cached_key(along);
    found
}

/// The list's rows and the paths' file (`MAP<n>.PTH`) for sounds at these places; the game's two
/// cheers take turns.
pub fn rows(places: &[[f64; 3]]) -> (Vec<String>, Vec<u8>) {
    let rows = (0..places.len()).map(|n| format!("    s@folla         f30     f10     f-1        d0      d{n}      d0   x{}", if n % 2 == 0 { 41 } else { 40 })).collect();
    (rows, data::pth(places))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{IDENTITY, Mesh, Node};

    /// A scene with a card `width` metres wide at each place (metres, x and z).
    fn scene(group: &str, cards: &[(f32, f32, f32)]) -> Scene {
        let mut s = Scene::default();
        for (i, &(x, z, width)) in cards.iter().enumerate() {
            let w = width / 2.0;
            s.meshes.push(Mesh { id: i as u32 + 1, positions: vec![[-w, 0.0, 0.0], [w, 0.0, 0.0], [w, 2.0, 0.0], [-w, 2.0, 0.0]], ..Default::default() });
            let mut matrix = IDENTITY;
            (matrix[12], matrix[14]) = (x, z);
            s.nodes.push(Node { name: format!("|SR_TRACK|SCENERY|{group}|card_{i}"), role: Role::Scenery, mesh: Some(i as u32 + 1), matrix, props: Default::default() });
        }
        s
    }

    #[test]
    fn a_large_crowd_cheers() {
        // three strips side by side: 45 people; two at another place: 30; one on their own
        let cards = [(0.0, 10.0, 6.5), (7.0, 10.0, 6.5), (14.0, 10.0, 6.5), (300.0, 10.0, 6.5), (306.0, 10.0, 6.5), (600.0, 0.0, 1.0)];
        let line = [[0.0, 0.0], [-180_000.0, 0.0]];
        let p = places(&scene("people", &cards), &line);
        assert_eq!(p.len(), 1);
        // the middle of the three (Maya's x = -game x / 300), at the height of the pictures' middle
        assert!((p[0][0] + 2100.0).abs() < 1.0 && (p[0][1] - 300.0).abs() < 1.0 && (p[0][2] - 3000.0).abs() < 1.0, "{p:?}");
        assert!(places(&scene("houses", &cards), &line).is_empty());
    }

    #[test]
    fn crowds_in_lap_order_and_no_more_than_the_list_holds() {
        let cards: Vec<_> = (0..30).rev().flat_map(|k| [0.0, 1.0, 2.0, 3.0].map(|i| (k as f32 * 100.0 + i, 0.0, 6.0))).collect();
        let line: Vec<[f64; 2]> = (0..30).map(|k| [k as f64 * -30_000.0, 0.0]).collect();
        let p = places(&scene("People", &cards), &line);
        assert_eq!(p.len(), MOST);
        assert!(p.windows(2).all(|w| w[1][0] < w[0][0]));
        let (rows, pth) = rows(&p);
        assert_eq!((rows.len(), pth.len()), (MOST, 4 + MOST * 508));
        assert!(rows[0].ends_with("d0      d0      d0   x41") && rows[19].ends_with("d0      d19      d0   x40"));
    }
}
