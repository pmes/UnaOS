// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2070, cured by SR2080): an H.265 stream's stated tile widths, picture size and quantiser against what a picture can
//! be. The runner is demux_core's `sizes_kit`; the bits are written by this crate's own `common`.

#[allow(dead_code)]
mod common;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use common::{BitWriter, CabacEnc, PpsCfg, SpsCfg, nal, pps, sps, vps};
use hevc_core::{Budget, Decoder, Error, Refused};
use sizes_kit::{live, within};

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
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        // read to its slice's end, which comes too soon: no refusal, neither by name nor for room (SR10786)
        assert_eq!(d.decode_annexb(b), Err(Error::Truncated));
        assert!(d.pps(0).is_some_and(|p| p.num_tile_columns == 2), "the PPS is read as written");
    });
}

/// The same picture with a whole slice is decoded: two tiles of flat blocks (SR10786).
#[test]
fn a_small_picture_of_two_tiles_is_decoded() {
    let make = || {
        let mut e = CabacEnc::new(BitWriter::default(), 0, 26);
        let fresh = e.state;
        let mut first = 0;
        for k in 0..4 {
            e.split_cu((k > 1) as usize, true); // the tree block on the left is split, and in the same tile
            for _ in 0..4 {
                e.split_cu(0, false);
                e.dc_cu(1);
            }
            if k < 3 {
                e.terminate(0);
            }
            if k == 0 {
                e.terminate(1); // end_of_subset_one_bit: the second tile begins
                e.zero_align();
                first = e.bw.out.len() as u32;
                e.restart();
                e.state = fresh;
            }
        }
        let data = e.finish().out;
        let sl = common::SliceCfg { nal_type: 19, slice_type: 2, ..Default::default() };
        let mut rbsp = common::slice_header_scc(&sl, &common::SliceScc { entry_points: Some((15, vec![first - 1])), ..Default::default() }).out;
        rbsp.extend(data);
        [vps(false), sps(&SpsCfg { width: 256, height: 64, ..Default::default() }), pps_with(0, &[1]), nal(19, &rbsp)].concat()
    };
    within("a_small_picture_of_two_tiles_is_decoded", 10, 32, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        assert_eq!(d.decode_annexb(b), Ok(()));
        d.flush();
        let f = d.take_frames();
        assert!(f.len() == 1 && (f[0].width, f[0].height) == (256, 64) && f[0].planes[0].iter().all(|&v| v == 128));
    });
}

#[test]
fn a_tile_wider_than_the_picture_is_refused() {
    within("a_tile_wider_than_the_picture_is_refused", 10, 32, || stream(256, 64, true, pps_with(0, &[1 << 31, 1 << 31])), |b| {
        assert!(Decoder::new(Budget::for_host_of(64 << 20)).decode_annexb(b).is_err());
    });
}

#[test]
fn a_picture_past_every_level_is_refused() {
    within("a_picture_past_every_level_is_refused", 20, 512, || stream(16_384, 16_384, false, pps(&PpsCfg::default())), |b| {
        assert!(Decoder::new(Budget::for_host_of(16 << 30)).decode_annexb(b).is_err());
    });
}

#[test]
fn a_quantiser_past_its_range_is_refused() {
    within("a_quantiser_past_its_range_is_refused", 10, 32, || stream(256, 64, false, pps_with(i32::MAX, &[])), |b| {
        assert!(Decoder::new(Budget::for_host_of(64 << 20)).decode_annexb(b).is_err());
    });
}

#[test]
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
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        for n in hevc_core::nal::annexb_units(b) {
            let _ = d.decode_nal(n); // a player goes on to the next unit
        }
        d.flush();
    });
}

// ---- SIZECURE (LEDGER SR2080) ----

