// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10966 (review H2): STRIA.ELF's H.264 (`user-stria/src/avc.rs`), the file itself, over whole films with a lost picture: the count, the time the
//! last good picture is held at, and the end.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/avc.rs"]
mod avc;
#[path = "common/h264_film.rs"]
#[allow(dead_code)]
mod h264_film;
#[path = "common/hevc_film.rs"]
#[allow(dead_code)]
mod hevc_film;

use avc::{Avc, AvcOut};
use demux_core::Demuxer;
use h264_core::Budget;

/// The film as an edit's run plays it (`edl/source.rs` `Film::pull`): each picture's time and its luma, `None` one that is held; and the losses told.
fn run(film: Vec<u8>, hold: bool) -> (Vec<(i64, Option<Vec<u8>>)>, u64) {
    let mut d = Demuxer::open(film).unwrap();
    let t = d.video_track().unwrap().clone();
    let mut a = Avc::new(&t.config, Budget::for_host_of(64 << 20)).unwrap();
    if hold {
        a.hold();
    }
    let (mut out, mut lost, mut end) = (Vec::new(), 0, false);
    loop {
        while let Some(n) = a.waiting(end) {
            out.push(match n {
                AvcOut::Picture(f) => (f.tag, Some(f.planes[0].clone())),
                AvcOut::Held(at) => (at, None),
            });
        }
        if end {
            return (out, lost);
        }
        match d.try_next_packet().unwrap() {
            Some(p) if p.track == t.id => {
                a.packet(p.keyframe);
                a.feed(&p.data, p.pts).unwrap()
            }
            Some(_) => continue,
            None => {
                end = true;
                a.feed(&[], 0).unwrap();
            }
        }
        lost += a.take_loss().is_some() as u64;
    }
}

#[test]
fn a_lost_picture_is_counted_and_the_last_one_held_at_its_time() {
    let clean = run(h264_film::film(30, &|_| None), true);
    assert_eq!((clean.0.len(), clean.1), (30, 0));
    assert!(clean.0.windows(2).all(|w| w[0].0 < w[1].0) && clean.0.iter().all(|p| p.1.is_some()));
    // the first picture, one in the middle, and the last of the reel
    for (at, lost) in [(0, 0..10), (13, 13..20), (29, 29..30)] {
        for bad in [h264_film::coded(at, true), vec![0; 512]] {
            let film = h264_film::film(30, &|k| (k == at).then(|| bad.clone()));
            let want: Vec<_> = clean.0.iter().enumerate().map(|(k, (t, p))| (*t, p.clone().filter(|_| !lost.contains(&k)))).collect();
            assert_eq!(run(film.clone(), true), (want.clone(), lost.len() as u64), "lost {at}");
            // who plays a film alone has the last picture on its window
            assert_eq!(run(film, false), (want.into_iter().filter(|p| p.1.is_some()).collect(), lost.len() as u64), "lost {at}, not held");
        }
    }
}

/// SR10967: a packet of no bytes is not the film's end: in a group it costs nothing, in an entry picture's place that picture and what needs it.
#[test]
fn an_empty_packet_is_not_the_end() {
    let clean = run(h264_film::film(30, &|_| None), true);
    let with = |at: usize| run(h264_film::film(30, &|k| (k == at).then(Vec::new)), true);
    let held = |lost: std::ops::Range<usize>| -> Vec<_> { clean.0.iter().enumerate().map(|(k, (t, p))| (*t, p.clone().filter(|_| !lost.contains(&k)))).collect() };
    for at in [19, 29] {
        assert_eq!(with(at), (clean.0.iter().enumerate().filter(|(k, _)| *k != at).map(|(_, p)| p.clone()).collect(), 0), "{at}");
    }
    for at in [0, 10, 20] {
        assert_eq!(with(at), (held(at..at + 10), 10), "{at}");
    }
}

/// Coded 0 8 4 2 1 3 6, each a time of its own: a lost one among them is held where it was to be shown.
#[test]
fn a_loss_among_reordered_pictures_is_held_in_its_place() {
    use h264_film::kit::{sets, slice, Mbs, Pic};
    let p = |head, slice, frame_num, order: u32| Pic { head, slice, frame_num, order: order * 2, first: 0, id: 0 };
    let film = |torn: i64| {
        let n = |k| Mbs::Own(50 + k as u8, if k == torn { 2 } else { 4 });
        [(0, 0x65, 7, 0), (8, 0x61, 5, 1), (4, 0x61, 5, 2), (2, 0x61, 5, 3), (1, 0x01, 5, 4), (3, 0x01, 5, 4), (6, 0x01, 5, 4)].map(|(k, head, ty, num)| (k, slice(p(head, ty, num, k as u32), n(k))))
    };
    for (torn, empty) in [99, 0, 1, 2, 3, 4, 6, 8].map(|t| (t, false)).into_iter().chain([(99, true), (2, true)]) {
        let mut a = Avc::new(&[], Budget::for_host_of(64 << 20)).unwrap();
        a.hold();
        a.feed(&sets(), -1).unwrap();
        let mut out = Vec::new();
        let mut told = 0;
        for (k, data) in film(torn).iter().map(|(k, d)| (*k, &d[..])).chain([(0, &[][..])]) {
            if empty && !data.is_empty() {
                a.packet(false);
                a.feed(&[], -1).unwrap();
            }
            a.feed(data, k).unwrap();
            told += a.take_loss().is_some() as u32;
            while let Some(n) = a.waiting(data.is_empty()) {
                out.push(match n {
                    AvcOut::Picture(f) => (f.tag, true),
                    AvcOut::Held(at) => (at, false),
                });
            }
        }
        assert_eq!((out, told), ([0, 1, 2, 3, 4, 6, 8].map(|k| (k, k != torn)).to_vec(), (torn != 99) as u32), "torn {torn}");
    }
}
