use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sr_track::compile::Panorama;
use sr_track::link::{Kind, Message, read_message, write_message};
use sr_track::sun::Sun;
use sr_track::{pack, sample};

use super::*;
use crate::bench::{self, Bench};
use crate::guest::EntryRegs;
use crate::vfs::{INSTALL_DIR, Vfs};

/// A folder of the test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sr-trackedit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A template track with only what every build needs, no game's.
fn templates() -> Arc<Templates> {
    let text = "OSTACLES\r\nEND_LIST\r\nANIMATIONS\r\nEND_LIST\r\nTRACK_DATA\r\n*--- ROAD KINDS ---\r\nEND_LIST\r\n";
    let files = [("GFX\\MAP32.DAT", sr_disc::dat::build(&[("MISC.HIC", b"generic", false)])), ("DATA\\MAP3.DAT", sr_disc::dat::build(&[("MAP3DAT.DTR", text.as_bytes(), true)]))];
    Arc::new(Templates::new(crate::japan::TEMPLATE, files.into_iter().map(|(n, d)| (n.to_string(), d)).collect()))
}

/// The sample track with a house in the sun.
fn sunny(name: &str) -> Scene {
    let mut s = sample::ring();
    s.meta.set("name", name);
    s.meta.set("sun", "200,45,0.6");
    s.nodes.iter_mut().find(|n| n.name.contains("|house")).unwrap().props.set("shade", "1");
    s
}

/// The editor as it stands before anything happened, its files in `data`.
fn begin(data: &Path) {
    with(|s| *s = Shared::default());
    [&STARTED, &LOADING].iter().for_each(|f| f.store(false, Ordering::Relaxed));
    set_dir(data.to_path_buf());
    set_enabled(true);
    crate::vfs::set_memory_files([]);
}

/// And after the test: no editor.
fn end(data: &Path) {
    set_enabled(false);
    with(|s| *s = Shared::default());
    crate::vfs::set_memory_files([]);
    std::fs::remove_dir_all(data).unwrap();
}

/// Maya's end of the link.
struct Maya(TcpStream);

