// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! THUMB-EXIF-SMALL (LEDGER SR1609): where a photo's own small picture lies.

use super::be16;

/// THUMB-EXIF-SMALL (SR1609): the small JPEG a camera writes inside its photo's EXIF block (IFD1, tags 513 / 514).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedded {
    /// Where it lies in the file's bytes.
    pub at: usize,
    pub len: usize,
    /// The PHOTO's orientation (IFD0): the small one is stored as the photo is.
    pub orientation: u8,
}

/// The embedded picture `head` (a JPEG's first bytes) names, if its EXIF block is whole in `head` and it lies inside
/// it. raw_core reads the block (the ONE TIFF reader); nothing here is decoded.
pub fn embedded(head: &[u8]) -> Option<Embedded> {
    let mut i = 2usize;
    while head.starts_with(&[0xFF, 0xD8]) && *head.get(i)? == 0xFF {
        let m = *head.get(i + 1)?;
        let len = be16(head, i + 2).ok()?;
        // The EXIF block stands among the first segments, before any table or scan.
        if !matches!(m, 0xE0..=0xEF | 0xFE) || len < 2 {
            return None;
        }
        let seg = head.get(i + 4..i + 2 + len)?;
        if let (0xE1, Some(tiff)) = (m, seg.strip_prefix(b"Exif\0\0")) {
            let info = raw_core::parse(tiff).ok()?;
            let (o, l) = info.preview_in(tiff.len() as u64)?;
            let at = i + 4 + 6 + o as usize;
            return Some(Embedded { at, len: l as usize, orientation: info.orientation }).filter(|_| head[at..].starts_with(&[0xFF, 0xD8, 0xFF]));
        }
        i += 2 + len;
    }
    None
}
