// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2072): an H.264 stream's stated picture size against what a level holds, and
//! (CODECSIZE, SR10631) the further numbers of its headers. The runner is
//! demux_core's `sizes_kit`; the ceiling is the kernel's whole heap on x86, 256 MiB.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use h264_core::Budget;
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
        let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
        assert_eq!(d.decode_annexb(b), Ok(()), "every header is read");
        assert!(d.held_bytes() >= 64 * 64 * 3 / 2, "the picture was started");
        assert_eq!(d.lost_pictures(), 0, "and is not given up before its end");
        d.flush();
        assert_eq!((d.take_frames().len(), d.lost_pictures()), (0, 1), "it was not finished (SR10966)");
        assert_eq!(d.take_lost(), Some(h264_core::Error::Invalid("a picture without all its macroblocks")));
    });
}

#[test]
fn a_picture_past_every_level_is_refused() {
    within("a_picture_past_every_level_is_refused", 20, 256, || stream(1024, 1024, false), |b| {
        assert!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode_annexb(b).is_err());
    });
}

#[test]
fn a_height_past_the_integers_is_refused() {
    within("a_height_past_the_integers_is_refused", 10, 32, || stream(4, 1 << 31, true), |b| {
        assert!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode_annexb(b).is_err());
    });
}

/// CODECSIZE (SR10631): what a test's parameter sets and slice say beside the least.
#[derive(Default, Clone)]
struct Say {
    /// Replaces the ue(v) at this place of the SPS: 0 id, 1 log2_max_frame_num, 2 POC type, 3 its lsb, 4 references, 5 width, 6 height.
    sps: Option<(usize, u32)>,
    crop: Option<u32>,
    init_qp: u32,
    weighted: bool,
    /// (pic_order_cnt_type 1) offset_for_non_ref_pic, top to bottom, and each of the frames' as ue codes.
    poc1: Option<(u32, u32, Vec<u32>)>,
    frame_num_bits: u32,
}

fn ue(b: &mut Bits, v: u32) {
    // ue(2^32 - 2) is 31 zeros, a one, and 31 ones: written by halves, as `v + 1` has 32 bits.
    let n = 32 - (v + 1).leading_zeros();
    b.u(n - 1, 0).u(n, v + 1);
}

fn sets(say: &Say, w: u32, h: u32) -> Vec<u8> {
    let bits = say.frame_num_bits.max(4);
    let mut f = vec![0, bits - 4, 2, 0, 1, w - 1, h - 1];
    if let Some((i, v)) = say.sps {
        f[i] = v;
        f[2] = if i == 3 { 0 } else { f[2] }; // the lsb is there under POC type 0 alone
    }
    let mut s = Bits::default();
    s.u(24, 0x42_00_3E);
    ue(&mut s, f[0]);
    ue(&mut s, f[1]);
    if let Some((non_ref, bottom, each)) = &say.poc1 {
        s.ue(1).u(1, 1);
        ue(&mut s, *non_ref);
        ue(&mut s, *bottom);
        s.ue(each.len() as u32);
        each.iter().for_each(|&v| ue(&mut s, v));
    } else {
        ue(&mut s, f[2]);
        if f[2] == 0 {
            ue(&mut s, f[3]);
        }
    }
    ue(&mut s, f[4]);
    s.u(1, 1);
    ue(&mut s, f[5]);
    ue(&mut s, f[6]);
    s.u(1, 1).u(1, 0);
    match say.crop {
        Some(v) => {
            s.u(1, 1);
            (0..4).for_each(|_| ue(&mut s, v));
        }
        None => {
            s.u(1, 0);
        }
    }
    s.u(1, 0);
    let mut p = Bits::default();
    p.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(1, say.weighted as u32).u(2, 0);
    ue(&mut p, say.init_qp);
    p.ue(0).ue(0).u(3, 0);
    [nal(0x67, &mut s), nal(0x68, &mut p)].concat()
}

/// `n` Intra_16x16 macroblocks of no residual from macroblock `first`, an IDR picture's slice.
fn flat(say: &Say, first: u32, n: u32) -> Vec<u8> {
    let mut d = Bits::default();
    d.ue(first).ue(7).ue(0).u(say.frame_num_bits.max(4), 0).ue(0).u(2, 0).ue(0);
    (0..n).for_each(|_| {
        d.ue(3).ue(0).ue(0).u(1, 1);
    });
    nal(0x65, &mut d)
}

/// A P slice of `n` skipped macroblocks; `weights` are the ue codes of a weight table.
fn skipped(say: &Say, frame_num: u32, n: u32, weights: &[u32]) -> Vec<u8> {
    let mut d = Bits::default();
    d.ue(0).ue(5).ue(0).u(say.frame_num_bits.max(4), frame_num).u(2, 0);
    if say.weighted {
        d.ue(weights[0]).ue(weights[1]).u(1, 1);
        ue(&mut d, weights[2]);
        ue(&mut d, weights[3]);
        d.u(1, 0);
    }
    d.u(1, 0).ue(0).ue(n);
    nal(0x61, &mut d)
}

