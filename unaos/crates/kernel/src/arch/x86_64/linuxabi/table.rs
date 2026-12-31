// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! The table of Linux processes: a process's record, who is running, and what an ended one gives back. Moved whole out of `proc.rs`
//! (LEDGER SR10930) so that the host tests of `crates/linuxmem-host` compile this text itself. Lock order: `proc.rs`'s head note.

use super::{tab::{copied, copied_str, Place}, who::{Who, MOST}, AddrSpace, LinuxProc, CANON_MAX};
use crate::arch::sched::KillSwitch;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

const LIVE: i64 = -1;

pub struct ProcInfo {
    /// Who it is: no other process of the session has or had it.
    pub pid: u32,
    /// The same over all runs since boot, where pids begin at 1 again: its number among all processes ever made (SR11033).
    pub born: u64,
    /// The address of its top page table, which the scheduler and the tables beside this one go by while it lives. It says who somebody is
    /// only until [`freed`](Self::freed): then the frame is anybody's, the next child's as a rule (SR10932).
    pub pml4: u64,
    pub ppid: AtomicU32,
    pub pgid: AtomicU32,
    /// The session: the pid of the process that began it.
    pub sid: AtomicU32,
    /// It has called `execve`: its parent sets its group no more.
    execed: AtomicBool,
    /// SR11028, for the choice of who ends (`choice.rs`); `ppid` does not say it, for it changes when the parent ends. The NODE it is in, a
    /// program with its forks that run nothing else: the pid of the process that began it. Set at the fork, and anew at `execve`.
    pub unit: AtomicU32,
    /// The node that its node was started from; 0 = the first program has none.
    pub above: AtomicU32,
    /// Who forked it, or, when that one has ended, who forked that one; and whether it is the first of these.
    maker: AtomicU32,
    moved: AtomicBool,
    /// -1 = live; else the Linux wait status (exit code << 8, or the fatal signal number).
    pub state: AtomicI64,
    pub exit_tick: AtomicU64,
    pub killsig: AtomicU32,
    pub reaped: AtomicBool,
    /// Its parent has ended: it is under the first process, which did not start it and does not wait for it. Nobody does.
    pub orphan: AtomicBool,
    pub freed: AtomicBool,
    pub kill: Arc<KillSwitch>,
    /// The switch of every task it was given: its memory goes back when none of them is left, and not before.
    tasks: crate::sync::Mutex<Vec<Arc<KillSwitch>>>,
    /// `arch::ms` when it was asked to end, 0 = not. Set before anyone of it is asked, and never taken back: it gets no new task and no child.
    ending: AtomicU64,
    pub lp: Arc<crate::sync::Mutex<LinuxProc>>,
    /// LNXZEROPAGE (SR10336): `LinuxProc::principal`, which never changes, readable while a syscall holds `lp` for the disk.
    pub owner: String,
    /// LNXZEROPAGE (SR10336): `arch::ms` of the first busy disk answer in the syscall that holds `lp` now, 0 = none: all its
    /// waits for the disk share one bound (`diskwait::Wait`). Set back at the start and end of each pass (`dispatch`).
    pub wait_t0: AtomicU64,
    /// The program file it runs, readable without its lock.
    pub name: crate::sync::Mutex<super::memcard::Name>,
    /// A sweep is at it ([`alone`](Self::alone)).
    swept: crate::sync::Mutex<()>,
    /// What it is charged with.
    pub books: Arc<super::space::Books>,
    /// SR10809: `arch::ms` when it was ended because the machine's memory was full, 0 = not ([`super::oom`]).
    pub oom: AtomicU64,
    /// SR10522: the call its task is in; a threaded process keeps one per thread (`Thr::call`).
    pub call: InCall,
    /// The program it is about to run, from when nothing of `execve` can be refused any more (SR11045).
    next: crate::sync::Mutex<Option<Box<super::replace::New>>>,
    pub(super) loans: super::loan::Loans,
}

/// SR10522: the kernel call a task is in, for the line that names what a session's end hangs on.
pub struct InCall {
    /// The number + 1; 0 = in none.
    nr: AtomicU64,
    since: AtomicU64,
    task: AtomicU64,
}

/// [`InCall`]'s number for a page fault that waits for the disk.
pub const PAGE_FAULT: u64 = u64::MAX - 1;

impl InCall {
    pub const fn new() -> InCall {
        InCall { nr: AtomicU64::new(0), since: AtomicU64::new(0), task: AtomicU64::new(0) }
    }
    pub fn enter(&self, nr: u64) {
        self.since.store(crate::arch::ms(), Ordering::Relaxed);
        self.task.store(crate::arch::sched::current_id().unwrap_or(0), Ordering::Relaxed);
        self.nr.store(nr + 1, Ordering::Release);
    }
    pub fn leave(&self) {
        self.nr.store(0, Ordering::Release);
    }
    #[cfg(feature = "witness")]
    pub fn is(&self, nr: u64) -> bool {
        self.nr.load(Ordering::Acquire) == nr + 1
    }
    /// ` task=linuxabi tid=<n> call=<nr> <name> in_ms=<n>`; nothing when it is in no call.
    pub fn say(&self, out: &mut String) {
        let nr = self.nr.load(Ordering::Acquire);
        if nr == 0 {
            return;
        }
        let name = if nr - 1 == PAGE_FAULT { "page-fault" } else { super::sys_name(nr - 1) };
        let ms = crate::arch::ms().saturating_sub(self.since.load(Ordering::Relaxed));
        out.push_str(&alloc::format!(" task={} tid={} call={} {} in_ms={}", super::TASK_NAME, self.task.load(Ordering::Relaxed), (nr - 1) as i64, name, ms));
    }
}

impl ProcInfo {
    pub fn is_live(&self) -> bool {
        self.state.load(Ordering::Acquire) == LIVE
    }
    /// Record the final status once (first writer wins). However it ended, its children pass on.
    pub fn finish(&self, status: i64) {
        if self.state.compare_exchange(LIVE, status, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            self.exit_tick.store(crate::arch::ticks(), Ordering::Release);
            orphans(self);
        }
    }
}

