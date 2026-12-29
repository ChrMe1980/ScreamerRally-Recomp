//! Textures from the artist's RGBA to the game's: power-of-two sizes up to 256 (Glide's
//! limits, aspect at most 8:1), 8-bit indices into a 256-colour RGB565 palette per texture.
//! Colour-keyed (cut-out) textures keep index 0 for the holes, with a key colour no other
//! palette entry has (the 3dfx chroma key compares colours after the palette lookup).
//!
//! An animated texture (a waving flag) comes as a strip of equal frames, the first on top. Each
//! frame is a texture of its own to the game, so size and aspect count per frame; one palette
//! serves them all (a material's record has one).

/// Largest texture side the game takes.
pub const MAX_SIDE: u32 = 256;
/// Glide's widest aspect ratio.
pub const MAX_ASPECT: u32 = 8;
/// Texels with alpha below this are holes in a cut-out texture.
pub const ALPHA_CUT: u8 = 128;
/// Most frames of an animated texture: each is one of the about 900 textures a track may have
/// (docs/re/track/gfx.md, "Slot limit").
pub const MAX_FRAMES: u32 = 64;

/// How a material takes its texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Form {
    /// As a cut-out.
    pub keyed: bool,
    /// Largest side (of a frame).
    pub max: u32,
    /// The picture is a strip of this many frames, 1..=[`MAX_FRAMES`] (1: a still one).
    pub frames: u32,
}

/// A texture in the game's form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Indexed {
    /// One frame's size.
    pub width: u32,
    pub height: u32,
    /// Frames of its animation (1: a still picture).
    pub frames: u32,
    /// Rows top to bottom, one frame after the other.
    pub indices: Vec<u8>,
    /// RGB565; entry 0 is the key colour when `keyed`.
    pub palette: [u16; 256],
    pub keyed: bool,
}

impl Indexed {
    /// The indices of frame `k`.
    pub fn frame(&self, k: u32) -> &[u8] {
        let n = (self.width * self.height) as usize;
        &self.indices[n * k as usize..][..n]
    }
}

/// The game's size for a `w` x `h` picture: the largest powers of two not above it (and not
/// above `max`), then widened until the aspect is at most 8:1.
pub fn fit_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let max = max.clamp(1, MAX_SIDE).next_power_of_two().min(MAX_SIDE);
    let floor_pow2 = |v: u32| if v == 0 { 1 } else { 1u32 << (31 - v.leading_zeros()) };
    let (mut fw, mut fh) = (floor_pow2(w).min(max), floor_pow2(h).min(max));
    while fw > fh * MAX_ASPECT {
        fh *= 2;
    }
    while fh > fw * MAX_ASPECT {
        fw *= 2;
    }
    (fw, fh)
}

