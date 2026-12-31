// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVETHREADS: the thread calls of native programs; no preference, no store)
//! NATIVETHREADS — the bodies of the thread calls, one for both arches: SYS_THREAD_SPAWN's second half, SYS_THREAD_START,
//! SYS_THREAD_JOIN, SYS_THREAD_DETACH, SYS_THREAD_PTR, SYS_FUTEX_WAIT_FOR, SYS_QUERY_NUM. What an arch supplies is in its
//! `syscall.rs` (`thread_home`, `slot_gen`, `thread_memory_ok`, `thread_spawn`, `futex_word`) and its `sched.rs` (the
//! thread pointer and the wait).
//!
//! A row is a handle. It belongs to one program, named by its address-space slot and that slot's generation: a slot is
//! used again, a generation is not. The table grows on the heap; the limit on threads is the memory for their stacks.

use crate::arch::{sched, syscall};
use crate::sync::Mutex;
use alloc::vec::Vec;
use una_abi::*;

struct Row {
    owner: usize,
    tenant: u64,
    join: sched::JoinHandle,
    /// A thread is waiting in SYS_THREAD_JOIN; it alone removes the row.
    joining: bool,
}

static ROWS: Mutex<Vec<Option<Row>>> = Mutex::new(Vec::new());

/// A free row. Rows of programs that have ended (their slot has a new generation, so none of their threads exists) are
/// given back before the table grows.
fn free_row(rows: &mut Vec<Option<Row>>) -> Option<usize> {
    if let Some(i) = rows.iter().position(|r| r.is_none()) {
        return Some(i);
    }
    for r in rows.iter_mut() {
        if r.as_ref().is_some_and(|r| syscall::slot_gen(r.owner) != r.tenant) {
            *r = None;
        }
    }
    if let Some(i) = rows.iter().position(|r| r.is_none()) {
        return Some(i);
    }
    rows.try_reserve(1).ok()?;
    rows.push(None);
    Some(rows.len() - 1)
}

/// What the kernel unmaps when a thread ends: the thread, its program, the pages.
struct Leave {
    tid: u64,
    owner: usize,
    tenant: u64,
    map: (u64, u64),
}
static LEAVES: Mutex<Vec<Leave>> = Mutex::new(Vec::new());

/// The calling thread ends and its program goes on: it is off its stack, so the memory it named goes. Before the thread's
/// end is told to who joins it.
pub fn leaving() {
    let (Some((owner, tenant)), Some(tid)) = (syscall::thread_home(), sched::current_id()) else { return };
    let map = {
        let mut v = LEAVES.lock();
        v.iter().position(|l| l.tid == tid && l.owner == owner && l.tenant == tenant).map(|i| v.swap_remove(i).map)
    };
    if let Some((addr, len)) = map {
        crate::usermap::sys_unmap(addr, len);
    }
}

/// The caller has checked `entry` and `sp`. `cpu` is a core or `CPU_AUTO`. `map` is what goes with the thread, len 0 = nothing.
pub fn start(entry: u64, sp: u64, arg: u64, tp: u64, cpu: usize, map: (u64, u64)) -> i64 {
    let Some((owner, tenant)) = syscall::thread_home() else {
        return EINVAL; // the shared window has no address space of its own
    };
    let mut rows = ROWS.lock();
    let Some(i) = free_row(&mut rows) else { return EAGAIN };
    // Held until the new thread is written down: it may end before this call does, and then waits for it in `leaving`.
    let mut leaves = LEAVES.lock();
    if map.1 != 0 {
        leaves.retain(|l| syscall::slot_gen(l.owner) == l.tenant);
        if leaves.try_reserve(1).is_err() {
            return EAGAIN;
        }
    }
    let Some(join) = syscall::thread_spawn(entry, sp, arg, tp, cpu) else { return EAGAIN };
    if map.1 != 0 {
        leaves.push(Leave { tid: join.id(), owner, tenant, map });
    }
    rows[i] = Some(Row { owner, tenant, join, joining: false });
    i as i64
}

