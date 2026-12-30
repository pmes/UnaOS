// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The slice segment header (7.3.6.1) in full — the reference picture set, long-term pictures, the SAO / QP /
//! deblocking overrides, ref_pic_lists_modification (7.3.6.2) and pred_weight_table (7.3.6.3), so that P and B headers
//! parse — the entry points, the header extension and byte_alignment(). The slice data starts at
//! [`SliceHeader::data_offset`] (a byte offset into the RBSP).

use alloc::vec::Vec;

use h264_core::bits::BitReader;

use crate::nal::{NalHeader, IDR_N_LP, IDR_W_RADL};
use crate::ps::{ceil_log2, parse_st_rps, Pps, Sps, StRps};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SliceType {
    B,
    P,
    #[default]
    I,
}

/// One list's explicit weights (7.3.6.3), per reference index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightList {
    /// (LumaWeight, luma_offset) per reference index.
    pub luma: Vec<(i32, i32)>,
    /// [(ChromaWeight, delta_chroma_offset)] for Cb and Cr per reference index.
    pub chroma: Vec<[(i32, i32); 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PredWeights {
    pub luma_log2_weight_denom: u32,
    pub chroma_log2_weight_denom: u32,
    pub l0: WeightList,
    pub l1: WeightList,
}

/// One long-term entry of the header: (PocLsbLt, UsedByCurrPicLt, delta_poc_msb_cycle_lt if present).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LongTerm {
    pub poc_lsb: u32,
    pub used: bool,
    pub delta_poc_msb_cycle: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SliceHeader {
    pub first_slice_segment_in_pic_flag: bool,
    pub no_output_of_prior_pics_flag: bool,
    pub pps_id: u32,
    pub dependent_slice_segment_flag: bool,
    pub segment_address: u32,
    pub slice_type: SliceType,
    pub pic_output_flag: bool,
    pub colour_plane_id: u8,
    pub pic_order_cnt_lsb: u32,
    pub short_term_ref_pic_set_sps_flag: bool,
    pub short_term_ref_pic_set_idx: u32,
    /// The slice's own set when !short_term_ref_pic_set_sps_flag.
    pub st_rps: Option<StRps>,
    pub long_term: Vec<LongTerm>,
    /// num_long_term_sps: the first entries of `long_term` that index the SPS candidates (7-52 restarts there).
    pub num_long_term_sps: u32,
    pub temporal_mvp_enabled_flag: bool,
    pub sao_luma_flag: bool,
    pub sao_chroma_flag: bool,
    pub num_ref_idx_l0_active: u32,
    pub num_ref_idx_l1_active: u32,
    /// list_entry_l0 / list_entry_l1 when modified.
    pub list_entry_l0: Option<Vec<u32>>,
    pub list_entry_l1: Option<Vec<u32>>,
    pub mvd_l1_zero_flag: bool,
    pub cabac_init_flag: bool,
    pub collocated_from_l0_flag: bool,
    pub collocated_ref_idx: u32,
    pub pred_weights: Option<PredWeights>,
    pub max_num_merge_cand: u32,
    /// HEVCREXTSCC (SR357): use_integer_mv_flag (inferred motion_vector_resolution_control_idc when absent).
    pub use_integer_mv_flag: bool,
    pub qp_delta: i32,
    pub cb_qp_offset: i32,
    pub cr_qp_offset: i32,
    pub cu_chroma_qp_offset_enabled_flag: bool,
    /// HEVCREXTSCC (SR357): slice_act_y_qp_offset / slice_act_cb_qp_offset / slice_act_cr_qp_offset.
    pub slice_act_qp_offset: [i32; 3],
    pub deblocking_filter_disabled_flag: bool,
    pub beta_offset_div2: i32,
    pub tc_offset_div2: i32,
    pub loop_filter_across_slices_enabled_flag: bool,
    pub entry_point_offsets: Vec<u32>,
    /// Byte offset of slice_segment_data() in the RBSP.
    pub data_offset: usize,
}

impl SliceHeader {
    /// SliceQpY (7-54).
    pub fn slice_qp(&self, pps: &Pps) -> i32 {
        pps.init_qp + self.qp_delta
    }

    /// The short-term RPS the slice uses.
    pub fn rps<'a>(&'a self, sps: &'a Sps) -> Option<&'a StRps> {
        if self.short_term_ref_pic_set_sps_flag { sps.st_rps.get(self.short_term_ref_pic_set_idx as usize) } else { self.st_rps.as_ref() }
    }

    /// NumPicTotalCurr (7-55) without the screen-content current-picture reference (HEVCREXTSCC SR357: the header
    /// parser adds pps_curr_pic_ref_enabled_flag).
    pub fn num_pic_total_curr(&self, sps: &Sps) -> u32 {
        let st = self.rps(sps).map_or(0, |r| r.num_used());
        (st + self.long_term.iter().filter(|l| l.used).count()) as u32
    }

    /// Copy the fields a dependent slice segment takes from its slice's independent segment (7.4.7.1).
    pub fn inherit(&mut self, from: &SliceHeader) {
        let keep = (self.first_slice_segment_in_pic_flag, self.no_output_of_prior_pics_flag, self.pps_id, self.segment_address);
        let entry = core::mem::take(&mut self.entry_point_offsets);
        let off = self.data_offset;
        *self = from.clone();
        (self.first_slice_segment_in_pic_flag, self.no_output_of_prior_pics_flag, self.pps_id, self.segment_address) = keep;
        self.dependent_slice_segment_flag = true;
        self.entry_point_offsets = entry;
        self.data_offset = off;
    }
}

/// The PPS id of a slice segment header (to find the parameter sets before parsing the rest).
pub fn peek_pps_id(rbsp: &[u8], nal: &NalHeader) -> Result<u32> {
    let mut r = BitReader::new(rbsp);
    r.skip(1);
    if nal.is_irap() {
        r.skip(1);
    }
    let id = r.ue();
    if r.overran() || id > 63 {
        return Err(Error::Invalid("slice_pic_parameter_set_id"));
    }
    Ok(id)
}

/// One list of pred_weight_table (7.3.6.3). HEVCSCCTAIL (SR365, HEVCREXT-SCC-WP): the flags of an entry `skip` marks (the
/// current picture) are not present and infer 0 (7.4.7.3: LumaWeight 2^denom, offset 0).
fn pred_weight_list(r: &mut BitReader, n: u32, chroma: bool, luma_denom: u32, chroma_denom: u32, skip: &[bool], half: (i32, i32)) -> Result<WeightList> {
    let n = n as usize;
    let present = |i: usize| !skip.get(i).copied().unwrap_or(false);
    let mut lf = Vec::with_capacity(n);
    for i in 0..n {
        lf.push(present(i) && r.flag());
    }
    let mut cf = alloc::vec![false; n];
    if chroma {
        for (i, f) in cf.iter_mut().enumerate() {
            *f = present(i) && r.flag();
        }
    }
    let mut w = WeightList::default();
    for i in 0..n {
        let mut lw = (1i32 << luma_denom, 0i32);
        if lf[i] {
            let d = r.se();
            if !(-128..=127).contains(&d) {
                return Err(Error::Invalid("delta_luma_weight"));
            }
            let o = r.se();
            if !(-half.0..half.0).contains(&o) {
                return Err(Error::Invalid("luma_offset"));
            }
            lw = ((1 << luma_denom) + d, o);
        }
        w.luma.push(lw);
        let mut cw = [(1i32 << chroma_denom, 0i32); 2];
        if cf[i] {
            for c in cw.iter_mut() {
                let d = r.se();
                if !(-128..=127).contains(&d) {
                    return Err(Error::Invalid("delta_chroma_weight"));
                }
                let o = r.se();
                if !(-4 * half.1..4 * half.1).contains(&o) {
                    return Err(Error::Invalid("delta_chroma_offset"));
                }
                *c = ((1 << chroma_denom) + d, o);
            }
        }
        w.chroma.push(cw);
    }
    Ok(w)
}

/// slice_segment_header() (7.3.6.1). `prev` is the slice's independent segment header, needed by a dependent
/// slice segment (whose omitted fields it copies).
pub fn parse_slice_header(rbsp: &[u8], nal: &NalHeader, sps: &Sps, pps: &Pps, prev: Option<&SliceHeader>) -> Result<SliceHeader> {
    let mut r = BitReader::new(rbsp);
    let mut h = SliceHeader { first_slice_segment_in_pic_flag: r.flag(), ..Default::default() };
    if nal.is_irap() {
        h.no_output_of_prior_pics_flag = r.flag();
    }
    h.pps_id = r.ue();
    if !h.first_slice_segment_in_pic_flag {
        if pps.dependent_slice_segments_enabled_flag {
            h.dependent_slice_segment_flag = r.flag();
        }
        h.segment_address = r.u(ceil_log2(sps.size_in_ctbs()));
        if h.segment_address >= sps.size_in_ctbs() {
            return Err(Error::Invalid("slice_segment_address"));
        }
    }
    if h.dependent_slice_segment_flag {
        let Some(p) = prev else {
            return Err(Error::Invalid("dependent slice segment without its slice"));
        };
        h.inherit(p);
    } else {
        r.skip(pps.num_extra_slice_header_bits as usize);
        h.slice_type = match r.ue() {
            0 => SliceType::B,
            1 => SliceType::P,
            2 => SliceType::I,
            _ => return Err(Error::Invalid("slice_type")),
        };
        h.pic_output_flag = if pps.output_flag_present_flag { r.flag() } else { true };
        if sps.separate_colour_plane_flag {
            h.colour_plane_id = r.u(2) as u8;
        }
        if nal.nal_type != IDR_W_RADL && nal.nal_type != IDR_N_LP {
            h.pic_order_cnt_lsb = r.u(sps.log2_max_poc_lsb);
            h.short_term_ref_pic_set_sps_flag = r.flag();
            let n = sps.st_rps.len();
            if !h.short_term_ref_pic_set_sps_flag {
                h.st_rps = Some(parse_st_rps(&mut r, n, n, &sps.st_rps)?);
            } else {
                if n == 0 {
                    return Err(Error::Invalid("short_term_ref_pic_set_sps_flag with no SPS sets"));
                }
                if n > 1 {
                    h.short_term_ref_pic_set_idx = r.u(ceil_log2(n as u32));
                }
                if h.short_term_ref_pic_set_idx as usize >= n {
                    return Err(Error::Invalid("short_term_ref_pic_set_idx"));
                }
            }
            if sps.long_term_ref_pics_present_flag {
                let nsps = sps.lt_ref_pic_poc_lsb_sps.len() as u32;
                let num_lt_sps = if nsps > 0 { r.ue() } else { 0 };
                if num_lt_sps > nsps {
                    return Err(Error::Invalid("num_long_term_sps"));
                }
                h.num_long_term_sps = num_lt_sps;
                let num_lt_pics = r.ue();
                if num_lt_pics > 32 - num_lt_sps { // num_lt_sps is at most the SPS's 32
                    return Err(Error::Invalid("num_long_term_pics"));
                }
                for i in 0..num_lt_sps + num_lt_pics {
                    let mut lt = LongTerm::default();
                    if i < num_lt_sps {
                        let idx = if nsps > 1 { r.u(ceil_log2(nsps)) } else { 0 };
                        if idx >= nsps {
                            return Err(Error::Invalid("lt_idx_sps"));
                        }
                        lt.poc_lsb = sps.lt_ref_pic_poc_lsb_sps[idx as usize];
                        lt.used = sps.used_by_curr_pic_lt_sps_flag[idx as usize];
                    } else {
                        lt.poc_lsb = r.u(sps.log2_max_poc_lsb);
                        lt.used = r.flag();
                    }
                    if r.flag() {
                        lt.delta_poc_msb_cycle = Some(r.ue());
                    }
                    h.long_term.push(lt);
                }
            }
            if sps.temporal_mvp_enabled_flag {
                h.temporal_mvp_enabled_flag = r.flag();
            }
        }
        if sps.sample_adaptive_offset_enabled_flag {
            h.sao_luma_flag = r.flag();
            if sps.chroma_array_type() != 0 {
                h.sao_chroma_flag = r.flag();
            }
        }
        if h.slice_type != SliceType::I {
            h.num_ref_idx_l0_active = pps.num_ref_idx_l0_default_active;
            if h.slice_type == SliceType::B {
                h.num_ref_idx_l1_active = pps.num_ref_idx_l1_default_active;
            }
            if r.flag() {
                h.num_ref_idx_l0_active = r.ue() + 1;
                if h.slice_type == SliceType::B {
                    h.num_ref_idx_l1_active = r.ue() + 1;
                }
            }
            if h.num_ref_idx_l0_active > 15 || h.num_ref_idx_l1_active > 15 {
                return Err(Error::Invalid("num_ref_idx_active_minus1 above 14"));
            }
            let total = h.num_pic_total_curr(sps) + pps.scc.curr_pic_ref_enabled_flag as u32;
            if pps.lists_modification_present_flag && total > 1 {
                let bits = ceil_log2(total);
                if r.flag() {
                    h.list_entry_l0 = Some((0..h.num_ref_idx_l0_active).map(|_| r.u(bits)).collect());
                }
                if h.slice_type == SliceType::B && r.flag() {
                    h.list_entry_l1 = Some((0..h.num_ref_idx_l1_active).map(|_| r.u(bits)).collect());
                }
            }
            if h.slice_type == SliceType::B {
                h.mvd_l1_zero_flag = r.flag();
            }
            if pps.cabac_init_present_flag {
                h.cabac_init_flag = r.flag();
            }
            if h.temporal_mvp_enabled_flag {
                h.collocated_from_l0_flag = true;
                if h.slice_type == SliceType::B {
                    h.collocated_from_l0_flag = r.flag();
                }
                if (h.collocated_from_l0_flag && h.num_ref_idx_l0_active > 1) || (!h.collocated_from_l0_flag && h.num_ref_idx_l1_active > 1) {
                    h.collocated_ref_idx = r.ue();
                }
            }
            if (pps.weighted_pred_flag && h.slice_type == SliceType::P) || (pps.weighted_bipred_flag && h.slice_type == SliceType::B) {
                // HEVCSCCTAIL (SR365, HEVCREXT-SCC-WP): 7.3.6.3 skips the weight flags of current-picture entries.
                let skip = if pps.scc.curr_pic_ref_enabled_flag { curr_entries(&h, sps)? } else { Default::default() };
                let chroma = sps.chroma_array_type() != 0;
                let ld = r.ue();
                if ld > 7 {
                    return Err(Error::Invalid("luma_log2_weight_denom"));
                }
                let cd = if chroma { r.se().saturating_add(ld as i32) } else { 0 };
                if !(0..=7).contains(&cd) {
                    return Err(Error::Invalid("delta_chroma_log2_weight_denom"));
                }
                let mut w = PredWeights { luma_log2_weight_denom: ld, chroma_log2_weight_denom: cd as u32, ..Default::default() };
                w.l0 = pred_weight_list(&mut r, h.num_ref_idx_l0_active, chroma, ld, cd as u32, &skip[0], wp_half_ranges(sps))?;
                if h.slice_type == SliceType::B {
                    w.l1 = pred_weight_list(&mut r, h.num_ref_idx_l1_active, chroma, ld, cd as u32, &skip[1], wp_half_ranges(sps))?;
                }
                h.pred_weights = Some(w);
            }
            let five_minus = r.ue();
            if five_minus > 4 {
                return Err(Error::Invalid("five_minus_max_num_merge_cand"));
            }
            h.max_num_merge_cand = 5 - five_minus;
            // HEVCREXTSCC (SR357) 7.3.6.1 / 7.4.7.1.
            let idc = sps.scc.motion_vector_resolution_control_idc;
            h.use_integer_mv_flag = if idc == 2 { r.flag() } else { idc == 1 };
        }
        h.qp_delta = r.se();
        let qp = pps.init_qp.saturating_add(h.qp_delta);
        let off = 6 * (sps.bit_depth_luma as i32 - 8);
        if qp < -off || qp > 51 {
            return Err(Error::Invalid("SliceQpY out of range"));
        }
        if pps.slice_chroma_qp_offsets_present_flag {
            h.cb_qp_offset = r.se();
            h.cr_qp_offset = r.se();
            if !(-12..=12).contains(&h.cb_qp_offset) || !(-12..=12).contains(&h.cr_qp_offset) {
                return Err(Error::Invalid("slice chroma qp offset"));
            }
        }
        // HEVCREXTSCC (SR357) 7.3.6.1: slice_act_{y,cb,cr}_qp_offset.
        if pps.scc.slice_act_qp_offsets_present_flag {
            let y = r.se();
            let cb = r.se();
            let cr = r.se();
            h.slice_act_qp_offset = [y, cb, cr];
            if h.slice_act_qp_offset.iter().any(|v| !(-12..=12).contains(v)) {
                return Err(Error::Invalid("slice act qp offset"));
            }
        }
        if pps.range_ext.chroma_qp_offset_list_enabled_flag {
            h.cu_chroma_qp_offset_enabled_flag = r.flag();
        }
        let override_flag = pps.deblocking_filter_override_enabled_flag && r.flag();
        h.deblocking_filter_disabled_flag = pps.pps_deblocking_filter_disabled_flag;
        h.beta_offset_div2 = pps.beta_offset_div2;
        h.tc_offset_div2 = pps.tc_offset_div2;
        if override_flag {
            h.deblocking_filter_disabled_flag = r.flag();
            if !h.deblocking_filter_disabled_flag {
                h.beta_offset_div2 = r.se();
                h.tc_offset_div2 = r.se();
                if !(-6..=6).contains(&h.beta_offset_div2) || !(-6..=6).contains(&h.tc_offset_div2) {
                    return Err(Error::Invalid("slice deblocking offsets"));
                }
            }
        }
        h.loop_filter_across_slices_enabled_flag = pps.loop_filter_across_slices_enabled_flag;
        if pps.loop_filter_across_slices_enabled_flag && (h.sao_luma_flag || h.sao_chroma_flag || !h.deblocking_filter_disabled_flag) {
            h.loop_filter_across_slices_enabled_flag = r.flag();
        }
    }
    if pps.tiles_enabled_flag || pps.entropy_coding_sync_enabled_flag {
        let n = r.ue();
        let max = if pps.tiles_enabled_flag && pps.entropy_coding_sync_enabled_flag {
            pps.num_tile_columns * sps.height_in_ctbs() - 1
        } else if pps.tiles_enabled_flag {
            pps.num_tile_columns * pps.num_tile_rows - 1
        } else {
            sps.height_in_ctbs() - 1
        };
        if n > max {
            return Err(Error::Invalid("num_entry_point_offsets"));
        }
        if n > 0 {
            let len = r.ue() + 1;
            if len > 32 {
                return Err(Error::Invalid("offset_len_minus1"));
            }
            for _ in 0..n {
                if r.overran() {
                    return Err(Error::Truncated); // 21,120 offsets are not read from nothing (SR2080)
                }
                h.entry_point_offsets.push(r.u(len).saturating_add(1));
            }
        }
    }
    if pps.slice_segment_header_extension_present_flag {
        let len = r.ue();
        if len > 256 {
            return Err(Error::Invalid("slice_segment_header_extension_length"));
        }
        r.skip(8 * len as usize);
    }
    // byte_alignment(): alignment_bit_equal_to_one, then zero bits.
    if r.bit() != 1 {
        return Err(Error::Invalid("alignment_bit_equal_to_one"));
    }
    while !r.byte_aligned() {
        r.skip(1);
    }
    if r.overran() {
        return Err(Error::Truncated);
    }
    h.data_offset = r.pos() / 8;
    Ok(h)
}

/// HEVCSCCTAIL (SR365, HEVCREXT-SCC-WP): which entries of RefPicList0 / RefPicList1 of the slice `h` (header parsed up to
/// pred_weight_table) are the current picture (PicOrderCnt(RefPicListX[i]) == PicOrderCnt(CurrPic), 7.3.6.3), from the
/// ONE list builder [`crate::dpb::list_entries`] over the header's own set: only the entries' current-picture flags are
/// read, so the POCs are relative to 0 and the long-term ones placeholders.
fn curr_entries(h: &SliceHeader, sps: &Sps) -> Result<[Vec<bool>; 2]> {
    let mut rps = crate::dpb::Rps { curr: Some(0), ..Default::default() };
    if let Some(st) = h.rps(sps) {
        rps.st_curr_before = st.delta_poc_s0.iter().zip(st.used_s0.iter()).filter(|(_, u)| **u).map(|(d, _)| *d).collect();
        rps.st_curr_after = st.delta_poc_s1.iter().zip(st.used_s1.iter()).filter(|(_, u)| **u).map(|(d, _)| *d).collect();
    }
    rps.lt_curr = h.long_term.iter().filter(|l| l.used).map(|_| 0).collect();
    let mask = |list0: bool| -> Result<Vec<bool>> { Ok(crate::dpb::list_entries(&rps, h, list0)?.iter().map(|e| e.2).collect()) };
    Ok([mask(true)?, if h.slice_type == SliceType::B { mask(false)? } else { Vec::new() }])
}

// ---- HEVCWPOFFSETRANGE (LEDGER SR1043): the pred_weight_table offset half ranges of 7.4.7.3 (named tail block) ----

/// HEVCWPOFFSETRANGE (SR1043): (WpOffsetHalfRangeY, WpOffsetHalfRangeC) of the SPS (7.4.3.2.2): 1 << (BitDepth - 1)
/// under high_precision_offsets_enabled_flag, else 1 << 7 whatever the depth. `pred_weight_list` refuses luma_offset_lX
/// outside -WpOffsetHalfRangeY..WpOffsetHalfRangeY - 1 and delta_chroma_offset_lX outside -4 * WpOffsetHalfRangeC ..
/// 4 * WpOffsetHalfRangeC - 1 (7.4.7.3).
fn wp_half_ranges(sps: &Sps) -> (i32, i32) {
    let half = |bd: u32| wp_half_range(bd, sps.range_ext.high_precision_offsets_enabled_flag);
    (half(sps.bit_depth_luma), half(sps.bit_depth_chroma))
}

// ---- HEVCWPHALFRANGEONE (LEDGER SR1081): the ONE weighted-prediction offset half range (named tail block) ----

/// HEVCWPHALFRANGEONE (SR1081): WpOffsetHalfRangeY / WpOffsetHalfRangeC of 7.4.3.2.2 for a plane of bit depth `bd`:
/// 1 << (bd - 1) under high_precision_offsets_enabled_flag `high`, else 1 << 7 = 128 whatever the depth. The ONE rule
/// 7.4.7.3's offset ranges and 7-56's chroma offset share: read by `wp_half_ranges` (pred_weight_list's refusals),
/// inter.rs `explicit_weight_of` (7-56) and dpb.rs `scale_weight` (the concealment offset clamp).
pub(crate) fn wp_half_range(bd: u32, high: bool) -> i32 {
    if high { 1 << (bd - 1) } else { 1 << 7 }
}

#[cfg(test)]
mod hevcwphalfrangeone_tests {
    use super::{wp_half_range, wp_half_ranges};
    use crate::ps::Sps;

    /// 7.4.3.2.2: 128 without the flag at any depth; 1 << (bd - 1) with it.
    #[test]
    fn wp_half_range_values() {
        assert_eq!(wp_half_range(8, false), 128);
        assert_eq!(wp_half_range(10, false), 128);
        assert_eq!(wp_half_range(8, true), 128);
        assert_eq!(wp_half_range(10, true), 512);
        assert_eq!(wp_half_range(12, true), 2048);
        assert_eq!(wp_half_range(16, true), 32768);
    }

    /// SR1043's per-plane pair is the ONE rule applied to the SPS's luma and chroma depths, flag off and on.
    #[test]
    fn wp_half_range_is_wp_half_ranges() {
        for (flag, want) in [(false, 128), (true, 512)] {
            let mut sps = Sps { bit_depth_luma: 10, bit_depth_chroma: 10, ..Default::default() };
            sps.range_ext.high_precision_offsets_enabled_flag = flag;
            assert_eq!(wp_half_ranges(&sps), (wp_half_range(10, flag), wp_half_range(10, flag)), "flag {flag}");
            assert_eq!(wp_half_ranges(&sps), (want, want), "flag {flag}");
        }
    }
}
