// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The picture under decoding: three 16-bit sample planes (4:2:0, and 4:2:2 / 4:4:4 since HEVCREXT SR334; HEVCMAIN10 SR311: every bit depth alike) and the facts the parser, intra prediction, the deblocking
//! filter and SAO read back — per 4x4 luma block (coding quadtree depth, IntraPredModeY, QpY, pcm / transquant bypass,
//! transform / coding block edges) and per CTB (its slice, its SAO parameters) — with the z-scan availability
//! process of 6.4.1, and the conformance-window crop into h264_core's [`Frame`]. HEVCINTER (SR216): the per-4x4 motion
//! field ([`PuMotion`]) that merge / AMVP, the temporal predictor of later pictures and the deblocking filter read.

use alloc::vec;
use alloc::vec::Vec;

use crate::ps::Geometry;
use crate::Frame;
use h264_core::ChromaFormat;

/// One sample plane, row-major, no padding.
#[derive(Clone, Debug, Default)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u16>,
}

impl Plane {
    pub fn new(w: usize, h: usize, fill: u16) -> Plane {
        Plane { w, h, data: vec![fill; w * h] }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> u16 {
        self.data[y * self.w + x]
    }
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, v: u16) {
        self.data[y * self.w + x] = v;
    }
}

/// What the loop filters need of a slice (the one whose header covers a CTB).
#[derive(Clone, Copy, Debug, Default)]
pub struct SliceInfo {
    /// SliceAddrRs: the address of the slice's first CTB (its independent segment).
    pub addr_rs: u32,
    pub deblocking_disabled: bool,
    pub beta_offset_div2: i32,
    pub tc_offset_div2: i32,
    pub loop_filter_across_slices: bool,
    pub sao_luma: bool,
    pub sao_chroma: bool,
}

/// SAO parameters of one CTB (7.4.9.3): per component SaoTypeIdx (0 off, 1 band, 2 edge), SaoOffsetVal[0..5],
/// sao_band_position and SaoEoClass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaoParams {
    pub type_idx: [u8; 3],
    pub offset_val: [[i16; 5]; 3],
    pub band_position: [u8; 3],
    pub eo_class: [u8; 3],
}

pub const F_PCM: u8 = 1;
pub const F_BYPASS: u8 = 2;
/// A transform or coding block edge lies on the left / top of this 4x4 block.
pub const F_EDGE_V: u8 = 4;
pub const F_EDGE_H: u8 = 8;
/// The block lies in a luma transform block with non-zero coefficients (cbf_luma; 8.7.2.4 bS 1).
pub const F_CBF: u8 = 16;
/// A prediction block edge (not a transform edge) lies on the left / top of this 4x4 block.
pub const F_PU_EDGE_V: u8 = 32;
pub const F_PU_EDGE_H: u8 = 64;
/// cu_skip_flag of the block's coding unit (9.3.4.2.2 ctxInc of the next cu_skip_flag).
pub const F_SKIP: u8 = 128;
/// The block has been parsed (its CU's facts are filled).
pub const NO_SLICE: u32 = u32::MAX;

/// The motion of one 4x4 luma block (8.5.3.2): predFlagL0 (bit 0) / predFlagL1 (bit 1), refIdxLX, mvLX in quarter
/// luma samples, and the PicOrderCntVal / long-term marking of each list's reference picture as the block's slice saw
/// them (the temporal predictor of a later picture and the deblocking filter compare pictures by them). `pred` 0 is an
/// intra block (or one not yet decoded); an unused list keeps ref_idx -1, mv 0, ref_poc 0, ref_lt false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PuMotion {
    pub pred: u8,
    pub ref_idx: [i8; 2],
    pub mv: [[i32; 2]; 2],
    pub ref_poc: [i32; 2],
    pub ref_lt: [bool; 2],
}

impl Default for PuMotion {
    fn default() -> Self {
        PuMotion { pred: 0, ref_idx: [-1, -1], mv: [[0; 2]; 2], ref_poc: [0; 2], ref_lt: [false; 2] }
    }
}

