// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — driver (what every SSD command shares: how long it may take, who holds the disk, what a miss costs)
//!
//! DISKSLOW (LEDGER SR10840). Until now one command that took more than a second closed the disk until restart. A drive
//! that cleans its flash under a heavy build pauses for longer than that and is well.
//!
//! * [`attempt_ms`] sizes the wait to the command. Neither ATA (ACS) nor NVMe gives a command a longest time. The figures
//!   are this file's, with the reason beside each.
//! * A miss is followed by the controller's own recovery (`ahci::recover`, `nvme::recover`), then the SAME command is
//!   issued once more ([`attempts`]). The holder keeps the disk throughout and one command is outstanding at a time, so
//!   no later write can pass the one that is tried again; and it is tried again only when the controller has let go of
//!   the first (engine stopped and link reset; completion seen, or controller disabled), so the first cannot land late.
//! * DISKBOUND (SR10860): all of it, waits, reset and second try, ends inside [`CALL_MS`]; then the caller has its error.
//!   What is not back by then is left as it is ([`Health::leave`]) and the next caller goes on with it before anything else,
//!   the DMA buffer untouched until the controller is quiet.
//! * SAVEBOUND (SR10860): what one save (or read) of a program costs in all, over every command it needs, is bounded too:
//!   [`Saving`]. The task that draws has [`RENDER_CALL_MS`] for the whole of an ask, its wait for the root's lock included.
//! * A reset has the time the HARDWARE needs (`ahci::T_READY_MS`, NVMe's `CAP.TO`), which may be longer than a call: it goes on
//!   across calls ([`Health::resetting`]), each caller waits its share on the one that is under way, and none starts it again.
//!   Who sent nothing meanwhile is told Busy, not an error, and a save waits for the reset with no lock held ([`reset_waited`]).
//! * A flush is never sent again (FLUSHDOUBT, SR10861), nor is a command the device ANSWERED with an error. A reset may have
//!   cost the drive its cache, and so may whatever made it answer a flush with an error: [`Health::lost`] is counted when
//!   either happens with writes that no flush has covered, and who
//!   wrote them must be told (`block::losses`).
//! * A disk is closed when another one answers in its place, or when [`STRIKES`] resets in a row did not bring it back in the
//!   time the hardware may take. A reset that completed is no strike, however slow it was: a slow disk stays open.
//!
//! [`Loan`]: a command runs with NO lock held. The holder takes the disk's record out under a short masked lock and puts
//! it back after; a caller that finds it out waits its own bound and is told Busy. If the holder's task dies the record
//! comes back marked `stale`, and the next holder recovers the controller before its own command.

use crate::drivers::masklock::MaskedMutex;
use crate::drivers::block::wait::cycles_ms;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::*};

/// What a command asks of the device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// IDENTIFY, SMART, queue management: answered from the device's own memory.
    Admin,
    Read,
    Write,
    Flush,
}

/// The issue and one more; for a flush the issue only.
pub fn attempts(kind: Kind) -> u32 {
    if kind == Kind::Flush { 1 } else { 2 }
}
/// Resets in a row that ran out of the hardware's own time before the disk is closed.
pub const STRIKES: u32 = 3;
/// How long another caller waits for a held disk before it is told Busy (it issued nothing and may ask again).
pub const T_HOLD_MS: u64 = 1_500;

/// DISKBOUND (SR10860): the most one call on a disk may take, everything in it: a program that saves stands still for this
/// long, and a person who sees nothing move for longer reaches for the power button. A drive's own pauses (cleaning its
/// flash, a weak sector) are a few seconds.
pub const CALL_MS: u64 = 15_000;
/// The same while the disk is in trouble: a command missed inside the last [`TROUBLE_MS`]. One operation of the file system
/// makes several calls, and waits the long time once.
pub const TROUBLE_CALL_MS: u64 = 5_000;
const TROUBLE_MS: u64 = 30_000;
/// The same for the task that draws: six frames, and no reset.
pub const RENDER_CALL_MS: u64 = 100;
/// The most one call waits for a reset. It bounds the caller, not the reset, which has the hardware's own time.
pub const RESET_SHARE_MS: u64 = 3_000;