/// ENDING IS A STATE (SR10970). A run or a process is marked before anybody of it is asked to end. A task or a child that is just being
/// made asks for the mark in the one step that makes it part of the process ([`ProcInfo::admit`]) or of the run ([`register`]): it is
/// in the list that the ender goes through, or it is not made. So no one is missed, and memory waits for the last task to have left.
impl ProcInfo {
    fn with_tasks<R>(&self, f: impl FnOnce(&mut Vec<Arc<KillSwitch>>) -> R) -> R {
        x86_64::instructions::interrupts::without_interrupts(|| f(&mut self.tasks.lock()))
    }

    pub fn is_ending(&self) -> bool {
        self.ended_at() != 0
    }

    /// `arch::ms` when it was asked to end; 0 = it was not.
    pub fn ended_at(&self) -> u64 {
        self.ending.load(Ordering::Acquire)
    }

    /// Write to its memory, from another process's call. That one may have waited before: this one has ended, it may be, and its tables are
    /// gone.
    pub fn store(&self, va: u64, b: &[u8]) {
        let mut lp = super::fd::lk(&self.lp);
        if self.is_live() && !self.freed.load(Ordering::Acquire) {
            super::loan::with(self, &mut lp, |p| p.asp.copy_out(va, b, false));
        }
    }

    /// The program it is about to run.
    pub(super) fn next<R>(&self, f: impl FnOnce(&mut Option<Box<super::replace::New>>) -> R) -> R {
        x86_64::instructions::interrupts::without_interrupts(|| f(&mut self.next.lock()))
    }

    /// No task of it is left on any core, nor will be.
    pub fn gone(&self) -> bool {
        self.with_tasks(|t| t.iter().all(|k| k.is_gone()))
    }

    /// One more task, which the caller starts next. `false`: the process ends, or there is no memory for the record; it is not started.
    pub fn admit(&self, kill: &Arc<KillSwitch>) -> bool {
        let left = left_tasks();
        with_table(|t| place_for_one_more(left, t)) && self.with_tasks(|t| {
            if self.is_ending() {
                return false;
            }
            t.retain(|k| !k.is_gone() || Arc::ptr_eq(k, &self.kill));
            t.try_reserve(1).is_ok() && { t.push(kill.clone()); true }
        })
    }

    /// Its tasks that are still there.
    fn running(&self) -> usize {
        self.with_tasks(|t| t.iter().filter(|k| !k.is_gone()).count())
    }

    pub fn made_by(&self, m: &ProcInfo) -> bool {
        self.maker.load(Ordering::Acquire) == m.pid
    }

    /// The process is ending from `now` on; its tasks are asked by [`end`](Self::end). `false` = it was already.
    pub fn mark(&self, now: u64) -> bool {
        self.with_tasks(|_| !self.is_ending() && { self.ending.store(now, Ordering::Release); true })
    }

    /// The process ends: every task of it but `but`, which leaves by itself. Nothing here asks the heap (SR10933).
    pub fn end(&self, but: Option<&Arc<KillSwitch>>) {
        self.mark(crate::arch::ms().max(1));
        let mut k = 0;
        // The list does not change any more. The switch is thrown without its lock: that takes the scheduler's.
        while let Some(t) = self.with_tasks(|t| t.get(k).cloned()) {
            if !t.is_gone() && but.is_none_or(|b| !Arc::ptr_eq(b, &t)) {
                t.request();
            }
            k += 1;
        }
    }
}

impl ProcInfo {
    /// `f`, when no other sweep is at it; `f` looks whether its memory has gone back already. The loop of the `linux` verb sweeps in a task of the
    /// kernel, which the timer interrupts anywhere, and a call's sweep may run then: both had looked, and both gave back, the second what was the next
    /// program's by then. And one that finds the record's lock taken in here knows that no sweep has it (SR11137).
    ///
    /// Who sweeps comes to the end of it, for its task is kept. One that cannot be kept does not sweep, and the next one does: what is half given back
    /// is lost, and with interrupts masked it would be seconds (SR11151). One that dies in the kernel all the same, of an overflown stack, had this as a
    /// lock, and that is taken back with its others (`sync::release_task`).
    pub fn alone<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        let _kept = crate::fs::diskwait::kept();
        if !crate::arch::sched::current_id().is_none_or(crate::drivers::block::park_keeps) {
            return None;
        }
        let _one = self.swept.try_lock()?;
        Some(f())
    }

    /// Its memory goes back, and first everything that is found by the address of its top page table: that address is the next
    /// process's from the moment the frame is free (SR10932). The caller holds its lock, has written its mapped files home, and knows
    /// that no task of it is left.
    pub fn give_back(&self, lp: &mut LinuxProc) {
        lp.fds = Vec::new();
        lp.exe_obj = None;
        drop(self.next(|n| n.take()));
        self.give_loan_back();
        self.freed.store(true, Ordering::Release);
        self.forget_address();
        // Its own frames, from the books: others may take and give while this rests.
        let back = (super::holders::comes_back(Who::one(self.books.number as usize)).0 + self.books.tables.load(Ordering::Acquire) as u64) * super::PAGE;
        lp.asp.free_frames();
        if self.oom.load(Ordering::Acquire) != 0 {
            super::memcard::came_back(self, back);
            super::oom::gave_back();
        }
    }

    /// Take its address out of every table that has it for a key: the registers a new task starts with, FS_BASE, the FP state, threads,
    /// futex waiters, signal stacks, the loader.
    pub fn forget_address(&self) {
        super::forget_address(self.pml4);
        super::thread::release_all(self);
    }
}

/// The most ended children one program has not waited for.
pub const DEAD_MOST: usize = 4096;

