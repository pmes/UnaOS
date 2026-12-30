// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Slice segment data (7.3.8) for I slices, decoded as it is parsed: the CTUs in tile scan with
//! end_of_slice_segment_flag and end_of_subset_one_bit (the engine re-initialised at every tile and wavefront row,
//! 9.3.1 with the CTU-1 synchronisation of 9.3.2.4), the SAO syntax (7.3.8.3), coding_quadtree (7.3.8.4),
//! coding_unit (7.3.8.5: transquant bypass, part_mode, pcm_sample 7.3.8.7, the intra modes), transform_tree and
//! transform_unit (7.3.8.8 / 7.3.8.10), cu_qp_delta with the QP derivation (8.6.1), and residual_coding (7.3.8.11)
//! with the context selection of 9.3.4.2 (split_cu_flag, last_sig_coeff prefixes, coded_sub_block_flag,
//! sig_coeff_flag, the greater1 / greater2 context sets, sign data hiding, the Rice parameter). HEVCINTER (SR216): the
//! inter coding unit of P and B slices — cu_skip_flag, pred_mode_flag, the inter part_mode binarization (9.3.3.7 with
//! the AMP context), prediction_unit (7.3.8.6: merge_flag, merge_idx, inter_pred_idc, ref_idx, mvd_coding 7.3.8.9,
//! mvp flags) and rqt_root_cbf with the inter transform tree; the motion and the samples come from [`crate::inter`].
//! HEVCREXTSCC (SR357): the screen content coding syntax of H.265 v4 — palette_mode_flag and palette_coding (7.3.8.13,
//! the predictor synchronised with the contexts like StatCoeff; [`crate::palette`]), tu_residual_act_flag with the
//! adaptive colour transform's residual and QP (8.6.8 / 8.6.1), intra block copy as inter prediction from the current
//! picture (use_integer_mv_flag, the decoded-region check) and intra_boundary_filtering_disabled_flag; read without the
//! reference software (self-consistent, unconformed until HEVCCONF-SCC).

use alloc::vec;
use alloc::vec::Vec;

use crate::budget::Meter;
use crate::limits;
use crate::cabac::{init_type, Contexts, Engine};
use crate::inter::{amvp, int_mv, merge_motion, predict_pu, wrap_mv, InterCtx, Part, Pb, PRED_BI, PRED_L0, PRED_L1};
use crate::intra::{chroma_mode, chroma_mode_422, luma_mode, predict_rext, IntraRext, DC};
use crate::picture::{Picture, PuMotion, SaoParams, F_BYPASS, F_CBF, F_EDGE_H, F_EDGE_V, F_PCM, F_PU_EDGE_H, F_PU_EDGE_V, F_SKIP};
use crate::palette::{bypass_tb, escape_val, reconstruct, run_prefix, run_value, traverse, PalettePredictor};
use crate::ps::{Geometry, Pps, ScalingList, Sps, SCAN_ORDER};
use crate::slice::{SliceHeader, SliceType};
use crate::tables::*;
use crate::transform::{add_residual, inverse_transform_range, inverse_ycgco_r, scale_range, transform_skip_range};
use crate::{Error, Result};

/// The CABAC and QP state that outlives one slice segment within a picture (9.3.2.4 TableStateIdxWpp /
/// TableStateIdxDs; qPY_PREV across dependent slice segments).
#[derive(Default)]
pub struct Storage {
    pub wpp: Option<Contexts>,
    pub ds: Option<Contexts>,
    pub last_qp_y: i32,
    /// HEVCREXTTOOLS (SR345): StatCoeff stored and synchronised with the contexts (9.3.2.4 TableStatCoeffWpp / Ds).
    pub wpp_stat: [u8; 4],
    pub ds_stat: [u8; 4],
    /// HEVCREXTSCC (SR357): the palette predictor stored and synchronised with the contexts (9.3.2.4).
    pub wpp_plt: PalettePredictor,
    pub ds_plt: PalettePredictor,
}

pub struct SliceDecoder<'a> {
    meter: &'a Meter,
    sps: &'a Sps,
    pps: &'a Pps,
    geo: &'a Geometry,
    sh: &'a SliceHeader,
    pic: &'a mut Picture,
    store: &'a mut Storage,
    eng: Engine<'a>,
    slice_idx: u32,
    slice_addr_rs: u32,
    slice_qp: i32,
    init_type: usize,
    scaling: Option<&'a ScalingList>,
    qp_y: i32,
    qp_y_pred: i32,
    qg: (i32, i32),
    reset_qp_prev: bool,
    is_cu_qp_delta_coded: bool,
    cu_qp_delta_val: i32,
    log2_min_cu_qp_delta: u32,
    cu_bypass: bool,
    ctb_ts: u32,
    ctb_rs: u32,
    /// The reference lists of a P / B slice (HEVCINTER); None in an I slice.
    inter: Option<InterCtx<'a>>,
    /// The coding unit under decoding is intra (CuPredMode) / its transform tree splits by interSplitFlag.
    cu_intra: bool,
    inter_split: bool,
    /// HEVCREXT (SR334): ChromaArrayType 3 with an NxN intra coding unit carries one IntraPredModeC per partition:
    /// (the four modes, the CU's x, y and half size); None otherwise.
    nxn_cmodes: Option<([u32; 4], usize, usize, usize)>,
    /// HEVCREXTTOOLS (SR345): intra_chroma_pred_mode == 4 (DM) per partition (index 0 for a 2Nx2N CU), for
    /// cross_comp_pred's condition.
    chroma_dm: [bool; 4],
    /// HEVCREXTTOOLS (SR345): the persistent Rice statistics StatCoeff[sbType] (9.3.3.11).
    stat_coeff: [u8; 4],
    /// HEVCREXTTOOLS (SR345): CuQpOffsetCb / CuQpOffsetCr and IsCuChromaQpOffsetCoded (7.4.9.10, 7.4.9.14).
    cu_qp_offset: (i32, i32),
    chroma_qp_offset_coded: bool,
    /// HEVCREXTTOOLS (SR345): the transform unit's luma residual and the ResScaleVal of the chroma component under
    /// decoding (cross-component prediction, 7.3.8.12 / 8.6.6).
    luma_res: Vec<i32>,
    res_scale: i32,
    /// HEVCREXTSCC (SR357): the palette predictor (PredictorPaletteSize / PredictorPaletteEntries).
    plt_pred: PalettePredictor,
    /// HEVCREXTSCC (SR357): tu_residual_act_flag of the transform unit under decoding and its three residuals, held
    /// until the inverse colour transform.
    act: bool,
    act_res: [Vec<i32>; 3],
}

