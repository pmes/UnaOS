// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! READFIX (LEDGER SR10754): the pictures one H.264 packet holds beyond the first wait to be taken, and the decoder's budget counts
//! them, as H.265's (exec-rmbp-sizeread SR2108). The runner is demux_core's `sizes_kit`.

#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use gneiss_pal::dsp::demux::{Codec, Demuxer, Packet, Track, build};
use gneiss_pal::dsp::video::{VideoDecoder, h264::H264Decoder};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

#[derive(Default)]
struct Bits(Vec<u8>, usize);
impl Bits {
    fn u(&mut self, n: u32, v: u32) -> &mut Bits {
        for i in (0..n).rev() {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.1 % 8);
            self.1 += 1;
        }
        self
    }
    fn ue(&mut self, v: u32) -> &mut Bits {
        let n = 32 - (v + 1).leading_zeros();
        self.u(n - 1, 0).u(n, v + 1)
    }
}

fn nal(ty: u8, b: &mut Bits) -> Vec<u8> {
    b.u(1, 1);
    let mut out = vec![0, 0, 0, 1, ty];
    for &x in &b.0 {
        if x <= 3 && out.ends_with(&[0, 0]) {
            out.push(3); // emulation prevention
        }
        out.push(x);
    }
    out
}

/// Ten flat grey key pictures of `mb` by `mb` macroblocks with their parameter sets: one packet.
fn ten(mb: u32) -> Vec<u8> {
    let (mut s, mut p) = (Bits::default(), Bits::default());
    s.u(24, 0x42_00_3E).ue(0).ue(0).ue(2).ue(1).u(1, 0).ue(mb - 1).ue(mb - 1).u(1, 1).u(3, 0b100);
    p.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).ue(0).ue(0).ue(0).u(3, 0);
    let mut o = [nal(0x67, &mut s), nal(0x68, &mut p)].concat();
    for k in 0..10 {
        let mut d = Bits::default();
        d.ue(0).ue(7).ue(0).u(4, 0).ue(k % 2).u(2, 0).ue(0);
        for _ in 0..mb * mb {
            d.ue(3).ue(0).ue(0).u(1, 1); // I_16x16 by DC, no coefficients
        }
        o.extend(nal(0x65, &mut d));
    }
    o
}

fn track(side: u16) -> Track {
    let samples = vec![build::SampleSpec { data: vec![0], dts: 0, pts: 0, duration: 40, keyframe: true }];
    let file = build::mp4(&[build::MediaTrack { spec: build::TrackSpec::test_pattern(1, side, side, 25), samples }], &build::Mp4Options::default());
    let mut t = Demuxer::open(file).unwrap().tracks()[0].clone();
    (t.codec, t.config) = (Codec::Avc, Vec::new());
    t
}

fn packet(t: &Track, k: i64, b: &[u8]) -> Packet {
    Packet { track: t.id, pts: k, dts: k, duration: 1, keyframe: true, data: b.to_vec(), discard_ns: 0 }
}

#[test]
fn frames_that_wait_are_held_to_the_budget() {
    within("frames_that_wait_are_held_to_the_budget", 120, 160, || ten(64), |b| {
        let t = track(1024);
        let mut d = H264Decoder::within(&t, h264_core::Budget::for_host().with_bytes(64 << 20)).unwrap();
        for k in 0..20 {
            if let Err(e) = d.decode(&packet(&t, k, b)) {
                assert!(k > 0 && e.to_string().contains("over the budget: bytes held"), "{k}: {e}");
                return;
            }
        }
        panic!("twenty packets of ten pictures were taken in the room of forty");
    });
}

/// What goes in comes out: ten pictures a packet, one taken a packet, the rest at the end.
#[test]
fn a_packet_of_ten_loses_no_picture() {
    let (t, b) = (track(64), ten(4));
    let mut d = H264Decoder::new(&t).unwrap();
    let mut out = Vec::new();
    for k in 0..3 {
        out.extend(d.decode(&packet(&t, k, &b)).unwrap());
    }
    assert_eq!(out.len(), 3);
    out.extend(d.flush());
    assert_eq!((out.len(), out.iter().map(|f| f.pts_ns).is_sorted()), (30, true));
}
