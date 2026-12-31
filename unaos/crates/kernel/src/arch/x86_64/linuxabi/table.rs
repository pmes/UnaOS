// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! The table of Linux processes: a process's record, who is running, and what an ended one gives back. Moved whole out of `proc.rs`
//! (LEDGER SR10930) so that the host tests of `crates/linuxmem-host` compile this text itself. Lock order: `proc.rs`'s head note.

use super::{AddrSpace, LinuxProc, CANON_MAX};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

const LIVE: i64 = -1;

pub struct ProcInfo {
    /// Who it is: no other process of the session has or had it.
    pub pid: u32,
    /// The address of its top page table, which the scheduler and the tables beside this one go by while it lives. It says who somebody is
    /// only until [`freed`](Self::freed): then the frame is anybody's, the next child's as a rule (SR10932).
    pub pml4: u64,
    pub ppid: AtomicU32,
    pub pgid: AtomicU32,
    /// -1 = live; else the Linux wait status (exit code << 8, or the fatal signal number).
    pub state: AtomicI64,
    pub exit_tick: AtomicU64,
    pub killsig: AtomicU32,
    pub reaped: AtomicBool,
    pub freed: AtomicBool,
    pub kill: Arc<crate::arch::sched::KillSwitch>,
    pub lp: Arc<crate::sync::Mutex<LinuxProc>>,
    /// LNXZEROPAGE (SR10336): `LinuxProc::principal`, which never changes, readable while a syscall holds `lp` for the disk.
    pub owner: String,
    /// LNXZEROPAGE (SR10336): `arch::ms` of the first busy disk answer in the syscall that holds `lp` now, 0 = none: all its
    /// waits for the disk share one bound (`diskwait::Wait`). Set back at the start and end of each pass (`dispatch`).
    pub wait_t0: AtomicU64,
    /// The program file it runs, readable without its lock.
    pub name: crate::sync::Mutex<String>,
    /// The pages it holds (`AddrSpace::pages`).
    pub held: Arc<core::sync::atomic::AtomicUsize>,
    /// SR10809: `arch::ms` when it was ended because the machine's memory was full, 0 = not ([`super::oom`]).
    pub oom: AtomicU64,
    /// SR10522: the call its task is in; a threaded process keeps one per thread (`Thr::call`).
    pub call: InCall,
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
    /// Record the final status once (first writer wins).
    pub fn finish(&self, status: i64) {
        if self.state.compare_exchange(LIVE, status, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            self.exit_tick.store(crate::arch::ticks(), Ordering::Release);
        }
    }
}

impl ProcInfo {
    /// Its memory goes back, and first everything that is found by the address of its top page table: that address is the next
    /// process's from the moment the frame is free (SR10932). The caller holds its lock, has written its mapped files home, and knows
    /// that no task of it is left.
    pub fn give_back(&self, lp: &mut LinuxProc) {
        lp.fds = Vec::new();
        lp.exe_obj = None;
        self.freed.store(true, Ordering::Release);
        self.forget_address();
        lp.asp.free_frames();
    }

    /// Take its address out of every table that has it for a key: the registers a new task starts with, FS_BASE, the FP state, threads,
    /// futex waiters, signal stacks, the loader.
    pub fn forget_address(&self) {
        super::fork_regs_drop(self.pml4);
        super::fs_tab_clear(self.pml4);
        super::fpu::release_slot(self.pml4);
        super::thread::release_all(self.pid, self.pml4);
        super::ldso::forget(self.pml4);
    }
}

static TABLE: crate::sync::Mutex<Vec<Arc<ProcInfo>>> = crate::sync::Mutex::new(Vec::new());
static NEXT_PID: AtomicU32 = AtomicU32::new(1);
pub static FORKS: AtomicU64 = AtomicU64::new(0);
pub static CHILD_EXIT_OK: AtomicU64 = AtomicU64::new(0);
pub static ROOT_PID: AtomicU32 = AtomicU32::new(0);

fn with_table<R>(f: impl FnOnce(&mut Vec<Arc<ProcInfo>>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut TABLE.lock()))
}

