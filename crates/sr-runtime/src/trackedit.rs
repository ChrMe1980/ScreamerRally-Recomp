//! The track editor's game side (`--track-editor`, `docs/06-track-editor.md`): the live link
//! with Maya, the track built from the scene it sends, served to the game from memory, and
//! the race reloaded on it.
//!
//! * The link server (`sr_track::link`) runs on a thread of its own. A scene that arrives is
//!   parsed and converted there (`sr_track::compile`), with the textures received so far
//!   (kept for the whole session, so a texture travels once) and the converted ones (each
//!   converted once).
//! * The files change only between two loads of the race (`docs/re/track/loading.md`: the
//!   game reads a track's files only while loading it, and anew at every load), and only on
//!   the game thread. During a race on the editor's track it takes a new build at its next race
//!   frame, puts its files in place (`crate::vfs::set_memory_files`) and asks for a reload
//!   (`crate::toolmode::request_reload`: the pause menu's Esci, then straight back into the
//!   race, which loads everything again). The car stays where it is and the race goes on
//!   (`crate::keepcar`); only the *Restart race* command and a car out of the world go back to
//!   the start line. In the menus, and during a race on another track, a new build is put in
//!   place at once and the next race uses it. While a replay or the menus' demo race runs it
//!   waits for the menus.
//! * At start-up the editor goes straight into a race on its track, without the menus: an
//!   observer on the menu loop starts the race the way the menus do. It is the last one Maya
//!   sent (kept in `<data>\track-editor\last.srts`), else the game's own Rally Japan
//!   (`crate::japan::scene_path`), else the sample track.
//! * The editor's track takes the place of Rally Japan ([`SLOT`]): picking that track in the
//!   menus races it, the seven original ones are raced as they are. Without Japan in the game
//!   there is no editor: Maya is told so. The generic files a track needs and the editor does
//!   not make (the smoke and tyre-mark models with their library, the environment maps) come
//!   from the user's own game.
//! * *Save to game* (the link's `cmd=save`, [`Link::save`]) makes the track Rally Japan for
//!   good: its scene becomes the one the game makes that track from at every start.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sr_track::compile::{self, Build, Templates};
use sr_track::link::{Handler, Outbox, Server};
use sr_track::scene::{Props, Scene, Texture};
use sr_track::world::TextureCache;

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

static ENABLED: AtomicBool = AtomicBool::new(false);
/// The menu loop was reached: from then on a menu's frame means that no race runs or loads
/// (before it, the game is on its way into the first race).
static STARTED: AtomicBool = AtomicBool::new(false);
/// The track loader ran with its load flag since the last race frame.
static LOADING: AtomicBool = AtomicBool::new(false);

/// The editor is on (`--track-editor`).
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// The number in the names of the files the editor's track has (`MAP<slot>...`): Rally Japan's.
const SLOT: u32 = crate::japan::MAP;

/// A build of the link thread's, for the game thread.
struct Arrived {
    rev: u64,
    build: Arc<Build>,
    /// When it was ready, and the milliseconds it took.
    at: Instant,
    ms_compile: f64,
}

/// What the link thread and the game thread share.
#[derive(Default)]
struct Shared {
    /// A build waiting for the game thread.
    pending: Option<Arrived>,
    /// Maya was told that it waits for the end of a replay.
    told: bool,
    /// The build whose files are in place, with its revision.
    current: Option<(u64, Arc<Build>)>,
    /// The revision the race is loaded again with, when it was ready and its build time.
    reloading: Option<(u64, Instant, f64)>,
    restart: bool,
    outbox: Option<Outbox>,
    /// One line for the log and the game window.
    status: String,
    /// `<data>\track-editor`.
    dir: Option<PathBuf>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock().unwrap();
    f(g.get_or_insert_with(Shared::default))
}

/// Where the editor keeps its files (`<data>\track-editor`).
pub fn set_dir(data: PathBuf) {
    with(|s| s.dir = Some(data.join("track-editor")));
}

/// `<data>\\track-editor`, when the editor has one.
pub fn dir() -> Option<PathBuf> {
    with(|s| s.dir.clone())
}

