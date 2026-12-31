// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — fs-core
//!
//! NATIVEFILE — a call that needs a block the mount does not have in memory gets it OUTSIDE the mount's hold, where it can sleep
//! until the disk is free. In the hold the read is refused and noted ([`serve`], [`wanted`]); [`Got::fetch`] brings the block; the
//! call runs again and finds it here. The blocks stay for the whole call, so every run gets further than the one before, however
//! often the disk is busy. A write cannot be brought beforehand: a hold that writes takes the USB controller with it ([`loan`]).

use super::*;
use alloc::collections::BTreeMap;
use core::sync::atomic::AtomicU32;
use crate::fs::mountcache::DiskId;

/// The longest a call waits for the disk without getting one block further.
pub(super) const BOUND_MS: u64 = crate::fs::diskwait::BOUND_MS;
/// The first bring takes this many sectors, each one that goes on where the last ended twice as many.
const AHEAD: u64 = 128;
const AHEAD_MAX: u64 = 2048;

// Which blocks were written since a copy was read: a count per group of blocks, moved before and after every write.
const CELLS: usize = 16_384;
static WROTE: [AtomicU32; CELLS] = [const { AtomicU32::new(0) }; CELLS];

fn cells(lba: u64, n: u64) -> impl Iterator<Item = &'static AtomicU32> {
    (lba / 8..=lba.saturating_add(n.max(1) - 1) / 8).map(|b| &WROTE[(b % CELLS as u64) as usize])
}

fn age(lba: u64, n: u64) -> u32 {
    cells(lba, n).fold(0u32, |a, c| a.wrapping_add(c.load(Ordering::SeqCst)))
}

/// A write of the medium is going on while this lives.
pub(super) struct Writing(u64, u64);

pub(super) fn writing(lba: u64, bytes: usize) -> Writing {
    let w = Writing(lba, (bytes as u64).div_ceil(512));
    cells(w.0, w.1).for_each(|c| { c.fetch_add(1, Ordering::SeqCst); });
    w
}

impl Drop for Writing {
    fn drop(&mut self) {
        cells(self.0, self.1).for_each(|c| { c.fetch_add(1, Ordering::SeqCst); });
    }
}

type Disk = (block::BlockHandle, Option<DiskId>);

#[derive(Clone, Copy)]
struct Want {
    on: Disk,
    lba: u64,
    n: u64,
}

struct Run {
    on: Disk,
    age: u32,
    bytes: Vec<u8>,
}

/// The blocks one call has brought.
pub(super) struct Got {
    /// Whose hold it is in; other tasks' reads do not look here.
    tid: Option<u64>,
    /// The call only reads: it touches no disk in the hold.
    strict: bool,
    runs: BTreeMap<u64, Run>,
    /// Sectors the disk answered an error for: the call hears it in the hold.
    bad: Vec<(u64, BlockError)>,
    want: Option<Want>,
    /// Where the last bring ended, and how much it took.
    last: (u64, u64),
}

/// The set of the call whose hold is running. A leaf lock, taken masked, inside MOUNT.
static IN_HOLD: Mutex<Option<Got>> = Mutex::new(None);

/// The call's set is in the hold while this lives.
pub(super) struct Hold<'a>(&'a mut Got);

impl Hold<'_> {
    pub(super) fn strict(&self, on: bool) {
        crate::arch::without_interrupts(|| if let Some(g) = IN_HOLD.lock().as_mut() { g.strict = on });
    }
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        if let Some(g) = crate::arch::without_interrupts(|| IN_HOLD.lock().take()) {
            *self.0 = g;
        }
    }
}

impl Got {
    pub(super) const fn new() -> Got {
        Got { tid: None, strict: false, runs: BTreeMap::new(), bad: Vec::new(), want: None, last: (0, 0) }
    }

    /// MOUNT held.
    pub(super) fn enter(&mut self) -> Hold<'_> {
        let mut g = core::mem::replace(self, Got::new());
        (g.tid, g.strict, g.want) = (crate::arch::sched::current_id(), false, None);
        let old = crate::arch::without_interrupts(|| IN_HOLD.lock().replace(g));
        drop(old); // a task that died in its hold left one
        Hold(self)
    }

    /// Outside the hold: bring what the last run missed. `true`: the next run gets further.
    pub(super) fn fetch(&mut self, sectors: u64, wait: bool) -> bool {
        let Some(w) = self.want.take() else { return false };
        let again = self.runs.remove(&w.lba).is_some(); // written since: only what is asked for, a neighbour may be written all the time
        let mut n = w.n;
        if !again {
            let more = if self.last.0 == w.lba { (self.last.1 * 2).min(AHEAD_MAX) } else { AHEAD };
            n = n.max(more.min(sectors.saturating_sub(w.lba)));
        }
        loop {
            let mut bytes = Vec::new();
            if bytes.try_reserve_exact((n * 512) as usize).is_err() {
                if n == w.n {
                    return false;
                }
                n = w.n;
                continue;
            }
            bytes.resize((n * 512) as usize, 0);
            let seen = age(w.lba, n);
            match read_waiting(w.on.0, w.lba, &mut bytes, wait) {
                Ok(()) if crate::fs::mountcache::disk_of(w.on.0) != w.on.1 => self.bad.push((w.lba, BlockError::NotReady)), // another disk
                Ok(()) => {
                    self.last = (w.lba + n, n);
                    self.runs.insert(w.lba, Run { on: w.on, age: seen, bytes });
                }
                Err(BlockError::Busy) => return false,
                Err(_) if n > w.n => {
                    n = w.n; // the error may be of a sector nobody asked for
                    continue;
                }
                Err(e) => self.bad.push((w.lba, e)),
            }
            return true;
        }
    }
}

