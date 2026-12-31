// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — kernel-by-ruling (R90)
//!
//! MEMROOM (SR10268, BP-ring3-20) — THE BUDGET EVERY RING-3-SIZED KERNEL ALLOCATION ASKS FIRST, both arches.
//!
//! Two pools: `Heap` (the kernel heap, `allocator::heap_free`) and `Frames` (`frames::free_bytes`). A program's
//! pages and window tables come from `program_pool()` (Frames whenever the frames pool has a source; the heap
//! only under frames-none), chosen at `slot_begin` and kept for the slot's life. An ask of `n` bytes by slot `s`
//! in pool P, with kernel draw `x`, is granted only inside two terms:
//!   - cap: `n <= limit` (the window left: `reason=window`) and the slot's one-shot test cap (`reason=cap`);
//!   - global: `n <= (f - K - H - P_pend - x) / 2` (`reason=global`): `f` = P's free bytes now, `H`/`P_pend` =
//!     every slot's held and pending bytes in P, `K` = the kernel's registered draws on P. Ring 3 together never
//!     holds more than the pool keeps free after the kernel's own known need.
//! LINUXMEM (SR10809): the pages of Linux programs (`What::Linux`, a build above all) are in books of their own, `HL`, and in the
//! Frames pool they have a rule of their own: they may take all but a reserve `R` ([`reserve`]). An ask of anyone else is reckoned as
//! if they held nothing, and may go into the reserve down to its half: `min((f + HL - K - (H - HL) - P - x) / 2, f - K - P - x - R/2)`.
//! Both under `BUDGET`: no order of asks lets a Linux program into the reserve. With `HL = 0` it is the line above ([`rule`]).
//! Then the allocation itself may still fail (no run, fragmentation): `refuse_after(.., Why::Frames)`.
//!
//! Past the room: `-ENOMEM`, the program runs on; ONE wire line (`[mem] REFUSED …`) and ONE card per program per
//! burst (and at most one per 30 s). Nothing on the refusal path allocates. Lock order: sbrk lock / WINDOWS lock
//! -> `BUDGET` -> heap lock | frames lock; no allocation under `BUDGET`.
//!
//! "Closed by memory" (`on_exit`): a program that ends with `una_abi::EXIT_OOM` while its last ask's burst is
//! still open, or that faults between a refused call's return and its own next syscall (the refused TASK, not
//! its siblings), ended because it ran out; any other end is an ordinary one.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

const N: usize = crate::procslot::SLOT_ID_MAX;
/// A slotless asker (a launch before its slot is claimed, a kernel probe).
pub const SLOT_NONE: usize = usize::MAX;
const MIB: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pool { Heap = 0, Frames = 1 }

impl Pool {
    pub fn word(self) -> &'static str {
        match self { Pool::Heap => "heap", Pool::Frames => "frames" }
    }
}

/// What an ask is for: the line's `what=` and the cap it falls under.
#[derive(Clone, Copy)]
pub enum What<'a> { Heap, Image(&'a str), Table, Surface { w: u32, h: u32 }, Kdf { m_kib: u32 }, Read, Write, Linux, List, Query, Pacer }

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why { Window, Cap, Global, Frames, FramesNone, Layer, Heap }

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::Window => "window", Why::Cap => "cap", Why::Global => "global", Why::Frames => "frames",
            Why::FramesNone => "frames-none", Why::Layer => "layer", Why::Heap => "heap",
        }
    }
}

/// The kind of ask a slot's one-shot test cap applies to. `Heap` = sbrk, image, table, kdf, write, list and query
/// asks (against what the slot holds of them); `Surface` = window surfaces (BIGWIN); `Read` = read staging only
/// (against the one ask). `Pacer` and `Linux` asks are under no cap.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CapOn { Heap = 0, Surface = 1, Read = 2 }

fn cap_of(w: &What) -> Option<CapOn> {
    match w {
        What::Heap | What::Image(_) | What::Table | What::Kdf { .. } | What::List | What::Query => Some(CapOn::Heap),
        What::Surface { .. } => Some(CapOn::Surface),
        What::Read | What::Write => Some(CapOn::Read), // CONDITIONS-R3 3: read AND write staging only
        What::Pacer | What::Linux => None,
    }
}

pub struct Ask<'a> { pub slot: usize, pub pool: Pool, pub bytes: u64, pub kernel_extra: u64, pub limit: u64, pub what: What<'a> }

/// A granted ask: PENDING until `commit` / `settle` (held) or `cancel` (gone). Not `Copy`: spent once.
#[must_use]
pub struct Grant { slot: usize, pool: Pool, bytes: u64, kernel_extra: u64, class: Option<CapOn>, sgen: u64, linux: bool, open: usize }

impl Grant {
    pub fn bytes(&self) -> u64 { self.bytes }
    /// The generation of the slot it was asked for: what [`release_from`] wants back.
    pub fn sgen(&self) -> u64 { self.sgen }
    /// A launch's ask was made before its slot existed: the slot it is committed to.
    /// The pending bytes move to the slot's books (returned by its `slot_end` if the grant is never settled).
    pub fn bind(&mut self, s: usize) {
        if self.slot != SLOT_NONE || s >= N {
            return;
        }
        let (i, b, kx, class) = (self.pool as usize, self.bytes, self.kernel_extra, self.class);
        self.sgen = budget(|| {
            PEND[i][s].fetch_add(b + kx, Relaxed);
            if let Some(c) = class {
                PC[c as usize][s].fetch_add(b, Relaxed);
            }
            if let Some(o) = OPEN.get(self.open) {
                o.slot.store(s, Relaxed);
            }
            SGEN[s].load(Relaxed)
        });
        self.slot = s;
    }
}

pub struct Refusal<'a> { pub ask: Ask<'a>, pub why: Why, pub room: u64, pub held: u64, pub free: u64 }