impl<'a> SliceDecoder<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        meter: &'a Meter,
        sps: &'a Sps,
        pps: &'a Pps,
        geo: &'a Geometry,
        sh: &'a SliceHeader,
        pic: &'a mut Picture,
        store: &'a mut Storage,
        rbsp: &'a [u8],
        slice_idx: u32,
        slice_addr_rs: u32,
        inter: Option<InterCtx<'a>>,
    ) -> SliceDecoder<'a> {
        let slice_qp = sh.slice_qp(pps);
        SliceDecoder {
            meter,
            sps,
            pps,
            geo,
            sh,
            pic,
            store,
            eng: Engine::new(rbsp, sh.data_offset),
            slice_idx,
            slice_addr_rs,
            slice_qp,
            init_type: init_type(sh.slice_type, sh.cabac_init_flag),
            scaling: if sps.scaling_list_enabled_flag { pps.scaling_list.as_ref().or(sps.scaling_list.as_ref()) } else { None },
            qp_y: slice_qp,
            qp_y_pred: slice_qp,
            qg: (-1, -1),
            reset_qp_prev: true,
            is_cu_qp_delta_coded: false,
            cu_qp_delta_val: 0,
            log2_min_cu_qp_delta: sps.log2_ctb - pps.diff_cu_qp_delta_depth,
            cu_bypass: false,
            ctb_ts: 0,
            ctb_rs: 0,
            inter,
            cu_intra: true,
            inter_split: false,
            nxn_cmodes: None,
            chroma_dm: [false; 4],
            stat_coeff: [0; 4],
            cu_qp_offset: (0, 0),
            chroma_qp_offset_coded: false,
            luma_res: Vec::new(),
            res_scale: 0,
            plt_pred: PalettePredictor::default(),
            act: false,
            act_res: Default::default(),
        }
    }

    fn first_in_tile(&self, ts: u32) -> bool {
        ts == 0 || self.geo.tile_id[ts as usize] != self.geo.tile_id[ts as usize - 1]
    }

    fn row_start(&self, ts: u32, rs: u32) -> bool {
        let g = self.geo;
        rs % g.width_ctbs == 0 || g.tile_id[ts as usize] != g.tile_id[g.rs_to_ts[rs as usize - 1] as usize]
    }

    fn start_ctb(&mut self, ts: u32, rs: u32) {
        self.ctb_ts = ts;
        self.ctb_rs = rs;
        self.pic.ctb_slice[rs as usize] = self.slice_idx;
    }

    fn init(&mut self) {
        self.eng.init_contexts(self.init_type, self.slice_qp);
        self.stat_coeff = [0; 4];
        self.plt_pred = PalettePredictor::init(self.sps, self.pps);
    }

    /// 9.3.1: at the first CTB of a wavefront row, synchronise with the storage made after the second CTB of the
    /// row above when its top-right CTB is available, else initialise.
    fn sync_or_init(&mut self, rs: u32) {
        let g = self.geo;
        let c = 1i32 << g.log2_ctb;
        let x0 = ((rs % g.width_ctbs) as i32) << g.log2_ctb;
        let y0 = ((rs / g.width_ctbs) as i32) << g.log2_ctb;
        match self.store.wpp {
            Some(s) if self.pic.available(g, x0, y0, x0 + c, y0 - c) => {
                self.eng.load(&s);
                self.stat_coeff = self.store.wpp_stat;
                self.plt_pred = self.store.wpp_plt.clone();
            }
            _ => self.init(),
        }
    }

    /// slice_segment_data() (7.3.8.1).
    pub fn decode(&mut self) -> Result<()> {
        let g = self.geo;
        let w = g.width_ctbs;
        let size = w * g.height_ctbs;
        let wpp = self.pps.entropy_coding_sync_enabled_flag;
        let mut rs = self.sh.segment_address;
        let mut ts = g.rs_to_ts[rs as usize];
        self.start_ctb(ts, rs);
        if self.first_in_tile(ts) {
            self.init();
        } else if wpp && self.row_start(ts, rs) {
            self.sync_or_init(rs);
        } else if self.sh.dependent_slice_segment_flag {
            match self.store.ds {
                Some(s) => {
                    self.eng.load(&s);
                    self.stat_coeff = self.store.ds_stat;
                    self.plt_pred = self.store.ds_plt.clone();
                }
                None => return Err(Error::Invalid("dependent slice segment without stored contexts")),
            }
        } else {
            self.init();
        }
        // qPY_PREV: SliceQpY at the first quantization group of a slice, a tile, or a wavefront row.
        self.reset_qp_prev = !self.sh.dependent_slice_segment_flag || self.first_in_tile(ts) || (wpp && self.row_start(ts, rs));
        let tree = limits::samples(1 << (2 * g.log2_ctb), self.pic.chroma) as usize;
        loop {
            self.meter.charge(tree, limits::SAMPLE)?;
            self.coding_tree_unit()?;
            let end = self.eng.terminate() == 1;
            if wpp && (rs % w == 1 || (w > 1 && rs > 1 && g.tile_id[ts as usize] != g.tile_id[g.rs_to_ts[rs as usize - 2] as usize])) {
                self.store.wpp = Some(self.eng.save());
                self.store.wpp_stat = self.stat_coeff;
                self.store.wpp_plt = self.plt_pred.clone();
            }
            if end && self.pps.dependent_slice_segments_enabled_flag {
                self.store.ds = Some(self.eng.save());
                self.store.ds_stat = self.stat_coeff;
                self.store.ds_plt = self.plt_pred.clone();
            }
            if self.eng.overran() {
                return Err(Error::Truncated);
            }
            if end {
                return Ok(());
            }
            ts += 1;
            if ts >= size {
                return Err(Error::Invalid("slice segment data past the last CTB"));
            }
            rs = g.ts_to_rs[ts as usize];
            let tile_start = self.pps.tiles_enabled_flag && self.first_in_tile(ts);
            let row_start = wpp && self.row_start(ts, rs);
            self.start_ctb(ts, rs);
            if tile_start || row_start {
                if self.eng.terminate() != 1 {
                    return Err(Error::Invalid("end_of_subset_one_bit is 0"));
                }
                let p = self.eng.aligned_pos();
                self.eng.restart_at_byte(p);
                if tile_start {
                    self.init();
                } else {
                    self.sync_or_init(rs);
                }
                self.reset_qp_prev = true;
            }
        }
    }

    /// coding_tree_unit() (7.3.8.2).
    fn coding_tree_unit(&mut self) -> Result<()> {
        let g = self.geo;
        let rx = self.ctb_rs % g.width_ctbs;
        let ry = self.ctb_rs / g.width_ctbs;
        if self.sh.sao_luma_flag || self.sh.sao_chroma_flag {
            self.sao(rx, ry);
        }
        self.coding_quadtree((rx << g.log2_ctb) as i32, (ry << g.log2_ctb) as i32, g.log2_ctb, 0)
    }

    /// sao() (7.3.8.3) with the SaoOffsetVal derivation of 7.4.9.3.2.
    fn sao(&mut self, rx: u32, ry: u32) {
        let g = self.geo;
        let rs = self.ctb_rs as usize;
        let w = g.width_ctbs as usize;
        let ts = self.ctb_ts as usize;
        let mut merge_left = false;
        if rx > 0 {
            let in_slice = self.ctb_rs > self.slice_addr_rs;
            let in_tile = g.tile_id[ts] == g.tile_id[g.rs_to_ts[rs - 1] as usize];
            if in_slice && in_tile {
                merge_left = self.eng.decision(SAO_MERGE) == 1;
            }
        }
        let mut merge_up = false;
        if ry > 0 && !merge_left {
            let in_slice = self.ctb_rs as i64 - w as i64 >= self.slice_addr_rs as i64;
            let in_tile = g.tile_id[ts] == g.tile_id[g.rs_to_ts[rs - w] as usize];
            if in_slice && in_tile {
                merge_up = self.eng.decision(SAO_MERGE) == 1;
            }
        }
        if merge_left {
            self.pic.sao[rs] = self.pic.sao[rs - 1];
            return;
        }
        if merge_up {
            self.pic.sao[rs] = self.pic.sao[rs - w];
            return;
        }
        let mut p = SaoParams::default();
        for c in 0..3 {
            if !((self.sh.sao_luma_flag && c == 0) || (self.sh.sao_chroma_flag && c > 0)) {
                continue;
            }
            // cMax of sao_offset_abs: (1 << (Min(bitDepth, 10) - 5)) - 1 with the component's bit depth (HEVCREXT SR334).
            let bd = if c == 0 { self.sps.bit_depth_luma } else { self.sps.bit_depth_chroma }.min(10);
            let cmax = (1u32 << (bd - 5)) - 1;
            let ty = if c == 2 {
                p.type_idx[1]
            } else if self.eng.decision(SAO_TYPE) == 0 {
                0
            } else if self.eng.bypass() == 0 {
                1
            } else {
                2
            };
            p.type_idx[c] = ty;
            if ty == 0 {
                continue;
            }
            let mut abs = [0i16; 4];
            for a in abs.iter_mut() {
                *a = self.eng.bypass_tu(cmax) as i16;
            }
            if ty == 1 {
                for i in 0..4 {
                    let neg = abs[i] != 0 && self.eng.bypass() == 1;
                    p.offset_val[c][i + 1] = if neg { -abs[i] } else { abs[i] };
                }
                p.band_position[c] = self.eng.bypass_bits(5) as u8;
            } else {
                p.offset_val[c] = [0, abs[0], abs[1], -abs[2], -abs[3]];
                p.eo_class[c] = if c == 2 { p.eo_class[1] } else { self.eng.bypass_bits(2) as u8 };
            }
            // HEVCREXTTOOLS (SR345) 7.4.9.3.2: SaoOffsetVal = offsetSign * sao_offset_abs << log2OffsetScale.
            let e = &self.pps.range_ext;
            let scale = if c == 0 { e.log2_sao_offset_scale_luma } else { e.log2_sao_offset_scale_chroma }.min(10);
            for v in p.offset_val[c].iter_mut() {
                *v <<= scale;
            }
        }
        self.pic.sao[rs] = p;
    }

    fn avail(&self, xc: i32, yc: i32, xn: i32, yn: i32) -> bool {
        self.pic.available(self.geo, xc, yc, xn, yn)
    }

    /// coding_quadtree() (7.3.8.4).
    fn coding_quadtree(&mut self, x0: i32, y0: i32, log2: u32, depth: u32) -> Result<()> {
        let size = 1i32 << log2;
        let (w, h) = (self.sps.width as i32, self.sps.height as i32);
        let split = if x0 + size <= w && y0 + size <= h && log2 > self.sps.log2_min_cb {
            let mut inc = 0;
            if self.avail(x0, y0, x0 - 1, y0) && self.pic.ctdepth[self.pic.idx4(x0 as usize - 1, y0 as usize)] as u32 > depth {
                inc += 1;
            }
            if self.avail(x0, y0, x0, y0 - 1) && self.pic.ctdepth[self.pic.idx4(x0 as usize, y0 as usize - 1)] as u32 > depth {
                inc += 1;
            }
            self.eng.decision(SPLIT_CU + inc) == 1
        } else {
            log2 > self.sps.log2_min_cb
        };
        if self.pps.cu_qp_delta_enabled_flag && log2 >= self.log2_min_cu_qp_delta {
            self.is_cu_qp_delta_coded = false;
            self.cu_qp_delta_val = 0;
        }
        // HEVCREXTTOOLS (SR345) 7.3.8.4: IsCuChromaQpOffsetCoded at Log2MinCuChromaQpOffsetSize. HEVCSCCTAIL (SR365,
        // HEVCREXT-QPOFF): CuQpOffsetCb / Cr restart at 0 with the group, as HM does (TDecCu::xFinishDecodeCU gives a CU
        // the coded adjustment only once its group coded it; initCtu's 0 otherwise) — no sample differs, since a chroma TU
        // with coefficients codes the flag in its own group first.
        if self.sh.cu_chroma_qp_offset_enabled_flag && log2 + self.pps.range_ext.diff_cu_chroma_qp_offset_depth >= self.sps.log2_ctb {
            self.chroma_qp_offset_coded = false;
            self.cu_qp_offset = (0, 0);
        }
        if split {
            let half = size >> 1;
            for (dx, dy) in [(0, 0), (half, 0), (0, half), (half, half)] {
                if x0 + dx < w && y0 + dy < h {
                    self.coding_quadtree(x0 + dx, y0 + dy, log2 - 1, depth + 1)?;
                }
            }
            Ok(())
        } else {
            self.coding_unit(x0, y0, log2, depth)
        }
    }

    /// 8.6.1: qPY_PRED at the start of a quantization group.
    fn start_qg(&mut self, xq: i32, yq: i32, xcb: i32, ycb: i32) {
        let prev = if self.reset_qp_prev { self.slice_qp } else { self.store.last_qp_y };
        self.reset_qp_prev = false;
        let g = self.geo;
        let cur_ctb = self.ctb_rs;
        let qp_at = |s: &Self, x: i32, y: i32| -> i32 {
            if s.avail(xcb, ycb, x, y) && g.ctb_rs(x as u32, y as u32) == cur_ctb { s.pic.qp[s.pic.idx4(x as usize, y as usize)] as i32 } else { prev }
        };
        let qa = qp_at(self, xq - 1, yq);
        let qb = qp_at(self, xq, yq - 1);
        self.qp_y_pred = (qa + qb + 1) >> 1;
        self.qg = (xq, yq);
    }

    /// QpY (8-283) from qPY_PRED and CuQpDeltaVal.
    fn update_qp(&mut self) {
        let off = 6 * (self.sps.bit_depth_luma as i32 - 8);
        self.qp_y = ((self.qp_y_pred + self.cu_qp_delta_val + 52 + 2 * off) % (52 + off)) - off;
    }

    fn mark_edges(&mut self, x0: usize, y0: usize, size: usize) {
        let (w, h) = (self.pic.width, self.pic.height);
        for y in (y0..(y0 + size).min(h)).step_by(4) {
            let i = self.pic.idx4(x0, y);
            self.pic.flags[i] |= F_EDGE_V;
        }
        for x in (x0..(x0 + size).min(w)).step_by(4) {
            let i = self.pic.idx4(x, y0);
            self.pic.flags[i] |= F_EDGE_H;
        }
    }

    /// coding_unit() (7.3.8.5) of an I slice.
    fn coding_unit(&mut self, x0: i32, y0: i32, log2: u32, depth: u32) -> Result<()> {
        let mask = (1i32 << self.log2_min_cu_qp_delta) - 1;
        let (xq, yq) = (x0 & !mask, y0 & !mask);
        if (xq, yq) != self.qg {
            self.start_qg(xq, yq, x0, y0);
        }
        self.update_qp();
        let size = 1usize << log2;
        let (xu, yu) = (x0 as usize, y0 as usize);
        self.cu_bypass = self.pps.transquant_bypass_enabled_flag && self.eng.decision(TRANSQUANT_BYPASS) == 1;
        if self.inter.is_some() && self.inter_coding_unit(x0, y0, log2, depth)? {
            return self.finish_cu(xu, yu, size);
        }
        self.cu_intra = true;
        self.inter_split = false;
        // HEVCREXTSCC (SR357) 7.3.8.5: palette_mode_flag of an intra coding unit up to MaxTbLog2SizeY.
        if self.sps.scc.palette_mode_enabled_flag && log2 <= self.sps.log2_max_tb && self.eng.decision(PALETTE_MODE) == 1 {
            return self.palette_cu(x0, y0, log2, depth);
        }
        let nxn = log2 == self.sps.log2_min_cb && self.eng.decision(PART_MODE) == 0;
        let pcm = !nxn && self.sps.pcm.is_some_and(|p| log2 >= p.log2_min_cb && log2 <= p.log2_max_cb) && self.eng.terminate() == 1;
        let bypass = self.cu_bypass;
        self.pic.fill4(xu, yu, size, size, |p, i| {
            p.ctdepth[i] = depth as u8;
            p.flags[i] = (p.flags[i] & !(F_PCM | F_BYPASS)) | if pcm { F_PCM } else { 0 } | if bypass { F_BYPASS } else { 0 };
            p.intra_mode[i] = DC as u8;
        });
        self.mark_edges(xu, yu, size);
        if pcm {
            self.pcm_sample(xu, yu, log2)?;
        } else {
            let nparts = if nxn { 4 } else { 1 };
            let pb = if nxn { size / 2 } else { size };
            let mut prev = [false; 4];
            for p in prev.iter_mut().take(nparts) {
                *p = self.eng.decision(PREV_INTRA_LUMA) == 1;
            }
            let mut mpm = [0u32; 4];
            let mut rem = [0u32; 4];
            for i in 0..nparts {
                if prev[i] {
                    mpm[i] = self.eng.bypass_tu(2);
                } else {
                    rem[i] = self.eng.bypass_bits(5);
                }
            }
            let ctb_mask = !((1i32 << self.sps.log2_ctb) - 1);
            for i in 0..nparts {
                let xp = x0 + ((i & 1) * pb) as i32;
                let yp = y0 + ((i >> 1) * pb) as i32;
                let a = if self.avail(xp, yp, xp - 1, yp) { self.pic.intra_mode[self.pic.idx4(xp as usize - 1, yp as usize)] as u32 } else { DC };
                let b = if yp - 1 < (yp & ctb_mask) {
                    DC
                } else if self.avail(xp, yp, xp, yp - 1) {
                    self.pic.intra_mode[self.pic.idx4(xp as usize, yp as usize - 1)] as u32
                } else {
                    DC
                };
                let m = luma_mode(a, b, prev[i], mpm[i], rem[i]);
                self.pic.fill4(xp as usize, yp as usize, pb, pb, |p, j| p.intra_mode[j] = m as u8);
            }
            // intra_chroma_pred_mode (7.3.8.5): one per partition at ChromaArrayType 3 with NxN, else one; Table 8-2,
            // then Table 8-3 at ChromaArrayType 2 (HEVCREXT SR334).
            let cat = self.sps.chroma_array_type();
            // HEVCREXTTOOLS (SR345): none at ChromaArrayType 0 (7.3.8.5).
            let ncm = if cat == 0 { 0 } else if cat == 3 && nxn { 4 } else { 1 };
            let mut cmodes = [DC; 4];
            for (i, m) in cmodes.iter_mut().enumerate().take(ncm) {
                let icpm = if self.eng.decision(INTRA_CHROMA) == 0 { 4 } else { self.eng.bypass_bits(2) };
                self.chroma_dm[i] = icpm == 4;
                let (xp, yp) = (xu + (i & 1) * pb, yu + (i >> 1) * pb);
                let x = chroma_mode(icpm, self.pic.intra_mode[self.pic.idx4(xp, yp)] as u32);
                *m = if cat == 2 { chroma_mode_422(x) } else { x };
            }
            self.nxn_cmodes = if ncm == 4 { Some((cmodes, xu, yu, pb)) } else { None };
            let cmode = cmodes[0];
            let max_depth = self.sps.max_transform_hierarchy_depth_intra + nxn as u32;
            self.transform_tree(xu, yu, xu, yu, log2, 0, 0, 1, 1, nxn, max_depth, cmode)?;
            self.nxn_cmodes = None;
        }
        self.finish_cu(xu, yu, size)
    }

    /// The end of every coding unit: its QpY into the 4x4 facts, qPY_PREV for the next one.
    fn finish_cu(&mut self, xu: usize, yu: usize, size: usize) -> Result<()> {
        let qp = self.qp_y as i8;
        self.pic.fill4(xu, yu, size, size, |p, i| p.qp[i] = qp);
        self.store.last_qp_y = self.qp_y;
        if self.eng.overran() {
            return Err(Error::Truncated);
        }
        Ok(())
    }

    /// pcm_alignment_zero_bits and pcm_sample() (7.3.8.7), then the engine re-initialised after the samples (9.3.2.5).
    fn pcm_sample(&mut self, x0: usize, y0: usize, log2: u32) -> Result<()> {
        let pcm = self.sps.pcm.ok_or(Error::Invalid("pcm without pcm_enabled_flag"))?;
        let start = self.eng.aligned_pos();
        let data = self.eng.data();
        let mut bit = start * 8;
        let mut read = |n: u32| -> Result<u32> {
            let mut v = 0u32;
            for _ in 0..n {
                let b = *data.get(bit >> 3).ok_or(Error::Truncated)?;
                v = (v << 1) | ((b >> (7 - (bit & 7))) & 1) as u32;
                bit += 1;
            }
            Ok(v)
        };
        let n = 1usize << log2;
        let (bdy, bdc) = (self.sps.bit_depth_luma, self.sps.bit_depth_chroma);
        for y in 0..n {
            for x in 0..n {
                let v = read(pcm.bit_depth_luma)? << (bdy - pcm.bit_depth_luma);
                self.pic.planes[0].set(x0 + x, y0 + y, v as u16);
            }
        }
        // HEVCREXT (SR334): (CbSize / SubWidthC) x (CbSize / SubHeightC) samples per chroma component.
        let (sw, sh) = self.pic.chroma.sub();
        let nc = if self.sps.chroma_array_type() == 0 { 1 } else { 3 }; // HEVCREXTTOOLS (SR345): monochrome
        for c in 1..nc {
            for y in 0..n / sh {
                for x in 0..n / sw {
                    let v = read(pcm.bit_depth_chroma)? << (bdc - pcm.bit_depth_chroma);
                    self.pic.planes[c].set(x0 / sw + x, y0 / sh + y, v as u16);
                }
            }
        }
        self.eng.restart_at_byte(bit.div_ceil(8));
        Ok(())
    }

    /// transform_tree() (7.3.8.8). `parent_cb` / `parent_cr` are cbf_cb / cbf_cr of the parent node (nonzero at the root).
    /// HEVCREXT (SR334): cbf_cb / cbf_cr are 2-bit masks — bit 0 the (top) chroma block, bit 1 the second block of
    /// ChromaArrayType 2.
    fn transform_tree(
        &mut self,
        x0: usize,
        y0: usize,
        xb: usize,
        yb: usize,
        log2: u32,
        depth: u32,
        blk: u32,
        parent_cb: u8,
        parent_cr: u8,
        intra_split: bool,
        max_depth: u32,
        cmode: u32,
    ) -> Result<()> {
        let sps = self.sps;
        let split = if log2 <= sps.log2_max_tb && log2 > sps.log2_min_tb && depth < max_depth && !(intra_split && depth == 0) {
            self.eng.decision(SPLIT_TRANSFORM + 5 - log2 as usize) == 1
        } else {
            log2 > sps.log2_max_tb || (intra_split && depth == 0) || (self.inter_split && depth == 0)
        };
        let (mut cb, mut cr) = (0u8, 0u8);
        let cat = sps.chroma_array_type();
        if cat != 0 && (log2 > 2 || cat == 3) {
            let two = cat == 2 && (!split || log2 == 3);
            if depth == 0 || parent_cb != 0 {
                cb = self.eng.decision(CBF_CHROMA + depth as usize) as u8;
                if two {
                    cb |= (self.eng.decision(CBF_CHROMA + depth as usize) as u8) << 1;
                }
            }
            if depth == 0 || parent_cr != 0 {
                cr = self.eng.decision(CBF_CHROMA + depth as usize) as u8;
                if two {
                    cr |= (self.eng.decision(CBF_CHROMA + depth as usize) as u8) << 1;
                }
            }
        }
        if split {
            let half = 1usize << (log2 - 1);
            for i in 0..4u32 {
                let (dx, dy) = ((i as usize & 1) * half, (i as usize >> 1) * half);
                self.transform_tree(x0 + dx, y0 + dy, x0, y0, log2 - 1, depth + 1, i, cb, cr, intra_split, max_depth, cmode)?;
            }
            Ok(())
        } else {
            // cbf_luma is inferred 1 in an inter coding unit's root transform unit without chroma cbfs (7.3.8.8).
            let cbf_luma = if self.cu_intra || depth != 0 || cb != 0 || cr != 0 { self.eng.decision(CBF_LUMA + if depth == 0 { 1 } else { 0 }) == 1 } else { true };
            self.transform_unit(x0, y0, xb, yb, log2, blk, cbf_luma, cb, cr, parent_cb, parent_cr, cmode)
        }
    }

    /// transform_unit() (7.3.8.10) with the intra reconstruction of each block (8.4.4.1).
    fn transform_unit(
        &mut self,
        x0: usize,
        y0: usize,
        xb: usize,
        yb: usize,
        log2: u32,
        blk: u32,
        cbf_luma: bool,
        cb: u8,
        cr: u8,
        parent_cb: u8,
        parent_cr: u8,
        cmode: u32,
    ) -> Result<()> {
        let cat = self.sps.chroma_array_type();
        let chroma_here = cat != 0 && (log2 > 2 || cat == 3);
        let (ccb, ccr) = if chroma_here { (cb, cr) } else if cat != 0 { (parent_cb, parent_cr) } else { (0, 0) };
        // HEVCREXTSCC (SR357) 7.3.8.10: tu_residual_act_flag in an inter coding unit or a 2Nx2N intra one with
        // intra_chroma_pred_mode 4.
        self.act = (cbf_luma || ccb != 0 || ccr != 0)
            && self.pps.scc.residual_adaptive_colour_transform_enabled_flag
            && (!self.cu_intra || (self.nxn_cmodes.is_none() && self.chroma_dm[0]))
            && self.eng.decision(TU_ACT) == 1;
        if self.act {
            let n = 1usize << (2 * log2);
            self.act_res = [vec![0; n], vec![0; n], vec![0; n]];
        }
        if (cbf_luma || ccb != 0 || ccr != 0) && self.pps.cu_qp_delta_enabled_flag && !self.is_cu_qp_delta_coded {
            self.delta_qp()?;
        }
        if self.sh.cu_chroma_qp_offset_enabled_flag && (ccb != 0 || ccr != 0) && !self.cu_bypass && !self.chroma_qp_offset_coded {
            self.cu_chroma_qp_offset();
        }
        self.mark_edges(x0, y0, 1 << log2);
        let bd = self.sps.bit_depth_luma;
        let lmode = self.pic.intra_mode[self.pic.idx4(x0, y0)] as u32;
        if self.cu_intra {
            predict_rext(self.pic, self.geo, 0, x0, y0, log2, lmode, self.sps.strong_intra_smoothing_enabled_flag, bd, self.intra_rext());
        }
        if cbf_luma {
            let n = 1usize << log2;
            self.pic.fill4(x0, y0, n, n, |p, i| p.flags[i] |= F_CBF);
            self.residual(x0, y0, log2, 0, lmode)?;
        }
        // HEVCREXT (SR334): the chroma block(s) at log2TrafoSizeC (ChromaArrayType 3: log2TrafoSize; else log2TrafoSize
        // - 1, or 2 at blkIdx 3 of a 4x4 split), at (x / SubWidthC, y / SubHeightC).
        let (sw, sh) = self.pic.chroma.sub();
        let part = match self.nxn_cmodes {
            Some((_, xc, yc, half)) => (((y0 >= yc + half) as usize) << 1) | (x0 >= xc + half) as usize,
            None => 0,
        };
        let cmode = match self.nxn_cmodes {
            Some((m, ..)) => m[part],
            None => cmode,
        };
        // HEVCREXTTOOLS (SR345) 7.3.8.10: cross_comp_pred at ChromaArrayType 3 with cbf_luma, in an inter CU or with
        // intra_chroma_pred_mode 4.
        let ccp = cat == 3 && self.pps.range_ext.cross_component_prediction_enabled_flag && cbf_luma && (!self.cu_intra || self.chroma_dm[part]);
        if chroma_here {
            let log2c = if cat == 3 { log2 } else { log2 - 1 };
            self.chroma_blocks(x0 / sw, y0 / sh, log2c, cb, cr, cmode, ccp)?;
        } else if blk == 3 && cat != 0 {
            self.chroma_blocks(xb / sw, yb / sh, 2, parent_cb, parent_cr, cmode, false)?;
        }
        if self.act {
            self.act_finish(x0, y0, log2);
        }
        Ok(())
    }

    /// HEVCREXT (SR334): the chroma blocks of a transform unit in parse order (7.3.8.10) — per component one block, or
    /// two stacked at (xc, yc) and (xc, yc + (1 << log2c)) for ChromaArrayType 2 — each predicted (intra) then
    /// reconstructed; bit t of `cb` / `cr` is the cbf of block t.
    /// HEVCREXTTOOLS (SR345): `ccp` — cross_comp_pred precedes each component's blocks; a block whose cbf is 0 still
    /// takes the scaled luma residual when ResScaleVal is not 0.
    fn chroma_blocks(&mut self, xc: usize, yc: usize, log2c: u32, cb: u8, cr: u8, cmode: u32, ccp: bool) -> Result<()> {
        let bdc = self.sps.bit_depth_chroma;
        let nblk = if self.sps.chroma_array_type() == 2 { 2 } else { 1 };
        let rext = self.intra_rext();
        for (c, cbf) in [(1usize, cb), (2, cr)] {
            self.res_scale = if ccp { self.cross_comp_pred(c - 1) } else { 0 };
            for t in 0..nblk {
                let y = yc + (t << log2c);
                if self.cu_intra {
                    predict_rext(self.pic, self.geo, c, xc, y, log2c, cmode, false, bdc, rext);
                }
                if cbf & (1 << t) != 0 {
                    self.residual(xc, y, log2c, c, cmode)?;
                } else if self.res_scale != 0 {
                    let mut res = vec![0i32; 1 << (2 * log2c)];
                    self.cross_comp(&mut res);
                    self.put_residual(c, xc, y, log2c, res, bdc);
                }
            }
        }
        self.res_scale = 0;
        Ok(())
    }

    /// Parse one block's residual_coding() and add its residual to the prediction (8.6.2 .. 8.6.4, 8.6.7).
    fn residual(&mut self, x0: usize, y0: usize, log2: u32, c: usize, mode: u32) -> Result<()> {
        let (mut coeff, ts, explicit) = self.residual_coding(log2, c, mode)?;
        let bd = if c == 0 { self.sps.bit_depth_luma } else { self.sps.bit_depth_chroma };
        let range = self.sps.log2_transform_range(c);
        let mut res = if self.cu_bypass {
            coeff
        } else {
            let qp = self.qp_prime(c);
            let n = 1usize << log2;
            let factor = match self.scaling {
                Some(sl) if !(ts && n > 4) => Some(sl.factor[(log2 - 2) as usize][c + if self.cu_intra { 0 } else { 3 }].as_slice()),
                _ => None,
            };
            scale_range(&mut coeff, log2, qp, bd, factor, range);
            if ts { transform_skip_range(&coeff, log2, bd, range) } else { inverse_transform_range(&coeff, log2, c == 0 && log2 == 2 && self.cu_intra, bd, range) }
        };
        self.rext_residual(&mut res, log2, ts, mode, explicit);
        if c == 0 && self.pps.range_ext.cross_component_prediction_enabled_flag {
            self.luma_res = res.clone();
        } else if c > 0 && self.res_scale != 0 {
            self.cross_comp(&mut res);
        }
        self.put_residual(c, x0, y0, log2, res, bd);
        Ok(())
    }

    /// residual_coding() (7.3.8.11): the TransCoeffLevel array ([y * nTbS + x]), transform_skip_flag and (HEVCREXTTOOLS
    /// SR345) explicit_rdpcm_dir_flag when explicit_rdpcm_flag is 1.
    fn residual_coding(&mut self, log2: u32, c: usize, pred_mode: u32) -> Result<(Vec<i32>, bool, Option<u32>)> {
        let n = 1usize << log2;
        let mut coeff = vec![0i32; n * n];
        let rx = self.sps.range_ext;
        // HEVCREXTTOOLS (SR345): Log2MaxTransformSkipSize = log2_max_transform_skip_block_size_minus2 + 2.
        let max_ts = 2 + self.pps.range_ext.log2_max_transform_skip_block_size_minus2;
        let ts = self.pps.transform_skip_enabled_flag && !self.cu_bypass && log2 <= max_ts && self.eng.decision(TRANSFORM_SKIP + (c > 0) as usize) == 1;
        let mut explicit = None;
        if !self.cu_intra && rx.explicit_rdpcm_enabled_flag && (ts || self.cu_bypass) && self.eng.decision(EXPLICIT_RDPCM + (c > 0) as usize) == 1 {
            explicit = Some(self.eng.decision(EXPLICIT_RDPCM_DIR + (c > 0) as usize));
        }
        let lossless = ts || self.cu_bypass;
        let implicit = self.cu_intra && rx.implicit_rdpcm_enabled_flag && lossless && (pred_mode == 10 || pred_mode == 26);
        let ts_ctx = rx.transform_skip_context_enabled_flag && lossless;
        let range = self.sps.log2_transform_range(c);
        let sb_type = 2 * (c == 0) as usize + lossless as usize;
        // last_sig_coeff_{x,y}_prefix (9.3.4.2.3) and suffix.
        let (off, shift) = if c == 0 { (3 * (log2 - 2) + ((log2 - 1) >> 2), (log2 + 1) >> 2) } else { (15, log2 - 2) };
        let cmax = (log2 << 1) - 1;
        let mut px = 0;
        while px < cmax && self.eng.decision(LAST_X + (off + (px >> shift)) as usize) == 1 {
            px += 1;
        }
        let mut py = 0;
        while py < cmax && self.eng.decision(LAST_Y + (off + (py >> shift)) as usize) == 1 {
            py += 1;
        }
        let mut lx = px as usize;
        if px > 3 {
            let nb = (px >> 1) - 1;
            lx = ((1usize << nb) * (2 + (px as usize & 1))) + self.eng.bypass_bits(nb) as usize;
        }
        let mut ly = py as usize;
        if py > 3 {
            let nb = (py >> 1) - 1;
            ly = ((1usize << nb) * (2 + (py as usize & 1))) + self.eng.bypass_bits(nb) as usize;
        }
        // scanIdx (8.4.4.1 / 7.4.9.11; HEVCREXT SR334: log2TrafoSize 3 of every component at ChromaArrayType 3).
        let scan_idx = if log2 == 2 || (log2 == 3 && (c == 0 || self.sps.chroma_array_type() == 3)) {
            if (6..=14).contains(&pred_mode) {
                2
            } else if (22..=30).contains(&pred_mode) {
                1
            } else {
                0
            }
        } else {
            0
        };
        if scan_idx == 2 {
            core::mem::swap(&mut lx, &mut ly);
        }
        if lx >= n || ly >= n {
            return Err(Error::Invalid("last significant coefficient outside the block"));
        }
        let log2sb = (log2 - 2) as usize;
        let nsb = 1usize << log2sb;
        let sb_scan = &SCAN_ORDER[log2sb][scan_idx];
        let sc = &SCAN_ORDER[2][scan_idx];
        let last_sb = (0..nsb * nsb).rev().find(|&i| sb_scan[i] == ((lx >> 2) as u8, (ly >> 2) as u8)).unwrap_or(0);
        let last_pos = (0..16).rev().find(|&p| sc[p] == ((lx & 3) as u8, (ly & 3) as u8)).unwrap_or(0);
        let mut csbf = [[false; 8]; 8];
        let mut c1: usize = 1;
        // HEVCREXTTOOLS (SR345): signHidden 0 under implicit or explicit RDPCM too.
        let sign_hiding = self.pps.sign_data_hiding_enabled_flag && !self.cu_bypass && !implicit && explicit.is_none();
        let chroma = c > 0;
        for i in (0..=last_sb).rev() {
            let (xs, ys) = (sb_scan[i].0 as usize, sb_scan[i].1 as usize);
            let mut infer_dc = false;
            if i < last_sb && i > 0 {
                let mut cs = 0;
                if xs + 1 < nsb && csbf[xs + 1][ys] {
                    cs += 1;
                }
                if ys + 1 < nsb && csbf[xs][ys + 1] {
                    cs += 1;
                }
                csbf[xs][ys] = self.eng.decision(CSBF + cs.min(1) + if chroma { 2 } else { 0 }) == 1;
                infer_dc = true;
            } else {
                csbf[xs][ys] = true;
            }
            let mut nz = [0usize; 16];
            let mut nnz = 0;
            let start: i32 = if i == last_sb {
                nz[0] = last_pos;
                nnz = 1;
                last_pos as i32 - 1
            } else {
                15
            };
            if csbf[xs][ys] {
                let prev_csbf = (xs + 1 < nsb && csbf[xs + 1][ys]) as u32 | (((ys + 1 < nsb && csbf[xs][ys + 1]) as u32) << 1);
                let mut p = start;
                while p >= 0 {
                    let pu = p as usize;
                    let (xc, yc) = (xs * 4 + sc[pu].0 as usize, ys * 4 + sc[pu].1 as usize);
                    let sig = if p > 0 || !infer_dc {
                        let ctx = sig_ctx(xc, yc, xs, ys, log2, chroma, scan_idx, prev_csbf, ts_ctx);
                        self.eng.decision(SIG + ctx) == 1
                    } else {
                        true
                    };
                    if sig {
                        nz[nnz] = pu;
                        nnz += 1;
                        infer_dc = false;
                    }
                    p -= 1;
                }
            }
            if nnz == 0 {
                continue;
            }
            // coeff_abs_level_greater1_flag / greater2_flag (9.3.4.2.6 / 9.3.4.2.7).
            let mut ctx_set = if i > 0 && !chroma { 2 } else { 0 };
            if c1 == 0 {
                ctx_set += 1;
            }
            c1 = 1;
            let mut abs = [1u32; 16];
            let mut first_c2: Option<usize> = None;
            // HEVCREXTTOOLS (SR345): escapeDataPresent (7.3.8.11) for cabac_bypass_alignment.
            let mut escape = nnz > 8;
            for (k, a) in abs.iter_mut().enumerate().take(nnz.min(8)) {
                let f = self.eng.decision(GT1 + if chroma { 16 } else { 0 } + ctx_set * 4 + c1);
                if f == 1 {
                    c1 = 0;
                    if first_c2.is_none() {
                        first_c2 = Some(k);
                    } else {
                        escape = true;
                    }
                } else if c1 > 0 && c1 < 3 {
                    c1 += 1;
                }
                *a = 1 + f;
            }
            if c1 == 0 {
                if let Some(k) = first_c2 {
                    abs[k] += self.eng.decision(GT2 + if chroma { 4 } else { 0 } + ctx_set);
                    escape |= abs[k] == 3;
                }
            }
            if rx.cabac_bypass_alignment_enabled_flag && escape {
                self.eng.align_bypass();
            }
            let hidden = sign_hiding && nz[0] as i32 - nz[nnz - 1] as i32 > 3;
            let mut signs = [0u32; 16];
            for (k, s) in signs.iter_mut().enumerate().take(nnz) {
                if !(k == nnz - 1 && hidden) {
                    *s = self.eng.bypass();
                }
            }
            // coeff_abs_level_remaining (9.3.3.11) with the Rice parameter update.
            // HEVCREXTTOOLS (SR345): persistent_rice_adaptation_enabled_flag starts cRiceParam at StatCoeff[sbType] / 4,
            // updates StatCoeff on the subblock's first coeff_abs_level_remaining and lifts the Min(., 4) cap;
            // extended_precision_processing_flag reads the limited binarization and caps levels at CoeffMax.
            let persistent = rx.persistent_rice_adaptation_enabled_flag;
            let mut first_rem = true;
            let cap = if range > 15 { 1u32 << range } else { 1 << 16 };
            let mut first2 = 1u32;
            let mut rice = if persistent { (self.stat_coeff[sb_type] / 4) as u32 } else { 0 };
            for k in 0..nnz {
                let base = if k < 8 { 2 + first2 } else { 1 };
                if abs[k] == base {
                    let r = if rx.extended_precision_processing_flag {
                        self.eng.coeff_abs_level_remaining_limited(rice, range)
                    } else {
                        self.eng.coeff_abs_level_remaining(rice)
                    };
                    if persistent && first_rem {
                        self.stat_coeff_update(sb_type, r);
                        first_rem = false;
                    }
                    abs[k] = abs[k].saturating_add(r).min(cap);
                    rice = next_rice(abs[k], rice, persistent);
                }
                if abs[k] >= 2 {
                    first2 = 0;
                }
            }
            let mut sum = 0u32;
            for k in 0..nnz {
                let pu = nz[k];
                let (xc, yc) = (xs * 4 + sc[pu].0 as usize, ys * 4 + sc[pu].1 as usize);
                let mut v = (abs[k] as i32).min(1 << range);
                sum = sum.wrapping_add(abs[k]);
                if signs[k] == 1 {
                    v = -v;
                }
                coeff[yc * n + xc] = v.clamp(-(1 << range), (1 << range) - 1);
            }
            if hidden && sum & 1 == 1 {
                let pu = nz[nnz - 1];
                let (xc, yc) = (xs * 4 + sc[pu].0 as usize, ys * 4 + sc[pu].1 as usize);
                coeff[yc * n + xc] = -coeff[yc * n + xc];
            }
        }
        Ok((coeff, ts, explicit))
    }

    /// HEVCINTER: the inter half of coding_unit() (7.3.8.5) in a P or B slice — cu_skip_flag, pred_mode_flag,
    /// part_mode, the prediction units and rqt_root_cbf with the inter transform tree. Ok(false): the coding unit is
    /// intra and the caller's intra path decodes it.
    fn inter_coding_unit(&mut self, x0: i32, y0: i32, log2: u32, depth: u32) -> Result<bool> {
        let skip = self.eng.decision(CU_SKIP + self.skip_inc(x0, y0)) == 1;
        if !skip && self.eng.decision(PRED_MODE) == 1 {
            return Ok(false);
        }
        self.cu_intra = false;
        self.inter_split = false;
        let part = if skip { Part::P2Nx2N } else { self.inter_part_mode(log2) };
        let size = 1usize << log2;
        let (xu, yu) = (x0 as usize, y0 as usize);
        let fl = if self.cu_bypass { F_BYPASS } else { 0 } | if skip { F_SKIP } else { 0 };
        self.pic.fill4(xu, yu, size, size, |p, i| {
            p.ctdepth[i] = depth as u8;
            p.flags[i] = (p.flags[i] & !(F_PCM | F_BYPASS | F_SKIP)) | fl;
            p.intra_mode[i] = DC as u8;
        });
        self.mark_edges(xu, yu, size);
        let mut merge0 = false;
        for (k, &(xp, yp, w, h)) in part.pus(x0, y0, size as i32).iter().enumerate() {
            let pb = Pb { xc: x0, yc: y0, ncb: size as i32, x: xp, y: yp, w, h, part, idx: k };
            let merge = self.prediction_unit(&pb, skip, depth)?;
            if k == 0 {
                merge0 = merge;
            }
            self.mark_pu_edges(xp as usize, yp as usize, w as usize, h as usize);
        }
        if !skip {
            // rqt_root_cbf is inferred 1 for a merged 2Nx2N prediction unit.
            let root = (part == Part::P2Nx2N && merge0) || self.eng.decision(RQT_ROOT_CBF) == 1;
            if root {
                let max_depth = self.sps.max_transform_hierarchy_depth_inter;
                self.inter_split = max_depth == 0 && part != Part::P2Nx2N;
                self.transform_tree(xu, yu, xu, yu, log2, 0, 0, 1, 1, false, max_depth, DC)?;
                self.inter_split = false;
            }
        }
        Ok(true)
    }

    /// cu_skip_flag ctxInc (9.3.4.2.2): the available left and above blocks that were skipped.
    fn skip_inc(&self, x0: i32, y0: i32) -> usize {
        let f = |s: &Self, x: i32, y: i32| s.avail(x0, y0, x, y) && s.pic.flags[s.pic.idx4(x as usize, y as usize)] & F_SKIP != 0;
        f(self, x0 - 1, y0) as usize + f(self, x0, y0 - 1) as usize
    }

    /// part_mode of an inter coding unit (9.3.3.7, Table 9-43; bins 0 and 1 ctxInc 0 / 1, the third bin ctxInc 2 at
    /// the minimum size and 3 — the AMP flag — above it, the fourth bypass).
    fn inter_part_mode(&mut self, log2: u32) -> Part {
        if self.eng.decision(PART_MODE) == 1 {
            return Part::P2Nx2N;
        }
        let hor = self.eng.decision(PART_MODE + 1) == 1;
        if log2 == self.sps.log2_min_cb {
            if hor {
                return Part::P2NxN;
            }
            if log2 == 3 || self.eng.decision(PART_MODE + 2) == 1 {
                return Part::PNx2N;
            }
            return Part::PNxN;
        }
        if !self.sps.amp_enabled_flag || self.eng.decision(PART_MODE + 3) == 1 {
            return if hor { Part::P2NxN } else { Part::PNx2N };
        }
        match (hor, self.eng.bypass()) {
            (true, 0) => Part::P2NxnU,
            (true, _) => Part::P2NxnD,
            (false, 0) => Part::PnLx2N,
            (false, _) => Part::PnRx2N,
        }
    }

    /// The left / top edges of a prediction block (8.7.2.3: prediction block edges are filtered too).
    fn mark_pu_edges(&mut self, x0: usize, y0: usize, w: usize, h: usize) {
        let (pw, ph) = (self.pic.width, self.pic.height);
        for y in (y0..(y0 + h).min(ph)).step_by(4) {
            let i = self.pic.idx4(x0, y);
            self.pic.flags[i] |= F_PU_EDGE_V;
        }
        for x in (x0..(x0 + w).min(pw)).step_by(4) {
            let i = self.pic.idx4(x, y0);
            self.pic.flags[i] |= F_PU_EDGE_H;
        }
    }

    /// TR with cMax `cmax` whose first `ctx_bins` bins use contexts `slot + i` and the rest bypass (merge_idx, ref_idx).
    fn tr_ctx(&mut self, slot: usize, ctx_bins: u32, cmax: u32) -> u32 {
        let mut v = 0;
        while v < cmax {
            let b = if v < ctx_bins { self.eng.decision(slot + v as usize) } else { self.eng.bypass() };
            if b == 0 {
                break;
            }
            v += 1;
        }
        v
    }

    /// inter_pred_idc (9.3.3.8): bin 0 (ctxInc CtDepth) "1" is PRED_BI unless nPbW + nPbH is 12; the last bin (ctxInc
    /// 4) chooses PRED_L0 / PRED_L1.
    fn inter_pred_idc(&mut self, wh: i32, depth: u32) -> u32 {
        if wh != 12 && self.eng.decision(INTER_PRED_IDC + depth.min(3) as usize) == 1 {
            return PRED_BI;
        }
        if self.eng.decision(INTER_PRED_IDC + 4) == 1 { PRED_L1 } else { PRED_L0 }
    }

    /// mvd_coding() (7.3.8.9): MvdLX[0..2].
    fn mvd_coding(&mut self) -> [i32; 2] {
        let g0 = [self.eng.decision(ABS_MVD_GT0), self.eng.decision(ABS_MVD_GT0)];
        let mut g1 = [0u32; 2];
        for c in 0..2 {
            if g0[c] == 1 {
                g1[c] = self.eng.decision(ABS_MVD_GT1);
            }
        }
        let mut v = [0i32; 2];
        for c in 0..2 {
            if g0[c] == 1 {
                let mut a = 1 + g1[c] as i32;
                if g1[c] == 1 {
                    a += self.eng.bypass_egk(1).min(1 << 15) as i32;
                }
                if self.eng.bypass() == 1 {
                    a = -a;
                }
                v[c] = a;
            }
        }
        v
    }

    /// prediction_unit() (7.3.8.6): the syntax, the motion (merge 8.5.3.2.2 or AMVP 8.5.3.2.6 + MvdLX), stored per 4x4,
    /// and the predicted samples (8.5.3.3). Returns merge_flag.
    fn prediction_unit(&mut self, pb: &Pb, skip: bool, depth: u32) -> Result<bool> {
        let Some(ctx) = self.inter else {
            return Err(Error::Invalid("inter coding unit in an I slice"));
        };
        let max_merge = self.sh.max_num_merge_cand;
        let merge = skip || self.eng.decision(MERGE_FLAG) == 1;
        let motion = if merge {
            let idx = if max_merge > 1 { self.tr_ctx(MERGE_IDX, 1, max_merge - 1) } else { 0 };
            let mut mm = merge_motion(self.pic, self.geo, &ctx, self.sh, self.pps, pb, idx as usize);
            // HEVCREXTSCC (SR357, SPEC-CHECK): integer vectors under use_integer_mv_flag.
            if self.sh.use_integer_mv_flag {
                mm.mv = mm.mv.map(int_mv);
            }
            mm
        } else {
            let idc = if self.sh.slice_type == SliceType::B { self.inter_pred_idc(pb.w + pb.h, depth) } else { PRED_L0 };
            let mut m = PuMotion::default();
            let mut mvd = [[0i32; 2]; 2];
            let mut flag = [0u32; 2];
            for x in 0..2 {
                if (x == 0 && idc == PRED_L1) || (x == 1 && idc == PRED_L0) {
                    continue;
                }
                let active = if x == 0 { self.sh.num_ref_idx_l0_active } else { self.sh.num_ref_idx_l1_active };
                m.ref_idx[x] = if active > 1 { self.tr_ctx(REF_IDX, 2, active - 1) } else { 0 } as i8;
                if !(x == 1 && self.sh.mvd_l1_zero_flag && idc == PRED_BI) {
                    mvd[x] = self.mvd_coding();
                }
                flag[x] = self.eng.decision(MVP_FLAG);
                m.pred |= 1 << x;
            }
            ctx.complete(&mut m);
            for x in 0..2 {
                if m.uses(x) {
                    let mvp = amvp(self.pic, self.geo, &ctx, self.sh, pb, x, m.ref_idx[x] as usize)[flag[x] as usize];
                    // HEVCREXTSCC (SR357): under use_integer_mv_flag MvdLX is in integer samples and the predictor floored.
                    let (mvp, s) = if self.sh.use_integer_mv_flag { (int_mv(mvp), 2) } else { (mvp, 0) };
                    m.mv[x] = [wrap_mv(mvp[0] + (mvd[x][0] << s)), wrap_mv(mvp[1] + (mvd[x][1] << s))];
                }
            }
            m
        };
        if !self.ibc_region_ok(&ctx, pb, &motion) {
            return Err(Error::Unsupported("intra block copy outside the decoded region (HEVCREXT-SCC)"));
        }
        self.pic.fill4(pb.x as usize, pb.y as usize, pb.w as usize, pb.h as usize, |p, i| p.motion[i] = motion);
        let (bdy, bdc) = (self.sps.bit_depth_luma, self.sps.bit_depth_chroma);
        predict_pu(self.pic, &ctx, self.sh, self.pps, bdy, bdc, self.sps.range_ext.high_precision_offsets_enabled_flag, pb.x, pb.y, pb.w, pb.h, &motion);
        Ok(merge)
    }

    /// HEVCREXTTOOLS (SR345): the range extension's intra switches for the coding unit under decoding (8.4.4.2.3,
    /// 8.4.4.2.6: disableIntraBoundaryFilter is implicit_rdpcm_enabled_flag with cu_transquant_bypass_flag).
    fn intra_rext(&self) -> IntraRext {
        let rx = self.sps.range_ext;
        // HEVCREXTSCC (SR357): or intra_boundary_filtering_disabled_flag.
        let off = (rx.implicit_rdpcm_enabled_flag && self.cu_bypass) || self.sps.scc.intra_boundary_filtering_disabled_flag;
        IntraRext { smoothing_disabled: rx.intra_smoothing_disabled_flag, boundary_filter_disabled: off, constrained: self.pps.constrained_intra_pred_flag }
    }

    /// HEVCREXTTOOLS (SR345): the residual of a transform-skip or transquant-bypass block after its residual array is
    /// formed — the 180-degree rotation (transform_skip_rotation_enabled_flag, nTbS 4, intra) then the RDPCM accumulation
    /// (8.6.8): implicit in intra at predModeIntra 10 (horizontal) / 26 (vertical), explicit by explicit_rdpcm_dir_flag.
    fn rext_residual(&self, res: &mut [i32], log2: u32, ts: bool, mode: u32, explicit: Option<u32>) {
        if !(ts || self.cu_bypass) {
            return;
        }
        let n = 1usize << log2;
        let rx = self.sps.range_ext;
        if rx.transform_skip_rotation_enabled_flag && n == 4 && self.cu_intra {
            res.reverse();
        }
        let dir = if self.cu_intra {
            match mode {
                10 if rx.implicit_rdpcm_enabled_flag => Some(0),
                26 if rx.implicit_rdpcm_enabled_flag => Some(1),
                _ => None,
            }
        } else {
            explicit
        };
        match dir {
            Some(0) => {
                for y in 0..n {
                    for x in 1..n {
                        res[y * n + x] += res[y * n + x - 1];
                    }
                }
            }
            Some(_) => {
                for y in 1..n {
                    for x in 0..n {
                        res[y * n + x] += res[(y - 1) * n + x];
                    }
                }
            }
            None => {}
        }
    }

    /// HEVCREXTTOOLS (SR345) 8.6.6: r += (ResScaleVal * ((rY << BitDepthC) >> BitDepthY)) >> 3.
    fn cross_comp(&self, res: &mut [i32]) {
        let (bdy, bdc) = (self.sps.bit_depth_luma, self.sps.bit_depth_chroma);
        let k = self.res_scale as i64;
        for (r, &l) in res.iter_mut().zip(self.luma_res.iter()) {
            *r += ((k * (((l as i64) << bdc) >> bdy)) >> 3) as i32;
        }
    }

    /// HEVCREXTTOOLS (SR345) cross_comp_pred(x0, y0, c) (7.3.8.12): log2_res_scale_abs_plus1 (TR cMax 4, ctxInc 4c +
    /// binIdx) and res_scale_sign_flag (ctxInc c) -> ResScaleVal (7-xx).
    fn cross_comp_pred(&mut self, c: usize) -> i32 {
        let mut v = 0usize;
        while v < 4 && self.eng.decision(LOG2_RES_SCALE + 4 * c + v) == 1 {
            v += 1;
        }
        if v == 0 {
            return 0;
        }
        let sign = self.eng.decision(RES_SCALE_SIGN + c) as i32;
        (1 << (v - 1)) * (1 - 2 * sign)
    }

    /// HEVCREXTTOOLS (SR345) 7.3.8.10: cu_chroma_qp_offset_flag and cu_chroma_qp_offset_idx (TR cMax
    /// chroma_qp_offset_list_len_minus1, one context) -> CuQpOffsetCb / CuQpOffsetCr.
    fn cu_chroma_qp_offset(&mut self) {
        let pps = self.pps;
        let e = &pps.range_ext;
        let len = e.cb_qp_offset_list.len().min(e.cr_qp_offset_list.len());
        self.cu_qp_offset = if self.eng.decision(CU_CHROMA_QP_OFFSET_FLAG) == 1 && len > 0 {
            let mut idx = 0usize;
            while idx + 1 < len && self.eng.decision(CU_CHROMA_QP_OFFSET_IDX) == 1 {
                idx += 1;
            }
            (e.cb_qp_offset_list[idx], e.cr_qp_offset_list[idx])
        } else {
            (0, 0)
        };
        self.chroma_qp_offset_coded = true;
    }

    /// HEVCREXTTOOLS (SR345) 9.3.3.11: StatCoeff[sbType] after the subblock's first coeff_abs_level_remaining `r`.
    fn stat_coeff_update(&mut self, sb_type: usize, r: u32) {
        let s = self.stat_coeff[sb_type];
        let k = (s / 4).min(31) as u32;
        if r as u64 >= 3u64 << k {
            self.stat_coeff[sb_type] = s.saturating_add(1);
        } else if (2 * r as u64) < (1u64 << k) && s > 0 {
            self.stat_coeff[sb_type] = s - 1;
        }
    }
}