struct Table {
    /// The run is over: no process joins it.
    over: bool,
    /// The live ([`super::proc::MAX_PROCS`]), and those that ended some milliseconds ago and still have their memory: [`MOST`] together. In the order
    /// in which they were made.
    procs: Procs,
    /// The same by the address of the top page table: every call and every fault asks who runs.
    tops: super::tab::Tab<u64, Arc<ProcInfo>>,
    dead: Vec<Dead>,
}

impl Table {
    const EMPTY: Table = Table { over: false, procs: Procs(None), tops: super::tab::Tab::new(), dead: Vec::new() };
}

/// What is left of a process that has given its memory back, until its parent waits for it (SR10933).
struct Dead {
    pid: u32,
    ppid: u32,
    pgid: u32,
    sid: u32,
    execed: bool,
    status: i32,
}

static TABLE: crate::sync::Mutex<Table> = crate::sync::Mutex::new(Table::EMPTY);
static NEXT_PID: AtomicU32 = AtomicU32::new(1);
static BORN: AtomicU64 = AtomicU64::new(1);
pub static FORKS: AtomicU64 = AtomicU64::new(0);
pub static CHILD_EXIT_OK: AtomicU64 = AtomicU64::new(0);
pub static ROOT_PID: AtomicU32 = AtomicU32::new(0);

fn table<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut TABLE.lock()))
}

fn with_table<R>(f: impl FnOnce(&Procs) -> R) -> R {
    table(|t| f(&t.procs))
}

/// The records of a moment. It costs one count, however many there are, and nothing is asked of the heap: it is asked for at each turn of a call that
/// waits, and in a page fault, when the heap may have nothing (SR10933). It is the table's own list, which is not changed any more once somebody
/// has it: who joins and who goes makes a new one (SR11121).
#[derive(Clone)]
pub struct Procs(Option<Arc<Vec<Arc<ProcInfo>>>>);

impl core::ops::Deref for Procs {
    type Target = [Arc<ProcInfo>];
    fn deref(&self) -> &[Arc<ProcInfo>] {
        self.0.as_ref().map_or(&[], |v| v.as_slice())
    }
}

impl Procs {
    /// Numbers are given out in the order of the table, as a rule.
    pub fn by_pid(&self, pid: u32) -> Option<&Arc<ProcInfo>> {
        by_pid(self, pid)
    }

    /// `false`: the heap has nothing, and the list is as it was.
    fn change(&mut self, more: usize, f: impl FnOnce(&mut Vec<Arc<ProcInfo>>, &[Arc<ProcInfo>])) -> bool {
        let mut v = Vec::new();
        if v.try_reserve_exact(self.len() + more).is_err() {
            return false;
        }
        let Ok(mut a) = Arc::try_new(v) else { return false };
        // Nothing is asked of the heap any more: what `f` does beside the list is done once.
        Arc::get_mut(&mut a).is_some_and(|v| { f(v, self); true }) && { self.0 = Some(a); true }
    }

    fn same(&self, o: &Procs) -> bool {
        core::ptr::eq(&**self, &**o)
    }
}

fn by_pid(v: &[Arc<ProcInfo>], pid: u32) -> Option<&Arc<ProcInfo>> {
    match v.binary_search_by_key(&pid, |i| i.pid) {
        Ok(k) => v.get(k),
        Err(_) => v.iter().find(|i| i.pid == pid),
    }
}

/// The records one by one, each counted.
pub struct Each(Procs, usize);

impl Iterator for Each {
    type Item = Arc<ProcInfo>;
    fn next(&mut self) -> Option<Arc<ProcInfo>> {
        self.1 += 1;
        self.0.get(self.1 - 1).cloned()
    }
}

impl IntoIterator for Procs {
    type Item = Arc<ProcInfo>;
    type IntoIter = Each;
    fn into_iter(self) -> Each {
        Each(self, 0)
    }
}

/// Every process that is alive or still has its memory.
pub fn snapshot() -> Procs {
    with_table(|t| t.clone())
}

/// Has `me` left as many ended children alone as it may? Then it makes no more (SR10972).
pub fn waits_for_none(me: &ProcInfo) -> bool {
    table(|t| t.dead.iter().filter(|d| d.ppid == me.pid).count() >= DEAD_MOST)
}

pub fn live_count() -> usize {
    with_table(|t| t.iter().filter(|i| i.is_live()).count())
}

/// May a process be made now? `Some(0)`: yes. `Some(errno)`: no. `None`: when one that has ended has given its memory back; ask again.
pub fn room_for_one() -> Option<i64> {
    table(|t| match t.procs.iter().filter(|i| i.is_live()).count() {
        n if n >= super::proc::MAX_PROCS => Some(11), // EAGAIN
        _ if t.procs.len() >= MOST => None,
        _ => Some(0),
    })
}

/// The children of `me` that `wait4`'s `sel` names: is there any, and one that has ended, with its status.
pub fn child(me: &ProcInfo, sel: i64) -> (bool, Option<(u32, i64)>) {
    let mine = me.pgid.load(Ordering::Acquire);
    let named = |pid: u32, ppid: u32, pgid: u32| {
        ppid == me.pid && pid != me.pid
            && match sel {
                -1 => true,
                0 => pgid == mine,
                s if s > 0 => pid as i64 == s,
                s => pgid as i64 == -s,
            }
    };
    table(|t| {
        let live = t.procs.iter().filter(|c| !c.reaped.load(Ordering::Acquire) && !c.orphan.load(Ordering::Acquire) && named(c.pid, c.ppid.load(Ordering::Acquire), c.pgid.load(Ordering::Acquire)));
        let all = t.dead.iter().filter(|d| named(d.pid, d.ppid, d.pgid)).map(|d| (d.pid, d.status as i64)).chain(live.map(|c| (c.pid, c.state.load(Ordering::Acquire))));
        let (mut any, mut z) = (false, None);
        for c in all {
            any = true;
            if c.1 != LIVE {
                z = Some(c);
                break;
            }
        }
        (any, z)
    })
}

