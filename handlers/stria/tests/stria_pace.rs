// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10646, SR10649; reviews C48, C56, C57, C62 to C64): an edit's sound and picture stay together when its pictures cannot keep up. The file
//! STRIA.ELF plays by (`user-stria/src/edl/pace.rs`), itself, over a clock, a decoder and a sound device that are numbers here.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/edl/pace.rs"]
mod pace;

use pace::{want, Pace, Queue, Second, Store, Turn, FRAME, LATE_MS};

const RATE: u64 = 48; // frames a millisecond
const PIC_MS: u64 = 40;
/// What the device holds, frames: a second.
const RING: usize = 48_000;

/// A stream: what it holds, and all that was heard of any.
#[derive(Default)]
struct Device {
    open: bool,
    held: std::collections::VecDeque<u32>,
    played: u64,
}

struct Run {
    /// How far (ms) the sound was ever past the picture on screen.
    apart: u64,
    took_ms: u64,
    shown: u64,
    heard: Vec<u32>,
    said: u32,
    stands: u32,
    /// How long (ms) the clock went between a `Go` after a stand and the next stand.
    stretches: Vec<u64>,
    /// It gave up for want of room, with this picture on screen.
    paused: Option<u64>,
}

/// The pictures here are 2 by 2 pixels, each byte the picture's number.
const SIZE: (u32, u32) = (2, 2);
const PLENTY: usize = 1 << 20;

/// `pics` pictures, the n-th decoded in `cost(n)` ms, one after another whether shown or passed over and one ahead of the clock,
/// played as play.rs does.
fn play(pics: u64, cost: impl Fn(u64) -> u64) -> Run {
    play_in(PLENTY, u64::MAX, pics, cost)
}

/// The same, with `cap` bytes for the pictures made ahead, and none from `gone` (ms) on: another program has them.
fn play_in(cap: usize, gone: u64, pics: u64, cost: impl Fn(u64) -> u64) -> Run {
    let frames = pics * PIC_MS * RATE;
    let (mut p, mut q, mut dev) = (Pace::start(0, 1), Queue::default(), Device::default());
    let mut run = Run { apart: 0, took_ms: 0, shown: 0, heard: Vec::new(), said: 0, stands: 0, stretches: Vec::new(), paused: None };
    let (mut fed, mut first_at, mut media, mut wall0, mut t0) = (0u64, None::<u64>, 0u64, 0u64, 0u64);
    let (mut decoded, mut ready_at) = (0u64, Some(cost(0))); // pictures made, and when the one under way is
    let (mut next, mut on_screen) = (0u64, 0u64);
    let (mut store, mut roomy, mut made, mut went) = (Store::<()>::new(), true, 0u64, None);
    for now in 0..pics * 10_000 {
        // the device plays a millisecond
        if dev.open {
            for _ in 0..RATE {
                let Some(f) = dev.held.pop_front() else { break };
                run.heard.push(f);
                dev.played += 1;
            }
        }
        if !p.stands() {
            dev.open |= fed < frames || !q.given();
            q.give(4096, |b| write(&mut dev, b, &mut first_at, q_at(b)));
            while q.given() && fed < frames {
                let pcm: Vec<u8> = (fed..(fed + 441).min(frames)).flat_map(|f| (f as u32).to_le_bytes()).collect();
                let n = write(&mut dev, &pcm, &mut first_at, fed);
                if n == 0 {
                    break;
                }
                q.took(fed, &pcm[..n]);
                fed += (n / FRAME) as u64;
            }
            // the clock is the sound that was heard
            if dev.played > 0 {
                let at = first_at.unwrap() + dev.played;
                q.played(at);
                media = media.max(at / RATE);
            }
            if dev.held.is_empty() && fed == frames {
                media = media.max(t0 + now - wall0);
            }
        }
        // the decoder, and the newest picture due
        if ready_at.is_some_and(|t| t <= now) {
            (decoded, ready_at) = (decoded + 1, None);
        }
        let ahead = p.ahead();
        let step = |n: u64| (n < pics).then_some((n * PIC_MS) as i64);
        let ask = want(step(made), media as i64, if roomy { 1_000 } else { 0 });
        let further = if ahead { ask.is_some_and(|t| decoded * PIC_MS <= t as u64) } else { decoded <= media / PIC_MS + 1 }; // else one ahead of the clock
        if ready_at.is_none() && decoded < pics && further {
            ready_at = Some(now + cost(decoded));
        }
        let due = (media / PIC_MS).min(pics - 1);
        let (mut owed, mut second) = (next < pics && due >= next && decoded <= due, Second::Made);
        if ahead {
            // play.rs `from_store`: the picture of the clock to the window, the ones after it kept
            while let Some(t) = want(step(made), media as i64, if roomy { 1_000 } else { 0 }) {
                let n = t as u64 / PIC_MS;
                if decoded <= n {
                    break;
                }
                made = n + 1;
                if n == due {
                    store.due(media as i64);
                    (next, on_screen, run.shown) = (n + 1, n, run.shown + 1);
                } else if !store.fit(n as i64 * PIC_MS as i64, SIZE, &[n as u8; 16], |_| (now < gone).then_some(())) {
                    assert!(now >= gone);
                    roomy = false;
                }
            }
            second = match want(step(made), media as i64, if roomy { 1_000 } else { 0 }) {
                Some(_) => Second::Making,
                None if roomy => Second::Made,
                None => Second::NoRoom,
            };
            if let Some((t, size, px, _)) = store.due(media as i64) {
                let n = t as u64 / PIC_MS;
                assert_eq!((size, px), (SIZE, &[n as u8; 16][..]));
                (next, on_screen, run.shown) = (n + 1, n, run.shown + 1);
            }
            owed = made < pics && made <= due;
        } else if next < pics && due >= next && decoded > due {
            (next, on_screen, run.shown) = (due + 1, due, run.shown + 1);
            made = next;
        }
        match p.seen(now, owed, second, 1) {
            Turn::On => {}
            Turn::Stand => {
                run.stands += 1;
                run.stretches.extend(went.map(|t| now - t));
                q.played(first_at.unwrap_or(0) + dev.played);
                (dev, first_at) = (Device::default(), None);
                q.closed();
                if !ahead || !roomy {
                    roomy = store.open(cap, 26, SIZE, true) && now < gone;
                }
            }
            Turn::Go => {
                (t0, wall0) = (media, now);
                went = ahead.then_some(now);
            }
            Turn::Pause => {
                run.paused = Some(on_screen);
                return run;
            }
        }
        run.said += (run.said == 0 && p.slow(now)) as u32;
        run.apart = run.apart.max(media.saturating_sub((on_screen + 1) * PIC_MS));
        if next == pics && fed == frames && q.given() && dev.held.is_empty() {
            run.took_ms = now;
            return run;
        }
    }
    panic!("it never ended: {} pictures shown, {} frames heard", run.shown, run.heard.len());
}

