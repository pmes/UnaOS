// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Host tests of the kernel's Linux memory (LEDGER SR10930): `frames.rs`, `usermem.rs` and, of `linuxabi`, `space`, `table`, `vm`,
//! `cow`, `oom`, `pages`, `thread`, `fd`, `memcard` and `lines` are the kernel's own files, by path. This file and
//! `arch/linuxabi.rs` stand in for the rest. Page tables are real tables in a pool that is one anonymous mapping of the host.
//!
//! The pool is made once in a process, so each test runs in a process of its own ([`alone`]), one at a time: some touch 600 MB.
#![cfg(all(test, target_arch = "x86_64", target_os = "linux"))]
#![feature(allocator_ext)]
#![allow(dead_code, unused_imports, clippy::all)]

extern crate alloc;
extern crate self as spin;
extern crate self as x86_64;

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::alloc::{GlobalAlloc, Layout, System};

// ---- the kernel's words ----
/// `LINUXMEM_LOUD=1` shows the serial line.
pub fn loud() -> bool { std::env::var_os("LINUXMEM_LOUD").is_some() }
#[macro_export]
macro_rules! serial_println { ($($t:tt)*) => {
    if $crate::loud() { println!("      serial: {}", format!($($t)*)) }
    if $crate::LISTEN.load(core::sync::atomic::Ordering::SeqCst) { $crate::SERIAL.lock().unwrap().push(format!($($t)*)) }
} }
/// Set: what goes to the serial line is kept in [`SERIAL`].
pub static LISTEN: AtomicBool = AtomicBool::new(false);
pub static SERIAL: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
#[macro_export]
macro_rules! bootlog_println { ($($t:tt)*) => { $crate::serial_println!($($t)*) } }

// ---- `x86_64` and `spin`, as far as these files use them ----
pub struct Spin;
#[derive(Clone, Copy)]
pub struct VirtAddr(pub u64);
impl VirtAddr {
    pub fn new_truncate(v: u64) -> Self { VirtAddr(v) }
    pub fn try_new(v: u64) -> Result<Self, ()> { if v < 1 << 47 { Ok(VirtAddr(v)) } else { Err(()) } }
}
pub mod instructions {
    pub mod interrupts { pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R { crate::masked(f) } }
    pub mod tlb { pub fn flush(_: crate::VirtAddr) {} }
}

/// How deep in `without_interrupts` this core is.
pub static MASKED: AtomicUsize = AtomicUsize::new(0);
pub fn masked<R>(f: impl FnOnce() -> R) -> R {
    MASKED.fetch_add(1, SeqCst);
    let r = f();
    MASKED.fetch_sub(1, SeqCst);
    r
}

