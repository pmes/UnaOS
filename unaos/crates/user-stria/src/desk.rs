// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CODECSIZE (LEDGER SR10639): an edit's pictures, decoded on another core as a film's are (ahead.rs). An edit has several decoders
// at once (a clip, the one it dissolves from, the layers under it, a clip's first picture for the tracks), so the worker sits at a
// DESK: each decoder has a [`Seat`], the window's thread asks at one for its next picture and goes on, and the worker makes what
// was asked for, one at a time.
//
// The window's thread waits a few milliseconds a pass at most ([`Desk::pass`]): most pictures are there by then. One that is not is
// asked for again at the next pass; keys, the pointer, the sound and the close are answered in between.
//
// GIVING UP a seat (a seek, an edit, another place under the playhead) stops the packet in work, and the decoder is dropped on the
// worker before anything new is made there: its memory is the next one's.
//
// OFFLINE (an export, the self-test) there is nobody to come back later: the asker waits, and leaves for Escape or the close.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::lock::Lock;
use crate::sys::{self, now_ms, sleep_ms};
use crate::{budget, input};

/// How long a pass of the window's loop may wait for pictures (ms).
const PASS_MS: u64 = 8;
/// `until`: the asker waits.
const OFFLINE: u64 = u64::MAX;
/// How long either thread looks for the other before it sleeps, and the worker's sleeps (ms).
const SPIN_MS: u64 = 1;
const REST_MS: [(u64, u64); 2] = [(50, 1), (u64::MAX, 4)];
/// The longest [`Desk::settle`] waits: the worker may be in a read of a disk that does not answer.
const SETTLE_MS: u64 = 4_000;

/// What is done at a seat, a piece at a time.
pub trait Work: Send {
    type Out: Send;
    fn next(&mut self) -> Self::Out;
}

/// One seat. `work` is out while the worker is at it.
struct Place<W: Work> {
    id: u64,
    /// After the ones that are not.
    low: bool,
    asked: bool,
    gone: bool,
    work: Option<Box<W>>,
    out: Option<W::Out>,
}

struct Board<W: Work> {
    places: Vec<Place<W>>,
    /// The seat the worker is at (0: none).
    at: u64,
    ids: u64,
}

/// `b` is held for a moment only, never while anything is decoded or dropped.
struct Shared<W: Work> {
    b: Lock<Board<W>>,
    stop: AtomicBool,
    /// The wall time (ms) an asker waits until.
    until: AtomicU64,
}

enum Turn<W: Work> {
    Drop(Place<W>),
    Do(u64, Box<W>),
    Idle,
}

impl<W: Work> Shared<W> {
    fn turn(&self) -> bool {
        let t = self.b.with(|b| {
            if let Some(i) = b.places.iter().position(|p| p.gone) {
                return Turn::Drop(b.places.swap_remove(i));
            }
            let due = |low: bool| b.places.iter().position(|p| p.low == low && p.asked && p.out.is_none() && p.work.is_some());
            let Some(i) = due(false).or_else(|| due(true)) else { return Turn::Idle };
            let p = &mut b.places[i];
            b.at = p.id;
            budget::cancel(false); // under the lock: whoever gives this seat up from here on sets it again
            p.work.take().map_or(Turn::Idle, |w| Turn::Do(p.id, w))
        });
        match t {
            Turn::Idle => return false,
            Turn::Drop(p) => drop(p),
            Turn::Do(id, mut w) => {
                let out = w.next();
                self.b.with(|b| {
                    b.at = 0;
                    if let Some(p) = b.places.iter_mut().find(|p| p.id == id) {
                        (p.work, p.out, p.asked) = (Some(w), Some(out), false);
                    }
                });
            }
        }
        true
    }
}

extern "C" fn work<W: Work>(arg: usize) -> ! {
    // SAFETY: `Desk` keeps its `Arc` until it has joined this thread.
    let s = unsafe { &*(arg as *const Shared<W>) };
    let mut since = now_ms();
    while !s.stop.load(Ordering::Acquire) && !sys::ended() {
        if s.turn() {
            since = now_ms();
            continue;
        }
        let idle = now_ms().saturating_sub(since);
        if idle <= SPIN_MS {
            core::hint::spin_loop();
        } else {
            sleep_ms(REST_MS.iter().find(|r| idle < r.0).map_or(4, |r| r.1));
        }
    }
    sys::thread_exit()
}