/// The largest picture a person's own files hold, 8K (8192 x 4320, level 6.2), under the budget every caller has by default.
#[test]
fn an_8k_picture_is_decoded_by_default() {
    let make = || {
        let mut s = [vps(false), sps(&SpsCfg { width: 8192, height: 4320, log2_ctb: 5, ..Default::default() }), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
        let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, false), 0, 26);
        for k in 0..256 * 135 {
            if k > 0 {
                e.terminate(0);
            }
            e.split_cu(0, false);
            e.dc_cu(1);
        }
        s.extend(nal(19, &e.finish().out));
        s
    };
    within("an_8k_picture_is_decoded_by_default", 120, 768, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(2 << 30));
        d.decode_annexb(b).unwrap();
        d.flush();
        let f = d.take_frames();
        assert!(f.len() == 1 && (f[0].width, f[0].height) == (8192, 4320) && f[0].planes[0].iter().all(|&v| v == 128));
    });
    // Four times its samples is the limit; five times what a phone's stream holds of 4:2:0 at ten bits (two references and the
    // picture itself, 5.6 bytes a sample), and the seven its level allows, is under the memory.
    let (b, px) = (Budget::for_host_of(16 << 30), 8192 * 4320u64);
    assert!(b.max_output >= 4 * px && b.max_bytes >= 5 * 3 * px * 56 / 10 && b.max_bytes >= 2 * 7 * px * 56 / 10 && b.max_work >= 4 * 4 * px);
}

/// A grey film: its P pictures have no chroma to predict.
#[test]
fn a_grey_p_picture_is_decoded() {
    let make = || {
        let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, chroma_format_idc: 0, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
        let x = common::InterSps { max_dec_pic_buffering_minus1: 4, ..Default::default() };
        let mut s = [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat();
        let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, true), 0, 26);
        for k in 0..4 {
            e.pcm_cu_fmt(0, 4, 8, 8, &[7; 256], &[], &[], (1, 1));
            if k < 3 {
                e.terminate(0);
            }
        }
        s.extend(nal(19, &e.finish().out));
        s.extend(common::picture(&common::p_slice(1, vec![(-1, true)]), common::skip_picture));
        s
    };
    within("a_grey_p_picture_is_decoded", 10, 32, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        d.decode_annexb(b).unwrap();
        d.flush();
        let f = d.take_frames();
        assert!(f.len() == 2 && f.iter().all(|f| f.planes[0].iter().all(|&v| v == 7) && f.planes[1].is_empty()));
    });
}

/// Sixteen references that the stream never sent are sixteen whole pictures: the memory is asked before each.
#[test]
fn missing_references_are_held_to_the_budget() {
    let make = || {
        let mut s = [vps(false), sps(&SpsCfg { width: 1920, height: 1088, ..Default::default() }), pps(&PpsCfg::default())].concat();
        let gone = (1..=16).map(|k| (-k, true)).collect();
        s.extend(common::picture(&common::p_slice(200, gone), |e| e.finish().out));
        s
    };
    within("missing_references_are_held_to_the_budget", 20, 128, make, |b| {
        let mut d = Decoder::new(Budget { max_bytes: 64 << 20, ..Budget::for_host_of(64 << 20) });
        d.set_conceal(true);
        assert_eq!(d.budget().max_bytes, 64 << 20);
        assert_eq!(d.decode_annexb(b), Err(Error::Refused(Refused::Bytes)));
    });
}

/// Pictures of ten bytes: a film goes over so many samples and no more, in one call or in twenty thousand.
#[test]
fn a_film_of_small_pictures_ends() {
    let make = || {
        let mut s = stream(8192, 4320, false, pps(&PpsCfg::default()));
        let one = s.split_off(s.len() - 14);
        assert!(one.starts_with(&[0, 0, 0, 1, 19 << 1]) || one.windows(3).any(|w| w == [0, 0, 1]), "{one:?}");
        for _ in 0..20_000 {
            s.extend(&one);
        }
        s
    };
    within("a_film_of_small_pictures_ends", 60, 768, make, |b| {
        let units: Vec<&[u8]> = hevc_core::nal::annexb_units(b);
        assert!(units.len() > 20_000);
        let room = Budget { max_work: 1 << 28, ..Budget::for_host_of(2 << 30) };
        let work = Err(Error::Refused(Refused::Work));
        let sample: Vec<u8> = units.iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect();
        let mut d = Decoder::new(room);
        assert!(d.decode_sample(&sample).is_err());
        assert_eq!(d.decode_nal(units[3]), work);
        // One count over all the calls: a few pictures of the room, and then the film is over.
        let mut d = Decoder::new(room);
        let refused = units.iter().filter(|u| d.decode_nal(u) == work).count();
        assert!(refused >= units.len() - 16, "{refused} of {}", units.len());
    });
}

