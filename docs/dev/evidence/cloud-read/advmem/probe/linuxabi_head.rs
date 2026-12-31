// GENERATED: this head is the harness's; everything after it is mod.rs's own text.
pub mod vm; pub mod cow; pub mod oom; pub mod proc;
#[path = "../stubs_linux.rs"] mod stubs;
pub use stubs::{thread, fd, filewait, pages, memcard, cost, sys, fpu, reclock, fs_tab_clear, is_linux_task, principal_ended, sys_name, dying, wait_clock};
use alloc::sync::Arc; use alloc::string::String; use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use fd::FdEnt;
use crate::arch::memory;
pub const TASK_NAME: &str = "linuxabi";
