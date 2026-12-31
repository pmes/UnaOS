// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVETHREADS: where tasks wait on an address; no preference, no store)
//! NATIVETHREADS — the wait table behind `SYS_FUTEX`, `SYS_FUTEX_WAIT_FOR`, the input ring and `SYS_THREAD_JOIN`, one for
//! both arches. Each `sched.rs` owns the table and the switch away; the lists, the locks and the time limits are here.
//!
//! A key hashes to one bucket and many keys may share it: every waiter carries its own key and deadline. The list runs
//! through the tasks themselves ([`Link`]), so waiting allocates nothing and no number of waiters is too many.
//!
//! Lost wakes: a waiter compares the user's word under the bucket lock and keeps the lock across its switch away; the
//! scheduler puts it on the list and then unlocks ([`finish_park`]). A waker takes the same lock.
//! Lost deadlines: a waiter lowers [`Table::next`] under that lock before it switches. [`Table::take_due`] first resets
//! `next`, then visits every bucket under its lock and puts back the earliest deadline it leaves behind. A waiter that
//! lowered `next` before the reset still holds its bucket or is on the list, so the visit sees it.
//!
//! Every call here is made with interrupts masked. A woken task is handed on after the bucket is unlocked: the run-queue
//! lock never nests under a bucket's.

use alloc::boxed::Box;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};

const BUCKETS: usize = 256;
/// No deadline.
pub const NEVER: u64 = u64::MAX;
/// Tries before a bucket counts as stuck (its holder is off its core and not coming back).
const STALL_SPINS: u64 = 1 << 26;

/// A task's place in the table.
pub struct Link<T> {
    key: u64,
    /// `arch::ms()` at which the wait is over.
    until: u64,
    /// The wait ended because `until` came.
    late: bool,
    next: Option<Box<T>>,
}

impl<T> Link<T> {
    pub const fn new() -> Self {
        Link { key: 0, until: NEVER, late: false, next: None }
    }
    /// Before the switch away, under the bucket's lock.
    pub fn set(&mut self, key: u64, until: u64) {
        self.key = key;
        self.until = until;
        self.late = false;
    }
    pub fn late(&self) -> bool {
        self.late
    }
}

/// What the table asks of an arch's task.
pub trait Parks: Sized {
    fn link(&self) -> &Link<Self>;
    fn link_mut(&mut self) -> &mut Link<Self>;
    /// Who takes a bucket's lock: `(core + 1) << 32 | task`.
    fn me() -> u64;
    /// A bucket has been locked past every honest hold; said once per try, then the spin goes on.
    fn stalled(bucket: usize, holder: u64);
}

pub struct Bucket<T> {
    locked: AtomicBool,
    /// [`Parks::me`] of the holder. Of use only while `locked`.
    holder: AtomicU64,
    head: UnsafeCell<Option<Box<T>>>,
}
// SAFETY: `head` is touched only under `locked`; `T` moves between cores as every task does.
unsafe impl<T: Send> Sync for Bucket<T> {}

pub struct Table<T: 'static> {
    rows: [Bucket<T>; BUCKETS],
    /// No waiter's deadline is earlier than this.
    next: AtomicU64,
}

/// A locked bucket.
pub struct Held<'a, T: Parks>(&'a Bucket<T>);

impl<T: Parks> Held<'_, T> {
    /// The lock stays taken; [`finish_park`] on the scheduler's stack gives it back.
    pub fn keep(self) -> u64 {
        let at = self.0 as *const Bucket<T> as u64;
        core::mem::forget(self);
        at
    }
    fn head(&mut self) -> &mut Option<Box<T>> {
        // SAFETY: the lock is held, and `&mut self` is the only borrow.
        unsafe { &mut *self.0.head.get() }
    }
}
impl<T: Parks> Drop for Held<'_, T> {
    fn drop(&mut self) {
        self.0.locked.store(false, Release);
    }
}