/// The ended process `pid` was waited for.
pub fn reap(pid: u32) {
    table(|t| {
        t.dead.retain(|d| d.pid != pid);
        t.procs.iter().filter(|i| i.pid == pid).for_each(|i| i.reaped.store(true, Ordering::Release));
    })
}

/// `setpgid`: a program may put itself, or a child of its own that has not called `execve`, into the group of its own number or into one that is
/// there, all in one session (SR11037). Else a program could put others into one group, and they would end for it (`choice.rs`).
pub fn setpgid(me: &ProcInfo, pid: u64, pgid: u64) -> i64 {
    const EPERM: i64 = 1;
    const ESRCH: i64 = 3;
    const EACCES: i64 = 13;
    const EINVAL: i64 = 22;
    let (pid, pgid) = (pid as i32, pgid as i32);
    if pid < 0 || pgid < 0 {
        return -EINVAL;
    }
    let who = if pid == 0 { me.pid } else { pid as u32 };
    let g = if pgid == 0 { who } else { pgid as u32 };
    let (mine, load) = (me.sid.load(Ordering::Acquire), |a: &AtomicU32| a.load(Ordering::Acquire));
    table(|t| {
        // One that has ended keeps its group there until it is waited for, as the first of a pipe may have.
        let there = g == who
            || t.procs.iter().any(|i| !i.reaped.load(Ordering::Acquire) && load(&i.pgid) == g && load(&i.sid) == mine)
            || t.dead.iter().any(|d| d.pgid == g && d.sid == mine);
        if let Some(d) = t.dead.iter_mut().find(|d| d.pid == who && d.ppid == me.pid) {
            // A shell names its child's group from both sides, and the child may be the faster.
            // The answers are those it would get if it lived (SR11049).
            if d.sid != mine {
                return -EPERM;
            }
            if d.execed {
                return -EACCES;
            }
            if !there {
                return -EPERM;
            }
            d.pgid = g;
            return 0;
        }
        let Some(i) = t.procs.iter().find(|i| i.pid == who && !i.reaped.load(Ordering::Acquire)) else { return -ESRCH };
        if who != me.pid && (load(&i.ppid) != me.pid || i.orphan.load(Ordering::Acquire)) {
            return -ESRCH;
        }
        if load(&i.sid) != mine || load(&i.sid) == who {
            return -EPERM;
        }
        if who != me.pid && i.execed.load(Ordering::Acquire) {
            return -EACCES;
        }
        if !there {
            return -EPERM;
        }
        i.pgid.store(g, Ordering::Release);
        0
    })
}

/// `setsid`: a session and a group of its own, for one that heads no group.
pub fn setsid(me: &ProcInfo) -> i64 {
    table(|t| {
        if t.procs.iter().any(|i| !i.reaped.load(Ordering::Acquire) && i.pgid.load(Ordering::Acquire) == me.pid) || t.dead.iter().any(|d| d.pgid == me.pid) {
            return -1; // EPERM
        }
        me.sid.store(me.pid, Ordering::Release);
        me.pgid.store(me.pid, Ordering::Release);
        me.pid as i64
    })
}

pub fn getsid(me: &ProcInfo, pid: u64) -> i64 {
    match if pid as u32 == 0 { me.pid } else { pid as u32 } {
        p if p == me.pid => me.sid.load(Ordering::Acquire) as i64,
        p => match find(p) {
            Some(i) => i.sid.load(Ordering::Acquire) as i64,
            None => table(|t| t.dead.iter().find(|d| d.pid == p).map_or(-3, |d| d.sid as i64)), // ESRCH
        },
    }
}

/// The process group of the ended process `pid`.
pub fn dead_group(pid: u32) -> Option<u32> {
    table(|t| t.dead.iter().find(|d| d.pid == pid).map(|d| d.pgid))
}

/// `me` has ended: its children are under the first process now, and no one is left to wait for any of them: ended, they leave nothing.
/// Numbers begin again with each run: one that a disk held until the next has begun is not of its table, and touches nobody there.
fn orphans(i: &ProcInfo) {
    let me = i.pid;
    table(|t| {
        if !t.procs.iter().any(|p| core::ptr::eq(&**p, i)) {
            return;
        }
        t.dead.retain(|d| d.ppid != me);
        // Its forks are its maker's now; and when it was the last of its node, what hangs under that hangs one higher (SR11028).
        let (maker, unit, above) = (i.maker.load(Ordering::Acquire), i.unit.load(Ordering::Acquire), i.above.load(Ordering::Acquire));
        t.procs.iter().filter(|c| c.maker.load(Ordering::Acquire) == me).for_each(|c| {
            c.maker.store(maker, Ordering::Release);
            c.moved.store(true, Ordering::Release);
        });
        emptied(&t.procs, unit, above);
        t.procs.iter().filter(|c| c.ppid.load(Ordering::Acquire) == me && c.pid != me).for_each(|c| {
            c.ppid.store(1, Ordering::Release);
            c.orphan.store(true, Ordering::Release);
        });
    })
}

pub fn cur_info() -> Option<Arc<ProcInfo>> {
    let cr3 = crate::arch::sched::current_user_cr3()?;
    if cr3 == 0 {
        return None;
    }
    table(|t| t.tops.get(cr3).filter(|i| !i.freed.load(Ordering::Acquire)).cloned())
}

pub fn find(pid: u32) -> Option<Arc<ProcInfo>> {
    with_table(|t| t.by_pid(pid).filter(|i| !i.reaped.load(Ordering::Acquire)).cloned())
}

pub fn new_pid() -> u32 {
    NEXT_PID.fetch_add(1, Ordering::AcqRel)
}

pub fn reset_session() {
    NEXT_PID.store(1, Ordering::Release);
    FORKS.store(0, Ordering::Release);
    CHILD_EXIT_OK.store(0, Ordering::Release);
    table(|t| *t = Table::EMPTY);
    if !left_in_call() {
        super::sys3::flock_reset(); // F75 (SR10530): no Linux process is left, so no lock has an owner
    }
    super::vm::told_reset(); // LNXZEROPAGE (SR10336)
    super::oom::forget();
    super::names::forget();
    super::thread::reset(); // SELFBUILD2
    super::signal::reset();
}

