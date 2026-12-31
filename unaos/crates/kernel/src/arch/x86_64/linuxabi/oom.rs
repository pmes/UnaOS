// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR10809): the memory Linux programs may have is all taken and one of them touches a new page. There is no call
//! to refuse, so a program has to end: the one that holds the most, not the one that happened to touch. A small `cargo` is not ended
//! for a large `rustc`. The toucher waits for the pages as it waits for a busy disk, holding nothing, and touches again. Two that hold
//! the same: the younger, so a fork's child goes before its parent. A program of UnaOS itself is never ended for a Linux one.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};

use super::{proc, proc::ProcInfo, vm, AddrSpace};
use crate::fs::diskwait::Wait;

/// So long is a program that is ending given to give its pages back, before the next largest is asked: the time its changed pages of
/// mapped files have to reach a busy disk (`proc::gc`), and a little for the sweep (SR10939).
const ENDING_MS: u64 = crate::fs::diskwait::BOUND_MS + 1_000;

/// Programs ended here since boot.
pub static ENDED: AtomicU64 = AtomicU64::new(0);

static LOOK: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

/// The current program was refused a page. `true`: some may be free by now, touch it again. `false`: this program is the one that
/// ends (it goes at its next `kill_check_current`), or none runs here.
/// `asp` = its address space, when the caller has the process's lock.
pub fn again(w: &mut Wait, asp: Option<&AddrSpace>) -> bool {
    let Some(me) = super::is_linux_task().then(proc::cur_info).flatten() else { return false };
    if me.oom.load(Ordering::Acquire) != 0 || crate::arch::sched::current_kill_armed() {
        return false; // it is ending: nobody else ends for its page
    }
    if vm::past_share(me.books.pages.load(Ordering::Relaxed)) {
        end(&me);
        return false;
    }
    let all = proc::snapshot();
    let ending = |i: &Arc<ProcInfo>, now: u64| {
        let t = i.ended_at(); // for want of memory, by a `kill` or with its run: its memory is on its way (SR10977)
        i.books.tables.load(Ordering::Acquire) != 0 // the last table goes when all is given back
            && if t != 0 { now < t + ENDING_MS } else { !i.is_live() && crate::arch::ticks() < i.exit_tick.load(Ordering::Acquire) + ENDING_MS }
    };
    // One at a time looks for the largest: the look rests now and then (SR10956), and two would end two.
    let now = crate::arch::ms();
    if !all.iter().any(|i| ending(i, now)) && let Some(_one) = LOOK.try_lock() {
        let _kept = crate::fs::diskwait::kept(); // a task that is ended while it has another's lock would keep it
        if let Some(a) = asp {
            a.measure();
        }
        let lives = || all.iter().filter(|i| i.is_live() && i.oom.load(Ordering::Acquire) == 0);
        for i in lives() {
            // One in a call has its own lock: its last reckoning stands.
            if let Some(lp) = i.lp.try_lock() {
                lp.asp.measure();
            }
        }
        if crate::arch::sched::current_kill_armed() {
            return false;
        }
        if !all.iter().any(|i| ending(i, now)) {
            match lives().max_by_key(|i| (i.books.share(), i.pid)) {
                Some(i) if i.pid != me.pid => end(i),
                _ => {
                    end(&me);
                    return false;
                }
            }
        }
    }
    if w.again() {
        return true;
    }
    // The wait's own bound is over, and one that is ending still has its time, whether it was asked to or ended by itself: this one has done
    // nothing to end for (SR10939, SR10977). The bound may have been a whole call's, used up before.
    let now = crate::arch::ms();
    if all.iter().any(|i| ending(i, now)) {
        *w = Wait::alone();
        if w.again() {
            return true;
        }
    }
    if !crate::arch::sched::current_kill_armed() {
        end(&me); // not one that is ending for another reason: that is not to be called want of memory
    }
    false
}

/// End `i` and say why in the terminal it runs in.
fn end(i: &Arc<ProcInfo>) {
    if i.oom.swap(crate::arch::ms().max(1), Ordering::AcqRel) != 0 {
        return;
    }
    let mib = i.books.size() >> 20; // with what others hold too
    ENDED.fetch_add(1, Ordering::Relaxed);
    i.killsig.store(9, Ordering::Release);
    serial_println!("[linuxabi] memory full: pid={} ended, held_mib={} pool_pages={} free_mib={}", i.pid, mib, vm::POOL_PAGES_USED.load(Ordering::Relaxed), crate::frames::free_bytes() >> 20);
    super::memcard::ended(i);
    i.end(None);
}
