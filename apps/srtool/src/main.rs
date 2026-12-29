//! `srtool` — developer utility for inspecting the original game files.
//!
//! ```text
//! srtool disc    <image.mds>            table of contents and volume info
//! srtool ls      <image.mds>            list every file on the data track
//! srtool extract <image.mds> <dir>      copy the data track's files to a folder
//! srtool raw     <image.mds> <lba> <count> <file>  raw 2352-byte sectors (decimal LBA) to a file
//! srtool dat     <image.mds> <DATA\LOCAL.DAT> [<entry> <file>]  list a game archive, or unpack an entry
//! srtool le     <file.exe>             LE objects, entry point and fixup summary
//! srtool hash    <file>...              SHA-256 of files
//! srtool dis     <file.exe> <addr> [len] disassemble at a link address (hex), fixups applied
//! srtool crt-pack <ShaderGlass checkout> [out.pak [category,...]]  the CRT shader library pack
//!                                       (crt-shaders.pak; the package: category crt)
//! srtool crt-list <pack> [filter]       presets of a pack (with parameters when one matches)
//! srtool track sample <out.srts> [n|eight]    the sample track (sr-track) as a scene file (variant n, or the figure of eight with a bridge)
//! srtool track info <scene.srts>        what a scene holds
//! srtool track build <scene.srts> <game> <out dir> [slot [template]]
//!                                       the game's files of a scene (docs/06-track-editor.md) as
//!                                       track <slot> (8: Rally Japan's place), what the scene does not
//!                                       bring from track <template> (3: China);
//!                                       <game>: the CD image or the game's folder
//! srtool track pack <in.srts> <out.srts> [<game> [slot [template]]]
//!                                       a scene as the game's `tracks` folder holds it (sr_track::pack);
//!                                       with <game>: only if both build the same files, and with
//!                                       what can be seen from where on the road (sr_track::sight)
//! srtool track seen <scene.srts> <game> <out.txt> [slot [template]]
//!                                       that table as text (sr_track::sight::Table::text)
//! srtool track send <scene.srts> [port] send a scene to the editor game (--track-editor)
//! ```

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use sr_disc::sha256::{hex, sha256};
use sr_disc::{Disc, TrackKind};
use sr_le::LeImage;

type Res = Result<(), Box<dyn std::error::Error>>;

fn cmd_disc(path: &str) -> Res {
    let disc = Disc::open(path)?;
    println!("{}: {} sectors", disc.path().display(), disc.total_sectors());
    for t in disc.tracks() {
        let secs = t.length as f64 / 75.0;
        let (m, s, f) = sr_disc::lba_to_msf(t.start);
        println!(
            "  track {:2} {:5} lba {:6}  msf {:02}:{:02}:{:02}  length {:6} ({}:{:05.2})",
            t.number,
            if t.kind == TrackKind::Data { "data" } else { "audio" },
            t.start,
            m,
            s,
            f,
            t.length,
            (secs / 60.0) as u32,
            secs % 60.0
        );
    }
    let fs = disc.filesystem()?;
    println!("volume '{}' ({} blocks)", fs.volume_id, fs.volume_blocks);
    Ok(())
}

fn cmd_ls(path: &str) -> Res {
    let disc = Disc::open(path)?;
    let fs = disc.filesystem()?;
    fs.walk(|p, e| {
        let (y, mo, d, h, mi, s) = e.time;
        let kind = if e.is_dir { "<DIR>" } else { "" };
        println!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} {:>10} {kind:5} {p}", e.size);
    })?;
    Ok(())
}

fn cmd_extract(path: &str, dest: &str) -> Res {
    let disc = Disc::open(path)?;
    let fs = disc.filesystem()?;
    let mut files = Vec::new();
    fs.walk(|p, e| files.push((p.to_string(), e.clone())))?;
    let mut bytes = 0u64;
    for (p, e) in &files {
        let out = Path::new(dest).join(p.replace('\\', "/"));
        if e.is_dir {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, fs.read_file(e)?)?;
            bytes += e.size as u64;
        }
    }
    println!("extracted {} entries, {} bytes", files.len(), bytes);
    Ok(())
}