// Per pool.
static TOT_H: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TOT_P: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static K: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The part of `TOT_H` that Linux programs hold.
static HL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LIMIT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LIMIT_AT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LIMIT_ROSE: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
// Per pool, per slot.
static HELD: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(0) }; N] }; 2];
// REVIEW B2: per pool, per slot, what is PENDING (bytes + kernel_extra, every class, Read included) — returned to
// TOT_P by `slot_end`, so a grant whose task was reaped mid-grant cannot leave the global term short for good. A
// grant made before its slot's last `slot_end` is stale after it (`SGEN`): its settle / cancel touch nothing.
static PEND: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(0) }; N] }; 2];
static SGEN: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
// Per cap class (Heap, Surface), per slot: held and pending, for the cap term.
static HC: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(0) }; N] }; 2];
static PC: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(0) }; N] }; 2];
// The one-shot test caps: armed (`cap_next_on`), moved into the slot at `slot_begin`.
static CAP: [[AtomicU64; N]; 3] = [const { [const { AtomicU64::new(0) }; N] }; 3];
static CAP_NEXT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
// Refusals: per slot count (`n=`), the burst, its count, the last card, the refused task, short reads.
static RCOUNT: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static BURST: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static BURST_N: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static CARD_MS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
// REVIEW 9 / CONDITIONS-R3 5: the refused-return mark PER TASK — (task id + 1, slot) pairs; MARK_N counts the live
// ones, so a syscall entry with none pays one load (REVIEW 10: no slot lookup on the syscall path).
const MARKS: usize = 32;
static MARK_T: [AtomicU64; MARKS] = [const { AtomicU64::new(0) }; MARKS];
static MARK_S: [AtomicUsize; MARKS] = [const { AtomicUsize::new(0) }; MARKS];
static MARK_N: AtomicUsize = AtomicUsize::new(0);
static DRIFT: AtomicU64 = AtomicU64::new(0);
static PEND_RETURNED: AtomicU64 = AtomicU64::new(0);
static SHORT: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static PPOOL: [AtomicU8; N] = [const { AtomicU8::new(0) }; N];
static ROOM_TICK: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(u64::MAX) }; N] }; 2];
static ROOM_VAL: [[AtomicU64; N]; 2] = [const { [const { AtomicU64::new(0) }; N] }; 2];
static REFUSED_TOTAL: AtomicU64 = AtomicU64::new(0);
static LAUNCH_CARD_MS: AtomicU64 = AtomicU64::new(0);
static CARDS: AtomicU64 = AtomicU64::new(0);
static NONE_SAID: AtomicBool = AtomicBool::new(false);
static BUDGET: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

fn budget<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::without_interrupts(|| {
        let _g = BUDGET.lock();
        f()
    })
}

/// The pool a NEW program's pages come from: Frames whenever the frames pool has a source, else the heap
/// (frames-none, said once per boot).
pub fn program_pool() -> Pool {
    if crate::frames::source() != crate::frames::Source::None && crate::frames::pool_total() > 0 {
        return Pool::Frames;
    }
    if !NONE_SAID.swap(true, AcqRel) {
        serial_println!("[mem] pool=heap reason=frames-none (program pages from the kernel heap under the global term)");
    }
    Pool::Heap
}

/// The pool slot `s`'s pages come from (fixed at `slot_begin`).
pub fn slot_pool(s: usize) -> Pool {
    if s < N && PPOOL[s].load(Acquire) == 1 { Pool::Frames } else { Pool::Heap }
}

fn pool_free(p: Pool) -> u64 {
    match p {
        Pool::Heap => crate::allocator::heap_free() as u64,
        Pool::Frames => crate::frames::free_bytes(),
    }
}

/// Once per launch, after the slot claim and the loader's reset: the slot's pool, its one-shot caps, its counts.
pub fn slot_begin(s: usize) {
    if s >= N {
        return;
    }
    LAST_BEGUN.store(s, Release);
    for c in 0..3 {
        CAP[c][s].store(CAP_NEXT[c].swap(0, AcqRel), Release);
    }
    PPOOL[s].store(program_pool() as u8, Release);
    RCOUNT[s].store(0, Relaxed);
    BURST[s].store(false, Relaxed);
    BURST_N[s].store(0, Relaxed);
    marks_clear_slot(s);
    SHORT[s].store(0, Relaxed);
    for w in 0..2 {
        ROOM_TICK[w][s].store(u64::MAX, Relaxed);
        ROOM_VAL[w][s].store(0, Relaxed);
    }
}

/// The slot's last teardown: what it holds must be 0, else `[mem] leak` (and the books are closed so the next
/// tenant is not refused for memory nobody holds).
pub fn slot_end(s: usize) {
    if s >= N {
        return;
    }
    let left = budget(|| {
        let mut left = 0;
        for p in 0..2 {
            let h = HELD[p][s].swap(0, AcqRel);
            if h != 0 {
                TOT_H[p].fetch_sub(h.min(TOT_H[p].load(Relaxed)), Relaxed);
                left += h;
            }
        }
        for c in 0..2 {
            HC[c][s].store(0, Relaxed);
            PC[c][s].store(0, Relaxed);
        }
        // REVIEW B2: a grant still pending here belonged to a task reaped mid-grant: back to the pool's term.
        let mut back = 0;
        for p in 0..2 {
            let pd = PEND[p][s].swap(0, AcqRel);
            if pd != 0 {
                sub(&TOT_P[p], pd);
                if p == Pool::Frames as usize {
                    (0..OPEN.len()).filter(|i| OPEN[*i].slot.load(Relaxed) == s && OPEN[*i].task.load(Relaxed) != 0).for_each(|i| close_one(i, u64::MAX));
                }
                back += pd;
                maybe_disarm(p);
            }
        }
        SGEN[s].fetch_add(1, Relaxed);
        if back != 0 {
            PEND_RETURNED.fetch_add(back, Relaxed);
        }
        left
    });
    marks_clear_slot(s);
    for c in 0..3 {
        CAP[c][s].store(0, Relaxed);
    }
    if left != 0 {
        LEAKED.fetch_add(left, Relaxed);
        LEAKED_BY[s].fetch_add(left, Relaxed);
        serial_println!("[mem] leak slot={} held_kb={} (R90)", s, left >> 10);
    }
}

/// What a pool of `t` bytes keeps from Linux programs: 512 MiB or an eighth, but never more than the half that was the rule before.
pub const fn reserve(t: u64) -> u64 {
    let r = if t / 8 > 512 * MIB { t / 8 } else { 512 * MIB };
    if r < t / 2 { r } else { t / 2 }
}

/// The room of one ask: `f` bytes free, `k` + `x` the kernel's, `h` held by ring 3, `hl` of them by Linux programs, `pd` pending, `r`
/// the reserve ([`reserve`]; 0 = this pool has none, and Linux programs are as everyone).
const fn rule(linux: bool, f: u64, h: u64, hl: u64, k: u64, pd: u64, x: u64, r: u64) -> u64 {
    let (left, own) = (f.saturating_sub(k + pd + x), h.saturating_sub(hl));
    if r == 0 {
        return left.saturating_sub(h) / 2;
    }
    if linux {
        return left.saturating_sub(r);
    }
    let half = (f + hl).saturating_sub(k + own + pd + x) / 2;
    let end = left.saturating_sub(r / 2);
    if hl == 0 || half < end { half } else { end }
}

