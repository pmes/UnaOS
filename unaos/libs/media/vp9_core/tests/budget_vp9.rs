// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633, SR10635): a VP9 decoder never holds more than its caller's `Budget` nor does more work. The film is demux_core's.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use vp9_core::budget::Live;
use vp9_core::{Budget, Decoder, Error, Refused};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-1s.webm");

fn film() -> Vec<Vec<u8>> {
    let mut d = demux_core::Demuxer::open(FILM.to_vec()).unwrap();
    let id = d.video_track().unwrap().id;
    std::iter::from_fn(|| d.next_packet()).filter(|p| p.track == id).map(|p| p.data).collect()
}

/// The pictures shown, or the first error.
fn play(film: &[Vec<u8>], budget: Budget) -> Result<usize, Error> {
    let mut d = Decoder::with_budget(budget);
    let mut n = 0;
    for p in film {
        n += d.decode(p)?.is_some() as usize;
        assert!(d.held_bytes() <= budget.max_bytes);
    }
    Ok(n)
}

#[test]
fn a_frame_past_the_pixels_is_refused_before_it_is_made() {
    let film = film();
    let one = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(&film[0]).unwrap().unwrap();
    let max_pixels = one.width as u64 * one.height as u64;
    let run = |max_pixels| Decoder::with_budget(Budget { max_pixels, ..Budget::for_host_of(16 << 30) }).decode(&film[0]);
    assert!(run(max_pixels - 1).unwrap_err().over_budget());
    run(max_pixels).unwrap();
}

/// A side may be long as long as the area is not: 65,536 by 544 is level 6.2's own. The budget is asked first, then the heap.
#[test]
fn the_largest_frame_is_refused_by_the_budget_or_the_heap() {
    let make = || {
        // Key, error resilient, BT.601; one tile bit that is 0 (sixteen columns), no rows, a compressed header of 16 bytes.
        let bits = "10000011".to_string() + "010010011000001101000010" + "0010" + &format!("{:016b}{:016b}0", 65_535, 543) + &"0".repeat(2 + 10 + 11 + 1 + 1 + 1) + "0000000000010000";
        let mut b: Vec<u8> = bits.as_bytes().chunks(8).map(|c| c.iter().enumerate().fold(0, |a, (i, &x)| a | (x - b'0') << (7 - i))).collect();
        b.extend([0; 80]);
        b
    };
    sizes_kit::within("the_largest_frame_is_refused_by_the_budget_or_the_heap", 20, 32, make, |b| {
        let of = |max_pixels, max_bytes| Decoder::with_budget(Budget { max_pixels, max_bytes, ..Budget::for_host_of(16 << 30) }).decode(b).unwrap_err();
        assert!(of(65_536 * 544 - 1, u64::MAX).over_budget());
        assert!(of(u64::MAX, 100 << 20).over_budget());
        assert_eq!(of(u64::MAX, u64::MAX), Error::Refused(Refused::Memory));
    });
}

/// The least budget (to 16 KiB) the film plays in is what it is given: the heap is capped at that and 1 MiB for the film
/// itself, so what the decoder counts is no less than what it takes.
#[test]
fn the_count_is_not_under_what_is_held() {
    let make = || {
        let film = film();
        let (mut no, mut yes) = (1u64 << 14, 1u64 << 30);
        while yes - no > 1 << 14 {
            let mid = (no + yes) / 2;
            match play(&film, Budget { max_bytes: mid, ..Budget::for_host_of(16 << 30) }) {
                Ok(_) => yes = mid,
                Err(e) => {
                    assert!(e.over_budget());
                    no = mid;
                }
            }
        }
        yes.to_le_bytes().to_vec()
    };
    sizes_kit::within("the_count_is_not_under_what_is_held", 90, 1 << 10, make, |b| {
        let least = u64::from_le_bytes(b.try_into().unwrap());
        eprintln!("SIZES least budget {least}");
        let film = film();
        let hold = vec![0u8; (1 << 30) - least as usize - (1 << 20)];
        assert_eq!(play(&film, Budget { max_bytes: least, ..Budget::for_host_of(16 << 30) }), Ok(30));
        drop(hold);
    });
}

