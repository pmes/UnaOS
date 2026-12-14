// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-TORN-MOOF (LEDGER SR1405): a fragmented MP4 cut short (a power cut while it was written) opens with every WHOLE
//! fragment before the tear, under `Demuxer::open`, `open_indexed` and `open_partial`, with no panic. The tear may be a
//! moof cut anywhere, an mdat shorter than its trun says, a missing or torn `mfra`, or zeros to the end of the file.
//! Still refused by name:
//! - a cut inside the `moov`;
//! - a zero-filled hole that is NOT at the end (corruption, not an interruption).

use demux_core::build::{self, FragRule, MediaTrack, Mp4Extras, Mp4Options, MuxStream, Sink};
use demux_core::{Demuxer, Timebase};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn tracks(frames: usize) -> Vec<MediaTrack> {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..frames).map(|k| {
        let pts = if k % 25 == 0 || k + 1 == frames { k } else if k % 2 == 1 { k + 1 } else { k - 1 };
        (k % 25 == 0, vec![k as u8; 20 + k % 7], k as i64, pts as i64)
    });
    let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units);
    let na = frames * 1920 / 1024;
    let audio = MediaTrack { spec: build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 9, 128_000), samples: (0..na).map(|a| build::mp4a_sample(a as u64, vec![a as u8; 5 + a % 3])).collect() };
    vec![video, audio]
}

struct V(Vec<u8>);

impl Sink for V {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        self.0.write_at(off, bytes).map_err(|e| match e {})
    }
}

/// The files: the one-shot's fragmented (plain, mfra, sidx) and the streamed fragmented MP4 (its mfra on).
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let t = tracks(100);
    let one = |x: Mp4Extras| build::mp4_with(&t, &Mp4Options { fragment: 25, ..Mp4Options::default() }, &x);
    let mut st: MuxStream<V> = MuxStream::begin_fragmented(V(Vec::new()), FragRule::default()).unwrap();
    let (v, a) = (st.track(t[0].spec.clone()).unwrap(), st.track(t[1].spec.clone()).unwrap());
    let mut k_a = 0usize;
    for (k, s) in t[0].samples.iter().enumerate() {
        st.push(v, s.clone()).unwrap();
        while k_a < t[1].samples.len() && (k_a + 1) * 1024 <= (k + 1) * 1920 {
            st.push(a, t[1].samples[k_a].clone()).unwrap();
            k_a += 1;
        }
    }
    for s in &t[1].samples[k_a..] {
        st.push(a, s.clone()).unwrap();
    }
    let streamed = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap().0 .0;
    vec![
        ("one_shot", one(Mp4Extras::default())),
        ("one_shot_mfra", one(Mp4Extras { mfra: true, ..Mp4Extras::default() })),
        ("one_shot_sidx", one(Mp4Extras { sidx: true, ..Mp4Extras::default() })),
        ("streamed", streamed),
    ]
}

/// The top-level boxes (offset, end, kind).
fn tops(f: &[u8]) -> Vec<(usize, usize, [u8; 4])> {
    let mut p = 0;
    let mut v = Vec::new();
    while p + 8 <= f.len() {
        let n = u32::from_be_bytes(f[p..p + 4].try_into().unwrap()) as usize;
        v.push((p, p + n, f[p + 4..p + 8].try_into().unwrap()));
        p += n.max(8);
    }
    v
}

/// What each open makes of `d`: Ok(the packets it yields) or Err(the refusal), a panic reported as such.
fn opens(d: &[u8]) -> [Result<usize, String>; 3] {
    // Every packet the open yields, read to the end (an indexed open loads its spans as it goes).
    let n = |r: Result<Demuxer, demux_core::Error>| {
        r.map(|mut d| {
            let mut k = 0;
            while d.next_packet().is_some() {
                k += 1;
            }
            k
        })
        .map_err(|e| format!("{e:?}"))
    };
    let go = |f: &dyn Fn() -> Result<usize, String>| catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(String::from("PANIC")));
    [go(&|| n(Demuxer::open(d.to_vec()))), go(&|| n(Demuxer::open_indexed(d.to_vec()))), go(&|| n(Demuxer::open_partial(d.to_vec())))]
}

