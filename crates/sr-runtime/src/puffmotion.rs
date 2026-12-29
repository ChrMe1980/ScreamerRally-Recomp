//! The puffs' pictures in motion: the ones between the game's.
//!
//! What the wheels throw up is a film on a card that stands still: a cloud of dust that grows,
//! drawn as three pictures shown twice, and flying bits (stones, blades of grass, clods, spray) in
//! five or six pictures, over a life of 20 steps (0.6 s). That is about ten pictures a second, whatever
//! the game runs at, and fading from one to the next does not move anything. For the native
//! renderer each film gets [`BETWEEN`] pictures for every one of the game's:
//!
//! * the flying bits are taken apart into their pieces, each piece is found again in the next
//!   picture (the nearest one to where the film's own motion takes it, [`pairs`]) and flies there;
//!   a piece that is in one of the two only flies along and fades;
//! * a cloud grows and rises from each picture's size and place to the next one's while the one fades
//!   into the other. Where the film starts again with a small cloud, the large one goes on
//!   growing while it fades.
//!
//! In the middle of the time the game shows a picture, the film shows that picture. The first and
//! the last go on moving to the ends of the life, and the last one thins out there: the game
//! drops it from one step to the next.

use std::collections::HashMap;

use sr_scene::{AnimSource, Blend, Mipmaps, SceneData, TexAnim, TexFormat, TextureData, Transparency};

/// Pictures for each of the game's: with the usual 20 steps of a life at 33 a second, about 110
/// a second.
pub const BETWEEN: usize = 12;
/// A made picture has this many texels for one of the game's, each way: the bits move by parts of a texel.
const FINER: usize = 2;
/// How far (texels of 64) from where it is expected a piece may be in the next picture.
const REACH: f32 = 9.0;
/// How fast bits fly apart where the film's pictures do not say (spray: as wide in every one).
const APART: f32 = 2.5;
/// More texels than this that touch are spray, cut up into clumps about [`PIECE`] wide (a blade of grass
/// has up to about 40).
const WHOLE: usize = 60;
const PIECE: usize = 5;
/// What is left of the last picture at the end of the life.
const LEFT: f32 = 0.25;

/// A picture, premultiplied, row 0 at the top.
#[derive(Clone, PartialEq)]
struct Picture {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Picture {
    fn new(w: usize, h: usize) -> Picture {
        Picture { w, h, px: vec![[0.0; 4]; w * h] }
    }

    /// Of a scene's texture (None: a format puffs do not have).
    fn of(t: &TextureData) -> Option<Picture> {
        let straight = |c: [f32; 4]| [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]];
        let px = match t.format {
            TexFormat::Argb4444 => t.pixels.as_chunks::<2>().0.iter().map(|p| straight([p[1] & 15, p[0] >> 4, p[0] & 15, p[1] >> 4].map(|v| v as f32 / 15.0))).collect(),
            TexFormat::Rgba8 => t.pixels.as_chunks::<4>().0.iter().map(|p| straight(p.map(|v| v as f32 / 255.0))).collect(),
            _ => return None,
        };
        Some(Picture { w: t.width as usize, h: t.height as usize, px })
    }