/// The programme's place of a frame, which is its own number here.
fn q_at(b: &[u8]) -> u64 {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as u64
}

fn write(dev: &mut Device, b: &[u8], first_at: &mut Option<u64>, at: u64) -> usize {
    let n = (b.len() / FRAME).min(RING - dev.held.len());
    if n > 0 && first_at.is_none() {
        *first_at = Some(at);
    }
    dev.held.extend(b[..n * FRAME].chunks_exact(FRAME).map(|f| u32::from_le_bytes(f.try_into().unwrap())));
    n * FRAME
}

/// Every frame of the programme, once, in its order.
fn whole(r: &Run, pics: u64) {
    assert_eq!(r.heard.len() as u64, pics * PIC_MS * RATE);
    assert!(r.heard.iter().enumerate().all(|(i, f)| i as u32 == *f), "a frame lost, or heard twice");
}

#[test]
fn an_edit_that_keeps_up_never_stands() {
    let r = play(100, |_| 20);
    whole(&r, 100);
    assert_eq!((r.stands, r.said), (0, 0));
    assert!(r.shown >= 99 && r.took_ms < 100 * PIC_MS + 100, "{} {}", r.shown, r.took_ms);
}

/// C56: and once it has stood, it is never heard for less than a second at a time.
#[test]
fn an_edit_too_slow_plays_in_stretches_of_a_second_and_stays_together() {
    for cost in [PIC_MS + 5, 2 * PIC_MS, 5 * PIC_MS, 1_000] {
        let r = play(200, |_| cost);
        whole(&r, 200);
        assert!(r.apart <= LATE_MS + PIC_MS, "cost {cost}: the sound was {} ms past the picture", r.apart);
        assert!(r.took_ms <= 200 * cost + 4_000, "cost {cost}: {} ms", r.took_ms);
        assert!(r.shown >= 150, "cost {cost}: {} shown", r.shown);
        assert!(!r.stretches.is_empty() || cost == PIC_MS + 5, "cost {cost}: one stand");
        assert!(r.stretches.iter().all(|t| *t >= 1_000), "cost {cost}: {:?}", r.stretches);
        println!("cost {cost}: {} stands, stretches {:?}, {} ms, {} shown", r.stands, r.stretches, r.took_ms, r.shown);
    }
}

