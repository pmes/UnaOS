// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630, SR10635): the caller's budget: a frame past it is refused by name, before anything is taken.

use vp8_core::budget::Live;
use vp8_core::{Budget, Decoder, Error, Refused, decode_key_frame_within, yuv::to_rgba_within};

/// A key frame of `w` by `h` whose one partition is `n` zeros.
fn key(w: u16, h: u16, n: usize) -> Vec<u8> {
    let tag = (1u32 << 4 | (n as u32 / 2) << 5).to_le_bytes();
    [&tag[..3], &[0x9D, 0x01, 0x2A], &w.to_le_bytes(), &h.to_le_bytes(), &vec![0; n]].concat()
}

#[test]
fn a_frame_is_held_to_the_callers_bytes_and_pixels() {
    let b = key(64, 64, 512);
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&b).unwrap();
    let held = d.held_bytes();
    let of = |max_output, max_bytes| Decoder::with_budget(Budget { max_output, max_bytes, ..Budget::for_host_of(16 << 30) }).decode(&b).map(|p| p.is_some());
    assert_eq!(of(4096, held), Ok(true), "the bytes it holds are the bytes it counts");
    assert!(of(4096, held - 1).unwrap_err().over_budget());
    assert!(of(4095, held).unwrap_err().over_budget());
}

#[test]
fn a_refused_frame_leaves_no_reference() {
    let mut d = Decoder::with_budget(Budget::new(1 << 28, 1 << 16, 5 << 35));
    assert!(d.decode(&key(64, 64, 512)).is_ok());
    assert!(d.decode(&key(640, 480, 512)).unwrap_err().over_budget());
    assert_eq!((d.width(), d.held_bytes()), (0, 0));
    assert_eq!(d.decode(&[1 | 1 << 4 | 1 << 5, 0, 0, 0]).unwrap_err(), Error::Malformed("vp8 inter frame without a key frame"));
    assert!(d.decode(&key(64, 64, 512)).is_ok());
}

#[test]
fn a_still_and_its_rgba_are_held_to_one_budget() {
    let b = key(64, 48, 512);
    let y = decode_key_frame_within(&b, &Budget::for_host_of(16 << 30)).unwrap();
    assert_eq!((y.y.len(), y.u.len(), y.v.len()), (64 * 48, 32 * 24, 32 * 24));
    let all = (64 * 48 * 4 + y.y.capacity() + y.u.capacity() + y.v.capacity()) as u64;
    assert!(to_rgba_within(&y, &Budget::new(1 << 28, all - 1, 5 << 35)).unwrap_err().over_budget());
    let whole = to_rgba_within(&y, &Budget::for_host_of(16 << 30)).unwrap();
    assert_eq!((to_rgba_within(&y, &Budget::new(1 << 28, all, 5 << 35)).unwrap(), whole.len()), (whole, 64 * 48 * 4));
}

/// An inter frame of zeros over a 64 by 64 key frame: every macroblock is read, predicted and filtered from 260 bytes.
fn inter() -> Vec<u8> {
    [&(1u32 | 1 << 4 | 128 << 5).to_le_bytes()[..3], &[0; 256]].concat()
}

/// A call past the work is refused as work, and stays refused: whoever goes on with the film pays once.
#[test]
fn work_is_counted_and_a_decoder_that_ran_out_stays_out() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&key(64, 64, 512)).unwrap();
    let one = d.work_done();
    d.decode(&inter()).unwrap();
    assert!(one > 16 * 1000 && d.work_done() > 16 * 1000 && d.work_done() < 2 * one, "{one} {}", d.work_done());
    let small = Budget { max_work: one, ..Budget::for_host_of(16 << 30) };
    let mut d = Decoder::with_budget(small);
    d.decode(&key(64, 64, 512)).unwrap();
    d.decode(&inter()).unwrap();
    assert_eq!(d.decode(&key(640, 480, 512)).unwrap_err().refusal(), Some(Refused::Work));
    assert!(d.work_done() <= one);
    d.reset();
    assert_eq!(d.decode(&key(64, 64, 512)).unwrap_err().refusal(), Some(Refused::Work));
    d.set_budget(d.budget());
    d.decode(&key(64, 64, 512)).unwrap();
}

