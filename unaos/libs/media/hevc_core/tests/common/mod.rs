// SPDX-License-Identifier: LGPL-3.0-or-later
//! HEVCPARSE test kit: a bit writer, a CABAC ENCODER written as the inverse of the decoding engine (the encoder of
//! H.264 9.3.4.2 .. 9.3.4.6, which H.265's engine shares: the flush ends with the 1 that is the stop / alignment bit),
//! and builders for hand-assembled VPS / SPS / PPS / slice NAL units. Used only by the tests (HEVCTESTKIT owes one
//! shared copy with h264_core's tests/structure.rs).
#![allow(dead_code)]

// hevc_core's own unit tests take this file too, and that crate has no std (SR10783)
extern crate alloc;
#[allow(unused_imports)]
use alloc::{vec, vec::Vec};
use h264_core::tables::{RANGE_TAB_LPS, TRANS_IDX_LPS, TRANS_IDX_MPS};
use hevc_core::cabac::initial_contexts;
use hevc_core::tables::*;

#[derive(Default, Clone)]
pub struct BitWriter {
    pub out: Vec<u8>,
    pub n: usize,
}

impl BitWriter {
    pub fn bit(&mut self, b: u32) {
        if self.n % 8 == 0 {
            self.out.push(0);
        }
        if b != 0 {
            *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
        }
        self.n += 1;
    }
    pub fn u(&mut self, v: u64, n: u32) {
        for i in (0..n).rev() {
            self.bit(((v >> i) & 1) as u32);
        }
    }
    pub fn flag(&mut self, b: bool) {
        self.bit(b as u32);
    }
    pub fn ue(&mut self, v: u32) {
        let x = v as u64 + 1;
        let len = 64 - x.leading_zeros();
        for _ in 0..len - 1 {
            self.bit(0);
        }
        self.u(x, len);
    }
    pub fn se(&mut self, v: i32) {
        self.ue(if v > 0 { (2 * v - 1) as u32 } else { (-2 * v) as u32 });
    }
    pub fn aligned(&self) -> bool {
        self.n % 8 == 0
    }
    pub fn zero_align(&mut self) {
        while !self.aligned() {
            self.bit(0);
        }
    }
    /// rbsp_trailing_bits / byte_alignment(): a 1, then zeros.
    pub fn trailing(&mut self) {
        self.bit(1);
        self.zero_align();
    }
}

/// The CABAC encoder.
pub struct CabacEnc {
    pub bw: BitWriter,
    low: u32,
    range: u32,
    outstanding: u32,
    first: bool,
    pub state: [u8; 460],
}

