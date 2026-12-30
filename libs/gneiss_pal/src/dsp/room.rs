// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10637): the one room every decoder of this process draws on: half of the memory free when none of them
//! held any. Pictures decoded side by side, and the films beside them, share it, so none is promised what another has.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use budget_core::{Account, Allowance, Budget, Live};

static ROOM: Account = Account::new();

thread_local!(static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) });

/// Whether whoever asked this thread for a picture has gone.
pub fn stopped() -> bool {
    STOP.with(|s| s.borrow().as_ref().is_some_and(|s| s.load(Relaxed)))
}

/// `f`, its decoders ending with a refusal soon after `stop` is set.
pub fn until<T>(stop: &Arc<AtomicBool>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Arc<AtomicBool>>);
    impl Drop for Back {
        fn drop(&mut self) {
            STOP.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(STOP.with(|s| s.borrow_mut().replace(stop.clone())));
    f()
}

/// The host's budget over the one room.
pub fn host() -> Budget {
    let b = Budget::for_host();
    // Not while somebody draws on it: free memory still counts what was drawn and not yet written.
    ROOM.refill_idle(b.max_bytes);
    b.with_live(Live { free: || usize::MAX, keep: 0, account: Some(&ROOM) }).with_stop(stopped)
}

/// A film's, `picture` being its core's `picture_work` of the size its track states: a packet's share of the work.
pub fn film(w: u32, h: u32, picture: fn(u32, u32) -> u64) -> Budget {
    // a track may state no size, or too small a one
    host().with_work(Allowance::SHARE * picture(w.clamp(1920, 16_384), h.clamp(1088, 16_384)))
}

/// `f` again while it finds no memory and others hold some: one at a time, for half a minute at most. So a page of good
/// pictures is slower on a small machine, and whole.
pub fn turns<T, E: PartialEq>(no_memory: E, mut f: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    let r = f();
    if !matches!(&r, Err(e) if *e == no_memory) || ROOM.out() == 0 {
        return r;
    }
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let until = Instant::now() + Duration::from_secs(30);
    let mut r = r;
    let mut held = u64::MAX;
    while matches!(&r, Err(e) if *e == no_memory) && !stopped() {
        let now = ROOM.out();
        if now < held {
            // somebody gave some back since the last look
            held = now;
            r = f();
        } else if Instant::now() < until {
            held = now;
            std::thread::sleep(Duration::from_millis(20));
        } else {
            break;
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_stop_is_this_threads_alone_and_ends_with_its_call() {
        let s = Arc::new(AtomicBool::new(true));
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