impl PuMotion {
    /// predFlagLX.
    #[inline]
    pub fn uses(&self, x: usize) -> bool {
        self.pred & (1 << x) != 0
    }
}

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub planes: [Plane; 3],
    pub w4: usize,
    pub h4: usize,
    pub ctdepth: Vec<u8>,
    pub intra_mode: Vec<u8>,
    pub qp: Vec<i8>,
    pub flags: Vec<u8>,
    /// Index into `slices` per raster CTB address; NO_SLICE until the CTB is decoded.
    pub ctb_slice: Vec<u32>,
    pub sao: Vec<SaoParams>,
    pub slices: Vec<SliceInfo>,
    /// The motion of every 4x4 block (HEVCINTER).
    pub motion: Vec<PuMotion>,
    /// HEVCREXTSCC (SR357): the block lies in a palette coding unit (8.7.2.5.7: not deblocked).
    pub palette: Vec<bool>,
    pub poc: i32,
    pub tag: i64,
    pub full_range: bool,
    /// The conformance window in luma samples: (x0, y0, w, h).
    pub crop: (usize, usize, usize, usize),
    pub output: bool,
    /// BitDepthY: to_frame narrows the luma plane by it (HEVCMAIN10 SR311).
    pub bit_depth: u32,
    /// HEVCREXT (SR334): the chroma format (the Cb / Cr planes are width / SubWidthC x height / SubHeightC).
    pub chroma: ChromaFormat,
    /// HEVCREXT (SR334): BitDepthC (to_frame narrows the chroma planes by it; the hash SEI reads it).
    pub bit_depth_c: u32,
    /// HEVCCONCEALWEIGHTED (SR741): each independent segment's pred_weight_table (None when it carries none) and high_precision_offsets_enabled_flag, one entry per `slices` entry (dpb.rs `keep_weights`; HEVCCONCEALWEIGHTEDSLICES SR1067), read per block by [`Picture::slice_weights`] when this picture is a concealment source.
    pub weights: Vec<Option<(crate::slice::PredWeights, bool)>>,
}

impl Picture {
    pub fn new(width: usize, height: usize, geo: &Geometry) -> Picture {
        Picture::with_chroma(width, height, geo, ChromaFormat::Yuv420)
    }

    /// HEVCREXT (SR334): a picture whose chroma planes follow `chroma` (Table 6-1); HEVCREXTTOOLS (SR345): monochrome's
    /// Cb / Cr planes are 0 x 0.
    pub fn with_chroma(width: usize, height: usize, geo: &Geometry, chroma: ChromaFormat) -> Picture {
        let (sw, sh) = chroma.sub();
        let (cw, ch) = if chroma == ChromaFormat::Mono { (0, 0) } else { (width / sw, height / sh) };
        let n4 = geo.w4 * geo.h4;
        let nctb = (geo.width_ctbs * geo.height_ctbs) as usize;
        Picture {
            width,
            height,
            planes: [Plane::new(width, height, 0), Plane::new(cw, ch, 0), Plane::new(cw, ch, 0)],
            w4: geo.w4,
            h4: geo.h4,
            ctdepth: vec![0; n4],
            intra_mode: vec![1; n4],
            qp: vec![0; n4],
            flags: vec![0; n4],
            ctb_slice: vec![NO_SLICE; nctb],
            sao: vec![SaoParams::default(); nctb],
            slices: Vec::new(),
            motion: vec![PuMotion::default(); n4],
            palette: vec![false; n4],
            poc: 0,
            tag: 0,
            full_range: false,
            crop: (0, 0, width, height),
            output: true,
            bit_depth: 8,
            chroma,
            bit_depth_c: 8,
            weights: Vec::new(),
        }
    }