/// The arithmetic, checked as it is compiled, for both arches: a machine of 6 GB with a pool of 5,872 MiB, in MiB.
const _: () = {
    const fn at(linux: bool, f: u64, h: u64, hl: u64, k: u64, pd: u64, x: u64) -> u64 {
        rule(linux, f * MIB, h * MIB, hl * MIB, k * MIB, pd * MIB, x * MIB, reserve(5872 * MIB)) / MIB
    }
    const fn before(f: u64, h: u64, k: u64, pd: u64, x: u64) -> u64 {
        f.saturating_sub(k + h + pd + x) / 2
    }
    assert!(reserve(5872 * MIB) / MIB == 734 && reserve(4096 * MIB) == 512 * MIB && reserve(16384 * MIB) == 2048 * MIB && reserve(512 * MIB) == 256 * MIB);
    // No Linux program: the rule before it, also where it clamps at 0.
    assert!(at(false, 5872, 0, 0, 0, 0, 0) == before(5872, 0, 0, 0, 0));
    assert!(at(false, 5000, 874, 0, 100, 7, 3) == before(5000, 874, 100, 7, 3));
    assert!(at(false, 2936, 2936, 0, 0, 0, 0) == 0 && before(2936, 2936, 0, 0, 0) == 0);
    assert!(at(false, 100, 5000, 0, 300, 9, 9) == 0 && at(false, 0, 0, 0, 1, 1, 1) == 0);
    // Alone, Linux programs come to the reserve and no further; there anyone else still has its half.
    assert!(at(true, 5872, 0, 0, 0, 0, 0) == 5138 && at(true, 734, 5138, 5138, 0, 0, 0) == 0 && at(false, 734, 5138, 5138, 0, 0, 0) == 367);
    assert!(at(false, 367, 5505, 5138, 0, 0, 0) == 0);
    // The old rule at the old limit: a build at half of the pool left nobody anything.
    assert!(before(2936, 2936, 0, 0, 0) == 0 && at(false, 2936, 2936, 2936, 0, 0, 0) == 2569);
};

/// The global term's room in pool `p` for an ask with kernel draw `x`. Under `BUDGET`.
fn global_room(p: Pool, x: u64, linux: bool) -> (u64, u64) {
    let i = p as usize;
    let f = pool_free(p);
    let (h, pd) = (TOT_H[i].load(Relaxed), TOT_P[i].load(Relaxed));
    let lim = LIMIT[i].load(Relaxed);
    let f_eff = if lim != 0 { f.min(lim.saturating_sub(h + pd)) } else { f };
    // For Linux programs: less what is drawn of the native part already, and what is free where no page of theirs goes.
    let (pd, f_eff) = if linux && p == Pool::Frames && lim == 0 { (pd.saturating_sub(drawn_now()), f_eff.saturating_sub(crate::frames::loose())) } else { (pd, f_eff) };
    let r = if p == Pool::Frames && lim == 0 { reserve(crate::frames::pool_total()) } else { 0 }; // a pool modelled by a test: the plain rule
    (rule(linux, f_eff, h, HL[i].load(Relaxed), K[i].load(Relaxed), pd, x, r), f_eff)
}

/// The bytes Linux programs may still take from the frames pool.
pub fn room_linux() -> u64 {
    budget(|| global_room(Pool::Frames, 0, true).0)
}

/// After a refusal for room: may the ask be made again? Pages of files that Linux programs left behind are given back first, as many
/// as the ask lacked. The caller holds no lock.
pub fn reclaim(r: &Refusal) -> bool {
    if !matches!(r.why, Why::Global) || r.ask.pool != Pool::Frames {
        return false;
    }
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        let end = pool_free(Pool::Frames) + r.ask.bytes.saturating_sub(r.room) * 2;
        let mut any = false;
        while pool_free(Pool::Frames) < end && crate::arch::linuxabi::pages::give_back() {
            any = true;
        }
        return any;
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    false
}

/// The budget had room and no run of whole granules was found: kept pages of files lie in too many of them. Some thousand go back; `true`:
/// some did, look again (SR10938). The caller holds no lock.
pub fn make_whole() -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    return (0..16).fold(false, |any, _| crate::arch::linuxabi::pages::give_back() || any);
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    false
}

/// [`crate::frames::alloc_run`], and again after [`make_whole`] until no kept page is left to give.
pub fn run(bytes: u64) -> Option<crate::frames::Run> {
    loop {
        match crate::frames::alloc_run(bytes) {
            None if make_whole() => {}
            r => return r,
        }
    }
}

/// [`ask`], and again after a [`reclaim`], a few times: for an asker that holds no lock.
pub fn ask_again(mut a: Ask) -> Result<Grant, Refusal> {
    for _ in 0..4 {
        match ask(a) {
            Err(r) if reclaim(&r) => a = r.ask,
            r => return r,
        }
    }
    ask(a)
}

