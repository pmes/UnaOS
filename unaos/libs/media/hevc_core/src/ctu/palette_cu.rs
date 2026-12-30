// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (A/V) — seam `shared-core` (hevc_core's slice data).
//!
//! The palette coding unit (HEVCREXTSCC, LEDGER SR357; 7.3.8.13), moved whole from ctu.rs for its length (SR2080).

use alloc::vec;
use alloc::vec::Vec;

use super::SliceDecoder;
use crate::intra::DC;
use crate::palette::{bypass_tb, escape_val, reconstruct, run_prefix, run_value, traverse};
use crate::picture::{F_BYPASS, F_PCM};
use crate::tables::{PALETTE_COPY_ABOVE, PALETTE_TRANSPOSE};
use crate::{Error, Result};

impl SliceDecoder<'_> {
    /// HEVCREXTSCC: a coding unit with palette_mode_flag 1 — its facts (intra, DC for the MPM of its neighbours, the
    /// palette mark for deblocking), palette_coding() (7.3.8.13), the samples (8.4.4.2.7) and the predictor update.
    pub(super) fn palette_cu(&mut self, x0: i32, y0: i32, log2: u32, depth: u32) -> Result<()> {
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
            // copy_above_indices_for_final_run_flag: in the context of copy_above_palette_indices_flag (SCCIBC SR10774)
            final_copy = self.eng.decision(PALETTE_COPY_ABOVE) == 1;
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
            let mut idx_idc = 0; // palette_idx_idc as coded: the context of the run after it (SCCIBC SR10774)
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
                idx_idc = raw;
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
                        let pre = run_prefix(&mut self.eng, max_run as u32, copy, idx_idc);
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
