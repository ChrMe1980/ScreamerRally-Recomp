//! SRTS, the neutral scene a track is made from (`docs/06-track-editor.md`, "SRTS"): what the
//! Maya package sends, in Maya's terms (metres, Y up, right-handed, row-vector matrices).
//! [`crate::compile`] converts it to the game's formats. A scene may bring textures converted
//! already ([`Converted`]: a packed scene, [`crate::pack`]).
//!
//! The file is a list of chunks (`tag`, size, payload); unknown chunks and unknown props are
//! skipped, so newer Maya packages stay readable.

use std::fmt;

use crate::texture::{self, Form, Indexed};

/// `key=value` lines: the extensible attributes of the scene, materials, nodes, ...
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props(pub Vec<(String, String)>);

impl Props {
    pub fn parse(text: &str) -> Props {
        Props(
            text.lines()
                .filter_map(|l| {
                    let (k, v) = l.split_once('=')?;
                    let k = k.trim();
                    (!k.is_empty()).then(|| (k.to_ascii_lowercase(), v.trim().to_string()))
                })
                .collect(),
        )
    }

    pub fn to_text(&self) -> String {
        self.0.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n")
    }

    /// The last value given for `key` (case-insensitive).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key)?.parse().ok()
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)?.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.0.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            Some(e) => e.1 = value,
            None => self.0.push((key.to_ascii_lowercase(), value)),
        }
    }
}

/// What a node, curve or locator is for (the Maya group it is under, or its `srRole`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    None,
    Road,
    Scenery,
    Sky,
    AiLine,
    Start,
    Camera,
    PaceNote,
    Other(u32),
}

impl Role {
    pub fn from_u32(v: u32) -> Role {
        match v {
            0 => Role::None,
            1 => Role::Road,
            2 => Role::Scenery,
            3 => Role::Sky,
            4 => Role::AiLine,
            5 => Role::Start,
            6 => Role::Camera,
            7 => Role::PaceNote,
            n => Role::Other(n),
        }
    }

    pub fn to_u32(self) -> u32 {
        match self {
            Role::None => 0,
            Role::Road => 1,
            Role::Scenery => 2,
            Role::Sky => 3,
            Role::AiLine => 4,
            Role::Start => 5,
            Role::Camera => 6,
            Role::PaceNote => 7,
            Role::Other(n) => n,
        }
    }
}

/// A texture as the artist made it (RGBA8, rows top to bottom), identified by its hash.
#[derive(Clone, PartialEq)]
pub struct Texture {
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    /// The file it came from (for messages).
    pub name: String,
    pub rgba: Vec<u8>,
}

impl fmt::Debug for Texture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Texture({:016x} {}x{} {:?})", self.hash, self.width, self.height, self.name)
    }
}

/// A texture as the converter makes it, in place of the artist's picture. It serves the materials
/// that take the texture this way (`crate::world::texture_form`).
#[derive(Clone, PartialEq)]
pub struct Converted {
    /// [`Texture::hash`] of the picture it was made from.
    pub hash: u64,
    /// The largest side it could have ([`Form::max`]).
    pub max: u32,
    pub picture: Indexed,
}

impl Converted {
    pub fn form(&self) -> Form {
        Form { keyed: self.picture.keyed, max: self.max, frames: self.picture.frames }
    }
}

impl fmt::Debug for Converted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Converted({:016x} {}x{} keyed {} max {})", self.hash, self.picture.width, self.picture.height, self.picture.keyed, self.max)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    /// Hash of its texture, 0 = none (then `colour` is drawn).
    pub texture: u64,
    pub colour: [u8; 4],
    pub props: Props,
}

/// A polygon mesh in object space (metres), Maya's corner order (counter-clockwise seen from
/// the front).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub id: u32,
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// Maya's UVs: u right, v up.
    pub uvs: Vec<[f32; 2]>,
    /// Corners per face.
    pub face_sizes: Vec<u32>,
    /// Index into [`Scene::materials`] per face.
    pub face_material: Vec<u32>,
    pub corner_pos: Vec<u32>,
    /// [`NO_UV`]: the corner has no UV.
    pub corner_uv: Vec<u32>,
}

