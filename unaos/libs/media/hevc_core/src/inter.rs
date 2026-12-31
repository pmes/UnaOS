// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (A/V) — seam `shared-core` (hevc_core's inter prediction).
//!
//! HEVCINTER (LEDGER SR216): the decoding process for coding units coded in inter prediction mode (8.5.3), written
//! from ITU-T Rec. H.265: the prediction block geometry of each PartMode, the availability of prediction blocks
//! (6.4.2), the merge mode (8.5.3.2.2 .. 8.5.3.2.5: parallel merge level, spatial A1 B1 B0 A0 B2 with their pruning,
//! the temporal candidate, combined bi-predictive and zero candidates, the 8x4 / 4x8 bi-prediction restriction),
//! motion vector prediction (8.5.3.2.6 / 8.5.3.2.7 with POC-distance scaling), temporal motion vector prediction
//! (8.5.3.2.8 / 8.5.3.2.9), the fractional sample interpolation (8.5.3.3.3: luma 8-tap, chroma 4-tap, 14-bit
//! intermediates) and the weighted sample prediction (8.5.3.3.4.2 default, 8.5.3.3.4.3 explicit). The syntax is
//! parsed in [`crate::ctu`]; h264_core's 6-tap / bilinear motion compensation is a different filter and is not used.

use alloc::vec;
use alloc::vec::Vec;

use crate::dpb::{Dpb, RefList, CUR_PIC, NO_PIC};
use core::cell::Cell;
use crate::picture::{Picture, Plane, PuMotion};
use crate::ps::{Geometry, Pps};
use crate::slice::{SliceHeader, SliceType};
use crate::tables::{CHROMA_FILTER, COMB_IDX, LUMA_FILTER};

/// inter_pred_idc values (Table 7-15).
pub const PRED_L0: u32 = 0;
pub const PRED_L1: u32 = 1;
pub const PRED_BI: u32 = 2;

/// PartMode of an inter coding unit (Table 7-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    P2Nx2N,
    P2NxN,
    PNx2N,
    PNxN,
    P2NxnU,
    P2NxnD,
    PnLx2N,
    PnRx2N,
}

impl Part {
    /// The prediction blocks (x, y, w, h) of an n x n coding block at (x0, y0), in partIdx order (7.3.8.5).
    pub fn pus(self, x0: i32, y0: i32, n: i32) -> Vec<(i32, i32, i32, i32)> {
        let (h, q, q3) = (n / 2, n / 4, 3 * n / 4);
        match self {
            Part::P2Nx2N => vec![(x0, y0, n, n)],
            Part::P2NxN => vec![(x0, y0, n, h), (x0, y0 + h, n, h)],
            Part::PNx2N => vec![(x0, y0, h, n), (x0 + h, y0, h, n)],
            Part::PNxN => vec![(x0, y0, h, h), (x0 + h, y0, h, h), (x0, y0 + h, h, h), (x0 + h, y0 + h, h, h)],
            Part::P2NxnU => vec![(x0, y0, n, q), (x0, y0 + q, n, q3)],
            Part::P2NxnD => vec![(x0, y0, n, q3), (x0, y0 + q3, n, q)],
            Part::PnLx2N => vec![(x0, y0, q, n), (x0 + q, y0, q3, n)],
            Part::PnRx2N => vec![(x0, y0, q3, n), (x0 + q3, y0, q, n)],
        }
    }
}

/// One prediction block: its coding block (xCb, yCb, nCbS), its own position and size, PartMode and partIdx.
#[derive(Clone, Copy, Debug)]
pub struct Pb {
    pub xc: i32,
    pub yc: i32,
    pub ncb: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub part: Part,
    pub idx: usize,
}

/// What a picture took of what is lost, or not there (h264_core's rule, SR10966, SR11080): one none of whose blocks takes any of it is right to the bit.
#[derive(Default)]
pub struct Over {
    /// It is decoded all the same, for a refresh is under way or over; else the first block that takes any of it ends it.
    pub going: bool,
    pub took: Cell<bool>,
    /// And some of that was not there: the latest PicOrderCntVal of such a one.
    pub gone: Cell<Option<i32>>,
}

impl Over {
    fn take(&self, p: Option<&Picture>) {
        self.took.set(true);
        self.gone.set(self.gone.get().max(p.filter(|p| p.gone).map(|p| p.poc)));
    }
}

/// What an inter slice predicts from: its reference picture lists over the DPB, the current PicOrderCntVal, the
/// collocated picture of the temporal predictor (slice_temporal_mvp_enabled_flag) and NoBackwardPredFlag.
#[derive(Clone, Copy)]
pub struct InterCtx<'a> {
    pub lists: &'a [RefList; 2],
    pub dpb: &'a Dpb,
    pub poc: i32,
    pub col: Option<&'a Picture>,
    /// The collocated picture is lost, or not there.
    pub col_lost: bool,
    pub no_backward_pred: bool,
    pub over: &'a Over,
}

impl<'a> InterCtx<'a> {
    pub fn new(lists: &'a [RefList; 2], dpb: &'a Dpb, poc: i32, sh: &SliceHeader, over: &'a Over) -> InterCtx<'a> {
        let mut absent = false;
        let col = if sh.temporal_mvp_enabled_flag {
            let l = if sh.slice_type == SliceType::B && !sh.collocated_from_l0_flag { 1 } else { 0 };
            let i = lists[l].dpb.get(sh.collocated_ref_idx as usize);
            absent = i == Some(&NO_PIC);
            i.and_then(|&i| dpb.pics.get(i)).map(|d| &d.pic)
        } else {
            None
        };
        // NoBackwardPredFlag (8.5.3.2.9): DiffPicOrderCnt(aPic, CurrPic) <= 0 for every picture of both lists.
        let no_backward_pred = lists.iter().all(|l| l.poc.iter().all(|&p| p <= poc));
        InterCtx { lists, dpb, poc, col, col_lost: absent || col.is_some_and(|c| c.lost), no_backward_pred, over }
    }

    /// The reference picture RefPicListX[refIdx].
    pub fn ref_pic(&self, x: usize, ref_idx: i8) -> Option<&'a Picture> {
        let i = *self.lists[x].dpb.get(usize::try_from(ref_idx).ok()?)?;
        let p = self.dpb.pics.get(i).map(|d| &d.pic);
        if i == NO_PIC || p.is_some_and(|p| p.lost) {
            self.over.take(p);
        }
        p
    }