/// Area-average resampling of RGBA8 (colour weighted by alpha, so holes do not bleed their
/// colour into the edges). Works for any ratio, up or down.
pub fn resize(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if (sw, sh) == (dw, dh) {
        return src.to_vec();
    }
    // per axis: for each output index, the source spans and weights
    let spans = |s: u32, d: u32| -> Vec<Vec<(usize, f32)>> {
        let scale = s as f64 / d as f64;
        (0..d)
            .map(|i| {
                if scale <= 1.0 {
                    // enlarging: nearest source texel keeps the pixel look
                    let x = (((i as f64 + 0.5) * scale) as usize).min(s as usize - 1);
                    return vec![(x, 1.0)];
                }
                let (a, b) = (i as f64 * scale, (i + 1) as f64 * scale);
                let mut v = Vec::new();
                let mut x = a.floor();
                while x < b {
                    let w = (b.min(x + 1.0) - a.max(x)) as f32;
                    if w > 0.0 {
                        v.push(((x as usize).min(s as usize - 1), w));
                    }
                    x += 1.0;
                }
                v
            })
            .collect()
    };
    let (xs, ys) = (spans(sw, dw), spans(sh, dh));
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for (oy, yspan) in ys.iter().enumerate() {
        for (ox, xspan) in xs.iter().enumerate() {
            let mut acc = [0f32; 4];
            let mut wsum = 0f32;
            for &(sy, wy) in yspan {
                for &(sx, wx) in xspan {
                    let i = (sy * sw as usize + sx) * 4;
                    let w = wx * wy;
                    let a = src[i + 3] as f32 / 255.0;
                    for c in 0..3 {
                        acc[c] += src[i + c] as f32 * a * w;
                    }
                    acc[3] += a * w;
                    wsum += w;
                }
            }
            let o = (oy * dw as usize + ox) * 4;
            if acc[3] > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]).round().clamp(0.0, 255.0) as u8;
                }
            }
            out[o + 3] = (acc[3] / wsum * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

pub fn rgb888(c: u16) -> [u8; 3] {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    [(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8]
}

/// Quantise RGBA8 (`w` x `h`) to the game's indexed form. `keyed`: texels with alpha below
/// [`ALPHA_CUT`] become index 0 (the holes).
pub fn quantize(rgba: &[u8], w: u32, h: u32, keyed: bool) -> Indexed {
    let n = (w * h) as usize;
    // histogram of the opaque texels' RGB565 colours: the palette is RGB565 anyway
    let mut hist = vec![0u32; 65536];
    let mut texel565 = vec![0u16; n];
    let mut hole = vec![false; n];
    for i in 0..n {
        let p = &rgba[i * 4..i * 4 + 4];
        if keyed && p[3] < ALPHA_CUT {
            hole[i] = true;
            continue;
        }
        let c = rgb565(p[0], p[1], p[2]);
        texel565[i] = c;
        hist[c as usize] += 1;
    }
    let colours: Vec<(u16, u32)> = hist.iter().enumerate().filter(|&(_, &k)| k > 0).map(|(c, &k)| (c as u16, k)).collect();
    let slots = if keyed { 255 } else { 256 };
    let mut pal: Vec<u16> = if colours.len() <= slots { colours.iter().map(|&(c, _)| c).collect() } else { median_cut(&colours, slots) };
    if pal.is_empty() {
        pal.push(0);
    }
    // each used colour's nearest palette entry
    let mut map = vec![0u8; 65536];
    let off = keyed as usize;
    let near = Nearest::new(&pal);
    for &(c, _) in &colours {
        map[c as usize] = (near.find(c) + off) as u8;
    }
    let mut palette = [0u16; 256];
    for (i, &c) in pal.iter().enumerate() {
        palette[i + off] = c;
    }
    if keyed {
        palette[0] = key_colour(&pal);
    }
    let indices = (0..n).map(|i| if hole[i] { 0 } else { map[texel565[i] as usize] }).collect();
    Indexed { width: w, height: h, frames: 1, indices, palette, keyed }
}

/// A key colour no palette entry uses (magenta first, as the artists of the time did).
fn key_colour(pal: &[u16]) -> u16 {
    let used: std::collections::HashSet<u16> = pal.iter().copied().collect();
    [0xF81F, 0x07E0, 0x001F, 0xF800].into_iter().chain(0..=u16::MAX).find(|c| !used.contains(c)).unwrap()
}

fn lab(c: u16) -> [i32; 3] {
    let [r, g, b] = rgb888(c);
    // weights roughly matching perceived differences
    [r as i32 * 3, g as i32 * 4, b as i32 * 2]
}

fn dist(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| ((a[i] - b[i]) as i64).pow(2)).sum()
}

/// Nearest palette entry search: the palette sorted by its weighted green, scanned outwards
/// from the query's green until the green difference alone exceeds the best distance.
struct Nearest {
    /// (weighted colour, palette index), sorted by green.
    sorted: Vec<([i32; 3], usize)>,
}

impl Nearest {
    fn new(pal: &[u16]) -> Nearest {
        let mut sorted: Vec<([i32; 3], usize)> = pal.iter().enumerate().map(|(i, &c)| (lab(c), i)).collect();
        sorted.sort_by_key(|e| e.0[1]);
        Nearest { sorted }
    }

    fn find(&self, c: u16) -> usize {
        let p = lab(c);
        let start = self.sorted.partition_point(|e| e.0[1] < p[1]);
        let mut best = (i64::MAX, 0usize);
        let (mut lo, mut hi) = (start as isize - 1, start);
        loop {
            let mut moved = false;
            if hi < self.sorted.len() {
                let (q, i) = self.sorted[hi];
                let dg = (q[1] - p[1]) as i64;
                if dg * dg < best.0 {
                    let d = dist(p, q);
                    if d < best.0 || (d == best.0 && i < best.1) {
                        best = (d, i);
                    }
                    hi += 1;
                    moved = true;
                }
            }
            if lo >= 0 {
                let (q, i) = self.sorted[lo as usize];
                let dg = (q[1] - p[1]) as i64;
                if dg * dg < best.0 {
                    let d = dist(p, q);
                    if d < best.0 || (d == best.0 && i < best.1) {
                        best = (d, i);
                    }
                    lo -= 1;
                    moved = true;
                }
            }
            if !moved {
                return best.1;
            }
        }
    }
}

/// Median cut over the weighted colours, refined by a few k-means passes.
fn median_cut(colours: &[(u16, u32)], slots: usize) -> Vec<u16> {
    let pts: Vec<([i32; 3], u32)> = colours.iter().map(|&(c, k)| (lab(c), k)).collect();
    // each box with its best split (score, axis), computed once per box
    let stats = |b: &[usize]| -> (u64, usize) {
        if b.len() < 2 {
            return (0, 0);
        }
        let weight: u64 = b.iter().map(|&i| pts[i].1 as u64).sum();
        let sw = (weight as f64).sqrt() as u64;
        (0..3)
            .map(|axis| {
                let (lo, hi) = b.iter().fold((i32::MAX, i32::MIN), |(lo, hi), &i| (lo.min(pts[i].0[axis]), hi.max(pts[i].0[axis])));
                ((hi - lo) as u64 * sw, axis)
            })
            .max()
            .unwrap()
    };
    let all: Vec<usize> = (0..pts.len()).collect();
    let mut boxes: Vec<(Vec<usize>, (u64, usize))> = vec![(all.clone(), stats(&all))];
    while boxes.len() < slots {
        let Some((bi, _)) = boxes.iter().enumerate().filter(|(_, b)| b.0.len() >= 2).max_by_key(|(_, b)| b.1.0) else { break };
        let (mut b, (_, axis)) = std::mem::take(&mut boxes[bi]);
        b.sort_by_key(|&i| pts[i].0[axis]);
        let total: u64 = b.iter().map(|&i| pts[i].1 as u64).sum();
        let mut acc = 0u64;
        let mut cut = 1;
        for (k, &i) in b.iter().enumerate() {
            acc += pts[i].1 as u64;
            if acc * 2 >= total {
                cut = (k + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(cut);
        let (sb, sr) = (stats(&b), stats(&rest));
        boxes[bi] = (b, sb);
        boxes.push((rest, sr));
    }
    let boxes: Vec<Vec<usize>> = boxes.into_iter().map(|b| b.0).collect();
    let mean = |members: &[usize]| -> [f64; 3] {
        let mut s = [0f64; 3];
        let mut w = 0f64;
        for &i in members {
            let [r, g, b] = rgb888(colours[i].0);
            let k = colours[i].1 as f64;
            s[0] += r as f64 * k;
            s[1] += g as f64 * k;
            s[2] += b as f64 * k;
            w += k;
        }
        s.map(|v| v / w.max(1.0))
    };
    let to565 = |m: [f64; 3]| rgb565(m[0].round() as u8, m[1].round() as u8, m[2].round() as u8);
    let mut pal: Vec<u16> = boxes.iter().filter(|b| !b.is_empty()).map(|b| to565(mean(b))).collect();
    for _ in 0..3 {
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); pal.len()];
        let near = Nearest::new(&pal);
        for (i, &(c, _)) in colours.iter().enumerate() {
            groups[near.find(c)].push(i);
        }
        for (p, g) in pal.iter_mut().zip(&groups) {
            if !g.is_empty() {
                *p = to565(mean(g));
            }
        }
    }
    pal.sort_unstable();
    pal.dedup();
    pal
}

/// Fit and quantise a scene texture for the game. The frames of a strip are resized each by itself
/// (none bleeds into the next one) and quantised together (one palette).
pub fn convert(rgba: &[u8], w: u32, h: u32, form: Form) -> Indexed {
    let Form { keyed, max, frames } = form;
    // (a height that is no multiple of the frames: each begins at the nearest row)
    let fh = (h / frames).max(1);
    let (gw, gh) = fit_size(w, fh, max);
    let row = w as usize * 4;
    let frame = |k: u32| resize(&rgba[(k * h / frames) as usize * row..][..fh as usize * row], w, fh, gw, gh);
    let px: Vec<u8> = (0..frames).flat_map(frame).collect();
    Indexed { height: gh, frames, ..quantize(&px, gw, gh * frames, keyed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(fit_size(1024, 512, 256), (256, 256));
        assert_eq!(fit_size(300, 200, 256), (256, 128));
        assert_eq!(fit_size(64, 64, 256), (64, 64));
        assert_eq!(fit_size(1000, 10, 256), (256, 32));
        assert_eq!(fit_size(17, 1, 256), (16, 2));
        assert_eq!(fit_size(512, 512, 128), (128, 128));
    }

    #[test]
    fn resize_average_and_holes() {
        // 2x2 -> 1x1: two opaque reds, two holes: the colour stays red, alpha halves
        let src = [255, 0, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255];
        let out = resize(&src, 2, 2, 1, 1);
        assert_eq!(&out[..3], &[255, 0, 0]);
        assert_eq!(out[3], 128);
        // enlarging keeps texels sharp
        let up = resize(&[10, 20, 30, 255], 1, 1, 2, 2);
        assert_eq!(up, [10, 20, 30, 255].repeat(4));
    }

    #[test]
    fn exact_palette_when_few_colours() {
        let mut px = Vec::new();
        for i in 0..64u32 {
            px.extend_from_slice(&[(i * 4) as u8, 255 - (i * 4) as u8, 8, 255]);
        }
        let t = quantize(&px, 8, 8, false);
        for i in 0..64usize {
            let c = t.palette[t.indices[i] as usize];
            assert_eq!(c, rgb565(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]));
        }
    }

    #[test]
    fn keyed_holes_and_unique_key() {
        // magenta texels that are opaque must not become holes
        let mut px = vec![255, 0, 255, 255, 0, 0, 0, 0, 10, 10, 10, 255, 10, 10, 10, 10];
        px.extend_from_slice(&[200, 100, 50, 255].repeat(4));
        let t = quantize(&px, 4, 2, true);
        assert_eq!(t.indices[1], 0);
        assert_eq!(t.indices[3], 0);
        assert_ne!(t.indices[0], 0);
        assert_ne!(t.indices[2], 0);
        let key = t.palette[0];
        assert!((1..256).filter(|&i| t.indices.contains(&(i as u8))).all(|i| t.palette[i] != key));
    }

    #[test]
    fn a_strip_becomes_frames_of_one_palette() {
        let still = Form { keyed: true, max: 256, frames: 1 };
        // three frames of 20 x 10, each of its own colour with a hole at its top left corner
        let colours = [[200u8, 16, 16], [16, 200, 16], [16, 16, 200]];
        let frame = |c: [u8; 3]| (0..200).flat_map(move |i| [c[0], c[1], c[2], if i % 20 < 10 && i < 100 { 0 } else { 255 }]);
        let strip: Vec<u8> = colours.into_iter().flat_map(frame).collect();
        let t = convert(&strip, 20, 30, Form { frames: 3, ..still });
        assert_eq!((t.width, t.height, t.frames, t.indices.len()), (16, 8, 3, 16 * 8 * 3));
        for (k, c) in colours.into_iter().enumerate() {
            let f = t.frame(k as u32);
            assert_eq!((f[0], f[7], f[16 * 3 + 7]), (0, 0, 0), "the hole");
            // sharp edges: nothing of the frames above and below
            assert!((0..128).filter(|i| i % 16 > 7 || i / 16 > 4).all(|i| t.palette[f[i] as usize] == rgb565(c[0], c[1], c[2])), "frame {k}");
        }
        // the limits are each frame's: 10 of 128 x 64 stay as they are
        let t = convert(&[9, 9, 9, 255].repeat(128 * 640), 128, 640, Form { frames: 10, ..still });
        assert_eq!((t.width, t.height, t.frames), (128, 64, 10));
        // one frame: the picture as ever
        let px = resize(&strip, 20, 30, 16, 16);
        assert_eq!(convert(&strip, 20, 30, still), quantize(&px, 16, 16, true));
        // more frames than rows, or rows left over: as many frames as asked for all the same
        for (h, frames) in [(2, 5), (30, 7), (1, 64)] {
            assert_eq!(convert(&strip[..20 * h as usize * 4], 20, h, Form { frames, ..still }).indices.len() as u32, frames * 16 * fit_size(20, (h / frames).max(1), 256).1);
        }
    }

    #[test]
    fn many_colours_close() {
        // a smooth gradient of 4096 colours: every texel within a small error
        let (w, h) = (64u32, 64u32);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255]);
            }
        }
        let t = quantize(&px, w, h, false);
        let mut worst = 0;
        for i in 0..(w * h) as usize {
            let c = rgb888(t.palette[t.indices[i] as usize]);
            for k in 0..3 {
                worst = worst.max((c[k] as i32 - px[i * 4 + k] as i32).abs());
            }
        }
        assert!(worst <= 24, "worst channel error {worst}");
    }
}
