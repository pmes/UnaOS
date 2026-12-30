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

use super::{fd, proc, proc::ProcInfo, thread, vm, PAGE};
use crate::fs::diskwait::Wait;

/// So long is a program that is ending given to give its pages back, before the next largest is asked.
const ENDING_MS: u64 = 5_000;

/// Programs ended here since boot.
pub static ENDED: AtomicU64 = AtomicU64::new(0);

/// The current program was refused a page. `true`: some may be free by now, touch it again. `false`: this program is the one that
/// ends (it goes at its next `kill_check_current`), or none runs here.
pub(super) fn again(w: &mut Wait) -> bool {
    let Some(me) = super::is_linux_task().then(proc::cur_info).flatten() else { return false };
    if me.oom.load(Ordering::Acquire) != 0 {
        return false;
    }
    if me.held.load(Ordering::Relaxed) >= vm::limit_pages() {
        end(&me);
        return false;
    }
    let (now, all) = (crate::arch::ms(), proc::snapshot());
    let ending = |i: &Arc<ProcInfo>| {
        let t = i.oom.load(Ordering::Acquire);
        !i.freed.load(Ordering::Acquire) && i.held.load(Ordering::Relaxed) != 0
            && if t != 0 { now < t + ENDING_MS } else { !i.is_live() && crate::arch::ticks() < i.exit_tick.load(Ordering::Acquire) + ENDING_MS }
    };
    if !all.iter().any(ending) {
        let most = all.iter().filter(|i| i.is_live() && i.oom.load(Ordering::Acquire) == 0).max_by_key(|i| (i.held.load(Ordering::Relaxed), i.pid));
        match most {
            Some(i) if i.pid != me.pid => end(i),
            _ => {
                end(&me);
                return false;
            }
        }
    }
    if w.again() {
        return true;
    }
    end(&me);
    false
}

/// End `i` and say why in the terminal it runs in.
fn end(i: &Arc<ProcInfo>) {
    if i.oom.swap(crate::arch::ms().max(1), Ordering::AcqRel) != 0 {
        return;
    }
    let mib = i.held.load(Ordering::Relaxed) as u64 * PAGE >> 20;
    ENDED.fetch_add(1, Ordering::Relaxed);
    i.killsig.store(9, Ordering::Release);
    serial_println!("[linuxabi] memory full: pid={} ended, held_mib={} pool_pages={} free_mib={}", i.pid, mib, vm::POOL_PAGES_USED.load(Ordering::Relaxed), crate::frames::free_bytes() >> 20);
    fd::out_push(alloc::format!("A program was stopped: the memory for programs is full. It held {} MB, the most of all.\n", mib).as_bytes());
    i.kill.request();
    thread::kill_group(i.pid);
}
