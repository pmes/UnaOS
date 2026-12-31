// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! POLLCORE's steps one by one against a scripted world, then with real threads.
use poll_core::{Done, Sleeper, Things, Watchers, wait};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const READ: u32 = 1;
const END: u32 = 4;

/// Handles 0.. with their ready bits; `script` is what happens at each step, by its number.
#[derive(Default)]
struct World {
    bits: RefCell<Vec<Option<u32>>>,
    log: RefCell<Vec<&'static str>>,
    events: Cell<u64>,
    clock: Cell<u64>,
    script: RefCell<Vec<(usize, usize, Option<u32>)>>,
    end_at_sleep: bool,
}

impl World {
    fn of(bits: &[u32]) -> World {
        World { bits: RefCell::new(bits.iter().map(|b| Some(*b)).collect()), ..World::default() }
    }
    /// At step `at` handle `h` becomes `to`, which is an event.
    fn then(self, at: usize, h: usize, to: Option<u32>) -> World {
        self.script.borrow_mut().push((at, h, to));
        self
    }
    fn step(&self, what: &'static str) {
        self.log.borrow_mut().push(what);
        let n = self.log.borrow().len();
        for &(_, h, to) in self.script.borrow().iter().filter(|s| s.0 == n) {
            self.bits.borrow_mut()[h] = to;
            self.events.set(self.events.get() + 1);
        }
    }
    fn run(&self, want: &[(u64, u32)], timeout: Option<u64>) -> (Done<&'static str>, Vec<u32>) {
        let asked = Asked { w: self, want, ready: RefCell::new(vec![99; want.len()]) };
        let done = wait(&asked, self, timeout);
        (done, asked.ready.into_inner())
    }
}

struct Asked<'a> {
    w: &'a World,
    want: &'a [(u64, u32)],
    ready: RefCell<Vec<u32>>,
}

impl Things for Asked<'_> {
    type Error = &'static str;
    fn look(&self) -> Result<usize, &'static str> {
        for (i, &(h, want)) in self.want.iter().enumerate() {
            let r = self.w.bits.borrow().get(h as usize).copied().flatten().ok_or("closed").map(|b| b & (want | END));
            self.w.step("look");
            self.ready.borrow_mut()[i] = r?;
        }
        Ok(self.ready.borrow().iter().filter(|r| **r != 0).count())
    }
    fn watch(&self) -> Result<(), &'static str> {
        for &(h, _) in self.want {
            self.w.step("watch");
            self.w.bits.borrow().get(h as usize).copied().flatten().ok_or("closed")?;
        }
        Ok(())
    }
}

impl Sleeper for World {
    fn events(&self) -> u64 {
        self.events.get()
    }
    fn now(&self) -> u64 {
        self.clock.get()
    }
    fn sleep(&self, seen: u64, until: Option<u64>) -> bool {
        if self.events.get() != seen {
            self.step("no sleep");
            return true;
        }
        self.step("sleep");
        if self.events.get() == seen {
            self.clock.set(until.expect("asleep for ever"));
        }
        !self.end_at_sleep
    }
}

#[test]
fn ready_at_the_first_look_tells_nobody() {
    let w = World::of(&[0, READ, READ]);
    assert_eq!(w.run(&[(0, READ), (1, READ), (2, READ)], None), (Done::Ready(2), vec![0, 1, 1]));
    assert_eq!(*w.log.borrow(), ["look"; 3]);
}

#[test]
fn no_time_is_one_look() {
    let w = World::of(&[0]);
    assert_eq!(w.run(&[(0, READ)], Some(0)), (Done::Ready(0), vec![0]));
    assert_eq!(*w.log.borrow(), ["look"]);
}

#[test]
fn an_event_at_any_step_is_not_slept_through() {
    // Steps without it: look, watch, look, sleep.
    for at in 1..=4 {
        let w = World::of(&[0]).then(at, 0, Some(READ));
        assert_eq!(w.run(&[(0, READ)], None), (Done::Ready(1), vec![READ]), "event at step {at}");
    }
}

#[test]
fn an_event_that_is_not_the_one_sleeps_again() {
    let w = World::of(&[0, 0]).then(6, 1, Some(2)).then(12, 0, Some(READ));
    assert_eq!(w.run(&[(0, READ), (1, READ)], None), (Done::Ready(1), vec![READ, 0]));
}

#[test]
fn the_end_is_told_unasked() {
    let w = World::of(&[0]).then(4, 0, Some(END));
    assert_eq!(w.run(&[(0, READ)], None), (Done::Ready(1), vec![END]));
}

