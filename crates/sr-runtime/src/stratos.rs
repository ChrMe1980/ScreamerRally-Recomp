//! The Lancia Stratos (`cars/stratos/`), car number 5, the first of the extra cars
//! (`crate::extracars`, where everything is that puts it into the game): option
//! `gameplay.stratos`, off by default (docs/re/cars.md, "The Stratos").
//!
//! The game has a row of car parameters for number 5 (12e530: rear-wheel drive, 147.5 = 196
//! km/h) and engine samples (5, 1Eh), both left over from Screamer 2.

use crate::extracars::{Car, Files};

pub static CAR: Car = Car {
    name: "Stratos",
    day: Files {
        hic: include_bytes!("../../../cars/stratos/game/day/AUTO6.HIC"),
        mlb: include_bytes!("../../../cars/stratos/game/day/AUTO6.MLB"),
        model: include_bytes!("../../../cars/stratos/game/day/AUTO6.3DX"),
    },
    night: Files {
        hic: include_bytes!("../../../cars/stratos/game/night/AUTO6.HIC"),
        mlb: include_bytes!("../../../cars/stratos/game/night/AUTO6.MLB"),
        model: include_bytes!("../../../cars/stratos/game/night/AUTO6.3DX"),
    },
    menu_sprites: include_bytes!("../../../cars/stratos/game/menu.spr"),
    race_sprites: include_bytes!("../../../cars/stratos/game/game.spr"),
    // behind the Shield, in the middle
    garage: [-521, 8, 3400],
    parameters: None,
};
