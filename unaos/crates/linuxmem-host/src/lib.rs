// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Host tests of the kernel's Linux memory (LEDGER SR10930): `frames.rs`, `usermem.rs` and, of `linuxabi`, `space`, `table`, `vm`,
//! `cow`, `oom`, `pages`, `thread`, `fd`, `memcard` and `lines` are the kernel's own files, by path. This file and
//! `arch/linuxabi.rs` stand in for the rest. Page tables are real tables in a pool that is one anonymous mapping of the host.
//!
//! The pool is made once in a process, so each test runs in a process of its own ([`alone`]), one at a time: some touch 600 MB.
#![cfg(all(test, target_arch = "x86_64", target_os = "linux"))]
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
macro_rules! serial_println { ($($t:tt)*) => { if $crate::loud() { println!("      serial: {}", format!($($t)*)) } } }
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
// SAFETY: the system's allocator, with a count beside it.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if DRY.load(Relaxed) || l.size() > MOST.load(Relaxed) { return core::ptr::null_mut() }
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
    /// A lock that is taken already is a core that spins for ever: said at once.
    pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>);
    pub struct MutexGuard<'a, T: ?Sized, R = crate::Spin>(std::sync::MutexGuard<'a, T>, core::marker::PhantomData<R>);
    impl<T> Mutex<T> {
        pub const fn new(v: T) -> Self { Mutex(std::sync::Mutex::new(v)) }
        pub fn lock(&self) -> MutexGuard<'_, T> { self.try_lock().expect("lock taken: a spin on this core") }
        pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> { self.0.try_lock().ok().map(|g| MutexGuard(g, core::marker::PhantomData)) }
        pub fn get_mut(&mut self) -> &mut T { self.0.get_mut().unwrap() }
    }
    impl<T: ?Sized, R> core::ops::Deref for MutexGuard<'_, T, R> { type Target = T; fn deref(&self) -> &T { &self.0 } }
    impl<T: ?Sized, R> core::ops::DerefMut for MutexGuard<'_, T, R> { fn deref_mut(&mut self) -> &mut T { &mut self.0 } }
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
pub mod drivers { pub mod block { pub struct NoPark; impl NoPark { pub fn hold() -> Self { NoPark } } } }
/// The disk: one volume whose files are zeros; `BUSY` = it does not answer.
pub mod fs {
    use core::sync::atomic::{AtomicBool, Ordering::*};
    pub static BUSY: AtomicBool = AtomicBool::new(false);
    /// It answers again at this `arch::ms`.
    pub static BACK: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    pub mod vfs {
        #[derive(Debug, Clone)] pub enum VfsError { NoSuchPath, Backend(&'static str) }
        pub fn is_busy(e: &VfsError) -> bool { matches!(e, VfsError::Backend("busy")) }
    }
    pub mod fat { pub enum FatError { Busy, Io } pub fn settle_dirent(_: u32) -> Result<(), FatError> { Ok(()) } }
    pub mod openobj {
        #[derive(Clone, Copy, PartialEq, Eq)] pub enum ObjKey { Native(u64), Fat { source: u32 } }
        pub struct Pin { pub key: ObjKey, pub path: String }
        pub type ObjRef = std::sync::Arc<Pin>;
    }
    pub mod unafs {
        pub struct Fs; pub struct Inode { pub size: u64 }
        impl Fs {
            pub fn has_staged(&self) -> bool { false } pub fn view_number(&self) -> u64 { 1 } pub fn root_generation(&self) -> u64 { 1 }
            pub fn change_of(&self, _: u64) -> (u64, bool) { (1, false) } pub fn read_inode(&self, _: u64) -> Result<Inode, ()> { Ok(Inode { size: 4 << 30 }) }
        }
        pub fn with_unafs_read<R>(f: impl FnOnce(&Fs) -> R) -> Result<R, ()> { Ok(f(&Fs)) }
    }
    pub mod pathauth { pub fn session_principal() -> Option<String> { None } pub fn notice(_: &[u8], _: &[u8]) -> bool { false } pub fn notice_over(_: &[u8]) {} }
    pub mod users { pub fn lost_later(_: &str, _: String) {} }
    pub mod diskwait {
        pub struct Kept; pub fn kept() -> Kept { Kept }
        pub const BOUND_MS: u64 = 30_000;
        pub fn pause() -> bool { false }
        /// One sleep: the other tasks of the core run ([`crate::others`]).
        pub struct Wait(u64);
        impl Wait {
            pub const fn new() -> Self { Wait(0) }
            pub const fn alone() -> Self { Wait(0) }
            pub fn again(&mut self) -> bool {
                if self.0 == 0 { self.0 = crate::arch::ms() }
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
    pub mod percpu { pub struct Cpu { pub cpu_index: u32 } pub fn this_cpu() -> Cpu { Cpu { cpu_index: 0 } } }
    pub mod memory {
        pub static KPML4: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        pub static POOL: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
        pub fn kernel_cr3() -> u64 { *KPML4.get().unwrap() }
        pub fn current_cr3() -> u64 { 0 }
        pub unsafe fn load_cr3(_: u64) {}
        pub fn current_slot() -> Option<usize> { None }
        pub fn selfbuild3_heap_window() -> (u64, u64) { (0, 0) }
        pub fn selfbuild3_usable_ram() -> Vec<(u64, u64)> { vec![*POOL.get().unwrap()] }
        pub fn translate(v: u64) -> Option<u64> { Some(v) }
    }
    pub mod sched;
    pub mod linuxabi;
}
#[path = "../../kernel/src/frames.rs"]
pub mod frames;
#[path = "../../kernel/src/usermem.rs"]
pub mod usermem;

mod memtests;
pub use memtests::others;
