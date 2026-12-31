// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The Linux personality for the host tests: the memory files are the kernel's, by path; below them is what stands in for the rest.

#[path = "../../../kernel/src/arch/x86_64/linuxabi/cow.rs"] pub mod cow;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/elf.rs"] pub mod elf;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/exec.rs"] pub mod exec;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/fd.rs"] pub mod fd;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/choice.rs"] pub mod choice;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/folder.rs"] pub mod folder;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/holders.rs"] pub mod holders;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/lines.rs"] pub mod lines;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/memcard.rs"] pub mod memcard;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/oom.rs"] pub mod oom;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/pages.rs"] pub mod pages;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/space.rs"] mod space;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/table.rs"] mod table;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/thread.rs"] pub mod thread;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/vm.rs"] pub mod vm;

pub use space::*;
use space::{ADDR, CANON_MAX, NX, OWN, P, PS, U, W};
use super::memory;
use core::sync::atomic::{AtomicBool, Ordering};

/// Who holds the frame `f`, the cache of file pages with them.
pub fn holders_of(f: u64) -> u32 { cow::holders(f) }
/// The program has stored into the page `va` of a mapped file.
pub fn stored(a: &AddrSpace, va: u64) { a.mark_dirty(va) }
/// Two moves in the books: space 63 takes the frame `f` and lets go of it.
pub fn two_moves(f: u64) { holders::hold(63, f); holders::drop_one(63, f) }
pub fn holders_sample() { holders::sample() }
pub const TASK_NAME: &str = "linuxabi";
pub static ACTIVE: AtomicBool = AtomicBool::new(true);

pub fn is_linux_task() -> bool { crate::arch::sched::current_name() == Some(TASK_NAME) }
pub fn wait_clock(_: u64) -> Option<u64> { None }
pub fn principal_ended(_: &str) -> bool { false }
pub fn sys_name(_: u64) -> &'static str { "?" }
pub fn dying() -> bool { false }
pub fn root_exited(_: u64, _: bool) {}
pub fn fs_tab_set(k: u64, v: u64) { FS.lock().unwrap().insert(k, v); }
pub fn fs_tab_get(k: u64) -> Option<u64> { FS.lock().unwrap().get(&k).copied() }
pub fn fs_tab_clear(k: u64) { FS.lock().unwrap().remove(&k); }
static FS: std::sync::Mutex<std::collections::BTreeMap<u64, u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
pub fn push_fork_regs(_: u64, _: &[u64]) {}
pub fn forget_address(k: u64) { fs_tab_clear(k) }

pub mod proc {
    pub use super::table::*;
    pub const MAX_PROCS: usize = 16;
    pub fn clone(_: &mut super::LinuxProc, _: &alloc::sync::Arc<ProcInfo>, _: u64, _: [u64; 6]) -> i64 { -38 }
}
pub mod fpu { pub fn release_slot(_: u64) {} pub fn hwcap() -> u64 { 0 } pub fn fork_into(_: u64) -> bool { true } }
pub mod remap { pub fn forget_key(_: u64) {} }
pub mod ldso { pub fn forget(_: u64) {} }
pub mod dev { pub fn up_of_wall(ms: u64) -> u64 { ms } pub struct Dev; }
pub mod names { pub fn forget() {} pub static HITS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0); }
pub mod reclock { pub fn release(_: u32, _: Option<u64>) {} }
pub mod signal {
    pub fn post(_: u32, _: u64) {} pub fn reset() {} pub fn forget(_: u32) {}
    pub fn thread_new(_: &super::proc::ProcInfo, _: u32) {} pub fn thread_end(_: u32, _: u32) {}
}
pub mod sys {
    pub const RETRY: i64 = i64::MIN;
    pub fn who() -> String { "a".into() }
    pub fn pin<T>(f: impl FnMut() -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> { { let mut f = f; f() } }
    pub fn hide(_: &str, _: &str, e: i64) -> i64 { e }
    pub fn errno(_: crate::fs::vfs::VfsError, e: i64) -> i64 { e }
    pub fn look_errno(_: crate::fs::vfs::VfsError) -> i64 { -5 }
    pub fn losses(_: &crate::fs::openobj::ObjRef) -> u32 { 0 }
    pub fn get(p: &super::LinuxProc, fd: u64) -> Option<alloc::sync::Arc<super::fd::Desc>> { p.fds.get(fd as usize).and_then(|s| s.as_ref()).map(|e| e.d.clone()) }
}
pub mod sys3 {
    use super::fd::Pipe; use alloc::sync::Arc;
    pub enum Ext { EventFd { count: u64, semaphore: bool }, Epoll { items: Vec<(i32, u32, u64)> }, Sock { rx: Arc<Pipe>, tx: Arc<Pipe> }, Dev(super::dev::Dev) }
    pub fn flock_drop(_: usize) {} pub fn flock_reset() {}
}
pub mod cost { pub const LOOK: usize = 0; pub const READ: usize = 1; pub const FAULT: usize = 2; pub fn span(_: usize) -> Option<()> { None } }
pub mod filewait {
    use crate::fs::{diskwait::Wait, openobj::ObjRef, vfs::VfsError, BUSY};
    use core::sync::atomic::Ordering::Relaxed;
    #[derive(Clone, Copy, PartialEq, Eq)] pub enum Miss { Busy, Disk, Gone }
    impl Miss { pub fn of(_: &ObjRef, e: &VfsError) -> Miss { if crate::fs::vfs::is_busy(e) { Miss::Busy } else { Miss::Gone } } }
    pub static ENDED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    fn up() -> Result<(), VfsError> { if BUSY.load(Relaxed) { Err(VfsError::Backend("busy")) } else { Ok(()) } }
    pub fn stat_page(_: &ObjRef) -> Result<(bool, u64, Option<u64>), VfsError> { up().map(|_| (false, 4 << 30, None)) }
    pub fn read_page(_: &ObjRef, _: u64, n: usize) -> Result<Vec<u8>, VfsError> { up().map(|_| vec![7; n]) }
    pub fn home_stat(_: &ObjRef, _: Option<&mut Wait>) -> Result<u64, VfsError> { up().map(|_| 4 << 30) }
    pub fn home_write(_: &ObjRef, _: u64, _: &[u8], _: Option<&mut Wait>) -> Result<(), Miss> { up().map_err(|_| Miss::Busy) }
}