/// cRiceParam after a level of `abs` (9.3.3.11). StatCoeff can start it at 31, whose three times 2^31 is past u32 (SR2080).
fn next_rice(abs: u32, rice: u32, persistent: bool) -> u32 {
    if abs as u64 <= 3u64 << rice {
        rice
    } else if persistent {
        rice + 1
    } else {
        (rice + 1).min(4)
    }
}

#[cfg(test)]
#[test]
fn a_rice_parameter_of_31_has_a_next() {
    assert_eq!((next_rice(1 << 22, 31, true), next_rice(4, 0, true), next_rice(3, 0, true), next_rice(49, 4, false)), (31, 1, 0, 4));
}

/// sig_coeff_flag ctxInc (9.3.4.2.5); HEVCREXTTOOLS (SR345): `ts_ctx` is transform_skip_context_enabled_flag with
/// transform_skip_flag or cu_transquant_bypass_flag — sigCtx 42 (luma) / 16 (chroma, ctxInc 27 + 16).
pub fn sig_ctx(xc: usize, yc: usize, xs: usize, ys: usize, log2: u32, chroma: bool, scan_idx: usize, prev_csbf: u32, ts_ctx: bool) -> usize {
    let s = if ts_ctx {
        if chroma { 16 } else { 42 }
    } else if log2 == 2 {
        CTX_IDX_MAP[(yc << 2) + xc] as usize
    } else if xc + yc == 0 {
        0
    } else {
        let (xp, yp) = (xc & 3, yc & 3);
        let mut s = match prev_csbf {
            0 => {
                if xp + yp == 0 {
                    2
                } else if xp + yp < 3 {
                    1
                } else {
                    0
                }
            }
            1 => {
                if yp == 0 {
                    2
                } else if yp == 1 {
                    1
                } else {
                    0
                }
            }
            2 => {
                if xp == 0 {
                    2
                } else if xp == 1 {
                    1
                } else {
                    0
                }
            }
            _ => 2,
        };
        if !chroma {
            if (xs, ys) != (0, 0) {
                s += 3;
            }
            s += if log2 == 3 {
                if scan_idx == 0 { 9 } else { 15 }
            } else {
                21
            };
        } else {
            s += if log2 == 3 { 9 } else { 12 };
        }
        s
    };
    if chroma { 27 + s } else { s }
}

