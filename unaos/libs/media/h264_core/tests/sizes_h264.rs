// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2072): an H.264 stream's stated picture size against what a level holds. The runner is
//! demux_core's `sizes_kit`; the ceiling is the kernel's whole heap on x86, 256 MiB.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use h264_core::Decoder;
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

/// One I picture of `w` by `h` macroblocks: the parameter sets, and a slice of a few bytes. `fields` doubles the height.
fn stream(w: u32, h: u32, fields: bool) -> Vec<u8> {
    let mut s = Bits::default();
    s.u(24, 0x42_00_3E).ue(0).ue(0).ue(2).ue(1).u(1, 0).ue(w - 1).ue(h - 1).u(1, !fields as u32).u(if fields { 1 } else { 0 }, 0).u(3, 0b100);
    let mut p = Bits::default();
    p.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).ue(0).ue(0).ue(0).u(3, 0);
    let mut d = Bits::default();
    d.ue(0).ue(7).ue(0).u(4, 0).ue(0).u(2, 0).ue(0).u(32, 0x5555_5555);
    [nal(0x67, &mut s), nal(0x68, &mut p), nal(0x65, &mut d)].concat()
}

/// The control: the same writer, a small picture: the parameter sets are read and the short slice is answered.
#[test]
fn a_small_picture_is_answered() {
    within("a_small_picture_is_answered", 10, 32, || stream(4, 4, false), |b| {
        let mut d = Decoder::new();
        let _ = d.decode_annexb(b);
        d.flush();
        assert_eq!(d.take_frames().len(), 1, "the picture was started");
    });
}

#[test]
#[ignore = "SR2072 open: a picture is held to 16,384 a side and not to the 139,264 macroblocks of the highest level"]
fn a_picture_past_every_level_is_refused() {
    within("a_picture_past_every_level_is_refused", 20, 256, || stream(1024, 1024, false), |b| {
        assert!(Decoder::new().decode_annexb(b).is_err());
    });
}

#[test]
#[ignore = "SR2072 open: the height in fields is doubled before it is held to anything"]
fn a_height_past_the_integers_is_refused() {
    within("a_height_past_the_integers_is_refused", 10, 32, || stream(4, 1 << 31, true), |b| {
        assert!(Decoder::new().decode_annexb(b).is_err());
    });
}
