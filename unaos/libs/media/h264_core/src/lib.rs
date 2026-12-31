// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! H264CORE (LEDGER SR133): an H.264 / AVC decoder written from ITU-T Rec. H.264 ("Advanced video
//! coding for generic audiovisual services"; the decoding process is unchanged from the 05/2003
//! edition through the v14 editions for the profiles decoded here), `no_std` + `alloc`, no
//! dependencies.
//!
//! CHARTER: Stria (A/V) — seam `shared-core` (a `no_std` lib both rings link, beside vp8_core,
//! vp9_core and av1_core).
//!
//! | module            | Recommendation                                                       |
//! |-------------------|----------------------------------------------------------------------|
//! | [`bits`]          | 7.2 RBSP functions, 9.1 Exp-Golomb ue / se / te                      |
//! | [`nal`]           | 7.3.1 NAL unit, emulation prevention, Annex B byte stream, avcC      |
//! | [`cabac`]         | 9.3 CABAC: context init, arithmetic decoding engine, residual blocks |
//! | [`cavlc`]         | 9.2 CAVLC residual blocks                                            |
//! | [`ps`]            | 7.3.2 SPS / PPS (+ VUI E.1), scaling lists, 7.3.3 slice header       |
//! | [`picture`]       | decoded frames, motion field, per-macroblock neighbour facts         |
//! | [`mb`]            | 7.3.5 macroblock layer, 9.3.3.1 CABAC contexts, 9.2.1 nC             |
//! | [`transform`]     | 8.5 scaling, 4x4 / 8x8 inverse transforms, luma / chroma DC          |
//! | [`intra`]         | 8.3 Intra_4x4, Intra_8x8 (+ reference filtering), Intra_16x16, chroma |
//! | [`inter`]         | 8.4 MV prediction, P_Skip, B direct, interpolation, weighting        |
//! | [`dpb`]           | 8.2.1 POC, 8.2.4 reference lists, 8.2.5 marking, C.4 output order    |
//! | [`deblock`]       | 8.7 deblocking filter                                                |
//! | [`decoder`]       | 7.4.1.2 access units, slice data 7.3.4, reconstruction, the API      |
//! | [`tables`]        | generated constant tables (tools/gen_tables.py)                      |
//!
//! Decoded: Baseline, Main, Extended-without-partitions and High profile streams at 8-bit 4:2:0 —
//! I, P and B slices; CAVLC and CABAC; Intra_4x4 / Intra_8x8 / Intra_16x16 / I_PCM; all P and B
//! partitionings with quarter-sample motion, multiple reference frames, P_Skip, B_Skip and both
//! direct modes; explicit and implicit weighted prediction; the 4x4 and 8x8 transforms with
//! scaling matrices; the deblocking filter; POC types 0, 1 and 2; reference list modification,
//! sliding-window and adaptive marking (MMCO 1-6), frame_num gaps; output in POC order through the
//! DPB; frame cropping; arbitrary slice order and redundant slices (skipped); Annex B byte streams
//! and avcC / length-prefixed samples.
//!
//! Refused by name ([`Error::Unsupported`]): field pictures and MBAFF (interlace), FMO (slice
//! groups), data partitioning and SP/SI slices (Extended profile), 4:0:0, 4:2:2 and 4:4:4 chroma,
//! bit depths above 8, the lossless transform bypass, and a picture past the caller's [`Budget`] (CODECSIZE, LEDGER
//! SR10631: nothing a stream states sizes a buffer before it is held to a level and to that). Not attempted: error concealment of
//! missing slices (such a picture is lost, SR10966) and the SVC / MVC extensions (their NAL
//! unit types are ignored, the base layer decodes).

#![no_std]
#![forbid(unsafe_code)]
// The decoder indexes arrays the way the Recommendation's equations do; iterator rewrites would
// hide that.
#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

extern crate alloc;

use alloc::vec::Vec;

#[cfg(feature = "std")]
extern crate std;

pub mod bits;
pub use budget_core as budget;
pub mod cabac;
pub mod cavlc;
pub mod deblock;
pub mod decoder;
pub mod dpb;
pub mod inter;
pub mod intra;
pub mod limits;
pub mod mb;
pub mod nal;
pub mod picture;
pub mod ps;
pub mod tables;
pub mod transform;

/// Every way a decode can fail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Ran out of bytes.
    Truncated,
    /// The bitstream violates the Recommendation.
    Invalid(&'static str),
    /// A valid stream this decoder refuses by name (interlace, FMO, 4:2:2 / 4:4:4, high bit
    /// depth, Extended-profile data partitioning and SP/SI slices).
    Unsupported(&'static str),
    /// CODECSIZE (SR10631): perhaps a good stream, but past the caller's [`Budget`], out of memory, or stopped.
    Refused(Refused),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Truncated => f.write_str("h264: truncated"),
            Error::Invalid(s) => write!(f, "h264: invalid ({s})"),
            Error::Unsupported(s) => write!(f, "h264: unsupported ({s})"),
            Error::Refused(r) => write!(f, "h264: {}", r.words()),
        }
    }
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Error {
        Error::Refused(r)
    }
}