fn answer(b: &[u8]) -> h264_core::Result<usize> {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode_annexb(b)?;
    d.flush();
    Ok(d.take_frames().len())
}

/// The control for the writer below: a flat picture and a skipped one are two frames.
#[test]
fn a_flat_picture_and_a_skipped_one_are_read() {
    within("a_flat_picture_and_a_skipped_one_are_read", 10, 32, Vec::new, |_| {
        for say in [Say::default(), Say { poc1: Some((0, 0, vec![4])), ..Say::default() }, Say { weighted: true, ..Say::default() }] {
            assert_eq!(answer(&[sets(&say, 4, 4), flat(&say, 0, 16), skipped(&say, 1, 16, &[5, 5, 63, 0])].concat()), Ok(2));
        }
    });
}

#[test]
fn a_header_number_past_its_range_is_refused() {
    within("a_header_number_past_its_range_is_refused", 10, 32, Vec::new, |_| {
        for at in 0..7 {
            for v in [u32::MAX - 1, u32::MAX - 4, 1 << 31] {
                let say = Say { sps: Some((at, v)), ..Say::default() };
                assert!(answer(&sets(&say, 4, 4)).is_err(), "field {at} = {v}");
            }
        }
        for v in [u32::MAX - 1, u32::MAX - 2] {
            assert!(answer(&sets(&Say { init_qp: v, ..Say::default() }, 4, 4)).is_err());
            // A crop past the picture is held to it, as before: an answer either way.
            let say = Say { crop: Some(v), ..Say::default() };
            let _ = answer(&[sets(&say, 4, 4), flat(&say, 0, 16)].concat());
        }
    });
}

#[test]
fn a_weight_past_its_range_is_refused() {
    within("a_weight_past_its_range_is_refused", 10, 32, Vec::new, |_| {
        let say = Say { weighted: true, ..Say::default() };
        for w in [[5, 5, u32::MAX - 1, 0], [5, 5, u32::MAX - 2, 0], [5, 5, 0, u32::MAX - 1], [8, 5, 0, 0], [5, 8, 0, 0], [5, 5, 257, 0]] {
            assert!(answer(&[sets(&say, 4, 4), flat(&say, 0, 16), skipped(&say, 1, 16, &w)].concat()).is_err(), "{w:?}");
        }
    });
}

#[test]
fn an_order_count_past_the_integers_is_refused() {
    within("an_order_count_past_the_integers_is_refused", 10, 32, Vec::new, |_| {
        let most = u32::MAX - 2; // se: 2^31 - 1
        let say = Say { poc1: Some((most, most, vec![most; 255])), ..Say::default() };
        assert!(answer(&[sets(&say, 4, 4), flat(&say, 0, 16), skipped(&say, 1, 16, &[])].concat()).is_err());
    });
}

/// The second parameter set counts frames in 4 bits where the first had 16 and stood at 60,000.
#[test]
fn a_frame_number_under_another_count_is_answered() {
    within("a_frame_number_under_another_count_is_answered", 20, 32, Vec::new, |_| {
        let (a, b) = (Say { frame_num_bits: 16, ..Say::default() }, Say::default());
        let s = [sets(&a, 4, 4), flat(&a, 0, 16), skipped(&a, 60_000, 16, &[]), sets(&b, 4, 4), skipped(&b, 3, 16, &[])].concat();
        // a gap nobody allowed (SR10966): the last picture is made, and lost for what it is predicted from, as the one before it is; the first is shown
        let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
        assert_eq!(d.decode_annexb(&s), Err(h264_core::Error::Invalid("a picture it needs is lost")));
        d.flush();
        assert_eq!((d.take_frames().len(), d.lost_pictures()), (1, 2));
    });
}

/// The largest picture there is, all but its last macroblock, and then a megabyte of slices whose headers cannot be read: none of them looks the
/// picture through. (As many as 200,000 times 139,264 macroblocks.)
#[test]
fn an_unreadable_slice_costs_its_own_bytes() {
    let make = || {
        let say = Say::default();
        [sets(&say, 512, 272), flat(&say, 0, 512 * 272 - 1), [0, 0, 1, 0x65, 0x80].repeat(200_000)].concat()
    };
    within("an_unreadable_slice_costs_its_own_bytes", 10, 512, make, |b| {
        let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
        assert!(d.decode_annexb(b).is_err());
        d.flush();
        assert_eq!((d.take_frames().len(), d.lost_pictures()), (0, 1));
    });
}