/// One MiB a second is slower than any disk these drivers serve.
fn data_ms(bytes: usize) -> u64 {
    (bytes as u64).div_ceil(1024)
}

/// How long one attempt of a command may take, in ms, for `bytes` of data, when the call has `left` ms.
pub fn attempt_ms(kind: Kind, bytes: usize, left: u64) -> u64 {
    if on_render() {
        return left;
    }
    let b = inject::bound();
    if b != 0 {
        return b.min(left);
    }
    let own = data_ms(bytes) + match kind {
        Kind::Admin => 4_000,
        // A read waits behind the drive's own housekeeping, or its retries on a weak sector.
        Kind::Read => 4_000,
        // A write waits for a block to be erased, and on a drive with a full cache for part of the cache to drain.
        Kind::Write => 6_000,
        // The whole volatile cache goes to the medium.
        Kind::Flush => 12_000,
    };
    own.min(left - (left / 3).min(RESET_SHARE_MS)) // the wait for the reset is in the bound too
}

/// The end of a call, in TSC cycles.
#[derive(Clone, Copy)]
pub struct Until(u64);

impl Until {
    pub const fn never() -> Self {
        Until(0)
    }
    pub fn after(ms: u64) -> Self {
        Until(crate::arch::now_cycles().wrapping_add(cycles_ms(ms)).max(1))
    }
    /// What is left of it, in ms.
    pub fn left(self) -> u64 {
        if self.0 == 0 {
            return u64::MAX;
        }
        let l = self.0.wrapping_sub(crate::arch::now_cycles()) as i64;
        if l <= 0 { 0 } else { l as u64 / cycles_ms(1).max(1) }
    }
    /// The first `ms` of it.
    pub fn first(self, ms: u64) -> Self {
        Until::after(self.of(ms))
    }
    /// `ms` of it, or what is left.
    pub fn of(self, ms: u64) -> u64 {
        ms.min(self.left())
    }
}

/// SAVEBOUND (SR10860): the most a disk may keep ONE save waiting, over all its commands, resets and turns behind others: the time
/// beyond [`fair_ms`], which a disk that is well never exceeds. Then the save's next command is refused unsent, and it fails.
pub const SAVE_MS: u64 = 20_000;
/// No command begins with less than this left: a disk that is only slow would be reset for it.
const LAST_MS: u64 = TROUBLE_CALL_MS;

/// What one command of `bytes` (0: a flush) may take before the wait for it counts: a spinning disk that is well needs less, also
/// behind another program's commands. For the task that draws a seek and a turn.
fn fair_ms(bytes: usize) -> u64 {
    match bytes {
        _ if on_render() => 20,
        0 => 1_000,
        n => 100 + data_ms(n),
    }
}

struct Op {
    tid: AtomicU64,
    spent: AtomicU64,
    /// It has waited for a reset: one for each save.
    reset: AtomicBool,
    /// It only looks at the reset, for [`TURN_MS`] ([`reset_waited`]).
    turn: AtomicBool,
    /// It removed the old file: it runs to its end ([`must_finish`]).
    finish: AtomicBool,
}
const NO_OP: Op = Op { tid: AtomicU64::new(0), spent: AtomicU64::new(0), reset: AtomicBool::new(false), turn: AtomicBool::new(false), finish: AtomicBool::new(false) };
static OPS: [Op; 64] = [NO_OP; 64];

fn op() -> Option<&'static Op> {
    let t = me();
    OPS.iter().find(|o| o.tid.load(Relaxed) == t)
}