/// A picture after a refused one is decoded: a refusal leaves the decoder whole.
#[test]
fn a_refusal_does_not_end_the_stream() {
    within("a_refusal_does_not_end_the_stream", 10, 32, || stream(256, 64, true, pps_with(0, &[1 << 31, 1 << 31])), |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        assert!(d.decode_annexb(b).is_err());
        let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, false), 0, 26);
        e.split_cu(0, false);
        e.dc_cu(1);
        let good = [sps(&SpsCfg { width: 32, height: 32, log2_ctb: 5, ..Default::default() }), pps(&PpsCfg { init_qp: 26, ..Default::default() }), nal(19, &e.finish().out)].concat();
        d.decode_annexb(&good).unwrap();
        d.flush();
        assert_eq!(d.take_frames().len(), 1);
    });
}

/// A header states 21,120 entry points, a VPS 1,024 sets of timing, in a few bytes each: what is not there is not read.
#[test]
fn a_header_is_not_read_past_its_bytes() {
    let make = || {
        // 20 columns by 22 rows of tiles with wavefronts: up to 20 x 270 entry points of 32 bits a slice.
        let mut p = BitWriter::default();
        p.ue(0);
        p.ue(0);
        p.u(0, 7);
        p.ue(0);
        p.ue(0);
        p.ue(0);
        p.u(0, 3);
        p.se(0);
        p.se(0);
        p.u(0, 4);
        p.u(3, 2); // tiles, wavefronts
        p.ue(19);
        p.ue(21);
        p.bit(1); // uniform
        p.bit(1);
        p.bit(1);
        p.u(0, 3);
        p.ue(0);
        p.u(0, 2);
        p.trailing();
        let mut b = BitWriter::default();
        b.u(0b10, 2);
        b.ue(0);
        b.ue(2);
        b.se(0);
        b.bit(1);
        b.ue(20 * 270 - 1);
        b.ue(31);
        b.trailing();
        let mut s = [sps(&SpsCfg { width: 8192, height: 4320, log2_ctb: 4, log2_max_tb: 4, ..Default::default() }), nal(34, &p.out)].concat();
        let (slice, vps) = (nal(19, &b.out), hrds());
        for _ in 0..20_000 {
            s.extend(&slice);
            s.extend(&vps);
        }
        s
    };
    within("a_header_is_not_read_past_its_bytes", 10, 64, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        for (i, u) in hevc_core::nal::annexb_units(b).into_iter().enumerate() {
            if i < 2 {
                d.decode_nal(u).unwrap();
                continue;
            }
            assert!(d.decode_nal(u).is_err());
        }
    });
}

/// A VPS that says 1,024 hrd_parameters() and has none.
fn hrds() -> Vec<u8> {
    let mut b = BitWriter::default();
    b.u(0, 4);
    b.u(3, 2);
    b.u(0, 6);
    b.u(6, 3); // seven sub-layers
    b.bit(1);
    b.u(0xffff, 16);
    b.u(0, 44);
        b.u(0, 44);
    b.u(0, 8);
    b.u(0, 16); // no sub-layer profile or level
    b.bit(0);
    b.ue(1);
    b.ue(0);
    b.ue(0);
    b.u(0, 6);
    b.ue(0);
    b.bit(1); // timing
    b.u(1, 32);
    b.u(1, 32);
    b.bit(0);
    b.ue(1024);
    b.trailing();
    nal(32, &b.out)
}