/// C56, C64: no memory for a second of pictures: it goes on, and the second stand within ten seconds ends in a pause, on the
/// picture that was due.
#[test]
fn without_room_for_a_second_it_stays_on_its_picture() {
    let r = play_in(26 * 16, u64::MAX, 200, |_| 5 * PIC_MS);
    let on = r.paused.expect("it went on");
    assert_eq!(r.stands, 2);
    assert!(r.apart <= LATE_MS + PIC_MS && r.heard.len() as u64 / RATE / PIC_MS <= on + 1, "picture {on}, {} ms heard", r.heard.len() as u64 / RATE);
    // with it, it plays
    assert!(play_in(26 * 16 + 16, u64::MAX, 200, |_| 5 * PIC_MS).paused.is_none());
}

/// C64: one late picture, however long, does not pause an edit that keeps up; nor do two far apart.
#[test]
fn one_late_picture_without_room_does_not_pause_the_edit() {
    for late in [400, 3_000] {
        let r = play_in(26 * 16, u64::MAX, 600, |n| if n == 50 || n == 500 { late } else { 10 });
        whole(&r, 600);
        assert_eq!((r.stands, r.paused), (2, None), "{late}");
        let on = play_in(26 * 16, u64::MAX, 600, |n| if n == 50 || n == 150 { late } else { 10 }).paused;
        assert!(on.is_some_and(|n| (150..=150 + LATE_MS / PIC_MS).contains(&n)), "{late}: twice in ten seconds: {on:?}");
    }
}

/// C62: the memory goes while it plays from its store: the sound does not run on over one picture, and it ends paused.
#[test]
fn memory_taken_during_play_stops_sound_and_picture_together() {
    let slow = |_| 2 * PIC_MS;
    let with = play(400, slow);
    assert!(with.paused.is_none() && with.stands > 3);
    for gone in [3_000, 4_010, 5_500, 9_000] {
        let r = play_in(PLENTY, gone, 400, slow);
        let on = r.paused.expect("it went on");
        assert!(r.apart <= LATE_MS + PIC_MS, "gone {gone}: the sound was {} ms past the picture", r.apart);
        assert!(r.heard.iter().enumerate().all(|(i, f)| i as u32 == *f), "gone {gone}");
        println!("gone {gone}: paused on {on}, {} stands", r.stands);
    }
    // one that keeps up but for a picture plays on without it
    let r = play_in(PLENTY, 3_000, 600, |n| if n == 50 { 400 } else { 10 });
    whole(&r, 600);
    assert_eq!((r.stands, r.paused), (1, None));
    assert!(r.apart <= LATE_MS + PIC_MS);
}

/// Pictures just as fast as they are due and always a little late: once, each was passed over for the next, and none shown.
#[test]
fn a_picture_that_is_always_a_little_late_is_shown() {
    let r = play(200, |n| if n == 1 { 150 } else { PIC_MS });
    whole(&r, 200);
    assert!(r.apart <= LATE_MS + PIC_MS && r.shown > 20, "{} {}", r.apart, r.shown);
}

/// C57: the sentence is for an edit that goes on standing. A slow start or move, one slow picture, and two far apart are not.
#[test]
fn the_window_speaks_of_pauses_only_when_they_go_on() {
    assert_eq!(play(100, |n| if n == 0 { 5_000 } else { 10 }).said, 0, "a long way to the first picture");
    let r = play(100, |n| if n == 50 { 400 } else { 10 });
    whole(&r, 100);
    assert_eq!((r.stands, r.said), (1, 0));
    // the store it then plays from takes the second of these: a second one that late is not even seen
    let r = play(600, |n| if n == 50 || n == 100 { 400 } else { 10 });
    assert_eq!((r.stands, r.said), (1, 0));
    let r = play(600, |n| if n == 50 || n == 500 { 1_500 } else { 10 });
    whole(&r, 600);
    assert_eq!((r.stands, r.said), (2, 0), "more than ten seconds apart");
    let r = play(600, |n| if n == 50 || n == 200 { 1_500 } else { 10 });
    assert_eq!((r.stands, r.said), (2, 1), "twice in ten seconds");
    let r = play(100, |n| if n == 50 { 3_000 } else { 10 });
    assert_eq!((r.stands, r.said), (1, 1), "a long one");
    assert_eq!(play(200, |_| 2 * PIC_MS).said, 1);
}

