// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632): AV1 films damaged by a fixed seed, and films of noise under a sequence header that is in order
//! (every depth, chroma format and tool flag; any bits are a frame header): never a panic, never past the budget.
//! `UNAOS_MUTATE_IVF` names a directory whose `.ivf` files are damaged too.

mod common;
#[path = "../../vp8_core/tests/mutate_kit/mod.rs"]
mod mutate_kit;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use av1_core::image::StreamDecoder;
use av1_core::Budget;
use common::BitWriter;
use mutate_kit::Rng;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/av1.mp4");

fn films() -> Vec<Vec<Vec<u8>>> {
    let mut d = demux_core::Demuxer::open(FILM.to_vec()).unwrap();
    let id = d.video_track().unwrap().id;
    let mut v: Vec<Vec<Vec<u8>>> = vec![std::iter::from_fn(|| d.next_packet()).filter(|p| p.track == id).map(|p| p.data).collect()];
    if let Ok(dir) = std::env::var("UNAOS_MUTATE_IVF") {
        let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        paths.sort();
        v.extend(paths.iter().map(|p| common::ivf_frames(&std::fs::read(p).unwrap()).iter().map(|f| f.to_vec()).collect()));
    }
    v
}

fn obu(t: u8, b: &[u8]) -> Vec<u8> {
    let n = b.len();
    [&[t << 3 | 2, n as u8 | 0x80, (n >> 7) as u8][..], b].concat()
}

/// A key frame of noise and some inter frames over it.
fn noise(n: u64) -> Vec<Vec<u8>> {
    let mut r = Rng::new(n ^ 0xA1);
    let mut b = BitWriter::default();
    let profile = r.below(3) as u64;
    b.put(3, profile);
    b.put(4, 0); // not a still, not reduced, no timing, no display delay
    b.put(5 + 12 + 5, 0);
    b.put(8, 0x77);
    for _ in 0..2 {
        b.put(8, r.below(200) as u64);
    }
    b.flag(false); // frame ids
    for _ in 0..8 {
        b.flag(r.below(4) != 0); // sb128, filter intra, edge filter, interintra, masks, warp, dual filter, order hint
    }
    if *b.bytes.last().unwrap() >> ((8 - b.nbits % 8) % 8) & 1 == 1 {
        b.put(2, 3); // distance, motion fields
        b.put(1 + 1 + 3, 0b11_110); // both choices the frame's, 7 bits of order hint
    } else {
        b.put(1 + 1, 0b11);
    }
    b.put(3, r.below(8) as u64); // superres, cdef, restoration
    let high = r.below(2) == 1;
    b.flag(high);
    let twelve = profile == 2 && high && r.below(2) == 1;
    if profile == 2 && high {
        b.flag(twelve);
    }
    let mono = profile != 1 && r.below(6) == 0;
    if profile != 1 {
        b.flag(mono);
    }
    b.flag(false); // colour description
    b.flag(false); // range
    if !mono {
        let mut ss = (profile != 1, profile == 0);
        if twelve {
            ss.0 = r.below(2) == 1;
            b.flag(ss.0);
            if ss.0 {
                ss.1 = r.below(2) == 1;
                b.flag(ss.1);
            }
        }
        if ss == (true, true) {
            b.put(2, 0);
        }
        b.flag(r.below(2) == 1);
    }
    b.flag(r.below(2) == 1); // grain
    b.trailing();
    let mut v = vec![obu(1, &b.bytes)];
    for i in 0..1 + r.below(5) {
        let mut b = BitWriter::default();
        b.put(4, if i == 0 { 0b0001 } else { 0b0011 }); // key or inter, shown
        for _ in 0..80 + r.below(600) {
            b.put(8, r.below(256) as u64);
        }
        v.push(obu(6, &b.bytes));
    }
    v
}

#[test]
fn damaged_films_stay_in_their_budget() {
    let secs = 8;
    sizes_kit::within("damaged_films_stay_in_their_budget", mutate_kit::wall(secs), 64, Vec::new, |_| {
        let budget = Budget { max_work: 1 << 28, ..Budget::of_free(u64::MAX, 0, 56 << 20, 5 << 35) };
        let films = films();
        let (mut shown, mut noisy) = (0, 0);
        mutate_kit::rounds(secs, |n| {
            let packets = if n % 2 == 0 { noise(n) } else { mutate_kit::round(n, &films[(n / 2) as usize % films.len()], &[0], 8) };
            let mut d = StreamDecoder::with_budget(&[], budget).unwrap();
            for p in packets {
                let got = d.decode_temporal_unit_all(&p).map_or(0, |v| v.len());
                *if n % 2 == 0 { &mut noisy } else { &mut shown } += got;
                assert!(d.dec.held_bytes() <= budget.max_bytes, "held {}", d.dec.held_bytes());
                assert!(d.dec.work_done() <= budget.max_work);
            }
        });
        eprintln!("MUTATE pictures={shown} of noise={noisy}");
    });
}