    /// HEVCREXTSCC (SR357): RefPicListX[refIdx] is the current picture (intra block copy).
    pub fn is_cur(&self, x: usize, ref_idx: i8) -> bool {
        usize::try_from(ref_idx).ok().and_then(|r| self.lists[x].dpb.get(r)).is_some_and(|&i| i == CUR_PIC)
    }

    /// Normalise a motion (an unused list reset) and fill each used list's reference POC and long-term flag.
    pub fn complete(&self, m: &mut PuMotion) {
        for x in 0..2 {
            let r = if m.uses(x) { usize::try_from(m.ref_idx[x]).ok().filter(|&r| r < self.lists[x].len()) } else { None };
            match r {
                Some(r) => {
                    m.ref_poc[x] = self.lists[x].poc[r];
                    m.ref_lt[x] = self.lists[x].long_term[r];
                }
                None => {
                    m.pred &= !(1 << x);
                    m.ref_idx[x] = -1;
                    m.mv[x] = [0, 0];
                    m.ref_poc[x] = 0;
                    m.ref_lt[x] = false;
                }
            }
        }
    }
}

/// 6.4.2: the motion of the prediction block covering (xn, yn) when it is available to `b` and inter-coded.
fn neighbour(pic: &Picture, geo: &Geometry, b: &Pb, xn: i32, yn: i32) -> Option<PuMotion> {
    let same_cb = b.xc <= xn && xn < b.xc + b.ncb && b.yc <= yn && yn < b.yc + b.ncb;
    let avail = if !same_cb {
        pic.available(geo, b.x, b.y, xn, yn)
    } else {
        !((b.w << 1) == b.ncb && (b.h << 1) == b.ncb && b.idx == 1 && b.yc + b.h <= yn && b.xc + b.w > xn)
    };
    if !avail || xn < 0 || yn < 0 {
        return None;
    }
    let m = pic.motion[pic.idx4(xn as usize, yn as usize)];
    if m.pred == 0 { None } else { Some(m) }
}

/// The 16-bit wrap of mvLX = mvpLX + mvdLX (8-272 .. 8-275).
pub fn wrap_mv(v: i32) -> i32 {
    let u = (v as i64).rem_euclid(1 << 16);
    (if u >= 1 << 15 { u - (1 << 16) } else { u }) as i32
}

/// The POC-distance scaling of a motion vector (8-206 .. 8-211 / 8-183 .. 8-188): td and tb are the unclipped
/// DiffPicOrderCnt values.
pub(crate) fn scale_mv(mv: [i32; 2], td: i32, tb: i32) -> [i32; 2] {
    let td = td.clamp(-128, 127);
    let tb = tb.clamp(-128, 127);
    if td == 0 {
        return mv;
    }
    let tx = (16384 + (td.abs() >> 1)) / td;
    let dsf = ((tb * tx + 32) >> 6).clamp(-4096, 4095);
    mv.map(|v| {
        let p = dsf * v;
        (p.signum() * ((p.abs() + 127) >> 8)).clamp(-32768, 32767)
    })
}

/// 8.5.3.2.9: the collocated motion vector of list `x` for reference index `ref_idx` at the modified location
/// (xc, yc) of ColPic.
fn col_mv(ctx: &InterCtx, col: &Picture, sh: &SliceHeader, xc: i32, yc: i32, x: usize, ref_idx: usize) -> Option<[i32; 2]> {
    if xc < 0 || yc < 0 || xc as usize >= col.width || yc as usize >= col.height {
        return None;
    }
    let m = col.motion[col.idx4(xc as usize, yc as usize)];
    if m.pred == 0 {
        return None;
    }
    let lc = if !m.uses(0) {
        1
    } else if !m.uses(1) {
        0
    } else if ctx.no_backward_pred {
        x
    } else {
        sh.collocated_from_l0_flag as usize
    };
    // SCCIBC (SR10774): a collocated block that referred to its own picture (intra block copy) referred to a long-term one, and its vector counts.
    let cur_lt = *ctx.lists[x].long_term.get(ref_idx)?;
    if cur_lt != m.ref_lt[lc] {
        return None;
    }
    let col_diff = col.poc - m.ref_poc[lc];
    let cur_diff = ctx.poc - ctx.lists[x].poc[ref_idx];
    if cur_lt || col_diff == cur_diff { Some(m.mv[lc]) } else { Some(scale_mv(m.mv[lc], col_diff, cur_diff)) }
}

/// 8.5.3.2.8: the temporal luma motion vector prediction of list `x`, reference index `ref_idx` — the bottom-right
/// collocated block when it lies in the same CTB row and inside the picture, else the centre one, each at the 16x16
/// granularity ((x >> 4) << 4).
fn temporal(ctx: &InterCtx, pic: &Picture, log2_ctb: u32, sh: &SliceHeader, b: &Pb, x: usize, ref_idx: usize) -> Option<[i32; 2]> {
    let col = ctx.col?;
    let (xbr, ybr) = (b.x + b.w, b.y + b.h);
    if (b.y >> log2_ctb) == (ybr >> log2_ctb) && (ybr as usize) < pic.height && (xbr as usize) < pic.width {
        if let Some(mv) = col_mv(ctx, col, sh, (xbr >> 4) << 4, (ybr >> 4) << 4, x, ref_idx) {
            return Some(mv);
        }
    }
    let (xc, yc) = (b.x + (b.w >> 1), b.y + (b.h >> 1));
    col_mv(ctx, col, sh, (xc >> 4) << 4, (yc >> 4) << 4, x, ref_idx)
}