impl CabacEnc {
    /// An encoder appending to `bw` (byte aligned), contexts initialised for (initType, SliceQpY).
    pub fn new(bw: BitWriter, init_type: usize, qp: i32) -> CabacEnc {
        assert!(bw.aligned());
        CabacEnc { bw, low: 0, range: 510, outstanding: 0, first: true, state: initial_contexts(init_type, qp) }
    }
    fn put_bit(&mut self, b: u32) {
        if self.first {
            self.first = false;
        } else {
            self.bw.bit(b);
        }
        while self.outstanding > 0 {
            self.bw.bit(1 - b);
            self.outstanding -= 1;
        }
    }
    fn renorm(&mut self) {
        while self.range < 256 {
            if self.low < 256 {
                self.put_bit(0);
            } else if self.low >= 512 {
                self.low -= 512;
                self.put_bit(1);
            } else {
                self.low -= 256;
                self.outstanding += 1;
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }
    pub fn decision(&mut self, ctx: usize, bin: u32) {
        let s = self.state[ctx];
        let mut p = (s >> 1) as usize;
        let mut mps = (s & 1) as u32;
        let q = ((self.range >> 6) & 3) as usize;
        let lps = RANGE_TAB_LPS[p][q] as u32;
        self.range -= lps;
        if bin != mps {
            self.low += self.range;
            self.range = lps;
            if p == 0 {
                mps = 1 - mps;
            }
            p = TRANS_IDX_LPS[p] as usize;
        } else {
            p = TRANS_IDX_MPS[p] as usize;
        }
        self.state[ctx] = ((p as u8) << 1) | mps as u8;
        self.renorm();
    }
    pub fn bypass(&mut self, bin: u32) {
        self.low <<= 1;
        if bin != 0 {
            self.low += self.range;
        }
        if self.low >= 1024 {
            self.put_bit(1);
            self.low -= 1024;
        } else if self.low < 512 {
            self.put_bit(0);
        } else {
            self.low -= 512;
            self.outstanding += 1;
        }
    }
    pub fn bypass_bits(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.bypass((v >> i) & 1);
        }
    }
    /// TR with cRiceParam 0 in bypass bins.
    pub fn bypass_tu(&mut self, v: u32, cmax: u32) {
        for _ in 0..v {
            self.bypass(1);
        }
        if v < cmax {
            self.bypass(0);
        }
    }
    pub fn egk(&mut self, mut v: u32, mut k: u32) {
        while v >= (1 << k) {
            self.bypass(1);
            v -= 1 << k;
            k += 1;
        }
        self.bypass(0);
        self.bypass_bits(v, k);
    }
    /// coeff_abs_level_remaining (9.3.3.11) with cRiceParam `rice`.
    pub fn remaining(&mut self, v: u32, rice: u32) {
        if (v >> rice) < 4 {
            let p = v >> rice;
            for _ in 0..p {
                self.bypass(1);
            }
            self.bypass(0);
            self.bypass_bits(v & ((1 << rice) - 1), rice);
        } else {
            let mut p = 4;
            while v >= (((1u32 << (p - 2)) + 2) << rice) {
                p += 1;
            }
            for _ in 0..p {
                self.bypass(1);
            }
            self.bypass(0);
            self.bypass_bits(v - (((1 << (p - 3)) + 2) << rice), p - 3 + rice);
        }
    }
    /// HEVCREXTTOOLS (SR345): coeff_abs_level_remaining with extended_precision_processing_flag (the limited EGk of
    /// 9.3.3.12 at log2TransformRange `log2_range`): below the maximum prefix the unlimited code, at it no separator and
    /// log2TransformRange suffix bits.
    pub fn remaining_limited(&mut self, v: u32, rice: u32, log2_range: u32) {
        if (v >> rice) < 4 {
            return self.remaining(v, rice);
        }
        let max_ext = 28 - log2_range;
        let mut pre = 0;
        while pre < max_ext && v >= (((1u32 << (pre + 2)) + 2) << rice) {
            pre += 1;
        }
        for _ in 0..4 + pre {
            self.bypass(1);
        }
        let base = ((1u32 << (pre + 1)) + 2) << rice;
        if pre < max_ext {
            self.bypass(0);
            self.bypass_bits(v - base, pre + 1 + rice);
        } else {
            self.bypass_bits(v - base, log2_range);
        }
    }
    /// HEVCREXTTOOLS (SR345): cabac_bypass_alignment (9.3.4.3.6): ivlCurrRange = 256 before the aligned bypass bins.
    pub fn align(&mut self) {
        self.range = 256;
    }
    /// DecodeTerminate's encoder; a 1 flushes (the code word ends with the stop / alignment 1).
    pub fn terminate(&mut self, bin: u32) {
        self.range -= 2;
        if bin != 0 {
            self.low += self.range;
            self.range = 2;
            self.renorm();
            self.put_bit((self.low >> 9) & 1);
            self.bw.u((((self.low >> 7) & 3) | 1) as u64, 2);
        } else {
            self.renorm();
        }
    }
    /// After a terminate of 1: zero bits to the byte boundary (pcm_alignment_zero_bit / byte_alignment zeros).
    pub fn zero_align(&mut self) {
        self.bw.zero_align();
    }
    /// Re-initialise the engine (after pcm samples or at a substream) keeping the context states.
    pub fn restart(&mut self) {
        assert!(self.bw.aligned());
        self.low = 0;
        self.range = 510;
        self.outstanding = 0;
        self.first = true;
    }

    // Syntax elements with hevc_core's slots (the crate doc's layout).
    pub fn split_cu(&mut self, inc: usize, v: bool) {
        self.decision(SPLIT_CU + inc, v as u32);
    }
    pub fn part_mode_2nx2n(&mut self) {
        self.decision(PART_MODE, 1);
    }
    pub fn prev_intra(&mut self, v: bool) {
        self.decision(PREV_INTRA_LUMA, v as u32);
    }
    pub fn mpm_idx(&mut self, i: u32) {
        self.bypass_tu(i, 2);
    }
    pub fn chroma_dm(&mut self) {
        self.decision(INTRA_CHROMA, 0);
    }
    pub fn cbf_chroma(&mut self, depth: usize, v: bool) {
        self.decision(CBF_CHROMA + depth, v as u32);
    }
    pub fn cbf_luma(&mut self, depth: usize, v: bool) {
        self.decision(CBF_LUMA + if depth == 0 { 1 } else { 0 }, v as u32);
    }
    /// A 2Nx2N intra CU above the minimum size coded as INTRA_DC through mpm_idx `mpm`, no residual.
    pub fn dc_cu(&mut self, mpm: u32) {
        self.dc_cu_fmt(mpm, 1);
    }
    /// HEVCREXT (SR334): [`CabacEnc::dc_cu`] at any chroma_format_idc 1..3 for an unsplit root transform unit: at 4:2:2
    /// the two cbf_cb then the two cbf_cr (7.3.8.8), else one each.
    pub fn dc_cu_fmt(&mut self, mpm: u32, chroma_format_idc: u32) {
        self.prev_intra(true);
        self.mpm_idx(mpm);
        if chroma_format_idc != 0 {
            self.chroma_dm(); // HEVCREXTTOOLS (SR345): monochrome codes no chroma syntax
        }
        for _ in 0..[0, 2, 4, 2][chroma_format_idc as usize] {
            self.cbf_chroma(0, false);
        }
        self.cbf_luma(0, false);
    }
    // HEVCINTER (SR216) syntax elements.
    pub fn cu_skip(&mut self, inc: usize, v: bool) {
        self.decision(CU_SKIP + inc, v as u32);
    }
    /// pred_mode_flag 1 (MODE_INTRA).
    pub fn pred_mode_intra(&mut self) {
        self.decision(PRED_MODE, 1);
    }
    /// pred_mode_flag 0 (MODE_INTER).
    pub fn pred_inter(&mut self) {
        self.decision(PRED_MODE, 0);
    }
    pub fn merge_flag(&mut self, v: bool) {
        self.decision(MERGE_FLAG, v as u32);
    }
    /// merge_idx `i` with MaxNumMergeCand `max` (TR, first bin context-coded).
    pub fn merge_idx(&mut self, i: u32, max: u32) {
        for k in 0..max - 1 {
            let bin = (k < i) as u32;
            if k == 0 { self.decision(MERGE_IDX, bin) } else { self.bypass(bin) }
            if bin == 0 {
                break;
            }
        }
    }
    /// ref_idx_lX `i` with num_ref_idx_lX_active `n` (TR, two context-coded bins).
    pub fn ref_idx(&mut self, i: u32, n: u32) {
        for k in 0..n - 1 {
            let bin = (k < i) as u32;
            if k < 2 { self.decision(REF_IDX + k as usize, bin) } else { self.bypass(bin) }
            if bin == 0 {
                break;
            }
        }
    }
    /// inter_pred_idc PRED_BI of a prediction block with nPbW + nPbH != 12 at coding quadtree depth `depth`.
    pub fn pred_bi(&mut self, depth: usize) {
        self.decision(INTER_PRED_IDC + depth, 1);
    }
    /// mvd_coding() (7.3.8.9).
    pub fn mvd(&mut self, v: [i32; 2]) {
        for c in v {
            self.decision(ABS_MVD_GT0, (c != 0) as u32);
        }
        for c in v {
            if c != 0 {
                self.decision(ABS_MVD_GT1, (c.abs() > 1) as u32);
            }
        }
        for c in v {
            if c != 0 {
                if c.abs() > 1 {
                    self.egk(c.unsigned_abs() - 2, 1);
                }
                self.bypass((c < 0) as u32);
            }
        }
    }
    pub fn mvp_flag(&mut self, v: u32) {
        self.decision(MVP_FLAG, v);
    }
    pub fn rqt_root_cbf(&mut self, v: bool) {
        self.decision(RQT_ROOT_CBF, v as u32);
    }
    /// A 2^log2 coding unit with pcm_flag 1 (its quadtree split flag `split_inc` 0 coded first) holding `y` / `cb` /
    /// `cr` samples (row-major), the engine restarted after them.
    pub fn pcm_cu(&mut self, split_inc: usize, log2: u32, y: &[u16], cb: &[u16], cr: &[u16]) {
        self.pcm_cu_bits(split_inc, log2, 8, 8, y, cb, cr);
    }
    /// HEVCMAIN10 (SR311): [`CabacEnc::pcm_cu`] with PcmBitDepthY / PcmBitDepthC of `luma_bits` / `chroma_bits`.
    pub fn pcm_cu_bits(&mut self, split_inc: usize, log2: u32, luma_bits: u32, chroma_bits: u32, y: &[u16], cb: &[u16], cr: &[u16]) {
        self.pcm_cu_fmt(split_inc, log2, luma_bits, chroma_bits, y, cb, cr, (2, 2));
    }
    /// HEVCREXT (SR334): [`CabacEnc::pcm_cu_bits`] with (SubWidthC, SubHeightC) `sub`: each chroma component carries
    /// (n / SubWidthC) x (n / SubHeightC) samples (7.3.8.7).
    pub fn pcm_cu_fmt(&mut self, split_inc: usize, log2: u32, luma_bits: u32, chroma_bits: u32, y: &[u16], cb: &[u16], cr: &[u16], sub: (usize, usize)) {
        self.split_cu(split_inc, false);
        self.pcm_samples_fmt(log2, luma_bits, chroma_bits, y, cb, cr, sub);
    }
    /// HEVCREXT (SR334): pcm_flag 1 and the samples of a 2^log2 coding unit whose split flag (or, at the minimum size,
    /// part_mode) the caller wrote; the engine restarted after them.
    pub fn pcm_samples_fmt(&mut self, log2: u32, luma_bits: u32, chroma_bits: u32, y: &[u16], cb: &[u16], cr: &[u16], sub: (usize, usize)) {
        self.terminate(1);
        self.zero_align();
        let n = 1usize << log2;
        for &v in &y[..n * n] {
            self.bw.u(v as u64, luma_bits);
        }
        for p in [cb, cr].into_iter().filter(|p| !p.is_empty()) {
            for &v in &p[..(n / sub.0) * (n / sub.1)] {
                self.bw.u(v as u64, chroma_bits);
            }
        }
        self.restart();
    }

    pub fn finish(mut self) -> BitWriter {
        self.terminate(1);
        self.zero_align();
        self.bw
    }
}

/// A NAL unit (two header bytes, emulation prevention), without a start code.
pub fn nal_bytes(ty: u8, rbsp: &[u8]) -> Vec<u8> {
    let mut v = vec![ty << 1, 1];
    let mut zeros = 0;
    for &b in rbsp {
        if zeros >= 2 && b <= 3 {
            v.push(3);
            zeros = 0;
        }
        v.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    v
}

/// A NAL unit as Annex B bytes.
pub fn nal(ty: u8, rbsp: &[u8]) -> Vec<u8> {
    let mut v = vec![0, 0, 0, 1];
    v.extend(nal_bytes(ty, rbsp));
    v
}

/// profile_tier_level(1, n): Main profile, level 2 (general_level_idc 60).
pub fn ptl(b: &mut BitWriter, max_sub_layers_minus1: u32) {
    b.u(0, 2);
    b.bit(0);
    b.u(1, 5);
    b.u(0x6000_0000, 32);
    b.bit(1); // progressive
    b.bit(0);
    b.bit(0);
    b.bit(1); // frame only
    b.u(0, 44);
    b.u(60, 8);
    for _ in 0..max_sub_layers_minus1 {
        b.bit(0);
        b.bit(0);
    }
    if max_sub_layers_minus1 > 0 {
        for _ in max_sub_layers_minus1..8 {
            b.u(0, 2);
        }
    }
}

/// hrd_parameters(1, 0): NAL HRD only, one CPB, fixed picture rate.
pub fn hrd(b: &mut BitWriter) {
    b.bit(1); // nal_hrd_parameters_present_flag
    b.bit(0); // vcl
    b.bit(0); // sub_pic_hrd_params_present_flag
    b.u(2, 4); // bit_rate_scale
    b.u(3, 4); // cpb_size_scale
    b.u(23, 5);
    b.u(23, 5);
    b.u(23, 5);
    b.bit(1); // fixed_pic_rate_general_flag
    b.ue(0); // elemental_duration_in_tc_minus1
    b.ue(0); // cpb_cnt_minus1
    b.ue(999); // bit_rate_value_minus1
    b.ue(1999); // cpb_size_value_minus1
    b.bit(0); // cbr_flag
}

pub fn vps(timing: bool) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.u(0, 4);
    b.bit(1);
    b.bit(1);
    b.u(0, 6);
    b.u(0, 3);
    b.bit(1);
    b.u(0xffff, 16);
    ptl(&mut b, 0);
    b.bit(1); // vps_sub_layer_ordering_info_present_flag
    b.ue(1);
    b.ue(0);
    b.ue(0);
    b.u(0, 6); // vps_max_layer_id
    b.ue(0); // vps_num_layer_sets_minus1
    b.flag(timing);
    if timing {
        b.u(1001, 32);
        b.u(30000, 32);
        b.bit(0);
        b.ue(1); // vps_num_hrd_parameters
        b.ue(0); // hrd_layer_set_idx
        hrd(&mut b);
    }
    b.bit(0); // vps_extension_flag
    b.trailing();
    nal(32, &b.out)
}

#[derive(Clone)]
pub struct SpsCfg {
    pub width: u32,
    pub height: u32,
    pub chroma_format_idc: u32,
    pub bit_depth: u32,
    pub log2_min_cb: u32,
    pub log2_ctb: u32,
    pub log2_min_tb: u32,
    pub log2_max_tb: u32,
    pub depth_intra: u32,
    pub sao: bool,
    /// (bit depth luma, chroma, log2 min, log2 max, loop filter disabled)
    pub pcm: Option<(u32, u32, u32, u32, bool)>,
    pub strong: bool,
    pub conf_win: Option<[u32; 4]>,
    /// HEVCMAIN10 (SR311): bit_depth_chroma when it differs from `bit_depth` (None: the same).
    pub chroma_bit_depth: Option<u32>,
    /// HEVCREXT (SR334): separate_colour_plane_flag (written at chroma_format_idc 3).
    pub separate_colour_plane: bool,
    /// HEVCREXT (SR334): the nine sps_range_extension() flags in syntax order (None: no SPS extension).
    pub range_ext: Option<[bool; 9]>,
}

impl Default for SpsCfg {
    fn default() -> Self {
        SpsCfg {
            width: 64,
            height: 48,
            chroma_format_idc: 1,
            bit_depth: 8,
            log2_min_cb: 3,
            log2_ctb: 6,
            log2_min_tb: 2,
            log2_max_tb: 5,
            depth_intra: 0,
            sao: false,
            pcm: None,
            strong: false,
            conf_win: None,
            chroma_bit_depth: None,
            separate_colour_plane: false,
            range_ext: None,
        }
    }
}

pub fn sps_rbsp(c: &SpsCfg) -> Vec<u8> {
    sps_rbsp_ext(c, &InterSps::default())
}

/// HEVCINTER (SR216): the SPS fields an inter stream sets; the default writes [`sps_rbsp`]'s bits.
#[derive(Clone, Default)]
pub struct InterSps {
    pub max_dec_pic_buffering_minus1: u32,
    pub max_num_reorder_pics: u32,
    pub depth_inter: u32,
    pub amp: bool,
    pub temporal_mvp: bool,
    /// HEVCCONCEALWEIGHTEDBIDIRECT (SR774): long_term_ref_pics_present_flag (num_long_term_ref_pics_sps 0).
    pub long_term_refs: bool,
    /// sps_seq_parameter_set_id (SR10968).
    pub id: u32,
}

pub fn sps_rbsp_ext(c: &SpsCfg, x: &InterSps) -> Vec<u8> {
    sps_rbsp_scc(c, x, None)
}

/// HEVCREXTSCC (SR357): [`sps_rbsp_ext`] with sps_scc_extension() (7.3.2.2.3) when `scc` is Some.
pub fn sps_rbsp_scc(c: &SpsCfg, x: &InterSps, scc: Option<&SpsScc>) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.u(0, 4);
    b.u(0, 3);
    b.bit(1);
    ptl(&mut b, 0);
    b.ue(x.id);
    b.ue(c.chroma_format_idc);
    if c.chroma_format_idc == 3 {
        b.flag(c.separate_colour_plane);
    }
    b.ue(c.width);
    b.ue(c.height);
    match c.conf_win {
        Some(w) => {
            b.bit(1);
            for v in w {
                b.ue(v);
            }
        }
        None => b.bit(0),
    }
    b.ue(c.bit_depth - 8);
    b.ue(c.chroma_bit_depth.unwrap_or(c.bit_depth) - 8);
    b.ue(4); // log2_max_pic_order_cnt_lsb_minus4
    b.bit(1);
    b.ue(x.max_dec_pic_buffering_minus1);
    b.ue(x.max_num_reorder_pics);
    b.ue(0);
    b.ue(c.log2_min_cb - 3);
    b.ue(c.log2_ctb - c.log2_min_cb);
    b.ue(c.log2_min_tb - 2);
    b.ue(c.log2_max_tb - c.log2_min_tb);
    b.ue(x.depth_inter);
    b.ue(c.depth_intra);
    b.bit(0); // scaling_list_enabled_flag
    b.flag(x.amp);
    b.flag(c.sao);
    match c.pcm {
        Some((bl, bc, lmin, lmax, lf)) => {
            b.bit(1);
            b.u((bl - 1) as u64, 4);
            b.u((bc - 1) as u64, 4);
            b.ue(lmin - 3);
            b.ue(lmax - lmin);
            b.flag(lf);
        }
        None => b.bit(0),
    }
    b.ue(0); // num_short_term_ref_pic_sets
    b.flag(x.long_term_refs); if x.long_term_refs { b.ue(0); } // long_term_ref_pics_present_flag, num_long_term_ref_pics_sps 0
    b.flag(x.temporal_mvp); // sps_temporal_mvp_enabled_flag
    b.flag(c.strong);
    b.bit(0); // vui
    if c.range_ext.is_some() || scc.is_some() {
        b.bit(1); // sps_extension_present_flag
        b.flag(c.range_ext.is_some()); // sps_range_extension_flag
        b.u(0, 2); // multilayer, 3d
        b.flag(scc.is_some()); // sps_scc_extension_flag
        b.u(0, 4); // sps_extension_4bits
        if let Some(fl) = c.range_ext {
            for v in fl {
                b.flag(v);
            }
        }
        if let Some(s) = scc {
            b.flag(s.curr_pic_ref);
            b.flag(s.palette.is_some()); // palette_mode_enabled_flag
            if let Some((max, delta, init)) = &s.palette {
                b.ue(*max);
                b.ue(*delta);
                b.flag(init.is_some());
                if let Some(v) = init {
                    b.ue(v.len() as u32 - 1);
                    let ncomp = if c.chroma_format_idc == 0 { 1 } else { 3 };
                    for comp in 0..ncomp {
                        let bd = if comp == 0 { c.bit_depth } else { c.chroma_bit_depth.unwrap_or(c.bit_depth) };
                        for e in v {
                            b.u(e[comp] as u64, bd);
                        }
                    }
                }
            }
            b.u(s.mv_res_idc as u64, 2);
            b.flag(s.intra_boundary_filtering_disabled);
        }
    } else {
        b.bit(0); // extension
    }
    b.trailing();
    b.out
}