    fn texture(&self) -> TextureData {
        let px = |c: &[f32; 4]| {
            let a = c[3].min(1.0);
            let k = if c[3] > 0.0 { 1.0 / c[3] } else { 0.0 };
            [c[0] * k, c[1] * k, c[2] * k, a].map(|v| (v * 255.0).round() as u8)
        };
        TextureData { width: self.w as u32, height: self.h as u32, format: TexFormat::Rgba8, pixels: self.px.iter().flat_map(px).collect(), mipmaps: Mipmaps::None }
    }

    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x.floor(), y.floor());
        if x < 0.0 || y < 0.0 || x >= self.w as f32 || y >= self.h as f32 { [0.0; 4] } else { self.px[y as usize * self.w + x as usize] }
    }

    /// Where it is (its middle, weighted by alpha) and how large (the spread around that).
    fn extent(&self) -> Option<([f32; 2], f32)> {
        let (mut sum, mut c, mut sq) = (0.0f32, [0.0f32; 2], 0.0f32);
        for (i, p) in self.px.iter().enumerate() {
            let (x, y) = ((i % self.w) as f32 + 0.5, (i / self.w) as f32 + 0.5);
            sum += p[3];
            c = [c[0] + p[3] * x, c[1] + p[3] * y];
            sq += p[3] * (x * x + y * y);
        }
        (sum > 0.0).then(|| {
            let c = c.map(|v| v / sum);
            (c, (sq / sum - c[0] * c[0] - c[1] * c[1]).max(0.25).sqrt())
        })
    }
}

/// A piece of the flying bits.
#[derive(Clone)]
struct Piece {
    at: [f32; 2],
    /// Its texels, from `at`.
    px: Vec<([f32; 2], [f32; 4])>,
}

