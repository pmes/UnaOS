// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! One test a rule of the crate.

use super::*;
use core::sync::atomic::{AtomicBool, AtomicUsize};

fn plenty() -> usize {
    1 << 30
}

fn over(a: &'static Account, bytes: u64) -> Budget {
    Budget::new(1 << 20, bytes, 1 << 20).with_live(Live { free: plenty, keep: 0, account: Some(a) })
}

#[test]
fn every_way_to_hold_more_asks_for_the_bytes() {
    // no early ask at all: 1,000 bytes is the limit whichever road is taken
    let m = || Meter::new(Budget::new(0, 1_000, 1 << 20));
    assert_eq!(m().room::<u16>(501), Err(Refused::Bytes));
    assert_eq!(m().filled(8_000, 0u8), Err(Refused::Bytes));
    assert_eq!(m().copied(&[0u32; 251]), Err(Refused::Bytes));
    assert_eq!(m().append(&mut Vec::new(), &[0u8; 1_001]), Err(Refused::Bytes));
    let (one, mut v) = (m(), Vec::new());
    let n = (0..2_000).take_while(|_| one.push(&mut v, 0u8).is_ok()).count();
    assert!((256..=1_000).contains(&n), "{n}");
    // and it is one count for all of them
    let one = m();
    let a = one.filled(400, 0u8).unwrap();
    let _b = one.copied(&[0u8; 400]).unwrap();
    assert_eq!(one.room::<u8>(201), Err(Refused::Bytes));
    one.give_back(a);
    assert_eq!(one.room::<u8>(601), Err(Refused::Bytes));
    one.room::<u8>(600).unwrap();
}

#[test]
fn every_way_to_hold_more_draws_on_the_account() {
    static A: Account = Account::new();
    A.refill(1_000);
    let m = Meter::new(over(&A, u64::MAX));
    let a = m.filled(300, 0u8).unwrap();
    assert_eq!(A.out(), 300);
    m.hold_total(900).unwrap();
    let _b = m.filled(600, 0u8).unwrap();
    assert_eq!(A.out(), 900, "it was set aside");
    assert_eq!(m.filled(101, 0u8), Err(Refused::Memory));
    m.give_back(a);
    let _c = m.filled(300, 0u8).unwrap();
    assert_eq!(A.out(), 900);
    m.release_to(600);
    assert_eq!(A.out(), 600);
    drop(m);
    assert_eq!(A.out(), 0);
}

#[test]
fn a_list_that_moves_is_held_twice_and_then_once() {
    let m = Meter::new(Budget::new(0, 300, 1 << 20));
    let mut v = m.filled(100, 1u8).unwrap();
    m.push(&mut v, 2).unwrap(); // 200 beside the 100
    assert_eq!((v.len(), v.capacity()), (101, 200));
    m.room::<u8>(100).unwrap();
    assert_eq!(m.room::<u8>(1), Err(Refused::Bytes));
}

#[test]
fn readers_of_one_account_never_hold_more_than_it_has() {
    static A: Account = Account::new();
    A.refill(1000);
    let b = over(&A, 1 << 20);
    let (x, mut y) = (Meter::new(b), Meter::new(b));
    x.hold_total(700).unwrap();
    assert_eq!(y.hold_total(400), Err(Refused::Memory));
    assert_eq!((A.out(), A.left()), (700, 300), "a refusal draws nothing");
    x.release_to(500);
    y.hold_total(400).unwrap();
    assert_eq!(x.hold_total(700), Err(Refused::Memory), "what it gave back is another's now");
    y.set(b);
    assert_eq!(A.out(), 900, "another budget over the same account keeps what is held");
    let z = x.clone();
    drop(x);
    assert_eq!(A.out(), 400);
    z.hold_total(600).unwrap();
    A.refill(50);
    assert_eq!(A.left(), 50);
    drop((y, z));
    assert_eq!(A.out(), 0);
}

#[test]
fn another_account_takes_over_what_is_held() {
    static A: Account = Account::new();
    static B: Account = Account::new();
    A.refill(100);
    B.refill(100);
    let mut m = Meter::new(over(&A, 1_000));
    let _v = m.filled(60, 0u8).unwrap();
    m.set(over(&B, 1_000));
    assert_eq!((A.out(), B.out()), (0, 0));
    let _w = m.filled(10, 0u8).unwrap();
    assert_eq!((A.out(), B.out()), (0, 70), "at the next ask");
    drop(m);
    assert_eq!(B.out(), 0);
}

#[test]
fn a_guard_holds_until_it_is_dropped() {
    static A: Account = Account::new();
    A.refill(100);
    let h = A.hold(60).unwrap();
    assert!(A.hold(41).is_none() && A.hold(u64::MAX).is_none());
    A.refill_idle(500);
    assert_eq!(A.left(), 40, "not idle");
    drop(h);
    A.refill_idle(500);
    assert_eq!(A.left(), 500);
}

#[test]
#[should_panic(expected = "more given back than was drawn")]
#[cfg(debug_assertions)]
fn a_gift_past_what_was_drawn_is_a_bug() {
    let a = Account::new();
    a.refill(10);
    a.draw(5);
    a.give(6);
}