/// The worker and what it works from. One lives at a time (sys.rs `Thread`).
pub struct Desk<W: Work> {
    s: Arc<Shared<W>>,
    worker: Option<sys::Thread>,
}

impl<W: Work> Desk<W> {
    /// `None`: the kernel has no thread to give, or the heap no stack for it.
    pub fn new() -> Option<Desk<W>> {
        let s = Arc::new(Shared { b: Lock::new(Board { places: Vec::new(), at: 0, ids: 0 }), stop: AtomicBool::new(false), until: AtomicU64::new(0) });
        let worker = sys::Thread::spawn(work::<W>, Arc::as_ptr(&s) as usize)?;
        Some(Desk { s, worker: Some(worker) })
    }

    /// A seat for `w`. Nothing is done there until it is asked.
    pub fn seat(&self, w: W, low: bool) -> Seat<W> {
        let work = Some(Box::new(w));
        let id = self.s.b.with(|b| {
            b.ids += 1;
            b.places.push(Place { id: b.ids, low, asked: false, gone: false, work, out: None });
            b.ids
        });
        Seat { s: self.s.clone(), id }
    }

    /// A pass of the window's loop begins.
    pub fn pass(&self) {
        self.s.until.store(now_ms() + PASS_MS, Ordering::Relaxed);
    }

    /// Until the next [`Self::pass`] whoever asks waits.
    pub fn offline(&self) {
        self.s.until.store(OFFLINE, Ordering::Relaxed);
    }

    /// Wait until what was given up is gone, its memory too.
    pub fn settle(&self) {
        let t0 = now_ms();
        while self.s.b.with(|b| b.at != 0 || b.places.iter().any(|p| p.gone)) && now_ms().saturating_sub(t0) < SETTLE_MS {
            sys::leave_if_ended();
            sleep_ms(1);
        }
    }
}

impl<W: Work> Drop for Desk<W> {
    fn drop(&mut self) {
        self.s.stop.store(true, Ordering::Release);
        budget::leave(true);
        self.worker = None; // joined
        budget::leave(false);
        budget::cancel(false);
    }
}

/// What an asker is told.
pub enum Got<T> {
    Ready(T),
    /// Not yet: ask again at the next pass.
    Wait,
    /// Nobody makes it any more: a person ended what it was for.
    Left,
}

/// A place at the desk. Dropped = given up.
pub struct Seat<W: Work> {
    s: Arc<Shared<W>>,
    id: u64,
}

impl<W: Work> Seat<W> {
    /// The next thing made here, asked for if it was not.
    pub fn next(&self) -> Got<W::Out> {
        let t0 = now_ms();
        loop {
            let out = self.s.b.with(|b| {
                let p = b.places.iter_mut().find(|p| p.id == self.id)?;
                p.asked = p.out.is_none();
                p.out.take()
            });
            if let Some(o) = out {
                return Got::Ready(o);
            }
            sys::leave_if_ended(); // the worker's panic
            if self.s.stop.load(Ordering::Acquire) {
                return Got::Left;
            }
            let until = self.s.until.load(Ordering::Relaxed);
            if until == OFFLINE {
                if input::left() {
                    return Got::Left;
                }
            } else if now_ms() >= until {
                return Got::Wait;
            }
            if now_ms().saturating_sub(t0) <= SPIN_MS {
                core::hint::spin_loop();
            } else {
                sleep_ms(1);
            }
        }
    }
}

impl<W: Work> Drop for Seat<W> {
    fn drop(&mut self) {
        self.s.b.with(|b| {
            if let Some(p) = b.places.iter_mut().find(|p| p.id == self.id) {
                p.gone = true;
            }
            if b.at == self.id {
                budget::cancel(true);
            }
        });
    }
}
