// SPDX-License-Identifier: LGPL-3.0-or-later
//! HEVCREXTSCC (LEDGER SR357) KATs: screen content coding pictures assembled by hand with the test kit's CABAC encoder
//! (tests/common: the palette encoder mirrors this crate's reading of H.265 v4, so these pin the decoder to hand
//! arithmetic over that reading — self-consistent, unconformed until the bench's HEVCCONF-SCC run), each decoded
//! picture compared with a picture built by hand: (a) the adaptive colour transform of a lossless intra coding unit is
//! the inverse YCgCo-R of its three DC levels; (b) a lossy one scales its luma level at qP + PpsActQpOffsetY +
//! SliceActQpOffsetY and spreads it into all three components; (c) intra block copy from the left with integer vectors
//! (motion_vector_resolution_control_idc 1) copies a pcm block; (d) a vector into the undecoded region is refused by
//! name; (e) a 4:4:4 palette coding unit with two entries, index and copy-above runs and one escape at QP 4 (levelScale
//! 64: the escape is its value), then a second unit reusing predictor entry 1 (the predictor update); (f) the same map at
//! 4:2:0 (chroma from the even luma positions, the chroma escape at an even position); (g) the palette predictor
//! synchronised across a wavefront row; plus every SCC flag present and off decodes as the stream without them.
//! HEVCSCCTAIL (LEDGER SR365): (h) weighted prediction with the current picture in RefPicList0 decodes (7.3.6.3 skips its
//! weight flags), (h2) the skip in a list holding a short-term picture and the current one, (i) the C.5.2.2 bumping with
//! the current picture's own DPB slot.

mod common;

use common::*;
use hevc_core::tables::*;
use hevc_core::{Decoder, Error, Frame};

fn decode(stream: &[u8]) -> Result<Vec<Frame>, Error> {
    let mut d = Decoder::new(hevc_core::Budget::for_host_of(64 << 20));
    d.decode_annexb(stream)?;
    d.flush();
    Ok(d.take_frames())
}

fn hdr(cfg: &SpsCfg, x: &InterSps, s: &SpsScc, p: &PpsCfg, r: &PpsRext, ps: &PpsScc) -> Vec<u8> {
    let mut v = vps(false);
    v.extend(nal(33, &sps_rbsp_scc(cfg, x, Some(s))));
    v.extend(nal(34, &pps_rbsp_scc(p, &PpsInter::default(), r, Some(ps))));
    v
}

fn pps_qp(init_qp: i32) -> PpsCfg {
    PpsCfg { init_qp, deblocking_disabled: true, ..Default::default() }
}

/// One DC level `level` (|level| >= 3) of a residual_coding() whose last position is (0, 0) at last ctxOffset `off`:
/// greater1 1, greater2 1, the sign, then coeff_abs_level_remaining |level| - 3.
fn dc(e: &mut CabacEnc, off: usize, chroma: bool, level: i32) {
    e.decision(LAST_X + off, 0);
    e.decision(LAST_Y + off, 0);
    e.decision(GT1 + if chroma { 16 } else { 0 } + 1, 1);
    e.decision(GT2 + if chroma { 4 } else { 0 }, 1);
    e.bypass((level < 0) as u32);
    e.remaining(level.unsigned_abs() - 3, 0);
}

/// 8.6.2 then the 8x8 DCT (8.6.4.2) of one DC level at qP `qp`, flat scaling, 8 bits: the flat residual.
fn dc_residual_8x8(level: i64, qp: i64) -> i32 {
    let bd_shift = 8 + 3 - 5;
    let d = ((level * 16 * ((LEVEL_SCALE[(qp % 6) as usize] as i64) << (qp / 6)) + (1 << (bd_shift - 1))) >> bd_shift).clamp(-32768, 32767);
    let g = ((64 * d + 64) >> 7).clamp(-32768, 32767);
    ((64 * g + 2048) >> 12) as i32
}

/// The 8x8 4:4:4 intra coding unit's head: (cu_transquant_bypass_flag), 2Nx2N, INTRA_DC by mpm_idx 1, chroma DM.
fn act_cu_head(e: &mut CabacEnc, bypass: bool) {
    if bypass {
        e.decision(TRANSQUANT_BYPASS, 1);
    }
    e.part_mode_2nx2n();
    e.prev_intra(true);
    e.mpm_idx(1);
    e.chroma_dm();
}

fn cfg444(w: u32, h: u32) -> SpsCfg {
    SpsCfg { width: w, height: h, log2_ctb: 4, log2_max_tb: 3, chroma_format_idc: 3, ..Default::default() }
}

#[test]
fn a_act_lossless_is_the_inverse_ycgco_r_of_the_three_levels() {
    // DC levels (rY, rCg, rCo) = (10, 6, -4) in a transquant-bypass CU: tmp = 10 - (6 >> 1) = 7; G = 7 + 6 = 13;
    // B = 7 - (-4 >> 1) = 9; R = 9 + (-4) = 5 at (0, 0) of Y, Cb, Cr over the DC prediction 128.
    let r = PpsRext { transquant_bypass: true, ..Default::default() };
    let mut s = hdr(&cfg444(8, 8), &InterSps::default(), &SpsScc::default(), &pps_qp(26), &r, &PpsScc { act: Some((false, [0; 3])), ..Default::default() });
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    act_cu_head(&mut e, true);
    e.cbf_chroma(0, true);
    e.cbf_chroma(0, true);
    e.cbf_luma(0, true);
    e.decision(TU_ACT, 1);
    dc(&mut e, 3, false, 10);
    dc(&mut e, 15, true, 6);
    dc(&mut e, 15, true, -4);
    s.extend(nal(19, &e.finish().out));
    let f = &decode(&s).expect("decode")[0];
    for (c, want) in [(0, 141), (1, 137), (2, 133)] {
        for i in 0..64 {
            assert_eq!(f.planes[c][i], if i == 0 { want } else { 128 }, "plane {c} sample {i}");
        }
    }
}