pub fn snapshot() -> Vec<Arc<ProcInfo>> {
    with_table(|t| t.clone())
}

pub fn cur_info() -> Option<Arc<ProcInfo>> {
    let cr3 = crate::arch::sched::current_user_cr3()?;
    if cr3 == 0 {
        return None;
    }
    with_table(|t| t.iter().find(|i| i.pml4 == cr3 && !i.freed.load(Ordering::Acquire)).cloned())
}

pub fn find(pid: u32) -> Option<Arc<ProcInfo>> {
    with_table(|t| t.iter().find(|i| i.pid == pid && !i.reaped.load(Ordering::Acquire)).cloned())
}

pub fn live_count() -> usize {
    with_table(|t| t.iter().filter(|i| i.is_live()).count())
}

pub fn new_pid() -> u32 {
    NEXT_PID.fetch_add(1, Ordering::AcqRel)
}

pub fn reset_session() {
    NEXT_PID.store(1, Ordering::Release);
    FORKS.store(0, Ordering::Release);
    CHILD_EXIT_OK.store(0, Ordering::Release);
    with_table(|t| t.clear());
    if !left_in_call() {
        super::sys3::flock_reset(); // F75 (SR10530): no Linux process is left, so no lock has an owner
    }
    super::vm::told_reset(); // LNXZEROPAGE (SR10336)
    super::names::forget();
    super::thread::reset(); // SELFBUILD2
    super::signal::reset();
}

/// SR10515: killed processes that were still there when their run or their Log Out stopped waiting, with their threads. Kept
/// apart from the table, which the next run clears.
static LEFT: crate::sync::Mutex<Vec<Left>> = crate::sync::Mutex::new(Vec::new());

/// The process, its threads, and `arch::ms` when it was asked to end.
type Left = (Arc<ProcInfo>, super::thread::Tasks, u64);

pub fn left_add(i: &Arc<ProcInfo>, asked: u64) {
    let tasks = super::thread::tasks_of(i.pid);
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = LEFT.lock();
        if !l.iter().any(|e| Arc::ptr_eq(&e.0, i)) {
            l.push((i.clone(), tasks, asked));
            LEFT_N.store(l.len() as u32, Ordering::Release);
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

/// Is every task of it gone?
fn left_gone((i, t, _): &Left) -> bool {
    t.gone().unwrap_or(i.kill.is_reaped() || (!i.is_live() && crate::arch::ticks() >= i.exit_tick.load(Ordering::Acquire) + 50))
}

/// Is a task of any of them still there? Not so for one that is listed only until its files can be closed (F78).
pub fn left_in_call() -> bool {
    left_any() && x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().any(|e| !left_gone(e)))
}

/// Takes back what those that are gone still held. `true`: there was one.
///
/// F78 (SR10533): one whose lock is taken just then stays listed, and the next pass asks again.
/// F75 (SR10530): a killed task's kernel stack goes with the references that are on it, so the process is never dropped by itself:
/// its open files, their locks and its mapped files are let go here.
pub fn left_settle() -> bool {
    let mut done: Vec<Arc<ProcInfo>> =
        x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().filter(|e| left_gone(e)).map(|e| e.0.clone()).collect());
    done.retain(|i| {
        let Some(mut lp) = i.lp.try_lock() else { return false };
        lp.fds.clear();
        // While its run still stands, that writes its mapped files home and frees it.
        if !with_table(|t| t.iter().any(|e| Arc::ptr_eq(e, i))) && !i.freed.load(Ordering::Acquire) {
            i.give_back(&mut lp);
        }
        true
    });
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = LEFT.lock();
        l.retain(|e| !done.iter().any(|i| Arc::ptr_eq(i, &e.0)));
        LEFT_N.store(l.len() as u32, Ordering::Release);
    });
    !done.is_empty()
}

