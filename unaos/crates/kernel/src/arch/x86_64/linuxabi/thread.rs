// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! SELFBUILD2 M1 (B349) — Linux THREADS and FUTEX for the Linux ABI shim (the compatibility box).
//!
//! A thread is one more scheduler task (`spawn_user_preemptible`, [`TASK_NAME`], the process PML4, pinned to the session's core)
//! sharing everything the process owns: `cur_info()` resolves the same `ProcInfo` by CR3, so the address space, the fd table,
//! brk/mmap and cwd are one `LinuxProc` behind one mutex. What a thread owns ALONE is keyed by its THREAD KEY: the leader's key
//! is the PML4 (so every single-threaded process is exactly as before), thread *i*'s is `PML4 + i` (the PML4 is page-aligned,
//! the low 12 bits are free: 4,095 threads beside the first). [`key_for`] maps the CURRENT scheduler task to its key through a lock-free
//! table (`slots.rs`) and is what the three per-task hooks ask: FS_BASE (`on_dispatch`), the FXSAVE slot (`fpu::dispatch`) and the
//! first-entry register file (`take_fork_regs`).
//!
//! Lifetimes: `exit` (60) of a thread ends that task only (CHILD_CLEARTID: zero the word, FUTEX_WAKE one); the LAST live thread's
//! `exit`, or any `exit_group` (231), ends the process — the others are killed at their next kill boundary, and the address space
//! is freed only when every task is gone (`ProcInfo::gone`). A fatal signal or a ring-3 fault takes the whole group.
//!
//! Futex: a per-session wait table keyed by `(PML4, uaddr)` — private futexes; every thread of a process is on one core and a
//! syscall runs with IF masked under the process mutex, so "check the word, then queue" is atomic against every waker. A
//! waiter is a RETRY loop (the shim's blocking shape): the first call queues it, later calls return 0 once woken or
//! `-ETIMEDOUT` past the deadline (`arch::ms`, the clock `clock_gettime` reports).

use super::proc::{self, ProcInfo};
use super::{fd, slots::Slots, sys, tab::Place, vm, LinuxProc, TASK_NAME};
use crate::arch::sched::KillSwitch;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// What a task takes of the kernel heap: its kernel stack with the guard below it (40 KiB), and some small records. There is no most (SR11120): one
/// more is made while the heap has this to spare above its floor. The program's own stack is its own memory, and for that the rule of who ends speaks.
const TASK: usize = 44 << 10;
/// Past so many threads a program leaves the others room for some 1,500 tasks more.
const FEW: usize = 64;
const LEFT: usize = 64 << 20;
/// The thread keys of a program: its first page table's address and what is in the same page.
const KEYS: u64 = 4096;
const EAGAIN: i64 = 11;
const EFAULT: i64 = 14;
const EINVAL: i64 = 22;
const ENOSYS: i64 = 38;
const ETIMEDOUT: i64 = 110;

pub struct Thr {
    pub pid: u32,
    pub tid: u32,
    pub leader: bool,
    /// Scheduler task id (`sched::current_id`).
    pub task: AtomicU64,
    pub key: u64,
    pub key_live: AtomicBool,
    pub kill: Arc<KillSwitch>,
    /// Another one's `execve` has asked it to end.
    asked: AtomicBool,
    pub clear_tid: AtomicU64,
    pub exited: AtomicBool,
    /// This thread's nanosleep/poll/epoll deadline + 1 (0 = none), swapped into `LinuxProc::sleep_until` around each syscall.
    sleep: AtomicU64,
    /// SR10522.
    pub call: super::proc::InCall,
}

impl Thr {
    fn gone(&self) -> bool {
        self.exited.load(Ordering::Acquire) || self.kill.is_gone()
    }
}

