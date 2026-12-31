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

/// All the things of one wait. The list of them stays in the program's memory.
pub trait Things {
    type Error;
    /// Look at each, write down what it is ready for, and say how many are ready for anything.
    fn look(&self) -> Result<usize, Self::Error>;
    /// Put the caller on the [`Watchers`] of each.
    fn watch(&self) -> Result<(), Self::Error>;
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

/// Wait until one of `things` is ready, at most `timeout` nanoseconds (`None`: for ever).
pub fn wait<T: Things>(things: &T, sleeper: &impl Sleeper, timeout: Option<u64>) -> Done<T::Error> {
    match things.look() {
        Ok(0) if timeout != Some(0) => {}
        Ok(n) => return Done::Ready(n),
        Err(e) => return Done::Failed(e),
    }
    // Past the clock's end is no limit at all.
    let until = timeout.and_then(|t| sleeper.now().checked_add(t));
    loop {
        let seen = sleeper.events();
        if let Err(e) = things.watch() {
            return Done::Failed(e);
        }
        match things.look() {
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

/// Who watches one thing: numbers below `64 * WORDS`, each once. Kept under the thing's own lock; it never allocates, so
/// the thing can change where nothing may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watchers<const WORDS: usize>([u64; WORDS]);

impl<const WORDS: usize> Watchers<WORDS> {
    pub const fn new() -> Self {
        Watchers([0; WORDS])
    }

    pub fn add(&mut self, who: usize) {
        self.0[who / 64] |= 1 << (who % 64);
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|w| *w == 0)
    }

    /// The thing has changed: all of them, to be counted and woken after its lock is let go. None is left.
    #[must_use]
    pub fn take(&mut self) -> Self {
        core::mem::replace(self, Self::new())
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..WORDS * 64).filter(|who| self.0[who / 64] >> (who % 64) & 1 != 0)
    }
}

impl<const WORDS: usize> Default for Watchers<WORDS> {
    fn default() -> Self {
        Self::new()
    }
}
