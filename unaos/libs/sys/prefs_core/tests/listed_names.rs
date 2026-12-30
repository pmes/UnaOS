// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Principia — shared-core
//!
//! LEDGER SR10714: a FAT settings folder lists `general` as `GENERAL`, and it is the same domain.

use prefs_core::files::listed;

#[test]
fn a_fat_listing_names_the_same_domains() {
    let fat = ["GENERAL", "DISPLAY.NEW", "DISPLAY", "Mixed", "a.b"];
    assert_eq!(listed(fat.into_iter(), |_| true), ["general", "display", "Mixed"]);
    // A volume that tells the two apart keeps both.
    let unafs = ["general", "GENERAL", "ABC"];
    assert_eq!(listed(unafs.into_iter(), |n| n == "general_"), ["general", "GENERAL", "ABC"]);
}