/// SR10522: the one line that names what is still there, and the call each task hangs in.
pub fn left_say() {
    let mut out = String::new();
    let left: Vec<_> = x86_64::instructions::interrupts::without_interrupts(|| LEFT.lock().iter().map(|(i, t, a)| (i.clone(), t.clone(), *a)).collect());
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

pub fn register(i: Arc<ProcInfo>) {
    with_table(|t| t.push(i));
}

pub fn make_info(
    pid: u32,
    ppid: u32,
    pgid: u32,
    asp: AddrSpace,
    kill: Arc<crate::arch::sched::KillSwitch>,
    lp_fill: impl FnOnce(AddrSpace) -> LinuxProc,
) -> Arc<ProcInfo> {
    let pml4 = asp.pml4;
    let held = asp.held.clone();
    let lp = lp_fill(asp);
    Arc::new(ProcInfo {
        pid,
        pml4,
        ppid: AtomicU32::new(ppid),
        pgid: AtomicU32::new(pgid),
        state: AtomicI64::new(LIVE),
        exit_tick: AtomicU64::new(0),
        killsig: AtomicU32::new(0),
        reaped: AtomicBool::new(false),
        freed: AtomicBool::new(false),
        kill,
        owner: lp.principal.clone(),
        wait_t0: AtomicU64::new(0),
        call: InCall::new(),
        name: crate::sync::Mutex::new(lp.exe.clone()),
        held,
        oom: AtomicU64::new(0),
        lp: Arc::new(crate::sync::Mutex::new(lp)),
    })
}

/// Sweep: a task the scheduler reaped (kill) becomes a zombie; a zombie that has settled (its task has left the CR3) has its
/// address space and descriptors released. Called from every dispatch retry and from the verb loop.
pub fn gc() {
    let now = crate::arch::ticks();
    let mut lost: Option<(alloc::string::String, super::vm::Home)> = None; // a run's processes are one person's
    for i in snapshot() {
        if i.is_live() && super::thread::proc_reaped(&i) { // SELFBUILD2: with threads, every task gone
            let sig = i.killsig.load(Ordering::Acquire);
            i.finish(if sig == 0 { 9 } else { sig as i64 });
        }
        if !i.is_live() && !i.freed.load(Ordering::Acquire) && now >= i.exit_tick.load(Ordering::Acquire) + 50 && super::thread::all_gone(i.pid) {
            if let Some(mut lp) = i.lp.try_lock() {
                lp.fds.clear(); // pipe EOF for the peers
                lp.exe_obj = None;
                // LNXZEROPAGE (SR10336): its changed mapped pages go home first. Asked once a pass (this runs in another
                // program's syscall, or the verb's loop); a busy disk keeps the zombie's pages for the next pass, up to the
                // bound every wait for the disk has.
                match lp.asp.writeback(0, CANON_MAX, None) {
                    h if h.is_busy() && now < i.exit_tick.load(Ordering::Acquire) + crate::fs::diskwait::BOUND_MS => continue,
                    h => lost.get_or_insert_with(|| (i.owner.clone(), Default::default())).1.join(h),
                }
                super::reclock::release(i.pid, None);
                i.give_back(&mut lp);
            }
        }
    }
    if let Some((who, h)) = lost {
        h.tell(&who);
    }
    with_table(|t| t.retain(|i| !(i.reaped.load(Ordering::Acquire) && i.freed.load(Ordering::Acquire))));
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

/// Tear the calling process down (never returns). Descriptors close here so pipe peers see EOF at once.
pub fn exit_current(info: &Arc<ProcInfo>, code: u64, group: bool) -> ! {
    {
        let mut g = super::fd::lk(&info.lp);
        g.fds.clear();
    }
    let me = info.pid;
    super::reclock::release(me, None);
    for c in snapshot() {
        if c.ppid.load(Ordering::Acquire) == me && c.pid != me {
            c.ppid.store(1, Ordering::Release);
        }
    }
    let is_root = info.pid == ROOT_PID.load(Ordering::Acquire);
    if !is_root && code & 0xff == 0 {
        CHILD_EXIT_OK.fetch_add(1, Ordering::AcqRel);
    }
    info.finish(exit_status_for(code));
    super::signal::post(info.ppid.load(Ordering::Acquire), 17); // SELFBUILD2: SIGCHLD to a parent that catches it
    if is_root {
        super::root_exited(code, group);
    }
    crate::arch::sched::exit() // restores the kernel CR3 and retires the task
}