/// The current task's save, from here to the drop; one inside another is part of it. With 64 tasks at it already the bound is
/// each command's alone.
#[must_use = "the save ends when this is dropped"]
pub struct Saving(Option<&'static Op>);

pub fn saving() -> Saving {
    if op().is_some() {
        return Saving(None);
    }
    let o = OPS.iter().find(|o| o.tid.compare_exchange(0, me(), AcqRel, Relaxed).is_ok());
    if let Some(o) = o {
        o.spent.store(0, Relaxed);
        o.reset.store(false, Relaxed);
        o.turn.store(false, Relaxed);
        o.finish.store(false, Relaxed);
    }
    Saving(o)
}

impl Drop for Saving {
    fn drop(&mut self) {
        if let Some(o) = self.0 {
            o.tid.store(0, Release);
        }
    }
}

/// The current save is past the point where giving up would lose the old file: from here each command has its own bound alone.
pub fn must_finish() {
    if let Some(o) = op() {
        o.finish.store(true, Relaxed);
    }
}

fn save_left() -> u64 {
    op().filter(|o| !o.finish.load(Relaxed)).map_or(u64::MAX, |o| (if on_render() { RENDER_CALL_MS } else { SAVE_MS }).saturating_sub(o.spent.load(Relaxed)))
}

/// Has the current save used up its time? Then the disk is not asked again for it.
pub fn save_over() -> bool {
    save_left() < if on_render() { 10 } else { LAST_MS }
}

/// How long a look at a reset keeps the disk, and with it a core.
const TURN_MS: u64 = 50;

/// Is this call only such a look? Then it does not wait for its turn, says nothing, and costs the save nothing.
pub fn turning() -> bool {
    op().is_some_and(|o| o.turn.load(Relaxed))
}

/// What one call waits for a reset.
pub fn reset_share() -> u64 {
    if turning() { TURN_MS } else { RESET_SHARE_MS }
}

/// SAVEBOUND (SR10860): the disk of `h` is being reset: the current save waits for that with NO lock held, looking after it every
/// few ms (`look`: one empty call on the disk). `true`: it waited, and the reset is over, well or not: ask the disk again. The wait has
/// the reset's own time, which ends each of its steps, and is not taken from [`SAVE_MS`]; a second reset is.
pub fn reset_waited(h: &Health, look: impl Fn()) -> bool {
    if !h.resetting() || on_render() || save_over() || crate::arch::sched::current_id().is_none() || crate::arch::sched::preemptoff::witness().0 {
        return false;
    }
    let Some(o) = op().filter(|o| !o.reset.swap(true, Relaxed)) else { return false };
    let n = h.resets();
    while h.resetting() && h.resets() == n {
        o.turn.store(true, Relaxed);
        look();
        o.turn.store(false, Relaxed);
        if !crate::arch::irqs_masked() {
            crate::arch::sched::sleep_ms(TURN_MS / 2);
            continue;
        }
        // A system call runs masked: it may sleep in its park scope only, and stops when its program is ended.
        crate::drivers::block::park_renew();
        if crate::drivers::block::busy_park(crate::drivers::block::PARK_SITE_CLAIM) != crate::drivers::block::ParkStep::Slept {
            return false;
        }
    }
    true
}

fn waited(t0: u64, fair: u64) {
    if let Some(o) = op().filter(|o| !o.turn.load(Relaxed)) {
        o.spent.fetch_add(ms_since(t0).saturating_sub(fair), Relaxed);
    }
}

/// The current save waited since `t0` (TSC cycles) for its turn at the disk.
pub fn queued(t0: u64) {
    waited(t0, 100);
}

/// DRAWCLOCK (LEDGER SR11149): what is left (ms) to the task that draws of its one [`RENDER_CALL_MS`] for the ticket, the lock and
/// the controller together; none for a moment after it was refused, since one frame asks many times.
pub fn drawing_left() -> u64 {
    let now = crate::arch::now_cycles();
    let at = REFUSED_AT.load(Relaxed);
    if at != 0 && now.wrapping_sub(at) < cycles_ms(RENDER_CALL_MS) {
        return 0;
    }
    op().map_or(RENDER_CALL_MS, |o| RENDER_CALL_MS.saturating_sub(o.spent.load(Relaxed)))
}

/// The task that draws was refused after a wait (cycles, 0 = never).
static REFUSED_AT: AtomicU64 = AtomicU64::new(0);

pub fn drawing_refused() {
    REFUSED_AT.store(crate::arch::now_cycles(), Relaxed);
}

/// The task that draws waited since `t0` for the root's lock. (Any other save waits for the one before it, which has its own end.)
pub fn drawing_waited(t0: u64) {
    if on_render() {
        waited(t0, 0);
    }
}

fn ms_since(t0: u64) -> u64 {
    crate::arch::now_cycles().wrapping_sub(t0) / cycles_ms(1).max(1)
}

/// What one disk has been like. All of it is changed only by the task that has the disk out.
pub struct Health {
    strikes: AtomicU32,
    /// When a command last missed (cycles, 0 = never).
    missed_at: AtomicU64,
    /// The disk is out since (cycles, 0 = it is here).
    out_since: AtomicU64,
    /// A command, or a reset that was not finished, is still on it.
    left: AtomicBool,
    /// Writes that no flush has covered.
    dirty: AtomicBool,
    lost: AtomicU32,
    /// The step of the reset under way began then (cycles, 0 = none is), and may take so long (ms).
    reset_at: AtomicU64,
    reset_own: AtomicU64,
    /// Its last step: the drive was asked who it is.
    asked: AtomicBool,
    /// The disk has to be reset before its next command.
    again: AtomicBool,
    /// Resets begun this boot.
    resets: AtomicU32,
}

/// AHCI ports by number, then the NVMe controller.
static HEALTH: [Health; 33] = [const { Health::new() }; 33];
pub const NVME: usize = 32;

pub fn health(i: usize) -> &'static Health {
    &HEALTH[i.min(NVME)]
}