/// SR10515: killed processes that were still there when their run or their Log Out stopped waiting, with their threads. Kept
/// apart from the table, which the next run clears.
static LEFT: crate::sync::Mutex<Vec<Left>> = crate::sync::Mutex::new(Vec::new());

/// A process that is left, its threads, and `arch::ms` when it was asked to end; and when its memory first could not go back, 0 = not yet;
/// `u64::MAX` = the bound has passed.
struct Left(Arc<ProcInfo>, super::thread::Tasks, u64, u64);

/// `f` with the list of those that are left.
fn left<R>(f: impl FnOnce(&mut Vec<Left>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = LEFT.lock();
        let r = f(&mut l);
        LEFT_N.store(l.len() as u32, Ordering::Release);
        r
    })
}

/// There is room in the list for `n` more: seen to when a process joins the table, for [`left_add`] is no place to be refused (SR11157).
fn left_room(n: usize) -> bool {
    left(|l| l.try_reserve(n).is_ok())
}

pub fn left_add(i: &Arc<ProcInfo>, asked: u64) {
    let tasks = super::thread::tasks_of(i);
    left(|l| {
        if !l.iter().any(|e| Arc::ptr_eq(&e.0, i)) {
            l.push(Left(i.clone(), tasks, asked, 0));
        }
    });
}

/// How many are in [`LEFT`].
static LEFT_N: AtomicU32 = AtomicU32::new(0);

pub fn left_any() -> bool {
    LEFT_N.load(Ordering::Acquire) != 0
}

/// Is `i` such a process?
pub fn is_left(i: &Arc<ProcInfo>) -> bool {
    left_any() && x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().any(|e| Arc::ptr_eq(&e.0, i)))
}

/// Tasks of theirs that are still there.
fn left_tasks() -> usize {
    if !left_any() {
        return 0;
    }
    x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().map(|e| e.0.running()).sum())
}

/// Is there a slot for each Linux task at once in the table of who waits (`drivers/parktab.rs`), and for one more? Whoever waits there with a
/// process's lock held is not ended for it (SR11152). `left` = [`left_tasks`]. So many more may be counted but not in their lists yet, one a core:
/// the caller lists its own before it lets go of the core.
fn place_for_one_more(left: usize, procs: &[Arc<ProcInfo>]) -> bool {
    const ON_THE_WAY: usize = 8;
    crate::drivers::parktab::promise(left + procs.iter().map(|p| p.running()).sum::<usize>() + 1 + ON_THE_WAY)
}

/// Is every task of it gone?
fn left_gone(e: &Left) -> bool {
    e.0.gone()
}

/// Is a task of any of them still there? Not so for one that is listed only until its files can be closed (F78).
pub fn left_in_call() -> bool {
    left_any() && x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().any(|e| !left_gone(e)))
}

/// Takes back what those that are gone still held. `true`: there was something.
///
/// F78 (SR10533): one whose lock is taken just then stays listed, and the next pass asks again.
/// F75 (SR10530): a killed task's kernel stack goes with the references that are on it, so the process is never dropped by itself:
/// its open files, their locks and its mapped files are let go here.
///
/// One whose run is over is freed by nobody else, so this is its [`gc`]: its changed mapped pages go home first, and while the disk is busy it
/// stays, up to the bound every wait for the disk has. What is lost then is told. And it is listed until its memory has gone back, by whomever
/// (SR11157).
pub fn left_settle() -> bool {
    let (mut k, mut any) = (0, false);
    while let Some(i) = left(|l| l.get(k).map(|e| e.0.clone())) {
        k += 1;
        if !i.may_be_freed() {
            continue;
        }
        let lost = i.alone(|| {
            if i.freed.load(Ordering::Acquire) {
                return None;
            }
            let Some(mut lp) = i.lp.try_lock() else {
                // All its tasks are gone and no sweep has it. Whoever else looks into it soon lets go: after the bound it was a task of its own, ended
                // with the lock. What that lock guards nobody can reach any more: the memory stays, and the person is told what else that costs.
                if left_since(&i) == Since::Over {
                    serial_println!("[linuxabi] pid={} ended holding its own lock: its memory is not given back", i.pid);
                    return i.books.changes.load(Ordering::Relaxed).then(|| super::vm::Home::out_of_reach(&super::memcard::name(&i)));
                }
                return None;
            };
            any |= !lp.fds.is_empty();
            lp.fds.clear();
            if with_table(|t| t.iter().any(|e| Arc::ptr_eq(e, &i))) {
                return None; // while its run still stands, that writes its mapped files home and frees it
            }
            let home = lp.asp.writeback(0, CANON_MAX, None);
            if home.is_busy() {
                match left_since(&i) {
                    Since::Now => {
                        serial_println!("[linuxabi] pid={} has ended, the disk is busy: its mapped files are not written yet, and it keeps its memory", i.pid);
                        return None;
                    }
                    Since::Some => return None,
                    Since::Over | Since::Long => {}
                }
            }
            i.give_back(&mut lp);
            any = true;
            Some(home)
        });
        if let Some(home) = lost.flatten() {
            home.tell(&i.owner);
        }
    }
    left(|l| l.retain(|e| !e.0.freed.load(Ordering::Acquire)));
    any
}

/// How long one that is left has not been able to give its memory back.
#[derive(PartialEq)]
enum Since {
    Now,
    /// Less than the bound every wait for the disk has.
    Some,
    /// The bound has just passed; and it has before.
    Over,
    Long,
}

fn left_since(i: &Arc<ProcInfo>) -> Since {
    let now = crate::arch::ms().max(1);
    left(|l| {
        let Some(e) = l.iter_mut().find(|e| Arc::ptr_eq(&e.0, i)) else { return Since::Long };
        match e.3 {
            0 => { e.3 = now; Since::Now }
            u64::MAX => Since::Long,
            t if now < t + crate::fs::diskwait::BOUND_MS => Since::Some,
            _ => { e.3 = u64::MAX; Since::Over }
        }
    })
}