/// Every parameter that enters a sum or a shift, at the largest it can be written: an error, never a panic.
#[test]
fn a_parameter_past_its_range_is_refused() {
    const MOST: u32 = u32::MAX - 1;
    let sps_pcm = |min: u32, diff: u32| {
        let mut b = BitWriter::default();
        b.u(1, 8);
        b.u(0, 44);
    b.u(0, 44);
        b.u(93, 8);
        for v in [0, 1, 64, 64] {
            b.ue(v);
        }
        b.bit(0);
        for v in [0, 0, 4] {
            b.ue(v);
        }
        b.bit(1);
        for v in [0, 0, 0, 0, 3, 0, 3, 0, 0] {
            b.ue(v);
        }
        b.u(0b0001, 4); // scaling lists, amp, sao off; pcm on
        b.u(0x77, 8);
        b.ue(min);
        b.ue(diff);
        b.bit(1);
        for _ in 0..40 {
            b.bit(1);
        }
        b.trailing();
        b.out
    };
    for (min, diff) in [(MOST, 0), (0, MOST), (2, MOST)] {
        assert_eq!(hevc_core::ps::parse_sps(&sps_pcm(min, diff)), Err(Error::Invalid(if min == MOST { "log2_min_pcm_luma_coding_block_size_minus3" } else { "log2_diff_max_min_pcm_luma_coding_block_size" })));
    }
    // log2_parallel_merge_level_minus2, then the range extension's fields in turn.
    let pps_ext = |merge: u32, f: [u32; 4], list: u32| {
        let mut b = BitWriter::default();
        for v in [0, 0] {
            b.ue(v);
        }
        b.u(0, 7);
        for v in [0, 0, 0] {
            b.ue(v);
        }
        b.u(0b010, 3); // transform skip
        b.ue(0);
        b.ue(0);
        b.u(0, 4);
        b.u(0, 2);
        b.u(0, 4); // slices, deblocking, scaling, lists
        b.ue(merge);
        b.u(0b01, 2);
        b.u(0b1000_0000, 8); // the range extension
        b.ue(f[0]);
        b.u(0b01, 2);
        b.ue(f[1]);
        b.ue(0);
        b.ue(list);
        b.se(0);
        b.ue(f[2]);
        b.ue(f[3]);
        b.trailing();
        hevc_core::ps::parse_pps(&b.out).map(|p| p.log2_parallel_merge_level)
    };
    assert_eq!(pps_ext(4, [3, 3, 6, 6], 23), Ok(6), "the largest of each is read");
    assert_eq!(pps_ext(MOST, [0; 4], 0), Err(Error::Invalid("log2_parallel_merge_level_minus2")));
    for i in 0..4 {
        let mut f = [0; 4];
        f[i] = MOST;
        assert!(matches!(pps_ext(0, f, 0), Err(Error::Invalid(_))), "{i}");
    }
    assert_eq!(pps_ext(0, [0; 4], MOST), Err(Error::Invalid("cb_qp_offset_list / cr_qp_offset_list")));
    // The slice header: slice_qp_delta, num_long_term_pics, delta_chroma_log2_weight_denom, abs_delta_rps_minus1.
    let mut set = BitWriter::default();
    set.bit(1); // inter_ref_pic_set_prediction_flag
    set.ue(0);
    set.bit(0);
    set.ue(i32::MAX as u32);
    set.trailing();
    let sets = [hevc_core::ps::StRps::default()];
    assert!(hevc_core::ps::parse_st_rps(&mut h264_core::bits::BitReader::new(&set.out), 1, 1, &sets).is_err());
    let n = hevc_core::nal::NalHeader { nal_type: 1, layer_id: 0, temporal_id: 0 };
    let (mut sp, mut pp) = (hevc_core::ps::Sps { width: 64, height: 64, log2_ctb: 6, log2_max_poc_lsb: 8, bit_depth_luma: 8, bit_depth_chroma: 8, chroma_format_idc: 1, ..Default::default() }, hevc_core::ps::Pps { init_qp: -48, num_ref_idx_l0_default_active: 1, num_ref_idx_l1_default_active: 1, ..Default::default() });
    let head = |rest: &dyn Fn(&mut BitWriter)| {
        let mut b = BitWriter::default();
        b.bit(1);
        b.ue(0);
        b.ue(1); // P
        b.u(0, 8);
        b.bit(0);
        b.ue(0);
        b.ue(0);
        rest(&mut b);
        b.trailing();
        b.out
    };
    let qp = head(&|b| {
        b.bit(0);
        b.ue(0);
        b.ue(u32::MAX - 1); // slice_qp_delta -(2^31 - 1)
    });
    assert_eq!(hevc_core::slice::parse_slice_header(&qp, &n, &sp, &pp, None), Err(Error::Invalid("SliceQpY out of range")));
    pp.weighted_pred_flag = true;
    let denom = head(&|b| {
        b.bit(0);
        b.ue(7);
        b.ue(u32::MAX - 2); // delta_chroma_log2_weight_denom 2^31 - 1
    });
    assert_eq!(hevc_core::slice::parse_slice_header(&denom, &n, &sp, &pp, None), Err(Error::Invalid("delta_chroma_log2_weight_denom")));
    sp.long_term_ref_pics_present_flag = true;
    sp.lt_ref_pic_poc_lsb_sps = vec![0; 32];
    sp.used_by_curr_pic_lt_sps_flag = vec![true; 32];
    let long = head(&|b| {
        b.ue(32);
        b.ue(MOST);
    });
    assert_eq!(hevc_core::slice::parse_slice_header(&long, &n, &sp, &pp, None), Err(Error::Invalid("num_long_term_pics")));
}