    /// HEVC-BUDGET (SR2080): the bytes a picture of this geometry holds, before it is made: what [`Picture::with_chroma`] asks for.
    pub(crate) fn bytes_of(width: usize, height: usize, w4h4: u64, nctb: u64, chroma: ChromaFormat) -> u64 {
        let fact = size_of::<PuMotion>() as u64 + 5; // the motion, and the five one-byte facts of a 4x4 block
        2 * crate::budget::samples(width, height, chroma) + w4h4 * fact + nctb * (4 + size_of::<SaoParams>() as u64)
    }

    /// The bytes this picture holds, and the frame it will be shown as when it `waits`.
    pub(crate) fn bytes(&self, waits: bool) -> u64 {
        Picture::bytes_of(self.width, self.height, (self.w4 * self.h4) as u64, self.ctb_slice.len() as u64, self.chroma)
            + self.slices.len() as u64 * crate::budget::SLICE_BYTES
            + if waits { crate::budget::frame_bytes(self.width, self.height, self.chroma) } else { 0 }
    }

    /// The two pictures' samples can stand for one another: the size, the format and the depths are the same.
    pub(crate) fn same_shape(&self, o: &Picture) -> bool {
        (self.width, self.height, self.chroma, self.bit_depth, self.bit_depth_c) == (o.width, o.height, o.chroma, o.bit_depth, o.bit_depth_c)
    }

    #[inline]
    pub fn idx4(&self, x: usize, y: usize) -> usize {
        (y >> 2) * self.w4 + (x >> 2)
    }

    /// Fill a luma rectangle's 4x4 facts with `f`.
    pub fn fill4(&mut self, x0: usize, y0: usize, w: usize, h: usize, mut f: impl FnMut(&mut Picture, usize)) {
        for y in (y0..y0 + h).step_by(4) {
            for x in (x0..x0 + w).step_by(4) {
                let i = self.idx4(x, y);
                f(self, i);
            }
        }
    }

    /// The slice of the CTB holding luma sample (x, y).
    pub fn slice_at(&self, geo: &Geometry, x: usize, y: usize) -> Option<&SliceInfo> {
        let s = self.ctb_slice[geo.ctb_rs(x as u32, y as u32) as usize];
        if s == NO_SLICE { None } else { self.slices.get(s as usize) }
    }

    /// 6.4.1 z-scan order availability of the luma location (xn, yn) for the current location (xc, yc): inside the
    /// picture, not after the current block in z-scan order, decoded, in the same slice and the same tile.
    pub fn available(&self, geo: &Geometry, xc: i32, yc: i32, xn: i32, yn: i32) -> bool {
        if xn < 0 || yn < 0 || xn as usize >= self.width || yn as usize >= self.height {
            return false;
        }
        let (xn, yn, xc, yc) = (xn as usize, yn as usize, xc as usize, yc as usize);
        if geo.zs[(yn >> 2) * geo.w4 + (xn >> 2)] > geo.zs[(yc >> 2) * geo.w4 + (xc >> 2)] {
            return false;
        }
        let cn = geo.ctb_rs(xn as u32, yn as u32);
        let cc = geo.ctb_rs(xc as u32, yc as u32);
        let (sn, sc) = (self.ctb_slice[cn as usize], self.ctb_slice[cc as usize]);
        if sn == NO_SLICE || sc == NO_SLICE {
            return false;
        }
        if self.slices[sn as usize].addr_rs != self.slices[sc as usize].addr_rs {
            return false;
        }
        geo.tile_of_rs(cn) == geo.tile_of_rs(cc)
    }

