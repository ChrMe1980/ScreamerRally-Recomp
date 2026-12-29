//! Bridges and overpasses: the port's extension for tracks whose road passes over itself
//! (`docs/06-track-editor.md`, "Bridges").
//!
//! The 1997 physics finds a car's ground with no heights: the first drivable polygon under a
//! point wins, whatever its height, and the nearest wall line and road direction are chosen
//! in the ground plane alone (`docs/re/track/physics.md`). Where two roads lie over one
//! another, a car is thrown between them. None of the original tracks has such a place.
//!
//! A track that has one carries a level table (`MAP<n>LEV.SR` in its graphics archive, made by
//! `sr_track::border::lev`; the 1997 game never opens it): the cells around each crossing and
//! the heights of their road points and wall lines. While such a track races, the two
//! searches (`32a70` ground, `33b6c` nearest wall line or road point) are run by the game's
//! own code as always, but first the 3 x 3 cells around the point keep only what lies at the
//! car's level: the drivable objects whose surface under the point (or whose height range,
//! where none is under it) lies from [`TOL_DOWN`] below the car's point to [`TOL_UP`] above it,
//! and the records within [`RECORD_BAND`] of its height. The cells' lists are put back right
//! after. Away from crossings, and on every track without a table, nothing changes.
//!
//! The car's height comes from the caller: the wheel and wall loops (`32d09`, `331b4`,
//! `33238`: ecx = car + 0Ch k, the point's y at +518h) and the road direction at the body
//! (`2aab8`: the car on the caller's stack, body y at +4DCh). Other callers (the start grid,
//! obstacles) keep the game's own result.
//!
//! On Rally Japan (`crate::japan`) the searches also stay inside the grid (a car thrown out of the
//! world made them read past their tables).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Machine;
use crate::cpu::HookFrame;
use crate::hooks::HookResult;
use crate::mem;

const GROUND_QUERY: u32 = 0x32a70;
const RECORD_QUERY: u32 = 0x33b6c;
const QUERY_X: u32 = 0x12eb50;
const QUERY_Z: u32 = 0x12eb58;
/// The nearest record found (`33b6c`), kept by its callers.
const FOUND_RECORD: u32 = 0x12eb5c;
/// The grid's row table, the model table, the race's track.
const GRID: u32 = 0x123720;
const MODELS: u32 = 0x147390;
const TRACK: u32 = 0x1435c0;

/// Return addresses of the callers whose car height is known.
const RET_WHEEL_GROUND: u32 = 0x32d0e;
const RET_WALL_GROUND: u32 = 0x331b9;
const RET_WALL_RECORD: u32 = 0x3323d;
const RET_ROAD_DIRECTION: u32 = 0x2aabd;

/// A car keeps to the drivable surfaces from this far above its wheel point...
pub const TOL_UP: f64 = 600.0;
/// ... to this far below it (a bridge's deck and the road under it must be farther apart:
/// `sr_track::border::BRIDGE_CLEARANCE`).
pub const TOL_DOWN: f64 = 1200.0;
/// Wall lines and road points within this height of the car's point.
pub const RECORD_BAND: f64 = 1200.0;

/// A drivable object of a cell near a crossing: its triangles in the world (seen as the game
/// sees them: model vertex + object position, turned by the object's heading) and its height
/// range.
struct Object {
    tris: Vec<[[f64; 3]; 3]>,
    bbox: [f64; 4],
    ymin: f64,
    ymax: f64,
}

/// A cell near a crossing: its record, its lists as loaded, the records' heights, and room
/// for the lists cut to one level.
struct Cell {
    addr: u32,
    lists: [(u32, u32); 3],
    objects: Vec<Object>,
    heights: [Vec<i32>; 2],
    scratch: [Vec<u8>; 3],
}

/// Cell record: pointers to list 0 (objects, 40h), the +08h road points (12 bytes), the +0Ch
/// wall lines (1Ch); their counts 14h further.
const LIST_FIELDS: [u32; 3] = [0x00, 0x08, 0x0c];
const RECORD_SIZE: [usize; 3] = [0x40, 12, 0x1c];