#[test]
fn b_act_lossy_adds_the_pps_and_slice_qp_offsets_to_the_luma_scale() {
    // PpsActQpOffsetY 3 + slice_act_y_qp_offset 3: the luma level 3 is scaled at qP 32 (r 10; at 26 it would be 5); with
    // rCg = rCo = 0 the inverse YCgCo-R puts r into G, B and R alike.
    let ps = PpsScc { act: Some((true, [3, 0, 0])), ..Default::default() };
    let mut s = hdr(&cfg444(8, 8), &InterSps::default(), &SpsScc::default(), &pps_qp(26), &PpsRext::default(), &ps);
    let sl = SliceCfg { nal_type: 19, slice_type: 2, deblocking_disabled: true, ..Default::default() };
    let mut e = CabacEnc::new(slice_header_scc(&sl, &SliceScc { act_qp_offset: Some([3, 0, 0]), ..Default::default() }), 0, 26);
    act_cu_head(&mut e, false);
    e.cbf_chroma(0, false);
    e.cbf_chroma(0, false);
    e.cbf_luma(0, true);
    e.decision(TU_ACT, 1);
    dc(&mut e, 3, false, 3);
    s.extend(nal(19, &e.finish().out));
    let r = dc_residual_8x8(3, 32);
    assert_eq!((r, dc_residual_8x8(3, 26)), (10, 5));
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        assert!(f.planes[c].iter().all(|&v| v as i32 == 128 + r), "plane {c}: {:?}", &f.planes[c][..8]);
    }
}

/// A 32x16 4:2:0 IDR picture of one P slice whose only reference is the current picture: a 16x16 pcm block at x = 0 (luma
/// (x * 13 + y * 7) & 255, chroma patterns), then a 2Nx2N AMVP coding unit at x = 16 with MvdL0 `mvd` in integer samples
/// (motion_vector_resolution_control_idc 1) and no residual.
fn ibc_stream(mvd: [i32; 2]) -> (Vec<u8>, [Vec<u8>; 3]) {
    ibc_stream_wp(mvd, false)
}

/// HEVCSCCTAIL (SR365): [`ibc_stream`], with `wp` the PPS's weighted_pred_flag and a pred_weight_table whose one entry
/// (the current picture) carries no flags.
fn ibc_stream_wp(mvd: [i32; 2], wp: bool) -> (Vec<u8>, [Vec<u8>; 3]) {
    ibc_stream_idc(mvd, wp, 1)
}

/// [`ibc_stream_wp`] with motion_vector_resolution_control_idc `mv_res_idc`.
fn ibc_stream_idc(mvd: [i32; 2], wp: bool, mv_res_idc: u32) -> (Vec<u8>, [Vec<u8>; 3]) {
    let cfg = SpsCfg { width: 32, height: 16, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let scc = SpsScc { curr_pic_ref: true, mv_res_idc, ..Default::default() };
    let mut s = vps(false);
    s.extend(nal(33, &sps_rbsp_scc(&cfg, &InterSps { max_dec_pic_buffering_minus1: 1, ..Default::default() }, Some(&scc))));
    let pi = PpsInter { weighted_pred: wp, ..Default::default() };
    s.extend(nal(34, &pps_rbsp_scc(&pps_qp(26), &pi, &PpsRext::default(), Some(&PpsScc { curr_pic_ref: true, ..Default::default() }))));
    let y: Vec<u16> = (0..256).map(|i| (((i % 16) * 13 + (i / 16) * 7) & 255) as u16).collect();
    let cb: Vec<u16> = (0..64).map(|i| (40 + (i % 8) * 9 + (i / 8) * 3) as u16).collect();
    let cr: Vec<u16> = (0..64).map(|i| (200 - (i % 8) * 5 - (i / 8) * 11) as u16).collect();
    let weights = wp.then(|| (3, vec![None]));
    let sl = SliceCfg { nal_type: 19, slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, weights, ..Default::default() };
    let mut e = CabacEnc::new(slice_header_scc(&sl, &SliceScc { weight_skip: vec![true], ..Default::default() }), 1, 26);
    e.split_cu(0, false);
    e.cu_skip(0, false);
    e.decision(PRED_MODE, 1);
    e.pcm_samples_fmt(4, 8, 8, &y, &cb, &cr, (2, 2));
    e.terminate(0);
    e.split_cu(0, false);
    e.cu_skip(0, false);
    e.pred_inter();
    e.part_mode_2nx2n();
    e.merge_flag(false);
    e.mvd(mvd);
    e.mvp_flag(0);
    e.rqt_root_cbf(false);
    s.extend(nal(19, &e.finish().out));
    // The picture the copy from the left makes.
    let mut want = [vec![0u8; 32 * 16], vec![0u8; 16 * 8], vec![0u8; 16 * 8]];
    for (c, (src, n)) in [(&y, 16usize), (&cb, 8), (&cr, 8)].into_iter().enumerate() {
        for yy in 0..n {
            for xx in 0..n {
                let v = src[yy * n + xx] as u8;
                want[c][yy * 2 * n + xx] = v;
                want[c][yy * 2 * n + n + xx] = v;
            }
        }
    }
    (s, want)
}

#[test]
fn c_intra_block_copy_from_the_left_with_integer_vectors() {
    // MvdL0 (-16, 0) in integer samples: mvL0 (-64, 0) quarter samples (no neighbour vector, mvp 0); the chroma vector
    // (-64, 0) eighth samples at 4:2:0 is the whole 8x8 chroma block on the left.
    let (s, want) = ibc_stream([-16, 0]);
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        assert_eq!(f.planes[c], want[c], "plane {c}");
    }
}

#[test]
fn d_intra_block_copy_into_the_undecoded_region_is_refused_by_name() {
    // mvL0 (0, 0): the reference block is the coding unit itself, whose bottom-right sample is not decoded yet.
    let (s, _) = ibc_stream([0, 0]);
    match decode(&s) {
        Err(Error::Unsupported(m)) => assert!(m.contains("HEVCREXT-SCC"), "{m}"),
        other => panic!("expected a refusal by name, got {:?}", other.map(|f| f.len())),
    }
}