/// Thirty-two long-term pictures, each a million cycles further back than the last: a picture that far is none of the stream's.
#[test]
fn a_long_term_picture_past_every_stream_is_refused() {
    let make = || {
        let cfg = SpsCfg { width: 32, height: 32, ..Default::default() };
        let x = common::InterSps { max_dec_pic_buffering_minus1: 4, long_term_refs: true, ..Default::default() };
        let mut b = BitWriter::default();
        b.bit(1);
        b.ue(0);
        b.ue(1);
        b.u(9, 8);
        b.bit(0);
        b.ue(0);
        b.ue(0);
        b.ue(16);
        for _ in 0..16 {
            b.u(0, 8);
            b.bit(1);
            b.bit(1);
            b.ue(1 << 20);
        }
        b.bit(0);
        b.ue(0);
        b.se(0);
        b.bit(1);
        b.trailing();
        [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg::default()), nal(1, &b.out)].concat()
    };
    within("a_long_term_picture_past_every_stream_is_refused", 10, 32, make, |b| {
        assert_eq!(Decoder::new(Budget::for_host_of(64 << 20)).decode_annexb(b), Err(Error::Invalid("delta_poc_msb_cycle_lt")));
    });
}

/// A stream whose pictures wait for 2^32 others shows them all the same: no more than a DPB's sixteen wait.
#[test]
fn a_reorder_depth_past_the_dpb_does_not_keep_every_picture() {
    let make = || {
        let x = common::InterSps { max_dec_pic_buffering_minus1: u32::MAX - 1, max_num_reorder_pics: u32::MAX - 1, ..Default::default() };
        let mut s = [vps(false), nal(33, &common::sps_rbsp_ext(&SpsCfg { width: 32, height: 32, log2_ctb: 5, ..Default::default() }, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
        for poc in 0..40u32 {
            let cfg = common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: poc, ..Default::default() };
            let mut e = CabacEnc::new(common::slice_header(&cfg), 0, 26);
            e.split_cu(0, false);
            e.dc_cu(1);
            s.extend(nal(1, &e.finish().out));
        }
        s
    };
    within("a_reorder_depth_past_the_dpb_does_not_keep_every_picture", 10, 32, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        for (i, u) in hevc_core::nal::annexb_units(b).into_iter().enumerate() {
            d.decode_nal(u).unwrap_or_else(|e| panic!("unit {i}: {e}"));
        }
        assert!(d.take_frames().len() >= 40 - 17, "they leave as others come");
        d.flush();
    });
}

// ---- SIZEREAD-2: the cure read again by another hand ----

/// An 8K film with every reference its level allows (six, level 6.2), ten bits, is decoded in the desktop's room. Asked at a sixteenth of the size
/// with a sixteenth of the room: everything that is held is counted by the picture's samples.
#[test]
fn a_film_with_every_reference_of_its_level_is_decoded() {
    let (w, h) = (2048, 1088);
    let make = || {
        let cfg = SpsCfg { width: w, height: h, log2_ctb: 5, bit_depth: 10, ..Default::default() };
        let x = common::InterSps { max_dec_pic_buffering_minus1: 6, max_num_reorder_pics: 2, ..Default::default() };
        let mut s = [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
        for poc in 0..10u32 {
            // I pictures that keep the six before them: what is held is the same as for P.
            let neg = (1..=poc.min(6) as i32).map(|k| (-k, true)).collect();
            let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: poc, neg, ..Default::default() }), 0, 26);
            for k in 0..(w / 32) * (h / 32) {
                if k > 0 {
                    e.terminate(0);
                }
                e.split_cu(0, false);
                e.dc_cu(1);
            }
            s.extend(nal(1, &e.finish().out));
        }
        s
    };
    within("a_film_with_every_reference_of_its_level_is_decoded", 60, 256, make, |b| {
        let host = Budget { max_bytes: 4 << 30, ..Budget::for_host_of(64 << 20) };
        for (part, ok) in [(16, true), (16 * 3, false)] {
            let mut d = Decoder::new(Budget { max_bytes: host.max_bytes / part, ..host });
            let r: Result<(), _> = hevc_core::nal::annexb_units(b).into_iter().try_for_each(|u| {
                let r = d.decode_nal(u);
                d.take_frames();
                r
            });
            assert_eq!(r.is_ok(), ok, "a {part}th of the room: {r:?}");
        }
    });
}