/// The texels that touch, as pieces; a large one ([`WHOLE`]) in clumps.
fn pieces(p: &Picture) -> Vec<Piece> {
    let mut seen = vec![false; p.px.len()];
    let mut out = Vec::new();
    for start in 0..p.px.len() {
        if seen[start] || p.px[start][3] <= 0.0 {
            continue;
        }
        seen[start] = true;
        let (mut all, mut k) = (vec![start], 0);
        while k < all.len() {
            let (x, y) = (all[k] % p.w, all[k] / p.w);
            k += 1;
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < p.w && ny < p.h && !seen[ny * p.w + nx] && p.px[ny * p.w + nx][3] > 0.0 {
                    seen[ny * p.w + nx] = true;
                    all.push(ny * p.w + nx);
                }
            }
        }
        let low = |f: &dyn Fn(usize) -> usize| (all.iter().map(|&i| f(i)).min().unwrap(), all.iter().map(|&i| f(i)).max().unwrap());
        let ((x0, x1), (y0, y1)) = (low(&|i| i % p.w), low(&|i| i / p.w));
        let cut = |a: usize, b: usize| if all.len() > WHOLE { (b - a + 1).div_ceil(PIECE) } else { 1 };
        let (nx, ny) = (cut(x0, x1), cut(y0, y1));
        let mut parts: Vec<Vec<usize>> = vec![Vec::new(); nx * ny];
        // each texel to the nearest of the clumps' middles, which stand off the squares' (straight
        // cuts showed as a grid when the clumps parted)
        let middles: Vec<[f32; 2]> = (0..nx * ny)
            .map(|k| {
                let off = |salt: usize| (((k * 2 + salt + x0 * 7 + y0 * 13) as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 0.9 + 0.05;
                let place = |a: usize, b: usize, n: usize, i: usize, o: f32| a as f32 + (i as f32 + o) * (b - a + 1) as f32 / n as f32;
                [place(x0, x1, nx, k % nx, off(0)), place(y0, y1, ny, k / nx, off(1))]
            })
            .collect();
        for i in all {
            let far = |m: &[f32; 2]| (m[0] - (i % p.w) as f32 - 0.5).powi(2) + (m[1] - (i / p.w) as f32 - 0.5).powi(2);
            let k = (0..middles.len()).min_by(|&a, &b| far(&middles[a]).total_cmp(&far(&middles[b]))).unwrap();
            parts[k].push(i);
        }
        for part in parts.into_iter().filter(|v| !v.is_empty()) {
            let n = part.len() as f32;
            let at = [part.iter().map(|i| (i % p.w) as f32 + 0.5).sum::<f32>() / n, part.iter().map(|i| (i / p.w) as f32 + 0.5).sum::<f32>() / n];
            out.push(Piece { at, px: part.iter().map(|&i| ([(i % p.w) as f32 + 0.5 - at[0], (i / p.w) as f32 + 0.5 - at[1]], p.px[i])).collect() });
        }
    }
    out
}

/// How a place moves from one picture to the next: about the middle of the first, onto the second's.
#[derive(Clone, Copy)]
struct Flow {
    from: [f32; 2],
    to: [f32; 2],
    grows: f32,
    /// Where the bits come from, and how fast away from there besides.
    foot: [f32; 2],
    apart: f32,
}

impl Flow {
    fn between(a: &Picture, b: &Picture) -> Flow {
        let still = Flow { from: [0.0; 2], to: [0.0; 2], grows: 1.0, foot: [a.w as f32 / 2.0, a.h as f32], apart: 0.0 };
        let (Some((from, sa)), Some((to, sb))) = (a.extent(), b.extent()) else { return still };
        let grows = (sb / sa).clamp(0.7, 1.8);
        let lowest = a.px.iter().rposition(|p| p[3] > 0.0).map_or(a.h, |i| i / a.w + 1) as f32;
        // (texels of 64) what the pictures' own growth leaves of the least speed
        let own = sa * (grows - 1.0) + (from[1] - to[1]).max(0.0);
        Flow { from, to, grows, foot: [from[0], lowest], apart: (APART - own).max(0.0) }
    }

    fn step(&self, p: [f32; 2]) -> [f32; 2] {
        let d = [p[0] - self.foot[0], p[1] - self.foot[1]];
        let away = self.apart / (d[0] * d[0] + d[1] * d[1]).sqrt().max(4.0);
        [0, 1].map(|k| self.to[k] - self.from[k] + (p[k] - self.from[k]) * (self.grows - 1.0) + d[k] * away)
    }
}

/// Each piece of `a` with the one of `b` it becomes, the nearest pairs first; the way it is expected
/// to go for the others.
fn pairs(a: &[Piece], b: &[Piece], flow: &Flow) -> Vec<(usize, usize)> {
    let mut all = Vec::new();
    for (i, p) in a.iter().enumerate() {
        let v = flow.step(p.at);
        for (j, q) in b.iter().enumerate() {
            let d = ((q.at[0] - p.at[0] - v[0]).powi(2) + (q.at[1] - p.at[1] - v[1]).powi(2)).sqrt();
            let size = (p.px.len() as f32 / q.px.len() as f32).ln().abs();
            if d <= REACH {
                all.push((d + 2.0 * size, i, j));
            }
        }
    }
    all.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    let (mut ta, mut tb, mut out) = (vec![false; a.len()], vec![false; b.len()], Vec::new());
    for (_, i, j) in all {
        if !ta[i] && !tb[j] {
            (ta[i], tb[j]) = (true, true);
            out.push((i, j));
        }
    }
    out
}

/// A piece drawn into `out` at `at` (texels of the game's picture).
fn put(out: &mut Picture, piece: &Piece, at: [f32; 2], weight: f32) {
    if weight <= 0.0 {
        return;
    }
    let f = FINER as f32;
    for (d, c) in &piece.px {
        let (x, y) = (((at[0] + d[0] - 0.5) * f).round() as i64, ((at[1] + d[1] - 0.5) * f).round() as i64);
        for k in 0..FINER * FINER {
            let (x, y) = (x + (k % FINER) as i64, y + (k / FINER) as i64);
            if x >= 0 && y >= 0 && x < out.w as i64 && y < out.h as i64 {
                let o = &mut out.px[y as usize * out.w + x as usize];
                *o = [0, 1, 2, 3].map(|i| o[i] + c[i] * weight);
            }
        }
    }
}

/// Bits of the pictures `film` at the place `c` of it (0: the first's, 1: the second's, ...).
struct Bits {
    pieces: Vec<Vec<Piece>>,
    flows: Vec<Flow>,
    pairs: Vec<Vec<(usize, usize)>>,
}

impl Bits {
    fn new(film: &[Picture]) -> Bits {
        let pieces: Vec<_> = film.iter().map(pieces).collect();
        let flows: Vec<_> = film.windows(2).map(|f| Flow::between(&f[0], &f[1])).collect();
        let pairs = flows.iter().enumerate().map(|(k, f)| pairs(&pieces[k], &pieces[k + 1], f)).collect();
        Bits { pieces, flows, pairs }
    }

    fn at(&self, out: &mut Picture, c: f32) {
        let n = self.pieces.len();
        let k = (c.floor().max(0.0) as usize).min(n - 2);
        let u = c - k as f32;
        let (a, b, flow) = (&self.pieces[k], &self.pieces[k + 1], &self.flows[k]);
        let w = u.clamp(0.0, 1.0);
        let (mut ta, mut tb) = (vec![false; a.len()], vec![false; b.len()]);
        for &(i, j) in &self.pairs[k] {
            (ta[i], tb[j]) = (true, true);
            let (p, q) = (&a[i], &b[j]);
            let at = [0, 1].map(|x| p.at[x] + (q.at[x] - p.at[x]) * u);
            // (its shape changes on the way, quickly: two blades of grass at once are a cross)
            let s = ((w - 0.3) / 0.4).clamp(0.0, 1.0);
            put(out, p, at, 1.0 - s);
            put(out, q, at, s);
        }
        for (p, _) in a.iter().zip(&ta).filter(|x| !x.1) {
            let v = flow.step(p.at);
            put(out, p, [p.at[0] + v[0] * u, p.at[1] + v[1] * u], 1.0 - w);
        }
        for (q, _) in b.iter().zip(&tb).filter(|x| !x.1) {
            let v = flow.step(q.at);
            put(out, q, [q.at[0] + v[0] * (u - 1.0), q.at[1] + v[1] * (u - 1.0)], w);
        }
    }
}

/// A cloud of the pictures `film` at the place `c` of it.
struct Cloud<'a> {
    film: &'a [Picture],
    extents: Vec<([f32; 2], f32)>,
}

