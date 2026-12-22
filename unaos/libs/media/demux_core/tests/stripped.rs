// SPDX-License-Identifier: LGPL-3.0-or-later
//! Matroska header stripping (ContentCompAlgo 3), the contract a player relies on: every packet road hands the payload
//! with the track's `frame_prefix` in front ONCE, so a caller that puts it there again breaks the frame (STRIAPREFIXTWICE:
//! ring-3 STRIA.ELF did). The file is assembled here; no fixture carries the encoding.

use demux_core::testkit::el;
use demux_core::{Demuxer, OpenOptions};
use std::sync::Arc;

const PREFIX: [u8; 3] = [0x9D, 0x01, 0x2A];

/// One V_VP8 track, header-stripped, `n` keyframe SimpleBlocks 40 ms apart whose stored payload is `[k; 4]`.
fn film(n: u8) -> Vec<u8> {
    let stripping = el(&[0x50, 0x34], &[el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], &PREFIX)].concat());
    let encodings = el(&[0x6D, 0x80], &el(&[0x62, 0x40], &stripping));
    let size = [el(&[0xB0], &[16]), el(&[0xBA], &[16])].concat();
    let track = [el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP8"), el(&[0xE0], &size), encodings].concat();
    let mut cluster = el(&[0xE7], &[0]);
    for k in 0..n {
        cluster.extend(el(&[0xA3], &[&[0x81, 0, k * 40, 0x80][..], &[k; 4]].concat()));
    }
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()));
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &track));
    let segment = [info, tracks, el(&[0x1F, 0x43, 0xB6, 0x75], &cluster)].concat();
    [el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska")), el(&[0x18, 0x53, 0x80, 0x67], &segment)].concat()
}

/// A source that never offers its bytes as a slice (ring 3's shape).
struct Src(Vec<u8>);
impl demux_core::ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, demux_core::ReadFault> {
        self.0.read_at(offset, buf)
    }
}

#[test]
fn stripped_header_is_in_front_of_every_packet_once() {
    let bytes = film(5);
    for mut d in [Demuxer::open(bytes.clone()).unwrap(), Demuxer::open_at(Arc::new(Src(bytes)), OpenOptions::default()).unwrap()] {
        assert_eq!(d.tracks()[0].frame_prefix, PREFIX);
        for k in 0..5u8 {
            let want = [&PREFIX[..], &[k; 4]].concat();
            let s = d.sample(0, k as u64).unwrap().unwrap();
            assert_eq!(d.try_packet_at(&s).unwrap().data, want);
            assert_eq!(d.try_next_packet().unwrap().unwrap().data, want);
        }
        assert!(d.try_next_packet().unwrap().is_none());
    }
}