const E0: [u16; 3] = [10, 20, 30];
const E1: [u16; 3] = [200, 100, 50];
const ESC: [u32; 3] = [77, 88, 99];

/// The 8x8 index map of (e) / (f): rows 0..3 index 0, rows 4..7 index 1, the escape (index 2) at (ex, 6).
fn pal_map(ex: usize) -> Vec<u8> {
    (0..64).map(|i| if i == 6 * 8 + ex { 2 } else if i / 8 < 4 { 0 } else { 1 }).collect()
}

fn run(copy: bool, len: usize) -> PalRun {
    PalRun { copy, len }
}

fn pal_sps(w: u32, h: u32, idc: u32, log2_max_tb: u32) -> (SpsCfg, SpsScc) {
    let cfg = SpsCfg { width: w, height: h, log2_ctb: 4, log2_max_tb, chroma_format_idc: idc, ..Default::default() };
    (cfg, SpsScc { palette: Some((4, 4, None)), ..Default::default() })
}

#[test]
fn e_palette_444_runs_escape_and_the_predictor_update() {
    // CU 0 (x 0): new entries E0, E1 and escape; runs in traverse scan: index 0 x 32, index 1 x 8 (row 4), copy-above x 11
    // (row 5 and row 6 x 0..2), the escape at (3, 6), index 1 to the end. QP 4: (v * 64 + 32) >> 6 = v. CU 1 (x 8):
    // palette_predictor_run 2 reuses predictor entry 1 (E1; the predictor after CU 0 is [E0, E1]), no new entry, no escape.
    let (cfg, scc) = pal_sps(16, 8, 3, 3);
    let mut s = hdr(&cfg, &InterSps::default(), &scc, &pps_qp(4), &PpsRext::default(), &PpsScc::default());
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 4);
    let map = pal_map(3);
    e.decision(PALETTE_MODE, 1);
    e.palette_coding(&PalCu {
        log2: 3,
        max_size: 4,
        pred_size: 0,
        reuse: &[],
        new: &[E0, E1],
        escape: true,
        map: &map,
        runs: &[run(false, 32), run(false, 8), run(true, 11), run(false, 1), run(false, 12)],
        transpose: false,
        esc: &[(6 * 8 + 3, ESC)],
        bypass_cu: false,
        sub: (1, 1),
        bit_depth: 8,
    });
    e.decision(PALETTE_MODE, 1);
    e.palette_coding(&PalCu {
        log2: 3,
        max_size: 4,
        pred_size: 2,
        reuse: &[1],
        new: &[],
        escape: false,
        map: &[0; 64],
        runs: &[run(false, 64)],
        transpose: false,
        esc: &[],
        bypass_cu: false,
        sub: (1, 1),
        bit_depth: 8,
    });
    s.extend(nal(19, &e.finish().out));
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        for y in 0..8 {
            for x in 0..16 {
                let want = if x >= 8 {
                    E1[c]
                } else {
                    match map[y * 8 + x] {
                        0 => E0[c],
                        1 => E1[c],
                        _ => ESC[c] as u16,
                    }
                };
                assert_eq!(f.planes[c][y * 16 + x] as u16, want, "plane {c} ({x}, {y})");
            }
        }
    }
}

#[test]
fn f_palette_420_takes_chroma_from_the_even_luma_positions() {
    // The map of (e) with the escape at (2, 6): every chroma sample (x, y) takes the index at luma (2x, 2y), so chroma
    // (1, 3) is the escape and its Cb / Cr escape values are coded (x and y even).
    let (cfg, scc) = pal_sps(8, 8, 1, 3);
    let mut s = hdr(&cfg, &InterSps::default(), &scc, &pps_qp(4), &PpsRext::default(), &PpsScc::default());
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 4);
    let map = pal_map(2);
    e.decision(PALETTE_MODE, 1);
    e.palette_coding(&PalCu {
        log2: 3,
        max_size: 4,
        pred_size: 0,
        reuse: &[],
        new: &[E0, E1],
        escape: true,
        map: &map,
        runs: &[run(false, 32), run(false, 8), run(true, 10), run(false, 1), run(false, 13)],
        transpose: false,
        esc: &[(6 * 8 + 2, ESC)],
        bypass_cu: false,
        sub: (2, 2),
        bit_depth: 8,
    });
    s.extend(nal(19, &e.finish().out));
    let f = &decode(&s).expect("decode")[0];
    let pick = |c: usize, i: u8| match i {
        0 => E0[c],
        1 => E1[c],
        _ => ESC[c] as u16,
    };
    for i in 0..64 {
        assert_eq!(f.planes[0][i] as u16, pick(0, map[i]), "luma {i}");
    }
    for c in 1..3 {
        for y in 0..4 {
            for x in 0..4 {
                assert_eq!(f.planes[c][y * 4 + x] as u16, pick(c, map[2 * y * 8 + 2 * x]), "plane {c} ({x}, {y})");
            }
        }
    }
}