/// HEVCREXTSCC (SR357): the sps_scc_extension() fields a KAT sets.
#[derive(Clone, Default)]
pub struct SpsScc {
    pub curr_pic_ref: bool,
    /// palette_mode_enabled_flag: (palette_max_size, delta_palette_max_predictor_size, the initializers (Y, Cb, Cr)).
    pub palette: Option<(u32, u32, Option<Vec<[u16; 3]>>)>,
    pub mv_res_idc: u32,
    pub intra_boundary_filtering_disabled: bool,
}

/// HEVCREXTSCC (SR357): the pps_scc_extension() fields a KAT sets, and entropy_coding_sync_enabled_flag for the
/// wavefront KAT.
#[derive(Clone, Default)]
pub struct PpsScc {
    pub curr_pic_ref: bool,
    /// residual_adaptive_colour_transform_enabled_flag: (pps_slice_act_qp_offsets_present_flag, PpsActQpOffsetY / Cb / Cr).
    pub act: Option<(bool, [i32; 3])>,
    /// pps_palette_predictor_initializers_present_flag: the 8-bit (Y, Cb, Cr) initializers (may be empty).
    pub initializers: Option<Vec<[u16; 3]>>,
    pub wpp: bool,
}

/// HEVCREXTSCC (SR357): the slice header fields of the SCC KATs.
#[derive(Clone, Default)]
pub struct SliceScc {
    /// use_integer_mv_flag (written when motion_vector_resolution_control_idc is 2).
    pub use_integer_mv: Option<bool>,
    /// slice_act_y / cb / cr_qp_offset (written when pps_slice_act_qp_offsets_present_flag).
    pub act_qp_offset: Option<[i32; 3]>,
    /// (offset_len_minus1, entry_point_offset_minus1) of a wavefront slice.
    pub entry_points: Option<(u32, Vec<u32>)>,
    /// HEVCSCCTAIL (SR365): the RefPicList0 entries that are the current picture, whose pred_weight_table flags are not
    /// written (7.3.6.3); empty: every flag written.
    pub weight_skip: Vec<bool>,
}

