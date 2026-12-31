// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The Linux personality for the host tests: the memory files are the kernel's, by path; below them is what stands in for the rest.

#[path = "../../../kernel/src/arch/x86_64/linuxabi/callloop.rs"] pub mod callloop;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/cow.rs"] pub mod cow;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/elf.rs"] pub mod elf;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/exec.rs"] pub mod exec;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/fd.rs"] pub mod fd;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/choice.rs"] pub mod choice;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/folder.rs"] pub mod folder;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/holders.rs"] pub mod holders;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/lines.rs"] pub mod lines;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/loan.rs"] pub mod loan;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/memcard.rs"] pub mod memcard;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/oom.rs"] pub mod oom;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/pages.rs"] pub mod pages;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/slots.rs"] mod slots;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/space.rs"] mod space;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/tab.rs"] mod tab;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/table.rs"] mod table;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/thread.rs"] pub mod thread;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/vm.rs"] pub mod vm;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/who.rs"] pub mod who;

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
/// What `execve` has kept of the program to be is dropped; `true`: there was something.
pub fn forget_next(p: &proc::ProcInfo) -> bool { p.next(|n| n.take().is_some()) }
pub fn holders_sample() { holders::sample() }
pub const TASK_NAME: &str = "linuxabi";
pub static ACTIVE: AtomicBool = AtomicBool::new(true);

pub fn is_linux_task() -> bool { crate::arch::sched::current_name() == Some(TASK_NAME) }
pub fn wait_clock(_: u64) -> Option<u64> { None }
pub fn principal_ended(_: &str) -> bool { false }
pub fn sys_name(_: u64) -> &'static str { "?" }
pub fn dying() -> bool { false }
pub fn root_exited(_: u64, _: bool) {}
pub fn fs_tab_set(k: u64, v: u64) -> bool {
    let n = crate::LEFT.swap(usize::MAX, Ordering::SeqCst); // what stands in here is not what is tried
    FS.lock().unwrap().insert(k, v);
    crate::LEFT.store(n, Ordering::SeqCst);
    true
}
pub fn fs_tab_get(k: u64) -> Option<u64> { FS.lock().unwrap().get(&k).copied() }
pub fn fs_tab_clear(k: u64) { FS.lock().unwrap().remove(&k); }
static FS: std::sync::Mutex<std::collections::BTreeMap<u64, u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
pub fn push_fork_regs(_: u64, _: &[u64]) -> bool { true }
pub fn forget_regs(_: u64) {}
pub fn forget_address(k: u64) { fs_tab_clear(k); fpu::release_slot(k) }

/// The callee-saved registers and the arguments of a call: a test's frame is 64 words, `ktop` past the last.
const ARGS: [u64; 6] = [88, 96, 104, 112, 120, 128];
pub fn frame_args(ktop: u64) -> [u64; 6] { ARGS.map(|o| unsafe { *((ktop - o) as *const u64) }) }
pub fn set_frame_args(ktop: u64, v: [u64; 6]) { ARGS.iter().zip(v).for_each(|(o, x)| unsafe { *((ktop - o) as *mut u64) = x }) }