pub fn sys_thread_start(desc: u64, len: u64) -> i64 {
    const N: usize = core::mem::size_of::<ThreadStart>();
    if len != N as u64 {
        return EINVAL;
    }
    let mut b = [0u8; N];
    if !syscall::read_user(&mut b, desc) {
        return EFAULT;
    }
    // SAFETY: seven u64s, any bytes are a value.
    let d: ThreadStart = unsafe { core::ptr::read_unaligned(b.as_ptr().cast()) };
    if d.flags != 0 || d.tp >= THREAD_PTR_END || (d.map_len != 0 && !crate::usermap::mapped(d.map_addr, d.map_len)) {
        return EINVAL;
    }
    if d.sp & 15 != 0 || !syscall::thread_memory_ok(d.entry, d.sp) {
        return EFAULT;
    }
    start(d.entry, d.sp, d.arg, d.tp, sched::CPU_AUTO, (d.map_addr, d.map_len))
}

/// The caller's row `handle`, if nobody joins it yet.
fn own(rows: &mut [Option<Row>], handle: u64) -> Option<&mut Option<Row>> {
    let (owner, tenant) = syscall::thread_home()?;
    rows.get_mut(usize::try_from(handle).ok()?).filter(|r| r.as_ref().is_some_and(|r| r.owner == owner && r.tenant == tenant && !r.joining))
}

pub fn sys_thread_join(handle: u64) -> i64 {
    let done = {
        let mut rows = ROWS.lock();
        let Some(Some(row)) = own(&mut rows, handle) else { return ESRCH };
        row.joining = true;
        row.join.completion()
    };
    // SAFETY: the row keeps the semaphore, and it stays while we wait without the lock: `joining` keeps the program's
    // other threads off it, and `free_row` takes it only when no thread of the program is left.
    if !unsafe { &*done }.wait_killable() {
        return 0; // the program is ending: nobody reads this
    }
    let row = ROWS.lock()[handle as usize].take();
    drop(row); // outside the table's lock
    0
}

pub fn sys_thread_detach(handle: u64) -> i64 {
    let row = own(&mut ROWS.lock(), handle).and_then(|r| r.take());
    if row.is_some() { 0 } else { ESRCH }
}

pub fn sys_thread_ptr(op: u64, value: u64) -> i64 {
    match op {
        THREAD_PTR_GET => sched::thread_ptr() as i64,
        THREAD_PTR_SET if value < THREAD_PTR_END => {
            sched::set_thread_ptr(value);
            0
        }
        _ => EINVAL,
    }
}

pub fn sys_futex_wait_for(addr: u64, expected: u64, ns: u64) -> i64 {
    let key = match syscall::futex_word(addr) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let until = crate::futex::deadline(crate::arch::ms(), ns);
    match sched::futex_wait_until(key, addr, expected as u32, until) {
        sched::FutexWait::Woken | sched::FutexWait::Killed => 0,
        sched::FutexWait::Mismatch => EAGAIN,
        sched::FutexWait::TimedOut => ETIMEDOUT,
        sched::FutexWait::NoTask => EINVAL,
    }
}

pub fn sys_query_num(what: u64) -> i64 {
    match what {
        QUERY_CPUS => sched::program_cores().max(1) as i64,
        QUERY_BOOT_NS => crate::arch::boot_ns() as i64,
        QUERY_PID => sched::program_id() as i64,
        QUERY_TID => sched::current_id().unwrap_or(0) as i64,
        #[cfg(target_arch = "aarch64")]
        QUERY_HWCAP | QUERY_HWCAP2 => crate::arch::cpufeat::hwcap((what - QUERY_HWCAP) as usize),
        QUERY_CPU_NS | QUERY_PEAK_BYTES => {
            let slot = crate::usermem::caller_slot();
            match crate::arch::slot_row(slot) {
                None => ENOTSUP, // the window that programs without an address space of their own share
                Some(row) if what == QUERY_CPU_NS => crate::progstat::cpu_ns(row) as i64,
                Some(_) => crate::usermem::peak(slot) as i64,
            }
        }
        _ => EINVAL,
    }
}