pub fn sps(c: &SpsCfg) -> Vec<u8> {
    nal(33, &sps_rbsp(c))
}

#[derive(Clone, Default)]
pub struct PpsCfg {
    pub init_qp: i32,
    pub sign_hiding: bool,
    pub deblocking_disabled: bool,
    pub cb_qp_offset: i32,
    /// HEVCJOIN (SR10782): deblocking_filter_override_enabled_flag, with `deblocking_disabled`; pps_cr_qp_offset;
    /// pps_slice_chroma_qp_offsets_present_flag.
    pub deblocking_override: bool,
    pub cr_qp_offset: i32,
    pub slice_chroma_qp: bool,
}

pub fn pps_rbsp(c: &PpsCfg) -> Vec<u8> {
    pps_rbsp_ext(c, &PpsInter::default())
}

/// HEVCINTER (SR216): the PPS fields an inter stream sets; the default writes [`pps_rbsp`]'s bits.
#[derive(Clone, Default)]
pub struct PpsInter {
    pub weighted_pred: bool,
    pub weighted_bipred: bool,
    pub lists_modification: bool,
    /// HEVCCONCEALWEIGHTEDSLICES (SR1067): dependent_slice_segments_enabled_flag.
    pub dependent_slices: bool,
    /// pps_seq_parameter_set_id, output_flag_present_flag (SR10968).
    pub sps_id: u32,
    pub output_flag: bool,
}

pub fn pps_rbsp_ext(c: &PpsCfg, x: &PpsInter) -> Vec<u8> {
    pps_rbsp_rext(c, x, &PpsRext::default())
}

/// HEVCREXTTOOLS (SR345): pps_range_extension() (7.3.2.3.2).
#[derive(Clone, Default)]
pub struct PpsRange {
    pub log2_max_transform_skip_block_size_minus2: u32,
    pub cross_component_prediction: bool,
    /// chroma_qp_offset_list_enabled_flag: (diff_cu_chroma_qp_offset_depth, [(cb_qp_offset_list, cr_qp_offset_list)]).
    pub chroma_qp_offset_list: Option<(u32, Vec<(i32, i32)>)>,
    /// (log2_sao_offset_scale_luma, log2_sao_offset_scale_chroma).
    pub log2_sao_offset_scale: (u32, u32),
}

/// HEVCREXTTOOLS (SR345): the PPS fields the range extension KATs set; the default writes [`pps_rbsp_ext`]'s bits.
#[derive(Clone, Default)]
pub struct PpsRext {
    pub transform_skip: bool,
    pub transquant_bypass: bool,
    pub range: Option<PpsRange>,
}

pub fn pps_rbsp_rext(c: &PpsCfg, x: &PpsInter, r: &PpsRext) -> Vec<u8> {
    pps_rbsp_scc(c, x, r, None)
}

/// HEVCREXTSCC (SR357): [`pps_rbsp_rext`] with pps_scc_extension() (7.3.2.3.3) when `scc` is Some.
pub fn pps_rbsp_scc(c: &PpsCfg, x: &PpsInter, r: &PpsRext, scc: Option<&PpsScc>) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.ue(0);
    b.ue(x.sps_id);
    b.flag(x.dependent_slices); // dependent_slice_segments_enabled_flag
    b.flag(x.output_flag); // output_flag_present_flag
    b.u(0, 3);
    b.flag(c.sign_hiding);
    b.bit(0); // cabac_init_present_flag
    b.ue(0);
    b.ue(0);
    b.se(c.init_qp - 26);
    b.bit(0); // constrained_intra_pred_flag
    b.flag(r.transform_skip); // transform_skip_enabled_flag
    b.bit(0); // cu_qp_delta_enabled_flag
    b.se(c.cb_qp_offset);
    b.se(c.cr_qp_offset);
    b.flag(c.slice_chroma_qp); // pps_slice_chroma_qp_offsets_present_flag
    b.flag(x.weighted_pred);
    b.flag(x.weighted_bipred);
    b.flag(r.transquant_bypass); // transquant_bypass_enabled_flag
    b.bit(0); // tiles
    b.flag(scc.is_some_and(|s| s.wpp)); // entropy_coding_sync
    b.bit(1); // pps_loop_filter_across_slices_enabled_flag
    if c.deblocking_disabled {
        b.bit(1); // deblocking_filter_control_present_flag
        b.flag(c.deblocking_override); // override enabled
        b.bit(1); // pps_deblocking_filter_disabled_flag
    } else {
        b.bit(0);
    }
    b.bit(0); // pps_scaling_list_data_present_flag
    b.flag(x.lists_modification); // lists_modification_present_flag
    b.ue(0);
    b.bit(0);
    let scc_ext = scc.filter(|s| s.curr_pic_ref || s.act.is_some() || s.initializers.is_some());
    if r.range.is_some() || scc_ext.is_some() {
        b.bit(1); // pps_extension_present_flag
        b.flag(r.range.is_some()); // pps_range_extension_flag
        b.u(0, 2); // multilayer, 3d
        b.flag(scc_ext.is_some()); // pps_scc_extension_flag
        b.u(0, 4); // pps_extension_4bits
    }
    match &r.range {
        Some(e) => {
            if r.transform_skip {
                b.ue(e.log2_max_transform_skip_block_size_minus2);
            }
            b.flag(e.cross_component_prediction);
            b.flag(e.chroma_qp_offset_list.is_some());
            if let Some((depth, list)) = &e.chroma_qp_offset_list {
                b.ue(*depth);
                b.ue(list.len() as u32 - 1);
                for &(cb, cr) in list {
                    b.se(cb);
                    b.se(cr);
                }
            }
            b.ue(e.log2_sao_offset_scale.0);
            b.ue(e.log2_sao_offset_scale.1);
        }
        None if scc_ext.is_none() => b.bit(0), // pps_extension_present_flag
        None => {}
    }
    if let Some(s) = scc_ext {
        b.flag(s.curr_pic_ref);
        b.flag(s.act.is_some());
        if let Some((slice, off)) = s.act {
            b.flag(slice);
            b.se(off[0] + 5);
            b.se(off[1] + 5);
            b.se(off[2] + 3);
        }
        b.flag(s.initializers.is_some());
        if let Some(v) = &s.initializers {
            b.ue(v.len() as u32);
            if !v.is_empty() {
                b.bit(0); // monochrome_palette_flag
                b.ue(0); // luma_bit_depth_entry_minus8
                b.ue(0); // chroma_bit_depth_entry_minus8
                for comp in 0..3 {
                    for e in v {
                        b.u(e[comp] as u64, 8);
                    }
                }
            }
        }
    }
    b.trailing();
    b.out
}

