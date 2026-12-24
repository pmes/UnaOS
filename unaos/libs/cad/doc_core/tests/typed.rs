// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The operations a document types out in full give the moves they gave at e5d41e098, bit for bit: each digest was taken from that
//! tree (MAKE-VERIFY, LEDGER SR1955). The one that differs says so: a contour that starts in solid stock goes down at a slope.

#[test]
fn a_typed_operation_gives_the_moves_it_always_gave() {
    for (name, was, is) in [
        ("contour-air", 0x5c8a7544c679ca8d_u64, 0x5c8a7544c679ca8d_u64),
        ("contour-metal", 0xb839832aede3ddad, 0x8155091e578d98be),
        ("drill", 0x4d497a5ecaec2bc6, 0x4d497a5ecaec2bc6),
        ("face", 0xd63d67f2f8a1dad5, 0xd63d67f2f8a1dad5),
        ("pocket", 0x0438f888f18fc162, 0x0438f888f18fc162),
        ("rest", 0x3fa8075d96d428bf, 0x3fa8075d96d428bf),
        ("slice", 0x897106cde86a0ee9, 0x897106cde86a0ee9),
    ] {
        let text = std::fs::read_to_string(format!("{}/tests/typed/{name}.vug", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let d = doc_core::read(&text).unwrap();
        let r = doc_core::replay(&d, d.tol);
        let got = r.program.unwrap_or_else(|| panic!("{name}: {:?}", r.failures)).digest();
        assert_eq!(got, is, "{name}: {got:#018x}");
        assert_eq!(r.notes.len(), (was != is) as usize, "{name} says where it is not what it was");
    }
}
