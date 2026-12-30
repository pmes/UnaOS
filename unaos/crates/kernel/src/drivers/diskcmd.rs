// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — driver (what every SSD command shares: how long it may take, who holds the disk, what a miss costs)
//!
//! DISKSLOW (LEDGER SR10840). Until now one command that took more than a second closed the disk until restart. A drive
//! that cleans its flash under a heavy build pauses for longer than that and is well.
//!
//! * [`bound_ms`] sizes the wait to the command. Neither ATA (ACS) nor NVMe gives a command a longest time; ACS says of
//!   FLUSH CACHE that it may take more than 30 s. The figures are this file's, with the reason beside each.
//! * A miss is followed by the controller's own recovery (`ahci::recover`, `nvme::recover`), then the SAME command is
//!   issued once more ([`ATTEMPTS`]). The holder keeps the disk throughout and one command is outstanding at a time, so
//!   no later write can pass the one that is tried again; and it is tried again only when the controller has let go of
//!   the first (engine stopped and link reset; completion seen, or controller disabled), so the first cannot land late.
//! * A command the device ANSWERED with an error is never tried again here. For a flush that matters: the drive may have
//!   dropped what it could not write, and a second flush would then answer Ok for data that is gone.
//! * A disk is closed only when its recovery fails, or when [`STRIKES`] commands in a row missed every attempt although
//!   each recovery succeeded (it answers a reset and does no work).
//!
//! [`Loan`]: a command runs with NO lock held. The holder takes the disk's record out under a short masked lock and puts
//! it back after; a caller that finds it out waits its own bound and is told Busy. If the holder's task dies the record
//! comes back marked `stale`, and the next holder recovers the controller before its own command.

use crate::drivers::masklock::MaskedMutex;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering::*};

/// What a command asks of the device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// IDENTIFY, SMART, queue management: answered from the device's own memory.
    Admin,
    Read,
    Write,
    Flush,
}

/// The issue and one more.
pub const ATTEMPTS: u32 = 2;
/// Commands in a row that missed every attempt before a disk that still answers its resets is closed.
pub const STRIKES: u32 = 3;
/// How long another caller waits for a held disk before it is told Busy (it issued nothing and may ask again).
pub const T_HOLD_MS: u64 = 1_500;

/// How long one attempt of a command may take, in ms, for `bytes` of data.
pub fn bound_ms(kind: Kind, bytes: usize) -> u64 {
    let b = inject::bound();
    if b != 0 {
        return b;
    }
    // One MiB a second is slower than any disk these drivers serve.
    let data = (bytes as u64).div_ceil(1024);
    match kind {
        Kind::Admin => 5_000,
        // A read waits behind the drive's own housekeeping, or its retries on a weak sector.
        Kind::Read => 5_000 + data,
        // A write waits for a block to be erased, and on a drive with a full cache for part of the cache to drain.
        Kind::Write => 10_000 + data,
        // The whole volatile cache goes to the medium.
        Kind::Flush => 30_000,
    }
}

/// Task id of the caller, never 0 (before the scheduler runs there is one context).
fn me() -> u64 {
    crate::arch::sched::current_id().filter(|&t| t != 0).unwrap_or(u64::MAX)
}

static FORCE_RENDER_TID: AtomicU64 = AtomicU64::new(0);

/// Is this the task that draws the screen? It never waits for a held disk: it is told Busy at once.
pub fn on_render() -> bool {
    let f = FORCE_RENDER_TID.load(Relaxed);
    if f != 0 && crate::arch::sched::current_id() == Some(f) {
        return true;
    }
    matches!(crate::arch::sched::current_name(), Some(n) if n.starts_with("render"))
}

/// Run `f` with this task taken for the one that draws (the witnesses).
pub fn as_render<R>(f: impl FnOnce() -> R) -> R {
    FORCE_RENDER_TID.store(me(), Release);
    let r = f();
    FORCE_RENDER_TID.store(0, Release);
    r
}

struct Slot<T> {
    val: Option<T>,
    /// The task that has the record out; 0 = it is here.
    holder: u64,
    /// The last holder died with it: a command may still be on the device.
    stale: bool,
}

/// One disk's (or controller's) record, lent to one caller at a time.
pub struct Loan<T: Copy>(MaskedMutex<Slot<T>>);

/// The record, out on loan. Changes to it go back on drop.
pub struct Lent<'a, T: Copy> {
    from: &'a Loan<T>,
    /// `None`: no such disk.
    pub val: Option<T>,
    pub stale: bool,
}

impl<T: Copy> Loan<T> {
    #[track_caller]
    pub const fn new() -> Self {
        Loan(MaskedMutex::new(Slot { val: None, holder: 0, stale: false }))
    }