/// 8.5.3.2.2 .. 8.5.3.2.5: the motion of merge candidate `merge_idx` for prediction block `b0`.
pub fn merge_motion(pic: &Picture, geo: &Geometry, ctx: &InterCtx, sh: &SliceHeader, pps: &Pps, b0: &Pb, merge_idx: usize) -> PuMotion {
    let plevel = pps.log2_parallel_merge_level;
    // singleMCLFlag: every prediction unit of an 8x8 coding unit shares the 2Nx2N candidate list.
    let b = if plevel > 2 && b0.ncb == 8 { Pb { x: b0.xc, y: b0.yc, w: b0.ncb, h: b0.ncb, idx: 0, ..*b0 } } else { *b0 };
    let get = |xn: i32, yn: i32| {
        if (b.x >> plevel) == (xn >> plevel) && (b.y >> plevel) == (yn >> plevel) { None } else { neighbour(pic, geo, &b, xn, yn) }
    };
    let second_vert = matches!(b.part, Part::PNx2N | Part::PnLx2N | Part::PnRx2N) && b.idx == 1;
    let second_hor = matches!(b.part, Part::P2NxN | Part::P2NxnU | Part::P2NxnD) && b.idx == 1;
    // 8.5.3.2.3 spatial candidates.
    let a1 = if second_vert { None } else { get(b.x - 1, b.y + b.h - 1) };
    let nb1 = if second_hor { None } else { get(b.x + b.w - 1, b.y - 1) };
    let mut b1 = nb1; // HEVCWPTOSHIBALUMA (SR1082) 8.5.3.2.3: B0 prunes against the B1 NEIGHBOUR (availableB1), not the pruned candidate
    if b1.is_some() && b1 == a1 {
        b1 = None;
    }
    let mut bb0 = get(b.x + b.w, b.y - 1);
    if bb0.is_some() && bb0 == nb1 {
        bb0 = None;
    }
    let mut a0 = get(b.x - 1, b.y + b.h);
    if a0.is_some() && a0 == a1 {
        a0 = None;
    }
    let four = [a0, a1, bb0, b1].iter().filter(|c| c.is_some()).count() == 4;
    let mut b2 = if four { None } else { get(b.x - 1, b.y - 1) };
    if b2.is_some() && (b2 == a1 || b2 == b1) {
        b2 = None;
    }
    let mut list: Vec<PuMotion> = [a1, b1, bb0, a0, b2].iter().flatten().copied().collect();
    let is_b = sh.slice_type == SliceType::B;
    // The temporal candidate (refIdxLXCol 0).
    if sh.temporal_mvp_enabled_flag {
        if ctx.col_lost && merge_idx >= list.len() {
            ctx.over.take(ctx.col);
        }
        let mut c = PuMotion::default();
        for x in 0..if is_b { 2 } else { 1 } {
            if let Some(mv) = temporal(ctx, pic, geo.log2_ctb, sh, &b, x, 0) {
                c.pred |= 1 << x;
                c.ref_idx[x] = 0;
                c.mv[x] = mv;
            }
        }
        if c.pred != 0 {
            ctx.complete(&mut c);
            list.push(c);
        }
    }
    let max = (sh.max_num_merge_cand as usize).max(merge_idx + 1);
    // 8.5.3.2.4 combined bi-predictive candidates.
    let orig = list.len();
    if is_b && orig > 1 && orig < max {
        let mut ci = 0;
        loop {
            let (i0, i1) = COMB_IDX[ci];
            let (l0, l1) = (list[i0], list[i1]);
            if l0.uses(0) && l1.uses(1) && (l0.ref_poc[0] != l1.ref_poc[1] || l0.mv[0] != l1.mv[1]) {
                let mut c = PuMotion { pred: 3, ref_idx: [l0.ref_idx[0], l1.ref_idx[1]], mv: [l0.mv[0], l1.mv[1]], ..Default::default() };
                ctx.complete(&mut c);
                list.push(c);
            }
            ci += 1;
            if ci == orig * (orig - 1) || list.len() == max {
                break;
            }
        }
    }
    // 8.5.3.2.5 zero candidates.
    let nref = if is_b { ctx.lists[0].len().min(ctx.lists[1].len()) } else { ctx.lists[0].len() };
    let mut zero = 0usize;
    while list.len() < max {
        let r = if zero < nref { zero as i8 } else { 0 };
        let mut c = if is_b {
            PuMotion { pred: 3, ref_idx: [r, r], ..Default::default() }
        } else {
            PuMotion { pred: 1, ref_idx: [r, -1], ..Default::default() }
        };
        ctx.complete(&mut c);
        list.push(c);
        zero += 1;
    }
    let mut m = list[merge_idx];
    // 8.5.3.2.2: an 8x4 / 4x8 prediction block is not bi-predicted.
    if m.pred == 3 && b0.w + b0.h == 12 {
        m.pred = 1;
        ctx.complete(&mut m);
    }
    m
}

/// 8.5.3.2.6 / 8.5.3.2.7: mvpListLX (two predictors) of list `x` and reference index `ref_idx` for block `b`.
pub fn amvp(pic: &Picture, geo: &Geometry, ctx: &InterCtx, sh: &SliceHeader, b: &Pb, x: usize, ref_idx: usize) -> [[i32; 2]; 2] {
    let y = 1 - x;
    let target_poc = ctx.lists[x].poc.get(ref_idx).copied().unwrap_or(ctx.poc);
    let target_lt = ctx.lists[x].long_term.get(ref_idx).copied().unwrap_or(false);
    let same = |m: &PuMotion| -> Option<[i32; 2]> {
        if m.uses(x) && m.ref_poc[x] == target_poc {
            Some(m.mv[x])
        } else if m.uses(y) && m.ref_poc[y] == target_poc {
            Some(m.mv[y])
        } else {
            None
        }
    };
    let scaled = |m: &PuMotion| -> Option<[i32; 2]> {
        for l in [x, y] {
            if m.uses(l) && m.ref_lt[l] == target_lt {
                if !target_lt {
                    return Some(scale_mv(m.mv[l], ctx.poc - m.ref_poc[l], ctx.poc - target_poc));
                }
                return Some(m.mv[l]);
            }
        }
        None
    };
    let a0 = neighbour(pic, geo, b, b.x - 1, b.y + b.h);
    let a1 = neighbour(pic, geo, b, b.x - 1, b.y + b.h - 1);
    let is_scaled = a0.is_some() || a1.is_some();
    let mut mva = None;
    for m in [a0, a1].iter().flatten() {
        if mva.is_none() {
            mva = same(m);
        }
    }
    for m in [a0, a1].iter().flatten() {
        if mva.is_none() {
            mva = scaled(m);
        }
    }
    let bs = [
        neighbour(pic, geo, b, b.x + b.w, b.y - 1),
        neighbour(pic, geo, b, b.x + b.w - 1, b.y - 1),
        neighbour(pic, geo, b, b.x - 1, b.y - 1),
    ];
    let mut mvb = None;
    for m in bs.iter().flatten() {
        if mvb.is_none() {
            mvb = same(m);
        }
    }
    if !is_scaled && mvb.is_some() {
        mva = mvb;
    }
    if !is_scaled {
        mvb = None;
        for m in bs.iter().flatten() {
            if mvb.is_none() {
                mvb = scaled(m);
            }
        }
    }
    let col = if mva.is_some() && mvb.is_some() && mva != mvb {
        None
    } else if sh.temporal_mvp_enabled_flag {
        if ctx.col_lost {
            ctx.over.take(ctx.col);
        }
        temporal(ctx, pic, geo.log2_ctb, sh, b, x, ref_idx)
    } else {
        None
    };
    let mut list: Vec<[i32; 2]> = Vec::with_capacity(3);
    if let Some(a) = mva {
        list.push(a);
    }
    if let Some(v) = mvb {
        if mva != Some(v) {
            list.push(v);
        }
    }
    if list.len() < 2 {
        if let Some(c) = col {
            list.push(c);
        }
    }
    while list.len() < 2 {
        list.push([0, 0]);
    }
    [list[0], list[1]]
}