// ---- the heap: it counts what is out, and can be told to have nothing more ----
struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;
static OUT: AtomicUsize = AtomicUsize::new(0);
/// Set: no allocation is answered.
pub static DRY: AtomicBool = AtomicBool::new(false);
/// Allocations of more than this many bytes are refused.
pub static MOST: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Allocations of exactly this many bytes are refused ([`without`]).
pub static SIZE: AtomicUsize = AtomicUsize::new(usize::MAX);
/// `f` with a heap that has no place for an `Arc<T>` (`arc`) or a `Box<T>`, and for all else.
pub fn without<T, R>(arc: bool, f: impl FnOnce() -> R) -> R {
    SIZE.store(size_of::<T>() + if arc { 16 } else { 0 }, SeqCst);
    let r = f();
    SIZE.store(usize::MAX, SeqCst);
    r
}
/// So many allocations are answered still, then none ([`after`]).
pub static LEFT: AtomicUsize = AtomicUsize::new(usize::MAX);
/// `f` with a heap that answers `n` allocations and no more.
pub fn after<R>(n: usize, f: impl FnOnce() -> R) -> R {
    LEFT.store(n, SeqCst);
    let r = f();
    LEFT.store(usize::MAX, SeqCst);
    r
}
// SAFETY: the system's allocator, with a count beside it.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if DRY.load(Relaxed) || l.size() > MOST.load(Relaxed) || l.size() == SIZE.load(Relaxed) { return core::ptr::null_mut() }
        if LEFT.load(Relaxed) != usize::MAX && LEFT.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err() { return core::ptr::null_mut() }
        OUT.fetch_add(l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        OUT.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
pub fn heap_out() -> usize { OUT.load(Relaxed) }

// ---- the kernel around the files ----
pub mod sync {
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
    /// A lock that is taken already is a core that spins for ever: said at once. Who has it is written down, as in the kernel ([`release_task`]).
    pub struct Mutex<T: ?Sized> { taken: AtomicU64, v: core::cell::UnsafeCell<T> }
    pub struct MutexGuard<'a, T: ?Sized, R = crate::Spin>(&'a Mutex<T>, core::marker::PhantomData<R>);
    // SAFETY: as any lock: what is in it is reached by the one that has it.
    unsafe impl<T: ?Sized + Send> Sync for Mutex<T> {}
    unsafe impl<T: ?Sized + Send> Send for Mutex<T> {}
    const NOBODY: u64 = 0;
    fn me() -> u64 { crate::arch::sched::current_id().map_or(1, |t| t + 2) }
    /// Not set: which locks a task holds was not written down, for the kernel's list is off or full.
    pub static REGISTRY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);
    /// The locks that are held, by the place of their `taken`.
    static HELD: [AtomicUsize; 4096] = [const { AtomicUsize::new(0) }; 4096];
    fn note(a: usize, from: usize, to: usize) { assert!(HELD.iter().any(|h| h.compare_exchange(from, to, SeqCst, SeqCst).is_ok()), "{a:#x}: {from:#x} is not there") }
    /// The task died in the kernel: every lock it held is free. The kernel's (`sync.rs`) says so by the address too. How many there were.
    pub fn release_task(tid: u64) -> usize {
        crate::parktab::dead(tid); // as the kernel's, first and whether or not it knows of a lock
        if !REGISTRY.load(SeqCst) { return 0 }
        HELD.iter().filter(|h| {
            let a = h.load(SeqCst);
            // SAFETY: a lock that is written down is held, and outlives that: a test frees no record with a lock taken.
            a != 0 && unsafe { (*(a as *const AtomicU64)).compare_exchange(tid + 2, NOBODY, SeqCst, SeqCst) }.is_ok() && { h.store(0, SeqCst); true }
        }).count()
    }
    impl<T> Mutex<T> {
        pub const fn new(v: T) -> Self { Mutex { taken: AtomicU64::new(NOBODY), v: core::cell::UnsafeCell::new(v) } }
        pub fn lock(&self) -> MutexGuard<'_, T> { self.try_lock().expect("lock taken: a spin on this core") }
        pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> { 
            super::between(self as *const _ as usize);
            self.taken.compare_exchange(NOBODY, me(), SeqCst, SeqCst).ok()?;
            note(0, 0, &self.taken as *const _ as usize);
            Some(MutexGuard(self, core::marker::PhantomData))
        }
        pub fn get_mut(&mut self) -> &mut T { self.v.get_mut() }
        pub fn called(&self, _: &'static &'static str) {}
    }
    impl<T: ?Sized, R> core::ops::Deref for MutexGuard<'_, T, R> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.0.v.get() } } }
    impl<T: ?Sized, R> core::ops::DerefMut for MutexGuard<'_, T, R> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.0.v.get() } } }
    impl<T: ?Sized, R> Drop for MutexGuard<'_, T, R> { fn drop(&mut self) { let a = &self.0.taken as *const _ as usize; note(a, a, 0); self.0.taken.store(NOBODY, SeqCst) } }
}
/// Another task of this core runs just before a lock is asked for: `AT` = the places of the locks that count, `SKIP` = so many of them pass first.
pub static AT: std::sync::Mutex<Option<([(usize, usize); 2], usize, fn())>> = std::sync::Mutex::new(None);
/// Set: only where interrupts are open, as on one core.
pub static ONLY_OPEN: AtomicBool = AtomicBool::new(false);
fn between(a: usize) {
    let f = {
        let mut g = AT.lock().unwrap();
        let Some((r, skip, f)) = &mut *g else { return };
        if !r.iter().any(|(lo, hi)| (*lo..*hi).contains(&a)) { return }
        if ONLY_OPEN.load(SeqCst) && MASKED.load(SeqCst) > 0 { return }
        if *skip > 0 { *skip -= 1; return }
        let f = *f;
        *g = None;
        f
    };
    f()
}
pub mod callout {
    pub static POSTED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    pub fn post(_: &[u8], _: &[u8], _: &[u8], _: &[u8], _: u8, _: &[u8]) -> bool { POSTED.fetch_add(1, core::sync::atomic::Ordering::Relaxed); true }
    pub fn oom_end(_: usize) {}
}
pub mod procslot { pub const SLOT_ID_MAX: usize = 127; }
pub mod allocator {
    pub static FREE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(200 << 20);
    pub fn heap_free() -> usize { FREE.load(core::sync::atomic::Ordering::Relaxed) }
    pub fn heap_bounds() -> (usize, usize) { (0, 0) }
}
pub mod tests { pub fn defer(_: &str, _: fn()) -> bool { true } }
pub mod drivers {
    pub use crate::parktab;
    /// `KEEPS` = a task that may be asked to end is not ended where it stands: it got a place for that.
    pub mod block { pub static KEEPS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);
        /// As the kernel's: the task has a slot, and in it the mark.
        pub fn park_keeps(t: u64) -> bool { KEEPS.load(core::sync::atomic::Ordering::SeqCst) && crate::parktab::of(t).is_some_and(|s| s.keep.load(core::sync::atomic::Ordering::SeqCst)) }
        pub struct NoPark; impl NoPark { pub fn hold() -> Self { NoPark } } } }
