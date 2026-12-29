//! The scene's geometry as the game's world: models (one part each), objects placed in the
//! grid's cells (list 0: drivable track sections, list 1: everything else), materials and
//! their textures. File layouts are left to the writers; this is the game's data model
//! (docs/re/native/world.md, polygons.md).
//!
//! * **Road** nodes: baked to world space, grouped per (cell of a polygon's centre, road
//!   kind): one model and one list-0 object each, origin at the piece's centre, no rotation
//!   (the physics turns its query point by the object's heading only, and looks in the
//!   3 x 3 cells round it, so a polygon may reach into the next cell). Polygons longer than
//!   [`WHOLE`], and all near a bridge, are cut along the grid.
//! * **Scenery** nodes: a node that fits a model (radius up to [`MAX_RADIUS`]) becomes one
//!   list-1 object at its pivot, turned by its heading; nodes of one mesh with the same
//!   scale and tilt share one model (the heading is the object's angle). Larger nodes
//!   (terrain, long walls, tall backdrops) go into the grid like the road, but a polygon is
//!   cut only when it is larger than a part may be.
//! * A picture that repeats across a polygon is not cut at its edges as in the 1997 files
//!   (they have no such polygon): its coordinates go on past 256 and the port's renderer
//!   wraps it (crates/sr-runtime/src/native/extract.rs, `material`).
//! * A material with the prop `double` shows its scenery faces from both sides (the engine draws
//!   a face from its front only): each gets a back face, unless the mesh already has one there.
//!   A node's own prop `double` decides for the whole object. The road has none: what is driven
//!   on has one side.
//! * A material with the prop `frames` has a strip of that many frames as its texture
//!   (`crate::texture`). All go to the game as the material's frame list, which its clock plays.
//! * Cut geometry is also cut in height bands of a cell, so that every part's radius stays
//!   within the engine's near test (docs/re/track/gfx.md: `2 x radius + margin < 39 000`).
//! * A model holds at most [`MAX_VERTS`] vertices and [`MAX_POLYS`] polygons (the engine's
//!   per-part arrays: 1 000 and 999); bigger pieces are split into several.

use std::collections::HashMap;

use crate::geom::{self, Poly};
use crate::scene::{Mesh, Node, Role, Scene};
use crate::texture::{self, Form, Indexed};

/// Largest polygon count of one model's part (the engine keeps 999 per frame).
pub const MAX_POLYS: usize = 600;
/// Largest vertex count of one part (the engine's screen positions hold 1 000).
pub const MAX_VERTS: usize = 900;
/// Largest part radius (game units, 30 m): the engine's near test needs `2 x radius +
/// margin < 39 000` with the margin `2 x radius` (docs/re/track/gfx.md, polygon +20h).
pub const MAX_RADIUS: f64 = 9000.0;
/// A polygon up to this long (game units) stays whole when it reaches over a cell's edge.
pub const WHOLE: f64 = 5000.0;
/// The game's angles: a full turn is 2048.
pub const TURN: f64 = 2048.0;

/// How a material's texels are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Opaque (material type 10h, mode 0).
    Opaque,
    /// Colour-keyed cut-out (type 40h, mode 1): palette index 0 is a hole.
    Cutout,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameMaterial {
    pub name: String,
    pub kind: Kind,
    /// Index into [`World::textures`].
    pub texture: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPoly {
    /// Index into [`World::materials`].
    pub material: u16,
    /// 3 or 4 vertex indices, the visible side where `(v1 - v0) x (v2 - v0)` points.
    pub corners: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub name: String,
    pub verts: Vec<[i16; 3]>,
    /// Texture coordinates per vertex, 1/256 of the texture (from 0; past 256 it repeats).
    pub uvs: Vec<[i16; 2]>,
    pub polys: Vec<ModelPoly>,
}

impl Model {
    /// Centre of the bounding box and the radius around it that holds every vertex.
    pub fn bounds(&self) -> ([i16; 3], i32) {
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        for v in &self.verts {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k] as i32);
                hi[k] = hi[k].max(v[k] as i32);
            }
        }
        if self.verts.is_empty() {
            return ([0; 3], 0);
        }
        let c: [i32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2);
        let r2 = self.verts.iter().map(|v| (0..3).map(|k| ((v[k] as i64 - c[k] as i64).pow(2)) as f64).sum::<f64>()).fold(0.0, f64::max);
        (c.map(|x| x as i16), r2.sqrt().ceil() as i32 + 1)
    }

    /// The face normal of a polygon in Q14, pointing away from its visible side (the game's
    /// convention, docs/re/native/polygons.md).
    pub fn normal(&self, p: &ModelPoly) -> [i32; 3] {
        let v = |i: usize| self.verts[p.corners[i] as usize].map(|x| x as f64);
        let n = geom::newell(&(0..p.corners.len()).map(v).collect::<Vec<_>>());
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l == 0.0 {
            return [0, -16384, 0];
        }
        n.map(|x| (-x / l * 16384.0).round() as i32)
    }
}

/// Which object list of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// Drivable track sections.
    Track = 0,
    /// Everything else.
    Scenery = 1,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub list: List,
    pub model: usize,
    pub pos: [i32; 3],
    /// Heading (angle 1), 0..2047.
    pub heading: i32,
    /// Road kind (track sections), index into [`World::road_kinds`].
    pub road_kind: usize,
    /// The scene's node it was made from (one node may be several objects).
    pub node: usize,
}

impl Object {
    pub fn cell(&self) -> (i32, i32) {
        (geom::cell_index(self.pos[2] as f64), geom::cell_index(self.pos[0] as f64))
    }
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub materials: Vec<GameMaterial>,
    pub textures: Vec<Indexed>,
    pub models: Vec<Model>,
    pub objects: Vec<Object>,
    /// Road kind names in use (`asphalt`, ...), in the order of their indices.
    pub road_kinds: Vec<String>,
    /// Models of nodes with the prop `shade` (indices; `crate::sun`).
    pub shaded: std::collections::BTreeSet<usize>,
    pub warnings: Vec<String>,
}