pub mod fpu { pub fn exec_reset(_: u64) {} pub fn save_live(_: &mut [u8; 512]) -> bool { false } pub fn restore_live(_: &[u8; 512]) -> bool { false } pub fn release_slot(k: u64) { HELD.lock().unwrap().retain(|h| *h != k) } pub fn hwcap() -> u64 { 0 } 
    /// Whose x87/SSE state there is.
    pub static HELD: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
    pub fn fork_into(k: u64) -> bool {
        let n = crate::LEFT.swap(usize::MAX, core::sync::atomic::Ordering::SeqCst); // what stands in here is not what is tried
        HELD.lock().unwrap().push(k);
        crate::LEFT.store(n, core::sync::atomic::Ordering::SeqCst);
        true
    }
}
pub mod remap {
    use super::proc::ProcInfo;
    pub fn forget_key(_: u64) {} pub fn forget_pid(_: u32) {} pub fn forget_all() {} pub fn fork_copy(_: &ProcInfo, _: u32, _: u64) -> bool { true }
    pub fn sig_stack(_: &ProcInfo, usp: u64, _: u64) -> (u64, [u8; 24]) { (usp - 128, [0; 24]) } pub fn sigreturn_restore(_: &ProcInfo, _: &[u8]) {}
}
pub mod ldso {
    /// Set: every program asks for the loader, and that finds one library missing.
    pub static MISSING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    pub fn forget(_: u64) {} pub fn fork_copy(_: u64, _: u64) -> bool { true }
    pub fn wants(_: &crate::fs::openobj::Pin) -> Result<bool, i64> { Ok(MISSING.load(core::sync::atomic::Ordering::SeqCst)) }
    pub fn load(_: &mut super::AddrSpace, _: &crate::fs::openobj::ObjRef, _: &str) -> Result<super::elf::Plan, String> { Err("/bin/x: needed libm.so not found (search: /lib)".into()) }
}
#[path = "../../../kernel/src/arch/x86_64/linuxabi/proc.rs"] pub mod proc;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/replace.rs"] pub mod replace;
#[path = "../../../kernel/src/arch/x86_64/linuxabi/signal.rs"] pub mod signal;
pub mod sys2 {
    use super::LinuxProc;
    pub fn is_self_exe(_: &LinuxProc, _: u64) -> bool { false } pub fn clone_settid(_: &mut LinuxProc, _: u64, _: [u64; 6], _: i64) {}
}
pub mod dev { pub fn up_of_wall(ms: u64) -> u64 { ms } pub struct Dev; }
pub mod names { pub fn forget() {} pub static HITS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0); }
pub mod reclock { pub fn release(_: u32, _: Option<u64>) {} }
pub mod sys {
    pub const RETRY: i64 = i64::MIN;
    pub const AT_FDCWD: i64 = -100;
    pub fn handle(p: &mut super::LinuxProc, i: &alloc::sync::Arc<super::proc::ProcInfo>, ktop: u64, nr: u64, a: [u64; 6]) -> i64 {
        match nr {
            56 => super::proc::clone(p, i, ktop, a),
            57 => super::proc::fork(p, i, ktop, 0, 0),
            59 => super::proc::execve(p, i, a[0], a[1], a[2]),
            61 => super::proc::wait4(p, i, a[0] as i64, a[1], a[2]),
            202 => super::thread::futex(p, i, a),
            435 => super::thread::clone3(p, i, ktop, a),
            _ => -38,
        }
    }
    pub fn resolve(p: &super::LinuxProc, _: i64, va: u64) -> Result<String, i64> { p.asp.read_cstr(va, 4096).map(|s| String::from_utf8(s).unwrap()).ok_or(-14) }
    pub fn resolve_str(_: &super::LinuxProc, s: &str) -> String { s.into() }
    pub fn write_desc(d: &super::fd::Desc, v: &[u8], _: Option<u64>, _: &str) -> i64 {
        match &mut *super::fd::lk(&d.k) { super::fd::Kind::Console => { super::fd::out_push(v); v.len() as i64 } super::fd::Kind::PipeW(p) => p.push(v, d.nonblock()), _ => -9 }
    }
    /// The kernel's own is in a file that names half the kernel; here it says that the rest of the sleep was written.
    pub fn sleep_left(p: &mut super::LinuxProc, _: u64, a: [u64; 6]) -> Result<(), i64> { if a[1] == 0 || p.asp.copy_out(a[1], &[1; 16], false) { Ok(()) } else { Err(-14) } }
    pub fn no_run(_: &str, _: &str) -> Result<(), i64> { Ok(()) }
    pub fn who() -> String { "a".into() }
    pub fn pin<T>(f: impl FnMut() -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> { { let mut f = f; f() } }
    pub fn hide(_: &str, _: &str, e: i64) -> i64 { e }
    pub fn errno(v: crate::fs::vfs::VfsError, e: i64) -> i64 { if crate::fs::vfs::is_busy(&v) { -11 } else { e } }
    pub fn look_errno(_: crate::fs::vfs::VfsError) -> i64 { -5 }
    pub fn losses(_: &crate::fs::openobj::ObjRef) -> u32 { 0 }
    pub fn get(p: &super::LinuxProc, fd: u64) -> Option<alloc::sync::Arc<super::fd::Desc>> { p.fds.get(fd as usize).and_then(|s| s.as_ref()).map(|e| e.d.clone()) }
}
pub mod sys3 {
    use super::fd::Pipe; use alloc::sync::Arc;
    pub enum Ext { EventFd { count: u64, semaphore: bool }, Epoll { items: Vec<(i32, u32, u64)> }, Sock { rx: Arc<Pipe>, tx: Arc<Pipe> }, Dev(super::dev::Dev) }
    pub fn flock_drop(_: usize) {} pub fn flock_reset() {}
}
pub mod cost { pub const LOOK: usize = 0; pub const READ: usize = 1; pub const FAULT: usize = 2; pub fn span(_: usize) -> Option<()> { None } pub fn call_t0() -> u64 { 0 } pub fn call(_: u64, _: u64, _: bool) {} }
pub mod calls { pub fn note(_: u32, _: u64, _: i64) {} }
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
    /// Bytes of changed pages that reached their files.
    pub static HOME: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    pub fn home_write(_: &ObjRef, _: u64, b: &[u8], _: Option<&mut Wait>) -> Result<(), Miss> { up().map_err(|_| Miss::Busy)?; HOME.fetch_add(b.len() as u64, Relaxed); Ok(()) }
}
