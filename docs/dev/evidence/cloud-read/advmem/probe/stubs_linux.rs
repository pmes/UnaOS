//! What the harness stands in for: threads, descriptors, the disk, the words shown.
use super::*;
pub fn fs_tab_clear(_: u64) {} pub fn principal_ended(_: &str) -> bool { false } pub fn sys_name(_: u64) -> &'static str { "?" } pub fn dying() -> bool { false }
pub fn wait_clock(_: u64) -> Option<u64> { None }
pub fn is_linux_task() -> bool { crate::CUR.load(Ordering::Relaxed) != 0 }
pub mod fpu { pub fn release_slot(_: u64) {} }
pub mod reclock { pub fn release(_: u32, _: Option<u64>) {} }
pub mod thread { use super::super::proc::ProcInfo;
  pub fn proc_reaped(i: &ProcInfo) -> bool { i.kill.is_reaped() } pub fn all_gone(_: u32) -> bool { true } pub fn release_all(_: u32, _: u64) {} pub fn kill_group(_: u32) {}
  pub struct FaultMark; impl FaultMark { pub fn new() -> Self { FaultMark } } }
pub mod fd { use alloc::sync::Arc; pub struct Desc { pub k: crate::sync::Mutex<Kind> } #[derive(Clone)] pub struct FdEnt { pub d: Arc<Desc>, pub cloexec: bool }
  pub enum Kind { File { pin: crate::fs::openobj::ObjRef, read: bool, write: bool }, Dir {}, Pipe }
  pub fn lk<T>(m: &crate::sync::Mutex<T>) -> crate::sync::MutexGuard<'_, T> { m.lock() }
  pub fn out_push(b: &[u8]) { print!("      terminal: {}", String::from_utf8_lossy(b)); } }
pub mod sys { pub fn get(p: &super::super::LinuxProc, fd: u64) -> Option<alloc::sync::Arc<super::fd::Desc>> { p.fds.get(fd as usize).and_then(|s| s.as_ref()).map(|e| e.d.clone()) } }
pub mod cost { pub const LOOK: usize = 0; pub const READ: usize = 1; pub const FAULT: usize = 2; pub fn span(_: usize) -> Option<()> { None } }
pub mod pages { pub enum Got { Page(u64), Eof, No } pub fn give_back() -> bool { false } pub fn kept_bytes() -> u64 { 0 }
  pub fn page(_: &crate::fs::openobj::ObjRef, _: u64) -> Result<Got, crate::fs::vfs::VfsError> { Ok(Got::No) } }
pub mod memcard { use super::super::proc::ProcInfo; pub fn ended(i: &ProcInfo) -> String { format!("{} was stopped: the memory for programs is full. It held {} MB.\n", i.name.lock(), i.held.load(core::sync::atomic::Ordering::Relaxed) as u64 * 4096 >> 20) } }
pub mod filewait { use crate::fs::{openobj::ObjRef, vfs::VfsError, diskwait::Wait}; use alloc::vec::Vec;
  #[derive(Clone, Copy, PartialEq, Eq)] pub enum Miss { Busy, Disk, Gone } impl Miss { pub fn of(_: &ObjRef, _: &VfsError) -> Miss { Miss::Gone } }
  pub static ENDED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
  pub fn stat_page(_: &ObjRef) -> Result<(bool, u64, Option<u64>), VfsError> { Ok((false, 0, None)) } pub fn read_page(_: &ObjRef, _: u64, _: usize) -> Result<Vec<u8>, VfsError> { Ok(Vec::new()) }
  pub fn home_stat(_: &ObjRef, _: Option<&mut Wait>) -> Result<u64, VfsError> { Ok(0) } pub fn home_write(_: &ObjRef, _: u64, _: &[u8], _: Option<&mut Wait>) -> Result<(), Miss> { Ok(()) } }