#[test]
fn g_the_palette_predictor_follows_the_wavefront_sync() {
    // 3x2 CTBs of 16 with entropy_coding_sync, one 16x16 palette coding unit each, no escape. Row 0: CTU 0 new A; CTU 1
    // no reuse, new B — the predictor stored after CTU 1 is [B, A]; CTU 2 no reuse, new C (the row ends on [C, B, A]).
    // Row 1, synchronised from the storage: CTU 3 reuses entry 0 (B; C if the row-0 predictor ran on, nothing if
    // initialised), CTU 4 entry 1 of [B, A] (A), CTU 5 entry 0 of [A, B] (A).
    const A: [u16; 3] = [40, 50, 60];
    const B: [u16; 3] = [220, 30, 140];
    const C: [u16; 3] = [90, 170, 15];
    let (cfg, scc) = pal_sps(48, 32, 3, 4);
    let mut s = hdr(&cfg, &InterSps::default(), &scc, &pps_qp(26), &PpsRext::default(), &PpsScc { wpp: true, ..Default::default() });
    let flat = [0u8; 256];
    let one = [run(false, 256)];
    let cu = |pred_size: usize, reuse: &'static [usize], new: &'static [[u16; 3]]| (pred_size, reuse, new);
    let ctus = [cu(0, &[], &[A]), cu(1, &[], &[B]), cu(2, &[], &[C]), cu(2, &[0], &[]), cu(2, &[1], &[]), cu(2, &[0], &[])];
    let mut e = CabacEnc::new(BitWriter::default(), 0, 26);
    let mut first_len = 0;
    let mut wpp_state = e.state;
    for (k, &(pred_size, reuse, new)) in ctus.iter().enumerate() {
        e.split_cu(0, false);
        e.decision(PALETTE_MODE, 1);
        e.palette_coding(&PalCu {
            log2: 4,
            max_size: 4,
            pred_size,
            reuse,
            new,
            escape: false,
            map: &flat,
            runs: &one,
            transpose: false,
            esc: &[],
            bypass_cu: false,
            sub: (1, 1),
            bit_depth: 8,
        });
        if k < 5 {
            e.terminate(0); // end_of_slice_segment_flag
        }
        if k == 1 {
            wpp_state = e.state; // 9.3.2.4: the contexts stored after the row's second CTU
        }
        if k == 2 {
            e.terminate(1); // end_of_subset_one_bit, then byte_alignment()
            e.zero_align();
            first_len = e.bw.out.len();
            e.restart();
            e.state = wpp_state; // row 1 starts from the stored contexts (9.3.1)
        }
    }
    let data = e.finish().out;
    let sl = SliceCfg { nal_type: 19, slice_type: 2, deblocking_disabled: true, ..Default::default() };
    let mut rbsp = slice_header_scc(&sl, &SliceScc { entry_points: Some((15, vec![first_len as u32 - 1])), ..Default::default() }).out;
    rbsp.extend(data);
    s.extend(nal(19, &rbsp));
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        for y in 0..32 {
            for x in 0..48 {
                let want = match (x / 16, y / 16) {
                    (0, 0) | (1, 1) | (2, 1) => A[c],
                    (2, 0) => C[c],
                    _ => B[c],
                };
                assert_eq!(f.planes[c][y * 48 + x] as u16, want, "plane {c} ({x}, {y})");
            }
        }
    }
}

#[test]
fn every_scc_flag_present_and_off_decodes_as_the_stream_without_them() {
    // An SPS and a PPS carrying sps_scc_extension() / pps_scc_extension() with every tool off (the PPS with an empty
    // initializer list) decode one INTRA_DC picture as the same stream without the extensions does.
    let cfg = SpsCfg { width: 16, height: 16, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let body = || {
        let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
        e.split_cu(0, false);
        e.dc_cu_fmt(1, 1);
        nal(19, &e.finish().out)
    };
    let mut plain = vps(false);
    plain.extend(nal(33, &sps_rbsp_ext(&cfg, &InterSps::default())));
    plain.extend(nal(34, &pps_rbsp_rext(&pps_qp(26), &PpsInter::default(), &PpsRext::default())));
    plain.extend(body());
    let mut scc = hdr(&cfg, &InterSps::default(), &SpsScc::default(), &pps_qp(26), &PpsRext::default(), &PpsScc { initializers: Some(vec![]), ..Default::default() });
    scc.extend(body());
    let (a, b) = (decode(&plain).expect("plain"), decode(&scc).expect("scc"));
    assert_eq!(a[0].planes, b[0].planes);
    assert!(b[0].planes.iter().all(|p| p.iter().all(|&v| v == 128)));
}

#[test]
fn h_weighted_prediction_with_the_current_picture_skips_its_weights() {
    // RefPicList0 is the current picture alone: pred_weight_table is luma_log2_weight_denom and the chroma delta only;
    // the inferred weights (2^denom, offset 0) make the copy (c)'s picture. HEVCREXTSCC refused this by name.
    let (s, want) = ibc_stream_wp([-16, 0], true);
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        assert_eq!(f.planes[c], want[c], "plane {c}");
    }
}

