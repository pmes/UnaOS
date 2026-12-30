// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10639): STRIA.ELF's worker for an edit's pictures (`user-stria/src/desk.rs`) and the window's event store
//! (`input.rs`), the files themselves, over real threads and a kernel ring of events that is a list here. The decoder is a
//! stand-in: a packet that never ends goes on until the program tells it to stop, as the video cores do.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/desk.rs"]
mod desk;
#[path = "../../../unaos/crates/user-stria/src/input.rs"]
mod input;
#[path = "../../../unaos/crates/user-stria/src/lock.rs"]
mod lock;

mod budget {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static CANCEL: AtomicBool = AtomicBool::new(false);
    static LEAVE: AtomicBool = AtomicBool::new(false);
    pub fn cancel(on: bool) {
        CANCEL.store(on, SeqCst)
    }
    pub fn leave(on: bool) {
        LEAVE.store(on, SeqCst)
    }
    pub fn stop() -> bool {
        CANCEL.load(SeqCst) || LEAVE.load(SeqCst)
    }
}

mod sys {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::{Arc, LazyLock, Mutex};
    use std::time::{Duration, Instant};
    static T0: LazyLock<Instant> = LazyLock::new(Instant::now);
    /// The kernel's ring.
    pub static RING: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());
    thread_local!(static DONE: std::cell::RefCell<Option<Arc<AtomicBool>>> = const { std::cell::RefCell::new(None) });
    pub struct Thread(Arc<AtomicBool>);
    impl Thread {
        pub fn spawn(body: extern "C" fn(usize) -> !, arg: usize) -> Option<Thread> {
            let done = Arc::new(AtomicBool::new(false));
            let d = done.clone();
            std::thread::spawn(move || {
                DONE.with(|s| *s.borrow_mut() = Some(d));
                body(arg)
            });
            Some(Thread(done))
        }
    }
    impl Drop for Thread {
        fn drop(&mut self) {
            while !self.0.load(SeqCst) {
                sleep_ms(1);
            }
        }
    }
    pub fn thread_exit() -> ! {
        DONE.with(|s| s.borrow().as_ref().unwrap().store(true, SeqCst));
        loop {
            std::thread::park();
        }
    }
    pub fn now_ms() -> u64 {
        T0.elapsed().as_millis() as u64
    }
    pub fn sleep_ms(n: u64) {
        std::thread::sleep(Duration::from_millis(n));
    }
    pub fn ended() -> bool {
        false
    }
    pub fn leave_if_ended() {}
    pub fn sys(n: u64, _: u64, _: u64, _: u64, _: u64) -> i64 {
        assert_eq!(n, una_abi::SYS_INPUT_POLL);
        RING.lock().unwrap().pop_front().map_or(una_abi::EAGAIN, |e| e as i64)
    }
}

use desk::{Desk, Got, Seat, Work};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use una_abi::{input_ev_pack, INPUT_EV_BUTTON, INPUT_EV_CLOSE_REQ, INPUT_EV_KEY_DOWN, INPUT_EV_MOUSE_ABS, INPUT_EV_MOUSE_REL, KEY_ESC};

/// The stop flags and the event store are the program's: one test at a time, from an empty store.
fn one() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    sys::RING.lock().unwrap().clear();
    while input::next() >= 0 {}
    g
}

type Log = Arc<Mutex<Vec<String>>>;

/// Pictures 0, 1, 2 … of `name`, each `ms` long; from `heavy` on they never end.
struct Reel {
    name: &'static str,
    n: u32,
    ms: u64,
    heavy: u32,
    log: Log,
}

impl Work for Reel {
    type Out = u32;
    fn next(&mut self) -> u32 {
        self.log.lock().unwrap().push(format!("{}{}", self.name, self.n));
        let t = Instant::now();
        while !budget::stop() && (self.n >= self.heavy || t.elapsed() < Duration::from_millis(self.ms)) {
            sys::sleep_ms(1);
        }
        self.n += 1;
        self.n - 1
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        self.log.lock().unwrap().push(format!("-{}", self.name));
    }
}

fn clip(log: &Log, name: &'static str, ms: u64, heavy: u32) -> Reel {
    Reel { name, n: 0, ms, heavy, log: log.clone() }
}

/// Passes of the window's loop until the seat has its picture, or `secs` have gone; and the longest pass.
fn passes(d: &Desk<Reel>, s: &Seat<Reel>, secs: u64) -> (Option<u32>, Duration) {
    let (t0, mut longest) = (Instant::now(), Duration::ZERO);
    while t0.elapsed() < Duration::from_secs(secs) {
        let t = Instant::now();
        d.pass();
        let got = s.next();
        longest = longest.max(t.elapsed());
        match got {
            Got::Ready(n) => return (Some(n), longest),
            Got::Wait => sys::sleep_ms(2),
            Got::Left => panic!("nobody left"),
        }
    }
    (None, longest)
}

/// C33: a clip whose every packet would never end keeps no pass, and the clip a person goes to next is there at once.
#[test]
fn a_packet_without_end_holds_no_pass_and_no_seek() {
    let _one = one();
    let (log, mut longest) = (Log::default(), Duration::ZERO);
    let d = Desk::new().unwrap();
    for _ in 0..5 {
        let bad = d.seat(clip(&log, "bad", 1, 0), false);
        let (got, l) = passes(&d, &bad, 1);
        assert_eq!(got, None);
        longest = longest.max(l);
        let t = Instant::now();
        drop(bad);
        let good = d.seat(clip(&log, "good", 1, u32::MAX), false);
        assert_eq!(passes(&d, &good, 5).0, Some(0));
        assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
    }
    assert!(longest < Duration::from_millis(50), "{longest:?}");
    // the decoder given up is gone before the next one begins
    let log = log.lock().unwrap();
    let at = |s: &str| log.iter().position(|l| l == s).unwrap();
    assert!(at("bad0") < at("-bad") && at("-bad") < at("good0"), "{log:?}");
}

