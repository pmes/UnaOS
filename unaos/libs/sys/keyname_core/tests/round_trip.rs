// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! KEYNAMECORE (LEDGER SR1399): the contract a ring-3 program reads, stated once. The moved items' own tests stay in
//! timeline_core::keys (onekeys_*, keysdefault_*: each also reads the key rows or the kernel fold's copy) and run there through
//! the re-export.

use keyname_core::{ring_byte, ring_key, Key, Named, CTRL, NAMED};

/// Every byte `ring_key` names round-trips through `ring_byte`; a NAMED row's byte names that row's key with no modifier
/// (its GTK name is the row's); a printable ASCII byte is one character with modifiers 0; a chord carries CTRL only.
#[test]
fn keynamecore_ring_round_trips() {
    let mut named = 0;
    for b in 0u8..=0xFF {
        let Some((k, m)) = ring_key(b) else { continue };
        assert_eq!(ring_byte(k, m), Some(b), "byte {b:#04x}");
        assert!(m == 0 || m == CTRL, "byte {b:#04x}: modifiers {m}");
        if let (Key::Named(n), 0) = (k, m) {
            let row = NAMED.iter().find(|x| x.0 == n).unwrap();
            assert_eq!(row.3, Some(b), "{}", row.1);
            named += 1;
        }
    }
    assert_eq!(named, NAMED.iter().filter(|x| x.3.is_some()).count(), "every NAMED byte names its key");
    for b in 0x20u8..=0x7E {
        assert_eq!(ring_key(b), Some((Key::Char(b as char), 0)), "byte {b:#04x}");
    }
    assert_eq!(ring_key(0x1B), Some((Key::Named(Named::Escape), 0)));
    assert_eq!(NAMED.iter().find(|x| x.0 == Named::Escape).map(|x| x.1), Some("Escape"));
    assert_eq!(ring_key(0x7F), Some((Key::Named(Named::Delete), 0)), "0x7F is Delete (the fold's Delete key)");
    assert_eq!(ring_key(0x13), Some((Key::Char('s'), CTRL)), "Ctrl+s");
}
