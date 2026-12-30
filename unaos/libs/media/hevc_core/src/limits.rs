// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10637): HEVC's own numbers for [`crate::budget`]: its costs, and what a picture holds. The buffers
//! themselves are still taken infallibly, after the whole of a picture was asked for.

use crate::picture::{Picture, PuMotion, SaoParams};
use crate::ps::{Geometry, Sps};
use crate::{ChromaFormat, Frame};

/// The work of one `w` by `h` picture in 4:4:4 with every tool on, of one bit a pixel: what a caller multiplies for a
/// picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    // whole coding tree blocks of 64
    let n = w.div_ceil(64) as u64 * h.div_ceil(64) as u64 * 4096;
    SLICE + 3 * n * (SAMPLE + DEBLOCK + SAO + SHOW + MADE) + n / 8 * IN
}

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A sample of any plane read, predicted (two references of eight taps both ways) and put together.
pub(crate) const SAMPLE: u64 = 30;
/// A sample's share of the deblocking filter, both ways, and of SAO.
pub(crate) const DEBLOCK: u64 = 6;
pub(crate) const SAO: u64 = 5;
/// A sample of a frame that goes out: cropped and narrowed.
pub(crate) const SHOW: u64 = 2;
/// A sample of a picture made, its records with it: a slice that ends at its first block has made one all the same (SR10753).
pub(crate) const MADE: u64 = 2;
/// A sample hashed, when the stream carries a hash.
pub(crate) const HASH: u64 = 20;
/// A slice's header, lists and contexts.
pub(crate) const SLICE: u64 = 20_000;
/// A parameter set: the 48 tables of its scaling lists (22 KB), its reference sets, and the ones it takes the place of (SR10757).
pub(crate) const SET: u64 = 60_000;
/// A byte of a packet, for the lengths before its units, gone through twice.
pub(crate) const PREFIX: u64 = 1;
/// The facts of one slice kept with its picture: its weights, and its lists in the log.
pub(crate) const SLICE_BYTES: u64 = 2048;
/// A byte of the compressed data: as many as 8 symbols, each some twenty steps.
pub(crate) const IN: u64 = 150;

/// The samples of every plane of `n` luma samples.
pub(crate) fn samples(n: u64, c: ChromaFormat) -> u64 {
    let (sw, sh) = c.sub();
    if c == ChromaFormat::Mono { n } else { n + 2 * (n / (sw * sh) as u64) }
}

/// The records of a 4x4 block, with its place in the z-scan and its refine count; of a coding tree block.
const BLOCK: u64 = size_of::<PuMotion>() as u64 + 5 + 4 + 1;
const TREE: u64 = size_of::<SaoParams>() as u64 + 4 + 12;

/// The bytes a stored picture holds.
pub(crate) fn picture(p: &Picture) -> u64 {
    let planes: usize = p.planes.iter().map(|p| p.data.len() * 2).sum();
    planes as u64 + p.motion.len() as u64 * BLOCK + p.sao.len() as u64 * TREE + p.slices.len() as u64 * SLICE_BYTES
}

/// The bytes of the frame a stored picture will go out as ([`Picture::to_frame`]).
pub(crate) fn shown(p: &Picture) -> u64 {
    let n = samples((p.crop.2 * p.crop.3) as u64, p.chroma);
    if p.bit_depth > 8 || p.bit_depth_c > 8 { 3 * n } else { n }
}

/// The bytes of a picture to be made.
pub(crate) fn made(sps: &Sps, geo: &Geometry, c: ChromaFormat) -> u64 {
    samples(sps.width as u64 * sps.height as u64, c) * 2 + (geo.w4 * geo.h4) as u64 * BLOCK + (geo.width_ctbs * geo.height_ctbs) as u64 * TREE
}

/// The bytes of a frame given out.
pub(crate) fn frame(f: &Frame) -> u64 {
    let wide = f.planes16.as_ref().map_or(0, |p| p.iter().map(|p| p.len() * 2).sum::<usize>());
    (f.planes.iter().map(|p| p.len()).sum::<usize>() + wide) as u64
}