impl Cloud<'_> {
    fn at(&self, out: &mut Picture, c: f32) {
        let n = self.film.len();
        let k = (c.floor().max(0.0) as usize).min(n - 2);
        let u = c - k as f32;
        let ((ca, sa), (cb, sb)) = (self.extents[k], self.extents[k + 1]);
        let w = u.clamp(0.0, 1.0);
        let again = sb < sa * 0.8;
        // the film starts again: the large one goes on as before, slowly, the small one comes as
        // a first one does
        let slow = |g: f32| 1.0 + (g - 1.0) * 0.25;
        let before = if k > 0 { self.extents[k].1 / self.extents[k - 1].1 } else { 1.0 };
        let after = if k + 2 < n { self.extents[k + 2].1 / sb } else { 1.0 };
        let (at_a, size_a, at_b, size_b) = if again {
            (ca, slow(before.max(1.0)).powf(u), cb, after.max(1.0).powf((u - 1.0) * 0.5))
        } else {
            let at = [0, 1].map(|i| ca[i] + (cb[i] - ca[i]) * u.min(1.0));
            let g = if u > 1.0 { slow(sb / sa).powf(u - 1.0) * sb / sa } else { (sb / sa).powf(u) };
            (at, g, at, g * sa / sb)
        };
        for y in 0..out.h {
            for x in 0..out.w {
                let p = [(x as f32 + 0.5) / FINER as f32, (y as f32 + 0.5) / FINER as f32];
                let take = |i: usize, c: [f32; 2], to: [f32; 2], s: f32| self.film[i].at(c[0] + (p[0] - to[0]) / s, c[1] + (p[1] - to[1]) / s);
                let (a, b) = (take(k, ca, at_a, size_a), take(k + 1, cb, at_b, size_b));
                // (grown to the card's edge it must not end there with a line)
                let edge = (p[0].min(p[1]).min(out.w as f32 / FINER as f32 - p[0]).min(out.h as f32 / FINER as f32 - p[1]) / 3.0).clamp(0.0, 1.0);
                out.px[y * out.w + x] = [0, 1, 2, 3].map(|i| (a[i] * (1.0 - w) + b[i] * w) * edge);
            }
        }
    }
}