#[derive(Default)]
struct State {
    cells: HashMap<(i32, i32), Cell>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The track loader ran: the next race frame looks for the track's level table.
static LOADED: AtomicBool = AtomicBool::new(false);

pub fn install(m: &mut Machine) -> Result<(), String> {
    m.install_observer("ground query (bridges)", GROUND_QUERY, |m, f, tramp| query(m, f, tramp, 0))?;
    m.install_observer("nearest record query (bridges)", RECORD_QUERY, |m, f, tramp| query(m, f, tramp, 1))?;
    Ok(())
}

/// The track loader starts a load (`37c00`, edx = 1): the old table goes.
pub fn track_loading() {
    *STATE.lock().unwrap() = None;
    LOADED.store(true, Ordering::Relaxed);
}

/// Once per race frame: after a load, the track's level table (if it has one).
pub fn race_frame(m: &mut Machine) {
    if !LOADED.swap(false, Ordering::Relaxed) {
        return;
    }
    let state = load(m);
    if let Some(s) = &state {
        crate::info!("bridges: level table of {} cells near crossings", s.cells.len());
    }
    *STATE.lock().unwrap() = state;
}

fn rd(a: u32) -> u32 {
    unsafe { mem::rd32(a) }
}

/// The level table of the race's track, matched with the grid in memory.
fn load(m: &Machine) -> Option<State> {
    let track = rd(m.img.link(TRACK)) + 1;
    let path = format!("{}\\GFX\\MAP{track}2.DAT", crate::vfs::INSTALL_DIR);
    let entry = format!("MAP{track}LEV.SR");
    if !m.vfs.archive_names(&path)?.iter().any(|n| n.eq_ignore_ascii_case(&entry)) {
        return None;
    }
    let data = m.vfs.read_all(&path)?;
    let arc = sr_disc::dat::Archive::parse(&data).ok()?;
    let table = arc.read(arc.find(&entry)?).ok()?;
    let parsed = match parse(&table) {
        Ok(t) => t,
        Err(e) => {
            crate::warn!("bridges: {entry}: {e}");
            return None;
        }
    };
    let models = rd(m.img.link(MODELS));
    let rows = rd(m.img.link(GRID));
    let mut state = State::default();
    for ((r, c), heights) in parsed {
        let Some(addr) = cell_record(rows, r, c) else { continue };
        let lists: [(u32, u32); 3] = std::array::from_fn(|k| (rd(addr + LIST_FIELDS[k]), rd(addr + LIST_FIELDS[k] + 0x14)));
        if lists[1].1 as usize != heights[0].len() || lists[2].1 as usize != heights[1].len() {
            crate::warn!("bridges: cell {r},{c}: the level table does not match the grid; left as the game has it");
            continue;
        }
        let objects = (0..lists[0].1).filter_map(|i| object(models, lists[0].0 + 0x40 * i)).collect::<Vec<_>>();
        if objects.len() != lists[0].1 as usize {
            crate::warn!("bridges: cell {r},{c}: an object's model cannot be read; left as the game has it");
            continue;
        }
        let scratch = std::array::from_fn(|k| vec![0u8; RECORD_SIZE[k] * lists[k].1 as usize]);
        state.cells.insert((r, c), Cell { addr, lists, objects, heights, scratch });
    }
    Some(state)
}

/// `MAPnLEV.SR`: "SRLV", version 1, cells; per cell row, column (u16), road points, wall lines
/// (u32), their heights (i32).
fn parse(b: &[u8]) -> Result<Vec<((i32, i32), [Vec<i32>; 2])>, String> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or("truncated");
    if b.get(0..4) != Some(b"SRLV") || u32_at(4)? != 1 {
        return Err("not a version 1 level table".into());
    }
    let count = u32_at(8)? as usize;
    let mut o = 12;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let rc = b.get(o..o + 4).ok_or("truncated")?;
        let (r, c) = (u16::from_le_bytes([rc[0], rc[1]]) as i32, u16::from_le_bytes([rc[2], rc[3]]) as i32);
        let (n8, n1c) = (u32_at(o + 4)? as usize, u32_at(o + 8)? as usize);
        o += 12;
        let mut list = |n: usize| -> Result<Vec<i32>, String> {
            let v = (0..n).map(|k| u32_at(o + 4 * k).map(|x| x as i32)).collect::<Result<Vec<_>, _>>()?;
            o += 4 * n;
            Ok(v)
        };
        let h8 = list(n8)?;
        let h1c = list(n1c)?;
        out.push(((r, c), [h8, h1c]));
    }
    Ok(out)
}

