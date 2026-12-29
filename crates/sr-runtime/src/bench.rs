//! A test bench for pieces of the original program (`#[cfg(test)]`): the real image in memory, with
//! whatever a test installs; its code run from one address to another, no game, no window. The
//! routines that load, draw or print are replaced by a recorder, so what they are called with can be
//! looked at. Needs the game (`SR_TEST_DISC`: a disc image, or a folder with the disc's files):
//! such tests are `#[ignore]`d.
//!
//! The machine is one per process: a bench holds a lock for as long as it lives.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::Machine;
use crate::cpu::HookFrame;
use crate::guest::{self, EntryRegs};
use crate::hooks::{Arena, Handler, HookResult, Hooks};
use crate::mem::{self, LoadedImage};
use crate::vfs::{INSTALL_DIR, Vfs};

/// The game to test with (`SR_TEST_DISC`).
pub fn disc() -> PathBuf {
    std::env::var_os("SR_TEST_DISC").expect("SR_TEST_DISC: a disc image, or a folder with the disc's files").into()
}

static ONE: Mutex<()> = Mutex::new(());

/// For tests that need what is one per process (the machine, `crate::vfs`'s files in memory).
pub fn alone() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A machine with the game's program loaded and nothing installed. (The one before it stays in
/// memory: `crate::machine` hands out references without an end.)
pub fn machine(disc: &Path, c_root: &Path) -> &'static mut Machine {
    let vfs = if disc.is_dir() {
        Vfs::from_folder(disc.to_path_buf(), c_root.to_path_buf())
    } else {
        Vfs::new(Box::leak(Box::new(sr_disc::Disc::open(disc).unwrap())), c_root.to_path_buf())
    };
    let vfs = vfs.unwrap();
    let exe = vfs.read_all(&format!("{INSTALL_DIR}\\START0\\STRT3FX.EXE")).expect("START0\\STRT3FX.EXE");
    let mut arena = Arena::new(1 << 20);
    let scratch = arena.reserve(256);
    let m = Box::leak(Box::new(Machine {
        img: LoadedImage::load(&sr_le::LeImage::parse(&exe).unwrap(), 0).unwrap(),
        profile: &crate::profile::PROFILES[0],
        arena,
        scratch,
        hooks: Hooks::default(),
        sel: Default::default(),
        lowmem: Default::default(),
        vfs,
        dos: Default::default(),
        dpmi: Default::default(),
        ports: Default::default(),
        cd: Default::default(),
        digi: crate::sos_digi::Digi::new(None),
        widescreen: Default::default(),
        options: Default::default(),
        unlock: Default::default(),
        extracars: Default::default(),
        japan: Default::default(),
        lod: Default::default(),
        visibility: Default::default(),
        ui2d: Default::default(),
        autopilot: Default::default(),
        rumble: Default::default(),
        kinds: Default::default(),
        interp: Default::default(),
        world: Default::default(),
        native: Default::default(),
        audio: None,
        segjit: Default::default(),
        glide: None,
        pending_backend: None,
        vif: Default::default(),
        sched: None,
        pm_vectors: [(0, 0); 256],
        rm_vectors: [0; 256],
        exc_handlers: [(0, 0); 32],
        video_mode: 3,
        env_linear: 0,
        program: String::new(),
        stack_base: 0,
        stack_top: 0,
        exit_code: None,
        stats: Default::default(),
        seg_sites: Default::default(),
        step_trace: None,
    }));
    // (its save goes through a copy, as `crate::unlock` sees to in the game)
    m.unlock.enabled = true;
    crate::vfs::set_extended_files([]);
    unsafe { crate::MACHINE = m };
    crate::machine()
}

/// A call of a routine that is replaced: its address and what it was given.
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub routine: u32,
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
    /// The third word on the stack above the return address.
    pub stack3: u32,
}