/// DISKBOUND (SR10860): has a disk kept its caller for longer than the task that draws may wait? That task then does not
/// wait for what the caller holds either (`renderwedge::wait_unlocked`).
pub fn stuck() -> bool {
    HEALTH.iter().any(|h| {
        let t = h.out_since.load(Relaxed);
        t != 0 && crate::arch::now_cycles().wrapping_sub(t) >= cycles_ms(RENDER_CALL_MS)
    })
}

impl Health {
    const fn new() -> Self {
        Health {
            strikes: AtomicU32::new(0),
            missed_at: AtomicU64::new(0),
            out_since: AtomicU64::new(0),
            left: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            lost: AtomicU32::new(0),
            reset_at: AtomicU64::new(0),
            reset_own: AtomicU64::new(0),
            asked: AtomicBool::new(false),
            again: AtomicBool::new(false),
            resets: AtomicU32::new(0),
        }
    }
    /// A caller has the disk out for `bytes`: when it must be done.
    pub fn out(&self, bytes: usize) -> Until {
        self.out_since.store(crate::arch::now_cycles().max(1), Relaxed);
        let m = self.missed_at.load(Relaxed);
        let trouble = m != 0 && crate::arch::now_cycles().wrapping_sub(m) < cycles_ms(TROUBLE_MS);
        let call = match () {
            _ if on_render() => RENDER_CALL_MS,
            _ if trouble && bytes != 0 => TROUBLE_CALL_MS, // a flush keeps its time: a well drive may need it
            _ => CALL_MS,
        };
        let data = if on_render() { 0 } else { data_ms(bytes) };
        Until::after(call.min(save_left()) + data)
    }
    /// It comes back from the caller that had it out for `bytes`.
    pub fn done(&self, bytes: usize) {
        waited(self.out_since.load(Relaxed), fair_ms(bytes));
        self.back();
    }
    pub fn back(&self) {
        self.out_since.store(0, Relaxed);
    }
    /// The device answered, with success or with an error.
    pub fn answered(&self) {
        self.strikes.store(0, Relaxed);
    }
    pub fn missed(&self) {
        self.missed_at.store(crate::arch::now_cycles().max(1), Relaxed);
    }
    /// A reset failed. `true`: one too many, the disk is to be closed.
    pub fn strike(&self) -> bool {
        self.strikes.fetch_add(1, Relaxed) + 1 >= STRIKES
    }
    /// The call ends with the controller not quiet: its DMA buffer is still the device's.
    pub fn leave(&self) {
        self.left.store(true, Release);
    }
    pub fn is_left(&self) -> bool {
        self.left.load(Acquire)
    }
    pub fn quiet(&self) {
        self.left.store(false, Release);
    }
    /// A write is about to be sent.
    pub fn wrote(&self) {
        self.dirty.store(true, Release);
    }
    /// A flush answered Ok.
    pub fn flushed(&self) {
        self.dirty.store(false, Release);
    }
    /// Writes that no flush has covered may be gone: a reset, or a flush the device answered with an error (it may have dropped what
    /// it could not write, and say Ok to the next one).
    pub fn lose(&self) {
        if self.dirty.load(Acquire) {
            self.lost.fetch_add(1, AcqRel);
        }
    }
    /// A reset begins, and by the hardware's own word its first step may take `own` ms.
    pub fn reset(&self, own: u64) {
        self.lose();
        self.resets.fetch_add(1, Relaxed);
        self.asked.store(false, Release);
        self.again.store(false, Release);
        self.reset_step(own);
    }
    /// Its next step, with a time of its own.
    pub fn reset_step(&self, own: u64) {
        self.reset_own.store(own, Relaxed);
        self.reset_at.store(crate::arch::now_cycles().max(1), Release);
    }
    pub fn resetting(&self) -> bool {
        self.reset_at.load(Acquire) != 0
    }
    /// How long the step has taken, in ms.
    pub fn reset_age(&self) -> u64 {
        crate::arch::now_cycles().wrapping_sub(self.reset_at.load(Acquire)) / cycles_ms(1).max(1)
    }
    /// What is left of the step's own time, in ms.
    pub fn reset_left(&self) -> u64 {
        self.reset_own.load(Relaxed).saturating_sub(self.reset_age())
    }
    /// The disk is back, or this reset is given up and the next caller begins another.
    pub fn reset_over(&self) {
        self.reset_at.store(0, Release);
    }
    /// The drive is asked who it is, the last step.
    pub fn ask(&self, own: u64) {
        self.reset_step(own);
        self.asked.store(true, Release);
    }
    pub fn asked(&self) -> bool {
        self.asked.load(Acquire)
    }
    pub fn must_reset(&self) -> bool {
        self.resetting() || self.again.load(Acquire)
    }
    /// The disk restarted by itself: whatever comes next, it is reset and asked who it is first.
    pub fn restarted(&self) {
        self.again.store(true, Release);
        self.leave();
    }
    /// The task that had the disk out died with it: what it did to it last is not known.
    pub fn holder_died(&self) {
        if self.resetting() {
            self.reset_over();
            self.again.store(true, Release);
        }
        self.leave();
    }
    pub fn resets(&self) -> u32 {
        self.resets.load(Relaxed)
    }
    /// How often that happened this boot.
    pub fn lost(&self) -> u32 {
        self.lost.load(Acquire)
    }
    /// The fixtures only: the disk is as after its bring-up.
    pub fn forget(&self) {
        self.answered();
        self.reset_over();
        self.missed_at.store(0, Relaxed);
    }
}