/// A cell record's address (row = z cell, column = x cell), if the grid has the cell.
fn cell_record(rows: u32, r: i32, c: i32) -> Option<u32> {
    if !(0..256).contains(&r) || !(0..256).contains(&c) || !mem::readable(rows + 4 * r as u32, 4) {
        return None;
    }
    let row = rd(rows + 4 * r as u32);
    if row == u32::MAX || !mem::readable(row + 4 * c as u32, 4) {
        return None;
    }
    let cell = rd(row + 4 * c as u32);
    (cell != u32::MAX && mem::readable(cell, 0x28)).then_some(cell)
}

/// A drivable object's triangles as the physics sees them: the level-0 part of slot 0, the
/// first `[part + 14h]` polygons of order 0 (quads split v0-v2).
fn object(models: u32, obj: u32) -> Option<Object> {
    let i16_at = |a: u32| rd(a) as u16 as i16 as f64;
    let u16_at = |a: u32| rd(a) as u16 as u32;
    let model = rd(models + 4 * rd(obj));
    if !mem::readable(model, 0xc8) {
        return None;
    }
    let part = model + rd(model + 0x18);
    let verts = model + rd(part + 0x1c);
    let order = part + rd(part + 0x28);
    let count = rd(part + 0x14);
    let pos = [rd(obj + 8) as i32 as f64, rd(obj + 0xc) as i32 as f64, rd(obj + 0x10) as i32 as f64];
    let a = (rd(obj + 0x18) & 0x7ff) as f64 * std::f64::consts::TAU / 2048.0;
    let (cs, sn) = (a.cos(), a.sin());
    let world = |off: u32| -> [f64; 3] {
        let (x, y, z) = (i16_at(verts + off), i16_at(verts + off + 2), i16_at(verts + off + 4));
        [cs * x - sn * z + pos[0], y + pos[1], sn * x + cs * z + pos[2]]
    };
    let mut tris = Vec::new();
    for k in 0..count.min(4096) {
        let poly = part + u16_at(order + 2 * k);
        // 4 vertices: a quad split v0-v2; anything else: the triangle of the first three
        let n = if u16_at(poly + 6) == 4 { 4 } else { 3 };
        let v: Vec<[f64; 3]> = (0..n).map(|j| world(u16_at(poly + 8 + 2 * j))).collect();
        tris.push([v[0], v[1], v[2]]);
        if n == 4 {
            tris.push([v[0], v[2], v[3]]);
        }
    }
    let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let (mut ymin, mut ymax) = (f64::MAX, f64::MIN);
    for t in &tris {
        for p in t {
            bbox = [bbox[0].min(p[0]), bbox[1].min(p[2]), bbox[2].max(p[0]), bbox[3].max(p[2])];
            ymin = ymin.min(p[1]);
            ymax = ymax.max(p[1]);
        }
    }
    Some(Object { tris, bbox, ymin, ymax })
}

/// The heights of an object's surface under (x, z) (with the game's 16-unit nudge as margin).
fn heights_under(o: &Object, x: f64, z: f64) -> Vec<f64> {
    const MARGIN: f64 = 17.0;
    if x < o.bbox[0] - MARGIN || x > o.bbox[2] + MARGIN || z < o.bbox[1] - MARGIN || z > o.bbox[3] + MARGIN {
        return Vec::new();
    }
    let mut out = Vec::new();
    for t in &o.tris {
        let edge = |a: [f64; 3], b: [f64; 3]| (b[2] - a[2]) * (x - a[0]) - (b[0] - a[0]) * (z - a[2]);
        let (e0, e1, e2) = (edge(t[0], t[1]), edge(t[1], t[2]), edge(t[2], t[0]));
        let len = |a: [f64; 3], b: [f64; 3]| (b[0] - a[0]).hypot(b[2] - a[2]);
        let tol = |a: [f64; 3], b: [f64; 3]| -MARGIN * len(a, b);
        let inside = (e0 >= tol(t[0], t[1]) && e1 >= tol(t[1], t[2]) && e2 >= tol(t[2], t[0])) || (e0 <= -tol(t[0], t[1]) && e1 <= -tol(t[1], t[2]) && e2 <= -tol(t[2], t[0]));
        if !inside {
            continue;
        }
        // the plane's height at (x, z)
        let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        if n[1].abs() > 1e-9 {
            out.push(t[0][1] - (n[0] * (x - t[0][0]) + n[2] * (z - t[0][2])) / n[1]);
        }
    }
    out
}