static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());
/// Where the last run ended, and the guest's ESP there.
static STOPPED: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// Draws a sprite: eax = the sprite file, ecx = the number, edx / ebx = x / y.
pub const SPRITE: u32 = 0xbfcae;
/// Draws a plate: the list's (ecx = the number), the garage's (eax).
pub const LIST_PLATE: u32 = 0xbfe65;
pub const GARAGE_PLATE: u32 = 0x3bb20;
/// Puts a scene entry (ebx) on the screen; makes one of a name (ebx = where its number goes);
/// gives one back (edx).
pub const SHOW: u32 = 0x20cd0;
pub const SCENE_ENTRY: u32 = 0x20620;
pub const RELEASE: u32 = 0x20800;
/// `sprintf`: the third word on the stack is the car's digit.
pub const PRINT: u32 = 0x52e12;
/// Reads a section of a data file (ecx = where to).
pub const SECTION: u32 = 0x39e80;
fn recorder(_: &mut Machine, f: &mut HookFrame, arg: u32) -> HookResult {
    let (routine, bytes) = (arg >> 8, arg as u8);
    CALLS.lock().unwrap().push(Call { routine, eax: f.eax, ebx: f.ebx, ecx: f.ecx, edx: f.edx, stack3: f.stack(3) });
    if routine == SCENE_ENTRY {
        f.eax = 0;
    }
    HookResult::Return(bytes as u16)
}

fn stopper(_: &mut Machine, f: &mut HookFrame, at: u32) -> HookResult {
    *STOPPED.lock().unwrap() = Some((at, f.guest_esp()));
    HookResult::Resume(guest::exit_trampoline as *const () as usize as u32)
}

pub struct Run {
    pub stop: u32,
    /// The guest's ESP at the start and at the end.
    pub esp: [u32; 2],
    pub calls: Vec<Call>,
}

impl Run {
    /// The calls of one routine, `what` of each.
    pub fn of(&self, routine: u32, what: fn(&Call) -> u32) -> Vec<u32> {
        self.calls.iter().filter(|c| c.routine == routine).map(what).collect()
    }
}

pub struct Bench {
    pub m: &'static mut Machine,
    pub stack: u32,
    _one: MutexGuard<'static, ()>,
}

impl Bench {
    /// The program as in the file, `install` applied, then the recorder in the place of `routines`
    /// (address, bytes of arguments it takes off the stack) and an end at `stops`.
    pub fn new(disc: &Path, c_root: &Path, routines: &[(u32, u16)], stops: &[u32], install: impl FnOnce(&mut Machine)) -> Bench {
        let one = alone();
        let m = machine(disc, c_root);
        install(m);
        let mut hook = |name, at: u32, handler: Handler, arg| {
            let now = unsafe { mem::slice(m.img.link(at), 5) }.to_vec();
            m.install_hook_arg(name, at, &now, handler, arg).unwrap();
        };
        routines.iter().for_each(|&(at, bytes)| hook("routine", at, recorder, at << 8 | bytes as u32));
        stops.iter().for_each(|&at| hook("stop", at, stopper, at));
        Bench { m, stack: mem::alloc_guest(0x80000).unwrap(), _one: one }
    }

    pub fn at(&self, link: u32) -> u32 {
        self.m.img.link(link)
    }
    pub fn rd(&self, link: u32) -> u32 {
        unsafe { mem::rd32(self.at(link)) }
    }
    pub fn wr(&self, link: u32, v: u32) {
        unsafe { mem::wr32(self.at(link), v) }
    }
    /// A local variable of the piece of code that ran last.
    pub fn local(&self, offset: u32) -> u32 {
        unsafe { mem::rd32(self.stack + 0x40000 + offset) }
    }

    /// The program's code from `from` to the first stop, with these registers and local
    /// variables (offset from ESP, value).
    pub fn run(&self, from: u32, regs: EntryRegs, locals: &[(u32, u32)]) -> Run {
        let esp = self.stack + 0x40000;
        CALLS.lock().unwrap().clear();
        *STOPPED.lock().unwrap() = None;
        unsafe {
            locals.iter().for_each(|&(o, v)| mem::wr32(esp + o, v));
            guest::enter(EntryRegs { esp, eip: self.at(from), ..regs });
            // (a piece cut out may leave values on the FPU's stack)
            core::arch::asm!("fninit");
        }
        let (stop, end) = STOPPED.lock().unwrap().take().unwrap();
        Run { stop, esp: [esp, end], calls: CALLS.lock().unwrap().clone() }
    }
}