#[test]
fn h2_the_weight_table_reads_the_short_term_entry_and_skips_the_current_picture() {
    use hevc_core::nal::parse_header;
    use hevc_core::ps::{parse_pps, parse_sps};
    use hevc_core::slice::parse_slice_header;
    let cfg = SpsCfg { width: 32, height: 16, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let sps = parse_sps(&sps_rbsp_scc(&cfg, &InterSps { max_dec_pic_buffering_minus1: 2, ..Default::default() }, Some(&SpsScc { curr_pic_ref: true, ..Default::default() }))).unwrap();
    let pi = PpsInter { weighted_pred: true, ..Default::default() };
    let pps = parse_pps(&pps_rbsp_scc(&pps_qp(26), &pi, &PpsRext::default(), Some(&PpsScc { curr_pic_ref: true, ..Default::default() }))).unwrap();
    // A TRAIL_R P slice: RefPicList0 = {POC - 1 (short-term), the current picture}; entry 0 carries delta_luma_weight 5
    // and luma_offset -3, entry 1 no flags; then five_minus_max_num_merge_cand 2.
    let sl = SliceCfg {
        nal_type: 1,
        slice_type: 1,
        poc_lsb: 1,
        neg: vec![(-1, true)],
        num_ref: Some((2, 1)),
        weights: Some((2, vec![Some((5, -3)), None])),
        five_minus_max_num_merge_cand: 2,
        deblocking_disabled: true,
        ..Default::default()
    };
    let rbsp = slice_header_scc(&sl, &SliceScc { weight_skip: vec![false, true], ..Default::default() }).out;
    let nal = parse_header(&[1 << 1, 1]).unwrap();
    let h = parse_slice_header(&rbsp, &nal, &sps, &pps, None).expect("header");
    let w = h.pred_weights.expect("pred_weight_table");
    assert_eq!(w.l0.luma, vec![(4 + 5, -3), (4, 0)]);
    assert_eq!(w.l0.chroma, vec![[(4, 0); 2]; 2]);
    assert_eq!(h.max_num_merge_cand, 3);
}

/// HEVCSCCTAIL (SR365): an IDR (POC 0) then a TRAIL_R (POC 1, empty RPS) 16x16 pcm I picture under an SPS of
/// sps_max_dec_pic_buffering_minus1 1 and sps_max_num_reorder_pics 1, the PPS's curr_pic_ref `curr`, its
/// deblocking on with `filter`.
fn two_pictures(curr: bool, filter: bool) -> (Vec<u8>, Vec<u8>) {
    let cfg = SpsCfg { width: 16, height: 16, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let x = InterSps { max_dec_pic_buffering_minus1: 1, max_num_reorder_pics: 1, ..Default::default() };
    let mut s = vps(false);
    s.extend(nal(33, &sps_rbsp_scc(&cfg, &x, Some(&SpsScc { curr_pic_ref: true, ..Default::default() }))));
    s.extend(nal(34, &pps_rbsp_scc(&PpsCfg { init_qp: 26, deblocking_disabled: !filter, ..Default::default() }, &PpsInter::default(), &PpsRext::default(), Some(&PpsScc { curr_pic_ref: curr, ..Default::default() }))));
    let pic = |nal_type: u8, poc_lsb: u32, v: u16| {
        let sl = SliceCfg { nal_type, slice_type: 2, poc_lsb, deblocking_disabled: !filter, ..Default::default() };
        let mut e = CabacEnc::new(slice_header(&sl), 0, 26);
        e.pcm_cu_fmt(0, 4, 8, 8, &[v; 256], &[v; 64], &[v; 64], (2, 2));
        nal(nal_type, &e.finish().out)
    };
    s.extend(pic(19, 0, 10));
    (s, pic(1, 1, 20))
}

#[test]
fn i_the_current_picture_takes_a_dpb_slot_of_its_own() {
    // the slot is the second version's: without a loop filter there is none (SR10780)
    for (curr, filter, early) in [(true, true, 1), (true, false, 0), (false, true, 0), (false, false, 0)] {
        let (first, second) = two_pictures(curr, filter);
        let mut d = Decoder::new(hevc_core::Budget::for_host_of(64 << 20));
        d.decode_annexb(&first).expect("first");
        d.decode_annexb(&second).expect("second");
        // C.5.2.2 before POC 1: POC 0 waits for output (reorder 1); the DPB of 2 is full only with POC 1's own slot.
        let mut frames = d.take_frames();
        assert_eq!(frames.len(), early, "curr_pic_ref {curr}, filter {filter}");
        d.flush();
        frames.extend(d.take_frames());
        assert_eq!(frames.iter().map(|f| (f.poc, f.planes[0][0])).collect::<Vec<_>>(), vec![(0, 10), (1, 20)], "curr_pic_ref {curr}, filter {filter}");
    }
}

// ---- HEVCJOIN (LEDGER SR10779): the rules of SR10774 that only the conformance streams showed, each by a stream made by hand ----

fn refused_region(s: &[u8]) {
    match decode(s) {
        Err(Error::Unsupported(m)) => assert!(m.contains("HEVCREXT-SCC"), "{m}"),
        other => panic!("expected a refusal by name, got {:?}", other.map(|f| f.len())),
    }
}

/// Rule 1: a vector to the current picture is in whole samples with use_integer_mv_flag 0 too. In quarters (-16, 0) is 4 samples: the block itself.
#[test]
fn j_a_vector_to_the_current_picture_is_in_whole_samples() {
    let (s, want) = ibc_stream_idc([-16, 0], false, 0);
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        assert_eq!(f.planes[c], want[c], "plane {c}");
    }
}

/// Rule 4: tu_residual_act_flag is read for an NxN intra unit whose four intra_chroma_pred_mode are 4. The levels and the sums are (a)'s, in the
/// first of four 4x4 blocks.
#[test]
fn k_act_of_an_nxn_unit_with_four_derived_chroma_modes() {
    let r = PpsRext { transquant_bypass: true, ..Default::default() };
    let mut s = hdr(&cfg444(8, 8), &InterSps::default(), &SpsScc::default(), &pps_qp(26), &r, &PpsScc { act: Some((false, [0; 3])), ..Default::default() });
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    e.decision(TRANSQUANT_BYPASS, 1);
    e.decision(PART_MODE, 0); // NxN
    (0..4).for_each(|_| e.prev_intra(true));
    (0..4).for_each(|_| e.mpm_idx(1));
    (0..4).for_each(|_| e.chroma_dm());
    e.cbf_chroma(0, true);
    e.cbf_chroma(0, true);
    for k in 0..4 {
        e.cbf_chroma(1, k == 0);
        e.cbf_chroma(1, k == 0);
        e.cbf_luma(1, k == 0);
        if k == 0 {
            e.decision(TU_ACT, 1);
            dc(&mut e, 0, false, 10);
            dc(&mut e, 15, true, 6);
            dc(&mut e, 15, true, -4);
        }
    }
    s.extend(nal(19, &e.finish().out));
    let f = &decode(&s).expect("decode")[0];
    for (c, want) in [(0, 141), (1, 137), (2, 133)] {
        for i in 0..64 {
            assert_eq!(f.planes[c][i], if i == 0 { want } else { 128 }, "plane {c} sample {i}");
        }
    }
}

/// Rule 5: a lossy unit's colour transform has no lifting: G = Y + Cg, B = Y - Cg - Co, R = Y - Cg + Co.
#[test]
fn l_act_of_a_lossy_unit_has_no_lifting() {
    let ps = PpsScc { act: Some((false, [0; 3])), ..Default::default() };
    let mut s = hdr(&cfg444(8, 8), &InterSps::default(), &SpsScc::default(), &pps_qp(26), &PpsRext::default(), &ps);
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    act_cu_head(&mut e, false);
    e.cbf_chroma(0, true);
    e.cbf_chroma(0, true);
    e.cbf_luma(0, true);
    e.decision(TU_ACT, 1);
    dc(&mut e, 3, false, 9);
    dc(&mut e, 15, true, 5);
    dc(&mut e, 15, true, -4);
    s.extend(nal(19, &e.finish().out));
    let [y, cg, co] = [9, 5, -4].map(|l| dc_residual_8x8(l, 26));
    assert!(cg > 1 && co < -1, "{cg} {co}: with lifting the sums would be the same");
    let f = &decode(&s).expect("decode")[0];
    for (c, want) in [y + cg, y - cg - co, y - cg + co].into_iter().enumerate() {
        assert!(f.planes[c].iter().all(|&v| v as i32 == 128 + want), "plane {c}: {want}, {:?}", &f.planes[c][..8]);
    }
}

/// HEVCJOIN (SR10782): the three things that let a loop filter on, and none.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Filter {
    None,
    Deblock,
    Sao,
    Override,
}