// ---------------------------------------------------------------- HEVCREXTSCC (LEDGER SR357)

impl<'a> SliceDecoder<'a> {
    /// delta_qp() (7.3.8.14): cu_qp_delta_abs / cu_qp_delta_sign_flag -> CuQpDeltaVal and QpY (8-283). Lifted from
    /// transform_unit so the palette escape shares it (HEVCREXTSCC); the caller tests cu_qp_delta_enabled_flag and
    /// IsCuQpDeltaCoded.
    fn delta_qp(&mut self) -> Result<()> {
        let mut v: i32 = 0;
        if self.eng.decision(CU_QP_DELTA_ABS) == 1 {
            v = 1;
            while v < 5 && self.eng.decision(CU_QP_DELTA_ABS + 1) == 1 {
                v += 1;
            }
            if v == 5 {
                v += self.eng.bypass_egk(0).min(1 << 16) as i32;
            }
        }
        if v > 0 && self.eng.bypass() == 1 {
            v = -v;
        }
        let off = 3 * (self.sps.bit_depth_luma as i32 - 8);
        if v < -(26 + off) || v > 25 + off {
            return Err(Error::Invalid("CuQpDeltaVal out of range"));
        }
        self.is_cu_qp_delta_coded = true;
        self.cu_qp_delta_val = v;
        self.update_qp();
        Ok(())
    }

