// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! ONEKEYS (LEDGER SR1301): the host face holds no key table of its own. Its keys, their help rows and the AppKit alias
//! names are timeline_core's ONE table (`timeline_core::keys`), the rows both faces resolve a press through. This pin
//! reads the face's OWN source (one narrow test of literals, not a scanner): GATE-ONEFACE (LEDGER SR1302,
//! `unaos/scripts/oneface-check.py`) supersedes it when it lands.
//! STRIAFACECORE (LEDGER SR1304): the source-scan half is now held by `oneface` (SR1302, in `./arroyo gates`); this test
//! holds only that the face's `KEYS` is the core's array (re-exported from `timeline_core::face`).

/// STRIA-FACE-FILE-CAP (LEDGER SR1549): the face's own source is src/nle_face/ (mod.rs and its parts), read whole.
fn face_src() -> String {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/nle_face");
    let mut files: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "rs")).collect();
    files.sort_by_key(|p| (p.file_name().unwrap() != "mod.rs", p.clone()));
    assert!(files.len() > 1, "mod.rs and its parts");
    files.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect()
}

/// nle_face.rs re-exports the core's host table and defines no key literal table, label rule, help builder or alias
/// list of its own; `KEYS` is the core's array.
#[test]
fn onekeys_face_holds_no_key_table() {
    let face = face_src();
    assert!(face.len() > 100_000, "the face's source was read");
    assert!(face.contains("pub use timeline_core::face::KEYS;"), "KEYS is the core's (timeline_core::face, STRIAFACECORE SR1304)");
    for gone in ["pub const KEYS: &[(&str, &str)] = &[", "\nfn key_label(", "fn help_rows_in<", "\nfn appkit_key(", "\nfn appkit_private("] {
        assert!(!face.contains(gone), "nle_face.rs defines {gone:?} again: the key table and its rules live in timeline_core::keys");
    }
    assert_eq!(stria::nle_face::KEYS, &timeline_core::keys::HOST_KEYS[..]);
}