pub fn pps(c: &PpsCfg) -> Vec<u8> {
    nal(34, &pps_rbsp(c))
}

/// The header of an IDR_W_RADL I slice (the whole picture, PPS 0, slice_qp_delta 0) through byte_alignment().
pub fn idr_slice_header(sao_luma: bool, sao_chroma: bool, sao_enabled: bool, deblocking_disabled: bool) -> BitWriter {
    let mut b = BitWriter::default();
    b.bit(1); // first_slice_segment_in_pic_flag
    b.bit(0); // no_output_of_prior_pics_flag
    b.ue(0);
    b.ue(2); // slice_type I
    if sao_enabled {
        b.flag(sao_luma);
        b.flag(sao_chroma);
    }
    b.se(0); // slice_qp_delta
    if sao_luma || sao_chroma || !deblocking_disabled {
        b.bit(1); // slice_loop_filter_across_slices_enabled_flag
    }
    b.trailing();
    b
}

/// HEVCINTER (SR216): a first slice segment header (PPS 0, slice_qp_delta 0, SAO off) of any type.
#[derive(Clone, Default)]
pub struct SliceCfg {
    pub nal_type: u8,
    /// slice_type: 0 B, 1 P, 2 I.
    pub slice_type: u32,
    pub poc_lsb: u32,
    /// The slice's own st_ref_pic_set: (DeltaPocS0, used) nearest first, (DeltaPocS1, used) nearest first.
    pub neg: Vec<(i32, bool)>,
    pub pos: Vec<(i32, bool)>,
    /// HEVCCONCEALWEIGHTEDBIDIRECT (SR774): the slice's long-term entries (PocLsbLt, used, no msb) when the SPS has long_term_ref_pics_present_flag.
    pub lt_pocs: Option<Vec<u32>>,
    /// The SPS enables TMVP (slice_temporal_mvp_enabled_flag is coded) / its value.
    pub sps_tmvp: bool,
    pub tmvp: bool,
    pub collocated_from_l0: bool,
    pub collocated_ref_idx: u32,
    /// num_ref_idx_active_override: (l0, l1) active counts.
    pub num_ref: Option<(u32, u32)>,
    /// The PPS has lists_modification_present_flag; the entries.
    pub lists_mod: bool,
    pub list_entry_l0: Option<Vec<u32>>,
    pub list_entry_l1: Option<Vec<u32>>,
    pub mvd_l1_zero: bool,
    /// pred_weight_table (P with weighted_pred_flag): luma_log2_weight_denom, chroma denom delta 0, and per l0 entry
    /// Some((delta_luma_weight, luma_offset)) or None; chroma flags all 0.
    pub weights: Option<(u32, Vec<Option<(i32, i32)>>)>,
    /// HEVCCONCEALWEIGHTEDBIMIXED (SR768): a B slice's l1 entries (weighted_bipred_flag), as `weights`; chroma flags all 0.
    pub weights_l1: Option<Vec<Option<(i32, i32)>>>,
    /// HEVCCONCEALWEIGHTEDCHROMA (SR776): delta_chroma_log2_weight_denom and per l0 entry Some([(delta_chroma_weight, delta_chroma_offset); Cb, Cr]) or None; None: chroma flags 0.
    pub chroma_weights: Option<(i32, Vec<Option<[(i32, i32); 2]>>)>,
    /// HEVCCONCEALWEIGHTEDCHROMAL1 (SR793): per l1 entry Some([(delta_chroma_weight, delta_chroma_offset); Cb, Cr]) or None; the denom delta is `chroma_weights`' (one per table, 0 when None).
    pub chroma_weights_l1: Option<Vec<Option<[(i32, i32); 2]>>>,
    pub five_minus_max_num_merge_cand: u32,
    pub deblocking_disabled: bool,
    /// HEVCCONCEALWEIGHTEDSLICES (SR1067): a segment after the first: (slice_segment_address, its Ceil(Log2(PicSizeInCtbsY)) bits,
    /// dependent_slice_segment_flag when the PPS enables dependent segments); None: the first segment.
    pub segment: Option<(u32, u32, Option<bool>)>,
    /// HEVCJOIN (SR10782): the SPS has SAO on (slice_sao_luma_flag and _chroma_flag 0 are written); the PPS allows a deblocking override (the flag 0
    /// is written); slice_cb_qp_offset and slice_cr_qp_offset, when the PPS says they are there.
    pub sps_sao: bool,
    pub deblocking_override: bool,
    pub chroma_qp_offset: Option<[i32; 2]>,
    /// pic_output_flag, when the PPS says it is there (SR10968).
    pub output: Option<bool>,
}

pub fn slice_header(c: &SliceCfg) -> BitWriter {
    slice_header_scc(c, &SliceScc::default())
}

/// HEVCREXTSCC (SR357): [`slice_header`] with the SCC fields of `s` and a wavefront slice's entry points.
pub fn slice_header_scc(c: &SliceCfg, s: &SliceScc) -> BitWriter {
    let mut b = BitWriter::default();
    let irap = (16..=23).contains(&c.nal_type);
    let idr = c.nal_type == 19 || c.nal_type == 20;
    b.flag(c.segment.is_none()); // first_slice_segment_in_pic_flag
    if irap {
        b.bit(0); // no_output_of_prior_pics_flag
    }
    b.ue(0); if segment_head(&mut b, c) { b.trailing(); return b; }
    b.ue(c.slice_type);
    if let Some(on) = c.output {
        b.flag(on);
    }
    if !idr {
        b.u(c.poc_lsb as u64, 8);
        b.bit(0); // short_term_ref_pic_set_sps_flag
        b.ue(c.neg.len() as u32);
        b.ue(c.pos.len() as u32);
        let mut prev = 0;
        for &(d, used) in &c.neg {
            b.ue((prev - d - 1) as u32);
            b.flag(used);
            prev = d;
        }
        prev = 0;
        for &(d, used) in &c.pos {
            b.ue((d - prev - 1) as u32);
            b.flag(used);
            prev = d;
        }
        if let Some(lt) = &c.lt_pocs { b.ue(lt.len() as u32); for &p in lt { b.u(p as u64, 8); b.bit(1); b.bit(0); } } // num_long_term_pics, poc_lsb_lt, used_by_curr_pic_lt_flag 1, no msb (SR774)
        if c.sps_tmvp {
            b.flag(c.tmvp);
        }
    }
    if c.sps_sao {
        b.u(0, 2);
    }
    if c.slice_type != 2 {
        let total = c.neg.iter().chain(c.pos.iter()).filter(|e| e.1).count() as u32;
        let (l0, l1) = c.num_ref.unwrap_or((1, 1));
        match c.num_ref {
            Some((a, bb)) => {
                b.bit(1);
                b.ue(a - 1);
                if c.slice_type == 0 {
                    b.ue(bb - 1);
                }
            }
            None => b.bit(0),
        }
        if c.lists_mod && total > 1 {
            let bits = 32 - (total - 1).leading_zeros();
            for (k, e) in [&c.list_entry_l0, &c.list_entry_l1].into_iter().enumerate() {
                if k == 1 && c.slice_type != 0 {
                    break;
                }
                b.flag(e.is_some());
                if let Some(v) = e {
                    for &x in v {
                        b.u(x as u64, bits);
                    }
                }
            }
        }
        if c.slice_type == 0 {
            b.flag(c.mvd_l1_zero);
        }
        if c.tmvp {
            if c.slice_type == 0 {
                b.flag(c.collocated_from_l0);
            }
            let from_l0 = c.slice_type == 1 || c.collocated_from_l0;
            if (from_l0 && l0 > 1) || (!from_l0 && l1 > 1) {
                b.ue(c.collocated_ref_idx);
            }
        }
        if let Some((denom, ws)) = &c.weights {
            b.ue(*denom);
            b.se(c.chroma_weights.as_ref().map_or(0, |cw| cw.0)); // delta_chroma_log2_weight_denom
            let written = |i: usize| !s.weight_skip.get(i).copied().unwrap_or(false);
            for (i, w) in ws.iter().enumerate() {
                if written(i) {
                    b.flag(w.is_some());
                }
            }
            for i in 0..ws.len() {
                if written(i) {
                    b.flag(chroma_l0(c, i).is_some()); // chroma_weight_l0_flag
                }
            }
            for (i, w) in ws.iter().enumerate() {
                if let Some((dw, off)) = w { b.se(*dw); b.se(*off); }
                for (dw, doff) in chroma_l0(c, i).into_iter().flatten() { b.se(dw); b.se(doff); }
            }
            if c.slice_type == 0 { if let Some(w1) = &c.weights_l1 { pred_weight_l1(&mut b, c, w1); } }
        }
        b.ue(c.five_minus_max_num_merge_cand);
        if let Some(v) = s.use_integer_mv {
            b.flag(v);
        }
    }
    b.se(0); // slice_qp_delta
    for v in c.chroma_qp_offset.into_iter().flatten() {
        b.se(v);
    }
    if let Some(o) = s.act_qp_offset {
        for v in o {
            b.se(v);
        }
    }
    if c.deblocking_override {
        b.bit(0); // deblocking_filter_override_flag
    }
    if !c.deblocking_disabled {
        b.bit(1); // slice_loop_filter_across_slices_enabled_flag
    }
    if let Some((len, offsets)) = &s.entry_points {
        b.ue(offsets.len() as u32);
        if !offsets.is_empty() {
            b.ue(*len);
            for &o in offsets {
                b.u(o as u64, len + 1);
            }
        }
    }
    b.trailing();
    b
}

