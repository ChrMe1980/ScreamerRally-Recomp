//! The signs over the cars ("1st" over the leader, the names in a network game), hung in the
//! native renderer's scene.
//!
//! The game draws them as the first pictures of its 2D drawing (`4e224`): it projects a point
//! [`UP`] units over the car (`4e050`), rounds it to the screen's pixels and blits the picture
//! there, once per simulation step, over whatever is in front of the car. On the native
//! renderer's frames each sign belongs to the scene instead:
//!
//! * it follows its car and the drawn camera in every frame shown, also those between two
//!   steps (`crate::interp`; the 2D drawing recorded with the step is repeated unchanged there,
//!   so the sign jumped along at 33 pictures a second), and at whole fractions of a pixel;
//! * what stands in front of it hides it (depth test at the car's distance);
//! * it is drawn over the whole width of a wide view, and stays over its car near the sides
//!   (as a part of the 2D picture it was moved to the edge with the speedometer).
//!
//! For that the game is made to blit the sign at the middle of its screen ([`begin`] puts the
//! projected point there: the point's place on the game's screen is [`Hang::shift`] away from
//! it), the blit is recorded by itself (`Glide::sign_begin` / `sign_end`), and the renderer
//! draws it moved and depth tested. Size and picture stay the game's. The Glide path keeps the
//! game's own signs.

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;
use crate::native::scene::Camera;

/// In `4e224`, after a car's point was projected and is in sight: the network game's signs and
/// the leader's. `[esp]`, `[esp + 4]` = the point (x, y) from the middle of the 320 x 200 grid,
/// `[esp + 1Ch]` = the car.
const NAME: u32 = 0x4e2bb;
const LEADER: u32 = 0x4e40d;
/// The next car (every way through the loop gets here).
const NEXT: u32 = 0x4e467;

/// How far over the car's origin the point is (`[121b66]`; the cars are about 300 high).
const UP: f64 = 500.0;
/// The sign is tested against the scene as if this much nearer than the car's origin (never
/// nearer than half the way): the car's own wing and aerial do not cut it.
const NEARER: f64 = 400.0;
/// Cars with a sign, at most.
pub const CARS: usize = 8;

/// Where a sign hangs in the frame drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hang {
    /// From the place it was blitted at to its place, in the game's 640 x 480 pixels.
    pub shift: [f32; 2],
    /// The view depth it is tested with.
    pub depth: f32,
}

/// The place of the sign of a car at `car` seen by `cam` (None: behind the eye).
pub fn hang(cam: &Camera, car: [f64; 3]) -> Option<Hang> {
    let view = |p: [f64; 3]| {
        let d = [0, 1, 2].map(|i| p[i] - cam.pos[i]);
        [0, 1, 2].map(|k| (0..3).map(|i| cam.rot[k * 3 + i] as f64 * d[i]).sum::<f64>())
    };
    let v = view([car[0], car[1] + UP, car[2]]);
    if v[2] < cam.proj.near.max(1.0) as f64 {
        return None;
    }
    let depth = v[2] - NEARER.min(v[2] / 2.0);
    Some(Hang { shift: [(cam.proj.scale[0] as f64 * v[0] / v[2]) as f32, (cam.proj.scale[1] as f64 * v[1] / v[2]) as f32], depth: depth as f32 })
}

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_observer("signs over the cars: name", NAME, begin)?;
    m.install_observer("signs over the cars: leader", LEADER, begin)?;
    m.install_observer("signs over the cars: next car", NEXT, |m, _f, tramp| {
        if let Some(g) = m.glide.as_mut() {
            g.sign_end();
        }
        HookResult::Resume(tramp)
    })
}

/// The game is about to draw a sign: from here to the next car its drawing is the sign's.
fn begin(m: &mut Machine, f: &mut HookFrame, tramp: u32) -> HookResult {
    let car = f.stack(7) as usize;
    let place = match (crate::native::frame::drawn_camera(m), crate::native::camera::car_instance(m, car)) {
        (Some(cam), Some(inst)) if car < CARS => {
            let at = [8, 0xc, 0x10].map(|o| unsafe { mem::rd32(inst + o) } as i32 as f64);
            hang(&cam, at)
        }
        _ => return HookResult::Resume(tramp),
    };
    let esp = f.guest_esp();
    for o in [0, 4] {
        unsafe { mem::wr32(esp + o, 0f32.to_bits()) };
    }
    if let Some(g) = m.glide.as_mut() {
        g.sign_begin(car, place);
    }
    HookResult::Resume(tramp)
}

/// An extra frame at `alpha` between the last two steps: the signs of the step's 2D drawing at
/// their cars, seen by the camera just drawn with.
pub fn between(m: &mut Machine, alpha: f32) {
    let Some(cam) = crate::native::frame::drawn_camera(m) else { return };
    for car in 0..CARS {
        let Some(inst) = crate::native::camera::car_instance(m, car) else { break };
        let Some(at) = m.interp.object_at(inst, alpha) else { continue };
        let place = hang(&cam, at);
        if let Some(g) = m.glide.as_mut() {
            // SR_SIGN_LOG (diagnostics): the signs drawn in this step, in every frame
            static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if g.has_sign(car) && *LOG.get_or_init(|| std::env::var_os("SR_SIGN_LOG").is_some()) {
                crate::info!("sign log {} alpha {alpha:.2} car {car} {place:?}", g.frames);
            }
            g.sign_place(car, place);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::frame::{GameCamera, ViewMap, camera};

    #[test]
    fn a_sign_is_where_the_game_projects_it() {
        // the game (4e050): x = 128 (v.x) / (128 - v.z) in the 320 x 200 grid from the camera's
        // position, that is 256 in the 640 x 400 one, rows drawn 1.2 as high
        for ext in [0.0, 106.67] {
            let cam = camera(&GameCamera { pos: [1000.0, 700.0, -300.0], angles: [0.0, 0.0, 0.0] }, &ViewMap::race_main(ext), 60000.0);
            let ahead = [0, 1, 2].map(|i| cam.rot[6 + i] as f64);
            let right = [0, 1, 2].map(|i| cam.rot[i] as f64);
            let at = |z: f64, x: f64| [0, 1, 2].map(|i| cam.pos[i] + z * ahead[i] + x * right[i]);
            // a car so far below the eye that its sign is at the eye's height
            let mut car = at(3000.0, 300.0);
            car[1] -= UP;
            let h = hang(&cam, car).unwrap();
            assert!((h.shift[0] - 25.6).abs() < 1e-3 && h.shift[1].abs() < 1e-3, "{h:?}");
            assert!((h.depth - 2600.0).abs() < 1e-2);
            // higher on the screen (rows go down) when the car is higher
            car[1] += 300.0;
            assert!((hang(&cam, car).unwrap().shift[1] + 30.72).abs() < 1e-3);
            assert!(hang(&cam, at(-500.0, 0.0)).is_none(), "behind the eye");
            let near = hang(&cam, at(400.0, 0.0)).unwrap();
            assert!((near.depth - 200.0).abs() < 1e-3);
        }
    }
}