/// By thread key: those of one program are together, the first before the others.
type Map = super::tab::Tab<u64, Arc<Thr>>;
static THREADS: crate::sync::Mutex<Map> = crate::sync::Mutex::new(Map::new());
static NTHR: AtomicUsize = AtomicUsize::new(0);
/// Scheduler task id -> thread key, for non-leader threads (lock-free: read at the dispatch site).
static KEYTAB: Slots<AtomicU64> = Slots::new();
static NKEY: AtomicUsize = AtomicUsize::new(0);
/// An `execve` has asked threads to end whose places nobody has given back yet ([`give_back_ended`]).
static ASKED: AtomicBool = AtomicBool::new(false);
/// `set_tid_address` of a leader that has no thread entry yet: `(pid, va)`.
static LEADER_CTID: crate::sync::Mutex<Vec<(u32, u64)>> = crate::sync::Mutex::new(Vec::new());
pub static SPAWNED: AtomicU64 = AtomicU64::new(0);
/// The most live non-leader threads at once since a reader last set it to 0.
pub static PEAK: AtomicU64 = AtomicU64::new(0);
pub static FUTEX_BLOCKED: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut Map) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = THREADS.lock();
        let r = f(&mut g);
        NTHR.store(g.len(), Ordering::Release);
        r
    })
}

/// The threads of `info`, one after another, without the lock between them and without the heap: at some of the places that ask nothing can be refused
/// (SR11160). One that comes or goes meanwhile may be among them or not, as in a list made at once.
fn of(info: &ProcInfo) -> impl Iterator<Item = Arc<Thr>> {
    let (pid, mut from, end) = (info.pid, info.pml4, info.pml4 + KEYS);
    core::iter::from_fn(move || {
        if NTHR.load(Ordering::Acquire) == 0 {
            return None;
        }
        let (k, t) = with(|v| v.range(from, end).find(|(_, t)| t.pid == pid).map(|(k, t)| (k, t.clone())))?;
        from = k + 1;
        Some(t)
    })
}

fn keytab_set(id: u64, key: u64) -> bool {
    KEYTAB.take(id, AtomicU64::new(key)).is_some_and(|s| {
        s.v.store(key, Ordering::Release);
        NKEY.fetch_add(1, Ordering::AcqRel);
        true
    })
}

fn keytab_clear(id: u64) {
    if let Some(s) = KEYTAB.find(id) {
        s.v.store(0, Ordering::Release);
        s.free();
        NKEY.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The thread key of the task CURRENT on this core, whose address space is `cr3`: `cr3` itself unless it is a non-leader thread.
/// Lock-free; called from the scheduler dispatch site (IF=0) and the first-entry trampoline.
pub fn key_for(cr3: u64) -> u64 {
    if NKEY.load(Ordering::Acquire) == 0 || cr3 == 0 {
        return cr3;
    }
    let key = crate::arch::sched::current_id().and_then(|id| KEYTAB.find(id)).map_or(0, |s| s.v.load(Ordering::Acquire));
    if key & !(KEYS - 1) == cr3 { key } else { cr3 }
}

/// The calling task's thread entry, if its process has threads.
pub fn cur(info: &ProcInfo) -> Option<Arc<Thr>> {
    if NTHR.load(Ordering::Acquire) == 0 {
        return None;
    }
    let id = crate::arch::sched::current_id()?;
    let key = key_for(info.pml4);
    with(|v| v.get(key).filter(|t| t.pid == info.pid && t.task.load(Ordering::Acquire) == id).cloned())
}

/// `None`: the heap has nothing.
fn ensure_leader(info: &Arc<ProcInfo>) -> Option<Arc<Thr>> {
    if let Some(t) = with(|v| v.get(info.pml4).filter(|t| t.pid == info.pid).cloned()) {
        return Some(t);
    }
    let id = crate::arch::sched::current_id().unwrap_or(0);
    let ctid = x86_64::instructions::interrupts::without_interrupts(|| LEADER_CTID.lock().iter().find(|(p, _)| *p == info.pid).map_or(0, |e| e.1));
    let t = Arc::try_new(Thr {
        pid: info.pid,
        tid: info.pid,
        leader: true,
        task: AtomicU64::new(id),
        key: info.pml4,
        key_live: AtomicBool::new(true),
        kill: info.kill.clone(),
        asked: AtomicBool::new(false),
        clear_tid: AtomicU64::new(ctid),
        exited: AtomicBool::new(false),
        sleep: AtomicU64::new(0),
        call: super::proc::InCall::new(),
    })
    .ok()?;
    if !with(|v| v.put(t.key, t.clone())) {
        return None;
    }
    x86_64::instructions::interrupts::without_interrupts(|| LEADER_CTID.lock().retain(|(p, _)| *p != info.pid)); // its record has it now
    Some(t)
}

/// The process (tgid) a thread id belongs to (`tgkill`/`tkill` name threads).
pub fn tgid_of(tid: u32) -> Option<u32> {
    if NTHR.load(Ordering::Acquire) == 0 {
        return None;
    }
    with(|v| v.values().find(|t| t.tid == tid && !t.gone()).map(|t| t.pid))
}

/// `gettid` (186).
pub fn gettid(info: &ProcInfo) -> i64 {
    cur(info).map_or(info.pid, |t| t.tid) as i64
}

/// `set_tid_address(tidptr)` (218): remembered for CHILD_CLEARTID-at-exit; returns the caller's tid.
pub fn set_tid_address(info: &ProcInfo, va: u64) -> i64 {
    if let Some(t) = cur(info) {
        t.clear_tid.store(va, Ordering::Release);
        return t.tid as i64;
    }
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = LEADER_CTID.lock();
        l.retain(|(p, _)| *p != info.pid);
        if va != 0 && l.try_reserve(1).is_ok() {
            l.push((info.pid, va)); // else nobody is woken when it ends: the call has no way to say so
        }
    });
    info.pid as i64
}