/// 8.5.3.3.3.1: the w x h luma prediction samples (14-bit intermediates, predSamplesLX) of the block at (xp, yp) with
/// motion vector `mv` (quarter samples) from reference plane `r`; reference samples outside the picture are the
/// nearest edge samples.
pub fn luma_mc_ref(r: &Plane, xp: i32, yp: i32, mv: [i32; 2], w: i32, h: i32, bd: u32, out: &mut [i32]) {
    let (xf, yf) = ((mv[0] & 3) as usize, (mv[1] & 3) as usize);
    let (xi, yi) = (xp + (mv[0] >> 2), yp + (mv[1] >> 2));
    let shift1 = bd.min(12) as i32 - 8;
    let shift3 = (14 - bd as i32).max(2);
    let (mx, my) = (r.w as i32 - 1, r.h as i32 - 1);
    let s = |x: i32, y: i32| r.at(x.clamp(0, mx) as usize, y.clamp(0, my) as usize) as i32;
    let (fx, fy) = (&LUMA_FILTER[xf], &LUMA_FILTER[yf]);
    for y in 0..h {
        for x in 0..w {
            let (x0, y0) = (xi + x, yi + y);
            let v = if xf == 0 && yf == 0 {
                s(x0, y0) << shift3
            } else if yf == 0 {
                (0..8).map(|i| fx[i] * s(x0 + i as i32 - 3, y0)).sum::<i32>() >> shift1
            } else if xf == 0 {
                (0..8).map(|i| fy[i] * s(x0, y0 + i as i32 - 3)).sum::<i32>() >> shift1
            } else {
                let mut acc = 0;
                for n in 0..8 {
                    let t = (0..8).map(|i| fx[i] * s(x0 + i as i32 - 3, y0 + n as i32 - 3)).sum::<i32>() >> shift1;
                    acc += fy[n] * t;
                }
                acc >> 6
            };
            out[(y * w + x) as usize] = v;
        }
    }
}

/// 8.5.3.3.3.2: the w x h chroma prediction samples of the chroma block at (xc, yc) (chroma samples) with the chroma
/// motion vector `mv` in eighth chroma samples (mvCLX: = mvLX at 4:2:0; HEVCREXT SR334: the caller scales mvLX by
/// 2 / SubWidthC, 2 / SubHeightC, 8.5.3.2.10).
pub fn chroma_mc_ref(r: &Plane, xc: i32, yc: i32, mv: [i32; 2], w: i32, h: i32, bd: u32, out: &mut [i32]) {
    let (xf, yf) = ((mv[0] & 7) as usize, (mv[1] & 7) as usize);
    let (xi, yi) = (xc + (mv[0] >> 3), yc + (mv[1] >> 3));
    let shift1 = bd.min(12) as i32 - 8;
    let shift3 = (14 - bd as i32).max(2);
    let (mx, my) = (r.w as i32 - 1, r.h as i32 - 1);
    let s = |x: i32, y: i32| r.at(x.clamp(0, mx) as usize, y.clamp(0, my) as usize) as i32;
    let (fx, fy) = (&CHROMA_FILTER[xf], &CHROMA_FILTER[yf]);
    for y in 0..h {
        for x in 0..w {
            let (x0, y0) = (xi + x, yi + y);
            let v = if xf == 0 && yf == 0 {
                s(x0, y0) << shift3
            } else if yf == 0 {
                (0..4).map(|i| fx[i] * s(x0 + i as i32 - 1, y0)).sum::<i32>() >> shift1
            } else if xf == 0 {
                (0..4).map(|i| fy[i] * s(x0, y0 + i as i32 - 1)).sum::<i32>() >> shift1
            } else {
                let mut acc = 0;
                for n in 0..4 {
                    let t = (0..4).map(|i| fx[i] * s(x0 + i as i32 - 1, y0 + n as i32 - 1)).sum::<i32>() >> shift1;
                    acc += fy[n] * t;
                }
                acc >> 6
            };
            out[(y * w + x) as usize] = v;
        }
    }
}

/// The explicit weight, offset and log2WD of list `l`, reference index `ref_idx`, component `c` (7-56, 8.5.3.3.4.3).
/// HEVCREXTTOOLS (SR345): `high` is high_precision_offsets_enabled_flag — WpOffsetBdShift 0 instead of BitDepth - 8 and
/// WpOffsetHalfRangeC 1 << (BitDepthC - 1) instead of 128; shift1 is Max(2, 14 - bitDepth) (the 16-bit profiles).
fn explicit_weight(sh: &SliceHeader, c: usize, l: usize, ref_idx: i8, bd: u32, high: bool) -> (i32, i32, u32) {
    explicit_weight_of(sh.pred_weights.as_ref(), c, l, ref_idx, bd, high)
}