/// Converted textures kept between builds (the live link converts each texture once).
#[derive(Default)]
pub struct TextureCache {
    map: HashMap<(u64, Form), Indexed>,
}

impl TextureCache {
    pub fn get(&mut self, hash: u64, form: Form, make: impl FnOnce() -> Indexed) -> Indexed {
        self.map.entry((hash, form)).or_insert_with(make).clone()
    }
}

/// A scene material's settings.
struct MatInfo {
    kind: Kind,
    road_kind: String,
    form: Form,
    double: bool,
}

fn material_info(scene: &Scene, i: usize) -> MatInfo {
    let m = &scene.materials[i];
    let tex = scene.texture(m.texture);
    let kind = match m.props.get("kind").map(|k| k.to_ascii_lowercase()) {
        Some(k) if k == "cutout" || k == "blend" => Kind::Cutout,
        Some(k) if k == "opaque" => Kind::Opaque,
        _ => match tex {
            Some(t) if t.has_alpha && t.rgba.chunks_exact(4).any(|p| p[3] < texture::ALPHA_CUT) => Kind::Cutout,
            _ => Kind::Opaque,
        },
    };
    let road_kind = m.props.get("roadkind").map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).unwrap_or_else(|| "asphalt".into());
    let max = m.props.get_f64("maxsize").map(|v| v as u32).unwrap_or(texture::MAX_SIDE);
    let frames = m.props.get_f64("frames").map_or(1, |v| v as u32).clamp(1, texture::MAX_FRAMES);
    MatInfo { kind, road_kind, form: Form { keyed: kind == Kind::Cutout, max, frames }, double: m.props.get_bool("double") == Some(true) }
}

/// How a build takes a scene material's texture.
pub fn texture_form(scene: &Scene, i: usize) -> Form {
    material_info(scene, i).form
}

/// A scene material's texture has holes (leaves, fences): it is drawn as a cut-out.
pub fn is_cutout(scene: &Scene, i: usize) -> bool {
    material_info(scene, i).kind == Kind::Cutout
}

/// Builds a [`World`] from a scene.
pub struct Builder<'a> {
    scene: &'a Scene,
    cache: &'a mut TextureCache,
    world: World,
    /// Scene material -> game material.
    mat_map: HashMap<usize, u16>,
    tex_map: HashMap<(u64, Form), usize>,
    infos: Vec<MatInfo>,
    /// Shared instance models by (mesh id, quantised matrix, shaded, two-sided or not by the
    /// node's own word, the name the game treats specially).
    instances: HashMap<(u32, [i64; 9], bool, Option<bool>, Option<&'static str>), Vec<usize>>,
    /// Cells near a bridge: there, each connected piece of road is an object of its own, so
    /// that no object holds two levels (`crate::border::lev`).
    level_cells: std::collections::BTreeSet<(i32, i32)>,
}