pub const NO_UV: u32 = u32::MAX;

/// Maya's world matrix: row vectors, `p_world = p * m`, translation in elements 12..14.
pub type Matrix = [f32; 16];

pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `p * m` for a point (row vector, translation applied).
pub fn transform(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    let e = |i: usize| m[i] as f64;
    [
        p[0] * e(0) + p[1] * e(4) + p[2] * e(8) + e(12),
        p[0] * e(1) + p[1] * e(5) + p[2] * e(9) + e(13),
        p[0] * e(2) + p[1] * e(6) + p[2] * e(10) + e(14),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub role: Role,
    /// [`Mesh::id`] of its shape, if any.
    pub mesh: Option<u32>,
    pub matrix: Matrix,
    pub props: Props,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub name: String,
    pub role: Role,
    pub closed: bool,
    /// World space, metres.
    pub points: Vec<[f32; 3]>,
    pub props: Props,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Locator {
    pub name: String,
    pub role: Role,
    pub matrix: Matrix,
    pub props: Props,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub meta: Props,
    pub textures: Vec<Texture>,
    pub converted: Vec<Converted>,
    pub materials: Vec<Material>,
    pub meshes: Vec<Mesh>,
    pub nodes: Vec<Node>,
    pub curves: Vec<Curve>,
    pub locators: Vec<Locator>,
    /// What can be seen from where (`crate::sight`), when it was found before: only in a packed
    /// scene (`crate::pack`), and only good for the track it was found for.
    pub sight: Option<Vec<u8>>,
}

pub const MAGIC: &[u8; 4] = b"SRTS";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error(msg.into()))
}