    /// The scaling qP of component `c` (8.6.1 Qp'Y / Qp'Cb / Qp'Cr; HEVCREXTTOOLS SR345: + CuQpOffsetCb / Cr), lifted from
    /// residual so the palette escape shares it. HEVCREXTSCC (SR357, SPEC-CHECK): in a transform unit with
    /// tu_residual_act_flag, + PpsActQpOffset + SliceActQpOffset of the component, clamped at 0.
    fn qp_prime(&self, c: usize) -> i32 {
        let bd = if c == 0 { self.sps.bit_depth_luma } else { self.sps.bit_depth_chroma };
        let off = 6 * (bd as i32 - 8);
        let qp = if c == 0 {
            self.qp_y + off
        } else {
            let (po, so, co) = if c == 1 {
                (self.pps.cb_qp_offset, self.sh.cb_qp_offset, self.cu_qp_offset.0)
            } else {
                (self.pps.cr_qp_offset, self.sh.cr_qp_offset, self.cu_qp_offset.1)
            };
            let qpi = (self.qp_y + po + so + co).clamp(-off, 57);
            // 8.6.1: Table 8-10 at ChromaArrayType 1, else Min(qPi, 51) (HEVCREXT SR334).
            (if self.sps.chroma_array_type() == 1 { qpc_420(qpi) } else { qpi.min(51) }) + off
        };
        if self.act { (qp + self.pps.scc.act_qp_offset[c] + self.sh.slice_act_qp_offset[c]).max(0) } else { qp }
    }

