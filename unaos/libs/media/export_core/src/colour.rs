// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the export file's ONE colour (moved from the kernel export's H264ENCPLANES rule, rmbp-ledger B973,
//! `video/export.rs` `file_colour` / `with_pair` at a764e87ca). The file's colour is fixed at its first frame: that
//! frame's resolved source colour when it came as planes (the Player's `yuv_core::pick` at its size), else BT.601
//! limited (the RGBA path's samples). Every later frame enters in the file's colour: planes whose (Kr / Kb, range) match
//! go straight to the encoder's planar entry, anything else through `push_rgba_in` at the file's matrix and range.

use demux_core::colour::Colour;

/// The RGBA path's colour: BT.601 limited, primaries / transfer unspecified (the kernel export's `RGBA_COLOUR`).
pub const RGBA: (Colour, (i64, i64), bool) = (Colour { primaries: 2, transfer: 2, matrix: 6, full_range: Some(false), mastering: None, light: None }, yuv_core::KR_KB_601, false);

/// A planes frame's colour as the Player converts it (`yuv_core::pick` at its size): the code points the `colr` states,
/// its Kr / Kb x 10000 and full range. None for a non-Kr pick (identity, YCgCo): that frame takes the RGBA path.
pub fn of_planes(c: Option<Colour>, w: u32, h: u32) -> Option<(Colour, (i64, i64), bool)> {
    let (m, full) = yuv_core::pick(c.map(|c| c.matrix), c.and_then(|c| c.full_range), w, h);
    let yuv_core::Matrix::Kr(k) = m else { return None };
    let code = match c.map(|c| c.matrix) {
        Some(mc) if yuv_core::kr_kb(mc).is_some() => mc,
        _ if k == yuv_core::KR_KB_709 => 1,
        _ => 6,
    };
    let base = c.unwrap_or(Colour { primaries: 2, transfer: 2, matrix: 2, full_range: None, mastering: None, light: None });
    Some((Colour { matrix: code, full_range: Some(full), ..base }, k, full))
}

/// EXPORTCOLOURPRIM (rmbp-ledger B979): the file colour's primaries / transfer are the reels' one pair.
pub fn with_pair((primaries, transfer): (u8, u8), (c, k, full): (Colour, (i64, i64), bool)) -> (Colour, (i64, i64), bool) {
    (Colour { primaries, transfer, ..c }, k, full)
}
