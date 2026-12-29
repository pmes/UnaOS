// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632): an AV1 decoder never holds more than its caller's `Budget`. The film is demux_core's.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use av1_core::image::StreamDecoder;
use av1_core::{Budget, Error};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/av1.mp4");

fn film() -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut d = demux_core::Demuxer::open(FILM.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    let packets = std::iter::from_fn(|| d.next_packet()).filter(|p| p.track == t.id).map(|p| p.data).collect();
    (t.config, packets)
}

/// The pictures shown, or the first error.
fn play(budget: Budget) -> Result<usize, Error> {
    let (config, packets) = film();
    let mut d = StreamDecoder::with_budget(&config, budget)?;
    let mut n = 0;
    for p in packets {
        n += d.decode_temporal_unit_all(&p)?.len();
        assert!(d.dec.held_bytes() <= budget.max_bytes);
    }
    Ok(n)
}

#[test]
fn a_frame_past_the_pixels_is_refused_before_it_is_made() {
    let (config, packets) = film();
    let one = StreamDecoder::new(&config).unwrap().decode_temporal_unit(&packets[0]).unwrap();
    let max_pixels = one.width as u64 * one.height as u64;
    let run = |max_pixels| StreamDecoder::with_budget(&config, Budget { max_pixels, ..Budget::DEFAULT }).unwrap().decode_temporal_unit(&packets[0]);
    assert!(run(max_pixels - 1).unwrap_err().over_budget());
    run(max_pixels).unwrap();
}

/// The least budget (to 64 KiB) the film plays in is what it is given: the heap is capped at that and 1 MiB for the film
/// itself, so what the decoder counts is no less than what it takes.
#[test]
fn the_count_is_not_under_what_is_held() {
    let make = || {
        let (mut no, mut yes) = (1u64 << 16, 1u64 << 30);
        while yes - no > 1 << 16 {
            let mid = (no + yes) / 2;
            match play(Budget { max_bytes: mid, ..Budget::DEFAULT }) {
                Ok(_) => yes = mid,
                Err(e) => {
                    assert!(e.over_budget());
                    no = mid;
                }
            }
        }
        yes.to_le_bytes().to_vec()
    };
    sizes_kit::within("the_count_is_not_under_what_is_held", 60, 1 << 10, make, |b| {
        let least = u64::from_le_bytes(b.try_into().unwrap());
        eprintln!("SIZES least budget {least}");
        let hold = vec![0u8; (1 << 30) - least as usize - (1 << 20)];
        assert_eq!(play(Budget { max_bytes: least, ..Budget::DEFAULT }), Ok(10));
        drop(hold);
    });
}

/// A seek keeps the budget, and lets the references go.
#[test]
fn a_reset_keeps_the_budget() {
    let (config, packets) = film();
    let mut d = StreamDecoder::with_budget(&config, Budget::of_bytes(1000)).unwrap();
    d.reset();
    assert!(d.decode_temporal_unit(&packets[0]).unwrap_err().over_budget());
    let mut d = StreamDecoder::new(&config).unwrap();
    d.decode_temporal_unit(&packets[0]).unwrap();
    assert!(d.dec.held_bytes() > 0);
    d.reset();
    assert_eq!(d.dec.held_bytes(), 0);
}
