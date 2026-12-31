// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! `vfork` (LEDGER SR11048): a child that runs in its maker's memory until it calls `execve` or ends (`CLONE_VM`), and holds the thread that made it
//! as long (`CLONE_VFORK`). It is a process of its own from the start, with a number, files, signals, and a top page table that nobody else has:
//! that is what the scheduler and every table beside this one go by.
//!
//! * The top table of the BORROWER leads to the LENDER's tables below it, and does not say that they are its own (`AddrSpace::share_with`):
//!   ring 3 has one memory, and what the borrower gives back does not touch it.
//! * What the kernel does with that memory it does in the lender's record: [`with`] puts the lender's address space into the borrower's record
//!   for the time of one call, under both locks. Lock order: the borrower's, then the lender's. No lender takes a borrower's.
//! * The pages are on the lender's books alone. Its memory stays until the last loan is back, also when it has ended itself, and its own
//!   `execve` waits for that (`ProcInfo::lends`).
//! * A borrower that lends has the same lender for its child: there is no chain.

use super::{fd, table::ProcInfo, space::Books, sys, LinuxProc};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const CLONE_VM: u64 = 0x100;
pub const CLONE_VFORK: u64 = 0x4000;
/// What `vfork` asks.
pub const VFORK: u64 = CLONE_VM | CLONE_VFORK;

/// What a child has from its maker.
struct Loan {
    /// Whose memory it runs in; `None` = in its own, and it only holds its maker.
    of: Option<Arc<ProcInfo>>,
    /// Set when it is over.
    over: Arc<AtomicBool>,
}

/// A process's side of it, both ways.
pub struct Loans {
    has: crate::sync::Mutex<Option<Loan>>,
    /// So many run in its memory.
    lent: AtomicU32,
    /// `arch::ms` when the last of them gave it back: from then on the memory of one that has ended can go.
    back: AtomicU64,
    /// Its threads that wait for a child: the task, the child, and whether it lets go.
    held: crate::sync::Mutex<Vec<(u64, u32, Arc<AtomicBool>)>>,
}

impl Loans {
    pub const fn new() -> Loans {
        Loans { has: crate::sync::Mutex::new(None), lent: AtomicU32::new(0), back: AtomicU64::new(0), held: crate::sync::Mutex::new(Vec::new()) }
    }
}

fn masked<R>(f: impl FnOnce() -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(f)
}

impl ProcInfo {
    /// Whose memory this process runs in, when it is not its own.
    pub fn lender(&self) -> Option<Arc<ProcInfo>> {
        masked(|| self.loans.has.lock().as_ref()?.of.clone())
    }

    /// Does somebody else run in its memory?
    pub fn lends(&self) -> bool {
        self.loans.lent.load(Ordering::Acquire) != 0
    }

    /// When a loan of it last came back; 0 = none did.
    pub fn back_at(&self) -> u64 {
        self.loans.back.load(Ordering::Acquire)
    }

    /// The memory it runs in, by the address of the top page table of the one whose it is: two that share it wake each other.
    pub fn memory(&self) -> u64 {
        self.lender().map_or(self.pml4, |o| o.pml4)
    }

    /// The books that memory is on.
    pub fn answers(&self) -> Arc<Books> {
        self.lender().map_or_else(|| self.books.clone(), |o| o.books.clone())
    }

    /// Does it run in the memory of one that lives? Then that one stands for both when somebody has to end (`oom.rs`).
    pub fn stands_behind(&self) -> bool {
        self.lender().is_some_and(|o| o.is_live() && !o.is_ending())
    }

    /// Its memory may go: no task of it is left, and nobody else runs in it.
    pub fn may_be_freed(&self) -> bool {
        self.gone() && !self.lends()
    }

    /// `self`, just made and in no table yet, runs in the memory `of` when that is given, and holds its maker until [`give_loan_back`](Self::give_loan_back).
    /// `false`: the heap has nothing, and there is no loan.
    #[must_use]
    pub(super) fn borrows(&self, of: Option<Arc<ProcInfo>>) -> bool {
        let Ok(over) = Arc::try_new(AtomicBool::new(false)) else { return false };
        if let Some(o) = &of {
            o.loans.lent.fetch_add(1, Ordering::AcqRel);
        }
        masked(|| *self.loans.has.lock() = Some(Loan { of, over }));
        true
    }

    /// Room for one more that waits, before the child is there: then [`waits_for`](Self::waits_for) asks the heap for nothing. Both are under
    /// this process's lock, so nobody else takes the place (SR11150).
    #[must_use]
    pub(super) fn may_wait(&self) -> bool {
        masked(|| self.loans.held.lock().try_reserve(1).is_ok())
    }

    /// The calling task of this process waits for `child` from now on ([`held`](Self::held)).
    pub(super) fn waits_for(&self, child: &ProcInfo) {
        let Some(over) = masked(|| child.loans.has.lock().as_ref().map(|l| l.over.clone())) else { return };
        let task = crate::arch::sched::current_id().unwrap_or(0);
        masked(|| self.loans.held.lock().push((task, child.pid, over)));
    }

    /// Is the calling task held by a child? `RETRY`: still; the child's number: no more, and that is what its call answers.
    pub(super) fn held(&self) -> Option<i64> {
        let task = crate::arch::sched::current_id()?;
        masked(|| {
            let mut h = self.loans.held.lock();
            let k = h.iter().position(|h| h.0 == task)?;
            Some(if h[k].2.load(Ordering::Acquire) { h.swap_remove(k).1 as i64 } else { sys::RETRY })
        })
    }

    /// The loan is over, by `execve` or because the process has ended: its top table leads to nothing of the lender's any more, and its maker
    /// goes on. Nothing of this process is in ring 3, nor will be before it has a memory of its own. Its lock is not needed: a task that is ended
    /// after a long wait for the lender's dies with its own taken, and the loan has to come back all the same (SR11125).
    pub(super) fn give_loan_back(&self) {
        let Some(l) = masked(|| self.loans.has.lock().take()) else { return };
        if let Some(o) = &l.of {
            super::space::leads_nowhere(self.pml4);
            o.loans.back.store(crate::arch::ms(), Ordering::Release);
            o.loans.lent.fetch_sub(1, Ordering::AcqRel);
        }
        l.over.store(true, Ordering::Release);
    }
}

/// `f` with the memory that the process `info` runs in, in its record `p`, whose lock the caller has.
///
/// A top-level table that `f` makes is the lender's; ring 3 of the borrower finds it at its next fault (`vm.rs::ask`).
///
/// A task is not ended inside `f`: whoever sleeps with a process's lock is kept (`diskwait::kept`). So the two are always put back.
pub fn with<R>(info: &ProcInfo, p: &mut LinuxProc, f: impl FnOnce(&mut LinuxProc) -> R) -> R {
    let Some(of) = info.lender() else { return f(p) };
    let mut o = fd::lk(&of.lp);
    trade(p, &mut o);
    p.asp.vm.disk.set(0);
    let r = f(p);
    trade(p, &mut o);
    p.asp.vm.disk.set(o.asp.vm.disk.replace(0));
    r
}

/// What of a record is the memory's, and not the process's.
fn trade(a: &mut LinuxProc, b: &mut LinuxProc) {
    core::mem::swap(&mut a.asp, &mut b.asp);
    core::mem::swap(&mut a.brk, &mut b.brk);
    core::mem::swap(&mut a.brk_mapped, &mut b.brk_mapped);
    core::mem::swap(&mut a.mmap_next, &mut b.mmap_next);
}