/// Per-thread sleep deadline in / out of `LinuxProc::sleep_until` around one syscall (no-op for a process without threads).
pub fn sleep_in(t: &Option<Arc<Thr>>, p: &mut LinuxProc) {
    if let Some(t) = t {
        let v = t.sleep.load(Ordering::Acquire);
        p.sleep_until = if v == 0 { None } else { Some(v - 1) };
    }
}

pub fn sleep_out(t: &Option<Arc<Thr>>, p: &mut LinuxProc) {
    if let Some(t) = t {
        t.sleep.store(p.sleep_until.take().map_or(0, |v| v + 1), Ordering::Release);
    }
}

#[inline]
fn fw(ktop: u64, off: u64) -> u64 {
    unsafe { *((ktop - off) as *const u64) }
}

fn put_u32(p: &LinuxProc, va: u64, v: u32) -> bool {
    p.asp.copy_out(va, &v.to_le_bytes(), false)
}

fn live_threads() -> usize {
    with(|v| v.values().filter(|t| !t.leader && !t.gone()).count())
}

/// `clone(flags, stack, ptid, ctid, tls)` / `clone3` with CLONE_THREAD: a new task in this process. `regs` = the caller's
/// rdi, rsi, rdx, r10, r8, r9 at the syscall (the child gets them back, as Linux gives it every register but rax: glibc's
/// clone3 keeps the thread function in rdx and its argument in r8).
#[allow(clippy::too_many_arguments)]
pub fn clone_thread(
    p: &mut LinuxProc,
    info: &Arc<ProcInfo>,
    ktop: u64,
    flags: u64,
    stack: u64,
    ptid: u64,
    ctid: u64,
    tls: u64,
    regs: [u64; 6],
) -> i64 {
    const VM: u64 = 0x100;
    const FS: u64 = 0x200;
    const FILES: u64 = 0x400;
    const SIGHAND: u64 = 0x800;
    const THREAD: u64 = 0x10000;
    const SETTLS: u64 = 0x80000;
    const PARENT_SETTID: u64 = 0x10_0000;
    const CHILD_CLEARTID: u64 = 0x20_0000;
    const CHILD_SETTID: u64 = 0x100_0000;
    let need = VM | FS | FILES | SIGHAND | THREAD;
    if flags & need != need {
        return -EINVAL; // a thread that does not share fs/files/handlers: this layer has one LinuxProc per address space
    }
    if flags & SETTLS != 0 && x86_64::VirtAddr::try_new(tls).is_err() {
        return -EINVAL;
    }
    if info.is_ending() || crate::arch::sched::current_kill_armed() {
        return -EAGAIN;
    }
    give_back_ended();
    let Some(_leader) = ensure_leader(info) else { return -EAGAIN };
    // The first key that nobody has: those in use come in their order.
    let (idx, own) = with(|v| v.range(info.pml4, info.pml4 + KEYS).fold((0, 0), |(i, n), (k, _)| (i + (k == info.pml4 + i) as u64, n + 1)));
    if idx >= KEYS || !vm::heap_has(if own > FEW { TASK + LEFT } else { TASK }) {
        return -EAGAIN;
    }
    let key = info.pml4 + idx;
    super::remap::forget_key(key); // SELFBUILD5: a new thread starts with no alternate stack
    let fs = if flags & SETTLS != 0 { tls } else { super::fs_tab_get(key_for(info.pml4)).unwrap_or(p.fs_base) };
    if !super::fs_tab_set(key, fs) {
        return -EAGAIN;
    }
    if !super::fpu::fork_into(key) {
        super::fs_tab_clear(key);
        return -EAGAIN; // no FXSAVE slot: refuse rather than run the thread without its x87/XMM state
    }
    let tid = proc::new_pid();
    let rip = fw(ktop, 32);
    let usp = if stack != 0 { stack } else { fw(ktop, 8) };
    let r = [
        fw(ktop, 40), fw(ktop, 48), fw(ktop, 56), fw(ktop, 64), fw(ktop, 72), fw(ktop, 80),
        regs[0], regs[1], regs[2], regs[3], regs[4], regs[5],
    ];
    if !super::push_fork_regs(key, &r) {
        return refused(info, key, tid);
    }
    // Where its number goes, for a caller that wants it. The pages are had now, for that may wait; the number is written when nothing is refused any
    // more: a C library takes the stack of a thread that has one for a stack in use (SR11158).
    let words = [(PARENT_SETTID, ptid), (CHILD_SETTID, ctid)].map(|(f, va)| (flags & f != 0 && va != 0 && p.asp.writable_range(va, 4)).then_some(va));
    let Ok(kill) = Arc::try_new(KillSwitch::new()) else { return refused(info, key, tid) };
    let t = Arc::try_new(Thr {
        pid: info.pid,
        tid,
        leader: false,
        task: AtomicU64::new(0),
        key,
        key_live: AtomicBool::new(true),
        kill: kill.clone(),
        asked: AtomicBool::new(false),
        clear_tid: AtomicU64::new(if flags & CHILD_CLEARTID != 0 { ctid } else { 0 }),
        exited: AtomicBool::new(false),
        sleep: AtomicU64::new(0),
        call: super::proc::InCall::new(),
    });
    // Everything that the heap may refuse comes first: once the process has admitted a task it waits for it (SR11131). Or the process or this
    // thread was ended while one of these stores waited (SR10970).
    let Ok(t) = t else { return refused(info, key, tid) };
    if !with(|v| v.put(key, t.clone())) || !super::signal::thread_new(info, tid) || crate::arch::sched::current_kill_armed() || !x86_64::instructions::interrupts::without_interrupts(|| info.admit(&kill)) {
        return refused(info, key, tid);
    }
    PEAK.fetch_max(live_threads() as u64, Ordering::AcqRel);
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    // The key must be published before the task is first dispatched: same core, pinned, IF masked here.
    x86_64::instructions::interrupts::without_interrupts(|| {
        let id = crate::arch::sched::spawn_user_preemptible(TASK_NAME, rip, usp, cpu, info.pml4, kill);
        t.task.store(id, Ordering::Release);
        words.into_iter().flatten().for_each(|va| _ = put_u32(p, va, tid)); // it has not run yet: the same core, masked
        if !keytab_set(id, key) {
            t.kill.request(); // it would run as the first thread: it does not run
        }
    });
    SPAWNED.fetch_add(1, Ordering::AcqRel);
    serial_println!("[linuxabi] thread pid={} tid={} key=+{} rip={:#x} sp={:#x} tls={:#x}", info.pid, tid, idx, rip, usp, fs);
    tid as i64
}