/// A bounds-checked little-endian reader over one chunk.
struct Rd<'a> {
    b: &'a [u8],
    o: usize,
    what: &'static str,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        match self.o.checked_add(n) {
            Some(end) if end <= self.b.len() => {
                let s = &self.b[self.o..end];
                self.o = end;
                Ok(s)
            }
            _ => err(format!("{} chunk: truncated (needs {n} bytes at {} of {})", self.what, self.o, self.b.len())),
        }
    }

    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32, Error> {
        Ok(self.u32()? as i32)
    }

    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn count(&mut self, elem: usize) -> Result<usize, Error> {
        let n = self.u32()? as usize;
        if n.saturating_mul(elem) > self.b.len() - self.o.min(self.b.len()) {
            return err(format!("{} chunk: count {n} larger than the chunk", self.what));
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<String, Error> {
        let n = self.count(1)?;
        let s = String::from_utf8_lossy(self.take(n)?).into_owned();
        self.take((4 - n % 4) % 4)?;
        Ok(s)
    }

    fn props(&mut self) -> Result<Props, Error> {
        Ok(Props::parse(&self.string()?))
    }

    fn f32s<const N: usize>(&mut self, n: usize) -> Result<Vec<[f32; N]>, Error> {
        let raw = self.take(n.checked_mul(4 * N).ok_or_else(|| Error("size overflow".into()))?)?;
        Ok(raw.chunks_exact(4 * N).map(|c| std::array::from_fn(|i| f32::from_le_bytes(c[4 * i..4 * i + 4].try_into().unwrap()))).collect())
    }

    fn u32s(&mut self, n: usize) -> Result<Vec<u32>, Error> {
        let raw = self.take(n.checked_mul(4).ok_or_else(|| Error("size overflow".into()))?)?;
        Ok(raw.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    fn matrix(&mut self) -> Result<Matrix, Error> {
        Ok(self.f32s::<16>(1)?[0])
    }
}

impl Scene {
    /// Parse an SRTS file, checking every count and index.
    pub fn parse(b: &[u8]) -> Result<Scene, Error> {
        if b.len() < 12 || &b[..4] != MAGIC {
            return err("not an SRTS scene (no SRTS header)");
        }
        let version = u32::from_le_bytes(b[4..8].try_into().unwrap());
        if version != VERSION {
            return err(format!("SRTS version {version} is not supported (this game reads version {VERSION})"));
        }
        let chunks = u32::from_le_bytes(b[8..12].try_into().unwrap());
        let mut s = Scene::default();
        let mut o = 12usize;
        for _ in 0..chunks {
            if o + 8 > b.len() {
                return err("SRTS: truncated chunk header");
            }
            let tag: [u8; 4] = b[o..o + 4].try_into().unwrap();
            let size = u32::from_le_bytes(b[o + 4..o + 8].try_into().unwrap()) as usize;
            let start = o + 8;
            let Some(end) = start.checked_add(size).filter(|&e| e <= b.len()) else {
                return err(format!("SRTS: chunk {} runs past the end of the file", String::from_utf8_lossy(&tag)));
            };
            let what = match &tag {
                b"META" => "META",
                b"TEXR" => "TEXR",
                b"TEXI" => "TEXI",
                b"MATL" => "MATL",
                b"MESH" => "MESH",
                b"NODE" => "NODE",
                b"CURV" => "CURV",
                b"LOCR" => "LOCR",
                b"SEEN" => "SEEN",
                _ => "",
            };
            let mut r = Rd { b: &b[start..end], o: 0, what };
            match &tag {
                b"META" => s.meta = r.props()?,
                b"TEXR" => {
                    let hash = r.u64()?;
                    let (width, height, flags) = (r.u32()?, r.u32()?, r.u32()?);
                    let name = r.string()?;
                    if width == 0 || height == 0 || width > 16384 || height > 16384 {
                        return err(format!("texture {name}: size {width} x {height} not supported"));
                    }
                    let rgba = r.take(width as usize * height as usize * 4)?.to_vec();
                    s.textures.push(Texture { hash, width, height, has_alpha: flags & 1 != 0, name, rgba });
                }
                b"TEXI" => {
                    let hash = r.u64()?;
                    let (flags, max, width, height) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
                    let (keyed, frames) = (flags & 1 != 0, (flags >> 8) + 1);
                    if width == 0 || height == 0 || texture::fit_size(width, height, texture::MAX_SIDE) != (width, height) {
                        return err(format!("converted texture {hash:016x}: the game has no pictures of {width} x {height}"));
                    }
                    if frames > texture::MAX_FRAMES {
                        return err(format!("converted texture {hash:016x}: {frames} frames, {} at most", texture::MAX_FRAMES));
                    }
                    let mut palette = [0u16; 256];
                    for (c, b) in palette.iter_mut().zip(r.take(512)?.as_chunks::<2>().0) {
                        *c = u16::from_le_bytes(*b);
                    }
                    let indices = r.take((width * height * frames) as usize)?.to_vec();
                    s.converted.push(Converted { hash, max, picture: Indexed { width, height, frames, indices, palette, keyed } });
                }
                b"MATL" => {
                    let n = r.count(16)?;
                    for _ in 0..n {
                        let name = r.string()?;
                        let texture = r.u64()?;
                        let colour = r.u32()?.to_le_bytes();
                        let props = r.props()?;
                        s.materials.push(Material { name, texture, colour, props });
                    }
                }
                b"MESH" => {
                    let id = r.u32()?;
                    let name = r.string()?;
                    let (np, nu, nf, nc) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
                    let positions = r.f32s::<3>(np)?;
                    let uvs = r.f32s::<2>(nu)?;
                    let face_sizes = r.u32s(nf)?;
                    let face_material = r.u32s(nf)?;
                    let corner_pos = r.u32s(nc)?;
                    let corner_uv = r.u32s(nc)?;
                    let mesh = Mesh { id, name, positions, uvs, face_sizes, face_material, corner_pos, corner_uv };
                    mesh.check()?;
                    s.meshes.push(mesh);
                }
                b"NODE" => {
                    let name = r.string()?;
                    let role = Role::from_u32(r.u32()?);
                    let mesh = r.i32()?;
                    let matrix = r.matrix()?;
                    let props = r.props()?;
                    s.nodes.push(Node { name, role, mesh: (mesh >= 0).then_some(mesh as u32), matrix, props });
                }
                b"CURV" => {
                    let name = r.string()?;
                    let role = Role::from_u32(r.u32()?);
                    let flags = r.u32()?;
                    let n = r.count(12)?;
                    let points = r.f32s::<3>(n)?;
                    let props = r.props()?;
                    s.curves.push(Curve { name, role, closed: flags & 1 != 0, points, props });
                }
                b"LOCR" => {
                    let name = r.string()?;
                    let role = Role::from_u32(r.u32()?);
                    let matrix = r.matrix()?;
                    let props = r.props()?;
                    s.locators.push(Locator { name, role, matrix, props });
                }
                b"SEEN" => s.sight = Some(r.b.to_vec()),
                _ => {}
            }
            o = end + (4 - size % 4) % 4;
        }
        s.check()?;
        Ok(s)
    }

    /// Cross-references: material indices, mesh ids.
    fn check(&self) -> Result<(), Error> {
        for m in &self.meshes {
            if let Some(&bad) = m.face_material.iter().find(|&&i| i as usize >= self.materials.len()) {
                return err(format!("mesh {}: material index {bad} but the scene has {} materials", m.name, self.materials.len()));
            }
        }
        for n in &self.nodes {
            if let Some(id) = n.mesh
                && !self.meshes.iter().any(|m| m.id == id)
            {
                return err(format!("node {}: mesh {id} is not in the scene", n.name));
            }
            if n.matrix.iter().any(|v| !v.is_finite()) {
                return err(format!("node {}: its matrix is not finite", n.name));
            }
        }
        Ok(())
    }

    pub fn mesh(&self, id: u32) -> Option<&Mesh> {
        self.meshes.iter().find(|m| m.id == id)
    }

    pub fn texture(&self, hash: u64) -> Option<&Texture> {
        self.textures.iter().find(|t| t.hash == hash)
    }

    /// Texture `hash` converted already, for a material that takes it in this form.
    pub fn converted(&self, hash: u64, form: Form) -> Option<&Indexed> {
        self.converted.iter().find(|c| c.hash == hash && c.form() == form).map(|c| &c.picture)
    }

    /// The scene as an SRTS file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        let mut chunks: Vec<([u8; 4], Vec<u8>)> = Vec::new();
        chunks.push((*b"META", wr(|w| w.string(&self.meta.to_text()))));
        for t in &self.textures {
            chunks.push((
                *b"TEXR",
                wr(|w| {
                    w.u64(t.hash);
                    w.u32(t.width);
                    w.u32(t.height);
                    w.u32(t.has_alpha as u32);
                    w.string(&t.name);
                    w.0.extend_from_slice(&t.rgba);
                }),
            ));
        }
        for c in &self.converted {
            chunks.push((
                *b"TEXI",
                wr(|w| {
                    w.u64(c.hash);
                    for v in [c.picture.keyed as u32 | (c.picture.frames - 1) << 8, c.max, c.picture.width, c.picture.height] {
                        w.u32(v);
                    }
                    c.picture.palette.iter().for_each(|v| w.0.extend_from_slice(&v.to_le_bytes()));
                    w.0.extend_from_slice(&c.picture.indices);
                }),
            ));
        }
        chunks.push((
            *b"MATL",
            wr(|w| {
                w.u32(self.materials.len() as u32);
                for m in &self.materials {
                    w.string(&m.name);
                    w.u64(m.texture);
                    w.u32(u32::from_le_bytes(m.colour));
                    w.string(&m.props.to_text());
                }
            }),
        ));
        for m in &self.meshes {
            chunks.push((
                *b"MESH",
                wr(|w| {
                    w.u32(m.id);
                    w.string(&m.name);
                    for n in [m.positions.len(), m.uvs.len(), m.face_sizes.len(), m.corner_pos.len()] {
                        w.u32(n as u32);
                    }
                    m.positions.iter().flatten().for_each(|&v| w.f32(v));
                    m.uvs.iter().flatten().for_each(|&v| w.f32(v));
                    for list in [&m.face_sizes, &m.face_material, &m.corner_pos, &m.corner_uv] {
                        list.iter().for_each(|&v| w.u32(v));
                    }
                }),
            ));
        }
        for n in &self.nodes {
            chunks.push((
                *b"NODE",
                wr(|w| {
                    w.string(&n.name);
                    w.u32(n.role.to_u32());
                    w.u32(n.mesh.map_or(u32::MAX, |m| m));
                    n.matrix.iter().for_each(|&v| w.f32(v));
                    w.string(&n.props.to_text());
                }),
            ));
        }
        for c in &self.curves {
            chunks.push((
                *b"CURV",
                wr(|w| {
                    w.string(&c.name);
                    w.u32(c.role.to_u32());
                    w.u32(c.closed as u32);
                    w.u32(c.points.len() as u32);
                    c.points.iter().flatten().for_each(|&v| w.f32(v));
                    w.string(&c.props.to_text());
                }),
            ));
        }
        for l in &self.locators {
            chunks.push((
                *b"LOCR",
                wr(|w| {
                    w.string(&l.name);
                    w.u32(l.role.to_u32());
                    l.matrix.iter().for_each(|&v| w.f32(v));
                    w.string(&l.props.to_text());
                }),
            ));
        }
        if let Some(s) = &self.sight {
            chunks.push((*b"SEEN", s.clone()));
        }
        out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
        for (tag, payload) in chunks {
            out.extend_from_slice(&tag);
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&payload);
            out.resize(out.len() + (4 - payload.len() % 4) % 4, 0);
        }
        out
    }
}

impl Mesh {
    /// Indices and counts consistent.
    pub fn check(&self) -> Result<(), Error> {
        let corners: u64 = self.face_sizes.iter().map(|&n| n as u64).sum();
        if corners != self.corner_pos.len() as u64 || self.corner_uv.len() != self.corner_pos.len() {
            return err(format!("mesh {}: {} corners listed, faces need {corners}", self.name, self.corner_pos.len()));
        }
        if self.face_material.len() != self.face_sizes.len() {
            return err(format!("mesh {}: {} face materials for {} faces", self.name, self.face_material.len(), self.face_sizes.len()));
        }
        if let Some(&n) = self.face_sizes.iter().find(|&&n| n < 3) {
            return err(format!("mesh {}: a face with {n} corners", self.name));
        }
        if let Some(&i) = self.corner_pos.iter().find(|&&i| i as usize >= self.positions.len()) {
            return err(format!("mesh {}: position index {i} of {}", self.name, self.positions.len()));
        }
        if let Some(&i) = self.corner_uv.iter().find(|&&i| i != NO_UV && i as usize >= self.uvs.len()) {
            return err(format!("mesh {}: UV index {i} of {}", self.name, self.uvs.len()));
        }
        if self.positions.iter().flatten().any(|v| !v.is_finite()) || self.uvs.iter().flatten().any(|v| !v.is_finite()) {
            return err(format!("mesh {}: positions or UVs not finite", self.name));
        }
        Ok(())
    }

    /// The faces as (material, corner range).
    pub fn faces(&self) -> impl Iterator<Item = (u32, std::ops::Range<usize>)> + '_ {
        let mut start = 0usize;
        self.face_sizes.iter().zip(&self.face_material).map(move |(&n, &m)| {
            let r = start..start + n as usize;
            start += n as usize;
            (m, r)
        })
    }
}

