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

/// VUGFACE-KEYNAMES: the AppKit Page rows and the Tab row move no ring byte. Every `ring_key` answer is the one it gave before
/// them (the 45 non-printable answers copied from `ring_key` at 493947db6, the printable range above, every other byte
/// `None`: 140 answers in all); Tab has no byte with any modifier and 0x09 still names nothing; every AppKit character
/// names one row, and the Page rows' are NSEvent's U+F72C / U+F72D.
#[test]
fn keynamecore_new_rows_move_no_ring_byte() {
    use Key::{Char as C, Named as N};
    use Named::*;
    const BEFORE: [(u8, Key, u8); 45] = [
        (0x01, C('a'), 1), (0x02, C('b'), 1), (0x03, C('c'), 1), (0x04, C('d'), 1), (0x05, C('e'), 1), (0x06, C('f'), 1),
        (0x07, C('g'), 1), (0x08, N(BackSpace), 0), (0x0a, N(Return), 0), (0x0b, C('k'), 1), (0x0c, C('l'), 1),
        (0x0e, C('n'), 1), (0x0f, C('o'), 1), (0x10, C('p'), 1), (0x11, C('q'), 1), (0x12, C('r'), 1), (0x13, C('s'), 1),
        (0x14, C('t'), 1), (0x15, C('u'), 1), (0x16, C('v'), 1), (0x17, C('w'), 1), (0x18, C('x'), 1), (0x19, C('y'), 1),
        (0x1a, C('z'), 1), (0x1b, N(Escape), 0), (0x1c, N(Right), 0), (0x1d, N(Left), 0), (0x1e, N(Down), 0),
        (0x1f, N(Up), 0), (0x7f, N(Delete), 0), (0x80, C('0'), 1), (0x81, C('1'), 1), (0x82, C('2'), 1), (0x83, C('3'), 1),
        (0x84, C('4'), 1), (0x85, C('5'), 1), (0x86, C('6'), 1), (0x87, C('7'), 1), (0x88, C('8'), 1), (0x89, C('9'), 1),
        (0x8c, C('='), 1), (0x8d, C('-'), 1), (0x8e, N(Return), 1), (0x8f, N(PageUp), 0), (0x90, N(PageDown), 0),
    ];
    let mut answers = 0;
    for b in 0u8..=0xFF {
        let want = match BEFORE.iter().find(|x| x.0 == b) {
            Some(&(_, k, m)) => Some((k, m)),
            None if (0x20..=0x7E).contains(&b) => Some((C(b as char), 0)),
            None => None,
        };
        assert_eq!(ring_key(b), want, "byte {b:#04x}");
        answers += want.is_some() as usize;
    }
    assert_eq!(answers, 140);
    for m in 0..16u8 {
        assert_eq!(ring_byte(N(Tab), m), None, "Tab + {m}");
    }
    assert_eq!(ring_key(0x09), None, "0x09 is Ctrl+i's byte, which the fold suppresses");
    let row = |n: Named| NAMED.iter().find(|x| x.0 == n).copied().unwrap();
    assert_eq!(row(Tab), (Tab, "Tab", None, None));
    assert_eq!(row(PageUp), (PageUp, "Page_Up", Some('\u{f72c}'), Some(0x8F)));
    assert_eq!(row(PageDown), (PageDown, "Page_Down", Some('\u{f72d}'), Some(0x90)));
    for (i, a) in NAMED.iter().enumerate() {
        assert!(NAMED[..i].iter().all(|b| b.0 != a.0 && b.1 != a.1), "{}: one row per key and per GTK name", a.1);
        if let Some(c) = a.2 {
            assert!(('\u{f700}'..='\u{f8ff}').contains(&c), "{}: AppKit private-use", a.1);
            assert_eq!(NAMED.iter().filter(|b| b.2 == Some(c)).count(), 1, "{}: one row per AppKit character", a.1);
        }
    }
}