/// The thread `tid` is not made: what was put down for it under `key` goes.
fn refused(info: &ProcInfo, key: u64, tid: u32) -> i64 {
    with(|v| v.remove(key));
    super::signal::thread_end(info.pid, tid);
    super::forget_regs(key);
    super::fs_tab_clear(key);
    super::fpu::release_slot(key);
    -EAGAIN
}

/// `clone3(cl_args, size)` (435): CLONE_THREAD = a thread, else the fork-shaped `clone` with the struct's fields.
pub fn clone3(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, a: [u64; 6]) -> i64 {
    if a[1] < 64 || a[1] > 4096 {
        return -EINVAL;
    }
    let mut b = [0u8; 64];
    if !p.asp.copy_in(a[0], &mut b) {
        return -EFAULT;
    }
    let f = |i: usize| u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
    let (flags, child_tid, parent_tid, exit_signal, stack, stack_size, tls) = (f(0), f(2), f(3), f(4), f(5), f(6), f(7));
    if flags & 0x1000 != 0 || exit_signal > 64 {
        return -EINVAL; // CLONE_PIDFD: no pidfds here
    }
    let sp = if stack != 0 { stack.wrapping_add(stack_size) } else { 0 };
    if flags & 0x10000 != 0 {
        return clone_thread(p, info, ktop, flags, sp, parent_tid, child_tid, tls, a);
    }
    proc::clone(p, info, ktop, [flags | (exit_signal & 0xff), sp, parent_tid, child_tid, tls, 0])
}

