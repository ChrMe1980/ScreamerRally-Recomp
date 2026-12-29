//! The road's height under a wheel, calculated with room for large road polygons.
//!
//! The 1997 code (`4f958`, `docs/re/track/physics.md`, "Height and normal") works in 32 bits:
//! on a polygon where twice the area times the height span reaches 2^31 (10 m by 8 m with a
//! climb of 1 m) the product wraps, the wheel's ground jumps by a metre or more from one
//! spot to the next and the suspension throws the car into the air. The original tracks stay
//! below that (the largest is 1.6e9, on MAP1); a new track's road may have any polygons. The
//! same formula in 64 bits gives the same numbers wherever the old one was right.

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;

/// `imul eax, ecx; imul ebx, edx; add eax, ebx; neg eax; cdq; idiv esi`.
const DIVIDE: u32 = 0x4fb63;
const DIVIDE_BYTES: [u8; 13] = [0x0f, 0xaf, 0xc1, 0x0f, 0xaf, 0xda, 0x03, 0xc3, 0xf7, 0xd8, 0x99, 0xf7, 0xfe];

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_hook("road height in 64 bits", DIVIDE, &DIVIDE_BYTES, divide)
}

/// Height over the triangle's second corner at (dx, dz) from it, on the plane with the normal
/// (nx, ny, nz), rounded towards zero. `ny` is not 0 (the game tests it before).
fn over_corner(dx: i32, dz: i32, n: [i32; 3]) -> i32 {
    let sum = dx as i64 * n[0] as i64 + dz as i64 * n[2] as i64;
    (-sum / n[1] as i64) as i32
}

fn divide(m: &mut Machine, f: &mut HookFrame, _: u32) -> HookResult {
    f.eax = over_corner(f.eax as i32, f.ebx as i32, [f.ecx as i32, f.esi as i32, f.edx as i32]) as u32;
    HookResult::Resume(m.img.link(DIVIDE + DIVIDE_BYTES.len() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's own calculation.
    fn in_32_bits(dx: i32, dz: i32, n: [i32; 3]) -> i32 {
        dx.wrapping_mul(n[0]).wrapping_add(dz.wrapping_mul(n[2])).wrapping_neg().wrapping_div(n[1])
    }

    /// The normal as the game makes it, from the edges a = t0 - t1 and b = t0 - t2.
    fn normal(t: [[i32; 3]; 3]) -> [i32; 3] {
        let (a, b): ([i32; 3], [i32; 3]) = (std::array::from_fn(|k| t[0][k] - t[1][k]), std::array::from_fn(|k| t[0][k] - t[2][k]));
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    #[test]
    fn the_same_where_the_game_is_right_and_right_where_it_is_not() {
        // an original track's size, then the tunnel of Rally Japan (13 m by 13 m, up 2.3 m)
        for (side, rise, wraps) in [(1700, 120, false), (3900, 700, true)] {
            let t = [[0, 0, 0], [0, 0, side], [side, rise, 0]];
            let n = normal(t);
            let mut wrong = 0;
            for dx in (0..=side).step_by(97) {
                for dz in (0..=side - dx).step_by(89) {
                    let (from_x, from_z) = (dx - t[1][0], dz - t[1][2]);
                    let y = over_corner(from_x, from_z, n);
                    assert!((y as f64 - rise as f64 * dx as f64 / side as f64).abs() <= 1.0, "{dx} {dz}: {y}");
                    wrong += (in_32_bits(from_x, from_z, n) != y) as u32;
                }
            }
            assert_eq!(wrong > 0, wraps, "{side}: {wrong} heights differ from the 32-bit ones");
        }
    }
}