#[test]
fn the_time_limit_is_a_last_look_and_0() {
    let w = World::of(&[0]);
    assert_eq!(w.run(&[(0, READ)], Some(50)), (Done::Ready(0), vec![0]));
    assert_eq!((w.clock.get(), *w.log.borrow().last().unwrap()), (50, "look"));
    assert_eq!(World::of(&[]).run(&[], Some(7)).0, Done::Ready(0));
}

#[test]
fn a_limit_past_the_end_of_the_clock_is_none() {
    let w = World::of(&[0]).then(4, 0, Some(READ));
    w.clock.set(10);
    assert_eq!(w.run(&[(0, READ)], Some(u64::MAX - 5)).0, Done::Ready(1));
}

#[test]
fn a_handle_that_is_or_gets_closed_is_the_error() {
    assert_eq!(World::of(&[READ]).run(&[(0, READ), (5, READ)], None).0, Done::Failed("closed"));
    for at in 1..=4 {
        let w = World::of(&[0]).then(at, 0, None);
        assert_eq!(w.run(&[(0, READ)], None).0, Done::Failed("closed"), "closed at step {at}");
    }
}

#[test]
fn a_caller_that_is_ended_comes_back() {
    let w = World { end_at_sleep: true, ..World::of(&[0]) };
    assert_eq!(w.run(&[(0, READ)], Some(9)).0, Done::Ended);
}

#[test]
fn a_watcher_is_on_the_list_once() {
    let mut l = Watchers::<3>::new();
    for who in [128, 3, 64, 3] {
        l.add(who);
    }
    assert_eq!(l.take().iter().collect::<Vec<_>>(), [3, 64, 128]);
    assert!(l.is_empty() && l.take().iter().next().is_none());
}

/// Counters that others raise; a poller takes one when it is above 0.
struct Real {
    things: Vec<Mutex<(u32, Watchers<1>)>>,
    sleepers: Vec<(AtomicU64, Mutex<()>, Condvar)>,
    start: Instant,
}

/// A poller and the things it waits for.
struct Me<'a>(&'a Real, usize, &'a [usize]);

impl Real {
    fn give(&self, h: usize) {
        let who = {
            let mut t = self.things[h].lock().unwrap();
            t.0 += 1;
            t.1.take()
        };
        for w in who.iter() {
            let s = &self.sleepers[w];
            let _g = s.1.lock().unwrap();
            s.0.fetch_add(1, SeqCst);
            s.2.notify_all();
        }
    }
}

impl Things for Me<'_> {
    type Error = ();
    fn look(&self) -> Result<usize, ()> {
        Ok(self.2.iter().filter(|h| self.0.things[**h].lock().unwrap().0 > 0).count())
    }
    fn watch(&self) -> Result<(), ()> {
        self.2.iter().for_each(|h| self.0.things[*h].lock().unwrap().1.add(self.1));
        Ok(())
    }
}

impl Sleeper for Me<'_> {
    fn events(&self) -> u64 {
        self.0.sleepers[self.1].0.load(SeqCst)
    }
    fn now(&self) -> u64 {
        self.0.start.elapsed().as_nanos() as u64
    }
    fn sleep(&self, seen: u64, _: Option<u64>) -> bool {
        let s = &self.0.sleepers[self.1];
        let g = s.1.lock().unwrap();
        // Ten seconds stand for "for ever": a wake that was lost.
        let (_g, late) = s.2.wait_timeout_while(g, Duration::from_secs(10), |_| s.0.load(SeqCst) == seen).unwrap();
        assert!(!late.timed_out(), "a wake was lost");
        true
    }
}

#[test]
fn threads_that_give_and_threads_that_poll_lose_no_wake() {
    const EACH: u32 = 20_000;
    let r = Arc::new(Real {
        things: (0..3).map(|_| Mutex::new((0, Watchers::new()))).collect(),
        sleepers: (0..2).map(|_| (AtomicU64::new(0), Mutex::new(()), Condvar::new())).collect(),
        start: Instant::now(),
    });
    let givers: Vec<_> = (0..3).map(|h| { let r = r.clone(); thread::spawn(move || (0..EACH).for_each(|_| r.give(h))) }).collect();
    // One poller waits for one thing, the other for two at once.
    let poller = |me: usize, mine: &'static [usize]| {
        let r = r.clone();
        thread::spawn(move || {
            let mut left = EACH * mine.len() as u32;
            while left > 0 {
                let me = Me(&r, me, mine);
                assert!(matches!(wait(&me, &me, None), Done::Ready(1..)));
                for h in mine {
                    left -= std::mem::take(&mut r.things[*h].lock().unwrap().0);
                }
            }
        })
    };
    let pollers = [poller(0, &[0]), poller(1, &[1, 2])];
    givers.into_iter().chain(pollers).for_each(|t| t.join().unwrap());
}
