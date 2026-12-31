// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! One test for each thing the reader of `docs/dev/evidence/cloud-read/advmem/REPORT.md` RAN against the memory rule: it states the
//! right behaviour. `fNN` = the finding. `books` is the reader's own check that held, kept against a relapse.

use crate::arch::linuxabi::{self as l, cow, fd, lines, memcard, oom, pages, proc, thread, vm, AddrSpace, LinuxProc, BRK_BASE, MMAP_BASE};
use crate::arch::sched::{self, on_stack, set_current, Task};
use crate::*;
use proc::ProcInfo;
use std::sync::Arc;

pub(crate) const MB: u64 = 1 << 20;
pub(crate) const PAGE: u64 = 4096;

// ---- the frame of a test ----

/// Run `f` in a process of its own, one test at a time.
pub(crate) fn alone(name: &str, f: fn()) {
    if std::env::var_os("LINUXMEM_ALONE").is_some() {
        return f();
    }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let o = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env("LINUXMEM_ALONE", "1")
        .env("MALLOC_ARENA_MAX", "1") // a thread that ends as the kernel's do leaves its arena
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap();
    print!("{}", String::from_utf8_lossy(&o.stdout));
    assert!(o.status.success(), "{name}: {}\n{}", o.status, String::from_utf8_lossy(&o.stderr));
}
macro_rules! tests { ($($(#[$m:meta])* $n:ident $b:block)*) => { $($(#[$m])* #[test] fn $n() { fn body() $b alone(concat!(module_path!(), "::", stringify!($n)), body) })* } }

/// The pool: `mib` MiB at a fixed place, taken page by page as they are touched.
pub(crate) fn boot(mib: u64) { boot_in(mib, 0, 0) }
/// The same with the lowest `short` ranges `each` MiB long, a 2 MiB hole after each.
pub(crate) fn boot_in(mib: u64, short: u64, each: u64) {
    unsafe extern "C" { fn mmap(a: *mut u8, l: usize, p: i32, f: i32, fd: i32, o: i64) -> *mut u8; }
    // SAFETY: a fresh anonymous mapping at an address nothing of this process uses (MAP_FIXED_NOREPLACE).
    let a = unsafe { mmap(0x10_0000_0000 as *mut u8, (mib * MB) as usize, 3, 0x22 | 0x4000 | 0x100000, -1, 0) } as u64;
    assert_eq!(a, 0x10_0000_0000);
    let k = Box::leak(vec![0u64; 1024].into_boxed_slice());
    arch::memory::KPML4.set((k.as_ptr() as u64 + 4095) & !4095).unwrap();
    let at = |k: u64| a + k * (each + 2) * MB;
    arch::memory::POOL.set((0..short).map(|k| (at(k), at(k) + each * MB)).chain([(at(short), a + mib * MB)]).collect()).unwrap();
    frames::init();
    assert!(fd::out_room());
}

/// The other tasks of the core run: who was asked to end is gone, time passes, the sweep runs.
pub fn others() {
    sched::tick();
    for _ in 0..2 {
        if NOW.fetch_add(60, Relaxed) > fs::BACK.load(Relaxed) { fs::BUSY.store(false, Relaxed) }
        proc::gc();
    }
}

/// What the terminal got.
pub(crate) fn said() -> String { let mut b = vec![0; 4096]; let n = fd::out_take(&mut b); b.truncate(n); String::from_utf8(b).unwrap() }
pub(crate) fn used() -> u64 { vm::POOL_PAGES_USED.load(Relaxed) }
pub(crate) fn ended() -> u64 { oom::ENDED.load(Relaxed) }
pub(crate) fn asked(i: &Arc<ProcInfo>) -> bool { i.kill.is_requested() }

pub(crate) fn mk(name: &str, ppid: u32, asp: AddrSpace, parent: Option<&ProcInfo>) -> Option<Arc<ProcInfo>> {
    let i = proc::make_info(proc::new_pid(), ppid, 1, asp, Arc::new(sched::KillSwitch::new()), |asp| LinuxProc {
        asp, brk: BRK_BASE, brk_mapped: BRK_BASE, mmap_next: MMAP_BASE, fds: vec![], fs_base: 0, cwd: "/".into(), umask: 0,
        sleep_until: None, exe: name.into(), principal: "a".into(), exe_obj: None,
    });
    if proc::register(&i, parent) { return Some(i) }
    i.give_back(&mut i.lp.lock());
    None
}
pub(crate) fn new(name: &str) -> Arc<ProcInfo> { mk(name, 1, AddrSpace::new().unwrap(), None).unwrap() }
pub(crate) fn fork(p: &Arc<ProcInfo>, name: &str) -> Option<Arc<ProcInfo>> {
    let c = p.lp.lock().asp.fork_cow()?;
    mk(name, p.pid, c, Some(p))
}
pub(crate) fn task(i: &ProcInfo) -> Task { Task { id: i.pid as u64, cr3: root(i), kill: Arc::as_ptr(&i.kill), own: false } }
pub(crate) fn root(i: &ProcInfo) -> u64 { i.pml4 }

/// `f` while `i` is the running program.
pub(crate) fn as_task<R>(i: &Arc<ProcInfo>, f: impl FnOnce() -> R) -> R {
    let old = set_current(Some(task(i)));
    let r = f();
    set_current(old);
    r
}
/// A write to `va` by `i` in ring 3: the page-fault path. `false` = the program ends.
pub(crate) fn touch(i: &Arc<ProcInfo>, va: u64) -> bool {
    let there = i.lp.lock().asp.is_mapped(va);
    as_task(i, || vm::fault(va, 4 | 2 | there as u64))
}
pub(crate) fn map(i: &Arc<ProcInfo>, len: u64, noreserve: bool) -> i64 {
    vm::mmap(&mut i.lp.lock(), 0, len, 3, 0x22 | if noreserve { 0x4000 } else { 0 }, u64::MAX, 0)
}
/// `len` bytes of a file, mapped to be read (`prot` 1) or, shared, written (3).
pub(crate) fn map_file(i: &Arc<ProcInfo>, len: u64, prot: u64) -> u64 {
    let mut p = i.lp.lock();
    let pin = Arc::new(fs::openobj::Pin { key: fs::openobj::ObjKey::Native(5), path: "/lib".into() });
    p.fds = vec![Some(fd::FdEnt { d: fd::Desc::new(fd::Kind::File { path: "/lib".into(), pos: 0, read: true, write: true, pin }, 0), cloexec: false })];
    vm::mmap(&mut p, 0, len, prot, if prot == 1 { 2 } else { 1 }, 0, 0) as u64
}
/// A program that holds `mib` MiB of its own.
pub(crate) fn holding(name: &str, mib: u64) -> Arc<ProcInfo> {
    let i = new(name);
    let v = map(&i, mib * MB, true) as u64;
    (0..mib * 256).for_each(|k| assert!(touch(&i, v + k * PAGE)));
    i
}
/// `i` takes pages until Linux programs have no room: their addresses.
pub(crate) fn fill(i: &Arc<ProcInfo>) -> u64 {
    let v = map(i, 2048 * MB, true) as u64;
    let mut n = 0;
    while usermem::room_linux() > 0 && ended() == 0 && touch(i, v + n * PAGE) { n += 1 }
    v + n * PAGE
}

/// What a task of process `pid` does in its last system call, as `dispatch` does it: it looks itself up and leaves. Never returns.
pub(crate) fn exit_call(pid: u64) {
    let info = proc::cur_info().expect("no process");
    assert_eq!(info.pid as u64, pid);
    proc::leave(info, 60, 0)
}
/// `i` ends by its own `exit`, on its own stack.
pub(crate) fn exits(i: &Arc<ProcInfo>) { on_stack(task(i), exit_call, i.pid as u64) }

/// `i` starts a thread that ends at once.
pub(crate) fn thread_once(i: &Arc<ProcInfo>, ktop: u64) {
    let tid = as_task(i, || thread::clone_thread(&mut i.lp.lock(), i, ktop, 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
    assert!(tid > 0, "clone: {tid}");
    let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
    on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, i.pid as u64);
}

fn end_all() { for i in proc::snapshot() { i.end(None); i.reaped.store(true, SeqCst) } others(); others(); assert!(proc::snapshot().iter().next().is_none()); }
#[path = "theirs.rs"] pub(crate) mod theirs;
#[path = "table.rs"] mod table;
#[path = "code.rs"] mod code;