/// Write `count` raw sectors from `lba` as the disc reader returns them (audio as 16-bit
/// stereo PCM; sectors the image does not hold as silence).
fn cmd_raw(path: &str, lba: &str, count: &str, out: &str) -> Res {
    let disc = Disc::open(path)?;
    let (lba, count): (u32, u32) = (lba.parse()?, count.parse()?);
    let mut buf = vec![0u8; count as usize * sr_disc::RAW_SECTOR];
    disc.read_raw(lba, count, &mut buf)?;
    std::fs::write(out, &buf)?;
    println!("{count} sectors from lba {lba} -> {out}");
    Ok(())
}

/// List the entries of one of the game's `.DAT` archives on the disc, or unpack one entry
/// (decompressed) to a file.
fn cmd_dat(path: &str, archive: &str, entry: Option<(&str, &str)>) -> Res {
    let disc = Disc::open(path)?;
    let fs = disc.filesystem()?;
    let e = fs.lookup(archive)?.ok_or_else(|| format!("{archive} is not on this disc"))?;
    let data = fs.read_file(&e)?;
    let arc = sr_disc::dat::Archive::parse(&data)?;
    match entry {
        None => {
            for e in arc.entries() {
                println!("{:16} offset {:8} stored {:8} size {:8} flags {}", e.name, e.offset, e.stored, e.size, e.flags);
            }
        }
        Some((name, out)) => {
            let e = arc.find(name).ok_or_else(|| format!("{name} is not in {archive}"))?;
            let bytes = arc.read(e)?;
            std::fs::write(out, &bytes)?;
            println!("{} ({} bytes) -> {out}", e.name, bytes.len());
        }
    }
    Ok(())
}

/// A file of the user's game: from a CD image (`.mds`, `.cue`, `.iso`) or a game folder.
fn game_file(game: &str, path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let p = Path::new(game);
    if p.is_dir() {
        let f = path.split('\\').fold(p.to_path_buf(), |a, part| a.join(part));
        return Ok(std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?);
    }
    let disc = Disc::open(game)?;
    let fs = disc.filesystem()?;
    let e = fs.lookup(path)?.ok_or_else(|| format!("{path} is not on this disc"))?;
    Ok(fs.read_file(&e)?)
}

/// What a track build takes from the user's game: the files of original track `template`.
fn track_templates(game: &str, template: u32) -> Result<sr_track::compile::Templates, Box<dyn std::error::Error>> {
    let mut files = std::collections::HashMap::new();
    let mut names = vec![format!("GFX\\MAP{template}2.DAT"), format!("DATA\\MAP{template}.DAT")];
    for c in 0..2 {
        for k in 1..=2 {
            names.push(format!("GFX\\ENVP{template}{c}{k}.DAT"));
        }
    }
    for (i, n) in names.into_iter().enumerate() {
        match game_file(game, &n) {
            Ok(d) => {
                files.insert(n, d);
            }
            // the environment maps are optional (the DOS game folder has only the 3dfx ones)
            Err(e) if i < 2 => return Err(e),
            Err(_) => {}
        }
    }
    let mut templates = sr_track::compile::Templates::new(template, files);
    for other in sr_track::compile::Templates::bits_tracks(template) {
        // not part of the built files: the game reads them by itself
        let added = game_file(game, &format!("GFX\\MAP{other}2.DAT")).map_err(|e| e.to_string()).and_then(|d| templates.add_bits(other, &d));
        if let Err(e) = added {
            println!("warning: {e}");
        }
    }
    Ok(templates)
}

/// A number given on the command line, or `default`.
fn number(args: &[&str], i: usize, default: u32) -> Result<u32, std::num::ParseIntError> {
    args.get(i).map_or(Ok(default), |v| v.parse())
}

