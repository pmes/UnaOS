// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR10809): the memory Linux programs may have is all taken and one of them touches a new page. There is no call
//! to refuse, so a program has to end: the one that holds the most, not the one that happened to touch. A small `cargo` is not ended
//! for a large `rustc`. The toucher waits for the pages as it waits for a busy disk, holding nothing, and touches again. Two that hold
//! the same: the younger, so a fork's child goes before its parent. A program of UnaOS itself is never ended for a Linux one.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::{proc, proc::ProcInfo, vm, AddrSpace};
use crate::fs::diskwait::Wait;

/// So long is a program that is ending given to give its pages back, before another is chosen: the time its changed pages of mapped files
/// have to reach a busy disk (`proc::gc`), and a little for the sweep (SR10939). It begins anew with each piece that reaches the disk.
const ENDING_MS: u64 = crate::fs::diskwait::BOUND_MS + 1_000;
/// So often is a wait for a page begun again, each time for [`BOUND_MS`](crate::fs::diskwait::BOUND_MS), while memory is on its way: time for two choices that
/// come to nothing; and while programs that end still write to the disk (SR11025).
const RENEWALS: [u8; 2] = [3, 10];

/// Programs ended here since boot.
pub static ENDED: AtomicU64 = AtomicU64::new(0);

/// Is the room so small that the memory card speaks, and [`look_early`] has looked?
static LOW: AtomicBool = AtomicBool::new(false);

/// `(pid, pages it had to itself when the room first fell below a quarter of the reserve, pages it has to itself now)`.
type Row = (u32, u64, u64);
/// The programs as they were when the last one was chosen to end, the largest first (SR11026). The rule does not go by it: it is there so that a later
/// one can be judged by real endings, who took the last of the memory and who sat still.
static RECORD: crate::sync::Mutex<[Row; 8]> = crate::sync::Mutex::new([(0, 0, 0); 8]);

/// Asked where pages are given out, at every MiB: a look now and then would come too late for a fast program. Below a quarter of the
/// reserve what each program has is kept, once, until there is twice that room again.
pub(super) fn look_early() {
    let reserve = crate::usermem::reserve(crate::frames::pool_total());
    let room = crate::usermem::room_linux() + super::pages::idle_bytes();
    if room > reserve / 2 {
        LOW.store(false, Ordering::Relaxed);
    } else if room < reserve / 4 && !LOW.swap(true, Ordering::Relaxed) {
        super::holders::note();
    }
}

pub fn record() -> [Row; 8] {
    crate::arch::without_interrupts(|| *RECORD.lock())
}

fn keep_record(all: &proc::Procs) {
    let mut r = [(0, 0, 0); 8];
    for i in all.iter().filter(|i| i.is_live()) {
        let now = super::holders::comes_back(1 << i.books.number).0;
        let at = r.iter().position(|x: &Row| x.2 < now).unwrap_or(r.len());
        if at < r.len() {
            r[at..].rotate_right(1);
            r[at] = (i.pid, super::holders::noted(i.books.number), now);
        }
    }
    crate::arch::without_interrupts(|| *RECORD.lock() = r);
    for (pid, then, now) in record().iter().filter(|r| r.0 != 0) {
        serial_println!("[linuxabi] memory full: pid={} alone_mib={} at_128_left_mib={}", pid, now >> 8, then >> 8);
    }
}

static LOOK: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

/// Is the memory of `i` on its way back: was it asked to end, for want of memory, by a `kill` or with its run, or has it ended by itself, and
/// not given all back yet? `Some(true)`: it is counted as coming. `Some(false)`: its time is over, and it is not (SR10977).
pub fn coming(i: &ProcInfo, now: u64) -> Option<bool> {
    if i.books.tables.load(Ordering::Acquire) == 0 {
        return None; // the last table goes when all is given back
    }
    let since = match i.ended_at() {
        0 if i.is_live() => return None,
        0 => now.saturating_sub(crate::arch::ticks().saturating_sub(i.exit_tick.load(Ordering::Acquire))),
        t => t,
    };
    Some(now < since.max(i.books.wrote.load(Ordering::Relaxed)) + ENDING_MS)
}

/// What all that are ending will have given back together (SR11025).
#[derive(Default)]
pub struct Coming {
    /// The spaces of those that are ending. Whoever is chosen ends beside them: what it shares with them alone comes back with it.
    pub who: u64,
    /// Is there a page that comes back when all of them have ended? A copy that shares all it has gives nothing.
    pub any: bool,
    /// One of them still writes pages of its files to the disk.
    writes: bool,
    /// Two choices, one after the other, came to nothing: another would too.
    pub over: bool,
}

