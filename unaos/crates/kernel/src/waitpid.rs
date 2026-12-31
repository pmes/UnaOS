//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; B521 RING3EXEC: how a program ended, kept for the program that started it: SYS_WAIT_PID)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! WAITPID: the records SYS_WAIT_PID reads (una-abi's WAITPID block). One record per child a ring-3 program starts with
//! SYS_SPAWN_PATH. They are kept apart from the process table (`PROCS`), whose rows are reused as soon as a program ended.
//!
//! A program is named by its [`Tenant`]: the address space's row (x86_64: the slot; aarch64: the ASID) and the row's
//! generation, which moves when the address space is freed. The pair never names a second program.
//!
//! A record's life, all of it driven by the arch's syscall layer:
//! * [`open`] before the spawn (memory is asked for in the parent's name; none = -ENOMEM and nothing is started), [`bind`]
//!   once the child's address space exists and [`named`] once it has a pid, both before it can run; [`cancel`] if the spawn
//!   failed.
//! * [`note`] when the child's end is known: its SYS_EXIT value, its fault, or a kill. The first note stands.
//! * [`ended`] when the child's last thread is gone and its address space is free again. That wakes the parent's sleepers.
//! * It is freed by [`collect`], or by [`parent_gone`] when the parent's own address space is torn down. A parent that
//!   never collects holds one record per child, charged to its memory budget, so memory is the only bound.
//!
//! Pids are not reused at all: a task id comes from a 64-bit counter that only goes up (`NEXT_TID`, both arches).
//!
//! Lock: `RECORDS` is a leaf, always taken with interrupts masked, and never held across an allocation, a free or a wake.

use crate::arch::sched::{Park, Semaphore};
use crate::procslot::{SlotVec, ROW_ID_MAX};
use crate::sync::Mutex;
use crate::usermem::{self, Ask, Pool, What, Why};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};

/// A program for its whole life: (row, generation).
pub type Tenant = (usize, u64);

struct Record {
    token: u64,
    parent: Tenant,
    child: Option<Tenant>,
    /// 0 until the child has one; it matches no caller's pid.
    pid: u64,
    /// How the child ended, once known.
    how: Option<(u32, u64)>,
    /// Its processor time in ns and the most bytes it had charged at once, from its address space's end on.
    used: (u64, u64),
    /// The child is gone; `how` stands.
    over: bool,
    /// Whose memory budget holds this record: the parent's slot and its charge generation.
    slot: usize,
    sgen: u64,
    next: Option<Box<Record>>,
}
const RECORD_BYTES: u64 = core::mem::size_of::<Record>() as u64;

static RECORDS: Mutex<Option<Box<Record>>> = Mutex::new(None);
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

/// Where a program's threads sleep in SYS_WAIT_PID: one queue a row, born with its capacity.
fn queue() -> Semaphore {
    let s = Semaphore::new(0);
    s.init();
    s
}
#[cfg(target_arch = "x86_64")]
static SLEEPERS: SlotVec<Semaphore> = SlotVec::new(queue, Semaphore::new(0));
#[cfg(not(target_arch = "x86_64"))]
static SLEEPERS: SlotVec<Semaphore> = SlotVec::new_asid(queue, Semaphore::new(0));

static LIVE: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static PARKS: AtomicU64 = AtomicU64::new(0);

/// `tests waitpid`: records now, records freed because the parent ended first, sleeps begun in the call.
pub struct Counts {
    pub live: u64,
    pub dropped: u64,
    pub parks: u64,
}
pub fn counts() -> Counts {
    Counts { live: LIVE.load(Ordering::Acquire), dropped: DROPPED.load(Ordering::Acquire), parks: PARKS.load(Ordering::Acquire) }
}

fn with<R>(f: impl FnOnce(&mut Option<Box<Record>>) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut RECORDS.lock()))
}

fn find(head: &mut Option<Box<Record>>, hit: impl Fn(&Record) -> bool) -> Option<&mut Record> {
    let mut at = head.as_deref_mut();
    while let Some(r) = at {
        if hit(r) {
            return Some(r);
        }
        at = r.next.as_deref_mut();
    }
    None
}

