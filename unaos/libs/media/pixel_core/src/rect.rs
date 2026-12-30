// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10623): the part of a canvas under a frame, kept while the frame is up. `(x, y, w, h)` is inside it.

use alloc::vec::Vec;

use crate::{Budget, Error};

type Rect = (usize, usize, usize, usize);

/// The rectangle's pixels.
pub(crate) fn copy(canvas: &[u8], cw: usize, (x, y, w, h): Rect, budget: &Budget) -> Result<Vec<u8>, Error> {
    let mut o = budget.empty(w * h * 4)?;
    for r in y..y + h {
        o.extend_from_slice(&canvas[(r * cw + x) * 4..(r * cw + x + w) * 4]);
    }
    Ok(o)
}

/// Put back.
pub(crate) fn put(canvas: &mut [u8], cw: usize, (x, y, w, h): Rect, s: &[u8]) {
    if w == 0 {
        return;
    }
    for (r, line) in (y..y + h).zip(s.chunks_exact(w * 4)) {
        canvas[(r * cw + x) * 4..(r * cw + x + w) * 4].copy_from_slice(line);
    }
}