/// SR2109: a picture of the last order, 2^29, predicted from one of the first, -2^29, is decoded; at 2^30, which was the last, the two differed by 2^31, which
/// no i32 holds. A stream that goes on past the last is refused, picture by picture, with an error its caller sees.
#[test]
fn two_picture_orders_at_the_ends_do_not_wrap() {
    let sps = || {
        let mut b = BitWriter::default();
        b.u(0, 4);
        b.u(0, 3);
        b.bit(1);
        common::ptl(&mut b, 0);
        for v in [0, 1, 32, 32] {
            b.ue(v);
        }
        b.bit(0);
        for v in [0, 0, 12] {
            b.ue(v); // log2_max_pic_order_cnt_lsb 16
        }
        b.bit(1);
        for v in [4, 0, 0, 0, 1, 0, 2, 0, 0] {
            b.ue(v); // coding blocks 8 to 16, transform blocks 4 to 16
        }
        b.u(0, 4); // scaling lists, amp, sao, pcm
        b.ue(0);
        b.bit(1); // long-term pictures, none in the SPS
        b.ue(0);
        b.bit(1); // temporal motion vectors
        b.u(0, 3);
        b.trailing();
        nal(33, &b.out)
    };
    // A TRAIL_R slice of order `lsb`; `lt`: (lsb, the cycles of its msb if they are said), P if there are any.
    let slice = |lsb: u64, lt: &[(u64, Option<u32>)]| {
        let mut b = BitWriter::default();
        b.bit(1);
        b.ue(0);
        b.ue(if lt.is_empty() { 2 } else { 1 });
        b.u(lsb, 16);
        b.bit(0);
        b.ue(0);
        b.ue(0);
        b.ue(lt.len() as u32);
        for &(p, cycle) in lt {
            b.u(p, 16);
            b.bit(1);
            b.flag(cycle.is_some());
            if let Some(c) = cycle {
                b.ue(c);
            }
        }
        b.bit(1); // slice_temporal_mvp_enabled_flag
        if !lt.is_empty() {
            b.bit(1);
            b.ue(lt.len() as u32 - 1);
            if lt.len() > 1 {
                b.ue(1); // collocated_ref_idx
            }
            b.ue(4); // one merge candidate
        }
        b.se(0);
        b.bit(1); // loop filter across slices
        b.trailing();
        let mut e = CabacEnc::new(b, if lt.is_empty() { 0 } else { 1 }, 26);
        if !lt.is_empty() {
            return nal(1, &common::skip_picture(e));
        }
        for k in 0..4 {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k < 3 {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let make = || {
        let mut s = [vps(false), sps(), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
        let (even, odd) = (slice(0, &[]), slice(32_768, &[]));
        for k in 0..16_384 {
            s.extend(if k % 2 == 0 { &even } else { &odd }); // order 32,768 k
        }
        s.extend(slice(65_535, &[(0, Some(16_383))])); // 2^29 - 1, from -2^29
        s.extend(slice(0, &[(0, Some(16_384)), (65_535, None)])); // 2^29, from -2^29 and the last
        s.extend(slice(1, &[]));
        s.extend(slice(32_768, &[]));
        s
    };
    within("two_picture_orders_at_the_ends_do_not_wrap", 120, 64, make, |b| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        d.set_conceal(true);
        let (mut said, mut shown) = (Vec::new(), 0);
        for u in hevc_core::nal::annexb_units(b) {
            said.push(d.decode_nal(u));
            shown += d.take_frames().len();
        }
        d.flush();
        shown += d.take_frames().len();
        let past = Err(Error::Invalid("PicOrderCntVal past 2^29"));
        assert_eq!(said.split_off(said.len() - 2), [past.clone(), past]);
        assert!(said.iter().all(|r| r.is_ok()) && shown == 16_386, "{shown} shown");
        assert_eq!(d.take_generated_refs(), [-(1 << 29)]);
    });
}

// ---- HEVCJOIN (LEDGER SR10787): the frames that wait ----

/// `n` pictures in one sample of length-prefixed units, each 8 by 8, grey, and cut to one sample.
fn tiny(n: usize) -> Vec<u8> {
    let cfg = SpsCfg { width: 8, height: 8, log2_ctb: 4, log2_max_tb: 3, chroma_format_idc: 0, conf_win: Some([0, 7, 0, 7]), ..Default::default() };
    let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, true), 0, 26);
    e.part_mode_2nx2n();
    e.prev_intra(true);
    e.mpm_idx(1);
    e.cbf_luma(0, false);
    let pic = nal(19, &e.finish().out);
    let mut s = Vec::new();
    let mut put = |u: &[u8]| {
        let u = hevc_core::nal::annexb_units(u)[0];
        s.extend((u.len() as u32).to_be_bytes());
        s.extend(u);
    };
    put(&vps(false));
    put(&sps(&cfg));
    put(&pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }));
    (0..n).for_each(|_| put(&pic));
    s
}