fn release_key(t: &Thr) {
    if t.leader || !t.key_live.swap(false, Ordering::AcqRel) {
        return;
    }
    super::fs_tab_clear(t.key);
    super::fpu::release_slot(t.key);
    keytab_clear(t.task.load(Ordering::Acquire));
}

fn clear_tid_wake(info: &ProcInfo, t: &Thr) {
    let ctid = t.clear_tid.swap(0, Ordering::AcqRel);
    if ctid == 0 {
        return;
    }
    let ok = {
        let mut p = fd::lk(&info.lp);
        super::loan::with(info, &mut p, |p| put_u32(p, ctid, 0))
    };
    if ok {
        wake(info.memory(), ctid, 1, u32::MAX);
    }
}

/// Each thread of `pid`, one after another, with no lock held over `f` and nothing asked of the heap: threads are ended in a page fault,
/// when the heap may be empty too (SR10933).
fn each(info: &ProcInfo, mut f: impl FnMut(&Arc<Thr>)) {
    let mut k = info.pml4;
    while let Some((n, t)) = with(|v| v.range(k, info.pml4 + KEYS).next().map(|(k, t)| (k + 1, t.clone()))) {
        if t.pid == info.pid {
            f(&t);
        }
        k = n;
    }
}

/// `exit` / `exit_group` hook (`proc::leave`). `true`: the PROCESS ends (exit_group, or the last live thread's exit). `false`: only this
/// task does, and its record is gone (SR10933: it stayed until the process ended).
pub fn on_exit(info: &ProcInfo, group: bool) -> bool {
    if NTHR.load(Ordering::Acquire) == 0 {
        return true;
    }
    let me = cur(info);
    let other = |t: &Arc<Thr>| !t.gone() && me.as_ref().is_none_or(|m| !Arc::ptr_eq(m, t));
    let mut others = false;
    each(info, |t| others |= other(t));
    if group || !others || me.is_none() {
        info.end(Some(me.as_ref().map_or(&info.kill, |m| &m.kill))); // the siblings leave at their next kill boundary
        if let Some(m) = &me {
            m.exited.store(true, Ordering::Release);
        }
        return true;
    }
    if let Some(m) = &me {
        clear_tid_wake(info, m);
        m.exited.store(true, Ordering::Release);
        super::signal::thread_end(info.pid, m.tid);
        release_key(m);
        if !m.leader {
            with(|v| v.remove(m.key)); // the leader's says who the process is
        }
    }
    false
}

/// A ring-3 fault in the current task (it leaves through `ring3_fault_kill`, not a reap): mark it gone, then take the group.
pub fn fault_current(info: &ProcInfo) {
    let me = cur(info);
    if let Some(m) = &me {
        m.exited.store(true, Ordering::Release); // its key goes with the process: until then it says who the task is
    }
    info.end(Some(me.as_ref().map_or(&info.kill, |m| &m.kill)));
}

/// SR10522: the current task is in kernel call `nr`.
pub fn enter(info: &ProcInfo, nr: u64) {
    match cur(info) {
        Some(m) => m.call.enter(nr),
        None => info.call.enter(nr),
    }
}

/// SR10522: marks a page fault that waits for the disk, until it is dropped.
pub struct FaultMark(Option<Arc<ProcInfo>>);

impl FaultMark {
    pub fn new() -> FaultMark {
        let i = super::proc::cur_info();
        if let Some(i) = &i {
            enter(i, super::proc::PAGE_FAULT);
        }
        FaultMark(i)
    }
}