/// Task id of the caller, never 0 (before the scheduler runs there is one context).
fn me() -> u64 {
    crate::arch::sched::current_id().filter(|&t| t != 0).unwrap_or(u64::MAX)
}

static FORCE_RENDER_TID: AtomicU64 = AtomicU64::new(0);

static PATIENT_TID: AtomicU64 = AtomicU64::new(0);

/// INSTALLWAIT: until this is dropped the calling task has a disk's full time, also when it is the one that draws. An install
/// typed in the shell runs on that task and holds the screen from its first write to its last whatever the disk does; the
/// drawing bound (100 ms, no recovery) only made one slow write among gigabytes the end of it.
#[must_use = "the full time ends when this is dropped"]
pub struct Patient(bool);

pub fn patient() -> Patient {
    Patient(PATIENT_TID.compare_exchange(0, me(), AcqRel, Relaxed).is_ok())
}

impl Drop for Patient {
    fn drop(&mut self) {
        if self.0 {
            PATIENT_TID.store(0, Release);
        }
    }
}

/// Does `tid` hold a disk's full time, so is it at an install?
pub fn is_patient(tid: u64) -> bool {
    tid != 0 && PATIENT_TID.load(Acquire) == tid
}

/// Is an install (or its dry run) at a disk now?
pub fn installing() -> bool {
    PATIENT_TID.load(Acquire) != 0
}