/// An IDR picture of 8x8 pcm samples, then one 8x8 unit that predicts from it: from list 0 by `a` alone, or by `a` and from list 1 by `b`.
/// `curr`: the PPS lets the current picture be referred to, and it stands second in each list. `filter`: what would let a
/// loop filter on (one block has no edge to filter, and no slice turns one on).
fn one_8x8(curr: bool, filter: Filter, a: [i32; 2], b: Option<[i32; 2]>) -> Vec<u8> {
    let (deblocking_disabled, deblocking_override) = (filter != Filter::Deblock, filter == Filter::Override);
    let base = SliceCfg { deblocking_disabled, deblocking_override, sps_sao: filter == Filter::Sao, ..Default::default() };
    let cfg = SpsCfg { width: 8, height: 8, log2_ctb: 4, log2_max_tb: 3, sao: filter == Filter::Sao, pcm: Some((8, 8, 3, 3, true)), ..Default::default() };
    let x = InterSps { max_dec_pic_buffering_minus1: 2, ..Default::default() };
    let mut s = hdr(&cfg, &x, &SpsScc { curr_pic_ref: true, ..Default::default() }, &PpsCfg { init_qp: 26, deblocking_disabled, deblocking_override, ..Default::default() }, &PpsRext::default(), &PpsScc { curr_pic_ref: curr, ..Default::default() });
    let y: Vec<u16> = (0..64).map(|i| ((i % 8) * (i % 8) * 4 + (i / 8) * 3) as u16).collect();
    let mut e = CabacEnc::new(slice_header(&SliceCfg { nal_type: 19, slice_type: 2, ..base.clone() }), 0, 26);
    e.part_mode_2nx2n();
    e.pcm_samples_fmt(3, 8, 8, &y, &[90; 16], &[150; 16], (2, 2));
    s.extend(nal(19, &e.finish().out));
    let slice_type = if b.is_some() { 0 } else { 1 };
    let n = if curr { 2 } else { 1 };
    let sl = SliceCfg { num_ref: Some((n, n)), five_minus_max_num_merge_cand: 4, nal_type: 1, poc_lsb: 1, neg: vec![(-1, true)], slice_type, ..base };
    let mut e = CabacEnc::new(slice_header(&sl), init_type(slice_type), 26);
    e.cu_skip(0, false);
    e.pred_inter();
    e.part_mode_2nx2n();
    e.merge_flag(false);
    if b.is_some() {
        e.pred_bi(1);
    }
    for v in [Some(a), b].into_iter().flatten() {
        e.ref_idx(0, n);
        e.mvd(v);
        e.mvp_flag(0);
    }
    e.rqt_root_cbf(false);
    s.extend(nal(1, &e.finish().out));
    s
}

/// Rule 6: where the current picture may be referred to, an 8x8 block of two different vectors, neither of whole samples, keeps the first alone.
#[test]
fn m_an_8x8_block_of_two_fractional_vectors_keeps_the_first() {
    let last = |s: &[u8]| decode(s).expect("decode").pop().unwrap().planes;
    let (a, b) = ([5, 0], [-6, 0]);
    let one = last(&one_8x8(true, Filter::Deblock, a, None));
    // each of the three alone is enough (SR10782)
    for f in [Filter::Deblock, Filter::Sao, Filter::Override] {
        assert_eq!(last(&one_8x8(true, f, a, Some(b))), one, "{f:?}");
    }
    assert_ne!(last(&one_8x8(false, Filter::Deblock, a, Some(b))), one, "two are two where the current picture is no reference");
    let bare = last(&one_8x8(true, Filter::None, a, Some(b)));
    assert_eq!(bare, last(&one_8x8(false, Filter::None, a, Some(b))), "and where no loop filter may be on (SR10780)");
    assert_ne!(bare, last(&one_8x8(true, Filter::None, a, None)));
    assert_ne!(last(&one_8x8(true, Filter::Deblock, a, Some([-8, 0]))), last(&one_8x8(true, Filter::Deblock, a, None)), "and where one is whole");
    assert_eq!(last(&one_8x8(true, Filter::Deblock, a, Some([-8, 0]))), last(&one_8x8(false, Filter::Deblock, a, Some([-8, 0]))));
}

