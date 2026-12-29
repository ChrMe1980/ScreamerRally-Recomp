//! What is drawn on Rally Japan: from every place on the road only what can be seen from there
//! (`sr_track::sight`; `docs/06-track-editor.md`, "What is drawn"). The original tracks have lists
//! for this that their makers made by hand; Japan's table is found by the program.
//!
//! The game's own scene has its table with it. For one that comes from Maya it is found in the
//! background, with half of the processor's threads and only what time they have to spare; until it is
//! there everything in view is drawn. *Save to game* puts it into the scene; the track editor also
//! keeps the last one for its next start (`<data>\\track-editor\\seen.bin`).

use std::sync::{Arc, Mutex};

use sr_track::sight::{Sight, Table};

/// The table looked for, or found last.
static LAST: Mutex<Option<Arc<Table>>> = Mutex::new(None);

/// How many threads look.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get() / 2).max(1)
}

/// For each of them: the game and every other program go first (the game's own priority is a little
/// raised, `crate::before_others`, and its lowest would be that of Maya's threads).
pub fn begin() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    // SAFETY: the calling thread's own handle
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

/// A track is in place, with this table: it is looked for unless it is there; the search for the
/// track before it ends.
pub fn look(table: Option<Arc<Table>>) {
    let before = std::mem::replace(&mut *LAST.lock().unwrap(), table.clone());
    if let Some(b) = before.filter(|b| table.as_ref().is_none_or(|t| !Arc::ptr_eq(b, t))) {
        b.stop();
    }
    let Some(table) = table.filter(|t| t.get().is_none()) else { return };
    let search = move || {
        let started = std::time::Instant::now();
        if let Some(s) = table.find(threads(), &begin) {
            crate::info!("Rally Japan: what can be seen from {} places found in {:.1} s ({} objects)", s.places.len(), started.elapsed().as_secs_f64(), s.objects);
            if let Some(f) = file()
                && let Err(e) = std::fs::write(&f, s.to_bytes())
            {
                crate::warn!("Rally Japan: {} cannot be written: {e}", f.display());
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("sight".into()).spawn(search) {
        crate::warn!("Rally Japan: everything is drawn, what can be seen cannot be looked for: {e}");
    }
}

fn file() -> Option<std::path::PathBuf> {
    crate::trackedit::dir().filter(|d| crate::trackedit::enabled() && d.is_dir()).map(|d| d.join("seen.bin"))
}

/// The one the track editor found last (`sr_track::sight::Sight::to_bytes`): used only when it is
/// for the same track.
pub fn kept() -> Option<Vec<u8>> {
    std::fs::read(file()?).ok()
}

/// The table of the race's track, once it is there.
pub fn table() -> Option<Arc<Sight>> {
    super::race_extras()?.sight.as_ref()?.get()
}