/// Pack a scene for the game's `tracks` folder. With the game at hand both scenes are built, and
/// the packed one is written only when every file and everything beside them is the same.
fn cmd_track_pack(from: &str, to: &str, rest: &[&str]) -> Res {
    use sr_track::scene::Scene;
    let raw = std::fs::read(from)?;
    let time = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let mut scene = Scene::parse(&raw)?;
    if let Some(game) = rest.first() {
        // what can be seen from where goes with it (sr_track::sight)
        let (slot, template) = (number(rest, 1, 8)?, number(rest, 2, 3)?);
        let build = sr_track::compile::build(&scene, &mut Default::default(), &track_templates(game, template)?, slot)?;
        let table = build.sight.as_ref().ok_or("no table of what can be seen")?;
        let t = std::time::Instant::now();
        let (kept, threads) = (table.get().is_some(), std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1)));
        let sight = table.find(threads, &|| {}).ok_or("the search for what can be seen was stopped")?;
        let bytes = sight.to_bytes();
        println!("what can be seen from {} places: {} ({} bytes)", sight.places.len(), if kept { "in the scene already".to_string() } else { format!("found in {:.1} s", time(t) / 1000.0) }, bytes.len());
        scene.sight = Some(bytes);
    }
    let packed = sr_track::pack::pack(&scene)?;
    println!("{from}: {} bytes, packed {} bytes ({:.0} %) in {:.0} ms", raw.len(), packed.len(), packed.len() as f64 * 100.0 / raw.len() as f64, time(t));
    let again = Scene::parse(&packed)?;
    println!("  {} textures converted, {} in full colours", again.converted.len(), again.textures.len());
    if let Some(game) = rest.first() {
        let (slot, template) = (number(rest, 1, 8)?, number(rest, 2, 3)?);
        // each its own templates: a build unpacks them at its first use
        let build = |what: &str, bytes: &[u8]| -> Result<sr_track::compile::Build, Box<dyn std::error::Error>> {
            let templates = track_templates(game, template)?;
            let t = std::time::Instant::now();
            let scene = Scene::parse(bytes)?;
            let read = time(t);
            let build = sr_track::compile::build(&scene, &mut Default::default(), &templates, slot)?;
            println!("  {what}: read in {read:.0} ms, built in {:.0} ms", time(t) - read);
            Ok(build)
        };
        let (a, b) = (build("the scene", &raw)?, build("the packed one", &packed)?);
        if let Some(what) = a.difference(&b) {
            return Err(format!("the packed scene does not build the same track ({what}): not written").into());
        }
        let bytes: usize = a.files.iter().map(|(_, d)| d.len()).sum();
        println!("  both build the same {} files ({bytes} bytes), sky, dust and areas: {}", a.files.len(), a.summary);
    }
    std::fs::write(to, &packed)?;
    println!("-> {to}");
    Ok(())
}

/// What can be seen from where on a track (`sr_track::sight::Table::text`).
fn cmd_track_seen(from: &str, game: &str, to: &str, rest: &[&str]) -> Res {
    let scene = sr_track::scene::Scene::parse(&std::fs::read(from)?)?;
    let build = sr_track::compile::build(&scene, &mut Default::default(), &track_templates(game, number(rest, 1, 3)?)?, number(rest, 0, 8)?)?;
    let table = build.sight.as_ref().ok_or("no table of what can be seen")?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1));
    let sight = table.find(threads, &|| {}).ok_or("the search for what can be seen was stopped")?;
    std::fs::write(to, table.text(&sight))?;
    println!("-> {to}: {} objects, {} places", sight.objects, sight.places.len());
    Ok(())
}

