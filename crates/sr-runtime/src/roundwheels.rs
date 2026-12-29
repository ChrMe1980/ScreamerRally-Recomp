//! Wheels that are round on the screen (docs/re/cars.md, "Round wheels").
//!
//! The game draws every scene 1.2 times taller than it is (400 lines stretched to 480,
//! docs/re/native/transforms.md). A car's body can be built lower to make up for it. Its wheels
//! cannot: built lower they would be ellipses that turn, high at one moment and long at the next.
//! The wheels of the Stratos and the Impreza are built round, and their height is taken off here,
//! after their own turning and steering, in the car's space: `diag(1, 1 / 1.2, 1) · R` in the
//! place of the part's rotation R.
//!
//! Only parts with the mark [`MARK`] in their name's 16 bytes: the original files have zeros
//! there, so no car of the game's is touched (test `extracars::tests::with_the_disc`).
//!
//! The renderer of this version asks [`marked`] once per model (`native::dynamics`); the
//! original one gets its matrices changed where it has just made them ([`flatten_part`]).

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

/// How much taller than it is the game draws a scene.
pub const STRETCH: f64 = crate::native::transforms::Y_SCALE;

/// In a part's data: its name (16 bytes, the text ended by 0), and the mark in it.
const NAME: u32 = 0x68;
const MARK_AT: u32 = 8;
pub const MARK: &[u8] = b"round";

/// The part whose data are at `data` is a wheel to be drawn round.
pub fn marked(data: u32) -> bool {
    mem::readable(data, NAME + 16) && has_mark(unsafe { mem::slice(data + NAME, 16) })
}

fn has_mark(name: &[u8]) -> bool {
    name[MARK_AT as usize..].starts_with(MARK)
}

/// A part's own rotation (rows), with the height taken off if it is a wheel to be drawn `round`.
pub fn lowered(mut r: [[f64; 3]; 3], round: bool) -> [[f64; 3]; 3] {
    if round {
        r[1] = r[1].map(|v| v / STRETCH);
    }
    r
}

fn scale(v: &mut i32, k: f64) {
    *v = (*v as f64 * k).round() as i32;
}

/// The same for a part's matrix as the engine keeps it (`82d04`: nine numbers in 1/4000h, column
/// by column, then the place).
pub fn lower(m: &mut [i32; 12]) {
    for i in [1, 4, 7] {
        scale(&mut m[i], 1.0 / STRETCH);
    }
}

/// [`lower`], and what it does to the matrix's inverse, kept beside it.
pub fn flatten(m: &mut [i32; 12], inverse: &mut [i32; 12]) {
    lower(m);
    for i in [3, 4, 5] {
        scale(&mut inverse[i], STRETCH);
    }
    // the inverse's place, as 79360 makes it
    for i in 0..3 {
        let sum: i32 = (0..3).map(|k| (-m[9 + k]).wrapping_mul(inverse[i + 3 * k])).fold(0, i32::wrapping_add);
        inverse[9 + i] = sum >> 14;
    }
}

/// Observer at 8276c (`lea edi, [ebp + A0h]`): a part of an instance (a car) has its matrix (+28h)
/// and the inverse (+58h) in the part's draw record at ebp, nothing has been made of them yet.
/// The record's first dword is the part's level-0 data.
pub fn flatten_part(_m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    let record = f.ebp;
    // (the engine has just read these data itself)
    if has_mark(unsafe { mem::slice(mem::rd32(record) + NAME, 16) }) {
        let read = |at: u32| std::array::from_fn(|i| unsafe { mem::rd32(record + at + 4 * i as u32) } as i32);
        let (mut m, mut inverse) = (read(0x28), read(0x58));
        flatten(&mut m, &mut inverse);
        for (at, v) in [(0x28, m), (0x58, inverse)] {
            for (i, v) in v.into_iter().enumerate() {
                unsafe { mem::wr32(record + at + 4 * i as u32, v as u32) };
            }
        }
    }
    HookResult::Resume(tramp)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: f64 = 16384.0;

    /// Turned by `spin`, then steered by `steer`, at a place, as `82d04` leaves it.
    fn wheel(spin: f64, steer: f64) -> ([i32; 12], [i32; 12]) {
        let (s, c, t, d) = (spin.sin(), spin.cos(), steer.sin(), steer.cos());
        // rows: Ry(steer) · Rx(spin)
        let r = [[d, t * s, t * c], [0.0, c, -s], [-t, d * s, d * c]];
        let place = [-221.0, 91.0, -433.0];
        let (mut m, mut inverse) = ([0; 12], [0; 12]);
        for i in 0..3 {
            for j in 0..3 {
                m[i + 3 * j] = (r[i][j] * ONE).round() as i32;
                inverse[j + 3 * i] = m[i + 3 * j];
            }
            m[9 + i] = place[i] as i32;
        }
        for i in 0..3 {
            inverse[9 + i] = (-(0..3).map(|k| r[k][i] * place[k]).sum::<f64>()).floor() as i32;
        }
        (m, inverse)
    }

    fn apply(m: &[i32; 12], v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| (0..3).map(|k| m[i + 3 * k] as f64 / ONE * v[k]).sum::<f64>() + m[9 + i] as f64)
    }

    #[test]
    fn round_at_every_angle() {
        for k in 0..32 {
            for steer in [-0.5, 0.0, 0.3] {
                let (mut m, mut inverse) = wheel(k as f64 * 0.196, steer);
                let before = m;
                flatten(&mut m, &mut inverse);
                for a in 0..24 {
                    let (s, c) = (a as f64 * 0.2618).sin_cos();
                    let rim = [0.0, 109.0 * c, 109.0 * s];
                    let (p, q) = (apply(&m, rim), apply(&before, rim));
                    // the place across and along the car stays, the height over the hub is less
                    assert!((p[0] - q[0]).abs() < 0.05 && (p[2] - q[2]).abs() < 0.05);
                    assert!(((p[1] - 91.0) * STRETCH - (q[1] - 91.0)).abs() < 0.05);
                    // on the screen: a circle
                    let r = ((p[0] + 221.0).powi(2) + ((p[1] - 91.0) * STRETCH).powi(2) + (p[2] + 433.0).powi(2)).sqrt();
                    assert!((r - 109.0).abs() < 0.05, "{r}");
                    // and back (the engine looks from the part at the camera)
                    let back = apply(&inverse, p);
                    for i in 0..3 {
                        assert!((back[i] - rim[i]).abs() < 1.6, "{back:?} {rim:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_mark() {
        assert!(has_mark(b"fli\0\0\0\0\0round\0\0\0"));
        for name in [b"fli\0\0\0\0\0\0\0\0\0\0\0\0\0", b"round\0\0\0\0\0\0\0\0\0\0\0", b"asmokeround\0\0\0\0\0"] {
            assert!(!has_mark(name));
        }
    }
}