struct Wr(Vec<u8>);

fn wr(f: impl FnOnce(&mut Wr)) -> Vec<u8> {
    let mut w = Wr(Vec::new());
    f(&mut w);
    w.0
}

impl Wr {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
        self.0.resize(self.0.len() + (4 - s.len() % 4) % 4, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample() -> Scene {
        let mut meta = Props::default();
        meta.set("name", "Test Ring");
        Scene {
            meta,
            textures: vec![Texture { hash: 0x1234, width: 2, height: 1, has_alpha: false, name: "a.png".into(), rgba: vec![1, 2, 3, 255, 4, 5, 6, 255] }],
            converted: vec![
                Converted { hash: 0x5678, max: 256, picture: texture::quantize(&[9, 80, 200, 255, 0, 0, 0, 0], 2, 1, true) },
                Converted { hash: 0x9abc, max: 128, picture: texture::convert(&[[9, 80, 200, 255].repeat(6), [0; 24].into()].concat(), 2, 6, Form { keyed: true, max: 128, frames: 3 }) },
            ],
            materials: vec![Material { name: "road".into(), texture: 0x1234, colour: [9, 8, 7, 255], props: Props::parse("kind=opaque\nroadkind=gravel") }],
            meshes: vec![Mesh {
                id: 7,
                name: "|SR_TRACK|ROAD|road1".into(),
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                face_sizes: vec![4],
                face_material: vec![0],
                corner_pos: vec![0, 1, 2, 3],
                corner_uv: vec![0, 1, 2, NO_UV],
            }],
            nodes: vec![Node { name: "road1".into(), role: Role::Road, mesh: Some(7), matrix: IDENTITY, props: Props::default() }],
            curves: vec![Curve { name: "line".into(), role: Role::AiLine, closed: true, points: vec![[0.0, 0.0, 0.0], [5.0, 1.0, 2.0]], props: Props::default() }],
            locators: vec![Locator { name: "start".into(), role: Role::Start, matrix: IDENTITY, props: Props::parse("x=1") }],
            sight: Some(b"any byte".to_vec()),
        }
    }

    #[test]
    fn round_trip() {
        let s = sample();
        let b = s.to_bytes();
        assert_eq!(b.len() % 4, 0);
        assert_eq!(Scene::parse(&b).unwrap(), s);
        // the first of these numbers: a cut-out, and one of three frames
        let flags: Vec<u8> = b.windows(4).enumerate().filter(|(_, w)| *w == b"TEXI").flat_map(|(i, _)| b[i + 16..i + 20].to_vec()).collect();
        assert_eq!(flags, [1, 0, 0, 0, 1, 2, 0, 0]);
        let form = Form { keyed: true, max: 128, frames: 3 };
        assert_eq!(s.converted(0x9abc, form).map(|t| t.frame(2)), Some(&[0, 0, 0, 0][..]));
        assert!(s.converted(0x9abc, Form { frames: 1, ..form }).is_none());
    }

    #[test]
    fn rejects_bad_input() {
        let s = sample();
        let b = s.to_bytes();
        assert!(Scene::parse(&b[..b.len() - 3]).is_err());
        assert!(Scene::parse(b"XXXX").is_err());
        let mut bad = s.clone();
        bad.meshes[0].corner_pos[2] = 99;
        assert!(Scene::parse(&bad.to_bytes()).unwrap_err().0.contains("position index 99"));
        let mut bad = s.clone();
        bad.nodes[0].mesh = Some(3);
        assert!(Scene::parse(&bad.to_bytes()).is_err());
        let mut bad = s.clone();
        bad.meshes[0].face_material[0] = 5;
        assert!(Scene::parse(&bad.to_bytes()).is_err());
        // a converted texture of a size the game does not have, and one cut short
        let mut bad = s.clone();
        bad.converted[0].picture.width = 3;
        assert!(Scene::parse(&bad.to_bytes()).unwrap_err().0.contains("no pictures of 3 x 1"));
        let mut bad = s.clone();
        bad.converted[0].picture.indices.clear();
        assert!(Scene::parse(&bad.to_bytes()).is_err());
        // a frame missing, and more of them than the game takes
        let mut bad = s.clone();
        bad.converted[1].picture.indices.truncate(8);
        assert!(Scene::parse(&bad.to_bytes()).is_err());
        let mut bad = s;
        bad.converted[1].picture.frames = 65;
        assert!(Scene::parse(&bad.to_bytes()).unwrap_err().0.contains("65 frames, 64 at most"));
    }

    #[test]
    fn props() {
        let p = Props::parse("Name = A B \nbad line\nx=1\nx=2\n=3");
        assert_eq!(p.get("name"), Some("A B"));
        assert_eq!(p.get_f64("x"), Some(2.0));
        assert_eq!(p.0.len(), 3);
    }
}
