// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The one line that differs where a tree has no budgets yet: how the hostile files are opened. (docs/dev/evidence/docsize
//! ran these tests on 48f9cd707 with `Document::parse(b)` here.)

use pdf_core::{Budget, Document, Error};

/// AETHER.ELF's room (`user-aether/src/pdf.rs`), as it is there and not at the most: half of what is left of its 64 MiB window
/// beside 4 kept and 12 for the program (4.4), its faces and its page (4.3 at the start); no block over 8 MiB, half of a 256 KiB stack.
pub const ROOM: Budget = Budget::of_room(24 << 20, 8 << 20, 128 << 10);

pub fn open(b: &[u8]) -> Result<Document, Error> {
    Document::parse_within(b, b"", &ROOM)
}
