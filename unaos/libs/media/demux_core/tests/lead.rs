// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-MKV-READ (LEDGER SR1644): `Demuxer::lead` gives a Matroska track's first samples as the whole walk does, on every
//! shape of file, and reads no further than the block that holds the last of them.

mod spans_src;

use demux_core::build::{self, MediaTrack, MkvOptions};
use demux_core::{Demuxer, Error, OpenOptions, Sample};
use spans_src::Src;

/// 4 s: 25 fps video of `size`-byte frames (a keyframe a second) and 48 kHz mono PCM in 960-sample units.
fn film(o: &MkvOptions, size: usize) -> Vec<u8> {
    let mut v: MediaTrack = build::test_pattern_track(1, 160, 120, 25, 100, 25);
    for (i, s) in v.samples.iter_mut().enumerate() {
        s.data = vec![i as u8; size + i];
    }
    build::mkv(&[build::pcm16_track(2, 48_000, 1, &vec![500; 192_000], 960), v], o)
}
fn open(bytes: Vec<u8>) -> (std::sync::Arc<Src>, Demuxer) {
    let src = Src::new(bytes, 32 * 1024);
    let d = Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..Default::default() }).unwrap();
    assert!(d.indexed());
    (src, d)
}
fn place(s: &Sample) -> (usize, u64, u32, i64, bool) {
    (s.track_index, s.offset, s.size, s.pts, s.keyframe)
}

#[test]
fn thumbmkvread_the_walks_first_samples_on_every_shape() {
    let d = MkvOptions::default;
    let shapes = [
        ("no Cues", d()),
        ("Cues", MkvOptions { cues: true, ..d() }),
        ("unknown-size Clusters", MkvOptions { unknown_size_cluster: true, ..d() }),
        ("unknown-size Segment", MkvOptions { unknown_size_segment: true, ..d() }),
        ("BlockGroups", MkvOptions { block_groups: true, ..d() }),
        ("laced audio", MkvOptions { lace: 4, ..d() }),
        ("small Clusters", MkvOptions { cluster_blocks: 3, ..d() }),
    ];
    for (name, o) in shapes {
        let bytes = film(&o, 300);
        let walk = Demuxer::open_at(Src::new(bytes.clone(), 32 * 1024), OpenOptions::default()).unwrap();
        let (_, mut lazy) = open(bytes);
        for ti in 0..2 {
            let all: Vec<_> = walk.try_track_samples(ti).map(|s| place(&s.unwrap())).collect();
            for n in [0, 1, 2, 8, 40, 100_000] {
                let got = lazy.lead(ti, n).unwrap();
                assert_eq!(got.iter().map(place).collect::<Vec<_>>(), all[..n.min(all.len())], "{name}: track {ti}, the first {n}");
                if let (1, Some(s)) = (ti, got.first()) {
                    assert_eq!(lazy.try_packet_at(s).unwrap().data, vec![0u8; 300], "{name}: its bytes");
                }
            }
        }
        assert!(lazy.lead(7, 3).unwrap().is_empty(), "{name}: no such track");
        // The cursor stands where it stood.
        assert_eq!(lazy.try_next_packet().unwrap().unwrap().pts, 0, "{name}");
    }
    let mp4 = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 10, 5)], &Default::default());
    let d = Demuxer::open_at(Src::new(mp4, 32 * 1024), OpenOptions::default()).unwrap();
    assert!(matches!(d.lead(0, 1), Err(Error::Unsupported(_))));
}

/// 60 KB frames: the first sample costs one header; asking the cursor for it reads the Cluster's every header.
#[test]
fn thumbmkvread_reads_no_further() {
    let bytes = film(&MkvOptions { cues: true, cluster_blocks: 100, ..Default::default() }, 60_000);
    let (src, d) = open(bytes.clone());
    let at = (src.calls(), src.read());
    d.lead(1, 1).unwrap();
    let lead = (src.calls() - at.0, src.read() - at.1);
    let (src, mut d) = open(bytes);
    let at = (src.calls(), src.read());
    while d.try_next_packet().unwrap().unwrap().track != 1 {}
    let cursor = (src.calls() - at.0, src.read() - at.1);
    println!("MEASURE the first picture's place: {lead:?} (calls, bytes) by lead; its packet by the cursor {cursor:?}");
    assert_eq!(lead, (1, 32 * 1024));
    // Until SR1681, which reads less of the gaps, 34 calls and 1,114,112 bytes.
    assert_eq!(cursor, (69, 293_344));
}