/// The numbered area the player's car is in (`sr_track::areas`), drawn at the top of the picture.
static AREA: Mutex<Option<String>> = Mutex::new(None);

/// The area the car is in, while a race runs on the editor's track and it has areas.
pub fn area() -> Option<String> {
    if enabled() { AREA.lock().unwrap().clone() } else { None }
}

/// The editor's status (`None` when the editor is off).
pub fn status_line() -> Option<String> {
    enabled().then(|| with(|s| s.status.clone()))
}

fn set_status(text: impl Into<String>) {
    let text = text.into();
    crate::info!("track editor: {text}");
    with(|s| s.status = text);
}

fn status_message(out: &Outbox, state: &str, f: impl FnOnce(&mut Props)) {
    let mut p = Props::default();
    p.set("state", state);
    f(&mut p);
    out.status(&p);
}

/// Put a build's files in place (on the game thread, between two loads).
fn apply(rev: u64, build: Arc<Build>) {
    let files: Vec<(String, Arc<[u8]>)> = build
        .files
        .iter()
        .map(|(p, d)| {
            let data: Arc<[u8]> = d.clone().into();
            (p.clone(), data)
        })
        .collect();
    crate::vfs::set_memory_files(files);
    crate::japan::set_ready(&build);
    with(|s| s.current = Some((rev, build)));
}

/// Why there is no editor in a game without Rally Japan.
const NO_JAPAN: &str = "Rally Japan is not in this game, so the editor's track has no place in it: the game's log says why";

/// A scene that was built, with its textures.
struct Built {
    rev: u64,
    scene: Scene,
    build: Arc<Build>,
}

/// The link's handler, on the link thread.
struct Link {
    /// The template track's files, or why there is no editor (then every build fails with that
    /// message, and Maya shows it).
    templates: Result<Arc<Templates>, String>,
    /// The scene the game makes Rally Japan from (`crate::japan::scene_path`).
    game: Option<PathBuf>,
    /// Every texture received this session, by hash.
    textures: HashMap<u64, Texture>,
    converted: TextureCache,
    revision: u64,
    /// The last scene that was built: what *Save to game* saves.
    built: Option<Built>,
}

impl Link {
    fn new(templates: Result<Arc<Templates>, String>, game: Option<PathBuf>) -> Link {
        Link { templates, game, textures: HashMap::new(), converted: Default::default(), revision: 0, built: None }
    }

    /// Build a scene; `Err` with the message for Maya.
    fn build(&mut self, scene: &Scene) -> Result<Build, String> {
        let templates = self.templates.as_ref().map_err(|e| e.clone())?;
        compile::build(scene, &mut self.converted, templates, SLOT)
    }