#[cfg(feature = "std")]
#[test]
fn threads_share_an_account() {
    static A: Account = Account::new();
    A.refill(1_000);
    let most = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for i in 0..2_000u64 {
                    if let Some(_h) = A.hold(100 + i % 200) {
                        most.fetch_max(A.out(), Relaxed);
                    }
                }
            });
        }
    });
    assert!(most.load(Relaxed) <= 1_000);
    assert_eq!(A.out(), 0);
}

#[test]
fn work_is_paid_before_it_is_done() {
    let m = Meter::new(Budget::new(0, 1 << 20, 100));
    let done = m.steps(10, 30).take_while(Result::is_ok).count();
    assert_eq!((done, m.spent()), (3, 90));
    assert_eq!(m.widest(), 30);
    let m = Meter::new(Budget::new(0, 1 << 20, 100));
    m.prepay(4, 20).unwrap();
    assert_eq!((m.spent(), m.widest()), (80, 0));
    assert_eq!(m.filled(200, 0u8), Err(Refused::Work), "a buffer is work too: 25 units");
}

#[test]
fn work_out_stays_out_and_a_stop_does_not() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let b = Budget::new(10, 10, 100).with_stop(|| STOP.load(Relaxed));
    let mut m = Meter::new(b);
    m.charge(9, 10).unwrap();
    STOP.store(true, Relaxed);
    assert_eq!(m.charge(1, 1), Err(Refused::Stopped));
    assert_eq!(m.steps(5, 1).next(), Some(Err(Refused::Stopped)));
    assert_eq!(m.begin(), Err(Refused::Stopped));
    STOP.store(false, Relaxed);
    m.begin().unwrap();
    assert_eq!(m.charge(usize::MAX, u64::MAX), Err(Refused::Work));
    assert_eq!(m.begin(), Err(Refused::Work));
    assert_eq!(m.charge(0, 0), Err(Refused::Work));
    m.set(b);
    m.begin().unwrap();
    assert_eq!((m.pixels(11), m.hold_total(11)), (Err(Refused::Pixels), Err(Refused::Bytes)));
}

#[test]
fn the_live_heap_is_asked_at_each_allocation() {
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    fn free() -> usize {
        ASKED.fetch_add(1, Relaxed);
        10_000
    }
    let m = Meter::new(Budget::new(0, 1 << 20, 1 << 20).with_live(Live { free, keep: 2_000, account: None }));
    assert_eq!(m.filled(8_000, 0u8).unwrap().len(), 8_000);
    assert_eq!(m.filled(8_001, 0u8), Err(Refused::Memory));
    assert_eq!(m.append(&mut Vec::new(), &[0u8; 9_000]), Err(Refused::Memory));
    // small ones: a page at a time
    let was = ASKED.load(Relaxed);
    let all: Vec<_> = (0..64).map(|_| m.filled(256, 0u8).unwrap()).collect();
    assert_eq!((all.len(), ASKED.load(Relaxed) - was), (64, 4));
}

#[test]
fn a_room_leaves_what_is_kept() {
    let of = |f, k, c| Budget::of_free(f, k, c, 7);
    assert_eq!(of(100, 80, 1000).max_bytes, 20);
    assert_eq!(of(100, 10, 1000).max_bytes, 50);
    assert_eq!((of(100, 10, 30).max_bytes, of(100, 10, 28).max_pixels, of(9, 9, 9).max_work), (30, 7, 7));
    assert_eq!(of(100, 200, 30).max_bytes, 0);
    assert_eq!(Budget::for_host_of(8 << 30).max_bytes, 4 << 30);
    assert_eq!(Budget::for_host_of(u64::MAX).max_bytes, 12 << 30);
    assert_eq!(of(400, 0, 100).less(200).max_bytes, 0);
}

#[cfg(feature = "std")]
#[test]
fn the_machine_is_asked_for_its_memory() {
    assert_eq!(host::meminfo("MemTotal: 9 kB\nMemAvailable:    2048 kB\n"), Some(2 << 20));
    assert_eq!(host::meminfo("MemTotal: 9 kB\n"), None);
    assert!(Budget::for_host().max_bytes > 0);
}

#[test]
fn a_film_is_held_to_the_clock() {
    const P: u64 = 1_000;
    // no time goes by: the burst, and then nothing, however many packets
    let mut a = Allowance::new(P);
    let took = |a: &mut Allowance, t: u64| {
        let w = a.packet(t);
        a.spent(w);
        w
    };
    assert_eq!(took(&mut a, 5), 16 * P);
    assert_eq!((0..1000).map(|_| took(&mut a, 5)).sum::<u64>(), 48 * P);
    // a second is 480 pictures' work, at most the burst at once
    assert_eq!((1..=1000).map(|ms| took(&mut a, 5 + ms)).sum::<u64>(), 480 * P);
    // a clock that starts again adds nothing at that moment, and goes on adding
    assert_eq!(took(&mut a, 0), 0);
    assert_eq!(took(&mut a, 10), 48 * P / 10);
    assert_eq!(took(&mut a, u64::MAX), 16 * P);
    assert_eq!(a.left, 48 * P);
    assert_eq!(Allowance::new(u64::MAX).packet(0), u64::MAX);
    let mut a = Allowance::new(u64::MAX);
    a.packet(0);
    a.spent(u64::MAX);
    assert_eq!(a.packet(u64::MAX), u64::MAX, "no overflow");
}
