//! Numbered areas of a track (`docs/06-track-editor.md`, "Areas"): the editor game shows the
//! one the car is in, so that a place on the track can be named in a word ("area 12").
//!
//! They come with the scene as the `META` setting `areas`: points along the road, each with
//! its area's label, `label:x,y,z` joined by `;` (Maya's metres, about every 5 m). A place
//! belongs to the area of the nearest point, heights included: under a bridge and on it are
//! two areas.

use crate::scene::Props;

/// Farther than this from every point (game units, 80 m) is no area.
const REACH: f32 = 80.0 * 300.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Areas {
    labels: Vec<String>,
    /// Index into `labels`, position in game units.
    points: Vec<(usize, [f32; 3])>,
}

impl Areas {
    /// The scene's areas; `Err` with a message for the artist when the setting is malformed.
    pub fn from_meta(meta: &Props) -> Result<Areas, String> {
        let mut out = Areas::default();
        for item in meta.get("areas").unwrap_or("").split(';').map(str::trim).filter(|i| !i.is_empty()) {
            let point = item.split_once(':').and_then(|(label, at)| {
                let v: Vec<f32> = at.split(',').map(|n| n.trim().parse().ok().filter(|n: &f32| n.is_finite())).collect::<Option<_>>()?;
                let [x, y, z] = v[..] else { return None };
                (!label.trim().is_empty()).then_some((label.trim(), [-x * 300.0, y * 300.0, z * 300.0]))
            });
            let Some((label, at)) = point else { return Err(format!("areas: {item:?} is not 'label:x,y,z'")) };
            let i = out.labels.iter().position(|l| l == label).unwrap_or_else(|| {
                out.labels.push(label.to_string());
                out.labels.len() - 1
            });
            out.points.push((i, at));
        }
        Ok(out)
    }

    /// How many areas there are.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// The label of the area at a place (game units).
    pub fn at(&self, p: [f32; 3]) -> Option<&str> {
        let d = |q: &[f32; 3]| (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f32>();
        let (i, q) = self.points.iter().min_by(|a, b| d(&a.1).total_cmp(&d(&b.1)))?;
        (d(q) <= REACH * REACH).then(|| self.labels[*i].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(areas: &str) -> Props {
        let mut p = Props::default();
        p.set("areas", areas);
        p
    }

    #[test]
    fn nearest_area_by_place_and_height() {
        let a = Areas::from_meta(&meta("1:0,0,0; 1:5,0,0;2:10,0,0;12b:10,20,0")).unwrap();
        assert_eq!(a.len(), 3);
        // the game's x runs the other way
        assert_eq!(a.at([-4.0 * 300.0, 0.0, 600.0]), Some("1"));
        assert_eq!(a.at([-9.0 * 300.0, 300.0, 0.0]), Some("2"));
        assert_eq!(a.at([-9.0 * 300.0, 19.0 * 300.0, 0.0]), Some("12b"), "on the bridge, not under it");
        assert_eq!(a.at([100.0 * 300.0, 0.0, 0.0]), None, "off the track");
    }

    #[test]
    fn none_or_malformed() {
        assert!(Areas::from_meta(&Props::default()).unwrap().is_empty());
        assert_eq!(Areas::default().at([0.0; 3]), None);
        for bad in ["1", "1:2,3", ":1,2,3", "1:a,b,c", "1:1,2,3,4", "1:NaN,0,0"] {
            assert!(Areas::from_meta(&meta(bad)).is_err(), "{bad}");
        }
    }
}