/// Where a list ends.
fn tail<T: Parks>(head: &mut Option<Box<T>>) -> &mut Option<Box<T>> {
    let mut at = head;
    while at.is_some() {
        at = &mut at.as_mut().unwrap().link_mut().next;
    }
    at
}

/// Unlink up to `n` waiters `f` picks, oldest first, onto a list of their own.
fn pick<T: Parks>(head: &mut Option<Box<T>>, n: usize, f: &dyn Fn(&T) -> bool) -> (Option<Box<T>>, usize) {
    let (mut out, mut taken) = (None, 0);
    let mut end = &mut out;
    let mut at = head;
    while taken < n {
        let Some(mut t) = at.take() else { break };
        let rest = t.link_mut().next.take();
        if f(&t) {
            *at = rest;
            end = &mut end.insert(t).link_mut().next;
            taken += 1;
        } else {
            t.link_mut().next = rest;
            at = &mut at.insert(t).link_mut().next;
        }
    }
    (out, taken)
}

fn hand_on<T: Parks>(mut list: Option<Box<T>>, ready: fn(Box<T>)) {
    while let Some(mut t) = list {
        list = t.link_mut().next.take();
        ready(t);
    }
}

/// The scheduler's half of a wait: `task` has switched away and `bucket` (from [`Held::keep`]) is still locked.
///
/// # Safety
/// `bucket` came from `keep` on this core for this task, and nothing has unlocked it since.
pub unsafe fn finish_park<T: Parks>(bucket: u64, task: Box<T>) {
    // SAFETY: the caller's.
    let mut b = Held(unsafe { &*(bucket as *const Bucket<T>) });
    *tail(b.head()) = Some(task);
}

impl<T: Parks> Table<T> {
    pub const fn new() -> Self {
        Table {
            rows: [const { Bucket { locked: AtomicBool::new(false), holder: AtomicU64::new(0), head: UnsafeCell::new(None) } }; BUCKETS],
            next: AtomicU64::new(NEVER),
        }
    }

    fn lock(&self, i: usize) -> Held<'_, T> {
        let b = &self.rows[i];
        let mut spins = 0u64;
        while b.locked.swap(true, Acquire) {
            spins += 1;
            if spins == STALL_SPINS {
                T::stalled(i, b.holder.load(Relaxed));
            }
            core::hint::spin_loop();
        }
        b.holder.store(T::me(), Relaxed);
        Held(b)
    }

    fn row(key: u64) -> usize {
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize % BUCKETS
    }

    /// The bucket of `key`, locked.
    pub fn hold(&self, key: u64) -> Held<'_, T> {
        self.lock(Self::row(key))
    }

    /// A waiter, holding its bucket, will want waking at `until`.
    pub fn arm(&self, until: u64) {
        self.next.fetch_min(until, SeqCst);
    }

    /// No waiter's time is up before this ([`NEVER`]: none has a limit).
    pub fn next(&self) -> u64 {
        self.next.load(Relaxed)
    }

    /// Wake up to `n` waiters on `key`, oldest first; how many there were.
    pub fn wake(&self, key: u64, n: usize, ready: fn(Box<T>)) -> usize {
        let (list, woken) = pick(self.hold(key).head(), n, &|t| t.link().key == key);
        hand_on(list, ready);
        woken
    }

    /// Wake every waiter `which` names, whatever it waits on.
    pub fn evict(&self, which: fn(&T) -> bool, ready: fn(Box<T>)) -> usize {
        let mut n = 0;
        for i in 0..BUCKETS {
            let (list, woken) = pick(self.lock(i).head(), usize::MAX, &which);
            hand_on(list, ready);
            n += woken;
        }
        n
    }

    /// Wake every waiter whose time is up. One load while none is.
    #[inline]
    pub fn take_due(&self, now: u64, ready: fn(Box<T>)) {
        if self.next.load(Relaxed) <= now {
            self.take_due_now(now, ready);
        }
    }

    #[cold]
    fn take_due_now(&self, now: u64, ready: fn(Box<T>)) {
        if self.next.swap(NEVER, SeqCst) == NEVER {
            return; // another core has it
        }
        for i in 0..BUCKETS {
            let mut b = self.lock(i);
            let (mut list, _) = pick(b.head(), usize::MAX, &|t| t.link().until <= now);
            let mut left = NEVER;
            let mut at = b.head().as_ref();
            while let Some(t) = at {
                left = left.min(t.link().until);
                at = t.link().next.as_ref();
            }
            self.next.fetch_min(left, SeqCst);
            drop(b);
            let mut at = list.as_mut();
            while let Some(t) = at {
                t.link_mut().late = true;
                at = t.link_mut().next.as_mut();
            }
            hand_on(list, ready);
        }
    }

    /// Waiters now: all of them, or those on `key`.
    pub fn parked(&self, key: Option<u64>) -> usize {
        let mut n = 0;
        for i in 0..BUCKETS {
            if key.is_some_and(|k| Self::row(k) != i) {
                continue;
            }
            let mut b = self.lock(i);
            let mut at = b.head().as_ref();
            while let Some(t) = at {
                n += key.is_none_or(|k| t.link().key == k) as usize;
                at = t.link().next.as_ref();
            }
        }
        n
    }
}

