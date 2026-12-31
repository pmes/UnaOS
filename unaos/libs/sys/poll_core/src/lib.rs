// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! POLLCORE: waiting until one of several things is ready. The order of the steps is the whole matter:
//!
//! 1. look at all; if one is ready, that is the answer, and nobody was told anything;
//! 2. note the watcher's count of events, put the watcher on each thing's [`Watchers`], look again;
//! 3. sleep only if no event was counted since the note, until an event or the time limit; then from 2 again.
//!
//! An event is: change the thing, take its watchers, count one for each and wake it. So one that comes before the second
//! look is seen by it, and one that comes after it is counted, and the sleep does not begin.
//!
//! Nothing is held while asleep. A handle is looked up anew at each look, so a sleeper that is killed keeps no object
//! alive, and one that another thread closes meanwhile is the error it is. A watcher that is gone stays on a list until the
//! thing's next event, once: it is a plain name, and waking a name nobody has does nothing.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// One thing waited for. `ready` is written by [`wait`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub handle: u64,
    pub want: u32,
    pub ready: u32,
}

/// The things, by their handles.
pub trait Things {
    type Error;
    /// What of `want` would not wait now, and what is told unasked.
    fn ready(&self, handle: u64, want: u32) -> Result<u32, Self::Error>;
    /// Put the caller on the thing's [`Watchers`]; nothing for a thing that is always ready.
    fn watch(&self, handle: u64) -> Result<(), Self::Error>;
}

/// The caller: its count of events, its clock and its sleep.
pub trait Sleeper {
    /// The events counted so far.
    fn events(&self) -> u64;
    /// Nanoseconds, never less than before.
    fn now(&self) -> u64;
    /// Sleep unless an event was counted since `events` said `seen`, at the latest until `until`. It may come back early.
    /// `false`: the caller is being ended.
    fn sleep(&self, seen: u64, until: Option<u64>) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done<E> {
    /// So many are ready; 0 is the time limit.
    Ready(usize),
    /// The caller is being ended.
    Ended,
    Failed(E),
}

/// Wait until an item is ready, at most `timeout` nanoseconds (`None`: for ever).
pub fn wait<T: Things>(items: &mut [Item], things: &T, sleeper: &impl Sleeper, timeout: Option<u64>) -> Done<T::Error> {
    match look(items, things) {
        Ok(0) if timeout != Some(0) => {}
        Ok(n) => return Done::Ready(n),
        Err(e) => return Done::Failed(e),
    }
    // Past the clock's end is no limit at all.
    let until = timeout.and_then(|t| sleeper.now().checked_add(t));
    loop {
        let seen = sleeper.events();
        for i in items.iter() {
            if let Err(e) = things.watch(i.handle) {
                return Done::Failed(e);
            }
        }
        match look(items, things) {
            Ok(0) => {}
            Ok(n) => return Done::Ready(n),
            Err(e) => return Done::Failed(e),
        }
        if until.is_some_and(|u| sleeper.now() >= u) {
            return Done::Ready(0);
        }
        if !sleeper.sleep(seen, until) {
            return Done::Ended;
        }
    }
}

fn look<T: Things>(items: &mut [Item], things: &T) -> Result<usize, T::Error> {
    let mut n = 0;
    for i in items {
        i.ready = things.ready(i.handle, i.want)?;
        n += usize::from(i.ready != 0);
    }
    Ok(n)
}

/// Who watches one thing, each once. Kept under the thing's own lock.
#[derive(Debug, Default)]
pub struct Watchers<W>(Vec<W>);

impl<W: Copy + PartialEq> Watchers<W> {
    pub const fn new() -> Self {
        Watchers(Vec::new())
    }

    /// `false`: no memory for one more, and `w` is not on the list.
    #[must_use]
    pub fn add(&mut self, w: W) -> bool {
        if self.0.contains(&w) {
            return true;
        }
        let room = self.0.try_reserve(1).is_ok();
        if room {
            self.0.push(w);
        }
        room
    }

    /// The thing has changed: all of them, to be counted and woken after its lock is let go. The list is then empty.
    #[must_use]
    pub fn take(&mut self) -> Vec<W> {
        core::mem::take(&mut self.0)
    }
}