/// Ask for `a.bytes` (plus `a.kernel_extra`) in `a.pool`. Granted = pending until commit/cancel.
pub fn ask(a: Ask) -> Result<Grant, Refusal> {
    let s = a.slot;
    let class = cap_of(&a.what);
    let r = budget(|| {
        let i = a.pool as usize;
        let held = if s < N { HELD[i][s].load(Relaxed) } else { 0 };
        if a.bytes > a.limit {
            return Err((Why::Window, a.limit, held, 0));
        }
        if let (Some(c), true) = (class, s < N) {
            let cap = CAP[c as usize][s].load(Relaxed);
            if cap != 0 {
                let used = if c == CapOn::Read { 0 } else { HC[c as usize][s].load(Relaxed) + PC[c as usize][s].load(Relaxed) };
                if used + a.bytes > cap {
                    return Err((Why::Cap, cap.saturating_sub(used), held, 0));
                }
            }
        }
        if a.pool == Pool::Frames && crate::frames::source() == crate::frames::Source::None {
            return Err((Why::FramesNone, 0, held, 0));
        }
        let (room, f) = global_room(a.pool, a.kernel_extra, matches!(a.what, What::Linux));
        if a.bytes > room {
            return Err((Why::Global, room, held, f));
        }
        TOT_P[i].fetch_add(a.bytes + a.kernel_extra, Relaxed);
        if s < N {
            PEND[i][s].fetch_add(a.bytes + a.kernel_extra, Relaxed);
        }
        if let (Some(c), true) = (class, s < N) {
            if c != CapOn::Read {
                PC[c as usize][s].fetch_add(a.bytes, Relaxed);
            }
        }
        if LIMIT[i].load(Relaxed) != 0 && TOT_H[i].load(Relaxed) + TOT_P[i].load(Relaxed) > LIMIT_AT[i].load(Relaxed) {
            LIMIT_ROSE[i].store(true, Relaxed);
        }
        let open = if a.pool == Pool::Frames && !matches!(a.what, What::Linux) { open_one(s, a.bytes + a.kernel_extra) } else { usize::MAX };
        Ok((if s < N { SGEN[s].load(Relaxed) } else { 0 }, open))
    });
    match r {
        Ok((sg, open)) => Ok(Grant { open, slot: s, pool: a.pool, bytes: a.bytes, kernel_extra: a.kernel_extra, class: class.filter(|&c| c != CapOn::Read), sgen: sg, linux: matches!(a.what, What::Linux) }),
        Err((why, room, held, free)) => {
            let free = if free == 0 { pool_free(a.pool) } else { free };
            Err(Refusal { ask: a, why, room, held, free })
        }
    }
}

/// `a -= v`, clamped at 0; a clamp is book drift (counted, said once per call site by the caller).
fn sub(a: &AtomicU64, v: u64) -> bool {
    let cur = a.load(Relaxed);
    a.store(cur.saturating_sub(v), Relaxed);
    if v > cur {
        DRIFT.fetch_add(1, Relaxed);
        return true;
    }
    false
}

/// REVIEW-0f144c0c4 condition 3: at most one `[mem] drift` line a second; the line carries how many drift events
/// were not said since the last one (`new=`), so a teardown that drifts on every page says it once.
fn say_drift(at: &str, drift: bool) {
    if !drift {
        return;
    }
    let (t, n) = (crate::arch::ms(), DRIFT.load(Relaxed)); // third review 6: milliseconds, not ticks (raspi4b's tick is frozen at 0)
    let last = DRIFT_SAID_MS.load(Relaxed);
    if last != 0 && t.wrapping_sub(last) < 1000 {
        return;
    }
    if DRIFT_SAID_MS.compare_exchange(last, t.max(1), AcqRel, Relaxed).is_ok() {
        let said = DRIFT_SAID_N.swap(n, AcqRel);
        serial_println!("[mem] drift at={} n={} new={} (R90)", at, n, n.saturating_sub(said));
    }
}
static DRIFT_SAID_MS: AtomicU64 = AtomicU64::new(0);
static DRIFT_SAID_N: AtomicU64 = AtomicU64::new(0);

/// The open grants of native programs in the frames pool, and what each has drawn: a frame is taken before its grant is settled, and would
/// be counted twice in what Linux programs have no room for (SR10975). A frame is drawn by the TASK that asked: the kernel's own taking in
/// another task is not a part of the promise (SR11021). In the same task the two cannot be told apart, for a grant does not come along when
/// its frames are taken. A grant that finds no place here counts as not drawn: Linux programs then have less room for as long as it is open.
struct Open {
    /// The task's id + 1; [`u64::MAX`] = no task; 0 = the place is free.
    task: AtomicU64,
    slot: AtomicUsize,
    bytes: AtomicU64,
    drawn: AtomicU64,
}
static OPEN: [Open; 32] = [const { Open { task: AtomicU64::new(0), slot: AtomicUsize::new(SLOT_NONE), bytes: AtomicU64::new(0), drawn: AtomicU64::new(0) } }; 32];
/// How many places of [`OPEN`] are taken: with none, taking a frame looks at nothing.
static OPENS: AtomicU64 = AtomicU64::new(0);

fn this_task() -> u64 {
    crate::arch::sched::current_id().map_or(u64::MAX, |t| t + 1)
}

/// Under `BUDGET`.
fn open_one(slot: usize, bytes: u64) -> usize {
    let Some(i) = OPEN.iter().position(|o| o.task.load(Relaxed) == 0) else { return usize::MAX };
    let o = &OPEN[i];
    o.slot.store(slot, Relaxed);
    o.bytes.store(bytes, Relaxed);
    o.drawn.store(0, Relaxed);
    o.task.store(this_task(), Release);
    OPENS.fetch_add(1, Relaxed);
    i
}

/// Under `BUDGET`: the place `i` is free. What was drawn past `took` was for another grant of the same task.
fn close_one(i: usize, took: u64) {
    let Some(o) = OPEN.get(i) else { return };
    let task = o.task.swap(0, AcqRel);
    if task == 0 {
        return;
    }
    OPENS.fetch_sub(1, Relaxed);
    let more = o.drawn.swap(0, Relaxed).saturating_sub(took);
    if more != 0 {
        draw(task, more);
    }
}

fn draw(task: u64, n: u64) {
    let mut n = n;
    let mut last = None;
    for o in OPEN.iter().filter(|o| o.task.load(Acquire) == task) {
        let part = o.bytes.load(Relaxed).saturating_sub(o.drawn.load(Relaxed)).min(n);
        o.drawn.fetch_add(part, Relaxed);
        n -= part;
        last = Some(o);
        if n == 0 {
            return;
        }
    }
    if let Some(o) = last {
        o.drawn.fetch_add(n, Relaxed); // more than was asked: it goes with the settling
    }
}

/// `n` bytes of frames were taken, not for a Linux program ([`crate::frames`]).
pub fn drawn(n: u64) {
    if OPENS.load(Relaxed) != 0 {
        draw(this_task(), n);
    }
}

/// Of the pending bytes of the frames pool, those that are taken already.
fn drawn_now() -> u64 {
    if OPENS.load(Relaxed) == 0 {
        return 0;
    }
    OPEN.iter().filter(|o| o.task.load(Acquire) != 0).map(|o| o.drawn.load(Relaxed).min(o.bytes.load(Relaxed))).sum()
}