pub fn all_coming(all: &proc::Procs, now: u64) -> Coming {
    let (mut c, mut late) = (Coming::default(), None);
    for i in all.iter() {
        match coming(i, now) {
            None => {}
            Some(true) => {
                c.who |= 1 << i.books.number;
                c.any |= i.freed.load(Ordering::Acquire); // the last of it goes back just now
                c.writes |= now < i.books.wrote.load(Ordering::Relaxed) + crate::fs::diskwait::BOUND_MS;
            }
            // Those of one choice have one time in `oom`; 0 = nobody chose it.
            Some(false) => {
                let t = i.oom.load(Ordering::Acquire);
                c.over |= late.replace(t).is_some_and(|l| l != t);
            }
        }
    }
    c.any |= super::holders::comes_back(c.who) != (0, 0);
    c
}

/// The current program was refused a page. `true`: some may be free by now, touch it again. `false`: this program is the one that
/// ends (it goes at its next `kill_check_current`), or none runs here.
/// `asp` = its address space, when the caller has the process's lock. `w` is this page's own.
///
/// While memory is on its way back nobody else is chosen for the page (SR11025): the second who asks waits as the first does.
pub fn again(w: &mut Wait, asp: Option<&AddrSpace>) -> bool {
    let Some(me) = super::is_linux_task().then(proc::cur_info).flatten() else { return false };
    if me.oom.load(Ordering::Acquire) != 0 || crate::arch::sched::current_kill_armed() {
        return false; // it is ending: nobody else ends for its page
    }
    if vm::past_share(me.books.pages.load(Ordering::Relaxed)) {
        end_me(&me, false);
        return false;
    }
    let all = proc::snapshot();
    let c = all_coming(&all, crate::arch::ms());
    if c.over && !c.any {
        end_me(&me, true);
        return false;
    }
    // One at a time looks for the largest: the look rests now and then (SR10956), and two would end two.
    if !c.any && let Some(_one) = LOOK.try_lock() {
        let room = crate::usermem::room_linux();
        let _kept = crate::fs::diskwait::kept(); // a task that is ended while it has another's lock would keep it
        if let Some(a) = asp {
            a.measure();
        }
        let lives = || all.iter().filter(|i| i.is_live() && !i.is_ending());
        for i in lives() {
            // One in a call has its own lock: its last reckoning stands.
            if let Some(lp) = i.lp.try_lock() {
                lp.asp.measure();
            }
        }
        if crate::arch::sched::current_kill_armed() {
            return false;
        }
        // In the rests another may have ended, and all of its memory may be back already.
        let more = crate::usermem::room_linux() > room + 8 * super::PAGE;
        if !more && let Some(i) = lives().max_by_key(|i| (i.books.share(), i.pid)) && end_all(&[i]) && i.pid == me.pid {
            return false;
        }
    }
    if w.again() {
        return true;
    }
    // The wait's own bound is over, and one that is ending still has its time, whether it was asked to or ended by itself: this one has done
    // nothing to end for (SR10939, SR10977). The bound may have been a whole call's, used up before. Not for ever: in a build something
    // ends all the time (SR11025).
    let c = all_coming(&all, crate::arch::ms());
    if c.who != 0 && w.renew(RENEWALS[c.writes as usize]) && w.again() {
        return true;
    }
    if !crate::arch::sched::current_kill_armed() {
        end_me(&me, c.over); // not one that is ending for another reason: that is not to be called want of memory
    }
    false
}

/// Mark these as ending for want of memory: those that nobody had marked, a bit for each.
fn mark(who: &[&Arc<ProcInfo>], now: u64) -> u64 {
    who.iter().enumerate().filter(|(_, i)| i.mark(now)).fold(0, |n, (k, i)| {
        i.oom.store(now, Ordering::Release);
        i.killsig.store(9, Ordering::Release);
        n | 1 << k
    })
}

/// End these, chosen together. All are marked in one step with the question whether memory is on its way: nobody who asks in between sees
/// half of it and chooses once more (SR11025). `false`: some is coming by now, and nobody was marked. At most 64.
fn end_all(who: &[&Arc<ProcInfo>]) -> bool {
    let now = crate::arch::ms().max(1);
    let all = proc::snapshot();
    let marked = crate::arch::without_interrupts(|| if all_coming(&all, now).any { 0 } else { mark(who, now) });
    if marked != 0 {
        keep_record(&all);
    }
    who.iter().enumerate().filter(|(k, _)| marked >> k & 1 != 0).for_each(|(_, i)| go(i, false));
    marked != 0
}

/// `me` ends by itself. `disk`: memory that should have come back did not.
fn end_me(me: &Arc<ProcInfo>, disk: bool) {
    if mark(&[me], crate::arch::ms().max(1)) != 0 {
        go(me, disk);
    }
}

/// `i` is marked: say why in the terminal it runs in, and ask its tasks to end.
fn go(i: &Arc<ProcInfo>, disk: bool) {
    let mib = i.books.size() >> 20; // with what others hold too
    ENDED.fetch_add(1, Ordering::Relaxed);
    serial_println!("[linuxabi] memory full: pid={} ended, held_mib={} pool_pages={} free_mib={} disk={}", i.pid, mib, vm::POOL_PAGES_USED.load(Ordering::Relaxed), crate::frames::free_bytes() >> 20, disk as u8);
    super::memcard::ended(i, disk);
    i.end(None);
}
