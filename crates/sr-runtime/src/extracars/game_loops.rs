//! The original program's own loops over the cars, run one by one with the extra cars
//! installed: short pieces of its code between two addresses, no game, no window. Its
//! routines that load, draw or print are replaced by a recorder, so what they are called with
//! can be looked at.

use std::path::Path;

use super::*;
use crate::bench::{Bench, GARAGE_PLATE, LIST_PLATE, PRINT, RELEASE, SCENE_ENTRY, SECTION, SHOW, SPRITE};
use crate::guest::{self, EntryRegs};
use crate::vfs::INSTALL_DIR;

/// Every routine replaced, and the bytes of arguments it takes off the stack.
const ROUTINES: &[(u32, u16)] = &[
    (SPRITE, 4),
    (LIST_PLATE, 0),
    (GARAGE_PLATE, 0),
    (SHOW, 0),
    (SCENE_ENTRY, 0),
    (RELEASE, 0),
    (PRINT, 0),
    (SECTION, 8),
    // what the loops call besides: scene, archives, sets, sounds
    (0x20bcc, 0),
    (0x20cfc, 0),
    (0x20c40, 0),
    (0x202d8, 0),
    (0x3bc24, 0),
    (0x3bef4, 0),
    (0x5340e, 0),
    (0x53b90, 0),
    (0x53fda, 0),
];
/// Where a run may end.
const STOPS: &[u32] = &[
    0x36ea5, 0x379e9, 0x4356d, 0x4381a, 0x43b5e, 0x43c71, 0x440cd, 0x46fab, 0x472dd, 0x473c9, 0x4748a, 0x47609, 0x4772d, 0x478e8, 0x493d2, 0x4956a, 0x4ab2b, 0x4acbe, 0x4b202, 0x4b28c, 0x4b688, 0x4cf80,
    0x4d73f, 0x4d88a, 0x4dd6a,
];

/// The extra cars installed, then the recorder and the stops.
fn bench(disc: &Path, c_root: &Path, on: On) -> Bench {
    Bench::new(disc, c_root, ROUTINES, STOPS, |m| {
        install(m, on).unwrap();
        assert_eq!(m.extracars.on, on);
    })
}

const CARS_TABLE: u32 = 0x143a0c;
const TRACK_MODELS: u32 = 0x143a84;