/// A recovery point under frame numbers of 16 bits, and the pictures it speaks of under numbers of 4.
#[test]
fn a_recovery_point_under_another_count_is_answered() {
    within("a_recovery_point_under_another_count_is_answered", 20, 32, Vec::new, |_| {
        let (a, b) = (Say { frame_num_bits: 16, ..Say::default() }, Say::default());
        let mut n = Bits::default();
        n.ue(3).u(4, 0).u(1, 1);
        let point = [&[0, 0, 0, 1, 6, 6, n.0.len() as u8][..], &n.0, &[0x80]].concat();
        for whole in [16, 9] {
            let s = [sets(&a, 4, 4), flat(&a, 0, 16), point.clone(), skipped(&a, 60_000, whole, &[]), sets(&b, 4, 4), skipped(&b, 3, 16, &[]), skipped(&b, 4, 16, &[])].concat();
            for sought in [false, true] {
                let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
                if sought {
                    d.decode_annexb(&s[..s.len() / 9]).ok();
                    d.reset();
                }
                let _ = d.decode_annexb(&s);
                d.flush();
                assert!(d.take_frames().len() <= 4);
            }
        }
    });
}

/// Slices that each begin one macroblock before the last and run to the end of the picture.
#[test]
fn a_macroblock_is_decoded_once() {
    within("a_macroblock_is_decoded_once", 20, 32, Vec::new, |_| {
        let say = Say::default();
        let mut s = sets(&say, 4, 4);
        for first in (0..16).rev() {
            s.extend(flat(&say, first, 16 - first));
        }
        assert_eq!(answer(&s), Err(h264_core::Error::Invalid("slice data runs into another slice")));
    });
}

/// CODECSIZE (SR10635): sixteen frames missing from frame_num are sixteen names for one picture of samples (1.4 MB each,
/// 22 MB if every one had its own), and what is predicted from them is lost (SR10966).
#[test]
fn a_gap_is_one_picture_however_long() {
    within("a_gap_is_one_picture_however_long", 20, 10, Vec::new, |_| {
        let say = Say { sps: Some((4, 16)), frame_num_bits: 8, ..Say::default() };
        let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
        d.decode_annexb(&[sets(&say, 60, 34), flat(&say, 0, 2040), skipped(&say, 100, 2040, &[]), skipped(&say, 200, 2040, &[])].concat()).unwrap_err();
        d.flush();
        assert_eq!((d.take_frames().len(), d.lost_pictures()), (1, 2));
    });
}

/// 16 MiB for a picture of 4,096 by 2,304 with its motion: the allocator says no and the decoder says why.
#[test]
fn a_heap_that_is_full_is_an_answer() {
    within("a_heap_that_is_full_is_an_answer", 20, 16, || stream(256, 144, false), |b| {
        assert!(answer(b).is_err());
    });
}

/// The largest levels CAVLC and CABAC can write (9.2.2.1, 9.3.2.3) through every scaling and transform.
#[test]
fn a_level_past_its_range_stays_in_the_integers() {
    use h264_core::transform::*;
    for l in [i32::MAX >> 1, -(i32::MAX >> 1)] {
        for qp in [0, 23, 24, 51] {
            let (mut c, mut e) = ([l; 16], [l; 64]);
            scale4(&mut c, &[16 * 29; 16], qp, false);
            idct4_add(&c, &mut [128; 16], 0, 4);
            scale8(&mut e, &[16 * 36; 64], qp);
            idct8_add(&e, &mut [128; 64], 0, 8);
            luma_dc(&[l; 16], 16 * 29, qp);
            chroma_dc(&[l; 4], 16 * 29, qp);
        }
    }
}

/// READFIX (SR10761): a refusal is told once. A sample whose work runs out while its picture is open refused the next one too.
#[test]
fn a_refused_sample_does_not_spoil_the_next() {
    let sample = |b: &[u8]| h264_core::nal::annexb_units(b).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect::<Vec<u8>>();
    let good = [sets(&Say::default(), 2, 2), flat(&Say::default(), 0, 4)].concat();
    let work = {
        let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
        d.decode_sample(&sample(&good)).unwrap();
        d.work_done()
    };
    let filler = [&[0, 0, 0, 1, 12][..], &vec![0xFF; 1 << 20]].concat();
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30).with_work(2 * work));
    let refused = Err(h264_core::Error::Refused(h264_core::budget::Refused::Work));
    assert_eq!(d.decode_sample(&sample(&[&good[..], &filler].concat())), refused);
    assert_eq!(d.take_lost(), None);
    d.set_budget(d.budget()); // the next packet's share, as a player gives it
    assert_eq!(d.decode_sample(&sample(&good)), Ok(()));
    d.flush();
    assert_eq!(d.take_frames().len(), 1);
}

/// READFIX (SR10761): each frame that goes out asks for itself, also when all that wait go at once.
#[test]
fn a_flush_stays_in_the_room() {
    let say = Say::default();
    let mut b = [sets(&say, 40, 40), flat(&say, 0, 1600)].concat();
    b.extend(skipped(&say, 1, 1600, &[]));
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode_annexb(&b).unwrap();
    d.end_access_unit();
    let held = d.held_bytes();
    // room for what is held and half a frame
    d.set_budget(Budget::for_host_of(16 << 30).with_bytes(held + 300_000));
    d.flush();
    assert!(d.held_bytes() <= held + 300_000, "{} of {held}", d.held_bytes());
}