/// SR10522: the one line that names what is still there, and the call each task hangs in.
pub fn left_say() {
    let mut out = String::new();
    let left: Vec<_> = x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().map(|Left(i, t, a, _)| (i.clone(), t.clone(), *a)).collect());
    for (i, t, asked) in left.iter() {
        out.push_str(&alloc::format!(" | pid={} asked_ms={}", i.pid, crate::arch::ms().saturating_sub(*asked)));
        let n = out.len();
        i.call.say(&mut out);
        t.say(&mut out);
        if out.len() == n {
            out.push_str(" call=none");
        }
    }
    serial_println!("[linuxabi] killed at Log Out, a call still finishing:{}", out);
}

/// `i`, a child of `parent` or the first of a run, joins the table; the caller starts its task next. `false`: the run, the parent or the
/// thread that asks ends, or the table has no room: nothing is started, and the caller gives back what it made.
pub fn register(i: &Arc<ProcInfo>, parent: Option<&ProcInfo>) -> bool {
    let left = left_tasks();
    table(|t| {
        let may = !t.over && parent.is_none_or(|p| !p.is_ending() && p.is_live() && !crate::arch::sched::current_kill_armed()) && t.procs.len() < MOST && t.procs.iter().filter(|i| i.is_live()).count() < super::proc::MAX_PROCS;
        may && place_for_one_more(left, &t.procs) && t.tops.room() && left_room(t.procs.len() + 1) && t.procs.change(1, |v, old| { v.extend_from_slice(old); v.push(i.clone()) }) && {
            if let Some(p) = parent {
                i.unit.store(p.unit.load(Ordering::Acquire), Ordering::Release);
                i.above.store(p.above.load(Ordering::Acquire), Ordering::Release);
                i.maker.store(p.pid, Ordering::Release);
                i.sid.store(p.sid.load(Ordering::Acquire), Ordering::Release);
            }
            let _ = t.tops.put(i.pml4, i.clone()); // there is room
            super::holders::made(i.books.number);
            true
        }
    })
}

/// Everyone of `all` whose bit is in `part` is marked, and whom they have forked since `all` was taken, all in one hold of the table's lock.
/// That is the lock under which a fork joins the table and is refused when its maker ends ([`register`]): it is there and is found here, or
/// it is not made (SR11038). And whoever runs in the memory of one of them: else that would not come back (SR11048).
pub fn mark_all(all: &Procs, part: Who, marked: impl Fn(&ProcInfo) -> bool, mark: impl Fn(&Arc<ProcInfo>)) {
    table(|t| {
        part.iter().filter_map(|k| all.get(k)).for_each(&mark);
        // The list is the same as a rule: nobody has come or gone.
        let known = |i: &Arc<ProcInfo>| t.procs.same(all) || all.iter().any(|a| Arc::ptr_eq(a, i));
        let new = |i: &Arc<ProcInfo>| {
            !i.is_ending() && (i.lender().is_some_and(|o| marked(&o)) || !known(i) && t.procs.iter().any(|m| marked(m) && i.made_by(m)))
        };
        // Until a pass finds nobody more: a maker is before its child, so the first finds them all.
        while t.procs.iter().filter(|i| new(i) && { mark(i); true }).count() != 0 {}
    })
}

/// `i` runs a program of its own from now on (`execve`): it begins a node, and so does the fork it came from, if that had none (SR11028).
pub fn starts(i: &ProcInfo) {
    i.execed.store(true, Ordering::Release);
    table(|t| {
        begin_node(&t.procs, i);
        let maker = i.maker.load(Ordering::Acquire);
        // When its maker has ended it hangs under the node it was in, and that is so already.
        if !i.moved.load(Ordering::Acquire) && let Some(m) = t.procs.by_pid(maker) {
            begin_node(&t.procs, m);
            let above = m.unit.load(Ordering::Acquire);
            t.procs.iter().filter(|p| p.unit.load(Ordering::Acquire) == i.pid).for_each(|p| p.above.store(above, Ordering::Release));
        }
    })
}

/// `p`, a fork in another's node, begins one that hangs under that. Its own forks come with it, and what they have started.
fn begin_node(procs: &[Arc<ProcInfo>], p: &ProcInfo) {
    let old = p.unit.load(Ordering::Acquire);
    if old == p.pid {
        return;
    }
    let over = p.above.load(Ordering::Acquire);
    p.unit.store(p.pid, Ordering::Release);
    p.above.store(old, Ordering::Release);
    // A fork is after its maker in the table: one pass finds them all.
    for c in procs.iter().filter(|c| c.unit.load(Ordering::Acquire) == old || c.above.load(Ordering::Acquire) == old) {
        let maker = c.maker.load(Ordering::Acquire);
        let with = maker == p.pid || by_pid(procs, maker).is_some_and(|m| m.unit.load(Ordering::Acquire) == p.pid);
        if with && c.pid != p.pid && c.unit.load(Ordering::Acquire) == old {
            c.unit.store(p.pid, Ordering::Release);
            c.above.store(old, Ordering::Release);
        } else if with && c.unit.load(Ordering::Acquire) != p.pid && c.above.load(Ordering::Acquire) == old {
            let its = c.unit.load(Ordering::Acquire);
            procs.iter().filter(|x| x.unit.load(Ordering::Acquire) == its).for_each(|x| x.above.store(p.pid, Ordering::Release));
        }
    }
    emptied(procs, old, over);
}

/// When nobody lives in the node `unit` any more, what hangs under it hangs under `above`, which it hung under itself.
fn emptied(procs: &[Arc<ProcInfo>], unit: u32, above: u32) {
    if !procs.iter().any(|c| c.is_live() && c.unit.load(Ordering::Acquire) == unit) {
        procs.iter().filter(|c| c.above.load(Ordering::Acquire) == unit).for_each(|c| c.above.store(above, Ordering::Release));
    }
}

