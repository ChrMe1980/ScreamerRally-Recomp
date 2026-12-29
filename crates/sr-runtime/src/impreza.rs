//! The Subaru Impreza (`cars/impreza/`), car number 6, the second of the extra cars
//! (`crate::extracars`, where everything is that puts it into the game): option
//! `gameplay.impreza`, on by default (docs/re/cars.md, "In the game").
//!
//! The game has engine samples for number 6 (6, 1Fh), which no other car uses. Its row of car
//! parameters, left over from Screamer 2 too, is not used: [`PARAMETERS`] takes its place.

use crate::extracars::{Car, Files, ROW};

pub static CAR: Car = Car {
    name: "Impreza",
    day: Files {
        hic: include_bytes!("../../../cars/impreza/game/day/AUTO7.HIC"),
        mlb: include_bytes!("../../../cars/impreza/game/day/AUTO7.MLB"),
        model: include_bytes!("../../../cars/impreza/game/day/AUTO7.3DX"),
    },
    night: Files {
        hic: include_bytes!("../../../cars/impreza/game/night/AUTO7.HIC"),
        mlb: include_bytes!("../../../cars/impreza/game/night/AUTO7.MLB"),
        model: include_bytes!("../../../cars/impreza/game/night/AUTO7.3DX"),
    },
    menu_sprites: include_bytes!("../../../cars/impreza/game/menu.spr"),
    race_sprites: include_bytes!("../../../cars/impreza/game/game.spr"),
    // In front of the Shield, in the middle. The menu's camera goes round the car at 900 units:
    // the front wall is at z -705, and the Shield's own circle comes down to z 1010, where the
    // car's tail must not be. So z = (195 + 1010 - tail) / 2; the tail is 748 behind the
    // car's origin.
    garage: [-521, 8, 230],
    parameters: Some(PARAMETERS),
};

const fn f(v: f32) -> u32 {
    v.to_bits()
}

/// Its row of `CAR_PARAMS`: four-wheel drive, between the Motrail (135.5) and the Shield (146)
/// in speed. What the game's three four-wheel-drive cars have in common is the same here, so
/// the physics takes no way that they do not take.
const PARAMETERS: [u32; ROW] = [
    f(143.0),  // highest speed: x 1.3285 = 190 km/h, 118 mph (its plate)
    f(9000.0), // engine speed
    1,         // kind of gearbox (each race sets it)
    4,         // gears
    f(1.05),   // steering: 1.0 the first four cars, 1.1 the Shield
    f(1.1),    // acceleration: the Shield's (a race puts 1.0 there for every car: 253d7)
    f(0.9),    // grip: the Motrail's and the Shield's
    // the wheels' grip, front and rear, left and right
    f(1.0),
    f(0.96),
    f(1.0),
    f(0.96),
    // the wheels' share of the drive
    f(0.5),
    f(0.5),
    f(0.5),
    f(0.5),
    f(0.5),  // "drittizer"
    f(0.25), // brake
    // suspension: stiffness, height, travel
    40,
    30,
    30,
    // camera
    -10i32 as u32,
    550,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Between the Skendell / Motrail and the Shield, driven by all four wheels.
    #[test]
    fn parameters() {
        let v = |i: usize| f32::from_bits(PARAMETERS[i]);
        assert_eq!(((v(0) * 1.3285).round(), (v(0) * 1.3285 / 1.609344).round()), (190.0, 118.0));
        assert!((1.0..=1.1).contains(&v(4)) && v(6) == 0.9);
        assert_eq!([11, 12, 13, 14].map(v), [0.5; 4]);
        assert_eq!(PARAMETERS[2..4], [1, 4]);
        assert_eq!(PARAMETERS[17..].iter().map(|&n| n as i32).collect::<Vec<_>>(), [40, 30, 30, -10, 550]);
    }
}