/// The heights of the drivable surfaces under a world point (the track in memory).
pub fn surfaces(m: &Machine, x: f64, z: f64) -> Vec<f64> {
    let (models, rows) = (rd(m.img.link(MODELS)), rd(m.img.link(GRID)));
    let (col, row) = (cell_of(x as i32), cell_of(z as i32));
    let mut out = Vec::new();
    for (r, c) in (-1..=1).flat_map(|dr| (-1..=1).map(move |dc| (row + dr, col + dc))) {
        let Some(addr) = cell_record(rows, r, c) else { continue };
        let (list, count) = (rd(addr + LIST_FIELDS[0]), rd(addr + LIST_FIELDS[0] + 0x14));
        for o in (0..count.min(4096)).filter_map(|i| object(models, list + 0x40 * i)) {
            out.extend(heights_under(&o, x, z));
        }
    }
    out
}

/// All the road of the track in memory: its drivable triangles, with the road kind as material.
pub fn road(m: &Machine) -> Vec<sr_track::geom::Poly> {
    let (models, rows) = (rd(m.img.link(MODELS)), rd(m.img.link(GRID)));
    let mut out = Vec::new();
    for addr in (0..256).flat_map(|r| (0..256).filter_map(move |c| cell_record(rows, r, c))) {
        let (list, count) = (rd(addr + LIST_FIELDS[0]), rd(addr + LIST_FIELDS[0] + 0x14));
        for at in (0..count.min(4096)).map(|i| list + 0x40 * i) {
            let kind = rd(at + 0x3c);
            out.extend(object(models, at).into_iter().flat_map(|o| o.tris).map(|t| sr_track::geom::Poly { p: t.to_vec(), uv: vec![[0.0; 2]; 3], mat: kind }));
        }
    }
    out
}

/// The cell index of a world coordinate (`(c + 100000h) >> 13`).
fn cell_of(c: i32) -> i32 {
    c.wrapping_add(0x100000) >> 13
}

/// The 3 x 3 cells around a point lie inside the 256 x 256 grid.
pub fn walk_in_grid(x: i32, z: i32) -> bool {
    (1..=254).contains(&cell_of(x)) && (1..=254).contains(&cell_of(z))
}

/// The height of the car's point for a known caller.
fn query_height(m: &Machine, f: &HookFrame) -> Option<f64> {
    let ret = f.stack(0);
    let at = |link: u32| ret == m.img.link(link);
    if at(RET_WHEEL_GROUND) || at(RET_WALL_GROUND) || at(RET_WALL_RECORD) {
        Some(f32::from_bits(rd(f.ecx + 0x518)) as f64)
    } else if at(RET_ROAD_DIRECTION) {
        // the caller's [esp + 28h]: the car
        Some(rd(f.stack(1 + 0x28 / 4) + 0x4dc) as i32 as f64)
    } else {
        None
    }
}