/// Every picture comes once and in order, however long it takes beside a pass.
#[test]
fn pictures_come_once_and_in_order() {
    let _one = one();
    let log = Log::default();
    let d = Desk::new().unwrap();
    for ms in [0, 3, 25] {
        let (a, b) = (d.seat(clip(&log, "a", ms, u32::MAX), false), d.seat(clip(&log, "b", 0, u32::MAX), false));
        for n in 0..20 {
            assert_eq!((passes(&d, &a, 5).0, passes(&d, &b, 5).0), (Some(n), Some(n)), "{ms} ms");
        }
    }
}

/// What the player waits for is made before a clip's picture for the tracks.
#[test]
fn the_player_comes_first() {
    let _one = one();
    let log = Log::default();
    let d = Desk::new().unwrap();
    let busy = d.seat(clip(&log, "busy", 30, u32::MAX), false);
    let (low, high) = (d.seat(clip(&log, "low", 0, u32::MAX), true), d.seat(clip(&log, "high", 0, u32::MAX), false));
    assert!(matches!(busy.next(), Got::Wait)); // no pass has begun: it is asked for, and not waited for
    sys::sleep_ms(5);
    assert!(matches!(low.next(), Got::Wait));
    assert!(matches!(high.next(), Got::Wait));
    assert_eq!((passes(&d, &low, 5).0, passes(&d, &high, 5).0), (Some(0), Some(0)));
    assert_eq!(log.lock().unwrap()[..3], ["busy0", "high0", "low0"]);
}

/// An export waits for its picture, and leaves it for Escape, which stands for the export to answer.
#[test]
fn an_export_waits_and_escape_ends_it() {
    let _one = one();
    let log = Log::default();
    let d = Desk::new().unwrap();
    d.offline();
    let s = d.seat(clip(&log, "a", 60, 2), false);
    assert!(matches!((s.next(), s.next()), (Got::Ready(0), Got::Ready(1))));
    let esc = input_ev_pack(INPUT_EV_KEY_DOWN, KEY_ESC as u64);
    let t = std::thread::spawn(move || {
        sys::sleep_ms(200);
        let mut r = sys::RING.lock().unwrap();
        r.extend((0..500).map(|i| input_ev_pack(INPUT_EV_MOUSE_ABS, i)));
        r.push_back(esc);
        Instant::now()
    });
    assert!(matches!(s.next(), Got::Left));
    assert!(t.join().unwrap().elapsed() < Duration::from_millis(100));
    assert!(input::left() && input::left(), "it stands until it is taken");
    assert_eq!((input::next(), input::next()), (input_ev_pack(INPUT_EV_MOUSE_ABS, 499) as i64, esc as i64));
    assert!(!input::left() && input::next() < 0);
    let t = Instant::now();
    d.pass();
    drop(s);
    d.settle();
    assert!(log.lock().unwrap().contains(&"-a".to_string()));
    drop(d);
    assert!(t.elapsed() < Duration::from_millis(100));
}

/// The end of an edit ends what its worker is at.
#[test]
fn the_end_of_an_edit_is_not_waited_for() {
    let _one = one();
    let log = Log::default();
    let d = Desk::new().unwrap();
    let s = d.seat(clip(&log, "bad", 0, 0), false);
    assert_eq!(passes(&d, &s, 1).0, None);
    let t = Instant::now();
    drop(d);
    assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
    let _ = s.next(); // what the stop left, if anything
    assert!(matches!(s.next(), Got::Left));
    drop(s);
    assert!(log.lock().unwrap().contains(&"-bad".to_string()));
}

/// C34: a pointer that runs is one event between two others; a move by steps is none; no run hides a key or the close.
#[test]
fn a_running_pointer_hides_nothing() {
    let _one = one();
    let (abs, rel) = (|i: u64| input_ev_pack(INPUT_EV_MOUSE_ABS, i), input_ev_pack(INPUT_EV_MOUSE_REL, 1));
    let (down, up) = (input_ev_pack(INPUT_EV_BUTTON, 1), input_ev_pack(INPUT_EV_BUTTON, 0));
    let close = input_ev_pack(INPUT_EV_CLOSE_REQ, 0);
    let mut want = Vec::new();
    {
        let mut r = sys::RING.lock().unwrap();
        for k in 0..3u64 {
            for (n, then) in [(100, down), (30, up), (1, input_ev_pack(INPUT_EV_KEY_DOWN, b'a' as u64 + k))] {
                for i in 0..n {
                    r.push_back(rel);
                    r.push_back(abs(1000 * k + i));
                }
                r.push_back(then);
                want.extend([abs(1000 * k + n - 1), then]);
            }
        }
        r.push_back(close);
        want.push(close);
    }
    while !input::left() {}
    let got: Vec<u64> = std::iter::from_fn(|| Some(input::next()).filter(|e| *e >= 0)).map(|e| e as u64).collect();
    assert_eq!(got, want);
    // with the store full the rest stays the kernel's, in order
    sys::RING.lock().unwrap().extend((0..200).map(|i| input_ev_pack(INPUT_EV_KEY_DOWN, i % 26 + 97)));
    let got = std::iter::from_fn(|| Some(input::next()).filter(|e| *e >= 0)).count();
    assert_eq!(got, 200);
}