/// A frame shown again is a new picture, and is counted.
#[test]
fn a_frame_shown_again_is_counted() {
    let film = film();
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let one = d.decode(&film[0]).unwrap().unwrap();
    let mut d = Decoder::with_budget(Budget { max_bytes: d.held_bytes(), ..Budget::for_host_of(16 << 30) });
    assert!(d.decode(&film[0]).unwrap_err().over_budget(), "the frame and its picture are past what is kept of it");
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&film[0]).unwrap();
    assert_eq!(d.decode(&[0b1000_1000]).unwrap().unwrap(), one);
}

/// A seek keeps the budget, and lets the references go.
#[test]
fn a_reset_keeps_the_budget() {
    let film = film();
    let mut d = Decoder::with_budget(Budget::of_free(u64::MAX, 0, 1000, 5 << 35));
    d.reset();
    assert!(d.decode(&film[0]).unwrap_err().over_budget());
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&film[0]).unwrap();
    assert!(d.held_bytes() > 0);
    d.reset();
    assert_eq!(d.held_bytes(), 0);
}

/// Frames under one superframe index.
fn superframe(frames: &[&[u8]]) -> Vec<u8> {
    let marker = 0xC0 | 3 << 3 | (frames.len() as u8 - 1);
    let sizes: Vec<u8> = frames.iter().flat_map(|f| (f.len() as u32).to_le_bytes()).collect();
    [&frames.concat()[..], &[marker], &sizes, &[marker]].concat()
}

/// Each of a superframe's eight frames is counted, and the one past the work is not begun. The decoder stays refused through a
/// reset: whoever goes on with the film pays once.
#[test]
fn a_superframe_is_counted_whole_and_a_decoder_that_ran_out_stays_out() {
    let film = film();
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode(&film[0]).unwrap();
    let key = d.work_done();
    assert!(key > 320 * 240 / 64 * 1000);
    d.decode(&superframe(&[&film[0][..]; 8])).unwrap();
    assert!(d.work_done() > 7 * key, "{} {key}", d.work_done());
    let budget = Budget { max_work: 3 * key, ..Budget::for_host_of(16 << 30) };
    let mut d = Decoder::with_budget(budget);
    assert_eq!(d.decode(&superframe(&[&film[0][..]; 8])).unwrap_err().refusal(), Some(Refused::Work));
    assert!(d.work_done() <= budget.max_work);
    d.reset();
    assert_eq!(d.decode(&film[0]).unwrap_err().refusal(), Some(Refused::Work));
    d.set_budget(budget);
    // A packet a call, the film is inside it.
    for p in &film {
        d.decode(p).unwrap();
    }
    // A byte that shows a kept frame again costs its samples.
    d.decode(&[0b1000_1000]).unwrap().unwrap();
    assert!(d.work_done() >= 320 * 240);
}

/// Each refusal has its own kind and its own words.
#[test]
fn a_refusal_says_which() {
    fn none() -> usize {
        0
    }
    let film = film();
    let of = [
        Budget { max_pixels: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_bytes: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_work: 100, ..Budget::for_host_of(16 << 30) },
        Budget { live: Some(Live { free: none, keep: 0, account: None }), ..Budget::for_host_of(16 << 30) },
    ];
    let of = of.map(|b| Decoder::with_budget(b).decode(&film[0]).unwrap_err());
    assert_eq!(of.clone().map(|e| e.refusal().unwrap()), [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory]);
    assert_eq!(of.clone().map(|e| e.over_budget()), [true, true, true, false]);
    let words = ["vp9: over the decode budget: pixels", "vp9: over the decode budget: bytes held", "vp9: over the decode budget: work", "vp9: out of memory"];
    assert_eq!(of.map(|e| e.to_string()), words);
}

/// The film in the tree, taken to the top of level 6.2, is a quarter of the default's work at the most.
#[test]
fn a_real_film_at_8k_is_far_from_the_work() {
    let (mut d, mut most) = (Decoder::with_budget(Budget::for_host_of(16 << 30)), 0);
    for p in film() {
        d.decode(&p).unwrap();
        most = most.max(d.work_done());
    }
    assert!(4 * (35_651_584 / (320 * 240)) * most <= Budget::for_host_of(16 << 30).max_work, "{most}");
}

/// Whoever stops the decoder is answered within one step (budget_core's rule), whatever the picture's size: each is a superblock,
/// a row of cells or of samples, or one frame's headers.
#[test]
fn no_stretch_of_work_goes_unasked() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    film().iter().for_each(|p| drop(d.decode(p).unwrap()));
    let widest = d.widest_step();
    assert!(widest > 0 && 8 * widest <= vp9_core::budget::STEP, "{widest}");
}