    /// The first track, in place before the first race: the last one Maya sent, else the game's
    /// own Rally Japan, else the sample track.
    fn first_track(&mut self) {
        if self.templates.is_err() {
            return;
        }
        let last = dir().map(|d| d.join(LAST));
        let kept = [last.clone(), self.game.clone()].into_iter().flatten().filter(|p| p.exists());
        for path in kept.map(Some).chain([None]) {
            let t0 = Instant::now();
            let scene = match &path {
                Some(p) => std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| Scene::parse(&b).map_err(|e| e.to_string())),
                None => Ok(sr_track::sample::ring()),
            };
            let scene = scene.map(|mut s| {
                s.sight = s.sight.take().or_else(crate::japan::sight::kept);
                s
            });
            let from = path.as_ref().map_or("the sample track".into(), |p| p.display().to_string());
            let (scene, build) = match scene.and_then(|s| self.build(&s).map(|b| (s, Arc::new(b)))) {
                Ok(v) => v,
                Err(e) => {
                    crate::warn!("track editor: {from} cannot be raced: {e}");
                    continue;
                }
            };
            crate::info!("track editor: {:?} ({from}) built in {:.0} ms: {}", scene.meta.get("name").unwrap_or("track"), t0.elapsed().as_secs_f64() * 1000.0, build.summary);
            // what Maya sent it need not send again; the game's own scene has its pictures as
            // the game shows them, not as the artist made them
            if path.is_some() && path == last {
                self.textures.extend(scene.textures.iter().map(|t| (t.hash, t.clone())));
            }
            apply(0, build.clone());
            self.built = Some(Built { rev: 0, scene, build });
            return;
        }
    }

    /// *Save to game*: the last track built becomes the game's Rally Japan. Its scene, packed
    /// (`sr_track::pack`) and with the sun where it was turned to in the game, takes the place of
    /// the one the game makes that track from at its start. What would be written is read and
    /// built first: it must give the track that was raced here. The revision and what to tell.
    fn save(&mut self, out: &Outbox) -> Result<(u64, String), String> {
        let templates = self.templates.clone()?;
        let path = self.game.as_ref().ok_or("the game has no scene of Rally Japan")?;
        let built = self.built.as_ref().ok_or("no track was built yet: send the scene first")?;
        let light = built.scene.meta.get("sun").and_then(|sun| crate::native::sun::chosen_settings(sun, built.scene.meta.get("light")));
        let mut scene = built.scene.clone();
        // with what can be seen from where, which the game would have to look for at every start;
        // the search has run since the scene came, and this waits for the rest of it
        let sight = built.build.sight.as_ref().and_then(|t| find(t, out));
        if sight.is_none() {
            crate::warn!("track editor: saved without what can be seen from where: the game looks for it at every start");
        }
        scene.sight = sight.map(|s| s.to_bytes());
        let build = match &light {
            Some((sun, keys)) => {
                scene.meta.set("sun", sun.as_str());
                scene.meta.set("light", keys.as_str());
                Arc::new(compile::build(&scene, &mut self.converted, &templates, SLOT)?)
            }
            None => built.build.clone(),
        };
        let bytes = sr_track::pack::pack(&scene)?;
        let packed = Scene::parse(&bytes).map_err(|e| format!("the packed scene cannot be read again: {e}"))?;
        let again = compile::build(&packed, &mut TextureCache::default(), &templates, SLOT).map_err(|e| format!("the packed scene cannot be built: {e}"))?;
        if let Some(what) = build.difference(&again) {
            return Err(format!("the packed scene makes another track ({what})"));
        }
        let new = replace(path, &bytes).map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
        crate::info!("track editor: revision {} saved as {} ({} bytes{})", built.rev, path.display(), bytes.len(), if new { "" } else { ", the same as before" });
        let mut message = if new { format!("saved: Rally Japan is this track from now on ({})", path.display()) } else { "the game has this track already".to_string() };
        if let Some((sun, keys)) = light {
            let keys = if keys.is_empty() { String::new() } else { format!(" and {} light keys", keys.split(';').count()) };
            message += &format!(", with the light as it was made in the game ({sun}{keys})");
        }
        if built.rev < self.revision {
            message += "; the scene sent after it could not be built and is not in it";
        }
        Ok((built.rev, message))
    }
}

/// What can be seen on a track, looked for here if need be. Maya hears of it meanwhile: it takes a
/// game that says nothing for a minute for gone.
fn find(table: &sr_track::sight::Table, out: &Outbox) -> Option<Arc<sr_track::sight::Sight>> {
    use crate::japan::sight::{begin, threads};
    std::thread::scope(|s| {
        let search = s.spawn(|| table.find(threads(), &begin));
        let mut told = Instant::now();
        while !search.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            if told.elapsed().as_secs() >= 5 {
                out.log("saving: still looking for what can be seen from the road");
                told = Instant::now();
            }
        }
        search.join().unwrap_or_default()
    })
}

