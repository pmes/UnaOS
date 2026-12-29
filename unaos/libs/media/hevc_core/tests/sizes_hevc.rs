// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2070): an H.265 stream's stated tile widths, picture size and quantiser against what a picture can
//! be. The runner is demux_core's `sizes_kit`; the bits are written by this crate's own `common`.

#[allow(dead_code)]
mod common;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use common::{BitWriter, CabacEnc, PpsCfg, SpsCfg, nal, pps, sps, vps};
use hevc_core::{Decoder, Error};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// One I picture of `w` by `h` under the given PPS, whose slice holds four bytes.
fn stream(w: u32, h: u32, tiles: bool, pps: Vec<u8>) -> Vec<u8> {
    let mut s = vps(false);
    s.extend(sps(&SpsCfg { width: w, height: h, ..Default::default() }));
    s.extend(pps);
    let mut b = BitWriter::default();
    b.u(0b10, 2); // first slice segment, no_output_of_prior_pics
    b.ue(0);
    b.ue(2); // I
    b.se(0);
    b.bit(1); // loop filter across slices
    if tiles {
        b.ue(0); // num_entry_point_offsets
    }
    b.trailing();
    b.out.extend([0x55; 4]);
    s.extend(nal(19, &b.out));
    s
}

/// A PPS whose first fields are plain, with init_qp_minus26 `qp` and the explicit tile column widths `cols` (one more
/// column takes the rest).
fn pps_with(qp: i32, cols: &[u32]) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.ue(0);
    b.ue(0);
    b.u(0, 7);
    b.ue(0);
    b.ue(0);
    b.ue(if qp > 0 { 2 * qp as u32 - 1 } else { 0 });
    b.u(0, 3); // constrained intra, transform skip, cu_qp_delta
    b.se(0);
    b.se(0);
    b.u(0, 4); // slice chroma offsets, weighted, weighted bi, transquant bypass
    b.flag(!cols.is_empty());
    b.bit(0); // entropy_coding_sync
    if !cols.is_empty() {
        b.ue(cols.len() as u32);
        b.ue(0);
        b.bit(0); // uniform_spacing_flag
        for &c in cols {
            b.ue(c - 1);
        }
        b.bit(1); // loop_filter_across_tiles
    }
    b.bit(1);
    b.u(0, 3); // deblocking control, scaling list, lists modification
    b.ue(0);
    b.u(0, 2);
    b.trailing();
    nal(34, &b.out)
}

/// The control: the same writer, a small picture of two tile columns; its short slice is answered, not died on.
#[test]
fn a_small_picture_is_answered() {
    within("a_small_picture_is_answered", 10, 32, || stream(256, 64, true, pps_with(0, &[1])), |b| {
        let mut d = Decoder::new();
        assert!(!matches!(d.decode_annexb(b), Err(Error::Unsupported(_))));
        assert!(d.pps(0).is_some_and(|p| p.num_tile_columns == 2), "the PPS is read as written");
    });
}

#[test]
#[ignore = "SR2070 open: tile widths of 2^31 twice sum to nothing as u32 and pass, then index past the picture's CTBs"]
fn a_tile_wider_than_the_picture_is_refused() {
    within("a_tile_wider_than_the_picture_is_refused", 10, 32, || stream(256, 64, true, pps_with(0, &[1 << 31, 1 << 31])), |b| {
        assert!(Decoder::new().decode_annexb(b).is_err());
    });
}

#[test]
#[ignore = "SR2070 open: a picture is held to 16,888 a side and not to the 35,651,584 samples of the highest level"]
fn a_picture_past_every_level_is_refused() {
    within("a_picture_past_every_level_is_refused", 20, 512, || stream(16_384, 16_384, false, pps(&PpsCfg::default())), |b| {
        assert!(Decoder::new().decode_annexb(b).is_err());
    });
}

#[test]
#[ignore = "SR2070 open: init_qp_minus26 is added without a check (one of the parameter fields read as a bare ue or se)"]
fn a_quantiser_past_its_range_is_refused() {
    within("a_quantiser_past_its_range_is_refused", 10, 32, || stream(256, 64, false, pps_with(i32::MAX, &[])), |b| {
        assert!(Decoder::new().decode_annexb(b).is_err());
    });
}

#[test]
#[ignore = "SR2070 open: a grey picture kept for reference is read as a colour one after a new SPS, whose chroma it has not"]
fn a_reference_of_another_format_is_refused() {
    let small = |idc: u32| SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, chroma_format_idc: idc, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let make = || {
        let mut s = [vps(false), sps(&small(0)), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat();
        let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, true), 0, 26);
        for k in 0..4 {
            e.pcm_cu_fmt(0, 4, 8, 8, &[7; 256], &[], &[], (1, 1));
            if k < 3 {
                e.terminate(0);
            }
        }
        s.extend(nal(19, &e.finish().out));
        s.extend(sps(&small(1)));
        s.extend(common::picture(&common::p_slice(1, vec![(-1, true)]), common::skip_picture));
        s
    };
    within("a_reference_of_another_format_is_refused", 10, 32, make, |b| {
        let mut d = Decoder::new();
        for n in hevc_core::nal::annexb_units(b) {
            let _ = d.decode_nal(n); // a player goes on to the next unit
        }
        d.flush();
    });
}