    /// The cropped picture as h264_core's frame type (7.4.3.2.1 conformance window). HEVCMAIN10 (SR311): above
    /// 8 bits `planes16` carries the samples as decoded and `planes` holds them narrowed `>> (bit_depth - 8)`; at 8 bits
    /// the narrow is a shift of 0 and `planes16` is None. HEVCREXT (SR334): the chroma planes are cropped by
    /// (SubWidthC, SubHeightC) and narrowed by BitDepthC; `planes16` is Some when either depth is above 8 and holds each
    /// plane at its own depth (`Frame.bit_depth` is BitDepthY); `Frame.chroma` names the format.
    pub fn to_frame(&self) -> Frame {
        let (x0, y0, w, h) = self.crop;
        let (sw, sh) = self.chroma.sub();
        // HEVCREXTTOOLS (SR345): a monochrome frame carries empty Cb / Cr planes (the consumer's grey fill is gneiss_pal's).
        let (cw, ch) = if self.chroma == ChromaFormat::Mono { (0, 0) } else { (w / sw, h / sh) };
        let crop = |pl: &Plane, x0: usize, y0: usize, w: usize, h: usize| {
            let mut v = Vec::with_capacity(w * h);
            for r in 0..h {
                let o = (y0 + r) * pl.w + x0;
                v.extend_from_slice(&pl.data[o..o + w]);
            }
            v
        };
        let planes16 = [
            crop(&self.planes[0], x0, y0, w, h),
            crop(&self.planes[1], x0 / sw, y0 / sh, cw, ch),
            crop(&self.planes[2], x0 / sw, y0 / sh, cw, ch),
        ];
        let (shift, shift_c) = (self.bit_depth - 8, self.bit_depth_c - 8);
        let narrow = |p: &Vec<u16>, shift: u32| p.iter().map(|&v| (v >> shift) as u8).collect::<Vec<u8>>();
        Frame {
            width: w as u32,
            height: h as u32,
            planes: [narrow(&planes16[0], shift), narrow(&planes16[1], shift_c), narrow(&planes16[2], shift_c)],
            poc: self.poc,
            tag: self.tag,
            full_range: self.full_range,
            bit_depth: self.bit_depth as u8,
            planes16: if self.bit_depth > 8 || self.bit_depth_c > 8 { Some(planes16) } else { None },
            chroma: self.chroma,
            bit_depth_c: self.bit_depth_c as u8,
        }
    }
}

// ---- HEVCINTERCIP (LEDGER SR688): CuPredMode from the motion field (named tail block) ----
impl Picture {
    /// CuPredMode[x][y] == MODE_INTRA of the 4x4 block holding luma sample (x, y): an inter prediction unit (intra
    /// block copy included) writes `motion` with predFlagL0 / L1 set; intra, pcm and palette coding units keep `pred` 0.
    pub fn is_intra_at(&self, x: usize, y: usize) -> bool {
        self.motion[self.idx4(x, y)].pred == 0
    }
}

// ---- HEVCCONCEALWEIGHTEDSLICES (LEDGER SR1067): the kept pred_weight_table of the slice that coded a block (named tail block) ----
impl Picture {
    /// HEVCCONCEALWEIGHTEDSLICES (SR1067): the kept table (`weights`, one entry per `slices` entry) of the slice whose CTB holds
    /// luma sample (x, y), through the CTB slice map `ctb_slice` (no Geometry: the CTB side in 4x4 units is the k in {4, 8, 16}
    /// with (w4 / k) x (h4 / k) == ctb_slice.len(), since w4 / h4 cover whole CTBs (ps.rs `Geometry`); w4 h4 / k^2 strictly
    /// decreases in k, so a match is unique). None, never a panic, when no k matches, the CTB is undecoded (a generated
    /// picture), or its slice carried no pred_weight_table. HEVC-PICTURE-LOG2CTB owed.
    pub fn slice_weights(&self, x: usize, y: usize) -> Option<&(crate::slice::PredWeights, bool)> {
        let n = self.ctb_slice.len();
        let k = [4usize, 8, 16].into_iter().find(|&k| self.w4 % k == 0 && self.h4 % k == 0 && (self.w4 / k) * (self.h4 / k) == n)?;
        let s = *self.ctb_slice.get((y >> 2) / k * (self.w4 / k) + (x >> 2) / k)?;
        if s == NO_SLICE {
            return None;
        }
        self.weights.get(s as usize)?.as_ref()
    }
}
