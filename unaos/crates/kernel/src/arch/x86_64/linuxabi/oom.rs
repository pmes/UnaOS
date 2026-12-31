// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR10809, SR11028): the memory Linux programs may have is all taken and one of them touches a new page. There is no call
//! to refuse, so somebody has to end: whom, says `choice.rs`, which is not the one that happened to touch. The toucher waits for the pages as it
//! waits for a busy disk, holding nothing, and touches again. A program of UnaOS itself is never ended for a Linux one.
//!
//! The question whether memory is on its way, the choice, the marks of all that end together, and what is remembered for the next choice are
//! ONE step: masked, under [`REST`], on the one core where all of these programs run.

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

/// `(pid, pages it had to itself about ten seconds ago, the same when the room first fell below a quarter of the reserve, and now)`.
type Row = (u32, u64, u64, u64);
/// The programs as they were when the last one was chosen to end, the largest first (SR11026). The rule does not go by it: it is there so that a later
/// one can be judged by real endings, who took the last of the memory and who sat still.
static RECORD: crate::sync::Mutex<[Row; 8]> = crate::sync::Mutex::new([(0, 0, 0, 0); 8]);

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
    let mut r = [(0, 0, 0, 0); 8];
    for i in all.iter().filter(|i| i.is_live()) {
        let now = super::holders::comes_back(1 << i.books.number).0;
        let at = r.iter().position(|x: &Row| x.3 < now).unwrap_or(r.len());
        if at < r.len() {
            r[at..].rotate_right(1);
            let (ago, low) = super::holders::noted(i.books.number);
            r[at] = (i.pid, ago, low, now);
        }
    }
    crate::arch::without_interrupts(|| *RECORD.lock() = r);
}

/// The record in the log, and how sure the sums were: frames whose holders are not known are in none of them for certain.
fn say_record() {
    let (sets, unknown) = super::holders::fill();
    serial_println!("[linuxabi] memory full: sets={} unknown_frames={}", sets, unknown);
    for (pid, ago, low, now) in record().iter().filter(|r| r.0 != 0) {
        serial_println!("[linuxabi] memory full: pid={} alone_mib={} ten_s_ago_mib={} at_128_left_mib={}", pid, now >> 8, ago >> 8, low >> 8);
    }
}

/// What is left of a branch of which a part was chosen (`choice.rs`), and the time in `oom` of that part. It goes when a page is lacking again and
/// the new choice falls on it.
/// By [`ProcInfo::born`]: the next run has the same pids, and may be full within the minute (SR11033).
struct Rest {
    who: [u64; 64],
    n: usize,
    of: u64,
}
static REST: crate::sync::Mutex<Rest> = crate::sync::Mutex::new(Rest { who: [0; 64], n: 0, of: 0 });
/// It is forgotten so long after the memory of the first part came back: after that it is another shortage.
const REST_MS: u64 = 60_000;
static GAVE_BACK: AtomicU64 = AtomicU64::new(0);
/// The time of the last choice; each has one of its own.
static CHOSEN_AT: AtomicU64 = AtomicU64::new(0);

/// The run is over, or another begins: nothing that is remembered here is about its programs (SR11033).
pub(super) fn forget() {
    crate::arch::without_interrupts(|| {
        let mut r = REST.lock();
        (r.n, r.of) = (0, 0);
        *RECORD.lock() = [(0, 0, 0, 0); 8];
    });
    GAVE_BACK.store(0, Ordering::Release);
    LOW.store(false, Ordering::Relaxed);
}

/// One that was chosen has given its memory back.
pub(super) fn gave_back() {
    GAVE_BACK.store(crate::arch::ms(), Ordering::Release);
}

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
            // Those of one choice have one time in `oom`; 0 = nobody chose it: it was killed or ended by itself, and is no failed choice (SR11036).
            Some(false) => match i.oom.load(Ordering::Acquire) {
                0 => {}
                t => c.over |= late.replace(t).is_some_and(|l| l != t),
            },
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
    if crate::frames::pool_total() == 0
        && let Some(a) = asp
    {
        a.measure(); // no pool, and no books: the choice goes by the shares
    }
    match choose() {
        Did::Wait => {}
        Did::Chose(all, who) => {
            say_record();
            (0..64).filter(|k| who >> k & 1 != 0).filter_map(|k| all.get(k)).for_each(|i| go(i, false));
            if me.is_ending() {
                return false;
            }
        }
        Did::Nobody(disk) => {
            end_me(&me, disk);
            return false;
        }
    }
    if w.again() {
        return true;
    }
    // The wait's own bound is over, and one that is ending still has its time, whether it was asked to or ended by itself: this one has done
    // nothing to end for (SR10939, SR10977). The bound may have been a whole call's, used up before. Not for ever: in a build something
    // ends all the time (SR11025).
    let c = all_coming(&proc::snapshot(), crate::arch::ms());
    if c.who != 0 && w.renew(RENEWALS[c.writes as usize]) && w.again() {
        return true;
    }
    if !crate::arch::sched::current_kill_armed() {
        end_me(&me, c.over); // not one that is ending for another reason: that is not to be called want of memory
    }
    false
}