/// The grant leaves the pending books, and the `took` bytes that were taken by it the drawn ones; `false` = stale (its slot ended since: `slot_end` already returned it).
fn unpend(g: &Grant, took: u64) -> bool {
    let i = g.pool as usize;
    if g.slot < N && SGEN[g.slot].load(Relaxed) != g.sgen {
        return false;
    }
    let mut d = sub(&TOT_P[i], g.bytes + g.kernel_extra);
    if g.slot < N {
        d |= sub(&PEND[i][g.slot], g.bytes + g.kernel_extra);
        if let Some(c) = g.class {
            d |= sub(&PC[c as usize][g.slot], g.bytes);
        }
    }
    close_one(g.open, took);
    if d {
        DRIFT_AT.store(1, Relaxed);
    }
    true
}
static DRIFT_AT: AtomicU64 = AtomicU64::new(0);

fn maybe_disarm(i: usize) {
    if LIMIT[i].load(Relaxed) != 0 && LIMIT_ROSE[i].load(Relaxed) && TOT_H[i].load(Relaxed) + TOT_P[i].load(Relaxed) <= LIMIT_AT[i].load(Relaxed) {
        LIMIT[i].store(0, Relaxed);
        LIMIT_ROSE[i].store(false, Relaxed);
    }
}

/// Pending -> held: `used` of the grant's bytes (an allocation that took less than it asked), the rest cancelled.
pub fn settle(g: Grant, used: u64) {
    let over = used > g.bytes;
    let d = budget(|| {
        if !unpend(&g, used + g.kernel_extra) {
            return false;
        }
        let i = g.pool as usize;
        let used = used.min(g.bytes);
        TOT_H[i].fetch_add(used, Relaxed);
        if g.linux {
            HL[i].fetch_add(used, Relaxed);
        }
        K[i].fetch_add(g.kernel_extra, Relaxed);
        if g.slot < N {
            HELD[i][g.slot].fetch_add(used, Relaxed);
            if let Some(c) = g.class {
                HC[c as usize][g.slot].fetch_add(used, Relaxed);
            }
        }
        maybe_disarm(i);
        DRIFT_AT.swap(0, Relaxed) != 0
    });
    if over {
        DRIFT.fetch_add(1, Relaxed);
    }
    say_drift("settle", d || over);
}

/// Pending -> held, all of it.
pub fn commit(g: Grant) {
    let b = g.bytes;
    settle(g, b);
}

/// The grant is not used (a transient ask's work is done, or the caller gave up).
pub fn cancel(g: Grant) {
    let d = budget(|| {
        unpend(&g, 0);
        maybe_disarm(g.pool as usize);
        DRIFT_AT.swap(0, Relaxed) != 0
    });
    say_drift("cancel", d);
}

/// The allocation itself failed after a grant: cancel it and say the refusal.
pub fn refuse_after(g: Grant, why: Why, what: What) -> i64 {
    let (s, pool, bytes) = (g.slot, g.pool, g.bytes);
    cancel(g);
    let held = held(s, pool);
    refuse(Refusal { ask: Ask { slot: s, pool, bytes, kernel_extra: 0, limit: u64::MAX, what }, why, room: 0, held, free: pool_free(pool) })
}

/// Say a refusal of `bytes` by slot `s` in `pool` whose grant is already settled (the allocation itself failed:
/// `Why::Frames`), with the room 0.
pub fn refused(s: usize, pool: Pool, bytes: u64, why: Why, what: What) -> i64 {
    refuse(Refusal { ask: Ask { slot: s, pool, bytes, kernel_extra: 0, limit: u64::MAX, what }, why, room: 0, held: held(s, pool), free: pool_free(pool) })
}

/// `bytes` slot `s` held of the heap-class kind go back to `pool` (unmap / close / free).
pub fn release(s: usize, pool: Pool, bytes: u64) {
    release_what(s, pool, What::Heap, bytes);
}

/// As `release`, for the cap class of `what` (a surface goes back as a surface).
pub fn release_what(s: usize, pool: Pool, what: What, bytes: u64) {
    release_body(s, pool, what, bytes, None);
}

/// As `release_what`, for a charge taken in generation `sgen` of the slot (its low 24 bits): once that tenant's `slot_end`
/// has run, its books are closed and nothing is taken from the next tenant's.
pub fn release_from(s: usize, sgen: u64, pool: Pool, what: What, bytes: u64) {
    release_body(s, pool, what, bytes, Some(sgen));
}

fn release_body(s: usize, pool: Pool, what: What, bytes: u64, sgen: Option<u64>) {
    let class = cap_of(&what).filter(|&c| c != CapOn::Read);
    let d = budget(|| {
        let i = pool as usize;
        if s < N && sgen.is_some_and(|g| (SGEN[s].load(Relaxed) ^ g) & 0xFF_FFFF != 0) {
            return false;
        }
        // REVIEW 7: ONE clamp for the slot and the total — a release above what the slot holds takes only what it
        // holds from both, and says so.
        let take = if s < N { bytes.min(HELD[i][s].load(Relaxed)) } else { bytes };
        let mut d = take < bytes;
        if d {
            DRIFT.fetch_add(1, Relaxed);
        }
        d |= sub(&TOT_H[i], take);
        if matches!(what, What::Linux) {
            d |= sub(&HL[i], take);
        }
        if s < N {
            sub(&HELD[i][s], take);
            if let Some(c) = class {
                d |= sub(&HC[c as usize][s], take);
            }
        }
        maybe_disarm(i);
        d
    });
    say_drift("release", d);
}

/// The kernel's own known draw on `pool` (kept out of ring 3's room) — and its end.
pub fn kernel_reserve(pool: Pool, bytes: u64) {
    budget(|| { K[pool as usize].fetch_add(bytes, Relaxed); });
}
pub fn kernel_unreserve(pool: Pool, bytes: u64) {
    budget(|| { let k = &K[pool as usize]; k.fetch_sub(bytes.min(k.load(Relaxed)), Relaxed); });
}
pub fn release_kernel(pool: Pool, bytes: u64) {
    kernel_unreserve(pool, bytes);
}

/// Bytes slot `s` holds in `pool` now (read-only; 0 for a slotless or unknown slot).
pub fn held(s: usize, pool: Pool) -> u64 {
    if s < N { HELD[pool as usize][s].load(Acquire) } else { 0 }
}

/// Every slot's held bytes in `pool`, and the kernel's registered draw on it.
pub fn held_total(pool: Pool) -> u64 { TOT_H[pool as usize].load(Acquire) }
pub fn kernel_held(pool: Pool) -> u64 { K[pool as usize].load(Acquire) }

