// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630): the VP8 film in the tree, damaged by a fixed seed: never a panic, never past the budget.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
mod mutate_kit;

use vp8_core::{Budget, Decoder};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");

fn packets() -> Vec<Vec<u8>> {
    let mut d = demux_core::Demuxer::open(FILM.to_vec()).unwrap();
    let id = d.video_track().unwrap().id;
    let mut v = Vec::new();
    while let Some(p) = d.next_packet() {
        if p.track == id {
            v.push(p.data.to_vec());
        }
    }
    v
}

#[test]
fn a_damaged_film_stays_in_its_budget() {
    let secs = 5;
    sizes_kit::within("a_damaged_film_stays_in_its_budget", mutate_kit::wall(secs), 12, Vec::new, |_| {
        let film = packets();
        let keys: Vec<usize> = (0..film.len()).filter(|&i| film[i][0] & 1 == 0).collect();
        let budget = Budget { max_work: 1 << 24, ..Budget::of_free(u64::MAX, 0, 4 << 20, 5 << 35) };
        mutate_kit::rounds(secs, |n| {
            let mut d = Decoder::with_budget(budget);
            for p in mutate_kit::round(n, &film, &keys, 6) {
                let _ = d.decode(&p);
                assert!(d.held_bytes() <= budget.max_bytes, "held {}", d.held_bytes());
                assert!(d.work_done() <= budget.max_work);
            }
        });
    });
}