/// The searches (`what` 0: ground, 1: nearest record), run by the game's own code on the
/// lists cut to the car's level.
fn query(m: &mut Machine, f: &mut HookFrame, tramp: u32, what: u32) -> HookResult {
    let (x, z) = (rd(m.img.link(QUERY_X)) as i32, rd(m.img.link(QUERY_Z)) as i32);
    if crate::japan::on() && !walk_in_grid(x, z) {
        // outside the grid: nothing found (the game would read past its tables)
        f.eax = 0;
        return HookResult::Return(0);
    }
    // per cut list: the cell's field, the list as loaded, the copy, its record size, which
    // records it holds
    let mut swaps: Vec<(u32, (u32, u32), u32, usize, Vec<usize>)> = Vec::new();
    {
        let mut guard = STATE.lock().unwrap();
        let Some(state) = guard.as_mut() else { return HookResult::Resume(tramp) };
        let (col, row) = (cell_of(x), cell_of(z));
        let near: Vec<(i32, i32)> = (-1..=1).flat_map(|dr| (-1..=1).map(move |dc| (row + dr, col + dc))).filter(|k| state.cells.contains_key(k)).collect();
        if near.is_empty() {
            return HookResult::Resume(tramp);
        }
        let Some(y) = query_height(m, f) else { return HookResult::Resume(tramp) };
        let band = (y - TOL_DOWN, y + TOL_UP);
        for key in near {
            let cell = state.cells.get_mut(&key).unwrap();
            // which list, and which of its entries to keep
            let (list, keep): (usize, Vec<bool>) = if what == 0 {
                let keep = cell
                    .objects
                    .iter()
                    .map(|o| {
                        let hs = heights_under(o, x as f64, z as f64);
                        if hs.is_empty() { o.ymax >= band.0 && o.ymin <= band.1 } else { hs.iter().any(|&h| h >= band.0 && h <= band.1) }
                    })
                    .collect();
                (0, keep)
            } else {
                let list = if f.eax == 0 { 1 } else { 2 };
                (list, cell.heights[list - 1].iter().map(|&h| (h as f64 - y).abs() <= RECORD_BAND).collect())
            };
            if keep.iter().all(|&k| k) {
                continue;
            }
            let (ptr, count) = cell.lists[list];
            let size = RECORD_SIZE[list];
            let scratch = &mut cell.scratch[list];
            let kept: Vec<usize> = keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect();
            for (n, &i) in kept.iter().enumerate() {
                let src = unsafe { mem::slice(ptr + (size * i) as u32, size as u32) };
                scratch[size * n..size * (n + 1)].copy_from_slice(src);
            }
            let field = cell.addr + LIST_FIELDS[list];
            unsafe {
                mem::wr32(field, scratch.as_ptr() as u32);
                mem::wr32(field + 0x14, kept.len() as u32);
            }
            swaps.push((field, (ptr, count), scratch.as_ptr() as u32, size, kept));
        }
    }
    if swaps.is_empty() {
        return HookResult::Resume(tramp);
    }
    let r = unsafe { crate::guest::call_guest(m, tramp, f.eax, f.edx, f.ebx, f.ecx) };
    let found = m.img.link(FOUND_RECORD);
    for (field, (ptr, count), copy, size, kept) in swaps {
        unsafe {
            mem::wr32(field, ptr);
            mem::wr32(field + 0x14, count);
            // a record found in the copy: the same record in the game's list
            let p = mem::rd32(found);
            if p >= copy && p < copy + (size * kept.len()) as u32 {
                let i = kept[(p - copy) as usize / size];
                mem::wr32(found, ptr + (size * i) as u32);
            }
        }
    }
    f.eax = r;
    HookResult::Return(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_bounds() {
        // the game's cells: (c + 100000h) >> 13; the 3 x 3 walk needs 1..=254
        assert!(walk_in_grid(0, 0));
        assert!(walk_in_grid(-1_040_000, 1_040_000));
        assert!(!walk_in_grid(-1_048_576, 0));
        assert!(!walk_in_grid(0, 1_048_576 - 8192));
        assert!(walk_in_grid(0, 1_048_576 - 8193));
        // the crash of 2026-11-26: a point at x -12.8 million (cell -1430)
        assert!(!walk_in_grid(-12_760_000, 0));
        assert!(!walk_in_grid(i32::MIN, 0));
    }

    #[test]
    fn table_and_heights() {
        let mut b = Vec::new();
        b.extend_from_slice(b"SRLV");
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&128u16.to_le_bytes());
        b.extend_from_slice(&127u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        for h in [10i32, 6000, -3] {
            b.extend_from_slice(&h.to_le_bytes());
        }
        let t = parse(&b).unwrap();
        assert_eq!(t, vec![((128, 127), [vec![10], vec![6000, -3]])]);
        assert!(parse(&b[..b.len() - 2]).is_err());
        assert!(parse(b"XXXX").is_err());
        // a deck at 6000 over a road at 0: both under the point, one each
        let o = |y: f64| Object { tris: vec![[[-100.0, y, -100.0], [-100.0, y, 100.0], [100.0, y, 100.0]], [[-100.0, y, -100.0], [100.0, y, 100.0], [100.0, y, -100.0]]], bbox: [-100.0, -100.0, 100.0, 100.0], ymin: y, ymax: y };
        assert_eq!(heights_under(&o(6000.0), 50.0, -40.0), vec![6000.0]);
        assert_eq!(heights_under(&o(0.0), 0.0, 0.0).len(), 2); // on the shared diagonal: both halves
        assert!(heights_under(&o(0.0), 300.0, 0.0).is_empty());
    }
}