impl Drop for FaultMark {
    fn drop(&mut self) {
        if let Some(i) = &self.0 {
            match cur(i) {
                Some(m) => m.call.leave(),
                None => i.call.leave(),
            }
        }
    }
}

/// The threads of a process, held past the table's own reset (SR10515).
#[derive(Clone)]
pub struct Tasks(Vec<Arc<Thr>>);

impl Tasks {
    pub fn say(&self, out: &mut alloc::string::String) {
        self.0.iter().filter(|t| !t.gone()).for_each(|t| t.call.say(out));
    }
}

/// Whom the caller's `execve` waits for: each thread that has not left, and the call it is in; and each process that runs in this one's memory
/// (SR11123).
pub(super) fn say_awaited(info: &ProcInfo, out: &mut alloc::string::String) {
    let me = cur(info);
    let mut one = |what: &str, n: u32, call: &super::proc::InCall| {
        out.push_str(&alloc::format!(" | {what} {n} "));
        let k = out.len();
        call.say(out);
        if out.len() == k {
            out.push_str("runs its own code");
        }
    };
    for t in of(info).filter(|t| !t.gone() && me.as_ref().is_none_or(|m| !Arc::ptr_eq(m, t))) {
        one("thread", t.tid, &t.call);
    }
    for c in proc::snapshot().iter().filter(|c| c.lender().is_some_and(|o| core::ptr::eq(&*o, info))) {
        if of(c).next().is_none() {
            one("child", c.pid, &c.call);
        }
        of(c).filter(|t| !t.gone()).for_each(|t| one("child", c.pid, &t.call));
    }
}

/// They are for [`Tasks::say`] alone: those that the heap has no place for are not named.
pub fn tasks_of(info: &ProcInfo) -> Tasks {
    let mut v = Vec::new();
    of(info).take_while(|t| v.try_reserve(1).is_ok() && { v.push(t.clone()); true }).for_each(drop);
    Tasks(v)
}

/// A call takes its process's lock. `None`: the task was ended while it waited, by another thread's `execve`, it may be, and then the
/// program is a new one: it does nothing there (SR10970).
pub fn begin<T>(m: &crate::sync::Mutex<T>) -> Option<crate::sync::MutexGuard<'_, T, spin::Spin>> {
    let p = fd::lk(m);
    (!crate::arch::sched::current_kill_armed()).then_some(p)
}

/// The places of threads that another one's `execve` ended, once they run no more: nobody else gives them back (SR10970). The first
/// thread's record stays, it says who the process is.
pub fn give_back_ended() {
    if !ASKED.load(Ordering::Acquire) {
        return; // else each turn of each call that waits would look at every thread
    }
    let mut k = 0;
    // One after another, with nothing asked of the heap.
    while let Some(t) = with(|v| {
        let gone = v.from(k).find(|(_, t)| !t.leader && t.kill.is_gone()).map(|(k, _)| k);
        gone.and_then(|k| v.remove(k))
    }) {
        k = t.key;
        super::signal::thread_end(t.pid, t.tid);
        release_key(&t);
    }
    ASKED.store(with(|v| v.values().any(|t| !t.leader && t.asked.load(Ordering::Acquire))), Ordering::Release);
}

/// Process freed: release every thread key, forget its threads, waiters and signal state.
pub fn release_all(info: &ProcInfo) {
    let pid = info.pid;
    each(info, |t| {
        release_key(t);
        with(|v| v.remove(t.key));
    });
    x86_64::instructions::interrupts::without_interrupts(|| LEADER_CTID.lock().retain(|(p, _)| *p != pid));
    forget_waits(pid);
    super::signal::forget(pid);
}

/// No thread of `pid` waits for a word any more: they have ended, or `execve` has ended them. Such a wait would take a wake from one that lives (SR11046).
pub fn forget_waits(pid: u32) {
    fx(|v| v.retain(|w| w.pid != pid));
}

