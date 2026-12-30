// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10646; review C48): an edit's sound and picture stay together when its pictures cannot keep up. The file
//! STRIA.ELF plays by (`user-stria/src/edl/pace.rs`), itself, over a clock, a decoder and a sound device that are numbers here.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/edl/pace.rs"]
mod pace;

use pace::{Pace, Queue, Turn, FRAME, LATE_MS};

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
}

/// `pics` pictures, the n-th decoded in `cost(n)` ms, one after another whether shown or passed over and one ahead of the clock,
/// played as play.rs does.
fn play(pics: u64, cost: impl Fn(u64) -> u64) -> Run {
    let frames = pics * PIC_MS * RATE;
    let (mut p, mut q, mut dev) = (Pace::start(0, 1), Queue::default(), Device::default());
    let mut run = Run { apart: 0, took_ms: 0, shown: 0, heard: Vec::new(), said: 0, stands: 0 };
    let (mut fed, mut first_at, mut media, mut wall0, mut t0) = (0u64, None::<u64>, 0u64, 0u64, 0u64);
    let (mut decoded, mut ready_at) = (0u64, Some(cost(0))); // pictures made, and when the one under way is
    let (mut next, mut on_screen) = (0u64, 0u64);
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
        if ready_at.is_none() && decoded < pics && decoded <= media / PIC_MS + 1 {
            ready_at = Some(now + cost(decoded)); // one ahead of the clock
        }
        let due = (media / PIC_MS).min(pics - 1);
        let owed = next < pics && due >= next && decoded <= due;
        if next < pics && due >= next && decoded > due {
            (next, on_screen, run.shown) = (due + 1, due, run.shown + 1);
        }
        match p.seen(now, owed, 1) {
            Turn::On => {}
            Turn::Stand => {
                run.stands += 1;
                q.played(first_at.unwrap_or(0) + dev.played);
                (dev, first_at) = (Device::default(), None);
                q.closed();
            }
            Turn::Go => (t0, wall0) = (media, now),
        }
        run.said += p.say(now) as u32;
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

#[test]
fn an_edit_twice_too_slow_takes_twice_as_long_and_stays_together() {
    for cost in [2 * PIC_MS, 5 * PIC_MS, 1_000] {
        let r = play(100, |_| cost);
        whole(&r, 100);
        assert!(r.apart <= LATE_MS + PIC_MS, "cost {cost}: the sound was {} ms past the picture", r.apart);
        assert!(r.took_ms <= 100 * cost + 2_000, "cost {cost}: {} ms", r.took_ms);
        assert!(r.shown >= 100 * PIC_MS / (LATE_MS + PIC_MS), "cost {cost}: {} shown", r.shown);
        assert_eq!(r.said, 1, "the window says it once");
    }
}

/// Pictures just as fast as they are due and always a little late: once, each was passed over for the next, and none shown.
#[test]
fn a_picture_that_is_always_a_little_late_is_shown() {
    let r = play(200, |n| if n == 1 { 150 } else { PIC_MS });
    whole(&r, 200);
    assert!(r.apart <= LATE_MS + PIC_MS && r.shown > 20, "{} {}", r.apart, r.shown);
}

#[test]
fn one_heavy_picture_is_one_stand() {
    let r = play(100, |n| if n == 50 { 400 } else { 10 });
    whole(&r, 100);
    assert_eq!((r.stands, r.said), (1, 0));
    let r = play(100, |n| if n == 50 { 3_000 } else { 10 });
    whole(&r, 100);
    assert_eq!((r.stands, r.said), (1, 1));
}

#[test]
fn it_begins_with_its_first_picture_and_the_shuttle_does_not_stand() {
    let mut p = Pace::start(0, 1);
    assert!(p.stands());
    assert_eq!((p.seen(5_000, true, 1), p.seen(5_001, false, 1), p.stands()), (Turn::On, Turn::Go, false));
    let mut p = Pace::start(0, 4);
    assert_eq!((p.stands(), p.seen(0, true, 4), p.seen(9_000, true, 4)), (false, Turn::On, Turn::On));
}