/// The room of slot `s` in `pool` for one more ask under `limit`: the least term, rounded DOWN to 1 MiB.
pub fn room(s: usize, pool: Pool, limit: u64) -> u64 {
    let r = budget(|| {
        let mut r = limit;
        if s < N {
            let cap = CAP[CapOn::Heap as usize][s].load(Relaxed);
            if cap != 0 {
                r = r.min(cap.saturating_sub(HC[0][s].load(Relaxed) + PC[0][s].load(Relaxed)));
            }
        }
        if pool == Pool::Frames && crate::frames::source() == crate::frames::Source::None {
            return 0;
        }
        r.min(global_room(pool, 0, false).0)
    });
    r & !(MIB - 1)
}

/// `SYS_MEM_ROOM`'s answer for slot `s`: `room` recomputed at most once per scheduler tick per slot (a cached
/// value otherwise), so the number cannot be polled into a fine timer of other programs' allocations.
pub fn room_cached(s: usize, which: usize, pool: Pool, limit: u64) -> u64 {
    if s >= N || which > 1 {
        return room(s, pool, limit);
    }
    let t = crate::arch::ticks();
    if ROOM_TICK[which][s].load(Acquire) == t {
        return ROOM_VAL[which][s].load(Acquire);
    }
    let r = room(s, pool, limit);
    ROOM_VAL[which][s].store(r, Release);
    ROOM_TICK[which][s].store(t, Release);
    r
}

/// Tests: arm a one-shot cap of `bytes` on the next launched slot's asks of kind `on` (0 disarms).
pub fn cap_next_on(on: CapOn, bytes: u64) { CAP_NEXT[on as usize].store(bytes, Release); }
pub fn cap_next(bytes: u64) { cap_next_on(CapOn::Heap, bytes) }
pub fn cap_next_surface(bytes: u64) { cap_next_on(CapOn::Surface, bytes) }

/// Tests: model `pool` as `bytes` in size for the global term (`f_eff = min(f, bytes - H - P)`); 0 disarms. It
/// disarms itself when held + pending in that pool returns to what it was at arming, after having risen.
pub fn pool_limit_next(pool: Pool, bytes: u64) {
    budget(|| {
        let i = pool as usize;
        let at = TOT_H[i].load(Relaxed) + TOT_P[i].load(Relaxed);
        LIMIT[i].store(if bytes == 0 { 0 } else { bytes + at }, Relaxed); // CONDITIONS-R3 4: armed at `bytes` + what is held at arm (other programs alive during the test)
        LIMIT_AT[i].store(at, Relaxed);
        LIMIT_ROSE[i].store(false, Relaxed);
    });
}

/// A read served short instead of refused (no line, no card).
pub fn note_short(s: usize) { if s < N { SHORT[s].fetch_add(1, Relaxed); } }
pub fn short_reads(s: usize) -> u64 { if s < N { SHORT[s].load(Acquire) } else { 0 } }
pub fn refusals(s: usize) -> u64 { if s < N { RCOUNT[s].load(Acquire) } else { 0 } }
pub fn refusals_total() -> u64 { REFUSED_TOTAL.load(Acquire) }
pub fn cards() -> u64 { CARDS.load(Acquire) }
/// Slot `s` has an open refusal burst (refused, no grant since).
pub fn burst_open(s: usize) -> bool { s < N && BURST[s].load(Acquire) }

/// A grant landed for slot `s` (its next refusal opens a new burst, shown again).
pub fn granted(s: usize) {
    if s < N && BURST[s].load(Relaxed) {
        BURST[s].store(false, Relaxed);
        BURST_N[s].store(0, Relaxed);
    }
}

fn tid_now() -> u64 { crate::arch::sched::current_id().map_or(0, |t| t + 1) }

/// At each syscall's entry: the CALLING task's "refused on its last return" mark is spent (siblings untouched). One
/// load when no task is marked.
#[inline]
pub fn syscall_entry() {
    if MARK_N.load(Relaxed) == 0 {
        return;
    }
    let t = tid_now();
    for i in 0..MARKS {
        if MARK_T[i].load(Relaxed) == t && MARK_T[i].compare_exchange(t, 0, AcqRel, Relaxed).is_ok() {
            MARK_N.fetch_sub(1, Relaxed);
        }
    }
}

/// Mark task `t` (id + 1) of slot `s` as refused on its return.
fn mark(t: u64, s: usize) {
    if t == 0 {
        return;
    }
    for i in 0..MARKS {
        if MARK_T[i].load(Relaxed) == t {
            MARK_S[i].store(s, Relaxed);
            return;
        }
    }
    for i in 0..MARKS {
        if MARK_T[i].compare_exchange(0, t, AcqRel, Relaxed).is_ok() {
            MARK_S[i].store(s, Relaxed);
            MARK_N.fetch_add(1, Relaxed);
            return;
        }
    }
    // Full (32 tasks refused and none returned to a syscall since): the oldest guess is replaced — a miss, never
    // a misattribution to another task.
    // REVIEW-0f144c0c4 condition 5: a CAS here too, so a clear racing the replace never leaves MARK_N off by one.
    let i = (t as usize) % MARKS;
    for _ in 0..4 {
        let cur = MARK_T[i].load(Relaxed);
        if MARK_T[i].compare_exchange(cur, t, AcqRel, Relaxed).is_ok() {
            MARK_S[i].store(s, Relaxed);
            if cur == 0 {
                MARK_N.fetch_add(1, Relaxed);
            }
            return;
        }
    }
}

fn marked(t: u64, s: usize) -> bool {
    t != 0 && (0..MARKS).any(|i| MARK_T[i].load(Acquire) == t && MARK_S[i].load(Acquire) == s)
}

fn marks_clear_slot(s: usize) {
    for i in 0..MARKS {
        let t = MARK_T[i].load(Relaxed);
        if t != 0 && MARK_S[i].load(Relaxed) == s && MARK_T[i].compare_exchange(t, 0, AcqRel, Relaxed).is_ok() {
            MARK_N.fetch_sub(1, Relaxed);
        }
    }
}