/// 8.5.3.3: predict the samples of prediction block (x, y, w, h) with motion `m` into the current picture's planes
/// (default or explicit weighted sample prediction).
pub fn predict_pu(pic: &mut Picture, ctx: &InterCtx, sh: &SliceHeader, pps: &Pps, bd_y: u32, bd_c: u32, high: bool, x: i32, y: i32, w: i32, h: i32, m: &PuMotion) {
    let weighted = match sh.slice_type {
        SliceType::P => pps.weighted_pred_flag,
        SliceType::B => pps.weighted_bipred_flag,
        SliceType::I => false,
    } && sh.pred_weights.is_some();
    // HEVCREXT (SR334): (SubWidthC, SubHeightC) of the chroma planes.
    let (sub_w, sub_h) = { let (a, b) = pic.chroma.sub(); (a as i32, b as i32) };
    // A grey picture has no chroma planes to predict (SR2080: a valid P picture of one read past them).
    let nc = if pic.chroma == h264_core::ChromaFormat::Mono { 1 } else { 3 };
    for c in 0..nc {
        let (cx, cy, cw, ch) = if c == 0 { (x, y, w, h) } else { (x / sub_w, y / sub_h, w / sub_w, h / sub_h) };
        let bd = if c == 0 { bd_y } else { bd_c };
        let n = (cw * ch) as usize;
        let mut pred: [Option<Vec<i32>>; 2] = [None, None];
        for l in 0..2 {
            if !m.uses(l) {
                continue;
            }
            // HEVCREXTSCC (SR357): the current picture's own (not yet loop-filtered) samples for intra block copy.
            let r = if ctx.is_cur(l, m.ref_idx[l]) { Some(&*pic) } else { ctx.ref_pic(l, m.ref_idx[l]) };
            if let Some(r) = r {
                let mut v = vec![0i32; n];
                if c == 0 {
                    luma_mc(&r.planes[0], cx, cy, m.mv[l], cw, ch, bd, &mut v);
                } else {
                    let mvc = [m.mv[l][0] * 2 / sub_w, m.mv[l][1] * 2 / sub_h];
                    chroma_mc(&r.planes[c], cx, cy, mvc, cw, ch, bd, &mut v);
                }
                pred[l] = Some(v);
            }
        }
        let max = (1i32 << bd) - 1;
        // HEVCREXTTOOLS (SR345): shift1 Max(2, 14 - bitDepth) in `uni_default`, shift2 Max(3, 15 - bitDepth) in `bi_default` (equal up to 12 bits).
        let out: Vec<i32> = match (&pred[0], &pred[1]) {
            (Some(a), Some(b)) => {
                if weighted {
                    let (w0, o0, lwd) = explicit_weight(sh, c, 0, m.ref_idx[0], bd, high);
                    let (w1, o1, _) = explicit_weight(sh, c, 1, m.ref_idx[1], bd, high);
                    a.iter().zip(b.iter()).map(|(&p0, &p1)| bi_explicit(p0, p1, (w0, o0, lwd), (w1, o1, lwd))).collect()
                } else {
                    a.iter().zip(b.iter()).map(|(&p0, &p1)| bi_default(p0, p1, bd)).collect()
                }
            }
            (Some(a), None) | (None, Some(a)) => {
                let l = if pred[0].is_some() { 0 } else { 1 };
                if weighted {
                    let (w0, o0, lwd) = explicit_weight(sh, c, l, m.ref_idx[l], bd, high);
                    a.iter()
                        .map(|&p| uni_explicit(p, (w0, o0, lwd)))
                        .collect()
                } else {
                    a.iter().map(|&p| uni_default(p, bd)).collect()
                }
            }
            (None, None) => continue,
        };
        let plane = &mut pic.planes[c];
        for j in 0..ch {
            for i in 0..cw {
                let (px, py) = ((cx + i) as usize, (cy + j) as usize);
                if px < plane.w && py < plane.h {
                    plane.set(px, py, out[(j * cw + i) as usize].clamp(0, max) as u16);
                }
            }
        }
    }
}

/// HEVCREXTSCC (SR357, SPEC-CHECK): a motion vector predictor in integer samples under use_integer_mv_flag (the
/// quarter-sample vector floored to a multiple of 4).
pub fn int_mv(v: [i32; 2]) -> [i32; 2] {
    [(v[0] >> 2) << 2, (v[1] >> 2) << 2]
}

// ---- HEVCPERF (LEDGER SR687): padded-window separable motion compensation (named tail block) ----

/// 8.5.3.3.3.1: the w x h luma prediction samples (14-bit intermediates, predSamplesLX) of the block at (xp, yp) with
/// motion vector `mv` (quarter samples) from reference plane `r`; reference samples outside the picture are the
/// nearest edge samples. HEVCPERF (SR687): the padded-window separable path, [`mc_block`]; [`luma_mc_ref`] is the
/// per-sample clamped oracle it equals bit for bit.
pub fn luma_mc(r: &Plane, xp: i32, yp: i32, mv: [i32; 2], w: i32, h: i32, bd: u32, out: &mut [i32]) {
    let (xf, yf) = ((mv[0] & 3) as usize, (mv[1] & 3) as usize);
    mc_block::<8>(r, xp + (mv[0] >> 2), yp + (mv[1] >> 2), &LUMA_FILTER[xf], &LUMA_FILTER[yf], xf != 0, yf != 0, w, h, bd, out);
}

/// 8.5.3.3.3.2: the w x h chroma prediction samples of the chroma block at (xc, yc) with the chroma motion vector `mv`
/// in eighth chroma samples (the caller scales mvLX, 8.5.3.2.10). HEVCPERF (SR687): [`mc_block`]; [`chroma_mc_ref`]
/// is the per-sample clamped oracle it equals bit for bit.
pub fn chroma_mc(r: &Plane, xc: i32, yc: i32, mv: [i32; 2], w: i32, h: i32, bd: u32, out: &mut [i32]) {
    let (xf, yf) = ((mv[0] & 7) as usize, (mv[1] & 7) as usize);
    mc_block::<4>(r, xc + (mv[0] >> 3), yc + (mv[1] >> 3), &CHROMA_FILTER[xf], &CHROMA_FILTER[yf], xf != 0, yf != 0, w, h, bd, out);
}

