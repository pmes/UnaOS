// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Facet — shared-core: what a TIFF may ask of its reader (LEDGER SR2084). Three limits the caller states, asked before
//! the memory or the work. TO BE SWAPPED for the house meter (the bench's, one crate) once its sha is given.

/// What one picture may use. There is no default: who opens it states its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The picture's pixels.
    pub max_pixels: u64,
    /// The bytes held at once beside the file ([`crate::tiff::holds`]).
    pub max_bytes: u64,
    /// The bytes gone over: every strip's or tile's as stored, and as undone.
    pub max_work: u64,
}

impl Budget {
    /// A desktop's room: every picture of pixel_core's own limit (67,108,864 pixels). Of eight 16-bit samples, the most that is read, in one
    /// uncompressed strip, that holds 2.4 GB and goes over 2.1: only padding and shared strips reach these. (A 600 dpi scan of an A3
    /// page in 16-bit colour, the largest a person has, is 70 million pixels and past the first already; one of A4 holds 0.6 GB.)
    pub const fn for_host() -> Budget {
        Budget { max_pixels: pixel_core::MAX_PIXELS, max_bytes: 4 << 30, max_work: 1 << 32 }
    }
}