/// A cloud is one piece in every picture, and large in one at least (it starts small); bits are many.
fn is_cloud(film: &[Picture]) -> bool {
    let texels = |p: &Picture| p.px.iter().filter(|c| c[3] > 0.0).count();
    film.iter().all(|p| one_piece(p) * 10 > texels(p) * 9) && film.iter().any(|p| texels(p) > p.w * p.h / 12)
}

/// The film of the game's pictures `film` with those between.
fn film(film: &[Picture]) -> Vec<Picture> {
    let (n, w, h) = (film.len(), film[0].w, film[0].h);
    let extents: Option<Vec<_>> = film.iter().map(Picture::extent).collect();
    let cloud = extents.filter(|_| is_cloud(film)).map(|extents| Cloud { film, extents });
    let bits = if cloud.is_none() { Some(Bits::new(film)) } else { None };
    let picture = |i: usize| {
        let mut out = Picture::new(w * FINER, h * FINER);
        let life = (i as f32 + 0.5) / BETWEEN as f32;
        match (&cloud, &bits) {
            (Some(c), _) => c.at(&mut out, life - 0.5),
            (_, Some(b)) => b.at(&mut out, life - 0.5),
            _ => {}
        }
        let thin = 1.0 - (1.0 - LEFT) * (life - (n as f32 - 1.0)).clamp(0.0, 1.0);
        for c in &mut out.px {
            *c = c.map(|v| v * thin);
        }
        out
    };
    // (a race waits for it: on several processors)
    std::thread::scope(|s| {
        let picture = &picture;
        let each: Vec<_> = (0..n).map(|k| s.spawn(move || (k * BETWEEN..(k + 1) * BETWEEN).map(picture).collect::<Vec<_>>())).collect();
        each.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// The texels of the largest piece that touches itself.
fn one_piece(p: &Picture) -> usize {
    let mut seen = vec![false; p.px.len()];
    let mut most = 0;
    for start in 0..p.px.len() {
        if seen[start] || p.px[start][3] <= 0.0 {
            continue;
        }
        seen[start] = true;
        let (mut todo, mut count) = (vec![start], 0);
        while let Some(i) = todo.pop() {
            count += 1;
            let (x, y) = (i % p.w, i / p.w);
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < p.w && ny < p.h && !seen[ny * p.w + nx] && p.px[ny * p.w + nx][3] > 0.0 {
                    seen[ny * p.w + nx] = true;
                    todo.push(ny * p.w + nx);
                }
            }
        }
        most = most.max(count);
    }
    most
}

/// [`film`]'s textures; with the track editor kept for the next time (each change of the track builds
/// the scene again, and that must stay quick).
fn film_textures(pictures: &[Picture]) -> Vec<TextureData> {
    type Kept = Vec<(Vec<Picture>, Vec<TextureData>)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Vec::new());
    let make = || film(pictures).iter().map(Picture::texture).collect::<Vec<_>>();
    if !crate::trackedit::enabled() {
        return make();
    }
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == pictures) {
        return k.1.clone();
    }
    let made = make();
    // (a race has at most about ten)
    if kept.len() >= 16 {
        kept.remove(0);
    }
    kept.push((pictures.to_vec(), made.clone()));
    made
}