// ---------------------------------------------------------------- HEVCREXTSCC (LEDGER SR357)

/// One run of a palette coding unit's index map in traverse scan: `len` samples of one index (`copy` false) or copied
/// from the row above (`copy` true).
#[derive(Clone, Copy, Debug)]
pub struct PalRun {
    pub copy: bool,
    pub len: usize,
}

/// A palette coding unit for [`CabacEnc::palette_coding`]: the predictor size and the predictor entries it reuses
/// (ascending), its new entries, the escape flag, the index map ([y * n + x]) as runs, the escape values per raster
/// position, and the format.
pub struct PalCu<'a> {
    pub log2: u32,
    pub max_size: usize,
    pub pred_size: usize,
    pub reuse: &'a [usize],
    pub new: &'a [[u16; 3]],
    pub escape: bool,
    pub map: &'a [u8],
    pub runs: &'a [PalRun],
    pub transpose: bool,
    pub esc: &'a [(usize, [u32; 3])],
    pub bypass_cu: bool,
    pub sub: (usize, usize),
    pub bit_depth: u32,
}

/// The traverse scan of the test kit (rows alternately left to right, right to left; transposed: columns).
pub fn trav(log2: u32, pos: usize, transpose: bool) -> (usize, usize) {
    let n = 1usize << log2;
    let (r, i) = (pos / n, pos % n);
    let c = if r % 2 == 1 { n - 1 - i } else { i };
    if transpose { (r, c) } else { (c, r) }
}

impl CabacEnc {
    /// Truncated binary of `v` with cMax `cmax` in bypass bins.
    pub fn tb(&mut self, v: u32, cmax: u32) {
        let n = cmax + 1;
        if n <= 1 {
            return;
        }
        let mut k = 0;
        while (2u32 << k) <= n {
            k += 1;
        }
        let u = (2u32 << k) - n;
        if v < u { self.bypass_bits(v, k) } else { self.bypass_bits(v + u, k + 1) }
    }

    /// PaletteRunMinus1 `r` under PaletteMaxRunMinus1 `m` > 0: palette_run_prefix (TR, cMax Floor(Log2(m)) + 1, bins 0..4
    /// in context: copy-above 5 6 6 7 7, index (idx < 1 ? 0 : idx < 3 ? 1 : 2) 3 3 4 4) and palette_run_suffix (TB).
    pub fn palette_run(&mut self, r: u32, m: u32, copy: bool, idx: u32) {
        let log2 = |v: u32| 31 - v.leading_zeros();
        let cmax = log2(m) + 1;
        let p = if r < 2 { r } else { log2(r) + 1 };
        let ctx = |b: u32| -> usize {
            if copy {
                [5, 6, 6, 7, 7][b as usize]
            } else if b == 0 {
                if idx < 1 { 0 } else if idx < 3 { 1 } else { 2 }
            } else {
                [0, 3, 3, 4, 4][b as usize]
            }
        };
        for b in 0..p.min(cmax) + if p < cmax { 1 } else { 0 } {
            let bin = (b < p) as u32;
            if b < 5 { self.decision(PALETTE_RUN_PREFIX + ctx(b), bin) } else { self.bypass(bin) }
        }
        if p > 1 && m != 1 << (p - 1) {
            let base = 1 << (p - 1);
            self.tb(r - base, if p == cmax { m - base } else { base - 1 });
        }
    }

    /// palette_coding() (7.3.8.13) of `cu` after its palette_mode_flag, as this kit reads H.265 v4 (cu_qp_delta off).
    /// Panics if the runs do not reproduce the map.
    pub fn palette_coding(&mut self, cu: &PalCu) {
        let n = 1usize << cu.log2;
        let total = n * n;
        let at = |p: usize| {
            let (x, y) = trav(cu.log2, p, cu.transpose);
            y * n + x
        };
        let above = |i: usize| if cu.transpose { i - 1 } else { i - n };
        // palette_predictor_run, then the terminating 1 while the loop would read on.
        let mut next = 0;
        for &r in cu.reuse {
            self.egk(if r == next { 0 } else { (r - next + 1) as u32 }, 0);
            next = r + 1;
        }
        if next < cu.pred_size && cu.reuse.len() < cu.max_size {
            self.egk(1, 0);
        }
        if cu.reuse.len() < cu.max_size {
            self.egk(cu.new.len() as u32, 0);
        }
        let ncomp = 3;
        for c in 0..ncomp {
            for e in cu.new {
                self.bypass_bits(e[c] as u32, cu.bit_depth);
            }
        }
        let size = cu.reuse.len() + cu.new.len();
        if size != 0 {
            self.bypass(cu.escape as u32);
        }
        let max_idx = (size + (cu.escape || size == 0) as usize).saturating_sub(1) as u32;
        // The runs reproduce the map; the indices with their adjustment against adjustedRefPaletteIndex.
        let (mut pos, mut prev_copy) = (0usize, false);
        let mut idc = Vec::new();
        for r in cu.runs {
            let ic = at(pos);
            if !r.copy {
                let v = cu.map[ic] as u32;
                let refi = if pos == 0 { max_idx + 1 } else if prev_copy { cu.map[above(ic)] as u32 } else { cu.map[at(pos - 1)] as u32 };
                assert_ne!(v, refi, "an index run repeating its reference at {pos}");
                idc.push(if v > refi { v - 1 } else { v });
            }
            for k in 0..r.len {
                let i = at(pos + k);
                let want = if r.copy { cu.map[above(i)] } else { cu.map[ic] };
                assert_eq!(cu.map[i], want, "runs do not reproduce the map at {}", pos + k);
            }
            pos += r.len;
            prev_copy = r.copy;
        }
        assert_eq!(pos, total);
        let final_copy = cu.runs.last().unwrap().copy;
        if max_idx > 0 {
            self.remaining(idc.len() as u32 - 1, 3 + ((max_idx + 1) >> 3));
            for (k, &v) in idc.iter().enumerate() {
                let cmax = max_idx - (k > 0) as u32;
                if cmax > 0 {
                    self.tb(v, cmax);
                }
            }
            self.decision(PALETTE_COPY_ABOVE, final_copy as u32); // SCCIBC (SR10774): in context
            self.decision(PALETTE_TRANSPOSE, cu.transpose as u32);
        }
        let (mut pos, mut prev_copy, mut remaining) = (0usize, false, idc.len());
        for r in cu.runs {
            if max_idx > 0 && pos >= n && !prev_copy {
                if remaining > 0 && pos < total - 1 {
                    self.decision(PALETTE_COPY_ABOVE, r.copy as u32);
                } else {
                    assert_eq!(r.copy, !(pos == total - 1 && remaining > 0));
                }
            } else {
                assert!(!r.copy, "a copy run where none is allowed at {pos}");
            }
            if max_idx > 0 {
                if !r.copy {
                    remaining -= 1;
                }
                if remaining > 0 || r.copy != final_copy {
                    let m = (total - pos - 1 - remaining - final_copy as usize) as u32;
                    if m > 0 {
                        self.palette_run(r.len as u32 - 1, m, r.copy, if r.copy { 0 } else { idc[idc.len() - remaining - 1] }); // SCCIBC: the index as coded
                    } else {
                        assert_eq!(r.len, 1);
                    }
                } else {
                    assert_eq!(r.len, total - pos, "the final run runs to the end");
                }
            }
            pos += r.len;
            prev_copy = r.copy;
        }
        if cu.escape {
            for c in 0..ncomp {
                for p in 0..total {
                    let (x, y) = trav(cu.log2, p, cu.transpose);
                    if cu.map[y * n + x] as u32 == max_idx && (c == 0 || (x % cu.sub.0 == 0 && y % cu.sub.1 == 0)) {
                        let v = cu.esc.iter().find(|e| e.0 == y * n + x).expect("escape value").1[c];
                        if cu.bypass_cu { self.bypass_bits(v, cu.bit_depth) } else { self.egk(v, 3) }
                    }
                }
            }
        }
    }
}

