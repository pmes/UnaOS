// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — fs-core
//!
//! LNXZEROPAGE (LEDGER SR10336) — a disk that is BUSY is waited for; it is never an answer about the file.
//!
//! A busy volume refuses at once a caller that runs with interrupts masked (a syscall, a page fault): the refusal says
//! nothing about the bytes. Callers that turned it into "no bytes" mapped a page of zeros as program code. [`run`] asks
//! again after one tick of `drivers::block::busy_park` (the one sleeping wait for a busy disk: it probes the task's kill
//! before it sleeps), for at most [`BOUND_MS`]. Every other error is returned at once, unchanged. aarch64 never parks:
//! there `run` is one ask, as before.

use super::vfs::{is_busy, VfsError};
use crate::drivers::block::{busy_park, park_keep, park_renew, ParkScope, ParkStep, PARK_SITE_CLAIM};

/// The longest a caller waits for one answer. A park scope's own bound is about 6 s; one legal commit has been seen to
/// hold the native volume for 10 s, so the scope is renewed inside this bound.
pub const BOUND_MS: u64 = 30_000;
/// A park scope is renewed before its own deadline passes.
const RENEW_MS: u64 = 3_000;

/// One bounded, killable wait. The caller holds no lock another task of its core spins for.
pub struct Wait {
    t0: Option<u64>,
    opened: u64,
    scope: Option<ParkScope>,
    /// Inside a Linux program's syscall the bound is the syscall's, shared by all its waits.
    shared: bool,
    renewed: u8,
}

impl Wait {
    pub const fn new() -> Wait {
        Wait { t0: None, opened: 0, scope: None, shared: true, renewed: 0 }
    }

    /// A wait with a clock of its own (a page fault: the syscall clock belongs to another thread).
    #[allow(dead_code)] // x86 `linuxabi`
    pub const fn alone() -> Wait {
        Wait { t0: None, opened: 0, scope: None, shared: false, renewed: 0 }
    }

    /// Its bound is over: once more as long, with a clock of its own. `false`: that was done `most` times (SR11025).
    #[allow(dead_code)] // x86 `linuxabi`
    pub fn renew(&mut self, most: u8) -> bool {
        if self.renewed >= most {
            return false;
        }
        *self = Wait { renewed: self.renewed + 1, ..Wait::alone() };
        true
    }

    /// Sleep one tick before the next ask. `false` = stop asking: the bound passed, the task is being ended, or this
    /// task may not sleep here.
    pub fn again(&mut self) -> bool {
        let now = crate::arch::ms();
        let t0 = *self.t0.get_or_insert_with(|| if self.shared { call_clock(now) } else { now });
        if now.saturating_sub(t0) >= BOUND_MS {
            return false;
        }
        if self.scope.is_none() || now.saturating_sub(self.opened) >= RENEW_MS {
            self.scope = None; // the slot goes back before the new scope asks for one
            let s = ParkScope::open();
            if s.owns() { park_keep() } else { park_renew() } // the caller may hold its process's lock; a caller with a scope of its own keeps it
            self.scope = Some(s);
            self.opened = now;
        }
        match busy_park(PARK_SITE_CLAIM) {
            ParkStep::Slept => true,
            // Not here, or no slot for it: it does not sleep where it might be ended with a lock held (SR10957).
            ParkStep::Stop | ParkStep::NotMine => false,
        }
    }
}

fn call_clock(now: u64) -> u64 {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    if let Some(t) = crate::arch::linuxabi::wait_clock(now) {
        return t;
    }
    now
}

/// What [`kept`] gives.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
pub type Kept = ParkScope;

/// A park scope for a call that holds its process's lock: a task ended while it sleeps here gives the lock back first.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
pub fn kept() -> ParkScope {
    let s = ParkScope::open();
    park_keep();
    s
}

/// SR10528: may the current task start no write or read on `src` any more? It is a Linux program's that is being ended, and the
/// disk is not the system's: by the time the call gets there the disk may be the next person's.
pub fn over(src: crate::fs::fat::BlockSource) -> bool {
    dying() && crate::fs::sysdisk::left_out(src)
}

/// Is the current task a Linux program's that is being ended?
pub fn dying() -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    return crate::arch::linuxabi::dying();
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    false
}

/// `lnx-logout-held`: until this `arch::ms` a call in [`pause`] stays there, whatever it is asked; and that one does.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "witness"))]
pub static HOLD_TO: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "witness"))]
pub static HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// F66 (LEDGER SR10523): between two pieces of a long kernel call: the other tasks of this core run (a syscall is not
/// preempted, and the Log Out that ends this task may need the core). `true` = this task is being ended: the call stops here.
/// The caller may hold its process's lock ([`kept`]) and no other that is spun for.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
pub fn pause() -> bool {
    use crate::arch::sched;
    if sched::current_kill_armed() {
        return true;
    }
    let _s = kept();
    let may = breathe();
    #[cfg(feature = "witness")]
    while may && crate::arch::ms() < HOLD_TO.load(core::sync::atomic::Ordering::Acquire) {
        HELD.store(true, core::sync::atomic::Ordering::Release);
        sched::yield_now();
    }
    sched::current_kill_armed()
}

/// [`pause`] for work that is finished whatever is asked of the task: memory that goes back (SR10956). `true` = the others could run.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
pub fn breathe() -> bool {
    use crate::arch::sched;
    let _s = kept();
    let may = !sched::preemptoff::witness().0 && sched::current_id().is_some_and(crate::drivers::block::park_keeps);
    if may {
        sched::yield_now();
    }
    may
}

/// Ask the disk through `f`; while it answers busy, wait and ask again. `f` changed nothing when it answered busy.
pub fn run<T>(f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
    run_in(Some(&mut Wait::new()), f)
}

/// [`run`] inside a wait the caller owns: one bound for all the asks made in it. `None` = one ask, no wait.
pub fn run_in<T>(mut w: Option<&mut Wait>, mut f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
    loop {
        match f() {
            Err(e) if is_busy(&e) && w.as_deref_mut().is_some_and(Wait::again) => {}
            r => return r,
        }
    }
}