/// The run is over: no process joins it from now on, and every one there is ends.
pub fn end_run() {
    table(|t| t.over = true);
    snapshot().iter().for_each(|i| i.end(None));
    super::oom::forget();
}

/// The record of a program that is to be, with `asp` for its memory. `Err`: the heap has nothing, and the space comes back to the caller, who has to
/// give its frames back: nothing does that by itself (SR11150).
pub fn make_info(
    pid: u32,
    ppid: u32,
    pgid: u32,
    asp: AddrSpace,
    kill: Arc<KillSwitch>,
    lp_fill: impl FnOnce(AddrSpace) -> LinuxProc,
) -> Result<Arc<ProcInfo>, AddrSpace> {
    let pml4 = asp.pml4;
    let books = asp.books.clone();
    let lp = lp_fill(asp);
    let (Some(whole), Some(own), Some(owner), Some(tasks)) = (Place::take(), Place::take(), copied_str(&lp.principal), copied(&[kill.clone()])) else {
        return Err(lp.asp);
    };
    let name = super::memcard::Name::of(&lp.exe);
    let lp = crate::sync::Mutex::new(lp);
    lp.called(&"one program's own");
    Ok(whole.fill(ProcInfo {
        pid,
        born: BORN.fetch_add(1, Ordering::Relaxed),
        pml4,
        ppid: AtomicU32::new(ppid),
        pgid: AtomicU32::new(pgid),
        sid: AtomicU32::new(pid),
        execed: AtomicBool::new(false),
        unit: AtomicU32::new(pid),
        above: AtomicU32::new(0),
        maker: AtomicU32::new(0),
        moved: AtomicBool::new(false),
        state: AtomicI64::new(LIVE),
        exit_tick: AtomicU64::new(0),
        killsig: AtomicU32::new(0),
        reaped: AtomicBool::new(false),
        orphan: AtomicBool::new(false),
        freed: AtomicBool::new(false),
        swept: crate::sync::Mutex::new(()),
        tasks: crate::sync::Mutex::new(tasks),
        ending: AtomicU64::new(0),
        kill,
        owner,
        wait_t0: AtomicU64::new(0),
        call: InCall::new(),
        next: crate::sync::Mutex::new(None),
        loans: super::loan::Loans::new(),
        name: crate::sync::Mutex::new(name),
        books,
        oom: AtomicU64::new(0),
        lp: own.fill(lp),
    }))
}

/// [`gc`] for a call that waits, at each of its turns: it looks at every program, some 35 us at a thousand of them, and a thousand may wait. So
/// all of them together sweep once in a millisecond (SR11121).
pub fn gc_in_turn() {
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let ms = crate::arch::ms();
    if LAST.swap(ms, Ordering::AcqRel) != ms {
        gc();
    }
}

/// Sweep: a task the scheduler reaped (kill) becomes a zombie; a zombie whose last task has left has its
/// address space and descriptors released. Called from every dispatch retry and from the verb loop.
pub fn gc() {
    super::thread::give_back_ended();
    let now = crate::arch::ticks();
    let mut lost: Option<(alloc::string::String, super::vm::Home)> = None; // a run's processes are one person's
    let all = snapshot();
    // The last made first: a loan comes back before its lender is asked (SR11048).
    for i in all.iter().rev() {
        if i.is_live() && i.gone() {
            let sig = i.killsig.load(Ordering::Acquire);
            i.finish(if sig == 0 { 9 } else { sig as i64 });
        }
        if !i.is_live() && !i.freed.load(Ordering::Acquire) && i.may_be_freed() {
            i.alone(|| {
                if i.freed.load(Ordering::Acquire) {
                    return;
                }
                if let Some(mut lp) = i.lp.try_lock() {
                    lp.fds.clear(); // pipe EOF for the peers
                    lp.exe_obj = None;
                    // LNXZEROPAGE (SR10336): its changed mapped pages go home first. Asked once a pass (this runs in another
                    // program's syscall, or the verb's loop); a busy disk keeps the zombie's pages for the next pass, up to the
                    // bound every wait for the disk has.
                    match lp.asp.writeback(0, CANON_MAX, None) {
                        h if h.is_busy() && now < i.exit_tick.load(Ordering::Acquire) + crate::fs::diskwait::BOUND_MS => return,
                        h => lost.get_or_insert_with(|| (i.owner.clone(), Default::default())).1.join(h),
                    }
                    super::reclock::release(i.pid, None);
                    i.give_back(&mut lp);
                } else {
                    // The task that had it may have been ended with it, and then it is never free (SR11125). When it ran in another's memory, that
                    // is back now: nobody waits for anything of it, and it is no choice that came to nothing (SR11132).
                    let lent = i.lender().is_some();
                    i.give_loan_back();
                    if lent {
                        i.oom.store(0, Ordering::Release);
                    }
                }
            });
        }
    }
    if let Some((who, h)) = lost {
        h.tell(&who);
    }
    // Of a process that has given its memory back stays what a wait asks for, when its parent may still ask.
    let stays = |i: &ProcInfo| !i.freed.load(Ordering::Acquire) || i.books.tables.load(Ordering::Acquire) != 0; // it has its memory, or another task is giving it back just now (SR10956)
    table(|Table { procs, tops, dead, .. }| {
        let go = procs.iter().filter(|i| !stays(i)).count();
        if go == 0 || dead.try_reserve(go).is_err() {
            return; // when the heap has nothing the next pass asks again
        }
        let keep = |v: &mut Vec<Arc<ProcInfo>>, old: &[Arc<ProcInfo>]| {
            for i in old {
                if stays(i) {
                    v.push(i.clone());
                    continue;
                }
                if tops.get(i.pml4).is_some_and(|t| Arc::ptr_eq(t, i)) {
                    tops.remove(i.pml4); // the address may be another's by now
                }
                if !(i.reaped.load(Ordering::Acquire) || i.orphan.load(Ordering::Acquire) || i.ppid.load(Ordering::Acquire) == 0) {
                    dead.push(Dead { pid: i.pid, ppid: i.ppid.load(Ordering::Acquire), pgid: i.pgid.load(Ordering::Acquire), sid: i.sid.load(Ordering::Acquire), execed: i.execed.load(Ordering::Acquire), status: i.state.load(Ordering::Acquire) as i32 });
                }
            }
        };
        procs.change(0, keep);
    });
}

