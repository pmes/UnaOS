// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The one line that differs where a tree has no budgets yet: how the hostile files are opened. (docs/dev/evidence/docsize
//! ran these tests on 48f9cd707 with `Document::parse(b)` here.)

use pdf_core::{Budget, Document, Error};

/// AETHER.ELF's room (`user-aether/src/pdf.rs`): 32 MiB for a document, no block over 8, half of a 256 KiB stack.
pub const ROOM: Budget = Budget::of_room(32 << 20, 8 << 20, 128 << 10);

pub fn open(b: &[u8]) -> Result<Document, Error> {
    Document::parse_within(b, b"", &ROOM)
}
