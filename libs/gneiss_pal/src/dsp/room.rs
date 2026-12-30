// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10637): the one room every decoder of this process draws on: half of the memory free when none of them
//! held any. Pictures decoded side by side, and the films beside them, share it, so none is promised what another has.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use budget_core::{Account, Allowance, Budget, Live};

static ROOM: Account = Account::new();

/// Who asks for pictures, a page or a window: whether it has gone, and how long its pictures have waited for memory.
#[derive(Default)]
pub struct Asker {
    gone: AtomicBool,
    waited_ms: AtomicU64,
}

impl Asker {
    /// All the waiting for memory one asker has, ms, however many its pictures are.
    pub const WAIT_MS: u64 = 30_000;

    /// One who does not wait for memory at all: a thread that shows a window.
    pub fn at_once() -> Arc<Asker> {
        Arc::new(Asker { waited_ms: AtomicU64::new(Self::WAIT_MS), ..Default::default() })
    }

    /// Nobody waits for them any more.
    pub fn leave(&self) {
        self.gone.store(true, Relaxed);
    }

    pub fn gone(&self) -> bool {
        self.gone.load(Relaxed)
    }
}

thread_local!(static ASKER: RefCell<Option<Arc<Asker>>> = const { RefCell::new(None) });

/// Whether whoever asked this thread for a picture has gone.
pub fn stopped() -> bool {
    ASKER.with(|a| a.borrow().as_ref().is_some_and(|a| a.gone()))
}

/// `f` for `asker`: its decoders end with a refusal soon after [`Asker::leave`].
pub fn until<T>(asker: &Arc<Asker>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Arc<Asker>>);
    impl Drop for Back {
        fn drop(&mut self) {
            ASKER.with(|a| *a.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(ASKER.with(|a| a.borrow_mut().replace(asker.clone())));
    f()
}

/// The host's budget over the one room.
pub fn host() -> Budget {
    let b = Budget::for_host();
    // Not while somebody draws on it: free memory still counts what was drawn and not yet written.
    ROOM.refill_idle(b.max_bytes);
    b.with_live(Live { free: || usize::MAX, keep: 0, account: Some(&ROOM) }).with_stop(stopped)
}

/// A film's: the one room, and each packet its share of the work the film's time brings, as STRIA.ELF gives it. A decoder that
/// was refused stays so until it is given the next packet's ([`Film::packet`]).
pub struct Film {
    room: Budget,
    allow: Allowance,
    from: Instant,
}

impl Film {
    /// `picture`: its core's `picture_work`, asked for the size its track states.
    pub fn new(w: u32, h: u32, picture: fn(u32, u32) -> u64) -> Film {
        // a track may state no size, or too small a one
        Film { room: host(), allow: Allowance::new(picture(w.clamp(1920, 16_384), h.clamp(1088, 16_384))), from: Instant::now() }
    }

    /// The next packet's budget.
    pub fn packet(&mut self) -> Budget {
        self.room.with_work(self.allow.packet(self.from.elapsed().as_millis() as u64))
    }

    /// The work that packet took.
    pub fn spent(&mut self, work: u64) {
        self.allow.spent(work);
    }
}

/// `f` again while it finds no memory and others hold some: one at a time in this process, and for as long as its asker may
/// wait in all ([`Asker::WAIT_MS`]; a thread without one, that long each time). So a page of good pictures is slower on a
/// small machine, and whole. The wait ends when the asker goes, also in the queue.
pub fn turns<T, E: PartialEq>(no_memory: E, mut f: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    const LOOK_MS: u64 = 20;
    static TURN: Mutex<()> = Mutex::new(());
    let asker = ASKER.with(|a| a.borrow().clone()).unwrap_or_default();
    let mut r = f();
    let mut held = u64::MAX;
    while matches!(&r, Err(e) if *e == no_memory) && ROOM.out() > 0 && !asker.gone() {
        let turn = match TURN.try_lock() {
            Ok(t) => Some(t),
            Err(TryLockError::Poisoned(t)) => Some(t.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        let now = ROOM.out();
        if turn.is_some() && now < held {
            // somebody gave some back since the last look
            held = now;
            r = f();
            continue;
        }
        drop(turn);
        if asker.waited_ms.fetch_add(LOOK_MS, Relaxed) >= Asker::WAIT_MS {
            break;
        }
        held = held.max(now);
        std::thread::sleep(Duration::from_millis(LOOK_MS));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_stop_is_this_threads_alone_and_ends_with_its_call() {
        let s = Arc::new(Asker::default());
        s.leave();
        assert!(!stopped());
        assert!(until(&s, || stopped() && !std::thread::spawn(stopped).join().unwrap()));
        assert!(!stopped());
    }

    #[test]
    fn who_finds_no_memory_waits_for_those_who_hold_it() {
        host();
        let hold = ROOM.hold(1).unwrap();
        let n = AtomicUsize::new(0);
        let r = std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                drop(hold);
            });
            turns("none", || if n.fetch_add(1, Relaxed) == 0 { Err("none") } else { Ok(7) })
        });
        assert_eq!(r, Ok(7));
        assert_eq!(turns("none", || Err::<(), _>("other")), Err("other"));
    }

    /// C36: the wait is the asker's in all, ends when it goes, and one who shows a window has none.
    #[test]
    fn a_wait_is_bounded_and_ends_with_its_asker() {
        host();
        let _hold = ROOM.hold(1).unwrap();
        let none = || Err::<(), _>("none");
        let t = Instant::now();
        assert_eq!(until(&Asker::at_once(), || turns("none", none)), Err("none"));
        assert!(t.elapsed() < Duration::from_secs(1));
        let short = Arc::new(Asker { waited_ms: AtomicU64::new(Asker::WAIT_MS - 200), ..Default::default() });
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| until(&short, || turns("none", none)));
            }
        });
        assert!(t.elapsed() < Duration::from_secs(5) && short.waited_ms.load(Relaxed) >= Asker::WAIT_MS);
        let long = Arc::new(Asker::default());
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| until(&long, || turns("none", none)));
            }
            std::thread::sleep(Duration::from_millis(100));
            long.leave();
        });
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn everybody_draws_on_one_room() {
        let mut a = vp8_core::Decoder::with_budget(host());
        let before = ROOM.out();
        a.decode(&key()).unwrap();
        assert!(ROOM.out() > 0 && a.held_bytes() > 100_000, "{before}"); // others may come and go beside this test
    }

    /// A key frame of 256 a side, of zeros.
    fn key() -> Vec<u8> {
        let tag = (1u32 << 4 | 2048 << 5).to_le_bytes();
        [&tag[..3], &[0x9D, 0x01, 0x2A, 0, 1, 0, 1], &[0; 4096]].concat()
    }
}
