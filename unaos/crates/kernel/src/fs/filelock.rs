// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NATIVEFILE: locks on open files, `SYS_FILE_LOCK`. They stop other lockers, never a read or a write, and nothing of them is on a disk.
//!
//! What is locked is the object that `openobj` pins, so a lock goes with its file through a rename or a removal. Who holds it is one
//! open object ([`Owner`]): all duplicates of a handle, in whatever program, are the same holder.
//!
//! A waiter has a place in the file's line and takes the lock itself when it finds that it may; nobody gives it to a sleeper, so one
//! that was killed can hold nothing. Its place goes with [`Owner::left`]. `LOCKS` is a leaf, held for a moment with interrupts off.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release, SeqCst}};

use una_abi::*;

use crate::arch::sched::{futex_wait, futex_wake, FutexWait};
use crate::fs::openobj::{MountKey, ObjKey, Pin};

/// The file: its mount, its number there, and its path where a volume has no numbers.
type File = (MountKey, u64, String);

#[derive(Default)]
struct Lock {
    /// Each holder once. More than one: all shared.
    held: Vec<u64>,
    exclusive: bool,
    line: VecDeque<Place>,
}

struct Place {
    task: u64,
    exclusive: bool,
}

impl Lock {
    /// May `owner` have it, for all that is held by others?
    fn free_for(&self, owner: u64, exclusive: bool) -> bool {
        !((exclusive || self.exclusive) && self.held.iter().any(|h| *h != owner))
    }
    fn take(&mut self, owner: u64, exclusive: bool) -> Result<(), i64> {
        if !self.held.contains(&owner) {
            self.held.try_reserve(1).map_err(|_| ENOMEM)?;
            self.held.push(owner);
        }
        self.exclusive = exclusive;
        Ok(())
    }
    /// Is nobody before `task` whom it has to let go first? Shared askers go together.
    fn turn_of(&self, task: u64, exclusive: bool) -> bool {
        self.line.iter().take_while(|p| p.task != task).all(|p| !exclusive && !p.exclusive)
    }
    fn give_up(&mut self, owner: u64) -> bool {
        let n = self.held.len();
        self.held.retain(|h| *h != owner);
        self.exclusive &= !self.held.is_empty();
        self.held.len() != n
    }
}

static LOCKS: crate::sync::Mutex<BTreeMap<File, Lock>> = crate::sync::Mutex::new(BTreeMap::new());

/// `f` on the file's lock; one that nobody holds or waits for is not kept.
fn on<R>(file: &File, f: impl FnOnce(&mut Lock) -> R) -> R {
    let file = file.clone();
    crate::arch::without_interrupts(|| {
        let mut t = LOCKS.lock();
        let l = t.entry(file.clone()).or_default();
        let r = f(l);
        if l.held.is_empty() && l.line.is_empty() {
            t.remove(&file);
        }
        r
    })
}

/// What sleepers wait on: it moves when a lock may have become free. Files may share one; a sleeper looks again.
static MOVED: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];

fn word(file: &File) -> &'static AtomicU32 {
    &MOVED[(file.1.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as usize]
}
fn key(w: &'static AtomicU32) -> u64 {
    crate::futex::kernel_key(w.as_ptr() as *const u8)
}
fn moved(file: &File) {
    let w = word(file);
    w.fetch_add(1, SeqCst);
    futex_wake(key(w), usize::MAX);
}

/// One open object, as a holder.
pub struct Owner {
    id: u64,
    /// It has asked for a lock at least once.
    asked: AtomicBool,
}

/// A place in the line, given back however the wait ends.
struct InLine<'a>(&'a File, u64);
impl Drop for InLine<'_> {
    fn drop(&mut self) {
        leave(self.0, self.1);
    }
}

fn leave(file: &File, task: u64) {
    let was = on(file, |l| {
        let n = l.line.len();
        l.line.retain(|p| p.task != task);
        l.line.len() != n
    });
    if was {
        moved(file); // who stood behind it may go now
    }
}

impl Owner {
    pub fn new() -> Owner {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Owner { id: NEXT.fetch_add(1, Relaxed), asked: AtomicBool::new(false) }
    }

    fn file(pin: &Pin) -> File {
        match &pin.key {
            ObjKey::Native(id) => (pin.mk, *id, String::new()),
            ObjKey::Fat { serial, .. } => (pin.mk, *serial, String::new()),
            ObjKey::Path(p) => (pin.mk, 0, p.clone()),
        }
    }

    /// `SYS_FILE_LOCK`.
    pub fn ask(&self, pin: &Pin, op: u64) -> Result<(), i64> {
        let file = Self::file(pin);
        let (exclusive, wait) = match op {
            FILE_LOCK_SHARED => (false, true),
            FILE_LOCK_EXCLUSIVE => (true, true),
            FILE_LOCK_TRY_SHARED => (false, false),
            FILE_LOCK_TRY_EXCLUSIVE => (true, false),
            FILE_LOCK_UNLOCK => {
                self.give_up(&file);
                return Ok(());
            }
            _ => return Err(EINVAL),
        };
        self.asked.store(true, Release);
        let task = crate::handle::me();
        // At once: it is free, and whoever waits comes first, but for a holder and for a try. `Some(eased)`: taken.
        let at_once = on(&file, |l| {
            let holds = l.held.contains(&self.id);
            if l.free_for(self.id, exclusive) && (!wait || holds || l.turn_of(task, exclusive)) {
                let eased = holds && l.exclusive && !exclusive;
                return l.take(self.id, exclusive).map(|()| Some(eased));
            }
            if !wait {
                return Err(EAGAIN);
            }
            l.line.try_reserve(1).map_err(|_| ENOMEM)?;
            l.line.push_back(Place { task, exclusive });
            Ok(None)
        })?;
        match at_once {
            Some(true) => return Ok(moved(&file)),
            Some(false) => return Ok(()),
            None => {}
        }
        let _place = InLine(&file, task);
        // Two that hold it shared and both want it alone would wait for each other: a waiter holds nothing.
        self.give_up(&file);
        let w = word(&file);
        loop {
            let seen = w.load(SeqCst);
            let mine = on(&file, |l| {
                if !(l.free_for(self.id, exclusive) && l.turn_of(task, exclusive)) {
                    return Ok(false);
                }
                l.take(self.id, exclusive).map(|()| true)
            })?;
            if mine {
                return Ok(());
            }
            if let FutexWait::Killed | FutexWait::NoTask = futex_wait(key(w), w.as_ptr() as u64, seen) {
                return Err(EAGAIN); // the program is ending: nobody sees it
            }
        }
    }

    fn give_up(&self, file: &File) {
        if on(file, |l| l.give_up(self.id)) {
            moved(file);
        }
    }

    /// `task` was ended inside a call on the object.
    pub fn left(&self, pin: &Pin, task: u64) {
        if self.asked.load(Acquire) {
            leave(&Self::file(pin), task);
        }
    }

    /// The object is closed.
    pub fn closed(&self, pin: &Pin) {
        if self.asked.load(Acquire) {
            self.give_up(&Self::file(pin));
        }
    }
}

/// Holders and waiters of all files now.
pub fn count() -> (usize, usize) {
    crate::arch::without_interrupts(|| LOCKS.lock().values().fold((0, 0), |n, l| (n.0 + l.held.len(), n.1 + l.line.len())))
}