/// THE refusal: the one wire line (first of every burst always, then the 2nd-16th, then every 64th, per slot),
/// the one card (per program per burst, at most one per 30 s; never for a pacer ask), the refused task's mark.
/// Answers `-ENOMEM`. Call it with no sbrk / budget lock held.
pub fn refuse(r: Refusal) -> i64 {
    let s = r.ask.slot;
    let total = REFUSED_TOTAL.fetch_add(1, Relaxed) + 1;
    LAST_WHY.store(r.why as u8 as usize | (s.min(N) << 8), Release);
    if matches!(r.ask.what, What::Pacer | What::Query) {
        // REVIEW 9: the line only — no burst opened, no mark, no card (the caller's own bound, not memory).
        let name = crate::arch::sched::current_name().unwrap_or("-");
        serial_println!(
            "[mem] REFUSED name={} slot={} what={} pool={} ask_kb={} held_kb={} room_kb={} free_kb={} reason={} n={} (R90)",
            name, s as isize, WhatFmt(r.ask.what), r.ask.pool.word(), r.ask.bytes >> 10, r.held >> 10, r.room >> 10, r.free >> 10, r.why.word(), total
        );
        return una_abi::ENOMEM;
    }
    let (n, first, k) = if s < N {
        let n = RCOUNT[s].fetch_add(1, Relaxed) + 1;
        let first = !BURST[s].swap(true, AcqRel);
        if first { BURST_N[s].store(0, Relaxed); }
        (n, first, BURST_N[s].fetch_add(1, Relaxed) + 1)
    } else {
        (total, true, 1)
    };
    let name = match r.ask.what { What::Image(p) => p, _ => crate::arch::sched::current_name().unwrap_or("-") };
    if first || k <= 16 || k % 64 == 0 {
        serial_println!(
            "[mem] REFUSED name={} slot={} what={} pool={} ask_kb={} held_kb={} room_kb={} free_kb={} reason={} n={} (R90)",
            name, s as isize, WhatFmt(r.ask.what), r.ask.pool.word(), r.ask.bytes >> 10, r.held >> 10, r.room >> 10, r.free >> 10, r.why.word(), n
        );
    }
    if s < N {
        mark(tid_now(), s);
    }
    let now = crate::arch::ms();
    let stamp = if s < N { &CARD_MS[s] } else { &LAUNCH_CARD_MS };
    let last = stamp.load(Relaxed);
    if first && (last == 0 || now.saturating_sub(last) >= 30_000) {
        stamp.store(now.max(1), Relaxed);
        let (mut t, mut l) = ([0u8; 64], [0u8; 80]);
        let (tn, ln) = if matches!(r.ask.what, What::Image(_)) {
            (fill(&mut t, format_args!("{} could not open", short(name))), fill(&mut l, format_args!("Not enough memory to start it ({} MB).", r.ask.bytes.div_ceil(MIB))))
        } else {
            let mb = r.ask.bytes.div_ceil(MIB);
            let tn = fill(&mut t, format_args!("{} needs more memory", short(name)));
            // REVIEW: the second line says what is true for THIS refusal's reason.
            let ln = match r.why {
                Why::Global => fill(&mut l, format_args!("It asked for {} MB; apps have {} MB free.", mb, r.room >> 20)),
                Why::Window | Why::Cap => fill(&mut l, format_args!("It asked for {} MB, past its own limit.", mb)),
                Why::Frames | Why::FramesNone => fill(&mut l, format_args!("It asked for {} MB; memory for apps is full.", mb)),
                Why::Heap | Why::Layer => fill(&mut l, format_args!("It asked for {} MB; the system could not set that aside.", mb)),
            };
            (tn, ln)
        };
        if crate::callout::post(b"", &t[..tn], &l[..ln], b"", 0, b"") {
            CARDS.fetch_add(1, Relaxed);
        }
    }
    una_abi::ENOMEM
}

/// "Closed by memory": `Some(held_kb)` when slot `s`'s program ends with `EXIT_OOM` while its burst is open, or
/// faults between a refused return and the faulting task's own next syscall; `None` for any other end.
pub fn on_exit(s: usize, status: i64, faulted: bool) -> Option<u64> {
    if s >= N {
        return None;
    }
    let oom = if faulted {
        marked(tid_now(), s)
    } else {
        status as u64 == una_abi::EXIT_OOM && BURST[s].load(Acquire)
    };
    if !oom {
        return None;
    }
    OOM_ENDS.fetch_add(1, Relaxed);
    crate::callout::oom_end(s); // SBRKCEIL R8, 2: Holocron's backstop
    Some((HELD[0][s].load(Acquire) + HELD[1][s].load(Acquire)) >> 10)
}

/// aarch64's end edge (no free-edge seam there): when `on_exit` says "closed by memory", the line and the card.
pub fn el0_end(s: usize, name: &str, status: i64, faulted: bool) {
    if let Some(kb) = on_exit(s, status, faulted) {
        serial_println!("[task] end name={} slot={} cause=oom:{}", name, s, kb);
        closed_card(name);
    }
}

/// THE "ran out of memory and closed" card (not rate-limited: one per program end).
pub fn closed_card(name: &str) {
    let (mut t, mut l) = ([0u8; 64], [0u8; 48]);
    let tn = fill(&mut t, format_args!("{} ran out of memory and closed", short(name)));
    let ln = fill(&mut l, format_args!("Close other apps, then open it again."));
    if crate::callout::post(b"", &t[..tn], &l[..ln], b"", 0, b"") {
        CARDS.fetch_add(1, Relaxed);
    }
}

fn short(name: &str) -> &str {
    name.get(..name.len().min(24)).unwrap_or("-")
}

struct WhatFmt<'a>(What<'a>);

impl core::fmt::Display for WhatFmt<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            What::Heap => f.write_str("heap"),
            What::Image(_) => f.write_str("image"),
            What::Table => f.write_str("table"),
            What::Surface { w, h } => write!(f, "surface {}x{}", w, h),
            What::Kdf { m_kib } => write!(f, "kdf m_kib={}", m_kib),
            What::Read => f.write_str("read"),
            What::Write => f.write_str("write"),
            What::Linux => f.write_str("linux"),
            What::List => f.write_str("list"),
            What::Query => f.write_str("query"),
            What::Pacer => f.write_str("pacer"),
        }
    }
}

/// Printable ASCII into a fixed buffer (a card carries printable ASCII only); cut at the end, never the heap.
pub fn fill(b: &mut [u8], a: core::fmt::Arguments) -> usize {
    struct W<'a> { b: &'a mut [u8], n: usize }
    impl core::fmt::Write for W<'_> {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            for &c in s.as_bytes() {
                if self.n < self.b.len() {
                    self.b[self.n] = if (0x20..0x7F).contains(&c) { c } else { b'?' };
                    self.n += 1;
                }
            }
            Ok(())
        }
    }
    let mut w = W { b, n: 0 };
    let _ = core::fmt::write(&mut w, a);
    w.n
}