impl Error {
    /// Whether the picture was refused for what it would take, not for what it says, and by which limit.
    pub fn refusal(&self) -> Option<Refused> {
        match self {
            Error::Refused(r) => Some(*r),
            _ => None,
        }
    }

    /// The picture was refused by the caller's [`Budget`].
    pub fn over_budget(&self) -> bool {
        self.refusal().is_some_and(|r| r != Refused::Memory)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;

pub use budget_core::{Budget, Refused};
pub use limits::picture_work;
pub use decoder::{Decoder, LOST_RUN};

/// A decoded frame in output order, cropped (7.4.2.1.1): 8-bit Y, Cb, Cr planes (4:2:0 for h264_core; hevc_core: `chroma`), each
/// row-major without padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub planes: [Vec<u8>; 3],
    /// PicOrderCnt of the frame.
    pub poc: i32,
    /// The caller's tag of the access unit the frame was decoded from ([`Decoder::set_tag`]).
    pub tag: i64,
    /// VUI video_full_range_flag.
    pub full_range: bool,
    /// HEVCMAIN10 (SR311): the bit depth of the decoded samples (8 for every h264_core frame).
    pub bit_depth: u8,
    /// HEVCMAIN10 (SR311): above 8 bits, the samples as decoded (`planes` then holds them narrowed `>> (bit_depth - 8)`).
    pub planes16: Option<[Vec<u16>; 3]>,
    /// HEVCREXT (SR334): the sampling of the Cb / Cr planes (always 4:2:0 from h264_core).
    pub chroma: ChromaFormat,
    /// COLOURONE422 (SR359): the bit depth of the Cb / Cr samples (HEVC BitDepthC; `bit_depth` is the luma's; 8 from h264_core).
    pub bit_depth_c: u8,
}

impl Frame {
    /// The cropped planes of a decoded picture, when `meter` and the heap have the room.
    pub fn from_picture(p: &picture::Picture, meter: &budget::Meter) -> Result<Frame> {
        let (x0, y0, w, h) = p.crop;
        let crop = |pl: &picture::Plane, x0: usize, y0: usize, w: usize, h: usize| {
            let mut v = meter.room(w * h)?;
            for r in 0..h {
                let o = (y0 + r) * pl.w + x0;
                v.extend_from_slice(&pl.data[o..o + w]); // bounded: in the room made above
            }
            Ok::<_, Error>(v)
        };
        let (x0, y0, w, h) = (x0 as usize, y0 as usize, w as usize, h as usize);
        Ok(Frame {
            width: w as u32,
            height: h as u32,
            planes: [
                crop(&p.planes[0], x0, y0, w, h)?,
                crop(&p.planes[1], x0 / 2, y0 / 2, w / 2, h / 2)?,
                crop(&p.planes[2], x0 / 2, y0 / 2, w / 2, h / 2)?,
            ],
            poc: p.poc,
            tag: p.tag,
            full_range: p.full_range, bit_depth: 8, planes16: None, chroma: ChromaFormat::Yuv420, bit_depth_c: 8,
        })
    }

    /// Width and height of plane `p`.
    pub fn plane_size(&self, p: usize) -> (usize, usize) {
        if p == 0 { (self.width as usize, self.height as usize) } else { (self.width as usize / 2, self.height as usize / 2) }
    }

    /// The planar I420 bytes (Y, then Cb, then Cr) — the layout of the reference decoder's output
    /// YUV file.
    pub fn i420(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.planes.iter().map(|p| p.len()).sum()); // bounded: the picture held already; for hosts and tests
        for p in &self.planes {
            v.extend_from_slice(p); // bounded: in the room made above
        }
        v
    }
}

/// HEVCREXT (SR334): the sampling of a [`Frame`]'s Cb / Cr planes against its luma plane (H.265 Table 6-1). HEVCREXTTOOLS
/// (SR345): `Mono` (chroma_format_idc 0) has no Cb / Cr samples; its Frame carries empty chroma planes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChromaFormat {
    #[default]
    Yuv420,
    Yuv422,
    Yuv444,
    Mono,
}

impl ChromaFormat {
    /// (SubWidthC, SubHeightC).
    pub const fn sub(self) -> (usize, usize) {
        match self {
            ChromaFormat::Yuv420 => (2, 2),
            ChromaFormat::Yuv422 => (2, 1),
            ChromaFormat::Yuv444 | ChromaFormat::Mono => (1, 1),
        }
    }
}