    /// Add a block's residual to its prediction, or (HEVCREXTSCC) hold it for the transform unit's inverse colour
    /// transform when tu_residual_act_flag is 1.
    fn put_residual(&mut self, c: usize, x0: usize, y0: usize, log2: u32, res: Vec<i32>, bd: u32) {
        if self.act {
            self.act_res[c] = res;
        } else {
            add_residual(&mut self.pic.planes[c], x0, y0, log2, &res, bd);
        }
    }

    /// HEVCREXTSCC 8.6.8: the transform unit's three residuals through the inverse YCgCo-R, then added (ChromaArrayType 3:
    /// every component at (x0, y0), nTbS 1 << log2).
    fn act_finish(&mut self, x0: usize, y0: usize, log2: u32) {
        self.act = false;
        let [mut ry, mut rcb, mut rcr] = core::mem::take(&mut self.act_res);
        inverse_ycgco_r(&mut ry, &mut rcb, &mut rcr);
        let (bdy, bdc) = (self.sps.bit_depth_luma, self.sps.bit_depth_chroma);
        add_residual(&mut self.pic.planes[0], x0, y0, log2, &ry, bdy);
        add_residual(&mut self.pic.planes[1], x0, y0, log2, &rcb, bdc);
        add_residual(&mut self.pic.planes[2], x0, y0, log2, &rcr, bdc);
    }