/// `execve` from a threaded process: every other thread dies (Linux de-threads on exec). `true`: none is left on any core. Until then the
/// old program stays: a thread that leaves writes its zero, a signal its frame, and one that was asked to end in ring 3 runs on until it is
/// switched out, all of it at addresses of the old one (SR11042).
pub fn exec_kill_others(info: &ProcInfo) -> bool {
    let me = cur(info);
    let mut alone = true;
    for t in of(info) {
        if !t.gone() && me.as_ref().is_none_or(|m| !Arc::ptr_eq(m, &t)) {
            t.asked.store(true, Ordering::Release);
            ASKED.store(true, Ordering::Release);
            t.kill.request();
            alone = false;
        }
    }
    alone
}

/// The place that [`becomes_first`] fills: `Some(None)` when the caller is the first already; `None` = the heap has nothing.
pub(super) fn place_for_first(info: &ProcInfo) -> Option<Option<Place<Thr>>> {
    if cur(info).is_none_or(|m| m.leader) { Some(None) } else { Place::take().map(Some) }
}

/// `execve` is through: the thread that called it is the program's first from now on, with the program's number and its key, and what it has alone
/// comes with it (SR11122). All others have ended. `place` is from [`place_for_first`], which the same task has asked: nothing here is refused.
pub(super) fn becomes_first(info: &ProcInfo, place: Option<Place<Thr>>) {
    let (Some(me), Some(place)) = (cur(info).filter(|m| !m.leader), place) else { return };
    release_key(&me);
    let t = place.fill(Thr {
        pid: info.pid,
        tid: info.pid,
        leader: true,
        task: AtomicU64::new(me.task.load(Ordering::Acquire)),
        key: info.pml4,
        key_live: AtomicBool::new(true),
        kill: me.kill.clone(),
        asked: AtomicBool::new(false),
        clear_tid: AtomicU64::new(0),
        exited: AtomicBool::new(false),
        sleep: AtomicU64::new(0),
        call: super::proc::InCall::new(),
    });
    with(|v| {
        v.remove(me.key);
        let _ = v.put(t.key, t); // in the place of the other
    });
    super::signal::renumber(info.pid, me.tid);
}

pub fn reset() {
    with(|v| v.clear());
    KEYTAB.iter().for_each(|s| s.free());
    NKEY.store(0, Ordering::Release);
    ASKED.store(false, Ordering::Release);
    x86_64::instructions::interrupts::without_interrupts(|| LEADER_CTID.lock().clear());
    fx(|v| v.clear());
    SPAWNED.store(0, Ordering::Release);
    FUTEX_BLOCKED.store(0, Ordering::Release);
}

// ---------------------------------------------------------------------------------------------
// futex
// ---------------------------------------------------------------------------------------------

struct Waiter {
    pid: u32,
    pml4: u64,
    uaddr: u64,
    bitset: u32,
    task: u64,
    woken: bool,
    /// `arch::ms` deadline, 0 = none.
    deadline: u64,
}

static FUTEX: crate::sync::Mutex<Vec<Waiter>> = crate::sync::Mutex::new(Vec::new());

fn fx<R>(f: impl FnOnce(&mut Vec<Waiter>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut FUTEX.lock()))
}

/// Wake up to `n` waiters on `(pml4, uaddr)` whose bitset meets `bs` (Linux wakes at least one when `n <= 0`). Returns the count.
pub fn wake(pml4: u64, uaddr: u64, n: i32, bs: u32) -> i64 {
    fx(|v| {
        let mut c = 0i64;
        for w in v.iter_mut() {
            if w.woken || w.pml4 != pml4 || w.uaddr != uaddr || w.bitset & bs == 0 {
                continue;
            }
            w.woken = true;
            c += 1;
            if c >= n as i64 {
                break;
            }
        }
        c
    })
}

fn requeue(pml4: u64, uaddr: u64, nwake: i32, nreq: i32, uaddr2: u64) -> i64 {
    fx(|v| {
        let (mut woke, mut moved) = (0i64, 0i64);
        for w in v.iter_mut() {
            if w.woken || w.pml4 != pml4 || w.uaddr != uaddr {
                continue;
            }
            if woke < nwake.max(0) as i64 {
                w.woken = true;
                woke += 1;
            } else if moved < nreq.max(0) as i64 {
                w.uaddr = uaddr2;
                moved += 1;
            } else {
                break;
            }
        }
        woke + moved
    })
}

/// A signal interrupted the calling task's wait: drop its waiter record.
pub fn cancel_wait() {
    let Some(id) = crate::arch::sched::current_id() else { return };
    fx(|v| v.retain(|w| w.task != id));
}