/// A wait queue's sleepers, oldest first. The list runs through the tasks themselves ([`Link`]; a task sleeps in one place
/// at a time), so a sleeper costs no memory and there is no number of them that is too many. The queue's lock guards it.
pub struct Line<T> {
    head: Option<Box<T>>,
    /// The last task of `head`'s list, null while it is empty.
    last: *mut T,
    len: usize,
}
// SAFETY: `last` points into `head`'s own list, which moves with it.
unsafe impl<T: Send> Send for Line<T> {}

impl<T: Parks> Line<T> {
    pub const fn new() -> Self {
        Line { head: None, last: core::ptr::null_mut(), len: 0 }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn push_back(&mut self, mut t: Box<T>) {
        t.link_mut().next = None;
        let at: *mut T = &mut *t;
        if self.last.is_null() {
            self.head = Some(t);
        } else {
            // SAFETY: `last` is the live last task of this list, and `&mut self` is the only way to it.
            unsafe { (*self.last).link_mut().next = Some(t) };
        }
        self.last = at;
        self.len += 1;
    }
    pub fn pop_front(&mut self) -> Option<Box<T>> {
        self.take_first(&|_| true)
    }
    /// Unlink the oldest sleeper `f` picks.
    pub fn take_first(&mut self, f: &dyn Fn(&T) -> bool) -> Option<Box<T>> {
        let mut before: *mut T = core::ptr::null_mut();
        let mut at = &mut self.head;
        while !f(at.as_deref()?) {
            let t = at.as_deref_mut()?;
            before = t;
            // SAFETY: `t` is a live task of this list; the pointer is `before`'s, taken again so that both can be kept.
            at = unsafe { &mut (*before).link_mut().next };
        }
        let mut t = at.take()?;
        *at = t.link_mut().next.take();
        if at.is_none() {
            self.last = before;
        }
        self.len -= 1;
        Some(t)
    }
}

/// The key of a wait on a kernel word (a finished thread, an ended child). Bits 63 and 62: no user key and no input-ring
/// key has both.
pub fn kernel_key(word: *const u8) -> u64 {
    3 << 62 | (word as u64 & (u64::MAX >> 2))
}

/// `ns` from `now` on the millisecond clock, rounded up so that a wait is never short.
pub fn deadline(now: u64, ns: u64) -> u64 {
    if ns == una_abi::FUTEX_FOREVER { NEVER } else { now.saturating_add(ns.div_ceil(1_000_000)).saturating_add((ns != 0) as u64).min(NEVER - 1) }
}
