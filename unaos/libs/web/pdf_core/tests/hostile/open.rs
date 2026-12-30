// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The one line that differs where a tree has no budgets yet: how the hostile files are opened. (docs/dev/evidence/docsize
//! ran these tests on 48f9cd707 with `Document::parse(b)` here.)

use pdf_core::{Budget, Document, Error};

pub fn open(b: &[u8]) -> Result<Document, Error> {
    Document::parse_within(b, b"", &Budget::PAGE)
}