/// Every cut from the moov's end to the file's end: all three opens read exactly the samples of the fragments whole
/// before the cut (a fragment is whole when its moof and its mdat are).
#[test]
fn torn_moof_every_cut_opens_the_whole_fragments() {
    std::panic::set_hook(Box::new(|_| {}));
    for (name, f) in files() {
        let whole = Demuxer::open(f.clone()).unwrap();
        let all: Vec<_> = (0..whole.tracks().len()).flat_map(|i| whole.track_samples(i).copied().collect::<Vec<_>>()).collect();
        let t = tops(&f);
        let moov_end = t.iter().find(|b| &b.2 == b"moov").unwrap().1;
        // each fragment's end: the end of the mdat after each moof
        let frag_ends: Vec<usize> = t.windows(2).filter(|w| &w[0].2 == b"moof" && &w[1].2 == b"mdat").map(|w| w[1].1).collect();
        let mut bad = Vec::new();
        for cut in moov_end..=f.len() {
            let e = frag_ends.iter().copied().filter(|&e| e <= cut).max().unwrap_or(moov_end);
            let want = all.iter().filter(|s| (s.offset + s.size as u64) as usize <= e).count();
            let got = opens(&f[..cut]);
            if got.iter().any(|g| g.as_ref().ok() != Some(&want)) && bad.len() < 6 {
                bad.push((cut, want, got));
            }
        }
        println!("{name}: {} B, cuts {}..={}, {} fragments; mismatches (first 6): {bad:?}", f.len(), moov_end, f.len(), frag_ends.len());
        assert!(bad.is_empty(), "{name}: cut -> (want, [open, open_indexed, open_partial]): {bad:?}");
    }
}

/// A cut inside the `moov`: refused by every open (no panic).
#[test]
fn torn_moof_cut_inside_the_moov_refuses() {
    for (name, f) in files() {
        let m = tops(&f).into_iter().find(|b| &b.2 == b"moov").unwrap();
        for cut in m.0 + 1..m.1 {
            for (i, g) in opens(&f[..cut]).iter().enumerate() {
                assert!(matches!(g, Err(e) if e != "PANIC"), "{name}: cut {cut} inside the moov, open #{i}: {g:?}");
            }
        }
    }
}

/// A zero-filled hole in the middle (the third fragment's moof and mdat): refused BY NAME by every open. Zeros from inside
/// the last fragment to the end (a power cut on a volume that grew the file first) open as the tear they are.
#[test]
fn torn_moof_zero_hole_refused_zero_tail_opens() {
    for (name, f) in files() {
        let t = tops(&f);
        let moofs: Vec<(usize, usize, [u8; 4])> = t.iter().copied().filter(|b| &b.2 == b"moof").collect();
        let third_end = t.iter().find(|b| b.0 >= moofs[2].0 && &b.2 == b"mdat").unwrap().1;
        let mut hole = f.clone();
        hole[moofs[2].0..third_end].fill(0);
        for (i, g) in opens(&hole).iter().enumerate() {
            assert!(matches!(g, Err(e) if e.contains("zero-filled hole")), "{name}: open #{i}: {g:?}");
        }
        let last = moofs.last().unwrap().0;
        let mut tail = f.clone();
        tail[last + 5..].fill(0);
        let whole = Demuxer::open(f.clone()).unwrap();
        let want: usize = (0..whole.tracks().len()).map(|i| whole.track_samples(i).filter(|s| (s.offset as usize) < last).count()).sum();
        for (i, g) in opens(&tail).iter().enumerate() {
            assert_eq!(g.as_ref().ok(), Some(&want), "{name}: zero tail, open #{i}: {g:?}");
        }
    }
}