// ---- HEVCCONCEALWEIGHTEDBIMIXED (LEDGER SR768): the L1 pred_weight_table of a B slice (named tail block) ----
/// HEVCCONCEALWEIGHTEDBIMIXED (SR768): 7.3.6.3's l1 half of pred_weight_table (slice_type B): luma_weight_l1_flag per
/// entry, chroma_weight_l1_flag per entry from `chroma_l1` (SR793), then per entry (delta_luma_weight_l1, luma_offset_l1) of a `Some` entry and its Cb, Cr pairs.
pub fn pred_weight_l1(b: &mut BitWriter, c: &SliceCfg, ws: &[Option<(i32, i32)>]) {
    for w in ws {
        b.flag(w.is_some());
    }
    for i in 0..ws.len() {
        b.flag(chroma_l1(c, i).is_some()); // chroma_weight_l1_flag
    }
    for (i, w) in ws.iter().enumerate() {
        if let Some((dw, off)) = w { b.se(*dw); b.se(*off); }
        for (dw, doff) in chroma_l1(c, i).into_iter().flatten() { b.se(dw); b.se(doff); }
    }
}

// ---- HEVCCONCEALWEIGHTEDCHROMA (LEDGER SR776): an l0 entry's chroma weights (named tail block) ----
/// HEVCCONCEALWEIGHTEDCHROMA (SR776): entry `i` of `c.chroma_weights` — [(delta_chroma_weight, delta_chroma_offset); Cb,
/// Cr] when that l0 entry carries chroma_weight_l0_flag 1 (7.3.6.3), else None.
pub fn chroma_l0(c: &SliceCfg, i: usize) -> Option<[(i32, i32); 2]> {
    c.chroma_weights.as_ref().and_then(|cw| cw.1.get(i).copied().flatten())
}

// ---- HEVCCONCEALWEIGHTEDCHROMAL1 (LEDGER SR793): an l1 entry's chroma weights (named tail block) ----
/// HEVCCONCEALWEIGHTEDCHROMAL1 (SR793): entry `i` of `c.chroma_weights_l1` — [(delta_chroma_weight, delta_chroma_offset); Cb,
/// Cr] when that l1 entry carries chroma_weight_l1_flag 1 (7.3.6.3), else None.
pub fn chroma_l1(c: &SliceCfg, i: usize) -> Option<[(i32, i32); 2]> {
    c.chroma_weights_l1.as_ref().and_then(|cw| cw.get(i).copied().flatten())
}

// ---- HEVCCONCEALWEIGHTEDCHROMA422 (LEDGER SR798): the 8.5.3.3.3.2 chroma oracle at any plane geometry (named tail block) ----

/// HEVCCONCEALWEIGHTEDCHROMA422 (SR798): 8.5.3.3.3.2 written out for one chroma sample (x, y) of the w x h reference plane
/// `r` (nearest-edge clamped) at the eighth-sample chroma vector `mv`, 8-bit (shift1 0, shift2 6): the 14-bit intermediate
/// predSampleLX. ONE oracle for every chroma format (4:2:0 16x16, 4:2:2 16x32, 4:4:4 32x32 at the 32x32 fixtures); tests/rext.rs
/// `hand_chroma` (SR758) and tests/inter.rs's 16x16 `hand_chroma` are one-line wrappers over it (SR807).
pub fn hand_chroma_wh(r: &[u16], w: i32, h: i32, x: i32, y: i32, mv: [i32; 2]) -> i32 {
    let s = |x: i32, y: i32| r[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize] as i32;
    let (xf, yf) = ((mv[0] & 7) as usize, (mv[1] & 7) as usize);
    let (xi, yi) = (x + (mv[0] >> 3), y + (mv[1] >> 3));
    let hz = |yy: i32| (0..4).map(|i| CHROMA_FILTER[xf][i] * s(xi + i as i32 - 1, yy)).sum::<i32>();
    if yf == 0 {
        if xf == 0 { s(xi, yi) << 6 } else { hz(yi) }
    } else if xf == 0 {
        (0..4).map(|i| CHROMA_FILTER[yf][i] * s(xi, yi + i as i32 - 1)).sum()
    } else {
        (0..4).map(|n| CHROMA_FILTER[yf][n] * hz(yi + n as i32 - 1)).sum::<i32>() >> 6
    }
}

// ---- HEVCTESTKITPBODY (LEDGER SR807): the IDR head over pcm_cu_fmt at any chroma format (named tail block) ----

/// SR798 (moved to the kit by SR807; tests/inter.rs and tests/rext.rs `conceal_subpel_case` call it): VPS, SPS (32x32,
/// log2_ctb 4, log2_max_tb 4, pcm (8, 8, 3, 4) at chroma_format_idc `idc`, inter SPS `x`), PPS (`pi`, deblocking off) and
/// IDR0: four 16x16 pcm CTBs through the kit's `pcm_cu_fmt` over the non-linear pattern (x * 37 + y * 29 + seed) % 256
/// (seeds 0 / 90 / 170, SR758's: a linear ramp's filtered fractions round alike, so a wrong (SubWidthC, SubHeightC) arm
/// could hide).
pub fn head_fmt(idc: u32, x: &InterSps, pi: &PpsInter) -> Vec<u8> {
    let (sw, sh) = match idc {
        1 => (2usize, 2usize),
        2 => (2, 1),
        _ => (1, 1),
    };
    let mut s = vps(false);
    s.extend(nal(33, &sps_rbsp_ext(&SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, chroma_format_idc: idc, pcm: Some((8, 8, 3, 4, true)), ..Default::default() }, x)));
    s.extend(nal(34, &pps_rbsp_ext(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, pi)));
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    for k in 0..4 {
        let (bx, by) = (k % 2, k / 2);
        let ctb = |seed: usize, w: usize, h: usize| (0..w * h).map(|i| (((bx * w + i % w) * 37 + (by * h + i / w) * 29 + seed) % 256) as u16).collect::<Vec<u16>>();
        let (cw, ch) = (16 / sw, 16 / sh);
        e.pcm_cu_fmt(0, 4, 8, 8, &ctb(0, 16, 16), &ctb(90, cw, ch), &ctb(170, cw, ch), (sw, sh));
        if k < 3 {
            e.terminate(0);
        }
    }
    s.extend(nal(19, &e.finish().out));
    s
}

