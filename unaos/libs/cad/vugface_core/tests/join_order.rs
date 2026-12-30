// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! JOIN-ORDER (LEDGER SR1992) where a person meets it: a document opened whose join hangs in the air until a later line.

#[test]
fn opening_the_connecting_rod_as_drawn() {
    let t = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugcross/drawn/06-connecting-rod.vug.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let d = doc_core::read(&t).unwrap();
    let said = vugface_core::journal::regenerate(&d).err().expect("it opens");
    assert_eq!(said, "line 9, small: it does not touch rod yet, so the body would be in 2 pieces; line 19, web, reaches both: move line 9 to below line 19");
}