enum Did {
    /// Memory is on its way.
    Wait,
    /// These are marked, a bit for each record.
    Chose(proc::Procs, u64),
    /// There is nobody, or it helps no more: then whoever asks ends. `true`: the disk does not take the changes.
    Nobody(bool),
}

/// The one step: is memory coming; if not, who ends, all of them marked; and what is left for the next time.
fn choose() -> Did {
    crate::arch::without_interrupts(|| {
        let mut rest = REST.lock();
        let all = proc::snapshot();
        let ms = crate::arch::ms();
        let c = all_coming(&all, ms);
        if c.any {
            return Did::Wait;
        }
        if c.over {
            return Did::Nobody(true);
        }
        // A program that is ending is not chosen again, whoever asked it to, and is in no sum: not either when its time is over (SR11028).
        let of = |f: &dyn Fn(&ProcInfo) -> bool| (0..64).filter(|k| all.get(*k).is_some_and(|i| f(i))).fold(0u64, |m, k| m | 1 << k);
        let mut on = of(&|i| i.is_live() && !i.is_ending());
        let left = on & of(&|i| rest.who[..rest.n].contains(&i.born));
        let stuck = rest.n != 0 && all.iter().any(|i| i.oom.load(Ordering::Acquire) == rest.of && coming(i, ms) == Some(false));
        let mut next = 0;
        if stuck {
            on &= !left; // the first part gave nothing for a fault of its own: nobody of the rest ends for that
        } else if ms < rest.of.max(GAVE_BACK.load(Ordering::Acquire)) + REST_MS {
            // With what they have forked since: makers are before their children in the table.
            next = (0..64).filter(|k| on >> k & 1 != 0).fold(left, |m, k| {
                let made = all.get(k).is_some_and(|i| (0..k).any(|j| m >> j & 1 != 0 && all.get(j).is_some_and(|o| i.made_by(o))));
                m | (made as u64) << k
            });
        }
        rest.n = 0;
        let mut part = 0;
        if on != 0 {
            let after;
            (part, after) = if crate::frames::pool_total() != 0 { super::choice::pick(&all, on, c.who) } else { (by_share(&all, on), 0) };
            // Always chosen anew, among all. The rest goes too when everyone chosen is of it; when somebody else holds the memory it is
            // spared (SR11034).
            let its_own = part != 0 && part & !next == 0;
            if its_own {
                part = next;
            }
            for i in (0..64).filter(|k| !its_own && after >> k & 1 != 0).filter_map(|k| all.get(k)) {
                let n = rest.n;
                rest.who[n] = i.born;
                rest.n += 1;
            }
        }
        if part == 0 {
            return Did::Nobody(false);
        }
        keep_record(&all);
        let now = ms.max(CHOSEN_AT.load(Ordering::Relaxed) + 1);
        CHOSEN_AT.store(now, Ordering::Relaxed);
        rest.of = now;
        // Parents are before their children in the table. A child that is made meanwhile is refused (`register`) or found by the second look.
        (0..64).filter(|k| part >> k & 1 != 0).filter_map(|k| all.get(k)).for_each(|i| { mark(i, now); });
        let mut seen = proc::snapshot();
        loop {
            let new = |i: &&Arc<ProcInfo>| !i.is_ending() && !all.iter().any(|a| Arc::ptr_eq(a, i)) && seen.iter().any(|m| m.oom.load(Ordering::Acquire) == now && i.made_by(m));
            let Some(i) = seen.iter().find(new) else { break };
            mark(i, now);
            seen = proc::snapshot();
        }
        let who = (0..64).filter(|k| seen.get(*k).is_some_and(|i| i.oom.load(Ordering::Acquire) == now)).fold(0, |m, k| m | 1 << k);
        Did::Chose(seen, who)
    })
}

/// On a machine without a pool a program has a limit of its own, and the books know no frame: the one that holds the most.
fn by_share(all: &proc::Procs, on: u64) -> u64 {
    (0..64).filter(|k| on >> k & 1 != 0).filter_map(|k| all.get(k).map(|i| (i.books.share(), i.pid, k))).max().map_or(0, |x| 1 << x.2)
}

/// Mark `i` as ending for want of memory. `false`: it was ending already.
fn mark(i: &Arc<ProcInfo>, now: u64) -> bool {
    i.mark(now) && {
        i.oom.store(now, Ordering::Release);
        i.killsig.store(9, Ordering::Release);
        true
    }
}

/// `me` ends by itself. `disk`: memory that should have come back did not.
fn end_me(me: &Arc<ProcInfo>, disk: bool) {
    if mark(me, crate::arch::ms().max(1)) {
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