fn cmd_track(args: &[&str]) -> Res {
    use sr_track::scene::Scene;
    match args {
        ["sample", out, rest @ ..] => {
            let s = match rest.first().map(|v| v.as_ref()) {
                Some("eight") => sr_track::sample::figure_eight(),
                v => sr_track::sample::ring_variant(v.map_or(Ok(0), |v| v.parse())?),
            };
            std::fs::write(out, s.to_bytes())?;
            println!("sample track -> {out}");
        }
        ["info", path] => {
            let s = Scene::parse(&std::fs::read(path)?)?;
            println!("{}: {:?}", path, s.meta.get("name").unwrap_or("(no name)"));
            println!("  {} textures and {} converted ones, {} materials, {} meshes, {} nodes, {} curves, {} locators", s.textures.len(), s.converted.len(), s.materials.len(), s.meshes.len(), s.nodes.len(), s.curves.len(), s.locators.len());
            let faces: usize = s.meshes.iter().map(|m| m.face_sizes.len()).sum();
            println!("  {faces} faces");
            let mut roles: BTreeMap<String, usize> = BTreeMap::new();
            for n in &s.nodes {
                *roles.entry(format!("{:?}", n.role)).or_default() += 1;
            }
            println!("  nodes by role: {roles:?}");
        }
        ["build", scene, game, out, rest @ ..] => {
            let (slot, template) = (number(rest, 0, 8)?, number(rest, 1, 3)?);
            let s = Scene::parse(&std::fs::read(scene)?)?;
            let templates = track_templates(game, template)?;
            let t0 = std::time::Instant::now();
            let build = sr_track::compile::build(&s, &mut Default::default(), &templates, slot)?;
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            for w in &build.warnings {
                println!("warning: {w}");
            }
            let n = build.write_to(Path::new(out))?;
            println!("{} ({ms:.0} ms): {n} files -> {out}", build.summary);
        }
        ["pack", from, to, rest @ ..] => cmd_track_pack(from, to, rest)?,
        ["seen", from, game, to, rest @ ..] => cmd_track_seen(from, game, to, rest)?,
        ["send", scene, rest @ ..] => {
            use sr_track::link::{Kind, Message, read_message, write_message};
            let port: u16 = rest.first().map_or(Ok(sr_track::link::DEFAULT_PORT), |v| v.parse())?;
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
            s.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
            write_message(&mut s, &Message::text(Kind::Hello, "client=srtool\nprotocol=1"))?;
            let hello = read_message(&mut s)?;
            println!("server: {}", hello.as_props().get("server").unwrap_or("?"));
            let t0 = std::time::Instant::now();
            write_message(&mut s, &Message { kind: Kind::Scene, payload: std::fs::read(scene)? })?;
            loop {
                let m = read_message(&mut s)?;
                match m.kind {
                    Kind::Log => println!("log: {}", String::from_utf8_lossy(&m.payload)),
                    Kind::Status => {
                        let p = m.as_props();
                        println!("{:6.0} ms  {}", t0.elapsed().as_secs_f64() * 1000.0, p.to_text().replace('\n', "  "));
                        if matches!(p.get("state"), Some("ready" | "error")) {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => return Err("usage: srtool track sample <out.srts> | info <scene.srts> | build <scene.srts> <game> <out dir> [slot [template]] | pack <in.srts> <out.srts> [<game> [slot [template]]] | seen <scene.srts> <game> <out.txt> [slot [template]] | send <scene.srts> [port]".into()),
    }
    Ok(())
}

fn cmd_le(path: &str) -> Res {
    let data = std::fs::read(path)?;
    let le = LeImage::parse(&data)?;
    println!("{path}: page size {}, {} fixups", le.page_size, le.fixups.len());
    println!(
        "entry obj{}:0x{:x}  stack obj{}:0x{:x}  auto data obj{}",
        le.entry_object, le.entry_offset, le.stack_object, le.stack_offset, le.auto_data_object
    );
    for o in &le.objects {
        println!(
            "  obj{} link 0x{:08x} vsize 0x{:06x} stored 0x{:06x} flags 0x{:04x}{}{}{}",
            o.number,
            o.link_base,
            o.virtual_size,
            o.data.len(),
            o.flags,
            if o.is_code() { " code" } else { " data" },
            if o.is_32bit() { " 32-bit" } else { " 16-bit" },
            if o.flags & sr_le::flags::ALIAS_1616 != 0 { " 16:16-alias" } else { "" },
        );
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for f in &le.fixups {
        *kinds.entry(format!("{:?} -> obj{}", f.kind, f.target_object)).or_default() += 1;
    }
    for (k, n) in kinds {
        println!("  {n:6} {k}");
    }
    Ok(())
}

/// Disassemble `len` bytes at link address `addr` (both hex) of an LE executable, with
/// its fixups applied at the objects' link addresses.
fn cmd_dis(path: &str, addr: &str, len: &str) -> Res {
    use iced_x86::{Decoder, DecoderOptions, Formatter, IntelFormatter};
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16);
    let (start, len) = (hex(addr)?, hex(len)?);
    let le = LeImage::parse(&std::fs::read(path)?)?;
    let bases: Vec<u32> = le.objects.iter().map(|o| o.link_base).collect();
    let images = le.relocate(&bases, |_| 0)?;
    let (o, img) = le
        .objects
        .iter()
        .zip(&images)
        .find(|(o, img)| start >= o.link_base && start < o.link_base + img.len() as u32)
        .ok_or("address outside every object")?;
    let from = (start - o.link_base) as usize;
    let code = &img[from..(from + len as usize).min(img.len())];
    let mut dec = Decoder::with_ip(32, code, start as u64, DecoderOptions::NONE);
    let mut fmt = IntelFormatter::new();
    let mut text = String::new();
    while dec.can_decode() {
        let ins = dec.decode();
        text.clear();
        fmt.format(&ins, &mut text);
        let at = (ins.ip() - start as u64) as usize;
        let bytes: String = code[at..at + ins.len()].iter().map(|b| format!("{b:02x}")).collect();
        println!("{:08x}  {bytes:24} {text}", ins.ip());
    }
    Ok(())
}

/// Generate the CRT shader library pack from a ShaderGlass checkout (its generated
/// headers under `ShaderGlass/Shaders`).
fn cmd_crt_pack(root: &str, out: Option<&str>, only: &[&str]) -> Res {
    let out = out.map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(sr_crt::pack::FILE_NAME));
    let t = std::time::Instant::now();
    let r = sr_crt::import::build_pack(Path::new(root), &out, only, &mut |m| println!("  {m}"))?;
    for s in &r.skipped {
        println!("skipped: {s}");
    }
    println!(
        "{}: {} presets, {} shaders ({:.1} MB of bytecode), {} textures ({:.1} MB), {:.1} MB in {:.1} s",
        out.display(),
        r.presets,
        r.shaders,
        r.shader_bytes as f64 / 1048576.0,
        r.textures,
        r.texture_bytes as f64 / 1048576.0,
        r.bytes as f64 / 1048576.0,
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

/// List a pack's presets (those whose key contains `filter`), with the parameters of each
/// when at most three match.
fn cmd_crt_list(pack: &str, filter: Option<&str>) -> Res {
    let p = sr_crt::Pack::open(Path::new(pack))?;
    println!("{}: {} presets in {} categories", p.index.source, p.index.presets.len(), p.index.categories.len());
    let hits: Vec<usize> = (0..p.index.presets.len()).filter(|&i| filter.is_none_or(|f| p.index.key(i).to_lowercase().contains(&f.to_lowercase()))).collect();
    for &i in &hits {
        let d = p.load(i, false)?;
        println!("{:5} {}  ({} passes, {} textures)", i, p.index.key(i), d.passes.len(), d.textures.len());
        if hits.len() <= 3 {
            for (n, pass) in d.passes.iter().enumerate() {
                println!("      pass {n}: {} {:?}", pass.shader.name, pass.options);
            }
            for u in d.user_params() {
                println!("      {} = {} ({} .. {} step {}) {}", u.name, u.default, u.min, u.max, u.step, u.description);
            }
        }
    }
    Ok(())
}

fn cmd_hash(paths: &[String]) -> Res {
    for p in paths {
        println!("{}  {p}", hex(&sha256(&std::fs::read(p)?)));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["disc", p] => cmd_disc(p),
        ["ls", p] => cmd_ls(p),
        ["extract", p, d] => cmd_extract(p, d),
        ["raw", p, l, n, o] => cmd_raw(p, l, n, o),
        ["dat", p, a] => cmd_dat(p, a, None),
        ["dat", p, a, e, o] => cmd_dat(p, a, Some((e, o))),
        ["le", p] => cmd_le(p),
        ["hash", ..] => cmd_hash(&args[1..]),
        ["dis", p, a] => cmd_dis(p, a, "100"),
        ["dis", p, a, n] => cmd_dis(p, a, n),
        ["crt-pack", r] => cmd_crt_pack(r, None, &[]),
        ["crt-pack", r, o] => cmd_crt_pack(r, Some(o), &[]),
        ["crt-pack", r, o, c] => cmd_crt_pack(r, Some(o), &c.split(',').collect::<Vec<_>>()),
        ["crt-list", p] => cmd_crt_list(p, None),
        ["crt-list", p, f] => cmd_crt_list(p, Some(f)),
        ["track", rest @ ..] => cmd_track(rest),
        _ => {
            eprintln!("usage: srtool disc|ls|extract|raw|dat|le|hash|dis|crt-pack|crt-list ... (see source header)");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