/// Unlink every record `hit` names and hand them back as a chain.
fn unlink(head: &mut Option<Box<Record>>, hit: impl Fn(&Record) -> bool) -> Option<Box<Record>> {
    let mut out = None;
    let mut rest = head.take();
    let mut tail = head;
    while let Some(mut r) = rest {
        rest = r.next.take();
        if hit(&r) {
            r.next = out;
            out = Some(r);
        } else {
            tail = &mut tail.insert(r).next;
        }
    }
    out
}

/// Free a chain [`unlink`] took out, one by one (a chain's own drop would recurse). The count of what it held.
fn free(mut chain: Option<Box<Record>>) -> u64 {
    let mut n = 0;
    while let Some(mut r) = chain {
        chain = r.next.take();
        usermem::release_from(r.slot, r.sgen, Pool::Heap, What::Table, RECORD_BYTES);
        LIVE.fetch_sub(1, Ordering::AcqRel);
        n += 1;
    }
    n
}

/// A record for a child the calling program `parent` is about to start. Its token, or -errno.
pub fn open(parent: Tenant) -> Result<u64, i64> {
    let slot = usermem::caller_slot();
    let grant = usermem::ask(Ask { slot, pool: Pool::Heap, bytes: RECORD_BYTES, kernel_extra: 0, limit: u64::MAX, what: What::Table })
        .map_err(usermem::refuse)?;
    // SAFETY: `Record` is not zero-sized; a null answer is handled below.
    let p = unsafe { alloc::alloc::alloc(core::alloc::Layout::new::<Record>()) } as *mut Record;
    if p.is_null() {
        return Err(usermem::refuse_after(grant, Why::Heap, What::Table));
    }
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    let r = Record { token, parent, child: None, pid: 0, how: None, used: (0, 0), over: false, slot, sgen: grant.sgen(), next: None };
    // SAFETY: `p` is a fresh allocation of `Record`'s own layout from the global allocator, written before it is owned.
    let mut r = unsafe {
        p.write(r);
        Box::from_raw(p)
    };
    usermem::commit(grant);
    LIVE.fetch_add(1, Ordering::AcqRel);
    with(|head| {
        r.next = head.take();
        *head = Some(r);
    });
    Ok(token)
}

/// The child exists and has not run yet.
pub fn bind(token: u64, child: Tenant) {
    let parent = with(|h| {
        find(h, |r| r.token == token).map(|r| {
            r.child = Some(child);
            r.parent
        })
    });
    crate::stop::starts(child, parent);
}

/// The child's pid is `pid`; it has not run yet.
pub fn named(token: u64, pid: u64) {
    let child = with(|h| {
        find(h, |r| r.token == token).and_then(|r| {
            r.pid = pid;
            r.child
        })
    });
    if let Some(c) = child {
        crate::stop::named(c, pid);
    }
}

/// The spawn failed: there is no child.
pub fn cancel(token: u64) {
    free(with(|h| unlink(h, |r| r.token == token)));
}

/// The row generation + 1 whose program already said how it ends.
static SAID: [AtomicU64; ROW_ID_MAX + 1] = [const { AtomicU64::new(0) }; ROW_ID_MAX + 1];

/// Is this the first end `who` comes to? Two threads of one program can both call SYS_EXIT, or fault; one of them is it.
pub fn first_end(who: Tenant) -> bool {
    SAID[who.0].swap(who.1 + 1, Ordering::AcqRel) != who.1 + 1
}

/// `child` ends this way. The first note stands.
pub fn note(child: Tenant, kind: u32, code: u64) {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    with(|h| {
        if let Some(r) = find(h, |r| r.child == Some(child) && !r.over) {
            r.how.get_or_insert((kind, code));
        }
    });
}