impl<'a> Builder<'a> {
    pub fn new(scene: &'a Scene, cache: &'a mut TextureCache) -> Builder<'a> {
        let infos = (0..scene.materials.len()).map(|i| material_info(scene, i)).collect();
        Builder { scene, cache, world: World::default(), mat_map: HashMap::new(), tex_map: HashMap::new(), infos, instances: HashMap::new(), level_cells: Default::default() }
    }

    /// Keep the road's levels in separate objects in these cells (near bridges).
    pub fn split_levels(mut self, cells: std::collections::BTreeSet<(i32, i32)>) -> Self {
        self.level_cells = cells;
        self
    }

    pub fn build(mut self) -> World {
        let scene = self.scene;
        let mut one_sided = false;
        for (i, node) in scene.nodes.iter().enumerate() {
            let Some(mesh) = node.mesh.and_then(|id| scene.mesh(id)) else { continue };
            let first = self.world.objects.len();
            match node.role {
                Role::Road => {
                    one_sided |= is_double(node).unwrap_or_else(|| mesh.face_material.iter().any(|&m| self.infos[m as usize].double));
                    self.add_cut(node, mesh, List::Track);
                }
                Role::Scenery | Role::None => {
                    self.add_scenery(node, mesh);
                    if is_shaded(node) {
                        self.world.shaded.extend(self.world.objects[first..].iter().map(|o| o.model));
                    }
                }
                _ => {}
            }
            self.world.objects[first..].iter_mut().for_each(|o| o.node = i);
        }
        if !self.world.objects.iter().any(|o| o.list == List::Track) {
            self.world.warnings.push("the scene has no road: put the drivable surfaces under SR_TRACK|ROAD".into());
        }
        if one_sided {
            self.world.warnings.push("double-sided is ignored on the road: it is drawn and driven on from its front side only".into());
        }
        self.world
    }

    /// The game material for a scene material (converting its texture once).
    fn material(&mut self, i: usize) -> u16 {
        if let Some(&g) = self.mat_map.get(&i) {
            return g;
        }
        let m = &self.scene.materials[i];
        let info = &self.infos[i];
        let (hash, form) = (m.texture, info.form);
        let tex = self.scene.texture(hash);
        let converted = self.scene.converted(hash, form);
        let textured = tex.is_some() || converted.is_some();
        if hash != 0 && !textured {
            self.world.warnings.push(format!("material {}: its texture {hash:016x} was not received; drawn in its colour", m.name));
        }
        if let Some(t) = tex.filter(|t| t.height % form.frames != 0) {
            self.world.warnings.push(format!("material {}: its texture is {} high, which {} frames do not divide evenly", m.name, t.height, form.frames));
        }
        // no texture: a small texture of the material's colour
        let key = if textured { (hash, form) } else { (u32::from_le_bytes(m.colour) as u64 | 1 << 63, Form { keyed: false, max: 8, frames: 1 }) };
        let t = match self.tex_map.get(&key) {
            Some(&t) => t,
            None => {
                let indexed = match (converted, tex) {
                    (Some(c), _) => c.clone(),
                    (None, Some(t)) => self.cache.get(hash, form, || texture::convert(&t.rgba, t.width, t.height, form)),
                    (None, None) => {
                        let c = m.colour;
                        texture::quantize(&[c[0], c[1], c[2], 255].repeat(64), 8, 8, false)
                    }
                };
                self.world.textures.push(indexed);
                self.tex_map.insert(key, self.world.textures.len() - 1);
                self.world.textures.len() - 1
            }
        };
        let kind = if textured { info.kind } else { Kind::Opaque };
        self.world.materials.push(GameMaterial { name: m.name.clone(), kind, texture: t });
        let g = (self.world.materials.len() - 1) as u16;
        self.mat_map.insert(i, g);
        g
    }

    fn road_kind(&mut self, scene_material: usize) -> usize {
        let name = self.infos[scene_material].road_kind.clone();
        match self.world.road_kinds.iter().position(|k| *k == name) {
            Some(i) => i,
            None => {
                self.world.road_kinds.push(name);
                self.world.road_kinds.len() - 1
            }
        }
    }

    /// A scenery node's polygons with the back faces its two-sided ones need, behind the rest.
    fn both_sides(&self, node: &Node, polys: Vec<Poly>) -> Vec<Poly> {
        let own = is_double(node);
        if own == Some(false) || !polys.iter().any(|p| own.unwrap_or(self.infos[p.mat as usize].double)) {
            return polys;
        }
        // the polygons by where their middle is
        const CELL: f64 = 4.0 * SAME_PLACE;
        let middle = |p: &Poly| [0, 1, 2].map(|k| p.p.iter().map(|v| v[k]).sum::<f64>() / p.p.len() as f64);
        let cell = |x: f64| (x / CELL).floor() as i64;
        let mut near: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, p) in polys.iter().enumerate() {
            near.entry(middle(p).map(cell)).or_default().push(i);
        }
        // a polygon with another one at its back
        let shut = |p: &Poly| {
            let (n, m) = (geom::newell(&p.p), middle(p));
            let span = m.map(|x| cell(x - SAME_PLACE)..=cell(x + SAME_PLACE));
            let close = |a: &[f64; 3], b: &[f64; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>() <= SAME_PLACE * SAME_PLACE;
            span[0].clone().any(|x| {
                span[1].clone().any(|y| {
                    span[2].clone().any(|z| {
                        near.get(&[x, y, z]).into_iter().flatten().map(|&i| &polys[i]).any(|q| {
                            let o = geom::newell(&q.p);
                            q.p.len() == p.p.len() && n[0] * o[0] + n[1] * o[1] + n[2] * o[2] < 0.0 && p.p.iter().all(|a| q.p.iter().any(|b| close(a, b)))
                        })
                    })
                })
            })
        };
        let backs: Vec<Poly> = polys
            .iter()
            .filter(|p| own.unwrap_or(self.infos[p.mat as usize].double) && !shut(p))
            .map(|p| {
                let mut back = p.clone();
                back.p.reverse();
                back.uv.reverse();
                back
            })
            .collect();
        let mut out = polys;
        out.extend(backs);
        out
    }

    /// Bake, put into cells, group, emit one object per group (and per [`MAX_POLYS`]).
    fn add_cut(&mut self, node: &Node, mesh: &Mesh, list: List) {
        let mut polys = geom::node_world_polys(mesh, &node.matrix);
        if list == List::Scenery {
            polys = self.both_sides(node, polys);
        }
        // group key: cell, height band, road kind (track only)
        let mut groups: HashMap<((i32, i32), i32, usize), Vec<Poly>> = HashMap::new();
        for poly in polys {
            for p in geom::convex_pieces(poly) {
                let rk = if list == List::Track { self.road_kind(p.mat as usize) } else { 0 };
                let near_bridge = list == List::Track && p.p.iter().any(|q| self.level_cells.contains(&(geom::cell_index(q[2]), geom::cell_index(q[0]))));
                // (scenery, on which nothing drives, stays whole as far as a part may reach)
                let long = if list == List::Track { geom::extent(&p).iter().any(|&e| e > WHOLE) } else { around(std::slice::from_ref(&p)) > MAX_RADIUS };
                if near_bridge || long {
                    for (cell, p) in geom::split_cells(p) {
                        for (band, p) in geom::split_bands(p) {
                            for q in geom::fan(p) {
                                groups.entry((cell, band, rk)).or_default().push(geom::home_tile(q));
                            }
                        }
                    }
                } else {
                    let band = (p.p.iter().map(|q| q[1]).sum::<f64>() / p.p.len() as f64 / geom::CELL).floor() as i32;
                    let cell = geom::cell_of(&p);
                    for q in geom::fan(p) {
                        groups.entry((cell, band, rk)).or_default().push(geom::home_tile(q));
                    }
                }
            }
        }
        let mut keys: Vec<_> = groups.keys().copied().collect();
        keys.sort();
        for key in keys {
            let polys = groups.remove(&key).unwrap();
            let pieces = match list {
                List::Track if self.level_cells.contains(&key.0) => components(polys),
                List::Track => vec![polys],
                List::Scenery => within_radius(polys),
            };
            for piece in pieces {
                for chunk in split_limits(&piece, |q| q.map(|v| v.round())) {
                    self.emit_baked(&chunk, list, key.2, &node.name);
                }
            }
        }
    }

    /// One object from world-space polygons: origin at their bounding box's centre.
    fn emit_baked(&mut self, polys: &[Poly], list: List, road_kind: usize, source: &str) {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in polys {
            for q in &p.p {
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k].round());
                    hi[k] = hi[k].max(q[k].round());
                }
            }
        }
        let origin: [i32; 3] = std::array::from_fn(|k| ((lo[k] + hi[k]) / 2.0).round() as i32);
        // world positions rounded first: neighbouring pieces with other origins meet exactly
        let local = |q: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| q[k].round() - origin[k] as f64) };
        let name = match list {
            List::Track => format!("ax{}s", self.world.models.len()),
            List::Scenery => model_name(self.world.models.len(), source),
        };
        if let Some(model) = self.make_model(name, polys, local) {
            self.world.models.push(model);
            self.world.objects.push(Object { list, model: self.world.models.len() - 1, pos: origin, heading: 0, road_kind, node: 0 });
        }
    }

    /// A model from polygons, vertices mapped by `local` (to model units, rounded here).
    fn make_model(&mut self, name: String, polys: &[Poly], local: impl Fn([f64; 3]) -> [f64; 3]) -> Option<Model> {
        let mut model = Model { name, verts: Vec::new(), uvs: Vec::new(), polys: Vec::new() };
        let mut index: HashMap<([i16; 3], [i16; 2]), u16> = HashMap::new();
        let mut overflow = false;
        for p in polys {
            let mat = self.material(p.mat as usize);
            let mut corners = Vec::with_capacity(p.p.len());
            for (q, t) in p.p.iter().zip(&p.uv) {
                let l = local(*q);
                if l.iter().any(|v| v.abs() > 32767.0) {
                    overflow = true;
                    continue;
                }
                let v = l.map(|x| x.round() as i16);
                let uv = t.map(|v| (v * 256.0).round().clamp(0.0, 32767.0) as i16);
                let next = model.verts.len() as u16;
                let i = *index.entry((v, uv)).or_insert(next);
                if i == next {
                    model.verts.push(v);
                    model.uvs.push(uv);
                }
                if corners.last() != Some(&i) && corners.first() != Some(&i) {
                    corners.push(i);
                }
            }
            // a piece that collapsed to a line or a point after rounding
            if corners.len() >= 3 {
                let mp = ModelPoly { material: mat, corners };
                if has_area(&model, &mp) {
                    model.polys.push(mp);
                }
            }
        }
        if overflow {
            self.world.warnings.push(format!("{}: vertices beyond the game's model range were dropped", model.name));
        }
        (!model.polys.is_empty()).then_some(model)
    }

    /// A scenery node: one object (shared model) when it fits, else cut.
    fn add_scenery(&mut self, node: &Node, mesh: &Mesh) {
        // the node's linear part in game units: G = mirror * 300 * L^T (column vectors)
        let m = &node.matrix;
        let l = |r: usize, c: usize| m[r * 4 + c] as f64; // row-vector matrix: p_world = p * M
        let mut g = [[0f64; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                // column c of G is the image of local axis c: row c of M
                g[r][c] = l(c, r) * geom::UNITS_PER_METRE * if r == 0 { -1.0 } else { 1.0 };
            }
        }
        // the world bounding box decides
        let world: Vec<[f64; 3]> = mesh.positions.iter().map(|p| geom::to_game(crate::scene::transform(m, [p[0] as f64, p[1] as f64, p[2] as f64]))).collect();
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for q in &world {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let mut pivot = geom::to_game([l(3, 0), l(3, 1), l(3, 2)]);
        // a picture that turns does so about the model's upright axis: one made away from its
        // own origin (a frozen transform) gets the axis through its middle
        let special = special_name(&node.name);
        let axis = if special == Some("sprite") { off_axis(mesh) } else { [0.0; 2] };
        for r in [0, 2] {
            pivot[r] += g[r][0] * axis[0] + g[r][2] * axis[1];
        }
        // one object if the model fits the engine's ranges: radius around its box's centre,
        // every vertex within 16-bit units of the pivot
        let reach = world.iter().map(|q| (0..3).map(|k| (q[k] - pivot[k]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
        let half = ((0..3).map(|k| ((hi[k] - lo[k]) / 2.0).powi(2)).sum::<f64>()).sqrt();
        if world.is_empty() || half > MAX_RADIUS || reach > 30000.0 {
            self.add_cut(node, mesh, List::Scenery);
            return;
        }
        // heading: the turn about y that, undone, leaves the rest (scale, tilt, mirror)
        let h: [[f64; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| g[r][c] * if c == 0 { -1.0 } else { 1.0 } / geom::UNITS_PER_METRE));
        let phi = h[2][0].atan2(h[0][0]);
        let heading = ((phi / std::f64::consts::TAU * TURN).round() as i64).rem_euclid(TURN as i64) as i32;
        // K = Ry(-phi) * G, Ry(a) = [[c, 0, -s], [0, 1, 0], [s, 0, c]]: the exact rest, so that
        // nodes differing only by their heading share the model (each placed with its own
        // heading, rounded to the game's 2048ths)
        let (c, s) = (phi.cos(), phi.sin());
        let mut k = [[0f64; 3]; 3];
        for col in 0..3 {
            k[0][col] = c * g[0][col] + s * g[2][col];
            k[1][col] = g[1][col];
            k[2][col] = -s * g[0][col] + c * g[2][col];
        }
        let key: [i64; 9] = std::array::from_fn(|i| (k[i / 3][i % 3] * 1000.0).round() as i64);
        let pos = pivot.map(|v| v.round() as i32);
        let key = (mesh.id, key, is_shaded(node), is_double(node), special);
        let models = match self.instances.get(&key) {
            Some(models) => models.clone(),
            None => {
                let reverse = geom::det3(m) > 0.0;
                let moved: [f64; 3] = std::array::from_fn(|r| if r == 1 { 0.0 } else { k[r][0] * axis[0] + k[r][2] * axis[1] });
                let polys = geom::mesh_polys(mesh, |p| std::array::from_fn(|r| k[r][0] * p[0] + k[r][1] * p[1] + k[r][2] * p[2] - moved[r]), reverse);
                let polys = self.both_sides(node, polys);
                let mut pieces = Vec::new();
                for poly in polys {
                    for piece in geom::convex_pieces(poly) {
                        pieces.extend(geom::fan(piece).into_iter().map(geom::home_tile));
                    }
                }
                let mut made = Vec::new();
                for chunk in split_limits(&pieces, |q| q.map(|v| v.round())) {
                    let name = model_name(self.world.models.len(), &node.name);
                    if let Some(model) = self.make_model(name, &chunk, |q| q) {
                        self.world.models.push(model);
                        made.push(self.world.models.len() - 1);
                    }
                }
                self.instances.insert(key, made.clone());
                made
            }
        };
        for model in models {
            self.world.objects.push(Object { list: List::Scenery, model, pos, heading, road_kind: 0, node: 0 });
        }
    }
}

/// The node's faces are shaded by the scene's sun (`crate::sun`).
fn is_shaded(node: &Node) -> bool {
    node.props.get_bool("shade") == Some(true)
}

/// The name among the game's special ones (`docs/06-track-editor.md`) that a scenery node
/// carries: objects that share their mesh but not this name are models of their own.
fn special_name(name: &str) -> Option<&'static str> {
    let short = short_name(name).to_ascii_lowercase();
    let short = short.trim_end_matches(|c: char| c.is_ascii_digit());
    ["sprite", "lag", "reflex"].into_iter().find(|s| *s == short)
}

/// The same from a model's name ([`model_name`]). The whole name counts: a flag is no `lag`.
pub(crate) fn special_model(name: &str) -> Option<&'static str> {
    special_name(name.strip_prefix('a')?)
}

/// Where a card's middle stands beside its own upright axis (x, z; metres of the mesh), when
/// the axis does not go through the card at all; else nothing.
fn off_axis(mesh: &Mesh) -> [f64; 2] {
    const BESIDE: f64 = 0.25;
    let range = |k: usize| mesh.positions.iter().map(|p| p[k] as f64).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let (x, z) = (range(0), range(2));
    let through = |(lo, hi): (f64, f64)| lo <= BESIDE && hi >= -BESIDE;
    if mesh.positions.is_empty() || (through(x) && through(z)) { [0.0; 2] } else { [(x.0 + x.1) / 2.0, (z.0 + z.1) / 2.0] }
}

/// Two faces whose corners are this close (a centimetre) are the two sides of one thing.
const SAME_PLACE: f64 = geom::UNITS_PER_METRE / 100.0;

/// The node's own word on whether its faces show from both sides (else each material's).
fn is_double(node: &Node) -> Option<bool> {
    node.props.get_bool("double")
}

/// Polygons in groups connected by shared edges (positions rounded to the game's units).
fn components(polys: Vec<Poly>) -> Vec<Vec<Poly>> {
    let key = |p: [f64; 3]| p.map(|v| v.round() as i64);
    let mut parent: Vec<usize> = (0..polys.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut edges: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    for (i, p) in polys.iter().enumerate() {
        for k in 0..p.p.len() {
            let (a, b) = (key(p.p[k]), key(p.p[(k + 1) % p.p.len()]));
            let e = if a < b { (a, b) } else { (b, a) };
            match edges.get(&e) {
                Some(&j) => {
                    let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                    parent[ri] = rj;
                }
                None => {
                    edges.insert(e, i);
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<Poly>> = std::collections::BTreeMap::new();
    for (i, p) in polys.into_iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(p);
    }
    groups.into_values().collect()
}

/// The radius round the middle of the polygons' bounding box that holds them all.
fn around(polys: &[Poly]) -> f64 {
    let all = || polys.iter().flat_map(|p| p.p.iter());
    let size = |k: usize| all().map(|q| q[k]).fold(f64::MIN, f64::max) - all().map(|q| q[k]).fold(f64::MAX, f64::min);
    (0..3).map(|k| (size(k) / 2.0).powi(2)).sum::<f64>().sqrt()
}

/// Polygons in groups that each stay within [`MAX_RADIUS`]: long ones reach out of their cell.
fn within_radius(polys: Vec<Poly>) -> Vec<Vec<Poly>> {
    if around(&polys) <= MAX_RADIUS {
        return vec![polys];
    }
    let mut out: Vec<Vec<Poly>> = Vec::new();
    for p in polys {
        let room = out.iter().position(|g| {
            let mut with = g.clone();
            with.push(p.clone());
            around(&with) <= MAX_RADIUS
        });
        match room {
            Some(i) => out[i].push(p),
            None => out.push(vec![p]),
        }
    }
    out
}

/// Polygons in runs that fit one part: at most [`MAX_POLYS`] polygons and [`MAX_VERTS`]
/// distinct vertices (position as `key` gives it, and texture coordinates).
fn split_limits(polys: &[Poly], key: impl Fn([f64; 3]) -> [f64; 3]) -> Vec<Vec<Poly>> {
    let mut out: Vec<Vec<Poly>> = Vec::new();
    let mut cur: Vec<Poly> = Vec::new();
    let mut seen: std::collections::HashSet<[i64; 5]> = std::collections::HashSet::new();
    for p in polys {
        let keys: Vec<[i64; 5]> = p
            .p
            .iter()
            .zip(&p.uv)
            .map(|(q, t)| {
                let k = key(*q);
                [k[0] as i64, k[1] as i64, k[2] as i64, (t[0] * 256.0).round() as i64, (t[1] * 256.0).round() as i64]
            })
            .collect();
        let new = keys.iter().filter(|k| !seen.contains(*k)).count();
        if !cur.is_empty() && (cur.len() + 1 > MAX_POLYS || seen.len() + new > MAX_VERTS) {
            out.push(std::mem::take(&mut cur));
            seen.clear();
        }
        seen.extend(keys);
        cur.push(p.clone());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The polygon still has an area after rounding to the model's integer units.
fn has_area(model: &Model, p: &ModelPoly) -> bool {
    let v: Vec<[f64; 3]> = p.corners.iter().map(|&i| model.verts[i as usize].map(|x| x as f64)).collect();
    geom::area2(&v) > 0.0
}

/// A scenery model's name: `a<n>` and the node's short name (letters and digits, from its
/// first letter on: every model has its own name), at most 15 characters (the part's name
/// field).
fn model_name(n: usize, source: &str) -> String {
    let mut s = format!("a{n}{}", short_name(source));
    s.truncate(15);
    s.to_ascii_lowercase()
}

/// A node's short name: the last part of its path, letters and digits from the first letter on.
fn short_name(source: &str) -> String {
    source.rsplit(['|', ':']).next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).skip_while(|c| c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{IDENTITY, Material, Props, Texture};

    fn tex(hash: u64, alpha: bool) -> Texture {
        let mut rgba = Vec::new();
        for i in 0..16 * 16 {
            rgba.extend_from_slice(&[(i * 7) as u8, (i * 3) as u8, 90, if alpha && i % 5 == 0 { 0 } else { 255 }]);
        }
        Texture { hash, width: 16, height: 16, has_alpha: alpha, name: format!("t{hash}"), rgba }
    }

    /// A flat strip of road `len` metres long along +z, `w` wide, UVs repeating every metre.
    fn strip(id: u32, len: f32, w: f32, mat: u32) -> Mesh {
        let n = (len as usize).max(1);
        let mut m = Mesh { id, name: format!("strip{id}"), ..Default::default() };
        for i in 0..=n {
            let z = i as f32 * len / n as f32;
            m.positions.push([-w / 2.0, 0.0, z]);
            m.positions.push([w / 2.0, 0.0, z]);
            m.uvs.push([0.0, z]);
            m.uvs.push([1.0, z]);
        }
        for i in 0..n as u32 {
            // counter-clockwise from above in Maya: (left, near) (left, far) (right, far) (right, near)
            let (a, b, c, d) = (2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1);
            m.face_sizes.push(4);
            m.face_material.push(mat);
            m.corner_pos.extend([a, b, c, d]);
            m.corner_uv.extend([a, b, c, d]);
        }
        m
    }

    fn scene() -> Scene {
        let mut s = Scene::default();
        s.textures = vec![tex(1, false), tex(2, true)];
        s.materials = vec![
            Material { name: "road".into(), texture: 1, colour: [0; 4], props: Props::parse("roadkind=gravel") },
            Material { name: "leaves".into(), texture: 2, colour: [0; 4], props: Props::default() },
            Material { name: "paint".into(), texture: 0, colour: [200, 10, 10, 255], props: Props::parse("roadkind=asphalt") },
        ];
        s.meshes = vec![strip(1, 60.0, 10.0, 0), strip(2, 2.0, 1.0, 1)];
        s.nodes.push(Node { name: "|SR_TRACK|ROAD|r".into(), role: Role::Road, mesh: Some(1), matrix: IDENTITY, props: Props::default() });
        for i in 0..3 {
            // three trees, turned and moved; the third scaled
            let a = i as f32 * 0.7;
            let sc = if i == 2 { 2.0 } else { 1.0 };
            let (c, s_) = (a.cos() * sc, a.sin() * sc);
            let mut m = [c, 0.0, -s_, 0.0, 0.0, sc, 0.0, 0.0, s_, 0.0, c, 0.0, 20.0 + i as f32, 0.0, 5.0, 1.0];
            m[15] = 1.0;
            s.nodes.push(Node { name: format!("|SR_TRACK|SCENERY|tree{i}"), role: Role::Scenery, mesh: Some(2), matrix: m, props: Props::default() });
        }
        s
    }

    #[test]
    fn road_cut_by_cells() {
        let s = scene();
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let track: Vec<&Object> = w.objects.iter().filter(|o| o.list == List::Track).collect();
        // 60 m = 18000 units along z from 0: cells 128, 129, 130 (8192 per cell)
        let mut cells: Vec<(i32, i32)> = track.iter().map(|o| o.cell()).collect();
        cells.dedup();
        assert_eq!(cells, vec![(128, 128), (129, 128), (130, 128)], "the road lies across a column's edge: each polygon whole, in the cell of its middle");
        assert_eq!(w.road_kinds, vec!["gravel"]);
        for o in &track {
            let m = &w.models[o.model];
            assert!(m.name.starts_with("ax"));
            // every vertex inside the 3 x 3 cells the physics looks in, and near its own
            for v in &m.verts {
                let (x, z) = (o.pos[0] + v[0] as i32, o.pos[2] + v[2] as i32);
                let (r, c) = o.cell();
                assert!((geom::cell_index(z as f64) - r).abs() <= 1 && (geom::cell_index(x as f64) - c).abs() <= 1);
                let lo_x = (c as i64 - 128) * 8192;
                assert!((x as i64) >= lo_x - 2500 && (x as i64) <= lo_x + 8192 + 2500, "x {x} outside column {c}");
            }
            // visible side up: game normal points down
            for p in &m.polys {
                assert!(m.normal(p)[1] < -16000, "{:?}", m.normal(p));
                assert!(p.corners.len() == 3 || p.corners.len() == 4);
            }
            for t in &m.uvs {
                assert!(t[0] >= 0 && t[1] >= 0);
            }
            assert!(m.polys.iter().all(|p| (0..2).all(|k| p.corners.iter().map(|&i| m.uvs[i as usize][k]).min().unwrap() < 256)), "each polygon begins in the first tile");
        }
        // total road area kept: 60 x 10 m
        let area: f64 = track
            .iter()
            .map(|o| {
                let m = &w.models[o.model];
                m.polys.iter().map(|p| geom::area2(&p.corners.iter().map(|&i| m.verts[i as usize].map(|x| x as f64)).collect::<Vec<_>>()) / 2.0).sum::<f64>()
            })
            .sum();
        assert!((area - 60.0 * 10.0 * 300.0 * 300.0).abs() / area < 1e-3, "area {area}");
    }

    #[test]
    fn instances_share_models() {
        let s = scene();
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let trees: Vec<&Object> = w.objects.iter().filter(|o| o.list == List::Scenery).collect();
        assert_eq!(trees.len(), 3);
        // the two unscaled trees share one model, the scaled one has its own
        assert_eq!(trees[0].model, trees[1].model);
        assert_ne!(trees[0].model, trees[2].model);
        assert_eq!(trees[0].heading, 0);
        // a Maya turn of +0.7 rad about y is a game heading of +0.7 rad (228 of 2048)
        let expect = (0.7f64 / std::f64::consts::TAU * TURN).round() as i32;
        assert_eq!(trees[1].heading, expect);
        assert_eq!(trees[1].pos, [-6300, 0, 1500]);
        // the cut-out material is keyed
        let leaves = w.materials.iter().find(|m| m.name == "leaves").unwrap();
        assert_eq!(leaves.kind, Kind::Cutout);
        assert!(w.textures[leaves.texture].keyed);
    }

    #[test]
    fn instance_placement_matches_baking() {
        // every tree vertex placed by the game's rule equals the baked world position
        let s = scene();
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        for (i, o) in w.objects.iter().filter(|o| o.list == List::Scenery).enumerate() {
            let node = &s.nodes[1 + i];
            let mesh = s.mesh(2).unwrap();
            let a = o.heading as f64 * std::f64::consts::TAU / TURN;
            let (c, sn) = (a.cos(), a.sin());
            let m = &w.models[o.model];
            let placed: Vec<[f64; 3]> = m.verts.iter().map(|v| {
                let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
                [c * x - sn * z + o.pos[0] as f64, y + o.pos[1] as f64, sn * x + c * z + o.pos[2] as f64]
            }).collect();
            for p in &mesh.positions {
                let g = geom::to_game(crate::scene::transform(&node.matrix, [p[0] as f64, p[1] as f64, p[2] as f64]));
                let best = placed.iter().map(|q| (0..3).map(|k| (q[k] - g[k]).abs()).fold(0.0, f64::max)).fold(f64::MAX, f64::min);
                // 11-bit headings: within 0.2 degrees over the tree's 1-2 m
                assert!(best < 4.0, "tree {i}: vertex off by {best}");
            }
        }
    }

    #[test]
    fn special_names_have_models_of_their_own() {
        // the same card twice in the same way: one turns to the eye, the other stands still
        let mut s = scene();
        s.nodes.truncate(3);
        s.nodes[1].name += "||sprite";
        s.nodes[2].matrix = s.nodes[1].matrix;
        let names = |s: &Scene| {
            let mut cache = TextureCache::default();
            let w = Builder::new(s, &mut cache).build();
            w.objects.iter().filter(|o| o.list == List::Scenery).map(|o| w.models[o.model].name.clone()).collect::<Vec<_>>()
        };
        let n = names(&s);
        assert!(n[0].ends_with("sprite") && n[1].ends_with("tree1"), "{n:?}");
        s.nodes[2].name = "|SR_TRACK|SCENERY|other||sprite".into();
        let n = names(&s);
        assert_eq!(n[0], n[1]);
        // the models' names tell it too, and a flag is not water
        let of = |node: &str| special_model(&model_name(1234, node));
        assert_eq!((of("a||sprite"), of("a||lag"), of("x|reflex2"), special_model("ax12s")), (Some("sprite"), Some("lag"), Some("reflex"), None));
        assert_eq!((of("x|Flag_1"), of("japan_flag"), of("woman|flag"), of("x|not_a_sprite")), (None, None, None, None));
    }

    #[test]
    fn an_animated_material_has_a_strip_of_frames() {
        // the same picture as four frames, seen from both sides, and as a still one
        let mut s = scene();
        s.materials[1].props = Props::parse("frames=4\ndouble=1");
        s.materials.push(Material { name: "still".into(), texture: 2, colour: [0; 4], props: Props::default() });
        s.meshes.push(strip(3, 2.0, 1.0, 3));
        s.nodes[2].mesh = Some(3);
        let build = |s: &Scene| Builder::new(s, &mut TextureCache::default()).build();
        let w = build(&s);
        let of = |name: &str| &w.textures[w.materials.iter().find(|m| m.name == name).unwrap().texture];
        let (moving, still) = (of("leaves"), of("still"));
        assert_eq!((moving.width, moving.height, moving.frames, moving.indices.len()), (16, 4, 4, 16 * 4 * 4));
        assert_eq!((still.width, still.height, still.frames), (16, 16, 1));
        assert!(moving.keyed && w.warnings.is_empty(), "{:?}", w.warnings);
        assert_eq!(w.models[w.objects.iter().find(|o| o.list == List::Scenery).unwrap().model].polys.len(), 4, "two quads and their backs");
        // rows are left over; more frames than the game takes; no number at all
        for (frames, takes, warns) in [("3", 3, true), ("1000", 64, true), ("-2", 1, false), ("many", 1, false)] {
            s.materials[1].props = Props::parse(&format!("frames={frames}"));
            let w = build(&s);
            assert_eq!(w.textures.iter().map(|t| t.frames).max(), Some(takes), "{frames}");
            assert_eq!(w.warnings.iter().any(|w| w.contains("do not divide evenly")), warns, "{frames}: {:?}", w.warnings);
        }
        // a colour has no frames
        s.materials[2].props = Props::parse("frames=5");
        s.meshes[2].face_material.fill(2);
        assert!(build(&s).textures.iter().all(|t| t.frames == 1));
    }

    #[test]
    fn a_turning_picture_made_away_from_its_origin_turns_about_its_middle() {
        let mut s = scene();
        s.nodes.truncate(3);
        for n in &mut s.nodes[1..] {
            n.name = "|SR_TRACK|SCENERY|man||sprite".into();
        }
        // modelled 140 m away (a frozen transform): too far for a model about the origin
        for p in &mut s.meshes[1].positions {
            *p = [p[0] + 140.0, p[1], p[2] + 10.0];
        }
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let men: Vec<&Object> = w.objects.iter().filter(|o| o.list == List::Scenery).collect();
        assert_eq!(men.len(), 2);
        assert_eq!(men[0].model, men[1].model);
        for (o, n) in men.iter().zip(&s.nodes[1..]) {
            let m = &w.models[o.model];
            for k in [0, 2] {
                let (lo, hi) = (m.verts.iter().map(|v| v[k]).min().unwrap(), m.verts.iter().map(|v| v[k]).max().unwrap());
                assert!((lo + hi).abs() <= 1, "the axis goes through the middle: {lo}..{hi}");
            }
            // and the card stands where it was made
            let middle = s.meshes[1].positions.iter().fold([0.0; 3], |a, p| std::array::from_fn(|k| a[k] + p[k] as f64 / s.meshes[1].positions.len() as f64));
            let g = geom::to_game(crate::scene::transform(&n.matrix, middle));
            assert!((0..3).all(|k| (o.pos[k] as f64 - g[k]).abs() <= 1.0), "{:?} {g:?}", o.pos);
        }
    }

    #[test]
    fn double_sided_faces_show_from_both_sides() {
        // the polygons of the trees' models, and how many face up and down
        let faces = |s: &Scene| {
            let mut cache = TextureCache::default();
            let w = Builder::new(s, &mut cache).build();
            let models: std::collections::BTreeSet<usize> = w.objects.iter().filter(|o| o.list == List::Scenery).map(|o| o.model).collect();
            let up = |m: &Model| m.polys.iter().filter(|p| m.normal(p)[1] < 0).count();
            let per: Vec<(usize, usize)> = models.iter().map(|&i| (up(&w.models[i]), w.models[i].polys.len() - up(&w.models[i]))).collect();
            (per, w.warnings)
        };
        let mut s = scene();
        assert_eq!(faces(&s).0, vec![(2, 0), (2, 0)]);
        s.materials[1].props = Props::parse("double=1");
        let (per, warnings) = faces(&s);
        assert_eq!(per, vec![(2, 2), (2, 2)]);
        assert!(warnings.is_empty(), "{warnings:?}");
        // the back shows the same picture: corner for corner, the other way round
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let m = &w.models[w.objects.iter().find(|o| o.list == List::Scenery).unwrap().model];
        assert_eq!(m.verts.len(), 8, "the two sides share their corners");
        let mut back = m.polys[2].corners.clone();
        back.reverse();
        assert_eq!(back, m.polys[0].corners);
        // an object's own word goes before its materials' (and it gets a model of its own)
        s.nodes[1].props = Props::parse("double=0");
        assert_eq!(faces(&s).0, vec![(2, 0), (2, 2), (2, 2)]);
        // a mesh that has its back faces already keeps them, whatever picture they carry
        s.nodes[1].props = Props::default();
        let corners: Vec<u32> = s.meshes[1].corner_pos.clone();
        for f in corners.chunks(4).map(|f| f.iter().rev().copied().collect::<Vec<_>>()) {
            s.meshes[1].face_sizes.push(4);
            s.meshes[1].face_material.push(2);
            s.meshes[1].corner_uv.extend(&f);
            s.meshes[1].corner_pos.extend(f);
        }
        assert_eq!(faces(&s).0, vec![(2, 2), (2, 2)]);
        // long scenery that is cut along the grid, and the road, which has one side
        s = scene();
        s.materials[0].props = Props::parse("roadkind=gravel\ndouble=1");
        s.nodes[1] = Node { name: "|SR_TRACK|SCENERY|wall".into(), role: Role::Scenery, ..s.nodes[0].clone() };
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let count = |list: List, sign: i32| w.objects.iter().filter(|o| o.list == list).map(|o| w.models[o.model].polys.iter().filter(|p| w.models[o.model].normal(p)[1] * sign > 16000).count()).sum::<usize>();
        assert_eq!((count(List::Track, -1), count(List::Track, 1)), (60, 0));
        assert!(count(List::Scenery, -1) >= 60 && count(List::Scenery, 1) >= 60);
        assert!(w.warnings.iter().any(|w| w.contains("ignored on the road")));
    }

    #[test]
    fn untextured_material_gets_a_colour_texture() {
        let mut s = scene();
        s.meshes[0].face_material.iter_mut().for_each(|m| *m = 2);
        let mut cache = TextureCache::default();
        let w = Builder::new(&s, &mut cache).build();
        let paint = w.materials.iter().find(|m| m.name == "paint").unwrap();
        let t = &w.textures[paint.texture];
        assert_eq!((t.width, t.height), (8, 8));
        assert_eq!(texture::rgb888(t.palette[t.indices[0] as usize]), [206, 8, 8]);
        assert_eq!(w.road_kinds, vec!["asphalt"]);
    }
}