/// The T-tap fractional interpolation of a w x h block whose integer-sample top-left in `r` is (xi, yi): ONE clamped
/// read per sample of the (w + T - 1) x (h + T - 1) window into a local buffer (the nearest-edge rule of 8.5.3.3.3),
/// then clamp-free taps: an integer copy (<< shift3), a 1-D pass (>> shift1), or the separable 2-D form, the
/// horizontal pass over every window row into an i32 intermediate at shift1 then the vertical pass at shift2 = 6
/// (i32 because the parser accepts 16-bit depths, where the intermediate exceeds i16). `hx` / `hy`: the horizontal
/// / vertical fraction is non-zero. The same tap reads, sums and shifts as the `_ref` oracles.
fn mc_block<const T: usize>(r: &Plane, xi: i32, yi: i32, fx: &[i32; T], fy: &[i32; T], hx: bool, hy: bool, w: i32, h: i32, bd: u32, out: &mut [i32]) {
    let shift1 = bd.min(12) as i32 - 8;
    let shift3 = (14 - bd as i32).max(2);
    let o = T / 2 - 1;
    let (w, h) = (w.max(0) as usize, h.max(0) as usize);
    let (pw, ph) = (w + T - 1, h + T - 1);
    let (mx, my) = (r.w as i32 - 1, r.h as i32 - 1);
    let (ox, oy) = (xi - o as i32, yi - o as i32);
    let mut buf = vec![0i32; pw * ph + if hx && hy { w * ph } else { 0 }];
    let (pad, tmp) = buf.split_at_mut(pw * ph);
    for j in 0..ph {
        let row = &r.data[(oy + j as i32).clamp(0, my) as usize * r.w..][..r.w];
        for (i, p) in pad[j * pw..(j + 1) * pw].iter_mut().enumerate() {
            *p = row[(ox + i as i32).clamp(0, mx) as usize] as i32;
        }
    }
    match (hx, hy) {
        (false, false) => {
            for y in 0..h {
                for x in 0..w {
                    out[y * w + x] = pad[(y + o) * pw + x + o] << shift3;
                }
            }
        }
        (true, false) => {
            for y in 0..h {
                for x in 0..w {
                    let s = &pad[(y + o) * pw + x..][..T];
                    out[y * w + x] = (0..T).map(|i| fx[i] * s[i]).sum::<i32>() >> shift1;
                }
            }
        }
        (false, true) => {
            for y in 0..h {
                for x in 0..w {
                    out[y * w + x] = (0..T).map(|i| fy[i] * pad[(y + i) * pw + x + o]).sum::<i32>() >> shift1;
                }
            }
        }
        (true, true) => {
            for j in 0..ph {
                for x in 0..w {
                    let s = &pad[j * pw + x..][..T];
                    tmp[j * w + x] = (0..T).map(|i| fx[i] * s[i]).sum::<i32>() >> shift1;
                }
            }
            for y in 0..h {
                for x in 0..w {
                    out[y * w + x] = (0..T).map(|n| fy[n] * tmp[(y + n) * w + x]).sum::<i32>() >> 6;
                }
            }
        }
    }
}

// ---- HEVCCONCEALBIDIR (LEDGER SR721): the ONE default weighted bi-prediction average (named tail block) ----
/// HEVCCONCEALBIDIR (SR721): 8-262, the default weighted sample prediction of two 14-bit intermediates p0 / p1 at sample
/// depth `bd`: (p0 + p1 + offset2) >> shift2, shift2 = Max(3, 15 - bitDepth) (HEVCREXTTOOLS SR345). `predict_pu`'s
/// bi arm and dpb.rs's bi-directional concealment (`conceal_fetch`) both average through it.
pub(crate) fn bi_default(p0: i32, p1: i32, bd: u32) -> i32 {
    let shift2 = (15 - bd as i32).max(3);
    (p0 + p1 + (1 << (shift2 - 1))) >> shift2
}

// ---- HEVCCONCEALSUBPEL (LEDGER SR733): the ONE default uni-prediction rounding (named tail block) ----
/// HEVCCONCEALSUBPEL (SR733): 8-261, the default weighted sample prediction of one 14-bit intermediate `p` at sample
/// depth `bd`: (p + offset1) >> shift1, shift1 = Max(2, 14 - bitDepth) (HEVCREXTTOOLS SR345). `predict_pu`'s uni arm
/// and dpb.rs's fractional concealment (`conceal_fetch`) both round through it.
pub(crate) fn uni_default(p: i32, bd: u32) -> i32 {
    let shift1 = (14 - bd as i32).max(2);
    (p + (1 << (shift1 - 1))) >> shift1
}

// ---- HEVCCONCEALWEIGHTED (LEDGER SR741): the ONE explicit weight rule and 8.5.3.3.4.3 formulas (named tail block) ----
/// HEVCCONCEALWEIGHTED (SR741): the explicit weight, offset and log2WD of list `l`, reference index `ref_idx`, component
/// `c` (7-56, 8.5.3.3.4.3) from pred_weight_table `pw` (`None`: weight 1, offset 0, log2WD shift1). HEVCREXTTOOLS (SR345):
/// `high` is high_precision_offsets_enabled_flag — WpOffsetBdShift 0 instead of BitDepth - 8 and WpOffsetHalfRangeC
/// 1 << (BitDepthC - 1) instead of 128; shift1 is Max(2, 14 - bitDepth). `explicit_weight` (predict_pu) and dpb.rs's
/// weighted concealment (`conceal_motion`, from the source picture's kept table) both read it.
pub(crate) fn explicit_weight_of(pw: Option<&crate::slice::PredWeights>, c: usize, l: usize, ref_idx: i8, bd: u32, high: bool) -> (i32, i32, u32) {
    let shift1 = (14 - bd as i32).max(2) as u32;
    let off_shift = if high { 0 } else { bd - 8 };
    let Some(pw) = pw else { return (1, 0, shift1) };
    let wl = if l == 0 { &pw.l0 } else { &pw.l1 };
    let r = usize::try_from(ref_idx).unwrap_or(0);
    if c == 0 {
        let d = pw.luma_log2_weight_denom;
        let (w, o) = wl.luma.get(r).copied().unwrap_or((1 << d, 0));
        (w, o << off_shift, d + shift1)
    } else {
        let d = pw.chroma_log2_weight_denom;
        let (w, delta) = wl.chroma.get(r).map(|e| e[c - 1]).unwrap_or((1 << d, 0));
        let half = crate::slice::wp_half_range(bd, high);
        let o = (half + delta - ((half * w) >> d)).clamp(-half, half - 1);
        (w, o << off_shift, d + shift1)
    }
}