// ---- HEVCTESTKITPBODYSHARED (LEDGER SR812): the P-body writers, one copy for inter.rs and rext.rs (named tail block) ----

/// initType of a slice_type with cabac_init_flag 0: P 1, B 2.
pub fn init_type(slice_type: u32) -> usize {
    if slice_type == 1 { 1 } else { 2 }
}

/// The four CTBs as skip coding units with MaxNumMergeCand 1 (cu_skip_flag ctxInc 0, 1, 1, 2: the left / above
/// neighbours were skipped).
pub fn skip_picture(mut e: CabacEnc) -> Vec<u8> {
    for (k, inc) in [0usize, 1, 1, 2].into_iter().enumerate() {
        e.split_cu(0, false);
        e.cu_skip(inc, true);
        if k < 3 {
            e.terminate(0);
        }
    }
    e.finish().out
}

/// CTB 0 a 2Nx2N AMVP prediction unit (no neighbours, no TMVP: mvp 0, so mv = mvd), no residual; CTBs 1..3 skip
/// coding units (MaxNumMergeCand 1) whose first merge candidate is CTB 0's motion (A1, B1, then CTB 2 by A1); the
/// whole picture moves by `mvd`. cu_skip_flag ctxInc: 0 (CTB 0), 0 (CTB 1: CTB 0 not skipped), 0 (CTB 2), 2.
pub fn amvp_then_merge(mut e: CabacEnc, mvd: [i32; 2]) -> Vec<u8> {
    e.split_cu(0, false);
    e.cu_skip(0, false);
    e.pred_inter();
    e.part_mode_2nx2n();
    e.merge_flag(false);
    e.mvd(mvd);
    e.mvp_flag(0);
    e.rqt_root_cbf(false);
    for (inc, last) in [(0usize, false), (0, false), (2, true)] {
        e.terminate(0);
        e.split_cu(0, false);
        e.cu_skip(inc, true);
        if last {
            break;
        }
    }
    e.finish().out
}

/// SR812 (moved with `init_type`, `skip_picture`, `amvp_then_merge` and `picture` from tests/inter.rs; inter.rs and rext.rs
/// `conceal_subpel_case` call them): a TRAIL_R P slice of POC `poc` over the negative pictures `neg`, MaxNumMergeCand 1,
/// deblocking off.
pub fn p_slice(poc: u32, neg: Vec<(i32, bool)>) -> SliceCfg {
    SliceCfg { nal_type: 1, slice_type: 1, poc_lsb: poc, neg, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() }
}

pub fn picture(cfg: &SliceCfg, body: impl FnOnce(CabacEnc) -> Vec<u8>) -> Vec<u8> {
    nal(cfg.nal_type, &body(CabacEnc::new(slice_header(cfg), init_type(cfg.slice_type), 26)))
}

// ---- HEVCTESTKITBBODY (LEDGER SR833): the B-body writers, one copy in the kit (named tail block) ----

/// SR833 (moved from tests/inter.rs with [`bi_body`]): [`bi_body`] with ref_idx `refs` (L0, L1) of `n` active references
/// per list: CTB 0 a 2Nx2N AMVP unit, PRED_BI, L0 mvd `m0`, L1 mvd `m1` (mvp 0, so mv = mvd); CTBs 1..3 skip-merge its motion.
pub fn bi_ref_body(mut e: CabacEnc, n: u32, refs: [u32; 2], m0: [i32; 2], m1: [i32; 2]) -> Vec<u8> {
    e.split_cu(0, false);
    e.cu_skip(0, false);
    e.pred_inter();
    e.part_mode_2nx2n();
    e.merge_flag(false);
    e.pred_bi(0);
    for (r, mv) in refs.into_iter().zip([m0, m1]) {
        e.ref_idx(r, n);
        e.mvd(mv);
        e.mvp_flag(0);
    }
    e.rqt_root_cbf(false);
    for (inc, last) in [(0usize, false), (0, false), (2, true)] {
        e.terminate(0);
        e.split_cu(0, false);
        e.cu_skip(inc, true);
        if last {
            break;
        }
    }
    e.finish().out
}

/// One B picture's slice data: CTB 0 a 2Nx2N AMVP unit, PRED_BI, ref_idx 0 in both lists of `n` active references, L0 mvd
/// `m0`, L1 mvd `m1` (mvp 0, so mv = mvd); CTBs 1..3 skip-merge its motion. [`bi_ref_body`] at refs (0, 0): the same bins.
pub fn bi_body(e: CabacEnc, n: u32, m0: [i32; 2], m1: [i32; 2]) -> Vec<u8> {
    bi_ref_body(e, n, [0, 0], m0, m1)
}

// ---- HEVCCONCEALWEIGHTEDSLICES (LEDGER SR1067): a picture coded as two slice segments (named tail block) ----

/// HEVCCONCEALWEIGHTEDSLICES (SR1067): the fields 7.3.6.1 codes after slice_pic_parameter_set_id in a segment that is not the
/// picture's first (`c.segment`): dependent_slice_segment_flag when the PPS enables it, then slice_segment_address. True for a
/// dependent segment, whose header ends there (no tiles, no wavefronts, no header extension in the kit).
pub fn segment_head(b: &mut BitWriter, c: &SliceCfg) -> bool {
    let Some((addr, bits, dep)) = c.segment else {
        return false;
    };
    if let Some(d) = dep {
        b.flag(d);
    }
    b.u(addr as u64, bits);
    dep == Some(true)
}

/// HEVCCONCEALWEIGHTEDSLICES (SR1067): one 32x32 picture of four 16x16 CTBs coded as TWO slice segments. Segment 1 (`top`) is
/// CTB 0 a 2Nx2N AMVP unit (no neighbours, no TMVP: mvp 0, so mv = `mvd`) and CTB 1 a skip unit (ctxInc 0) merging it. Segment 2
/// (`bottom` at slice_segment_address 2, 2 bits, `dep` its dependent_slice_segment_flag when the PPS codes it): independent, CTB 2
/// its own AMVP unit at `mvd` (CTB 0 is another slice: unavailable) and CTB 3 a skip unit (ctxInc 0: CTB 2 not skipped, CTB 1
/// unavailable) merging CTB 2; dependent (`dep` Some(true)), the contexts restored from the end of segment 1 (9.3.1
/// TableStateIdxDs), CTB 2 a skip unit (ctxInc 0) merging CTB 0 above and CTB 3 one (ctxInc 2): `amvp_then_merge`'s bins split
/// at CTB 2.
pub fn two_segments(top: &SliceCfg, bottom: &SliceCfg, dep: Option<bool>, mvd: [i32; 2]) -> Vec<u8> {
    let amvp = |e: &mut CabacEnc| {
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.pred_inter();
        e.part_mode_2nx2n();
        e.merge_flag(false);
        e.mvd(mvd);
        e.mvp_flag(0);
        e.rqt_root_cbf(false);
    };
    let skip = |e: &mut CabacEnc, inc: usize| {
        e.split_cu(0, false);
        e.cu_skip(inc, true);
    };
    let mut e = CabacEnc::new(slice_header(top), init_type(top.slice_type), 26);
    amvp(&mut e);
    e.terminate(0);
    skip(&mut e, 0);
    let state = e.state;
    let mut s = nal(top.nal_type, &e.finish().out);
    let cfg = SliceCfg { segment: Some((2, 2, dep)), ..bottom.clone() };
    let mut e = CabacEnc::new(slice_header(&cfg), init_type(top.slice_type), 26);
    if dep == Some(true) {
        e.state = state;
        skip(&mut e, 0);
        e.terminate(0);
        skip(&mut e, 2);
    } else {
        amvp(&mut e);
        e.terminate(0);
        skip(&mut e, 0);
    }
    s.extend(nal(top.nal_type, &e.finish().out));
    s
}