impl Maya {
    fn connect(server: &Server) -> Maya {
        let s = TcpStream::connect(server.addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        Maya(s)
    }

    fn send(&mut self, kind: Kind, payload: Vec<u8>) {
        write_message(&mut self.0, &Message { kind, payload }).unwrap();
    }

    fn hello(&mut self) -> Props {
        self.send(Kind::Hello, b"client=test\nprotocol=1".to_vec());
        read_message(&mut self.0).unwrap().as_props()
    }

    /// The next status (the log lines before it are passed over).
    fn status(&mut self) -> Props {
        loop {
            let m = read_message(&mut self.0).unwrap();
            if m.kind == Kind::Status {
                return m.as_props();
            }
        }
    }

    fn command(&mut self, text: &str) -> Props {
        self.send(Kind::Command, text.as_bytes().to_vec());
        self.status()
    }

    fn log_of(&mut self, command: &str) -> String {
        self.send(Kind::Command, command.as_bytes().to_vec());
        let m = read_message(&mut self.0).unwrap();
        assert_eq!(m.kind, Kind::Log);
        String::from_utf8(m.payload).unwrap()
    }

    /// Sends a scene; what became of it, once it was built or refused.
    fn scene(&mut self, scene: &Scene) -> Props {
        self.send(Kind::Scene, scene.to_bytes());
        assert_eq!(self.status().get("state"), Some("received"));
        assert_eq!(self.status().get("state"), Some("compiling"));
        let became = self.status();
        // (answered when the link is done with the scene: it waits for the game thread, and is
        // kept for the next start)
        self.hello();
        became
    }
}

fn is(p: &Props, state: &str, rev: &str) -> String {
    assert_eq!((p.get("state"), p.get("rev")), (Some(state), Some(rev)), "{p:?}");
    p.get("message").unwrap_or("").to_string()
}

/// The sun's table in a track's files.
fn sun_of(graphics: &[u8]) -> Sun {
    let a = sr_disc::dat::Archive::parse(graphics).unwrap();
    Sun::parse(&a.read(a.find("MAP8SUN.SR").unwrap()).unwrap()).unwrap()
}

#[test]
fn the_link_builds_puts_in_place_and_saves() {
    let _one = bench::alone();
    let data = folder("link");
    begin(&data);
    let game = data.join("tracks").join("rally_japan.srts");
    let vfs = Vfs::from_folder(data.clone(), data.join("c")).unwrap();
    let raced = || vfs.read_all("C:\\SR\\GFX\\MAP82.DAT").unwrap();

    // nothing kept yet: the sample track, in Japan's place
    let mut link = Link::new(Ok(templates()), Some(game.clone()));
    link.first_track();
    let ring = raced();
    let server = Server::start(0, link).unwrap();
    let mut maya = Maya::connect(&server);
    let hello = maya.hello();
    assert_eq!((hello.get("slot"), hello.get("save"), hello.get("textures")), (Some("8"), Some("1"), Some("")));

    // *Save to game* before Maya sent anything: the track that is there
    is(&maya.command("cmd=save"), "saved", "0");
    let saved = || std::fs::read(&game).unwrap();
    let first = saved();
    // a scene as it is packed, and with it the table of what is drawn
    let is_packed = |saved: &[u8], scene: &Scene| {
        let mut s = Scene::parse(saved).unwrap();
        let table = sr_track::sight::Sight::parse(&s.sight.take().expect("the table of what is drawn")).unwrap();
        assert!(!table.places.is_empty() && s.to_bytes() == pack::pack(scene).unwrap());
    };
    is_packed(&first, &sample::ring());

    // a scene: kept, built; in place once the game's menus run, not before
    let scene = sunny("Second");
    is(&maya.scene(&scene), "loading", "1");
    menu_frame();
    assert_eq!(raced(), ring);
    STARTED.store(true, Ordering::Relaxed);
    menu_frame();
    let ready = maya.status();
    assert!(is(&ready, "ready", "1").contains("pick Rally Japan"));
    let sunny_track = raced();
    assert_ne!(sunny_track, ring);
    assert_eq!(sr_track::sun::sun_text(&sun_of(&sunny_track).light, 0.6), "200,45,0.6");
    assert_eq!(maya.hello().get("textures").unwrap().split(',').count(), 6);
    let last = data.join("track-editor").join(LAST);
    assert_eq!(Scene::parse(&std::fs::read(&last).unwrap()).unwrap(), scene);

    // saved with the sun turned in the game; the scene sent and what is raced stay as they are
    std::fs::write(data.join("track-editor").join("light.txt"), "sun: 200,45,0.6 -> 220,50,0.6\nlight:  -> 1.0,2.0,0.50000,100,30,1.20\n").unwrap();
    assert!(is(&maya.command("cmd=save"), "saved", "1").contains("220,50"));
    let second = saved();
    let mut turned = scene.clone();
    turned.meta.set("sun", "220,50,0.6");
    turned.meta.set("light", "1.0,2.0,0.50000,100,30,1.20");
    is_packed(&second, &turned);
    let bak = || std::fs::read(data.join("tracks").join("rally_japan.srts.bak")).unwrap();
    assert_eq!(bak(), first);
    assert_eq!(raced(), sunny_track);
    // the saved scene makes that track, with its own sun
    let built = compile::build(&Scene::parse(&second).unwrap(), &mut Default::default(), &templates(), SLOT).unwrap();
    let sun = sun_of(&built.files.iter().find(|f| f.0 == "GFX\\MAP82.DAT").unwrap().1);
    assert_eq!((sr_track::sun::sun_text(&sun.light, sun.dark).as_str(), sun.keys.len()), ("220,50,0.6", 1));
    // saving twice keeps the older one
    assert!(is(&maya.command("cmd=save"), "saved", "1").contains("already"));
    assert_eq!((saved(), bak()), (second.clone(), first));
    assert!(!data.join("tracks").join("rally_japan.srts.tmp").exists());

    // a scene that cannot be built changes nothing; what is saved then is said
    let mut bad = scene.clone();
    bad.nodes.retain(|n| n.role != sr_track::scene::Role::Road);
    assert!(is(&maya.scene(&bad), "error", "2").contains("no road"));
    menu_frame();
    assert_eq!(raced(), sunny_track);
    assert!(is(&maya.command("cmd=save"), "saved", "1").contains("could not be built"));

    // the other commands
    assert!(maya.log_of("cmd=restart").contains("start line"));
    assert!(with(|s| s.restart));
    let out = data.join("export");
    assert!(maya.log_of(&format!("cmd=export\npath={}", out.display())).contains("revision 1, 2 files"));
    assert_eq!(std::fs::read(out.join("GFX").join("MAP82.DAT")).unwrap(), sunny_track);
    assert!(maya.log_of("cmd=dance").contains("unknown command"));

    // a replay: the build waits, Maya hears of it once, and it comes with the menus
    is(&maya.scene(&sunny("Third")), "loading", "3");
    hold();
    hold();
    assert!(is(&maya.status(), "loading", "3").contains("replay"));
    assert!(with(|s| s.pending.is_some()));
    menu_frame();
    is(&maya.status(), "ready", "3");
    server.stop();

    // the next start: the last scene, whose pictures Maya need not send again
    begin(&data);
    let mut link = Link::new(Ok(templates()), Some(game.clone()));
    link.first_track();
    assert_eq!((link.built.as_ref().unwrap().scene.meta.get("name"), link.textures.len()), (Some("Third"), 6));
    // without it, or if it cannot be read: the game's own Rally Japan
    std::fs::write(&last, b"SRTS").unwrap();
    let mut link = Link::new(Ok(templates()), Some(game));
    link.first_track();
    assert_eq!((link.built.as_ref().unwrap().scene.meta.get("sun"), link.textures.len()), (Some("220,50,0.6"), 0));
    end(&data);
}

#[test]
fn without_japan_maya_is_told() {
    let _one = bench::alone();
    let data = folder("without");
    begin(&data);
    let game = data.join("rally_japan.srts");
    let mut link = Link::new(Err(NO_JAPAN.into()), Some(game.clone()));
    link.first_track();
    assert!(with(|s| s.current.is_none()));
    let server = Server::start(0, link).unwrap();
    let mut maya = Maya::connect(&server);
    maya.hello();
    assert_eq!(is(&maya.scene(&sample::ring()), "error", "1"), NO_JAPAN);
    let answer = maya.command("cmd=save");
    assert_eq!(answer.get("state"), Some("error"));
    assert!(answer.get("message").unwrap().contains(NO_JAPAN));
    assert!(!game.exists());
    server.stop();
    end(&data);
}

#[test]
fn a_file_is_replaced_whole_or_not_at_all() {
    let dir = folder("replace");
    let file = dir.join("new").join("a.srts");
    let bak = dir.join("new").join("a.srts.bak");
    assert!(replace(&file, b"one").unwrap());
    assert!(!bak.exists());
    assert!(replace(&file, b"two").unwrap());
    assert!(!replace(&file, b"two").unwrap());
    assert_eq!((std::fs::read(&file).unwrap(), std::fs::read(&bak).unwrap()), (b"two".to_vec(), b"one".to_vec()));
    // no place for the older one: the file stays as it was
    std::fs::remove_file(&bak).unwrap();
    std::fs::create_dir(&bak).unwrap();
    assert!(replace(&file, b"three").is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"two");
    assert!(!dir.join("new").join("a.srts.tmp").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn another_track_is_told_apart() {
    let build = |s: &Scene| compile::build(s, &mut Default::default(), &templates(), SLOT).unwrap();
    let a = build(&sample::ring());
    assert_eq!(a.difference(&build(&sample::ring())), None);
    assert!(a.difference(&build(&sample::ring_variant(1))).unwrap().contains("MAP82.DAT"));
    let mut b = a.clone();
    b.dust[0].colour[0] ^= 1;
    assert!(a.difference(&b).unwrap().contains("dust"));
    let mut b = a.clone();
    b.panorama = Some(Panorama { width: 1, height: 1, pixels: Default::default() });
    assert!(a.difference(&b).unwrap().contains("sky"));
    let mut b = a.clone();
    b.files.pop();
    assert!(a.difference(&b).is_some());
}

/// The race's track, its condition, its car count and records (model, number).
const RACE_TRACK: u32 = 0x1435c0;
const CONDITION: u32 = 0x1435c4;
const CAR_COUNT: u32 = 0x1435bc;
const RACE_CARS: u32 = 0x1435cc;
const RACE_STATE: u32 = 0x13146c;
const CHINA: u32 = 2;
/// The track loader; where it goes on when it loads, and when a race starts again.
const LOADER: u32 = 0x37c00;
const LOADS: u32 = 0x37c1a;
const KEEPS: u32 = 0x382a7;
/// The ground search and the search for the nearest record, behind their first instructions.
const GROUND: [u32; 2] = [0x32a70, 0x32a75];
const RECORD: [u32; 2] = [0x33b6c, 0x33b71];

/// The original program with the sample track built into Japan's place, as `crate::japan` does it
/// with its own scene, and six cars set up.
fn bench_with_japan(c_root: &Path, stops: &[u32], install: impl FnOnce(&mut Machine)) -> (Bench, Build) {
    let mut build = None;
    let b = Bench::new(&bench::disc(), c_root, &[], stops, |m| {
        let templates = crate::japan::files::templates(&|name| m.vfs.read_all(&format!("{INSTALL_DIR}\\{name}"))).unwrap();
        let mut scene = sunny("In Japan");
        scene.meta.set("areas", "7:0,0,0");
        let mut b = compile::build(&scene, &mut Default::default(), &templates, SLOT).unwrap();
        // (the sample's sky is not a whole turn)
        b.panorama = Some(Panorama { width: 1, height: 1, pixels: [vec![1, 2, 3, 255], vec![4, 5, 6, 255]] });
        crate::extracars::install(m, [true; 2]).unwrap();
        crate::vfs::add_extended_files(b.files.iter().map(|(n, d)| (n.clone(), Arc::from(d.as_slice()))));
        crate::japan::set_ready(&b);
        m.japan.on = true;
        crate::lod::install(m).unwrap();
        install(m);
        build = Some(b);
    });
    unsafe { mem::slice_mut(b.at(0x1313bc), INSTALL_DIR.len() as u32 + 1) }.copy_from_slice(format!("{INSTALL_DIR}\0").as_bytes());
    b.wr(CAR_COUNT, 6);
    // six different ones, the Impreza among them (the Stratos has no night of its own:
    // `crate::extracars::as_it_was`)
    for (n, car) in [6, 0, 1, 2, 3, 4].into_iter().enumerate() {
        b.wr(RACE_CARS + 0x2c * n as u32, 0);
        b.wr(RACE_CARS + 0x2c * n as u32 + 4, car);
    }
    (b, build.unwrap())
}

/// A race on `track` loads, or starts again without loading.
fn race_on(b: &Bench, track: u32, load: bool) {
    b.wr(RACE_TRACK, track);
    let r = b.run(LOADER, EntryRegs { edx: load as u32, ..Default::default() }, &[]);
    assert_eq!(r.stop, if load { LOADS } else { KEEPS });
}

/// What the original tracks have no use for is there on Japan, and only there, from race to race.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn japans_own_rules_hold_on_japan_only() {
    let dir = folder("rules");
    let puffs = [(0x2dea5, 0x2deac), (0x2dd7b, 0x2dd82), (0x2ddd2, 0x2ddd9)];
    let stops = [LOADS, KEEPS, GROUND[1], RECORD[1], puffs[0].1, puffs[1].1, puffs[2].1];
    let (b, first) = bench_with_japan(&dir, &stops, |m| {
        crate::puffs::install(m).unwrap();
        crate::bridges::install(m).unwrap();
    });
    let car = mem::alloc_guest(0x1000).unwrap();
    let slot = mem::alloc_guest(16).unwrap();
    unsafe {
        // gravel under the front wheel, another surface under the rear one
        mem::wr32(car + 0x5d0, 1);
        mem::wr32(car + 0x640, 3);
        mem::wr32(slot, 2);
    }
    let none = EntryRegs::default();
    let check = |japan: bool, build: &Build, what: &str| {
        assert_eq!(crate::japan::on(), japan, "{what}");
        assert_eq!(crate::japan::dust(), if japan { build.dust.clone() } else { Vec::new() }, "{what}");
        let sky = [false, true].map(|night| crate::japan::panorama(night).map(|p| p.2));
        assert_eq!(sky, if japan { build.panorama.clone().unwrap().pixels.map(Some) } else { [None, None] }, "{what}");
        assert_eq!(crate::japan::area([0.0; 3]).as_deref(), japan.then_some("7"), "{what}");
        // the puffs: the surface under the rear wheel, kept with the puff
        for (from, to) in puffs {
            let r = b.run(from, EntryRegs { ebp: car, ecx: slot, ..none }, &[]);
            assert_eq!(r.stop, to, "{what}");
        }
        assert_eq!(crate::machine().native.puff_kinds.values().copied().collect::<Vec<_>>(), if japan { vec![3u8] } else { vec![] }, "{what}");
        // the searches from outside the grid: nothing found, or the game's own way
        for (o, v) in [(0, 0x7000_0000u32), (8, 0)] {
            b.wr(0x12eb50 + o, v);
        }
        for [at, inside] in [GROUND, RECORD] {
            let back = puffs[0].1;
            assert_eq!(b.run(at, none, &[(0, b.at(back))]).stop, if japan { back } else { inside }, "{what}");
            b.wr(0x12eb50, 0);
            assert_eq!(b.run(at, none, &[(0, b.at(back))]).stop, inside, "{what}");
            b.wr(0x12eb50, 0x7000_0000);
        }
        // the cars whose wheels are put on the road: all six (drawn from their own state)
        (0..6).for_each(|n| b.wr(CARS + n * CAR_SIZE + 0x990, b.at(CARS + n * CAR_SIZE + 0x4d8)));
        assert_eq!(crate::native::wheels::cars(b.m, true).len(), if japan { 6 } else { 0 }, "{what}");
        assert!(crate::native::wheels::cars(b.m, false).is_empty(), "{what}");
        assert_eq!(crate::toolmode::track_name(b.m).unwrap(), if japan { "Rally Japan" } else { "Rally China" });
    };
    b.wr(CONDITION, 0);
    race_on(&b, crate::japan::TRACK, true);
    check(true, &first, "Japan");
    // everything for the day and the night, also of six different cars
    assert_eq!(crate::conditions::lacks(), [None, None]);
    race_on(&b, crate::japan::TRACK, false);
    check(true, &first, "Japan, the race started again");
    race_on(&b, CHINA, true);
    check(false, &first, "China after it");
    assert_eq!(crate::conditions::lacks(), [None, None]);
    race_on(&b, CHINA, false);
    check(false, &first, "China, the race started again");
    race_on(&b, crate::japan::TRACK, true);
    check(true, &first, "Japan after China");
    // another version of the track put in place meanwhile: from the next load on
    let mut next = first.clone();
    next.dust[0].colour[0] ^= 1;
    crate::japan::set_ready(&next);
    race_on(&b, crate::japan::TRACK, false);
    check(true, &first, "the new version, not yet loaded");
    race_on(&b, crate::japan::TRACK, true);
    check(true, &next, "the new version");
    // (as the program starts)
    race_on(&b, CHINA, true);
    drop(b);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The editor in the game: into the race at the start; then what becomes of a track that arrives
/// during a race on Japan, on another track, in a replay, in the demo race and in the menus.
#[test]
#[ignore = "needs the game's disc: SR_TEST_DISC"]
fn a_new_track_meets_the_race_it_finds() {
    let dir = folder("race");
    const PASSED: u32 = MENU_PASS + 5;
    let (b, first) = bench_with_japan(&dir, &[LOADS, KEEPS, PASSED], |m| {
        begin(&dir);
        // (any free port, not the one a game that runs may listen on)
        unsafe { std::env::set_var("SR_TRACK_PORT", "0") };
        install(m).unwrap();
    });
    let port = with(|s| s.status.clone());
    let mut maya = Maya(TcpStream::connect(port.rsplit(' ').next().unwrap()).unwrap());
    maya.0.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    assert_eq!(maya.hello().get("slot"), Some("8"));
    let m = || crate::machine();
    let in_place = || with(|s| s.current.as_ref().unwrap().0);
    let raced = || m().vfs.read_all("C:\\SR\\GFX\\MAP82.DAT").unwrap();
    assert_ne!(raced(), first.files[0].1, "the editor's own track hides the game's");

    // sent while the game starts: raced at once, on Japan's row of the track menu
    let mut scene = sunny("Sent");
    scene.meta.set("areas", "7:0,0,0");
    is(&maya.scene(&scene), "loading", "1");
    menu_frame();
    assert_eq!(in_place(), 0);
    let menu = || {
        [TRACK_ROW, RACE_NEXT].iter().for_each(|&a| b.wr(a, 0));
        assert_eq!(b.run(MENU_PASS, EntryRegs::default(), &[]).stop, PASSED);
        (b.rd(TRACK_ROW), b.rd(RACE_NEXT))
    };
    assert_eq!(menu(), (crate::japan::ROW, 1));
    assert_eq!(in_place(), 1);
    assert_eq!(raced(), first.files[0].1);

    // the race: the area the car is in
    let state = || {
        let s = b.rd(RACE_STATE);
        b.wr(RACE_STATE, 0);
        s & 3
    };
    let flags = |v: u32| b.wr(crate::toolmode::RACE_FLAGS, v);
    flags(8);
    race_on(&b, crate::japan::TRACK, true);
    race_frame(m());
    assert_eq!((area().as_deref(), state()), (Some("7"), 0));
    is(&maya.status(), "ready", "1");

    // a new one: put in place, the race loaded again
    is(&maya.scene(&sunny("Second")), "loading", "2");
    race_frame(m());
    assert_eq!((in_place(), state()), (2, 3));
    assert!(crate::keepcar::holding());
    race_on(&b, crate::japan::TRACK, true);
    race_frame(m());
    let ready = maya.status();
    is(&ready, "ready", "2");
    assert_eq!((ready.get("car"), area(), state()), (Some("kept"), None, 0));
    assert!(!crate::keepcar::holding());

    // the start line, asked for; and by a car out of the world
    maya.log_of("cmd=restart");
    race_frame(m());
    assert_eq!(state(), 1);
    b.wr(CARS + 0x4d8, 0x7000_0000);
    race_frame(m());
    assert_eq!(state(), 1);

    // China is raced as it is: nothing is loaded again, whatever arrives; Japan has it next time
    race_on(&b, CHINA, true);
    race_frame(m());
    assert_eq!((state(), area()), (0, None), "a car out of China's world is the game's affair");
    is(&maya.scene(&scene), "loading", "3");
    race_frame(m());
    assert_eq!((in_place(), state()), (3, 0));
    let told = is(&maya.status(), "ready", "3");
    assert!(told.contains("races on Rally China") && told.contains("Rally Japan"), "{told}");
    assert!(crate::japan::dust().is_empty());
    maya.log_of("cmd=restart");
    race_frame(m());
    assert_eq!(state(), 1);

    // a replay on Japan, and the demo race: the files stay as they are to its end
    for (rev, on, flag) in [("4", crate::japan::TRACK, 0x101), ("5", CHINA, 0x80)] {
        let before = in_place();
        flags(flag);
        race_on(&b, on, true);
        race_frame(m());
        let files = raced();
        is(&maya.scene(&sunny(rev)), "loading", rev);
        maya.log_of("cmd=restart");
        race_frame(m());
        race_frame(m());
        assert!(is(&maya.status(), "loading", rev).contains("replay"));
        assert_eq!((in_place(), state(), raced() == files), (before, 0, true));
        menu_frame();
        assert!(is(&maya.status(), "ready", rev).contains("menus"));
        assert_eq!(in_place().to_string(), rev);
        // (what was asked for in between is not for the next race)
        assert!(!with(|s| s.restart));
    }
    // the menus come by again: the player's own choice from here on
    assert_eq!(menu(), (0, 0));

    // saved: what the game makes Japan from (here: nothing, as `crate::japan` was not installed)
    let answer = maya.command("cmd=save");
    assert_eq!(answer.get("state"), Some("error"));
    end(&dir);
}