/// Gives the materials of `meshes` (the puffs' cards) the films with the pictures between; the
/// number of films made.
pub fn smooth(scene: &mut SceneData, meshes: &[u32]) -> usize {
    let mut films: HashMap<Vec<u32>, Option<TexAnim>> = HashMap::new();
    let mut materials: Vec<u32> = meshes.iter().filter_map(|&m| scene.meshes.get(m as usize)).flat_map(|m| m.ranges.iter().map(|r| r.material)).collect();
    materials.sort_unstable();
    materials.dedup();
    for m in materials {
        let mat = &scene.materials[m as usize];
        let Some(a) = mat.anim.filter(|a| a.source == AnimSource::Phase && a.count >= 2) else { continue };
        if mat.transparency != Transparency::Blended(Blend::ALPHA) {
            continue;
        }
        let list: Vec<u32> = scene.texture_frames[a.first as usize..(a.first + a.count) as usize].to_vec();
        let new = *films.entry(list.clone()).or_insert_with(|| {
            let pictures: Vec<Picture> = list.iter().map(|&t| scene.textures.get(t as usize).and_then(Picture::of)).collect::<Option<_>>()?;
            if pictures.iter().any(|p| (p.w, p.h) != (pictures[0].w, pictures[0].h) || p.w * p.h > 256 * 256) {
                return None;
            }
            let first = scene.texture_frames.len() as u32;
            for t in film_textures(&pictures) {
                scene.texture_frames.push(scene.textures.len() as u32);
                scene.textures.push(t);
            }
            Some(TexAnim { first, count: (pictures.len() * BETWEEN) as u32, source: a.source })
        });
        if let Some(new) = new {
            let mat = &mut scene.materials[m as usize];
            mat.anim = Some(new);
            mat.texture = Some(scene.texture_frames[new.first as usize]);
        }
    }
    films.values().flatten().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 64;

    fn blob(p: &mut Picture, x: i32, y: i32, r: i32) {
        for (dx, dy) in (-r..=r).flat_map(|a| (-r..=r).map(move |b| (a, b))) {
            if dx * dx + dy * dy <= r * r {
                p.px[(y + dy) as usize * W + (x + dx) as usize] = [0.4, 0.3, 0.2, 0.5];
            }
        }
    }

    fn alpha(p: &Picture) -> f32 {
        p.px.iter().map(|c| c[3]).sum::<f32>() * (W * W) as f32 / p.px.len() as f32
    }

    /// Two stones fly up and apart: each made picture moves them a little, none stands still or
    /// jumps, and in the middle of its time the game's own picture is there.
    #[test]
    fn stones_fly() {
        let places = [(28, 58, 36, 57), (22, 48, 43, 46), (17, 40, 50, 37)];
        let game: Vec<Picture> = places
            .iter()
            .map(|&(a, b, c, d)| {
                let mut p = Picture::new(W, W);
                blob(&mut p, a, b, 2);
                blob(&mut p, c, d, 1);
                p
            })
            .collect();
        let all = film(&game);
        assert_eq!(all.len(), 3 * BETWEEN);
        let left = |p: &Picture| {
            let half = Picture { px: p.px.iter().enumerate().map(|(i, c)| if i % p.w < W { *c } else { [0.0; 4] }).collect(), ..p.clone() };
            half.extent().unwrap().0
        };
        for (i, w) in all.windows(2).enumerate() {
            let (a, b) = (left(&w[0]), left(&w[1]));
            let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
            assert!((0.5..=3.5).contains(&d), "between {i} and the next: {d} fine texels");
        }
        // (6 pictures after the first of its twelve: half a picture off its middle)
        let p = left(&all[BETWEEN + BETWEEN / 2]);
        assert!((p[0] / 2.0 - 22.5).abs() < 0.8 && (p[1] / 2.0 - 48.5).abs() < 0.8, "{p:?}");
        // whole all the way, thin at the end
        assert!((alpha(&all[BETWEEN]) - alpha(&game[0])).abs() < 0.5);
        assert!(alpha(&all[3 * BETWEEN - 1]) < 0.4 * alpha(&game[2]));
    }

    /// A cloud that grows, twice: it gets larger from picture to picture, and where the film starts
    /// again there is always a cloud and no sudden change.
    #[test]
    fn a_cloud_grows() {
        let game: Vec<Picture> = [10, 16, 24, 10, 16, 24]
            .iter()
            .map(|&r| {
                let mut p = Picture::new(W, W);
                blob(&mut p, 32, 60 - r, r);
                p
            })
            .collect();
        assert!(is_cloud(&game));
        let all = film(&game);
        let size = |p: &Picture| p.extent().unwrap().1;
        for i in 0..2 * BETWEEN {
            assert!(size(&all[i + 1]) > size(&all[i]), "picture {i}");
        }
        for (i, w) in all.windows(2).enumerate() {
            let change: f32 = w[0].px.iter().zip(&w[1].px).map(|(a, b)| (a[3] - b[3]).abs()).sum::<f32>() / (FINER * FINER) as f32;
            assert!(change > 0.0 && change < 0.15 * alpha(&game[2]), "between {i} and the next: {change}");
        }
    }

    #[test]
    fn only_the_puffs_materials() {
        let tex = |r: i32| {
            let mut p = Picture::new(W, W);
            blob(&mut p, 32, 32, r);
            p.texture()
        };
        let anim = Some(TexAnim { first: 0, count: 2, source: AnimSource::Phase });
        let puff = sr_scene::Material { texture: Some(0), anim, transparency: Transparency::Blended(Blend::ALPHA), ..Default::default() };
        let mesh = |material| sr_scene::Mesh { ranges: vec![sr_scene::MeshRange { material, indices: 0..0 }], ..Default::default() };
        let mut s = SceneData {
            textures: vec![tex(3), tex(5)],
            texture_frames: vec![0, 1],
            materials: vec![puff.clone(), puff.clone(), puff],
            meshes: vec![mesh(0), mesh(1), mesh(2)],
            statics: Vec::new(),
        };
        // two cards with one film: made once
        assert_eq!(smooth(&mut s, &[0, 1]), 1);
        let a = s.materials[0].anim.unwrap();
        assert_eq!((a.first, a.count as usize), (2, 2 * BETWEEN));
        assert_eq!((s.materials[1].anim, s.materials[2].anim), (Some(a), anim));
        assert_eq!(s.textures.len(), 2 + 2 * BETWEEN);
        assert_eq!((s.textures[2].width, s.textures[2].pixels.len()), (128, 128 * 128 * 4));
    }

    /// The films of the game's own bits as sheets (`SR_TEST_DISC`, `SR_SHEETS` = a folder): one row
    /// for each of the game's pictures.
    #[test]
    #[ignore]
    fn sheets() {
        let (Ok(disc), Ok(to)) = (std::env::var("SR_TEST_DISC"), std::env::var("SR_SHEETS")) else { return };
        for track in 1..=7 {
            let Some(data) = ["GFX", "SR/GFX", "DATA/GFX"].iter().find_map(|d| std::fs::read(format!("{disc}/{d}/MAP{track}2.DAT")).ok()) else { continue };
            let game: Vec<Picture> = sr_track::bits::read(&data)
                .unwrap()
                .iter()
                .map(|f| Picture { w: W, h: W, px: f.iter().map(|&t| if t == 0 { [0.0; 4] } else { [(t & 15) as f32 / 15.0; 4] }).collect() })
                .collect();
            let all = film(&game);
            let (w, h) = (BETWEEN * 2 * W, game.len() * 2 * W);
            let mut out = format!("P5 {w} {h} 255\n").into_bytes();
            for y in 0..h {
                out.extend((0..w).map(|x| (all[y / (2 * W) * BETWEEN + x / (2 * W)].px[y % (2 * W) * 2 * W + x % (2 * W)][3] * 255.0) as u8));
            }
            std::fs::write(format!("{to}/bits{track}.pgm"), out).unwrap();
        }
    }
}
