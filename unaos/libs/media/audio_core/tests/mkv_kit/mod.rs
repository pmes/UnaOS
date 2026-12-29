// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A Matroska file of one sound track, written byte by byte so that a test can have it say anything.
#![allow(dead_code)]

use demux_core::{ReadAt, ReadFault};

pub fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    [id, &(body.len() as u64 | 1 << 56).to_be_bytes()[..], body].concat()
}

/// One sound track of `frames` (20 ms apart), `cut` bytes stripped from the front of each and stated in the track.
pub fn file(codec: &[u8], private: &[u8], delay: u64, rate: f64, bits: u8, frames: &[Vec<u8>], cut: usize) -> Vec<u8> {
    padded(codec, private, delay, rate, bits, frames, cut, &[])
}

/// [`file`] with a DiscardPadding (its raw bytes) on the packets named.
#[allow(clippy::too_many_arguments)]
pub fn padded(codec: &[u8], private: &[u8], delay: u64, rate: f64, bits: u8, frames: &[Vec<u8>], cut: usize, pads: &[(usize, Vec<u8>)]) -> Vec<u8> {
    let prefix = &frames[0][..cut];
    let audio = [el(&[0xB5], &rate.to_be_bytes()), el(&[0x9F], &[1]), if bits > 0 { el(&[0x62, 0x64], &[bits]) } else { vec![] }].concat();
    let mut t = [el(&[0xD7], &[1]), el(&[0x83], &[2]), el(&[0x86], codec), el(&[0x63, 0xA2], private), el(&[0x56, 0xAA], &delay.to_be_bytes()), el(&[0xE1], &audio)].concat();
    if cut > 0 {
        let c = el(&[0x50, 0x34], &[el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], prefix)].concat());
        t.extend(el(&[0x6D, 0x80], &el(&[0x62, 0x40], &c)));
    }
    let mut cl = el(&[0xE7], &[0]);
    for (k, f) in frames.iter().enumerate() {
        assert_eq!(&f[..cut], prefix, "every frame starts with the prefix");
        let block = |flags: u8| [&[0x81], &(k as i16).wrapping_mul(20).to_be_bytes()[..], &[flags], &f[cut..]].concat();
        match pads.iter().find(|(at, _)| *at == k) {
            Some((_, pad)) => cl.extend(el(&[0xA0], &[el(&[0xA1], &block(0)), el(&[0x75, 0xA2], pad)].concat())),
            None => cl.extend(el(&[0xA3], &block(0x80))),
        }
    }
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()));
    let seg = [info, el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &t)), el(&[0x1F, 0x43, 0xB6, 0x75], &cl)].concat();
    [el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska")), el(&[0x18, 0x53, 0x80, 0x67], &seg)].concat()
}

/// A source that never offers its bytes as a slice (ring 3's shape).
pub struct Src(pub Vec<u8>);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.0.read_at(offset, buf)
    }
}