fn read_u32(p: &LinuxProc, va: u64) -> Option<u32> {
    let mut b = [0u8; 4];
    if p.asp.copy_in(va, &mut b) { Some(u32::from_le_bytes(b)) } else { None }
}

fn wait(p: &mut LinuxProc, pid: u32, pml4: u64, a: [u64; 6], bitset_op: bool) -> i64 {
    let task = crate::arch::sched::current_id().unwrap_or(0);
    let now = crate::arch::ms();
    // A retry of this task's queued wait?
    let again = fx(|v| {
        let i = v.iter().position(|w| w.task == task)?;
        if v[i].woken {
            v.remove(i);
            return Some(0);
        }
        if v[i].deadline != 0 && now >= v[i].deadline {
            v.remove(i);
            return Some(-ETIMEDOUT);
        }
        Some(sys::RETRY)
    });
    if let Some(r) = again {
        return r;
    }
    let bitset = if bitset_op { a[5] as u32 } else { u32::MAX };
    if bitset == 0 {
        return -EINVAL;
    }
    let Some(cur) = read_u32(p, a[0]) else { return -EFAULT };
    if cur != a[2] as u32 {
        return -EAGAIN;
    }
    let mut deadline = 0u64;
    if a[3] != 0 {
        let mut t = [0u8; 16];
        if !p.asp.copy_in(a[3], &mut t) {
            return -EFAULT;
        }
        let s = i64::from_le_bytes(t[0..8].try_into().unwrap_or([0; 8]));
        let ns = i64::from_le_bytes(t[8..16].try_into().unwrap_or([0; 8]));
        if s < 0 || !(0..1_000_000_000).contains(&ns) {
            return -EINVAL;
        }
        let ms = (s as u64).saturating_mul(1000).saturating_add((ns as u64).div_ceil(1_000_000));
        // FUTEX_WAIT: relative. FUTEX_WAIT_BITSET: absolute, on the wall clock with FUTEX_CLOCK_REALTIME (256), else since boot.
        deadline = if bitset_op && a[1] & 256 != 0 { super::dev::up_of_wall(ms).max(1) } else if bitset_op { ms } else { now.saturating_add(ms) };
        if deadline <= now {
            return -ETIMEDOUT;
        }
    }
    if !fx(|v| v.try_reserve(1).is_ok() && { v.push(Waiter { pid, pml4, uaddr: a[0], bitset, task, woken: false, deadline }); true }) {
        return -EAGAIN; // as when the word has changed: every caller looks at it again
    }
    FUTEX_BLOCKED.fetch_add(1, Ordering::AcqRel);
    sys::RETRY
}

/// `futex(uaddr, op, val, timeout|val2, uaddr2, val3)` (202). Private and shared futexes are the same here (one address space
/// per key; a futex shared across fork is not supported). Answered: WAIT, WAKE, REQUEUE, CMP_REQUEUE, WAIT_BITSET, WAKE_BITSET.
pub fn futex(p: &mut LinuxProc, info: &Arc<ProcInfo>, a: [u64; 6]) -> i64 {
    let op = a[1] & 0x7f; // strip FUTEX_PRIVATE_FLAG (128) and FUTEX_CLOCK_REALTIME (256)
    if a[0] & 3 != 0 {
        return -EINVAL;
    }
    match op {
        0 | 9 => wait(p, info.pid, info.memory(), a, op == 9),
        1 | 10 => {
            let bs = if op == 10 { a[5] as u32 } else { u32::MAX };
            if bs == 0 {
                return -EINVAL;
            }
            wake(info.memory(), a[0], a[2] as u32 as i32, bs)
        }
        3 | 4 => {
            if a[4] & 3 != 0 {
                return -EINVAL;
            }
            if op == 4 {
                match read_u32(p, a[0]) {
                    Some(v) if v == a[5] as u32 => {}
                    Some(_) => return -EAGAIN,
                    None => return -EFAULT,
                }
            }
            requeue(info.memory(), a[0], a[2] as u32 as i32, a[3] as u32 as i32, a[4])
        }
        _ => {
            serial_println!("[linuxabi] futex op={} unanswered (-ENOSYS)", op);
            -ENOSYS
        }
    }
}