    /// `None`: another caller has it.
    pub fn try_take(&self) -> Option<Lent<'_, T>> {
        let mut s = self.0.lock();
        if s.holder != 0 {
            return None;
        }
        s.holder = me();
        Some(Lent { from: self, val: s.val, stale: s.stale })
    }

    /// Bring-up: the record is published, or taken back. Not while it is out.
    pub fn publish(&self, v: Option<T>) {
        let mut s = self.0.lock();
        s.val = v;
        s.stale = false;
    }

    /// A look at the record as it was last put back.
    pub fn peek(&self) -> Option<T> {
        self.0.lock().val
    }

    /// Task `tid` never runs again.
    pub fn dead(&self, tid: u64) {
        let mut s = self.0.lock();
        if s.holder == tid {
            s.holder = 0;
            s.stale = true;
        }
    }
}

impl<T: Copy> Drop for Lent<'_, T> {
    fn drop(&mut self) {
        let mut s = self.from.0.lock();
        s.val = self.val;
        s.stale = self.stale;
        s.holder = 0;
    }
}

/// The scheduler's word (`fs::task_dead`): task `tid` never runs again.
pub fn task_dead(tid: u64) {
    #[cfg(feature = "ahci")]
    crate::drivers::ahci::dongle::task_dead(tid);
    #[cfg(feature = "nvme")]
    crate::drivers::nvme::task_dead(tid);
    crate::drivers::sdhc::task_dead(tid);
}

/// The count of commands in a row that missed every attempt.
pub struct Strikes(AtomicU32);
impl Strikes {
    pub const fn new() -> Self {
        Strikes(AtomicU32::new(0))
    }
    /// The device answered, with success or with an error.
    pub fn answered(&self) {
        self.0.store(0, Relaxed);
    }
    /// `true`: one too many, the disk is to be closed.
    pub fn missed(&self) -> bool {
        self.0.fetch_add(1, Relaxed) + 1 >= STRIKES
    }
}

/// What `tests diskslow` and `tests dongleboot` do to the commands of ONE task: the real command is issued, and its
/// completion is hidden from the poll for a while or for good.
pub mod inject {
    use super::{me, AtomicU32, AtomicU64, AtomicU8};
    use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};

    static WHO: AtomicU64 = AtomicU64::new(0);
    /// Hide every completion until the command is this old (ms).
    static SLOW: AtomicU64 = AtomicU64::new(0);
    /// Hide the completions of this many commands for good.
    static MISS: AtomicU32 = AtomicU32::new(0);
    /// The bound while [`MISS`] is used, so a miss does not cost the real one.
    static BOUND: AtomicU64 = AtomicU64::new(0);
    static NO_RECOVERY: AtomicU8 = AtomicU8::new(0);
    /// Commands let through before the first of the [`MISS`] ones.
    static SKIP: AtomicU32 = AtomicU32::new(0);

    fn mine() -> bool {
        let w = WHO.load(Acquire);
        w != 0 && w == me()
    }

    /// For how long this command's completion is hidden, in ms (`u64::MAX`: for good). Asked once per issue.
    pub fn hide() -> u64 {
        if !mine() {
            return 0;
        }
        if SKIP.load(Relaxed) != 0 {
            SKIP.fetch_sub(1, Relaxed);
            return 0;
        }
        if MISS.load(Relaxed) != 0 {
            MISS.fetch_sub(1, Relaxed);
            return u64::MAX;
        }
        SLOW.load(Relaxed)
    }

    pub(super) fn bound() -> u64 {
        if mine() { BOUND.load(Relaxed) } else { 0 }
    }

    /// The controller does not come back.
    pub fn recovery_fails() -> bool {
        mine() && NO_RECOVERY.load(Relaxed) != 0
    }

    fn arm<R>(slow: u64, miss: u32, bound: u64, dead: bool, f: impl FnOnce() -> R) -> R {
        SLOW.store(slow, Relaxed);
        MISS.store(miss, Relaxed);
        BOUND.store(bound, Relaxed);
        NO_RECOVERY.store(dead as u8, Relaxed);
        WHO.store(me(), Release);
        let r = f();
        WHO.store(0, Release);
        r
    }

    /// Run `f`; every disk command of this task takes at least `ms`. The bounds are the real ones.
    pub fn slow<R>(ms: u64, f: impl FnOnce() -> R) -> R {
        arm(ms, 0, 0, false, f)
    }

    /// Run `f`; of its commands the one after the first `skip` never completes. `true` with it: it was reached.
    pub fn miss_after<R>(skip: u32, f: impl FnOnce() -> R) -> (R, bool) {
        SKIP.store(skip, Relaxed);
        let r = arm(0, 1, 300, false, f);
        SKIP.store(0, Relaxed);
        (r, MISS.swap(0, Relaxed) == 0)
    }

    /// Run `f`; its first `n` commands never complete. `dead`: nor does the recovery.
    pub fn miss<R>(n: u32, dead: bool, f: impl FnOnce() -> R) -> R {
        arm(0, n, 300, dead, f)
    }
}

/// A core other than `cpu` for a fixture's second reader: a worker core, else the service core (the reader only waits).
#[cfg(feature = "witness")]
pub fn another_core(cpu: usize) -> Option<usize> {
    use crate::arch::smp::{service_cpu, worker_cpu};
    (0..4).filter_map(worker_cpu).chain(service_cpu()).find(|&c| c != cpu)
}