    /// HEVCREXTSCC: the decoded-region constraint of a prediction block referring to the current picture (intra block
    /// copy): the top-left and bottom-right reference samples, widened by 2 where ChromaArrayType 1 / 2 interpolates a
    /// fractional chroma vector, are available (6.4.1) from (xPb, yPb), and the block's last CTB column is no further
    /// right of the current CTB than its last CTB row is above it. False: the stream is refused by name.
    fn ibc_region_ok(&self, ctx: &InterCtx, pb: &Pb, m: &PuMotion) -> bool {
        let cat = self.sps.chroma_array_type();
        let (sw, sh) = self.pic.chroma.sub();
        for x in 0..2 {
            if !m.uses(x) || !ctx.is_cur(x, m.ref_idx[x]) {
                continue;
            }
            let mv = m.mv[x];
            let frac = |v: i32, s: usize| (cat == 1 || cat == 2) && (v * 2 / s as i32) & 7 != 0;
            let (ox, oy) = (if frac(mv[0], sw) { 2 } else { 0 }, if frac(mv[1], sh) { 2 } else { 0 });
            let (xr, yr) = (pb.x + (mv[0] >> 2), pb.y + (mv[1] >> 2));
            let (xe, ye) = (xr + pb.w - 1 + ox, yr + pb.h - 1 + oy);
            if !self.avail(pb.x, pb.y, xr - ox, yr - oy) || !self.avail(pb.x, pb.y, xe, ye) {
                return false;
            }
            let l = self.sps.log2_ctb;
            if (xe >> l) - (pb.x >> l) > (pb.y >> l) - (ye >> l) {
                return false;
            }
        }
        true
    }