/// HEVCCONCEALWEIGHTED (SR741): 8.5.3.3.4.3 uni-prediction, one 14-bit intermediate `p` with (w0, o0, log2WD):
/// ((p * w0 + 2^(log2WD - 1)) >> log2WD) + o0 (log2WD >= 1), else p * w0 + o0; the caller clips. `predict_pu`'s weighted
/// uni arm and dpb.rs's weighted concealment (`conceal_fetch`) both weight through it.
pub(crate) fn uni_explicit(p: i32, (w0, o0, lwd): (i32, i32, u32)) -> i32 {
    if lwd >= 1 { ((p * w0 + (1 << (lwd - 1))) >> lwd) + o0 } else { p * w0 + o0 }
}

/// HEVCCONCEALWEIGHTED (SR741): 8.5.3.3.4.3 bi-prediction, two 14-bit intermediates with (w0, o0, log2WD) and (w1, o1, _):
/// (p0 * w0 + p1 * w1 + ((o0 + o1 + 1) << log2WD)) >> (log2WD + 1); the caller clips. `predict_pu`'s weighted bi arm and
/// dpb.rs's weighted bi-directional concealment (`conceal_fetch`) both weight through it.
pub(crate) fn bi_explicit(p0: i32, p1: i32, (w0, o0, lwd): (i32, i32, u32), (w1, o1, _): (i32, i32, u32)) -> i32 {
    (p0 * w0 + p1 * w1 + ((o0 + o1 + 1) << lwd)) >> (lwd + 1)
}

// ---- HEVCCONCEALWEIGHTEDBIMIXED (LEDGER SR768): one log2WD per component across both lists (named tail block) ----
#[cfg(test)]
mod hevcconcealweightedbimixed_tests {
    use super::explicit_weight_of;
    use crate::slice::{PredWeights, WeightList};
    use alloc::vec;

    /// 7-56 / 8.5.3.3.4.3: log2WD is luma_log2_weight_denom (or ChromaLog2WeightDenom) + shift1 for EITHER list, so
    /// `bi_explicit` reading L0's log2WD (its L1 triple's `_`) is exact even when the two lists' weights and offsets differ.
    #[test]
    fn one_log2wd_per_component_across_both_lists() {
        let pw = PredWeights {
            luma_log2_weight_denom: 6,
            chroma_log2_weight_denom: 4,
            l0: WeightList { luma: vec![(48, 5), (64, 0)], chroma: vec![[(20, 3), (12, -2)], [(16, 0), (16, 0)]] },
            l1: WeightList { luma: vec![(16, -3), (64, 0)], chroma: vec![[(8, -5), (24, 7)], [(16, 0), (16, 0)]] },
        };
        for bd in [8u32, 10] {
            for high in [false, true] {
                for c in 0..3 {
                    for r in 0..2i8 {
                        let (a, b) = (explicit_weight_of(Some(&pw), c, 0, r, bd, high), explicit_weight_of(Some(&pw), c, 1, r, bd, high));
                        let denom = if c == 0 { 6 } else { 4 };
                        assert_eq!(a.2, b.2, "bd {bd} high {high} c {c} ref_idx {r}: one log2WD for both lists");
                        assert_eq!(a.2, denom + (14 - bd).max(2), "bd {bd} high {high} c {c} ref_idx {r}: denom + shift1");
                        if r == 0 {
                            assert_ne!((a.0, a.1), (b.0, b.1), "bd {bd} high {high} c {c}: the table's lists really differ");
                        }
                    }
                }
            }
        }
    }

    /// HEVCCONCEALWEIGHTEDCHROMA (SR776): the chroma arm of `explicit_weight_of` is 7-56 — ChromaOffset = Clip3(-half,
    /// half - 1, half + delta_chroma_offset - ((half * ChromaWeight) >> ChromaLog2WeightDenom)), half = 128 (or
    /// 1 << (BitDepthC - 1) with high_precision), shifted by BitDepthC - 8 (0 with high_precision); log2WD = 7 + shift1.
    /// Hand-computed: Cb (96, delta -12), Cr (160, delta 2) at ref_idx 0; the clip pair (128, +-300) at ref_idx 1.
    #[test]
    fn chroma_offset_rule_7_56() {
        let pw = PredWeights {
            luma_log2_weight_denom: 6,
            chroma_log2_weight_denom: 7,
            l0: WeightList { luma: vec![(64, 0), (64, 0)], chroma: vec![[(96, -12), (160, 2)], [(128, 300), (128, -300)]] },
            l1: WeightList::default(),
        };
        // (bd, high, ref_idx, Cb (w, o, log2WD), Cr (w, o, log2WD))
        let cases = [
            (8u32, false, 0i8, (96, 20, 13u32), (160, -30, 13u32)),
            (8, false, 1, (128, 127, 13), (128, -128, 13)),
            (10, false, 0, (96, 80, 11), (160, -120, 11)),
            (8, true, 0, (96, 20, 13), (160, -30, 13)),
            (10, true, 0, (96, 116, 11), (160, -126, 11)),
        ];
        for (bd, high, r, cb, cr) in cases {
            assert_eq!(explicit_weight_of(Some(&pw), 1, 0, r, bd, high), cb, "Cb bd {bd} high {high} ref_idx {r}");
            assert_eq!(explicit_weight_of(Some(&pw), 2, 0, r, bd, high), cr, "Cr bd {bd} high {high} ref_idx {r}");
        }
    }

    /// HEVCCONCEALBIDIRECTFORWARD (SR778): `uni_explicit_inv` undoes 8-252: a sample L weighted by (w, o, log2WD) to q
    /// (unclipped) comes back within the rounding bound (1 << denom) / (2 |w|) + 1, and identity weights give L exactly.
    #[test]
    fn uni_explicit_inv_undoes_uni_explicit() {
        use super::{uni_explicit, uni_explicit_inv};
        for bd in [8u32, 10] {
            let shift1 = (14 - bd as i32).max(2) as u32;
            let max = (1i32 << bd) - 1;
            let denom = 6u32;
            for (w, o) in [(64i32, 0i32), (48, 5), (16, -3), (100, 0), (127, -20), (-32, 127)] {
                let o = o << (bd - 8);
                let wt = (w, o, denom + shift1);
                let bound = (1 << denom) / (2 * w.abs()) + 1;
                for l in 0..=max {
                    let q = uni_explicit(l << shift1, wt);
                    if q < 0 || q > max {
                        continue;
                    }
                    let back = uni_explicit_inv(q << shift1, wt, bd);
                    if (w, o) == (64, 0) {
                        assert_eq!(back, l, "bd {bd}: identity weights are the copy");
                    }
                    assert!((back - l).abs() <= bound, "bd {bd} (w {w}, o {o}) L {l}: q {q} back {back}, bound {bound}");
                }
            }
        }
    }