/// The current call's set, if this is its hold.
fn mine<R>(f: impl FnOnce(&mut Got) -> R) -> Option<R> {
    let me = crate::arch::sched::current_id();
    crate::arch::without_interrupts(|| IN_HOLD.lock().as_mut().filter(|g| g.tid == me).map(f))
}

/// In the hold: `buf` from the blocks the call brought. `None`: ask the disk.
pub(super) fn serve(h: block::BlockHandle, disk: Option<DiskId>, lba: u64, buf: &mut [u8]) -> Option<Result<(), SectorError>> {
    let on = (h, disk);
    let n = buf.len() as u64 / 512;
    let r = mine(|g| {
        if let Some((at, run)) = g.runs.range(..=lba).next_back() {
            let (from, len) = (((lba - at) * 512) as usize, run.bytes.len() as u64 / 512);
            if run.on == on && lba + n <= at + len && run.age == age(*at, len) {
                buf.copy_from_slice(&run.bytes[from..from + buf.len()]);
                return Some(Ok(()));
            }
        }
        if let Some((_, e)) = g.bad.iter().find(|b| b.0 == lba) {
            return Some(Err(*e));
        }
        if g.strict { Some(Err(BlockError::Busy)) } else { None }
    })??;
    Some(match r {
        Ok(()) => Ok(()),
        Err(BlockError::Busy) => {
            #[cfg(all(target_arch = "x86_64", feature = "wc"))]
            if rawrote::warm_serve(h, lba, buf) {
                return Some(Ok(()));
            }
            wanted(h, disk, lba, n);
            Err(map_block_err(lba, BlockError::Busy))
        }
        Err(e) => Err(map_block_err(lba, e)),
    })
}

/// In the hold: the disk was busy for this read. The first one counts: what the call asks after it may rest on its absence.
pub(super) fn wanted(h: block::BlockHandle, disk: Option<DiskId>, lba: u64, n: u64) {
    mine(|g| { g.want.get_or_insert(Want { on: (h, disk), lba, n }); });
}

/// Outside every hold: let the others run for a moment. `false`: this task may not wait here, or it is being ended.
pub(super) fn step() -> bool {
    if crate::arch::sched::preemptoff::witness().0 {
        core::hint::spin_loop();
        return false;
    }
    if !crate::arch::irqs_masked() {
        crate::hlt();
        return true;
    }
    block::park_renew(); // the callers here have a bound of their own
    block::busy_park(block::PARK_SITE_CLAIM) == block::ParkStep::Slept
}

/// Outside every hold: read, and while the disk is busy sleep and ask again.
pub(super) fn read_waiting(h: block::BlockHandle, lba: u64, buf: &mut [u8], wait: bool) -> Result<(), BlockError> {
    let t0 = crate::arch::ms();
    loop {
        #[cfg(feature = "witness")]
        let free = writeheal::refuse(lba, buf.len() as u64 / 512, false).is_ok();
        #[cfg(not(feature = "witness"))]
        let free = true;
        match if free { read_runs(h, lba, buf) } else { Err((lba, BlockError::Busy)) } {
            Ok(()) => return Ok(()),
            Err((_, BlockError::Busy)) if wait && step() && crate::arch::ms().saturating_sub(t0) < BOUND_MS => {}
            Err((_, e)) => return Err(e),
        }
    }
}

/// Is the bound disk behind the USB controller, which one task at a time borrows?
pub(super) fn borrowed() -> bool {
    #[cfg(target_arch = "x86_64")]
    return matches!(crate::arch::without_interrupts(|| *LAST_BOUND.lock()), Some(block::BlockHandle::Global | block::BlockHandle::Usb));
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// Outside every hold: borrow the USB controller, sleeping until it is free, and keep it over the hold that follows.
#[cfg(target_arch = "x86_64")]
pub(super) fn loan() -> Option<block::LoanKept> {
    if borrowed() { block::LoanKept::take() } else { None }
}
#[cfg(not(target_arch = "x86_64"))]
pub(super) fn loan() -> Option<()> {
    None
}