    /// HEVCREXTSCC: a coding unit with palette_mode_flag 1 — its facts (intra, DC for the MPM of its neighbours, the
    /// palette mark for deblocking), palette_coding() (7.3.8.13), the samples (8.4.4.2.7) and the predictor update.
    fn palette_cu(&mut self, x0: i32, y0: i32, log2: u32, depth: u32) -> Result<()> {
        let size = 1usize << log2;
        let (xu, yu) = (x0 as usize, y0 as usize);
        let bypass = self.cu_bypass;
        self.pic.fill4(xu, yu, size, size, |p, i| {
            p.ctdepth[i] = depth as u8;
            p.flags[i] = (p.flags[i] & !(F_PCM | F_BYPASS)) | if bypass { F_BYPASS } else { 0 };
            p.intra_mode[i] = DC as u8;
            p.palette[i] = true;
        });
        self.mark_edges(xu, yu, size);
        let sps = self.sps;
        let ncomp = if sps.chroma_array_type() == 0 { 1 } else { 3 };
        let bd = [sps.bit_depth_luma, sps.bit_depth_chroma, sps.bit_depth_chroma];
        let max_size = sps.scc.palette_max_size as usize;
        // The predictor reuse (palette_predictor_run, EG0) and CurrentPaletteEntries.
        let psize = self.plt_pred.size();
        let mut reuse = vec![false; psize];
        let mut cur: [Vec<u16>; 3] = Default::default();
        let mut i = 0usize;
        while i < psize && cur[0].len() < max_size {
            let run = self.eng.bypass_egk(0).min(256) as usize;
            if run == 1 {
                break;
            }
            if run > 1 {
                i += run - 1;
            }
            if i >= psize {
                return Err(Error::Invalid("palette_predictor_run past the predictor"));
            }
            reuse[i] = true;
            for (c, row) in cur.iter_mut().enumerate() {
                row.push(self.plt_pred.entries[c][i]);
            }
            i += 1;
        }
        let npred = cur[0].len();
        let nnew = if npred < max_size { self.eng.bypass_egk(0) as usize } else { 0 };
        if npred + nnew > max_size {
            return Err(Error::Invalid("num_signalled_palette_entries"));
        }
        for (c, row) in cur.iter_mut().enumerate() {
            for _ in 0..nnew {
                row.push(if c < ncomp { self.eng.bypass_bits(bd[c]) as u16 } else { 0 });
            }
        }
        let size_cur = npred + nnew;
        let escape = size_cur == 0 || self.eng.bypass() == 1;
        // MaxPaletteIndex = CurrentPaletteSize - 1 + palette_escape_val_present_flag.
        let max_idx = (size_cur + escape as usize).saturating_sub(1) as u32;
        let total = size * size;
        let mut idc: Vec<u32> = Vec::new();
        let (mut final_copy, mut transpose) = (false, false);
        let mut num_indices = 0usize;
        if max_idx > 0 {
            num_indices = self.eng.coeff_abs_level_remaining(3 + ((max_idx + 1) >> 3)) as usize + 1;
            if num_indices > total {
                return Err(Error::Invalid("num_palette_indices_minus1"));
            }
            let mut adjust = 0;
            for _ in 0..num_indices {
                idc.push(if max_idx - adjust > 0 { bypass_tb(&mut self.eng, max_idx - adjust) } else { 0 });
                adjust = 1;
            }
            final_copy = self.eng.bypass() == 1;
            transpose = self.eng.decision(PALETTE_TRANSPOSE) == 1;
        }
        if escape {
            if self.pps.cu_qp_delta_enabled_flag && !self.is_cu_qp_delta_coded {
                self.delta_qp()?;
            }
            if self.sh.cu_chroma_qp_offset_enabled_flag && !self.cu_bypass && !self.chroma_qp_offset_coded {
                self.cu_chroma_qp_offset();
            }
        }
        // The index map ([y * nCbS + x]) in traverse scan, runs of an index or of the row above.
        let at = |p: usize| {
            let (x, y) = traverse(log2, p, transpose);
            y * size + x
        };
        let above_of = |i: usize| if transpose { i - 1 } else { i - size };
        let mut map = vec![0u8; total];
        let mut copied = vec![false; total];
        let mut remaining = num_indices;
        let mut pos = 0usize;
        while pos < total {
            let ic = at(pos);
            let mut run = (total - pos - 1) as u32;
            let mut copy = false;
            if max_idx > 0 && pos >= size && !copied[at(pos - 1)] {
                if remaining > 0 && pos < total - 1 {
                    copy = self.eng.decision(PALETTE_COPY_ABOVE) == 1;
                } else {
                    copy = !(pos == total - 1 && remaining > 0);
                }
            }
            if !copy {
                // 7.4.9.13: palette_idx_idc skips adjustedRefPaletteIndex, the index on the left in scan order (or
                // above the current sample after a copy run).
                let raw = idc.get(num_indices - remaining).copied().unwrap_or(0);
                let refi = if pos == 0 {
                    max_idx + 1
                } else {
                    let p = at(pos - 1);
                    if copied[p] { map[above_of(ic)] as u32 } else { map[p] as u32 }
                };
                map[ic] = (if raw >= refi { raw + 1 } else { raw }).min(max_idx) as u8;
            }
            if max_idx > 0 {
                if !copy {
                    remaining = remaining.checked_sub(1).ok_or(Error::Invalid("palette indices exhausted"))?;
                }
                if remaining > 0 || copy != final_copy {
                    let max_run = (total - pos - 1) as i64 - remaining as i64 - final_copy as i64;
                    if max_run < 0 {
                        return Err(Error::Invalid("PaletteMaxRunMinus1"));
                    }
                    run = 0;
                    if max_run > 0 {
                        let pre = run_prefix(&mut self.eng, max_run as u32, copy, if copy { 0 } else { map[ic] as u32 });
                        run = run_value(&mut self.eng, max_run as u32, pre);
                    }
                }
            }
            if run as usize > total - pos - 1 {
                return Err(Error::Invalid("PaletteRunMinus1"));
            }
            for _ in 0..=run {
                let ir = at(pos);
                copied[ir] = copy;
                map[ir] = if copy { map[above_of(ir)] } else { map[ic] };
                pos += 1;
            }
        }
        // palette_escape_val per component, at the chroma sample positions of the format.
        let mut esc: [Vec<u32>; 3] = [vec![0; total], vec![0; total], vec![0; total]];
        if escape {
            let (sw, sh) = self.pic.chroma.sub();
            for (c, row) in esc.iter_mut().enumerate().take(ncomp) {
                for p in 0..total {
                    let (x, y) = traverse(log2, p, transpose);
                    if map[y * size + x] as u32 == max_idx && (c == 0 || (x % sw == 0 && y % sh == 0)) {
                        row[y * size + x] = escape_val(&mut self.eng, self.cu_bypass, bd[c]);
                    }
                }
            }
        }
        let qp = [self.qp_prime(0), self.qp_prime(1), self.qp_prime(2)];
        reconstruct(self.pic, xu, yu, log2, &cur, &map, &esc, if escape { Some(max_idx) } else { None }, self.cu_bypass, qp, bd, ncomp);
        self.plt_pred.update(&cur, &reuse, sps.scc.palette_max_predictor_size() as usize);
        self.finish_cu(xu, yu, size)
    }
}
