// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632, SR10635): an AV1 decoder never holds more than its caller's `Budget` nor does more work. The film is demux_core's.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use av1_core::image::StreamDecoder;
use av1_core::budget::Live;
use av1_core::{Budget, Error, Refused};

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
    let one = StreamDecoder::with_budget(&config, av1_core::Budget::for_host_of(16 << 30)).unwrap().decode_temporal_unit(&packets[0]).unwrap();
    let max_pixels = one.width as u64 * one.height as u64;
    let run = |max_pixels| StreamDecoder::with_budget(&config, Budget { max_pixels, ..Budget::for_host_of(16 << 30) }).unwrap().decode_temporal_unit(&packets[0]);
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
            match play(Budget { max_bytes: mid, ..Budget::for_host_of(16 << 30) }) {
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
        assert_eq!(play(Budget { max_bytes: least, ..Budget::for_host_of(16 << 30) }), Ok(10));
        drop(hold);
    });
}

/// A seek keeps the budget, and lets the references go.
#[test]
fn a_reset_keeps_the_budget() {
    let (config, packets) = film();
    let mut d = StreamDecoder::with_budget(&config, Budget::of_free(u64::MAX, 0, 1000, 5 << 35)).unwrap();
    d.reset();
    assert!(d.decode_temporal_unit(&packets[0]).unwrap_err().over_budget());
    let mut d = StreamDecoder::with_budget(&config, av1_core::Budget::for_host_of(16 << 30)).unwrap();
    d.decode_temporal_unit(&packets[0]).unwrap();
    assert!(d.dec.held_bytes() > 0);
    d.reset();
    assert_eq!(d.dec.held_bytes(), 0);
}

/// The packets of one of the streams made for AVIF-SPEED.
fn ivf(name: &str) -> Vec<Vec<u8>> {
    let b = std::fs::read(format!("{}/tests/fixtures/speed/{name}.ivf", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let (mut at, mut v) = (32, Vec::new());
    while at + 12 <= b.len() {
        let n = u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        v.push(b[at + 12..at + 12 + n].to_vec());
        at += 12 + n;
    }
    v
}

/// Three bytes show a kept frame again, grain and all. Each time is counted, and a unit of many is refused as work; the
/// decoder stays refused through a reset, so whoever goes on with the film pays once.
#[test]
fn a_frame_shown_again_is_counted_and_a_decoder_that_ran_out_stays_out() {
    let key = &ivf("grain")[0];
    let again = |d: &mut StreamDecoder, n| d.decode_temporal_unit_all(&[3 << 3 | 2, 1, 0x80].repeat(n)).map(|v| v.len());
    let mut d = StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap();
    let samples: u64 = d.decode_temporal_unit_all(key).unwrap().iter().map(|p| p.width as u64 * p.height as u64).sum();
    assert_eq!(again(&mut d, 1), Ok(1));
    let one = d.dec.work_done();
    assert!(one > 20 * samples, "{one}");
    d.dec.set_budget(Budget { max_work: 8 * one, ..Budget::for_host_of(16 << 30) });
    assert_eq!(again(&mut d, 8), Ok(8));
    assert_eq!(again(&mut d, 9).unwrap_err().refusal(), Some(Refused::Work));
    assert!(d.dec.work_done() <= 8 * one);
    d.reset();
    assert_eq!(d.decode_temporal_unit_all(key).unwrap_err().refusal(), Some(Refused::Work));
    d.dec.set_budget(Budget::for_host_of(16 << 30));
    assert_eq!(d.decode_temporal_unit_all(key).map(|v| v.len()), Ok(1));
}

/// Every frame costs its blocks and its filters, whatever its bytes: a budget one short of a unit's work refuses it.
#[test]
fn a_unit_is_held_to_its_work() {
    for name in ["grain", "superres", "move10", "still12", "lossless"] {
        let film = ivf(name);
        let mut d = StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap();
        let mut most = 0;
        for p in &film {
            let n: u64 = d.decode_temporal_unit_all(p).unwrap().iter().map(|p| p.width as u64 * p.height as u64).sum();
            assert!(d.dec.work_done() > n, "{name}");
            most = most.max(d.dec.work_done());
        }
        let run = |max_work| {
            let mut d = StreamDecoder::with_budget(&[], Budget { max_work, ..Budget::for_host_of(16 << 30) }).unwrap();
            film.iter().try_for_each(|p| d.decode_temporal_unit_all(p).map(drop))
        };
        assert_eq!(run(most), Ok(()), "{name}");
        assert_eq!(run(most - 1).unwrap_err().refusal(), Some(Refused::Work), "{name}");
    }
}

/// Each refusal has its own kind and its own words.
#[test]
fn a_refusal_says_which() {
    fn none() -> usize {
        0
    }
    let of = [
        Budget { max_pixels: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_bytes: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_work: 1_000_000, ..Budget::for_host_of(16 << 30) },
        Budget { live: Some(Live { free: none, keep: 0, account: None }), ..Budget::for_host_of(16 << 30) },
    ];
    let of = of.map(|b| play(b).unwrap_err());
    assert_eq!(of.clone().map(|e| e.refusal().unwrap()), [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory]);
    assert_eq!(of.clone().map(|e| e.over_budget()), [true, true, true, false]);
    let words = ["over the decode budget: pixels", "over the decode budget: bytes held", "over the decode budget: work", "out of memory"];
    assert_eq!(of.map(|e| e.to_string()), words);
}

/// The film in the tree and the made ones, taken to the top of level 6.2, are a quarter of the default's work at the most.
#[test]
fn real_films_at_8k_are_far_from_the_work() {
    for name in ["grain", "lowq", "mono", "move10", "qm", "screen", "superres", "svtmove"] {
        let mut d = StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap();
        for p in ivf(name) {
            let f = d.decode_temporal_unit_all(&p).unwrap();
            let Some(f) = f.first() else { continue };
            let times = 35_651_584 / (f.width as u64 * f.height as u64);
            assert!(4 * times * d.dec.work_done() <= Budget::for_host_of(16 << 30).max_work, "{name} {}", times * d.dec.work_done());
        }
    }
}

/// Whoever stops the decoder is answered within one step (budget_core's rule), whatever the picture's size: each is a superblock,
/// a run of 64 blocks, or a row of the widest frame there is (65,536), and these films of some hundred samples a row, every tool
/// among them, stay far under it.
#[test]
fn no_stretch_of_work_goes_unasked() {
    for name in ["grain", "lowq", "mono", "move10", "qm", "screen", "superres", "svtmove", "still12", "lossless"] {
        let mut d = StreamDecoder::with_budget(&[], Budget::for_host_of(16 << 30)).unwrap();
        ivf(name).iter().for_each(|p| drop(d.decode_temporal_unit_all(p).unwrap()));
        let widest = d.dec.widest_step();
        assert!(widest > 0 && widest <= 1_200_000, "{name} {widest}");
    }
    assert!(1_200_000 * 8 <= av1_core::budget::STEP);
}