/// Loading and releasing, the list, the keys, the turntable, the plates and the garage.
fn menus(b: &Bench, on: On) {
    let n = count(on);
    let digits: Vec<u32> = (0..n).map(|c| 0x31 + c).collect();
    let cars: Vec<u32> = (0..n).map(|c| b.at(CARS_TABLE) + 8 * c).collect();
    let shadows: Vec<u32> = (0..n).map(|c| b.at(TRACK_MODELS) - 8 * (n - c)).collect();
    let none = EntryRegs::default();

    let r = b.run(0x4ac55, none, &[]);
    assert_eq!((r.of(PRINT, |c| c.stack3), r.of(SCENE_ENTRY, |c| c.ebx)), (digits.clone(), cars.clone()));
    assert_eq!((r.stop, r.esp[1]), (0x4acbe, r.esp[0]));
    let r = b.run(0x4aadd, none, &[]);
    assert_eq!((r.stop, r.of(SCENE_ENTRY, |c| c.ebx)), (0x4ab2b, shadows.clone()));
    let r = b.run(0x4b1cd, none, &[]);
    assert_eq!((r.stop, r.of(RELEASE, |c| c.edx)), (0x4b202, shadows));
    let r = b.run(0x4b231, none, &[]);
    assert_eq!((r.stop, r.of(RELEASE, |c| c.edx), r.of(PRINT, |c| c.stack3)[1..].to_vec()), (0x4b28c, cars, digits));

    // the scene: cars at entries 16.., shadows at 30.., an instance each
    let instances = mem::alloc_guest(0x4000).unwrap();
    (0..60).for_each(|e| b.wr(0x12f860 + 0x1c * e + 0xc, instances + 0x100 * e));
    (0..7).for_each(|c| b.wr(CARS_TABLE + 8 * c, 0));
    for c in 0..n {
        b.wr(CARS_TABLE + 8 * c, 16 + c);
        b.wr(TRACK_MODELS - 8 * (n - c), 30 + c);
    }
    let field = |entry: u32, offset: u32| unsafe { mem::rd32(instances + 0x100 * entry + offset) };
    let shown = |entry: u32| field(entry, 8) != 0x2710;
    // the places as P_1.MCM gives them
    for (c, place) in [[-1835, 8, 510], [795, 8, 510], [795, 8, 3310], [-1835, 8, 3310], [-521, 3, 1910i32]].iter().enumerate() {
        (0..3).for_each(|k| b.wr(GARAGE_PLACES + 0xc * c as u32 + 4 * k as u32, place[k] as u32));
    }
    if on != [false; 2] {
        assert_eq!((b.m.extracars.sprites, b.m.extracars.arrows), (tests::expected_sprites(on), if on == [true; 2] { 0x92 } else { 0x8e }));
    }
    let own = |c: u32| b.m.extracars.sprites(c);
    let plate = |c: u32| own(c).map_or(PLATES + c, |s| s.plate);
    let picture = |c: u32, grey: bool| own(c).map_or(if grey { 0x2f } else { 0x2a } + c, |s| if grey { s.grey } else { s.picture });

    for won in [false, true] {
        b.wr(PROFILE, 0);
        b.wr(BONUS_CAR, won as u32);
        let there: Vec<u32> = (0..7).filter(|&c| which(won, on)[c as usize]).collect();
        let rows: Vec<u32> = (0..7).filter(|&c| c == SHIELD || there.contains(&c)).collect();
        list_scrolls(b, on, &there, &rows, |c, grey| if c == SHIELD && !won { 0x34 } else { picture(c, grey) });
        for (i, &car) in there.iter().enumerate() {
            let (before, after) = (there[(i + there.len() - 1) % there.len()], there[(i + 1) % there.len()]);
            b.wr(PROFILE_CAR, car);
            // its count, then up and down
            let r = b.run(0x46e58, none, &[(0x17c, car), (0x170, 0)]);
            assert_eq!((r.stop, b.local(0x178)), (0x46fab, n));
            assert!((0..n).all(|c| !shown(16 + c)));
            b.run(0x473aa, none, &[(0x17c, car)]);
            assert_eq!(b.local(0x17c), if i == 0 { car } else { before }, "up from {car}, {on:?}, Shield {won}");
            b.run(0x4745d, none, &[(0x17c, car), (0x178, n), (0x168, n - 1)]);
            assert_eq!(b.local(0x17c), if i + 1 == there.len() { car } else { after }, "down from {car}, {on:?}, Shield {won}");
            // the turntable: the chosen one in the middle, and no other
            let r = b.run(0x47126, none, &[(0x17c, car), (0x178, n), (0x154, 0), (0x158, 0), (0x15c, 0)]);
            assert_eq!((r.stop, (0..n).filter(|c| shown(16 + c)).collect()), (0x472dd, vec![car]));
            // the plates
            assert_eq!(b.run(0x47788, none, &[(0x17c, car)]).of(LIST_PLATE, |c| c.ecx), [plate(car)]);
            assert_eq!(b.run(0x4409b, none, &[(0x144, 0)]).of(GARAGE_PLATE, |c| c.eax), [plate(car)]);
            // the garage: left and right
            b.run(0x43b26, none, &[(0x178, 0)]);
            assert_eq!(b.rd(PROFILE_CAR), before, "left of {car}, {on:?}, Shield {won}");
            b.wr(PROFILE_CAR, car);
            b.run(0x43c38, none, &[(0x178, 0)]);
            assert_eq!(b.rd(PROFILE_CAR), after, "right of {car}, {on:?}, Shield {won}");
            b.wr(PROFILE_CAR, car);
            // its cars and shadows placed, those that are there shown, the camera beside the
            // chosen one (900 to the side, 360 up)
            let r = b.run(0x43301, none, &[(0x15c, 0), (0x168, 0)]);
            let entries = r.of(SHOW, |c| c.ebx);
            let number = |table: u32, at: &u32| (at - b.at(table)) / 8;
            assert_eq!(r.stop, 0x4356d);
            assert_eq!(entries.iter().step_by(2).map(|e| number(CARS_TABLE, e)).collect::<Vec<_>>(), there);
            assert_eq!(entries.iter().skip(1).step_by(2).map(|e| number(TRACK_MODELS - 8 * n, e)).collect::<Vec<_>>(), there);
            let place = |c: u32| [0, 4, 8].map(|o| b.rd(GARAGE_PLACES + 0xc * c + o) as i32);
            let camera = [0, 4, 8].map(|o| b.rd(0x144fbc + o) as i32);
            assert_eq!([camera[0] - 900, camera[1] - 360, camera[2]], place(car));
            for c in 0..n {
                let at = |entry: u32| [8, 12, 16].map(|o| field(entry, o) as i32);
                assert_eq!((at(16 + c), at(30 + c)), (place(c), place(c)), "car {c}");
                assert_eq!(extra(c).map_or(place(c), |i| CARS[i].garage), place(c));
            }
            // the shadows follow
            let r = b.run(0x4370f, none, &[]);
            assert_eq!(r.stop, 0x4381a);
            assert!((0..n).all(|c| field(30 + c, 0xc) as i32 == place(c)[1] - 30));
        }
    }
}