/// Rule 7: a collocated block that was copied from its own picture gives its vector, as one to a long-term picture. The second picture's right half
/// takes it as its predictor for the current picture, with no difference: a predictor of nothing would point at the block itself.
#[test]
fn n_the_vector_of_a_copied_block_is_a_predictor_in_the_next_picture() {
    let cfg = SpsCfg { width: 32, height: 16, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let x = InterSps { max_dec_pic_buffering_minus1: 2, temporal_mvp: true, ..Default::default() };
    let mut s = hdr(&cfg, &x, &SpsScc { curr_pic_ref: true, ..Default::default() }, &pps_qp(26), &PpsRext::default(), &PpsScc { curr_pic_ref: true, ..Default::default() });
    let half = |sl: &SliceCfg, v: u16, refs: u32, mvd: [i32; 2]| {
        let mut e = CabacEnc::new(slice_header(sl), 1, 26);
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.decision(PRED_MODE, 1);
        e.pcm_samples_fmt(4, 8, 8, &[v; 256], &[v + 1; 64], &[v + 2; 64], (2, 2));
        e.terminate(0);
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.pred_inter();
        e.part_mode_2nx2n();
        e.merge_flag(false);
        e.ref_idx(refs - 1, refs);
        e.mvd(mvd);
        e.mvp_flag(0);
        e.rqt_root_cbf(false);
        nal(sl.nal_type, &e.finish().out)
    };
    let base = SliceCfg { slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
    s.extend(half(&SliceCfg { nal_type: 19, ..base.clone() }, 40, 1, [-16, 0]));
    let second = SliceCfg { nal_type: 1, poc_lsb: 1, neg: vec![(-1, true)], num_ref: Some((2, 1)), sps_tmvp: true, tmvp: true, ..base };
    s.extend(half(&second, 200, 2, [0, 0]));
    let f = decode(&s).expect("decode");
    for (f, v) in f.iter().zip([40, 200]) {
        for c in 0..3 {
            assert!(f.planes[c].iter().all(|&p| p == v + c as u8), "plane {c} of {v}");
        }
    }
    assert_eq!(f.len(), 2);
}

/// HEVCJOIN (SR10776): four 8x8 units of 4:4:4, three pcm, the last copied by `mv`.
fn corner(mv: [i32; 2]) -> Vec<u8> {
    let cfg = SpsCfg { width: 16, height: 16, log2_ctb: 4, log2_max_tb: 3, chroma_format_idc: 3, pcm: Some((8, 8, 3, 3, true)), ..Default::default() };
    let x = InterSps { max_dec_pic_buffering_minus1: 1, ..Default::default() };
    let mut s = hdr(&cfg, &x, &SpsScc { curr_pic_ref: true, ..Default::default() }, &pps_qp(26), &PpsRext::default(), &PpsScc { curr_pic_ref: true, ..Default::default() });
    let sl = SliceCfg { nal_type: 19, slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
    let mut e = CabacEnc::new(slice_header(&sl), 1, 26);
    e.split_cu(0, true);
    for k in 0..3 {
        e.cu_skip(0, false);
        e.decision(PRED_MODE, 1);
        e.part_mode_2nx2n();
        let p = [60 + 30 * k; 64];
        e.pcm_samples_fmt(3, 8, 8, &p, &p, &p, (1, 1));
    }
    e.cu_skip(0, false);
    e.pred_inter();
    e.part_mode_2nx2n();
    e.merge_flag(false);
    e.mvd(mv);
    e.mvp_flag(0);
    e.rqt_root_cbf(false);
    s.extend(nal(19, &e.finish().out));
    s
}

/// HEVCJOIN (SR10776): availability goes by blocks of 4x4, so a block copied from 5 up and 5 left ended in its own first one, and took 3x3 samples of
/// itself that were not decoded. It has to lie wholly left of its unit or wholly above it.
#[test]
fn o_a_block_is_not_copied_from_itself() {
    for (mv, v) in [([-8, -8], 60), ([0, -8], 90), ([-8, 0], 120)] {
        let f = &decode(&corner(mv)).expect("decode")[0];
        for y in 8..16 {
            assert!(f.planes[0][y * 16 + 8..y * 16 + 16].iter().all(|&p| p == v), "{mv:?}");
        }
    }
    for mv in [[-5, -5], [-4, -4], [-7, -7]] {
        refused_region(&corner(mv));
    }
}

/// The same for the second half of a unit: the first is predicted, and has not its residual yet.
#[test]
fn p_a_half_is_not_copied_from_the_other_half_of_its_unit() {
    let stream = |second: [i32; 2]| {
        let cfg = SpsCfg { width: 32, height: 16, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
        let x = InterSps { max_dec_pic_buffering_minus1: 1, ..Default::default() };
        let mut s = hdr(&cfg, &x, &SpsScc { curr_pic_ref: true, ..Default::default() }, &pps_qp(26), &PpsRext::default(), &PpsScc { curr_pic_ref: true, ..Default::default() });
        let sl = SliceCfg { nal_type: 19, slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
        let mut e = CabacEnc::new(slice_header(&sl), 1, 26);
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.decision(PRED_MODE, 1);
        e.pcm_samples_fmt(4, 8, 8, &[77; 256], &[77; 64], &[77; 64], (2, 2));
        e.terminate(0);
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.pred_inter();
        e.decision(PART_MODE, 0);
        e.decision(PART_MODE + 1, 1); // 2NxN
        for mvd in [[-16, 0], second] {
            e.merge_flag(false);
            e.mvd(mvd);
            e.mvp_flag(0);
        }
        e.rqt_root_cbf(false);
        s.extend(nal(19, &e.finish().out));
        s
    };
    // the second's predictor is the first's vector: no difference is 16 to the left
    let f = &decode(&stream([0, 0])).expect("decode")[0];
    assert!(f.planes.iter().all(|p| p.iter().all(|&v| v == 77)));
    refused_region(&stream([16, -8]));
}

/// Rule 3: a run's first bin takes its context by the index as coded. Two entries by turns: after the first every index is coded 0, whichever entry it
/// stands for, so all runs share one context. (In (e) the two contexts are too young to part.)
#[test]
fn q_the_context_of_a_palette_run_goes_by_the_index_as_coded() {
    let runs: Vec<PalRun> = (0..32).map(|k| run(false, if k % 2 == 0 { 1 } else { 3 })).collect();
    let mut map = [0u8; 64];
    for pos in 0..64 {
        let (x, y) = trav(3, pos, false);
        map[y * 8 + x] = (pos % 4 > 0) as u8;
    }
    let (cfg, scc) = pal_sps(8, 8, 3, 3);
    let mut s = hdr(&cfg, &InterSps::default(), &scc, &pps_qp(26), &PpsRext::default(), &PpsScc::default());
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    e.decision(PALETTE_MODE, 1);
    e.palette_coding(&PalCu {
        log2: 3,
        max_size: 4,
        pred_size: 0,
        reuse: &[],
        new: &[E0, E1],
        escape: false,
        map: &map,
        runs: &runs,
        transpose: false,
        esc: &[],
        bypass_cu: false,
        sub: (1, 1),
        bit_depth: 8,
    });
    s.extend(nal(19, &e.finish().out));
    let f = &decode(&s).expect("decode")[0];
    for c in 0..3 {
        for i in 0..64 {
            assert_eq!(f.planes[c][i] as u16, [E0, E1][map[i] as usize][c], "plane {c} sample {i}");
        }
    }
}

/// HEVCJOIN (SR10780, SR10782): under the colour transform a chroma block's QP takes the transform's offsets, the PPS's and the slice's, in the place
/// of the ordinary ones, the PPS's and the slice's, and inside the clip.
#[test]
fn r_act_offsets_stand_in_the_place_of_the_ordinary_ones() {
    // QP, the ordinary offsets (PPS, slice), the transform's (PPS, slice), the level, and the QP it is scaled at
    for (init_qp, own, act, level, qp) in [
        (26, [0, 0], [0, 0], 5, 26),
        (26, [6, 0], [0, 0], 5, 26),
        (26, [0, 6], [0, 0], 5, 26),
        (26, [0, 0], [6, 0], 5, 32),
        (26, [0, 0], [0, 6], 5, 32),
        (26, [-12, 5], [4, 2], 5, 32),
        (51, [0, 0], [6, 0], 3, 51), // 51 inside the clip, 57 after it
        (51, [0, 0], [0, -6], 3, 45),
        (0, [0, 0], [-6, -6], 90, 0),
    ] {
        for c in [1, 2] {
            let one = |v: i32| if c == 1 { [v, 0] } else { [0, v] };
            let of = |v: i32| [0, one(v)[0], one(v)[1]];
            let ps = PpsScc { act: Some((true, of(act[0]))), ..Default::default() };
            let p = PpsCfg { cb_qp_offset: one(own[0])[0], cr_qp_offset: one(own[0])[1], slice_chroma_qp: true, ..pps_qp(init_qp) };
            let mut s = hdr(&cfg444(8, 8), &InterSps::default(), &SpsScc::default(), &p, &PpsRext::default(), &ps);
            let sl = SliceCfg { nal_type: 19, slice_type: 2, deblocking_disabled: true, chroma_qp_offset: Some(one(own[1])), ..Default::default() };
            let mut e = CabacEnc::new(slice_header_scc(&sl, &SliceScc { act_qp_offset: Some(of(act[1])), ..Default::default() }), 0, init_qp);
            act_cu_head(&mut e, false);
            e.cbf_chroma(0, c == 1);
            e.cbf_chroma(0, c == 2);
            e.cbf_luma(0, false);
            e.decision(TU_ACT, 1);
            dc(&mut e, 15, true, level);
            s.extend(nal(19, &e.finish().out));
            let r = dc_residual_8x8(level as i64, qp);
            assert!(r != 0 && r.abs() < 128, "{r}");
            let f = &decode(&s).expect("decode")[0];
            // Cg: G + r, B - r, R - r; Co: B - r, R + r
            for (k, want) in (if c == 1 { [r, -r, -r] } else { [0, -r, r] }).into_iter().enumerate() {
                assert!(f.planes[k].iter().all(|&v| v as i32 == 128 + want), "component {c}, QP {init_qp}, {own:?}, {act:?}, plane {k}: {want}, {:?}", &f.planes[k][..8]);
            }
        }
    }
    assert_ne!(dc_residual_8x8(5, 26), dc_residual_8x8(5, 32));
}

/// HEVCJOIN (SR10784): the cloud seat's probe (its evidence hevcaccept/probe/overlap.rs): three pcm blocks of 16x16, then one copied by `mvs`, a vector
/// a prediction block. The source may not meet the coding unit: neither its own first 4x4 block, nor its first half, whose residual is not added yet.
#[test]
fn s_a_source_does_not_meet_its_coding_unit() {
    let stream = |mvs: &[[i32; 2]]| {
        let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
        let scc = SpsScc { curr_pic_ref: true, mv_res_idc: 1, ..Default::default() };
        let x = InterSps { max_dec_pic_buffering_minus1: 1, ..Default::default() };
        let mut s = hdr(&cfg, &x, &scc, &pps_qp(26), &PpsRext::default(), &PpsScc { curr_pic_ref: true, ..Default::default() });
        let sl = SliceCfg { nal_type: 19, slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
        let mut e = CabacEnc::new(slice_header(&sl), 1, 26);
        for _ in 0..3 {
            e.split_cu(0, false);
            e.cu_skip(0, false);
            e.decision(PRED_MODE, 1);
            e.pcm_samples_fmt(4, 8, 8, &[200; 256], &[90; 64], &[90; 64], (2, 2));
            e.terminate(0);
        }
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.pred_inter();
        if mvs.len() == 1 {
            e.part_mode_2nx2n();
        } else {
            e.decision(PART_MODE, 0);
            e.decision(PART_MODE + 1, 1); // 2NxN
        }
        for &v in mvs {
            e.merge_flag(false);
            e.mvd(v);
            e.mvp_flag(0);
        }
        e.rqt_root_cbf(false);
        s.extend(nal(19, &e.finish().out));
        s
    };
    // the second vector is coded against the first
    for good in [&[[-16, -16]][..], &[[-16, 0]], &[[0, -16]], &[[0, -16], [0, 0]]] {
        let f = &decode(&stream(good)).expect("decode")[0];
        assert!(f.planes[0].iter().all(|&v| v == 200), "{good:?}");
    }
    for bad in [&[[0, 0]][..], &[[-15, -15]], &[[-12, -12]], &[[-11, -12]], &[[0, -16], [0, 8]]] {
        refused_region(&stream(bad));
    }
}