/// Is this the task that draws the screen? It never waits for a held disk: it is told Busy at once.
pub fn on_render() -> bool {
    if PATIENT_TID.load(Relaxed) == me() {
        return false;
    }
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

    /// Task `tid` never runs again. `true`: it had the record out.
    pub fn dead(&self, tid: u64) -> bool {
        let mut s = self.0.lock();
        let had = s.holder == tid;
        if had {
            s.holder = 0;
            s.stale = true;
        }
        had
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
    for o in OPS.iter() {
        let _ = o.tid.compare_exchange(tid, 0, AcqRel, Relaxed);
    }
    #[cfg(feature = "ahci")]
    crate::drivers::ahci::dongle::task_dead(tid);
    #[cfg(feature = "nvme")]
    crate::drivers::nvme::task_dead(tid);
    crate::drivers::sdhc::task_dead(tid);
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
    /// Hide that the device is ready until its reset is this old (ms).
    static RESET_SLOW: AtomicU64 = AtomicU64::new(0);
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

    static REFUSE: AtomicU32 = AtomicU32::new(0);
    static RESTART: AtomicU32 = AtomicU32::new(0);

    /// The drive restarted since the last command.
    pub fn restarts() -> bool {
        mine() && RESTART.load(Relaxed) != 0 && RESTART.fetch_sub(1, Relaxed) != 0
    }

    /// Run `f`; before its first command the drive seems to have restarted.
    #[cfg(feature = "witness")]
    pub fn restart<R>(f: impl FnOnce() -> R) -> R {
        RESTART.store(1, Relaxed);
        let r = arm(0, 0, 0, false, f);
        RESTART.store(0, Relaxed);
        r
    }

    /// The device answers this flush with an error.
    pub fn refuses() -> bool {
        mine() && REFUSE.load(Relaxed) != 0 && REFUSE.fetch_sub(1, Relaxed) != 0
    }

    /// Run `f`; its first flush is answered with an error.
    #[cfg(feature = "witness")]
    pub fn refuse<R>(f: impl FnOnce() -> R) -> R {
        REFUSE.store(1, Relaxed);
        let r = arm(0, 0, 0, false, f);
        REFUSE.store(0, Relaxed);
        r
    }

    /// May a reset of this age (ms) be seen to be ready?
    pub fn reset_ready(age: u64) -> bool {
        age >= RESET_SLOW.load(Relaxed) // whoever looks
    }

    /// Run `f`; its first command never completes, and the reset after it takes `ms`.
    #[cfg(feature = "witness")]
    pub fn slow_reset<R>(ms: u64, f: impl FnOnce() -> R) -> R {
        RESET_SLOW.store(ms, Relaxed);
        let r = arm(0, 1, 300, false, f);
        RESET_SLOW.store(0, Relaxed);
        r
    }

    /// What the armed task did, for a leg that has to say where its time went: `(what, lba, begun at, ms, counted for the save)`.
    #[cfg(feature = "witness")]
    static TRACE: crate::sync::Mutex<([(&str, u64, u64, u64, u64); 48], usize)> = crate::sync::Mutex::new(([("", 0, 0, 0, 0); 48], 0));

    /// The armed task did `what` since `t0` (TSC cycles).
    #[cfg(feature = "witness")]
    pub fn note(what: &'static str, lba: u64, t0: u64) {
        if !mine() {
            return;
        }
        let ms = super::ms_since(t0);
        let spent = super::op().map_or(0, |o| o.spent.load(Relaxed));
        crate::arch::without_interrupts(|| {
            let mut t = TRACE.lock();
            let n = t.1;
            if n < t.0.len() {
                t.0[n] = (what, lba, crate::arch::ms().saturating_sub(ms), ms, spent);
            }
            t.1 = n + 1;
        });
    }
    #[cfg(not(feature = "witness"))]
    pub fn note(_: &'static str, _: u64, _: u64) {}

    /// Say it, line by line, and forget it. Waits under 20 ms are left out.
    #[cfg(feature = "witness")]
    pub fn told(say: bool) {
        let (t, n) = crate::arch::without_interrupts(|| core::mem::replace(&mut *TRACE.lock(), ([("", 0, 0, 0, 0); 48], 0)));
        let first = t[0].2;
        for (what, lba, at, ms, spent) in t.into_iter().take(if say { n } else { 0 }).filter(|e| e.3 >= 20 || e.0 == "refused") {
            serial_println!("[diskcmd] at_ms={} {} lba={} ms={} counted={}", at.saturating_sub(first), what, lba, ms, spent);
        }
        if say && n > t.len() {
            serial_println!("[diskcmd] {} more", n - t.len());
        }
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

    /// [`miss`] with the real bounds.
    pub fn miss_long<R>(n: u32, f: impl FnOnce() -> R) -> R {
        arm(0, n, 0, false, f)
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
