// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633): VP9 films damaged by a fixed seed, and films of noise under frame headers that are in order
//! (both depths' profiles, sizes that change so references are scaled, segments, tiles, every filter): never a panic, never
//! past the budget.

#[path = "../../vp8_core/tests/mutate_kit/mod.rs"]
mod mutate_kit;
mod noise_kit;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use noise_kit::noise;
use vp9_core::{Budget, Decoder};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILMS: [&[u8]; 2] = [include_bytes!("../../demux_core/tests/data/wpt/test-1s.webm"), include_bytes!("../../demux_core/tests/data/wpt/vp9.mp4")];

fn film(b: &[u8]) -> Vec<Vec<u8>> {
    let mut d = demux_core::Demuxer::open(b.to_vec()).unwrap();
    let id = d.video_track().unwrap().id;
    std::iter::from_fn(|| d.next_packet()).filter(|p| p.track == id).map(|p| p.data).collect()
}

#[test]
fn damaged_films_stay_in_their_budget() {
    let secs = 8;
    sizes_kit::within("damaged_films_stay_in_their_budget", mutate_kit::wall(secs), 32, Vec::new, |_| {
        let budget = Budget { max_work: 1 << 27, ..Budget::of_free(u64::MAX, 0, 24 << 20, 5 << 35) };
        let films = FILMS.map(film);
        let (mut shown, mut noisy, mut inter) = (0, 0, 0);
        mutate_kit::rounds(secs, |n| {
            let of_noise = n % 2 == 0;
            let packets = if of_noise { noise(n) } else { mutate_kit::round(n, &films[(n / 2) as usize % 2], &[0], 8) };
            let mut d = Decoder::with_budget(budget);
            for (i, p) in packets.iter().enumerate() {
                let got = matches!(d.decode(p), Ok(Some(_))) as u32;
                *if of_noise { &mut noisy } else { &mut shown } += got;
                inter += (of_noise && i > 0) as u32 * got;
                assert!(d.held_bytes() <= budget.max_bytes, "held {}", d.held_bytes());
                assert!(d.work_done() <= budget.max_work);
            }
        });
        eprintln!("MUTATE pictures={shown} of noise={noisy}, past the first {inter}");
    });
}