/// `child`'s address space is free: its record is complete, and its parent's sleepers look again. A program whose last
/// thread left by SYS_THREAD_EXIT said nothing about its end; it ended by itself, with 0.
pub fn ended(child: Tenant) {
    let parent = with(|h| {
        find(h, |r| r.child == Some(child) && !r.over).map(|r| {
            r.how.get_or_insert((una_abi::WAIT_EXITED, 0));
            r.over = true;
            r.parent.0
        })
    });
    if let Some(q) = parent.and_then(|row| SLEEPERS.peek(row)) {
        q.wake_all();
    }
}

/// `parent`'s address space is being torn down: nobody can ask for its children any more, and what it used itself is known.
pub fn parent_gone(parent: Tenant) {
    let used = crate::progstat::take(parent.0);
    with(|h| {
        if let Some(r) = find(h, |r| r.child == Some(parent) && !r.over) {
            r.used = used;
        }
    });
    crate::stop::gone(parent);
    let n = free(with(|h| unlink(h, |r| r.parent == parent)));
    DROPPED.fetch_add(n, Ordering::AcqRel);
}

/// What `parent` may know of `pid`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// No uncollected child of the caller has that pid.
    NotMine,
    Running,
    /// How: the kind and the code. What it used: processor time in ns, bytes at the most.
    Ended(u32, u64, (u64, u64)),
}

pub fn look(parent: Tenant, pid: u64) -> Look {
    with(|h| match find(h, |r| r.pid == pid && pid != 0 && r.parent == parent) {
        None => Look::NotMine,
        Some(Record { over: true, how: Some((kind, code)), used, .. }) => Look::Ended(*kind, *code, *used),
        Some(_) => Look::Running,
    })
}

/// The running child of `parent` with that pid.
pub fn child(parent: Tenant, pid: u64) -> Option<Tenant> {
    with(|h| find(h, |r| r.pid == pid && pid != 0 && r.parent == parent && !r.over).and_then(|r| r.child))
}

/// Take `pid`'s finished record. `false` = another thread of the caller took it first.
pub fn collect(parent: Tenant, pid: u64) -> bool {
    free(with(|h| unlink(h, |r| r.pid == pid && pid != 0 && r.parent == parent && r.over))) != 0
}

/// Sleep until `pid` is no longer a running child of the calling program `parent`, or another child of it ended.
/// The look is made under the queue's lock, which [`ended`] takes to wake it, so an end is never slept through.
pub fn park(parent: Tenant, pid: u64) -> Park {
    SLEEPERS[parent.0].park_unless(|| {
        let running = look(parent, pid) == Look::Running;
        PARKS.fetch_add(running as u64, Ordering::AcqRel);
        !running
    })
}

/// A kill was armed: the sleepers it names go back to the scheduler, which ends them. How many.
pub fn wake_killed() -> u32 {
    (0..SLEEPERS.hwm()).filter_map(|i| SLEEPERS.peek(i)).map(|q| q.wake_killed()).sum()
}

/// `SYS_WAIT_PID`'s record as the caller reads it: a `WaitUsage`, whose first [`record_len`] bytes are written.
pub fn bytes(kind: u32, code: u64, used: (u64, u64)) -> [u8; core::mem::size_of::<una_abi::WaitUsage>()] {
    use core::mem::offset_of;
    use una_abi::{WaitStatus, WaitUsage};
    let mut b = [0; core::mem::size_of::<WaitUsage>()];
    b[offset_of!(WaitStatus, kind)..][..4].copy_from_slice(&kind.to_le_bytes());
    b[offset_of!(WaitStatus, code)..][..8].copy_from_slice(&code.to_le_bytes());
    b[offset_of!(WaitUsage, cpu_ns)..][..8].copy_from_slice(&used.0.to_le_bytes());
    b[offset_of!(WaitUsage, peak_bytes)..][..8].copy_from_slice(&used.1.to_le_bytes());
    b
}
/// How much of it a call with `flags` asked for.
pub fn record_len(flags: u64) -> usize {
    if flags & una_abi::WAIT_USAGE != 0 { core::mem::size_of::<una_abi::WaitUsage>() } else { core::mem::size_of::<una_abi::WaitStatus>() }
}