// ── tests memroom's read-outs (no behaviour) ───────────────────────────────────────────────────────────────────
static LAST_BEGUN: AtomicUsize = AtomicUsize::new(SLOT_NONE);
static LAST_WHY: AtomicUsize = AtomicUsize::new(usize::MAX);
static OOM_ENDS: AtomicU64 = AtomicU64::new(0);
static LEAKED: AtomicU64 = AtomicU64::new(0);

/// The slot the latest `slot_begin` opened.
pub fn last_begun() -> usize { LAST_BEGUN.load(Acquire) }
/// The reason word of the latest refusal of slot `s` (`SLOT_NONE` = any slot), `-` if the latest was another's.
pub fn last_why(s: usize) -> &'static str {
    let v = LAST_WHY.load(Acquire);
    if v == usize::MAX || (s != SLOT_NONE && v >> 8 != s.min(N)) {
        return "-";
    }
    [Why::Window, Why::Cap, Why::Global, Why::Frames, Why::FramesNone, Why::Layer, Why::Heap].iter().find(|w| **w as u8 as usize == v & 0xFF).map_or("-", |w| w.word())
}
/// Program ends read as "closed by memory" since boot.
pub fn oom_ends() -> u64 { OOM_ENDS.load(Acquire) }
/// Bytes found still held at a slot's last teardown since boot (each said as `[mem] leak`).
pub fn leaked() -> u64 { LEAKED.load(Acquire) }
/// The part of it slot `s` left, over all its tenants.
pub fn leaked_by(s: usize) -> u64 { LEAKED_BY.get(s).map_or(0, |v| v.load(Acquire)) }
static LEAKED_BY: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

/// MEMROOM (SBRKCEIL class B): a zeroed byte buffer of `n`, or `None` when the heap cannot give it — a ring-3 path's
/// bounded per-call buffer answers `-ENOMEM` instead of halting the kernel.
pub fn try_zeroed(n: usize) -> Option<alloc::vec::Vec<u8>> {
    try_zeroed_for(n, "buffer")
}

/// As [`try_zeroed`], naming the site (`what=`) in the refusal's line. REVIEW-0f144c0c4 condition 4: a failure says
/// one `[mem] REFUSED … reason=heap` line, at most one a second (`n=` counts every failure since boot).
pub fn try_zeroed_for(n: usize, what: &str) -> Option<alloc::vec::Vec<u8>> {
    let mut v = alloc::vec::Vec::new();
    if v.try_reserve_exact(n).is_err() {
        let k = ZERO_FAILS.fetch_add(1, Relaxed) + 1;
        let (t, last) = (crate::arch::ms(), ZERO_SAID_MS.load(Relaxed)); // third review 6: milliseconds, not ticks
        if (last == 0 || t.wrapping_sub(last) >= 1000) && ZERO_SAID_MS.compare_exchange(last, t.max(1), AcqRel, Relaxed).is_ok() {
            serial_println!(
                "[mem] REFUSED name={} slot={} what={} pool=heap ask_kb={} free_kb={} reason=heap n={} (R90)",
                crate::arch::sched::current_name().unwrap_or("-"), caller_slot() as isize, what, n.div_ceil(1024), crate::allocator::heap_free() >> 10, k
            );
        }
        return None;
    }
    v.resize(n, 0);
    Some(v)
}
static ZERO_FAILS: AtomicU64 = AtomicU64::new(0);
static ZERO_SAID_MS: AtomicU64 = AtomicU64::new(0);

/// A grant cancelled when it goes out of scope — for a transient charge that lives while one buffer does (A3's image
/// copy): every early return of the holder ends the charge.
pub struct Held(Option<Grant>);
impl Drop for Held {
    fn drop(&mut self) {
        if let Some(g) = self.0.take() {
            cancel(g);
        }
    }
}
pub fn hold(g: Grant) -> Held { Held(Some(g)) }

/// MEMROOM (SBRKCEIL A3): the launcher's checks on an image's first 64 bytes, BEFORE the whole file is read:
/// ELF magic, ELF64, little-endian, `machine`. `Err((errno, why))` in `spawn_path_checked`'s words.
pub fn image_head_ok(head: &[u8], machine: u16) -> Result<(), (i64, &'static str)> {
    if !(head.len() >= 20 && head[0..4] == [0x7F, b'E', b'L', b'F']) {
        return Err((una_abi::ENOEXEC, "not-elf"));
    }
    if head[4] != 2 {
        return Err((una_abi::ENOEXEC, "not-elf64"));
    }
    if head[5] != 1 {
        return Err((una_abi::ENOEXEC, "not-little-endian"));
    }
    if u16::from_le_bytes([head[18], head[19]]) != machine {
        return Err((una_abi::ENOEXEC, if machine == 62 { "not-x86-64" } else { "not-aarch64" }));
    }
    Ok(())
}

/// A3: the image copy's charge — `size` bytes of heap for the launcher's whole-file read, named by `path`.
/// Refused: the line and the card, `(-ENOMEM, "memory")`.
pub fn image_copy_charge(path: &str, size: u64) -> Result<Held, (i64, &'static str)> {
    // REVIEW-0f144c0c4 N2: charged to the launcher's own slot, so a launcher reaped inside the read has it returned by
    // its `slot_end` (a kernel launcher is SLOT_NONE: no reap mid-read).
    ask(Ask { slot: caller_slot(), pool: Pool::Heap, bytes: size, kernel_extra: 0, limit: u64::MAX, what: What::Image(path) })
        .map(hold)
        .map_err(|r| (refuse(r), "memory"))
}

/// Book drift events since boot (each said as `[mem] drift`), and pending bytes `slot_end` returned since boot.
pub fn drift() -> u64 { DRIFT.load(Acquire) }
pub fn pend_returned() -> u64 { PEND_RETURNED.load(Acquire) }
/// The pending total of `pool` (TOT_P) — for tests memroom's kill leg.
pub fn pending_total(pool: Pool) -> u64 { TOT_P[pool as usize].load(Acquire) }

/// The slot of the calling task (`SLOT_NONE` for a kernel task): list, query, staging and KDF charges go to it.
pub fn caller_slot() -> usize {
    #[cfg(target_arch = "x86_64")]
    { crate::arch::memory::current_slot().unwrap_or(SLOT_NONE) }
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    { crate::arch::xwin::current_slot().unwrap_or(SLOT_NONE) }
    #[cfg(all(target_arch = "aarch64", not(feature = "aarch64_el0")))]
    { SLOT_NONE } // no EL0 layer: every caller is a kernel task
}