/// Each refusal has its own kind and its own words, and none is called malformed.
#[test]
fn a_refusal_says_which() {
    let b = key(64, 64, 512);
    let of = |budget| Decoder::with_budget(budget).decode(&b).map(|_| ()).unwrap_err();
    fn none() -> usize {
        0
    }
    let of = [
        of(Budget { max_output: 100, ..Budget::for_host_of(16 << 30) }),
        of(Budget { max_bytes: 100, ..Budget::for_host_of(16 << 30) }),
        of(Budget { max_work: 100, ..Budget::for_host_of(16 << 30) }),
        of(Budget { live: Some(Live { free: none, keep: 0, account: None }), ..Budget::for_host_of(16 << 30) }),
    ];
    assert_eq!(of.map(|e| e.refusal().unwrap()), [Refused::Output, Refused::Bytes, Refused::Work, Refused::Memory]);
    assert_eq!(of.map(|e| e.over_budget()), [true, true, true, false]);
    let words = ["vp8: over the budget: size of the output", "vp8: over the budget: bytes held", "vp8: over the budget: work", "vp8: out of memory"];
    assert_eq!(of.map(|e| e.to_string()), words);
    let bad = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(&[1, 0, 0]).map(|_| ()).unwrap_err();
    assert_eq!((bad.refusal(), bad.to_string().starts_with("vp8: malformed")), (None, true));
}

/// The film in the tree, taken to 7,680 by 4,320, is a quarter of the default's work at the most.
#[test]
fn a_real_film_at_8k_is_far_from_the_work() {
    let film = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");
    let mut m = demux_core::Demuxer::open(film.to_vec()).unwrap();
    let (id, mut d, mut most) = (m.video_track().unwrap().id, Decoder::with_budget(Budget::for_host_of(16 << 30)), 0);
    while let Some(p) = m.next_packet() {
        if p.track == id {
            d.decode(&p.data).unwrap();
            most = most.max(d.work_done());
        }
    }
    let times = 7680 * 4320 / (320 * 240);
    assert!(most > 0 && 4 * times * most <= Budget::for_host_of(u64::MAX).max_work, "{most}");
}

/// Several films over one room (Stria's program): each decoder asks it at each allocation. The one that asks for more than is
/// left is refused, the others play on, and what one gives back the next may have.
#[test]
fn decoders_share_one_room() {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static ROOM: AtomicU64 = AtomicU64::new(0);
    fn free() -> usize {
        ROOM.load(Relaxed) as usize
    }
    let whole = 150_000; // one picture of 256 by 256 and its records are 125,000
    let budget = Budget { live: Some(Live { free, keep: 0, account: None }), ..Budget::for_host_of(16 << 30) };
    let (mut a, mut b) = (Decoder::with_budget(budget), Decoder::with_budget(budget));
    ROOM.store(whole, Relaxed);
    a.decode(&key(256, 256, 4096)).unwrap();
    ROOM.store(whole - a.held_bytes(), Relaxed);
    assert_eq!(b.decode(&key(256, 256, 4096)).map(drop).unwrap_err().refusal(), Some(Refused::Memory));
    a.decode(&key(256, 256, 4096)).map(drop).unwrap_err();
    assert!(a.picture().is_some(), "refused a second buffer, it keeps the picture it has");
    drop(a);
    ROOM.store(whole, Relaxed);
    b.decode(&key(256, 256, 4096)).unwrap();
}

/// Whoever stops the decoder is answered within one step (budget_core's rule), whatever the picture's size: the widest a frame
/// can be is 16,383.
#[test]
fn no_stretch_of_work_goes_unasked() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&key(16_383, 32, 4096)).unwrap();
    let widest = d.widest_step();
    assert!(widest > 0 && widest <= vp8_core::budget::STEP, "{widest}");
}

/// CODECSIZE (SR10640, C40): about a second of the kernel's work reads a still of 12 Mpx whole, and ends one of 64 Mpx as too
/// much work, whatever its bytes say.
#[test]
fn a_kernel_still_is_a_second_of_work() {
    let key = |w: u16, h: u16, n: usize| {
        let tag = (1u32 << 4 | (n as u32 / 2).min((1 << 19) - 1) << 5).to_le_bytes();
        [&tag[..3], &[0x9D, 0x01, 0x2A], &w.to_le_bytes(), &h.to_le_bytes(), &vec![0; n]].concat()
    };
    let second = Budget::new(2 << 26, 6 << 26, 500_000_000);
    let y = decode_key_frame_within(&key(4_000, 3_000, 1 << 20), &second).unwrap();
    assert_eq!((y.width, y.height), (4_000, 3_000));
    assert_eq!(decode_key_frame_within(&key(8_192, 8_192, 8 << 20), &second).map(|_| ()), Err(vp8_core::Refused::Work.into()));
    assert!(3 * vp8_core::picture_work(4_000, 3_000) < 500_000_000);
}