/// The list drawn by the program's own loop: opened with each car, then with the keys from the
/// first car to the last and back, every frame.
fn list_scrolls(b: &Bench, on: On, there: &[u32], rows: &[u32], picture: impl Fn(u32, bool) -> u32) {
    let none = EntryRegs::default();
    b.wr(0x1455f0, 0);
    // a frame: (picture, left end, height) of all that is drawn; the chosen car blinks between its
    // two pictures
    let frame = |car: u32, blink: u32| {
        b.wr(0x50516, blink);
        let r = b.run(0x47685, none, &[(CHOSEN, car)]);
        assert_eq!((r.stop, r.esp[1]), (0x4772d, r.esp[0]));
        r.calls.iter().filter(|c| c.routine == SPRITE).map(|c| (c.ecx, c.edx, c.ebx as i32)).collect::<Vec<_>>()
    };
    // the list with row `first` at the top, `on_the_way` lines before it is there
    let expect = |car: u32, blink: u32, first: usize, on_the_way: i32| {
        let mut all = Vec::new();
        for (k, &c) in rows.iter().enumerate() {
            let y = 0x44 + 0x40 * (k as i32 - first as i32) + on_the_way;
            if 4 < y && y < 0x184 {
                all.push((picture(c, !(c == car && blink != 0)), 0x2c, y));
            }
        }
        let arrows = b.m.extracars.arrows;
        all.extend((first > 0).then_some((arrows, 95, 59)));
        all.extend((first + 5 < rows.len()).then_some((arrows + 1, 95, 390)));
        all
    };
    let row = |car: u32| rows.iter().position(|&c| c == car).unwrap();
    for &car in there {
        // (the menu opens: its count of the cars is where the list begins anew)
        b.run(0x46e58, none, &[(CHOSEN, car), (0x170, 0)]);
        for blink in [0, 0x20, 0] {
            assert_eq!(frame(car, blink), expect(car, blink, row(car).saturating_sub(4), 0), "{on:?}, car {car}");
        }
    }
    // a key when the list has come to rest, and after one frame and two, when it may still move
    for frames in [100, 1, 2] {
        let (n, mut car, mut first, mut way) = (count(on), there[0], 0, 0);
        b.run(0x46e58, none, &[(CHOSEN, car), (0x170, 0)]);
        frame(car, 0);
        for down in [true, false] {
            for key in 0..there.len() + 1 {
                if down {
                    b.run(0x4745d, none, &[(CHOSEN, car), (0x178, n), (0x168, n - 1)]);
                } else {
                    b.run(0x473aa, none, &[(CHOSEN, car)]);
                }
                car = b.local(CHOSEN);
                let old = first;
                first = first.clamp(row(car).saturating_sub(4), row(car));
                way += 0x40 * (first as i32 - old as i32);
                for k in 0..if key < there.len() { frames } else { 100 } {
                    let (rest, blink) = (way == 0, 0x20 * (k & 1));
                    way -= way.clamp(-0x10, 0x10);
                    assert_eq!(frame(car, blink), expect(car, blink, first, way), "{on:?}, car {car}, {way} to go");
                    if rest {
                        break;
                    }
                }
            }
            assert_eq!((car, first, way), if down { (*there.last().unwrap(), rows.len() - 5, 0) } else { (there[0], 0, 0) });
        }
    }
}