#[test]
fn it_begins_with_its_first_picture_and_the_shuttle_does_not_stand() {
    let mut p = Pace::start(0, 1);
    assert!(p.stands());
    let first = (p.seen(5_000, true, Second::Making, 1), p.slow(5_000), p.seen(5_001, false, Second::Making, 1), p.stands(), p.ahead());
    assert_eq!(first, (Turn::On, false, Turn::Go, false, false));
    let mut p = Pace::start(0, 4);
    assert_eq!((p.stands(), p.seen(0, true, Second::Made, 4), p.seen(9_000, true, Second::Made, 4)), (false, Turn::On, Turn::On));
}

#[test]
fn what_is_made_next() {
    assert_eq!(want(Some(40), 100, 1_000), Some(100), "past already: the newest due");
    assert_eq!((want(Some(1_100), 100, 1_000), want(Some(1_101), 100, 1_000), want(None, 100, 1_000)), (Some(1_100), None, None));
}

/// Pictures kept at a part of their size where a whole second does not fit, and given back at their own.
#[test]
fn a_store_keeps_pictures_smaller_before_it_keeps_none() {
    let size = (1_000, 601);
    let px: Vec<u8> = (0..1_000 * 601).flat_map(|i| [(i % 1_000 / 4) as u8, (i / 1_000 / 4) as u8, 7, 255]).collect();
    let whole = px.len().next_power_of_two();
    let mut s = Store::<()>::new();
    for k in [1usize, 2, 4] {
        let cap = 25 * Store::<()>::cost(size, k) + whole;
        assert!(s.open(cap, 25, size, false) && s.shrink() == k, "{k}: {}", s.shrink());
        assert_eq!(s.open(cap, 25, size, true), k == 1);
        s.open(cap, 25, size, false);
        assert!((0..25).all(|t| s.keep(t, size, &px, |_| Some(()))));
        assert!(!s.keep(25, size, &px, |_| Some(())), "the 26th");
        let (t, z, got, passed) = s.due(3).unwrap();
        assert_eq!((t, z, got.len(), passed), (3, size, px.len(), 3));
        assert!(got.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= if k == 1 { 0 } else { 1 }), "{k}");
        assert!((26..30).all(|t| s.keep(t, size, &px, |_| Some(()))), "what was shown made room");
        assert!(!s.keep(30, size, &px, |_| None));
    }
    assert!(!s.open(whole, 25, size, false));
    // C63: the heap has less than the admission left over: what is kept goes to a half, then a quarter, before one is refused
    for (heap, k) in [(25, 1), (10, 2), (3, 4), (1, 0)] {
        let heap = heap * Store::<Taken>::cost(size, 1);
        let used = std::rc::Rc::new(std::cell::Cell::new(0));
        let asked = std::cell::Cell::new(0);
        let hold = |n: usize| {
            asked.set(asked.get() + 1);
            (used.get() + n <= heap).then(|| Taken::of(&used, n))
        };
        let mut s = Store::new();
        assert!(s.open(PLENTY * 100, 25, size, false) && s.shrink() == 1);
        let all = (0..25).all(|t| {
            asked.set(0);
            // C75: a new one, at three sizes, and two that make room for it, are all that is done in one call
            s.fit(t, size, &px, hold) && asked.get() <= 7
        });
        assert_eq!((all, if all { s.shrink() } else { 0 }), (k > 0, k), "{heap}");
        if all {
            for i in 0..25 {
                let (t, z, got, passed) = s.due(i).unwrap();
                assert_eq!((t, z, passed), (i, size, 0), "none was lost on the way, or changed its place");
                assert!(got.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= 1));
            }
            assert_eq!(used.get(), 0);
        }
        // the self-test's are kept at their own size, or not
        let mut s = Store::new();
        s.open(PLENTY * 100, 25, size, true);
        assert_eq!((0..25).all(|t| s.fit(t, size, &px, hold)), k == 1);
        assert_eq!(s.shrink(), 1);
    }
    let mut s = Store::<()>::new();
    assert!(!s.keep(0, size, &px[4..], |_| Some(())), "not that size");
    assert!(s.due(i64::MAX).is_none());
}

/// Bytes of a heap, given back when dropped.
struct Taken(std::rc::Rc<std::cell::Cell<usize>>, usize);
impl Taken {
    fn of(used: &std::rc::Rc<std::cell::Cell<usize>>, n: usize) -> Taken {
        used.set(used.get() + n);
        Taken(used.clone(), n)
    }
}
impl Drop for Taken {
    fn drop(&mut self) {
        self.0.set(self.0.get() - self.1);
    }
}
