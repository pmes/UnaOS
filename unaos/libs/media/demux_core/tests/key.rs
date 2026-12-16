// SPDX-License-Identifier: LGPL-3.0-or-later
//! SOURCEINDEX-ONE (LEDGER SR1401): `demux_core::key`, the one `SourceIndex` answer over a Demuxer, over a file the tree's
//! own writer makes (`build::mkv` with Cues: keyframes at 0, 1, .. 5 s). No committed media.

use demux_core::build::{self, MkvOptions};
use demux_core::{key, Demuxer, Timebase};

const MS: i64 = 1_000_000;

fn cues_webm() -> Vec<u8> {
    build::mkv(&[build::test_pattern_track(1, 32, 32, 10, 60, 10)], &MkvOptions { cues: true, cluster_blocks: 7, ..Default::default() })
}

#[test]
fn sourceindexone_keyframe_on_an_indexed_reel_is_the_whole_files() {
    let full = Demuxer::open(cues_webm()).unwrap();
    let idx = Demuxer::open_indexed(cues_webm()).unwrap();
    assert!(idx.indexed() && !full.indexed());
    let mut differs = 0;
    for t in [0, 999 * MS, 2_500 * MS, 3_000 * MS, 5_900 * MS, 99_000 * MS] {
        let whole = full.keyframe_before(0, t).map(|x| x.1);
        assert_eq!(key::keyframe_ns(&idx, 0, t), whole, "indexed, t={t}");
        assert_eq!(key::keyframe_ns(&full, 0, t), whole, "whole, t={t}");
        // the copy the bench retires: the keyframe asked of the open window alone
        differs += (idx.keyframe_before(0, t).map(|x| x.1) != whole) as usize;
    }
    assert!(differs > 0, "the window-only answer is not the file's (the difference SR1401 removes)");
    assert!(idx.samples().is_empty(), "the caller's demuxer is untouched: the span is read into a share");
}

#[test]
fn sourceindexone_duration_is_the_longest_stream() {
    // two streams of different lengths (6 s and 3 s): the reel lasts its longest
    let two = build::mkv(&[build::test_pattern_track(1, 32, 32, 10, 60, 10), build::test_pattern_track(2, 16, 16, 10, 30, 10)], &MkvOptions::default());
    let d = Demuxer::open(two).unwrap();
    let (a, b) = (d.tracks()[0].duration_ns, d.tracks()[1].duration_ns);
    assert!(a > b, "{a} {b}");
    assert_eq!(key::duration_ns(&d, &[1, 0]), Some(a));
    assert_eq!(key::duration_ns(&d, &[1]), Some(b));
    assert_eq!(key::duration_ns(&d, &[]), None);
    assert_eq!(key::duration_ns(&d, &[7]), None, "a track the reel has not: none");
}

#[test]
fn sourceindexone_whole_ticks_keeps_a_microsecond_of_slack() {
    let tb = Timebase { num: 1, den: 25 };
    // the host's arithmetic, byte for byte, on each side of a tick boundary
    let host = |ns: u64| ((ns as i128 + 1_000) * 25 / 1_000_000_000) as i64;
    for ns in [0u64, 39_999_000, 39_998_999, 40_000_000, 3_999_999_500, 3_999_998_000, u64::MAX / 2] {
        assert_eq!(key::whole_ticks(tb, ns), host(ns), "ns={ns}");
    }
    assert_eq!(key::whole_ticks(tb, 3_999_999_500), 100, "half a microsecond short of 100 ticks is 100");
    assert_eq!(key::whole_ticks(Timebase { num: 0, den: 25 }, 40_000_000), 1, "num 0 is read as 1");
    assert_eq!(key::whole_ticks(Timebase { num: 1, den: u64::MAX }, u64::MAX), i64::MAX, "saturates");
}