/// The parameters read, the race's cars, the small cars of results and records, the marker.
fn race(b: &Bench, on: On) {
    let none = EntryRegs::default();
    (0..20 * ROW as u32).for_each(|k| b.wr(PARAMETERS + 4 * k, 0x1000 + k));
    let r = b.run(0x36e6b, none, &[]);
    assert_eq!((r.of(SECTION, |c| c.ecx), r.esp[1]), (vec![b.at(PARAMETERS), b.at(0x13670c)], r.esp[0]));
    let written: Vec<u32> = (0..20 * ROW as u32).filter(|k| b.rd(PARAMETERS + 4 * k) != 0x1000 + k).map(|k| k / ROW as u32).collect();
    assert_eq!(written, if on[1] { vec![6; ROW] } else { vec![] });

    // a race's cars: where they are set up, and before that at the track loader's entry, where
    // the archives are looked through for the day and the night
    let (stratos, impreza) = (if on[0] { 5 } else { SHIELD }, if on[1] { 6 } else { SHIELD });
    let models = || (0..6).map(|n| b.rd(RACE_MODEL + RACE_RECORD * n)).collect::<Vec<_>>();
    let set = || [5, 6, 0, 4, 6, 5].into_iter().zip(0..).for_each(|(car, n)| b.wr(RACE_MODEL + RACE_RECORD * n, car));
    let expect = [stratos, impreza, 0, 4, impreza, stratos];
    set();
    assert_eq!((b.run(0x379e4, none, &[]).stop, models()), (0x379e9, expect.to_vec()));
    set();
    // China by day, six cars, the game in its folder
    (0..6).for_each(|n| b.wr(RACE_MODEL - 4 + RACE_RECORD * n, 0));
    [(0x1435c0, 0), (0x1435c4, 0), (0x1435bc, 6)].into_iter().for_each(|(at, v)| b.wr(at, v));
    unsafe { mem::slice_mut(b.at(0x1313bc), INSTALL_DIR.len() as u32 + 1) }.copy_from_slice(format!("{INSTALL_DIR}\0").as_bytes());
    let f = HookFrame { edi: 0, esi: 0, ebp: 0, esp_pushad: 0, ebx: 0, edx: 1, ecx: 0, eax: 0, eflags: 0, slot: 0 };
    crate::conditions::at_track_loader(crate::machine(), &f);
    assert_eq!(models(), expect, "{on:?}");
    // a race with each car: everything for the day and the night is there, also for the one that
    // stands in for a car that is switched off
    for car in 0..NUMBERS as u32 {
        (0..6).for_each(|n| b.wr(RACE_MODEL + RACE_RECORD * n, if n == 0 { car } else { n % 5 }));
        crate::conditions::at_track_loader(crate::machine(), &f);
        assert_eq!(crate::conditions::lacks(), [None, None], "{on:?}, car {car}");
    }

    // the small side views: (from, the cells of the car and of its team, own number or not)
    let zeros = mem::alloc_guest(0x1000).unwrap() + 0x800;
    let pages: [(&str, u32, u32, u32, bool); 6] = [
        ("race results", 0x4d714, 0x1435d0, 0x1435cc, false),
        ("final results", 0x4d862, 0x1454a8, 0x145490, false),
        ("records", 0x4cf55, 0x13dbec, 0x13dbb0, false),
        ("time attack records", 0x4dd3f, 0x13fde8, 0x13fdac, false),
        ("hall of fame", 0x493a4, 0x13bb1c, 0x13bae0, true),
        ("hall of fame, track", 0x4953c, 0x141d8c, 0x141d50, true),
    ];
    for car in 0..NUMBERS as u32 {
        let there = extra(car).is_none_or(|i| on[i]);
        for (page, from, number, team, menu) in pages {
            b.wr(team, 0);
            b.wr(number, car);
            // (the final results' piece begins after its push)
            let r = b.run(from, EntryRegs { ebp: zeros, ..none }, &[(0, 0)]);
            let first = if menu { MENU_MINI } else { RACE_MINI };
            let own = |s: Sprites| if menu { s.menu_mini } else { s.race_mini };
            let expect = match b.m.extracars.sprites(car) {
                Some(s) if there => own(s),
                Some(_) => first + SHIELD,
                None => first + car,
            };
            assert_eq!(r.of(SPRITE, |c| c.ecx), [expect], "{page}, car {car}, {on:?}");
        }
        if there && on != [false; 2] {
            b.wr(RACE_MODEL, car);
            let marker = b.m.extracars.sprites(car).map_or(car, |s| s.marker);
            assert_eq!(b.run(0x4b679, none, &[]).of(SPRITE, |c| c.ecx), [marker]);
        }
    }
}