/// A frame of one sample was counted as one byte. It is counted as what it holds: the bytes asked of the allocator, and what the process grows by, which
/// has the heap's own bytes in it; and not many times that.
#[test]
fn a_tiny_frame_that_waits_is_counted_whole() {
    const N: usize = 200_000;
    let resident = || std::fs::read_to_string("/proc/self/statm").ok()?.split(' ').nth(1)?.parse::<u64>().ok().map(|n| n * 4096);
    within("a_tiny_frame_that_waits_is_counted_whole", 60, 512, || tiny(N), |b| {
        let mut d = Decoder::new(Budget::for_host_of(4 << 30));
        let (was, before, empty) = (resident(), live(), d.held_bytes());
        d.decode_sample(b).unwrap();
        d.flush();
        let (counted, asked) = (d.held_bytes() - empty, (live() - before) as u64);
        let grown = resident().zip(was).map(|(a, b)| a - b);
        eprintln!("TINY {N} frames: counted {counted}, asked of the allocator {asked}, the process grew by {grown:?}");
        assert!(counted >= asked && counted >= N as u64 * size_of::<hevc_core::Frame>() as u64);
        if let Some(g) = grown {
            assert!(counted >= g && counted <= 4 * g);
        }
        assert_eq!(d.take_frames().len(), N);
    });
}

/// So a room of 8 MB ends such a sample, and the process stays under twice that.
#[test]
fn tiny_frames_fill_a_room() {
    within("tiny_frames_fill_a_room", 60, 16, || tiny(200_000), |b| {
        let mut d = Decoder::new(Budget::for_host_of(4 << 30).with_bytes(8 << 20));
        assert_eq!(d.decode_sample(b), Err(Error::Refused(Refused::Bytes)));
        d.flush();
        assert!(d.held_bytes() <= 8 << 20 && d.take_frames().len() > 1000);
    });
}

/// Frames of 65,536 tiny pictures fill a list of 11 MB; the next asks for 22, and the heap has 20 in all: a refusal, where the process ended. What waited is there.
#[test]
fn a_list_that_cannot_grow_is_a_refusal() {
    within("a_list_that_cannot_grow_is_a_refusal", 60, 20, || tiny(70_000), |b| {
        let mut d = Decoder::new(Budget::for_host_of(4 << 30));
        assert_eq!(d.decode_sample(b), Err(Error::Refused(Refused::Memory)));
        d.flush();
        assert!(d.take_frames().len() >= 65_536);
        // and the decoder goes on
        d.decode_sample(&tiny(3)).unwrap();
        d.flush();
        assert_eq!((d.take_lost(), d.take_frames().len()), (None, 3));
    });
}

/// 60,000 frames wait in a list of 11 MB, and there is no room for another as long.
#[test]
fn the_frames_are_taken_without_a_second_list() {
    within("the_frames_are_taken_without_a_second_list", 60, 18, || tiny(60_000), |b| {
        let mut d = Decoder::new(Budget::for_host_of(4 << 30));
        d.decode_sample(b).unwrap();
        d.flush();
        assert_eq!(d.take_frames().len(), 60_000);
        assert_eq!(d.held_bytes() >> 20, 0);
    });
}