/// The disk: one volume whose files are zeros; `BUSY` = it does not answer.
pub mod fs {
    use core::sync::atomic::{AtomicBool, Ordering::*};
    pub static BUSY: AtomicBool = AtomicBool::new(false);
    /// The number of every file's last change.
    pub static CHANGE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    /// It answers again at this `arch::ms`.
    pub static BACK: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    pub mod vfs {
        #[derive(Debug, Clone)] pub enum VfsError { NoSuchPath, Denied, Backend(&'static str) }
        pub const BUSY: &str = "busy"; pub const BUSY_WORDS: &str = "the disk is busy";
        pub fn is_busy(e: &VfsError) -> bool { matches!(e, VfsError::Backend("busy")) }
    }
    pub mod fat { pub enum FatError { Busy, Io } pub fn settle_dirent(_: u32) -> Result<(), FatError> { Ok(()) } }
    pub mod openobj {
        #[derive(Clone, Copy, PartialEq, Eq)] pub enum ObjKey { Native(u64), Fat { source: u32 } }
        pub struct Pin { pub key: ObjKey, pub path: String }
        pub type ObjRef = std::sync::Arc<Pin>;
        pub fn reap() {}
        /// The one program file there is, by its name, and its bytes.
        pub static PROGRAM: std::sync::Mutex<Option<(&str, Vec<u8>)>> = std::sync::Mutex::new(None);
        const PROG: ObjKey = ObjKey::Native(77);
        fn up() -> Result<(), super::vfs::VfsError> { if super::BUSY.load(core::sync::atomic::Ordering::Relaxed) { Err(super::vfs::VfsError::Backend(super::vfs::BUSY)) } else { Ok(()) } }
        pub fn open_obj(path: &str, _: bool, _: bool, _: &str) -> Result<ObjRef, super::vfs::VfsError> {
            up()?;
            match &*PROGRAM.lock().unwrap() { Some((n, _)) if *n == path => Ok(std::sync::Arc::new(Pin { key: PROG, path: path.into() })), _ => Err(super::vfs::VfsError::NoSuchPath) }
        }
        pub fn stat_obj(o: &ObjRef) -> Result<(bool, u64, u64), super::vfs::VfsError> {
            if o.key == PROG { up()?; return Ok((false, PROGRAM.lock().unwrap().as_ref().unwrap().1.len() as u64, 0)) }
            Ok((false, 4 << 30, 0))
        }
        /// Byte `k` of every file is `k % 251`.
        pub fn read_obj(o: &ObjRef, off: u64, n: usize) -> Result<Vec<u8>, super::vfs::VfsError> {
            if o.key == PROG { up()?; return Ok(PROGRAM.lock().unwrap().as_ref().unwrap().1.iter().skip(off as usize).take(n).copied().collect()) }
            Ok((off..off + n as u64).map(|k| (k % 251) as u8).collect())
        }
    }
    pub mod unafs {
        pub struct Fs; pub struct Inode { pub size: u64 }
        impl Fs {
            pub fn has_staged(&self) -> bool { false } pub fn view_number(&self) -> u64 { 1 } pub fn root_generation(&self) -> u64 { 1 }
            pub fn change_of(&self, _: u64) -> (u64, bool) { (super::CHANGE.load(core::sync::atomic::Ordering::Relaxed), false) } pub fn read_inode(&self, _: u64) -> Result<Inode, ()> { Ok(Inode { size: 4 << 30 }) }
        }
        pub fn with_unafs_read<R>(f: impl FnOnce(&Fs) -> R) -> Result<R, ()> { Ok(f(&Fs)) }
    }
    pub mod pathauth { pub fn session_principal() -> Option<String> { None } pub fn notice(_: &[u8], _: &[u8]) -> bool { false } pub fn notice_over(_: &[u8]) {} }
    pub mod users { pub fn lost_later(_: &str, _: String) {} }
    pub mod diskwait {
        /// The kernel's `ParkScope` with its mark set: one inside another has none of its own.
        pub struct Kept(Option<(&'static crate::parktab::Slot, u64)>);
        /// Another task runs just before the `n`th of these from now on: the mark of a sweep is taken right after one.
        pub static AT_KEPT: std::sync::Mutex<Option<(usize, fn())>> = std::sync::Mutex::new(None);
        pub fn kept() -> Kept {
            let mut g = AT_KEPT.lock().unwrap();
            let now = match &mut *g {
                Some((0, f)) if crate::MASKED.load(core::sync::atomic::Ordering::SeqCst) == 0 => Some(*f),
                Some((n, _)) if *n > 0 => { *n -= 1; None }
                _ => None,
            };
            if now.is_some() { *g = None }
            drop(g);
            if let Some(f) = now { f() }
            let Some(t) = crate::arch::sched::current_id() else { return Kept(None) };
            let had = crate::parktab::of(t);
            let s = if had.is_none() { crate::parktab::take_promised(t) } else { None };
            if let Some(s) = s.or(had) { s.keep.store(true, core::sync::atomic::Ordering::SeqCst) }
            Kept(s.map(|s| (s, t)))
        }
        impl Drop for Kept { fn drop(&mut self) { if let Some((s, t)) = self.0 { s.give(t) } } }
        pub const BOUND_MS: u64 = 30_000;
        /// The other tasks of the core may run here: what is measured is the core's time between two of these ([`longest`]).
        pub fn breathe() {
            use core::sync::atomic::Ordering::*;
            let h = REST.lock().unwrap().take();
            if let Some(f) = h { f() }
            let (n, t) = (BREATHS.fetch_add(1, Relaxed) + 1, cpu_ns());
            LONGEST.fetch_max(t - LAST.swap(t, Relaxed), Relaxed);
            if n == END_AT.load(Relaxed) && let Some(t) = crate::arch::sched::current() {
                // SAFETY: a switch outlives the task that has it.
                unsafe { (*t.kill).request() }
            }
        }
        pub fn pause() -> bool {
            breathe();
            let h = HOOK.lock().unwrap().take();
            if let Some(f) = h { f() }
            crate::arch::sched::current_kill_armed()
        }
        /// What another task does at the next rest of any kind.
        pub static REST: std::sync::Mutex<Option<fn()>> = std::sync::Mutex::new(None);
        /// What another task does at the next `pause`.
        pub static HOOK: std::sync::Mutex<Option<fn()>> = std::sync::Mutex::new(None);
        pub static BREATHS: super::super::AtomicU64 = super::super::AtomicU64::new(0);
        /// The running program is asked to end at this breath.
        pub static END_AT: super::super::AtomicU64 = super::super::AtomicU64::new(u64::MAX);
        static LAST: super::super::AtomicU64 = super::super::AtomicU64::new(0);
        static LONGEST: super::super::AtomicU64 = super::super::AtomicU64::new(0);
        /// This thread's own time on a core: what else the host does is not in it.
        fn cpu_ns() -> u64 {
            unsafe extern "C" { fn clock_gettime(c: i32, t: *mut [i64; 2]) -> i32; }
            let mut t = [0i64; 2];
            // SAFETY: `t` is a timespec; 3 = CLOCK_THREAD_CPUTIME_ID.
            unsafe { clock_gettime(3, &mut t) };
            t[0] as u64 * 1_000_000_000 + t[1] as u64
        }
        /// Microseconds of the longest time `f` keeps the core, and of all of it.
        pub fn longest<R>(f: impl FnOnce() -> R) -> (R, u64, u64) {
            use core::sync::atomic::Ordering::*;
            let t0 = cpu_ns();
            LAST.store(t0, Relaxed);
            LONGEST.store(0, Relaxed);
            let r = f();
            let t = cpu_ns();
            LONGEST.fetch_max(t - LAST.load(Relaxed), Relaxed);
            (r, LONGEST.load(Relaxed) / 1000, (t - t0) / 1000)
        }
        /// When the running system call first met a busy disk; 0 = not yet.
        pub static CALL_T0: super::super::AtomicU64 = super::super::AtomicU64::new(0);
        /// One sleep: the other tasks of the core run ([`crate::others`]).
        pub struct Wait(u64, bool, u8);
        impl Wait {
            pub const fn new() -> Self { Wait(0, true, 0) }
            pub const fn alone() -> Self { Wait(0, false, 0) }
            pub fn renew(&mut self, most: u8) -> bool { self.2 < most && { *self = Wait(0, false, self.2 + 1); true } }
            pub fn again(&mut self) -> bool {
                if self.0 == 0 { self.0 = Some(CALL_T0.load(core::sync::atomic::Ordering::Relaxed)).filter(|t| self.1 && *t != 0).unwrap_or(crate::arch::ms()) }
                if crate::arch::ms() - self.0 >= BOUND_MS { return false }
                crate::others();
                !crate::arch::sched::current_kill_armed()
            }
        }
    }
}

pub static NOW: AtomicU64 = AtomicU64::new(1000);
pub mod arch {
    pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R { crate::masked(f) }
    pub fn ms() -> u64 { crate::NOW.load(core::sync::atomic::Ordering::Relaxed) }
    pub fn ticks() -> u64 { ms() }
    pub fn now_cycles() -> u64 { 1 }
    pub mod percpu { pub struct Cpu { pub cpu_index: u32 } pub fn this_cpu() -> Cpu { Cpu { cpu_index: 0 } } }
    pub mod memory {
        pub static KPML4: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        pub static POOL: std::sync::OnceLock<Vec<(u64, u64)>> = std::sync::OnceLock::new();
        pub fn kernel_cr3() -> u64 { *KPML4.get().unwrap() }
        pub fn current_cr3() -> u64 { 0 }
        pub unsafe fn load_cr3(_: u64) {}
        pub fn current_slot() -> Option<usize> { None }
        pub fn selfbuild3_heap_window() -> (u64, u64) { (0, 0) }
        pub fn selfbuild3_usable_ram() -> Vec<(u64, u64)> { POOL.get().unwrap().clone() }
        pub fn region_is_usable(_: u64, _: u64) -> bool { true }
        pub fn translate(v: u64) -> Option<u64> { Some(v) }
    }
    pub mod gdt { pub const USER_CODE_SEL: u16 = 0x33; pub const USER_DATA_SEL: u16 = 0x2b; }
    pub mod sched;
    pub mod linuxabi;
}
#[path = "../../kernel/src/frames.rs"]
pub mod frames;
#[path = "../../kernel/src/usermem.rs"]
pub mod usermem;

#[path = "../../kernel/src/drivers/parktab.rs"]
pub mod parktab;

mod memtests;
pub use memtests::others;