/// A model drawn by the program's own code (the instance `825f8` -> `826ec`, with the camera set by
/// `82338`) and placed by the native renderer: each part at the same place, a wheel with the mark
/// 1.2 times lower in both, and the engine's inverse the inverse. (In a scratch copy with the
/// observer's two matrices exchanged, or without `Slot::round`, it fails.)
fn drawn_as_native(b: &Bench, model: &[u8], wheels: usize) {
    use crate::native::dynamics::{self, InstState};
    use crate::native::transforms::{Affine, world_to_view};
    let rd = |a: u32| unsafe { mem::rd32(a) };
    let wr = |a: u32, v: u32| unsafe { mem::wr32(a, v) };
    let room = mem::alloc_guest(0x10000).unwrap();
    let (inst, cam, table) = (room, room + 0x4000, room + 0x8000);
    let at = mem::alloc_guest(model.len() as u32).unwrap();
    unsafe { mem::slice_mut(at, model.len() as u32) }.copy_from_slice(model);
    // the selectors the program keeps for its data, and the table of models with this one
    let (ds, fs): (u16, u16);
    unsafe { core::arch::asm!("mov {0:x}, ds", "mov {1:x}, fs", out(reg) ds, out(reg) fs) };
    for (v, seg) in [(0x1472d8, ds), (0x147318, ds), (0x147300, ds), (0x147304, ds), (0x147308, fs)] {
        unsafe { mem::wr16(b.at(v), seg) };
    }
    b.wr(0x147390, table);
    b.wr(0x7bab4, 0);
    wr(table, at);
    let call = |link: u32, eax: u32| unsafe {
        let esp = b.stack + 0x40000;
        mem::wr32(esp, guest::exit_trampoline as *const () as usize as u32);
        core::arch::asm!("fninit");
        guest::enter(EntryRegs { esp, eip: b.at(link), eax, ..Default::default() });
        core::arch::asm!("fninit");
    };
    // as the native renderer reads it
    let mesh = crate::native::extract::PartMesh { model: 0, slot: 0, level: 0, mesh: 0 };
    let native = &dynamics::read_models(b.m, &[mesh])[&0];
    assert_eq!(native.slots.iter().filter(|s| s.round).count(), wheels);

    let mut seed = 0x1234_5678u32;
    let mut rnd = |lo: i32, hi: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        lo + (seed % (hi - lo + 1) as u32) as i32
    };
    for _ in 0..300 {
        let (pos, angles) = ([rnd(-90000, 90000), rnd(-3000, 3000), rnd(-90000, 90000)], [0; 3].map(|_: i32| rnd(0, 2047)));
        let turn = [rnd(0, 2047), rnd(0, 2047), rnd(0, 2047)];
        let eye = [pos[0] + rnd(-900, 900), pos[1] + rnd(-300, 300), pos[2] + rnd(-900, 900)];
        let wheel = [rnd(0, 2047), rnd(-150, 150), rnd(-40, 40)];
        (0..0x40).step_by(4).for_each(|o| wr(inst + o, 0));
        for k in 0..3 {
            let (o, i) = (4 * k as u32, k);
            wr(cam + o, turn[i] as u32);
            wr(cam + 0xc + o, eye[i] as u32);
            wr(inst + 8 + o, pos[i] as u32);
            wr(inst + 0x14 + o, angles[i] as u32);
        }
        let mut parts = Vec::new();
        for slot in 0..rd(at + 0x14) {
            let place = at + rd(at + rd(at + 0x18 + 4 * slot) + 0xc);
            let hub = [0x10, 0x14, 0x18].map(|o| rd(place + o));
            // (a wheel's hub is above the ground, the other parts have none)
            let own = if hub[1] != 0 { wheel } else { [0; 3] };
            for k in 0..3 {
                wr(inst + 0x48 + 0x20 * slot + 4 * k, own[k as usize] as u32 & 0x7ff);
                wr(inst + 0x54 + 0x20 * slot + 4 * k, hub[k as usize]);
            }
            parts.push((own.map(|v| v as f64), hub.map(|v| v as i32 as f64)));
        }
        b.wr(0xaa5b0, 0);
        call(0x82338, cam);
        b.wr(0x5af94, inst | 0x4000_0000);
        b.wr(0x5e190, 0);
        b.wr(0x798dc, b.at(0x5e190));
        call(0x825f8, 0);

        let float = |v: [i32; 3]| v.map(|v| v as f64);
        let s = InstState { addr: inst, model: 0, flags: 0, env: 0, pos: float(pos), angles: float(angles), anim: 0, parts, wheel: Vec::new(), acc: [0.0; 3], surface: None };
        let view = world_to_view(float(eye), float(turn));
        for (slot, sl) in native.slots.iter().enumerate() {
            let record = b.at(0x7bb9c) + 0x1f4 * slot as u32;
            let matrix = |o: u32| Affine::from_engine(&std::array::from_fn(|k| rd(record + o + 4 * k as u32) as i32));
            let (engine, inverse) = (matrix(0x118), matrix(0x148));
            let want = view.after(&dynamics::part_transform(&s, slot, sl.round, float(turn)));
            // the eye in the part's space, and back: the view's origin
            let origin = engine.apply(inverse.t);
            for i in 0..3 {
                for j in 0..3 {
                    assert!((engine.r[i][j] - want.r[i][j]).abs() < 0.002, "part {slot}: {:?} {:?}", engine.r, want.r);
                    let one: f64 = (0..3).map(|k| engine.r[i][k] * inverse.r[k][j]).sum();
                    assert!((one - (i == j) as i32 as f64).abs() < 0.004, "part {slot}: inverse {one}");
                }
                assert!((engine.t[i] - want.t[i]).abs() < 4.0, "part {slot}: {:?} {:?}", engine.t, want.t);
                assert!(origin[i].abs() < 6.0, "part {slot}: eye {origin:?}");
            }
        }
    }
}