/// `bytes` as the file at `path`: written beside it first, so that there is a whole file at any
/// moment; the one that was there stays as `<path>.bak`. False (and nothing done) when it was the
/// same already, so that saving twice does not lose the older one.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    let beside = |end: &str| {
        let mut p = path.as_os_str().to_owned();
        p.push(end);
        PathBuf::from(p)
    };
    let was = std::fs::read(path).ok();
    if was.as_deref() == Some(bytes) {
        return Ok(false);
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = beside(".tmp");
    let done = (|| {
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if was.is_some() {
            std::fs::copy(path, beside(".bak"))?;
        }
        std::fs::rename(&new, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done.map(|_| true)
}

impl Handler for Link {
    fn hello(&mut self, client: &Props) -> Props {
        let mut p = Props::default();
        p.set("server", format!("ScreamerRally {}", env!("CARGO_PKG_VERSION")));
        p.set("protocol", sr_track::link::PROTOCOL.to_string());
        let hashes: Vec<String> = self.textures.keys().map(|h| format!("{h:016x}")).collect();
        p.set("textures", hashes.join(","));
        p.set("slot", SLOT.to_string());
        // it knows the command `save`
        p.set("save", "1");
        set_status(format!("connected to {}", client.get("client").unwrap_or("a client")));
        p
    }

    fn connection(&mut self, connected: bool) {
        if !connected {
            with(|s| s.outbox = None);
            set_status("Maya disconnected");
        }
    }

    fn scene(&mut self, srts: Vec<u8>, out: &Outbox) {
        with(|s| s.outbox = Some(out.clone()));
        let started = Instant::now();
        let mut scene = match Scene::parse(&srts) {
            Ok(s) => s,
            Err(e) => {
                status_message(out, "error", |p| p.set("message", format!("the scene cannot be read: {e}")));
                set_status(format!("scene rejected: {e}"));
                return;
            }
        };
        self.revision += 1;
        let rev = self.revision;
        status_message(out, "received", |p| p.set("rev", rev.to_string()));
        for t in std::mem::take(&mut scene.textures) {
            self.textures.insert(t.hash, t);
        }
        // the scene's textures from the session's store; the client sends what is missing
        let mut missing = Vec::new();
        for m in &scene.materials {
            let there = scene.textures.iter().any(|t| t.hash == m.texture) || scene.converted.iter().any(|c| c.hash == m.texture);
            if m.texture != 0 && !there {
                match self.textures.get(&m.texture) {
                    Some(t) => scene.textures.push(t.clone()),
                    None => missing.push(format!("{:016x}", m.texture)),
                }
            }
        }
        if !missing.is_empty() {
            missing.sort();
            missing.dedup();
            status_message(out, "error", |p| {
                p.set("rev", rev.to_string());
                p.set("message", format!("{} texture(s) not received", missing.len()));
                p.set("missing", missing.join(","));
            });
            return;
        }
        status_message(out, "compiling", |p| p.set("rev", rev.to_string()));
        match self.build(&scene) {
            Ok(build) => {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                for w in &build.warnings {
                    out.log(&format!("warning: {w}"));
                }
                crate::info!("track editor: revision {rev} built in {ms:.0} ms: {}", build.summary);
                out.log(&build.summary);
                status_message(out, "loading", |p| {
                    p.set("rev", rev.to_string());
                    p.set("ms_compile", format!("{ms:.0}"));
                });
                let build = Arc::new(build);
                with(|s| {
                    s.pending = Some(Arrived { rev, build: build.clone(), at: Instant::now(), ms_compile: ms });
                    s.told = false;
                });
                save_last(&scene);
                self.built = Some(Built { rev, scene, build });
            }
            Err(e) => {
                status_message(out, "error", |p| {
                    p.set("rev", rev.to_string());
                    p.set("message", e.clone());
                });
                set_status(format!("revision {rev} failed: {e}"));
            }
        }
    }

    fn command(&mut self, props: &Props, out: &Outbox) {
        match props.get("cmd").unwrap_or("") {
            "restart" => {
                with(|s| s.restart = true);
                out.log("back to the start line");
            }
            "export" => {
                let Some(path) = props.get("path") else {
                    out.log("export: no folder given");
                    return;
                };
                let Some(built) = &self.built else {
                    out.log("export: no track built yet (send the scene first)");
                    return;
                };
                match built.build.write_to(Path::new(path)) {
                    Ok(n) => out.log(&format!("export: revision {}, {n} files written to {path}", built.rev)),
                    Err(e) => out.log(&format!("export failed: {e}")),
                }
            }
            "save" => match self.save(out) {
                Ok((rev, message)) => {
                    set_status(format!("revision {rev}: {message}"));
                    status_message(out, "saved", |p| {
                        p.set("rev", rev.to_string());
                        p.set("message", message);
                    });
                }
                Err(e) => {
                    let message = format!("not saved to the game: {e}");
                    set_status(message.as_str());
                    status_message(out, "error", |p| p.set("message", message));
                }
            },
            other => out.log(&format!("unknown command {other:?}")),
        }
    }
}

/// The last scene Maya sent, in the editor's folder.
const LAST: &str = "last.srts";

/// Keep the last scene (textures included) so that the editor starts with it next time.
fn save_last(scene: &Scene) {
    let Some(dir) = with(|s| s.dir.clone()) else { return };
    let bytes = scene.to_bytes();
    let tmp = dir.join("last.srts.tmp");
    let ok = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, &bytes)).and_then(|_| std::fs::rename(&tmp, dir.join(LAST)));
    if let Err(e) = ok {
        crate::warn!("track editor: cannot keep the scene in {}: {e}", dir.display());
    }
}

/// The menu loop between two screens (`41128: mov eax, [12f470]`), reached at start-up
/// after the intro and after every race.
const MENU_PASS: u32 = 0x41128;
/// Menu choices the race set-up `3bfd8` reads, and the menu loop's next screen and race
/// flag (`docs/re/track/loading.md`, "Starting a race on a track from code").
const TRACK_ROW: u32 = 0x13b058;
/// The race camera of the menu choices (`[13b0b4]`, copied to the race's `[143734]` by the
/// set-up at `3d83b`; F1-F4 in the race: 2 bumper, 4 / 6 / 3 chase views near to far). The
/// game's default is the bumper view, which hides the car.
const CAMERA_CHOICE: u32 = 0x13b0b4;
/// The editor's first view: the chase view behind the car (F3), the whole car and the road
/// ahead in sight. The player's own F1-F4 choice then stays through every reload (a reload
/// keeps the race's camera, `371f8`).
const CHASE_VIEW: u32 = 6;
const MENU_MODE: u32 = 0x145608;
const NEXT_SCREEN: u32 = 0x1455c0;
const RACE_NEXT: u32 = 0x14560c;

/// Starts the editor (only with `--track-editor`): reads the template track's files from
/// the game, builds the first track, listens for Maya.
pub fn install(m: &mut Machine) -> Result<(), String> {
    if !enabled() {
        return Ok(());
    }
    // an update keeps the car's place (without it every update starts on the grid)
    if let Err(e) = crate::keepcar::install(m) {
        crate::warn!("track editor: {e}");
    }
    // without the track's place or the template's files the link still runs and tells Maya
    // what is wrong
    let templates = if m.japan.on {
        crate::japan::files::templates(&|name| m.vfs.read_all(&format!("{}\\{name}", crate::vfs::INSTALL_DIR))).map(Arc::new)
    } else {
        Err(NO_JAPAN.into())
    };
    if let Err(e) = &templates {
        crate::warn!("track editor: {e}");
    }
    let mut link = Link::new(templates, crate::japan::scene_path());
    link.first_track();
    m.install_observer("menu loop (track editor)", MENU_PASS, menu_pass)?;
    let port = std::env::var("SR_TRACK_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(sr_track::link::DEFAULT_PORT);
    match Server::start(port, link) {
        Ok(server) => {
            set_status(format!("waiting for Maya on {}", server.addr));
            // the server lives as long as the game
            std::mem::forget(server);
            Ok(())
        }
        Err(e) => Err(format!("track editor: cannot listen on port {port}: {e}")),
    }
}

/// Player 1's car record and its body position (`+4D8h` x, `+4DCh` y, `+4E0h` z, integers).
const CARS: u32 = 0x1296c8;
const CAR_SIZE: u32 = 0xcc8;
const PLAYER1: u32 = 0x1436d4;
/// Farther than this from the origin a car has left the world (the grid ends at ±1 048 576).
const WORLD_EDGE: i32 = 1_040_000;

/// The numbered area under player 1's car.
fn update_area(m: &Machine) {
    let idx = unsafe { mem::rd32(m.img.link(PLAYER1)) };
    let now = if idx < 8 {
        let body = m.img.link(CARS) + idx * CAR_SIZE + 0x4d8;
        let at = [0, 4, 8].map(|o| unsafe { mem::rd32(body + o) } as i32 as f32);
        crate::japan::area(at)
    } else {
        None
    };
    let mut shown = AREA.lock().unwrap();
    if *shown != now {
        crate::debug!("track editor: area {}", now.as_deref().unwrap_or("-"));
        *shown = now;
    }
}

/// Player 1's car is out of the world.
fn player_out_of_world(m: &Machine) -> bool {
    let rd = |a: u32| unsafe { mem::rd32(a) } as i32;
    let idx = unsafe { mem::rd32(m.img.link(PLAYER1)) };
    if idx >= 8 {
        return false;
    }
    let car = m.img.link(CARS) + idx * CAR_SIZE;
    rd(car + 0x4d8).abs() > WORLD_EDGE || rd(car + 0x4e0).abs() > WORLD_EDGE
}

/// At the menu loop: at start-up, straight into a race on the editor's track.
fn menu_pass(m: &mut Machine, _f: &mut HookFrame, tramp: u32) -> HookResult {
    if STARTED.swap(true, Ordering::Relaxed) {
        return HookResult::Resume(tramp);
    }
    // a scene Maya sent while the game was starting: in place for the first race
    let arrived = put_in_place();
    with(|s| s.reloading = arrived);
    if with(|s| s.current.is_some()) {
        let w = |a: u32, v: u32| unsafe { mem::wr32(m.img.link(a), v) };
        w(TRACK_ROW, crate::japan::ROW);
        w(CAMERA_CHOICE, CHASE_VIEW);
        w(MENU_MODE, 4);
        w(NEXT_SCREEN, 0);
        w(RACE_NEXT, 1);
        // the car to start in, 1-7 (6: the Stratos, 7: the Impreza, each where its option is on)
        let car = std::env::var("SR_TRACK_CAR").ok().and_then(|v| v.parse::<u32>().ok());
        if let Some(car) = car.filter(|&n| n >= 1 && crate::extracars::exists(m, n - 1)) {
            w(crate::extracars::PROFILE_CAR, car - 1);
            crate::info!("track editor: starting in car {car}");
        }
        crate::info!("track editor: straight into a race on the editor's track");
    }
    HookResult::Resume(tramp)
}

/// The track loader runs with its load flag (`37c00`, edx = 1): a load, not a restart.
pub fn track_loading() {
    LOADING.store(true, Ordering::Relaxed);
    *AREA.lock().unwrap() = None;
}

/// The build that waits, if any, is in place for the next load from now on; its revision, when
/// it was ready and its build time.
fn put_in_place() -> Option<(u64, Instant, f64)> {
    let a = with(|s| s.pending.take())?;
    apply(a.rev, a.build);
    Some((a.rev, a.at, a.ms_compile))
}

/// The same outside a race on the editor's track; Maya is told `message`.
fn for_the_next_race(message: &str) {
    let Some((rev, _, ms_compile)) = put_in_place() else { return };
    set_status(format!("revision {rev} ready: {message}"));
    if let Some(out) = with(|s| s.outbox.clone()) {
        status_message(&out, "ready", |p| {
            p.set("rev", rev.to_string());
            p.set("ms_compile", format!("{ms_compile:.0}"));
            p.set("message", message);
        });
    }
}

/// While a replay or the demo race runs a build waits for its end; Maya is told once.
fn hold() {
    let Some((rev, out)) = with(|s| {
        let rev = s.pending.as_ref().map(|a| a.rev)?;
        (!std::mem::replace(&mut s.told, true)).then(|| (rev, s.outbox.clone()))
    }) else {
        return;
    };
    let message = "the game shows a replay or its demo race: the track is put in place when that is over";
    set_status(format!("revision {rev} waits: {message}"));
    if let Some(out) = out {
        status_message(&out, "loading", |p| {
            p.set("rev", rev.to_string());
            p.set("message", message);
        });
    }
}

/// Once per frame of the menus (game thread).
pub fn menu_frame() {
    if !enabled() || !STARTED.load(Ordering::Relaxed) {
        return;
    }
    *AREA.lock().unwrap() = None;
    with(|s| s.restart = false);
    for_the_next_race("the game is in its menus: pick Rally Japan to race the track");
}

/// The race returned to the menus (not for a reload).
pub fn race_left() {
    crate::keepcar::forget();
}

/// The race is a replay (`[1436dd]` bit 0, set when its file is loaded, `37bd7`) or the menus'
/// demo race (80h, `430c0`: the name screen starts it after half a minute without a key). A
/// replay is shown on the track as it was loaded, and neither comes back through the race call
/// that a reload hooks (`crate::toolmode::request_reload`).
fn not_driven(m: &Machine) -> bool {
    const REPLAY: u32 = 0x100;
    const DEMO: u32 = 0x80;
    unsafe { mem::rd32(m.img.link(crate::toolmode::RACE_FLAGS)) & (REPLAY | DEMO) != 0 }
}

/// Once per race frame (game thread).
pub fn race_frame(m: &mut Machine) {
    if !enabled() {
        return;
    }
    let loaded = LOADING.swap(false, Ordering::Relaxed);
    let (japan, not_driven) = (crate::japan::on(), not_driven(m));
    if not_driven || !japan {
        if loaded {
            crate::keepcar::forget();
        }
        if not_driven {
            hold();
        } else {
            let on = crate::toolmode::track_name(m).unwrap_or_else(|| "another track".into());
            for_the_next_race(&format!("the game races on {on}: the track is there in the next race on Rally Japan"));
            if with(|s| std::mem::take(&mut s.restart)) {
                crate::toolmode::request_restart(m);
            }
        }
        return;
    }
    if loaded {
        let stayed = crate::keepcar::loaded(m);
        race_loaded(stayed);
    }
    update_area(m);
    if let Some(arrived) = put_in_place() {
        crate::info!("track editor: revision {} in place, reloading the race", arrived.0);
        with(|s| s.reloading = Some(arrived));
        crate::keepcar::save(m);
        crate::toolmode::request_reload(m);
    } else if with(|s| std::mem::take(&mut s.restart)) {
        crate::toolmode::request_restart(m);
    } else if player_out_of_world(m) {
        set_status("the car was thrown out of the world: back to the start line");
        if let Some(out) = with(|s| s.outbox.clone()) {
            out.log("the car was thrown out of the world (see the warnings: a road over a road?): back to the start line");
        }
        crate::toolmode::request_restart(m);
    }
}

/// The first race frame after a load: report it (`stayed`: the car kept its place).
fn race_loaded(stayed: bool) {
    let done = with(|s| {
        let rev = s.current.as_ref().map_or(0, |c| c.0);
        match s.reloading {
            Some((r, since, ms)) if r == rev => {
                s.reloading = None;
                Some((rev, Some((since, ms)), s.outbox.clone()))
            }
            _ => Some((rev, None, None)),
        }
    });
    let Some((rev, timing, outbox)) = done else { return };
    match timing {
        Some((since, ms_compile)) => {
            let ms = since.elapsed().as_secs_f64() * 1000.0;
            let place = if stayed { "the car stayed where it was" } else { "the car at the start line" };
            set_status(format!("revision {rev} on the road, {place} (built in {ms_compile:.0} ms, loaded in {ms:.0} ms)"));
            if let Some(out) = outbox {
                status_message(&out, "ready", |p| {
                    p.set("rev", rev.to_string());
                    p.set("ms_compile", format!("{ms_compile:.0}"));
                    p.set("ms_load", format!("{ms:.0}"));
                    p.set("car", if stayed { "kept" } else { "start" });
                });
            }
        }
        None => set_status(format!("revision {rev} on the road")),
    }
}

#[cfg(test)]
mod tests;