    /// HEVCCONCEALFORWARDBIINVERSE (SR784): `bi_explicit_inv` undoes 8-264 over two equal fetches: a sample L weighted by
    /// (w0, o0) and (w1, o1) under one log2WD to q (unclipped) comes back within (1 << denom) / abs(w0 + w1) + 1, identity
    /// weights give L exactly, a negative weight sum inverts, and w0 + w1 == 0 is the copy.
    #[test]
    fn bi_explicit_inv_undoes_bi_explicit() {
        use super::{bi_explicit, bi_explicit_inv};
        for bd in [8u32, 10] {
            let shift1 = (14 - bd as i32).max(2) as u32;
            let max = (1i32 << bd) - 1;
            let denom = 6u32;
            let lwd = denom + shift1;
            for ((w0, o0), (w1, o1)) in [((64i32, 0i32), (64i32, 0i32)), ((48, 5), (16, -3)), ((100, 0), (-20, 7)), ((127, -20), (1, 3)), ((-80, 10), (16, 0))] {
                let (t0, t1) = ((w0, o0 << (bd - 8), lwd), (w1, o1 << (bd - 8), lwd));
                let bound = (1 << denom) / (w0 + w1).abs() + 1;
                for l in 0..=max {
                    let q = bi_explicit(l << shift1, l << shift1, t0, t1);
                    if q < 0 || q > max {
                        continue;
                    }
                    let back = bi_explicit_inv(q << shift1, t0, t1, bd);
                    if (w0, o0, w1, o1) == (64, 0, 64, 0) {
                        assert_eq!(back, l, "bd {bd}: identity weights are the copy");
                    }
                    assert!((back - l).abs() <= bound, "bd {bd} (w0 {w0}, o0 {o0}, w1 {w1}, o1 {o1}) L {l}: q {q} back {back}, bound {bound}");
                }
            }
            for q in 0..=max {
                assert_eq!(bi_explicit_inv(q << shift1, (32, 0, lwd), (-32, 0, lwd), bd), q, "bd {bd}: w0 + w1 == 0 is the copy");
            }
        }
    }
}

// ---- HEVCCONCEALBIDIRECTFORWARD (LEDGER SR778): the inverse of 8-252 for the forward refinement (named tail block) ----
/// HEVCCONCEALBIDIRECTFORWARD (SR778): the inverse of [`uni_explicit`] for dpb.rs's forward refinement (`conceal_fetch`
/// with `inv`): the referencer C coded pred = w0 * L + o0, so the lost picture is L ~ (C - o0) * 2^denom / w0. On the 14-bit
/// intermediate `p` of C (shift1 = Max(2, 14 - bitDepth), denom = log2WD - shift1): p' = ((p - (o0 << shift1)) << denom)
/// / w0 rounded half away from zero, then 8-261's rounding (`uni_default`), clipped to `bd`. Identity weights (1 << denom, 0)
/// give p' = p (the copy); w0 == 0 (C does not depend on L) is the copy.
pub(crate) fn uni_explicit_inv(p: i32, (w0, o0, lwd): (i32, i32, u32), bd: u32) -> i32 {
    let max = (1i32 << bd) - 1;
    if w0 == 0 {
        return uni_default(p, bd).clamp(0, max);
    }
    let shift1 = (14 - bd as i32).max(2) as u32;
    let num = (p as i64 - ((o0 as i64) << shift1)) << lwd.saturating_sub(shift1);
    let (n, d) = if w0 < 0 { (-num, -(w0 as i64)) } else { (num, w0 as i64) };
    let q = if n >= 0 { (n + d / 2) / d } else { -((-n + d / 2) / d) };
    uni_default(q.clamp(-(1 << 24), 1 << 24) as i32, bd).clamp(0, max)
}

// ---- HEVCCONCEALFORWARDBIINVERSE (LEDGER SR784): the equal-vector joint inverse of 8-264 for the forward refinement (named tail block) ----
/// HEVCCONCEALFORWARDBIINVERSE (SR784): the inverse of [`bi_explicit`] over two equal fetches for dpb.rs's forward refinement
/// (`conceal_fetch` with `inv`, both of the referencer C's lists on the lost picture L): C coded pred =
/// floor((t + o0 + o1 + 1) / 2) with t = L * (w0 + w1) / 2^denom, so t lies in [2C - O - 1, 2C - O + 1) (O = o0 + o1) and the
/// centred estimate is L ~ (2C - O) * 2^denom / (w0 + w1). On the 14-bit intermediate `p` of C (shift1 = Max(2, 14 - bitDepth),
/// denom = log2WD - shift1): p' = ((p << (denom + 1)) - ((o0 + o1) << log2WD)) / (w0 + w1) rounded half away from zero, then
/// 8-261's rounding (`uni_default`), clipped to `bd` (the [`uni_explicit_inv`] road). Exact for equal vectors; the caller hands
/// the averaged fetch when they differ (HEVC-CONCEAL-FORWARD-BI-INVERSE-SPLIT owed). Identity weights give the copy;
/// w0 + w1 == 0 is the copy.
pub(crate) fn bi_explicit_inv(p: i32, (w0, o0, lwd): (i32, i32, u32), (w1, o1, _): (i32, i32, u32), bd: u32) -> i32 {
    let max = (1i32 << bd) - 1;
    let w = w0 as i64 + w1 as i64;
    if w == 0 {
        return uni_default(p, bd).clamp(0, max);
    }
    let shift1 = (14 - bd as i32).max(2) as u32;
    let num = ((p as i64) << (lwd.saturating_sub(shift1) + 1)) - ((o0 as i64 + o1 as i64) << lwd);
    let (n, d) = if w < 0 { (-num, -w) } else { (num, w) };
    let q = if n >= 0 { (n + d / 2) / d } else { -((-n + d / 2) / d) };
    uni_default(q.clamp(-(1 << 24), 1 << 24) as i32, bd).clamp(0, max)
}