/// Against the real game (`SR_TEST_DISC`, as `super::tests::with_the_disc`): everything
/// installed, and the program's loops do what they should for every combination of the options.
/// One test, because there is one `crate::machine`.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn loops_with_the_disc() {
    let disc = crate::bench::disc();
    // (an empty drive C: beside the test program)
    let c_root = std::env::current_exe().unwrap().with_file_name(format!("extracars-{}", std::process::id()));
    for on in [[false; 2], [true, false], [false, true], [true; 2]] {
        let b = bench(&disc, &c_root, on);
        if on != [false; 2] {
            menus(&b, on);
        }
        race(&b, on);
        for set in ["CARS102", "CARS112"] {
            let cars = b.m.vfs.read_all(&format!("{INSTALL_DIR}\\GFX\\{set}.DAT")).unwrap();
            let cars = dat::Archive::parse(&cars).unwrap();
            for n in (0..FIRST).chain((0..2).filter(|&i| on[i]).map(|i| FIRST + i as u32)) {
                let model = cars.read(cars.find(&format!("AUTO{}.3DX", n + 1)).unwrap()).unwrap();
                drawn_as_native(&b, &model, if n < FIRST { 0 } else { 8 });
            }
        }
        println!("{on:?}: as it should be");
    }

    let _one = crate::bench::alone();
    // an executable that differs in one byte: (where, wanted, what is there then)
    let guards = GUARDS.len();
    let (one, both) = (guards + OBSERVERS.len() + HOOKS.len(), guards + observers([true; 2]).count() + HOOKS.len());
    for (at, wanted, on, installed) in [
        (0, [true; 2], [true; 2], both),
        (0, [false; 2], [false; 2], guards),
        // in the Impreza's part: the Stratos alone
        (0x36e8a, [true; 2], [true, false], one),
        (0x36e8a, [true, false], [true, false], one),
        (0x36e8a, [false, true], [false; 2], guards),
        // in the part of both: neither
        (0x4ac5f, [true; 2], [false; 2], guards),
        (0x4ac5f, [true, false], [false; 2], guards),
        (0x47702, [true; 2], [false; 2], guards),
    ] {
        let m = crate::bench::machine(&disc, &c_root);
        if at != 0 {
            unsafe { mem::wr8(m.img.link(at), 0x99) };
        }
        install(m, wanted).unwrap();
        assert_eq!((m.extracars.on, m.hooks.list.len()), (on, installed), "{at:#x}, {wanted:?}");
        assert_eq!([4, 5, 6, 7].map(|n| exists(m, n)), [true, on[0], on[1], false]);
        // not even a byte of what does not fit
        assert_eq!(rd(m, 0x43811) >> 16 & 0xff, count(on), "{at:#x}, {wanted:?}");
    }
    // (nothing left for other tests)
    crate::vfs::set_extended_files([]);
    unsafe { crate::MACHINE = std::ptr::null_mut() };
    let _ = std::fs::remove_dir_all(&c_root);
}