/// The end of a run, whose tasks have been asked to end and waited for: whoever is gone gives its memory back, and its changed mapped pages go home; that
/// is the last chance. What did not get home is for the caller to tell.
pub fn last_sweep() -> super::vm::Home {
    let mut lost = super::vm::Home::default();
    // The last made first: one that runs in another's memory was made after that one, which has it back then (SR11048).
    let all = snapshot();
    for i in all.iter().rev() {
        if !i.freed.load(Ordering::Acquire) {
            if i.may_be_freed() {
                // LNXZEROPAGE (SR10336): a task ended while it slept for the disk may have died holding this: leak, never spin
                let swept = i.alone(|| {
                    if i.freed.load(Ordering::Acquire) {
                        return;
                    }
                    if let Some(mut lp) = i.lp.try_lock() {
                        lost.join(lp.asp.writeback(0, CANON_MAX, Some(&mut crate::fs::diskwait::Wait::new()))); // the last chance: bounded, then said
                        i.give_back(&mut lp); // under its lock: `write_home` takes nothing from it any more
                    } else {
                        i.give_loan_back();
                        left_add(i, crate::arch::ms()); // it may only be looked at just now; else `left_settle` says what that costs (SR11157)
                    }
                });
                if swept.is_none() {
                    left_add(i, crate::arch::ms()); // another sweep is at it, and may go away when the disk is busy (SR11151)
                }
            } else {
                left_add(i, crate::arch::ms()); // leak the space rather than free tables a still-live task may be running on; its files go when its call returns (`settle_left`)
            }
            i.forget_address(); // also of one that is left where it is
        }
    }
    lost
}

/// F57 (LEDGER SR10509): the changed pages of the mapped files of `closing`'s ended processes go to their files HERE, while the
/// session and its disks still stand; the run's own loop, which would write them, may come after the Log Out. A busy disk, or a
/// process still leaving, is waited for within one bound. What did not get home is told (`Home::tell`).
pub fn write_home(closing: &str, most_ms: u64) {
    let deadline = crate::arch::ticks() + most_ms;
    let mut lost = super::vm::Home::default();
    // Also one that an earlier run left behind: it is in no table.
    let (all, mut k) = (snapshot(), 0);
    while let Some(i) = all.get(k).cloned().or_else(|| left(|l| l.get(k - all.len()).map(|e| e.0.clone()))) {
        k += 1;
        if k > all.len() && all.iter().any(|a| Arc::ptr_eq(a, &i)) {
            continue; // in both
        }
        while i.owner == closing {
            let now = crate::arch::ticks();
            if i.freed.load(Ordering::Acquire) {
                break; // its run wrote them, and said what was lost
            }
            if i.gone() {
                // As a sweep: the run's end takes a lock that it finds taken for a dead task's (SR11151).
                let home = i.alone(|| {
                    if i.freed.load(Ordering::Acquire) {
                        return None;
                    }
                    let h = i.lp.try_lock()?.asp.writeback(0, CANON_MAX, None);
                    (!h.is_busy() || now >= deadline).then_some(h)
                });
                if let Some(h) = home.flatten() {
                    lost.join(h);
                    break;
                }
            }
            if now >= deadline {
                serial_println!("[linuxabi] pid={} still leaving at log out: its mapped files are not written yet", i.pid);
                break; // its run writes them when it ends, or who settles what that left (`left_settle`), and tells
            }
            crate::arch::sched::yield_now();
        }
    }
    lost.tell(closing);
}

/// Ring-3 fault (called from `record_ring3_kill` via `note_fault`): the current process is a SIGSEGV zombie.
pub fn mark_fault_current() {
    if let Some(i) = cur_info() {
        i.finish(11);
    }
}

pub fn exit_status_for(code: u64) -> i64 {
    ((code & 0xff) as i64) << 8
}

/// The current task ends (`exit`, `exit_group`), and with its last thread the process. Nothing that is on a kernel stack is dropped after
/// `sched::exit`, so what this one holds is let go before (SR10933). Never returns.
pub fn leave(info: Arc<ProcInfo>, nr: u64, code: u64) -> ! {
    let group = nr == 231;
    super::thread::enter(&info, nr);
    if super::thread::on_exit(&info, group) {
        end(&info, code, group);
    }
    drop(info);
    crate::arch::sched::exit() // restores the kernel CR3 and retires the task
}

/// The current task was asked to end. As [`leave`]: `held` is what its stack holds, let go first. Never returns.
pub fn killed<T>(held: T) -> ! {
    drop(held);
    loop {
        crate::arch::sched::kill_check_current();
        crate::arch::sched::yield_now();
    }
}

/// The calling process is over. Descriptors close here so pipe peers see EOF at once.
fn end(info: &Arc<ProcInfo>, code: u64, group: bool) {
    super::fd::lk(&info.lp).fds = Vec::new();
    super::reclock::release(info.pid, None);
    let is_root = info.pid == ROOT_PID.load(Ordering::Acquire);
    if !is_root && code & 0xff == 0 {
        CHILD_EXIT_OK.fetch_add(1, Ordering::AcqRel);
    }
    info.finish(exit_status_for(code));
    if !info.orphan.load(Ordering::Acquire) {
        super::signal::post(info.ppid.load(Ordering::Acquire), 17); // SELFBUILD2: SIGCHLD to a parent that catches it
    }
    if is_root {
        super::root_exited(code, group);
    }
}
