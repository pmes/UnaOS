// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FINDERTHUMBS (SR1498): the usage screen's frames may not move by one pixel when the card's painter moves out of
//! face.rs into card.rs (`card::paint`). `premove.sha` holds the sha256 of every frame the four frame tests wrote at
//! a87a38efc, BEFORE the move; every write of those tests goes through [`pin`], which refuses a frame whose bytes
//! differ and a frame the table does not name (so a renamed or new frame cannot slip past unpinned).

const TABLE: &str = include_str!("../premove.sha");

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// `set/file` (`usage/card-picture.png`) must be in the table with `png`'s digest.
pub fn pin(key: &str, png: &[u8]) {
    let want = TABLE
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.split_once("  ").filter(|(_, k)| *k == key).map(|(d, _)| d))
        .unwrap_or_else(|| panic!("{key}: not in premove.sha"));
    assert_eq!(hex(&crypto_core::sha2::sha256(png)), want, "{key} moved from its pre-move frame");
}
