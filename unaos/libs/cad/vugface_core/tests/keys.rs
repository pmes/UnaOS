// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACE-KEYNAMES (LEDGER SR1467): the face core reads keyname_core's names and bits only. A field key is a NAMED GTK
//! name and nothing else (no AppKit character, no ASCII control, no alias), a raw control or function-key character
//! types nothing, the modifier bits are keyname_core's, the UnaOS face's ring edge names every byte the ring delivers,
//! and the help tables show the spellings they showed before.

use vugface_core::keys::{self, ALT, CTRL, META, NAMED, Named, SHIFT};
use vugface_core::sketch::{FieldKey, field_char};
use vugface_core::view::{Action, Button, Preset};

/// The field keys and the names that spell them: each NAMED row's GTK name, nothing else.
const FIELD: [(Named, FieldKey); 10] = [
    (Named::Left, FieldKey::Left),
    (Named::Right, FieldKey::Right),
    (Named::Home, FieldKey::Home),
    (Named::End, FieldKey::End),
    (Named::Up, FieldKey::Up),
    (Named::Down, FieldKey::Down),
    (Named::BackSpace, FieldKey::Backspace),
    (Named::Delete, FieldKey::Delete),
    (Named::Return, FieldKey::Enter),
    (Named::Escape, FieldKey::Escape),
];

/// The host spellings the core no longer reads (the edge names them): every ASCII control and DEL, every AppKit
/// function-key character NAMED holds and the range's ends, and the GTK / browser aliases.
fn host_spellings() -> Vec<String> {
    let mut v: Vec<String> = (0u32..0x20).chain([0x7F]).map(|c| char::from_u32(c).unwrap().to_string()).collect();
    v.extend(NAMED.iter().filter_map(|n| n.2).map(|c| c.to_string()));
    v.extend(['\u{f700}', '\u{f8ff}'].map(|c| c.to_string()));
    v.extend(["Backspace", "KP_Enter", "Next", "Prior", "PageDown", "PageUp", "ISO_Left_Tab", "Esc"].map(String::from));
    v
}

#[test]
fn vugfacekeynames_field_keys_are_names_only() {
    for n in NAMED {
        let want = FIELD.iter().find(|f| f.0 == n.0).map(|f| f.1);
        assert_eq!(FieldKey::of(n.1), want, "{}", n.1);
        assert_eq!(field_char(n.1), None, "{}: a name is never typed", n.1);
        assert_eq!(keys::named(n.1), Some(n.0));
    }
    assert_eq!(FIELD.iter().filter(|f| NAMED.iter().any(|n| n.0 == f.0)).count(), FIELD.len(), "every field key has its NAMED row");
    for s in host_spellings() {
        assert_eq!(FieldKey::of(&s), None, "{s:?}: a host spelling, the edge's to name");
        assert_eq!(keys::named(&s), None, "{s:?}");
        assert_eq!(field_char(&s), None, "{s:?}: a control or function-key character types nothing");
    }
    for s in ["e", "Z", "7", ".", "-", " ", "\u{e9}", "\u{3b1}"] {
        assert_eq!(field_char(s), s.chars().next(), "{s:?} types itself");
    }
}

#[test]
fn vugfacekeynames_bits_are_keyname_core() {
    assert_eq!((CTRL, ALT, SHIFT, META), (keyname_core::CTRL, keyname_core::ALT, keyname_core::SHIFT, keyname_core::META));
    assert_eq!((CTRL, ALT, SHIFT, META), (1, 2, 4, 8));
    // The presets read the core's bits: Shift+middle pans and Ctrl+middle zooms on Una; SolidWorks the other way.
    assert_eq!(Preset::Una.resolve(Button::Middle, SHIFT), Action::Pan);
    assert_eq!(Preset::Una.resolve(Button::Middle, CTRL), Action::Zoom);
    assert_eq!(Preset::SolidWorks.resolve(Button::Middle, CTRL), Action::Pan);
    assert_eq!(Preset::SolidWorks.resolve(Button::Middle, SHIFT), Action::Zoom);
    assert_eq!(Preset::Una.resolve(Button::Left, ALT | SHIFT), Action::Pan, "Alt+Left is the middle button");
    assert_eq!(Preset::Una.resolve(Button::Middle, META), Action::Orbit, "Meta is no navigation modifier");
}

#[test]
fn vugfacekeynames_ring_edge_names_every_byte() {
    let mut named = 0;
    for b in 0u8..=0xFF {
        let got = keys::ring(b);
        match keyname_core::ring_key(b) {
            None => assert_eq!(got, None, "byte {b:#04x}"),
            Some((keyname_core::Key::Char(c), 0)) => {
                assert_eq!(got.as_deref(), Some(c.to_string().as_str()), "byte {b:#04x}");
                assert_eq!(field_char(&c.to_string()), Some(c), "byte {b:#04x} types {c:?}");
            }
            Some((keyname_core::Key::Named(n), 0)) => {
                let name = got.unwrap();
                assert_eq!(keys::named(&name), Some(n), "byte {b:#04x}");
                assert_eq!(FieldKey::of(&name), FIELD.iter().find(|f| f.0 == n).map(|f| f.1), "byte {b:#04x}");
                named += 1;
            }
            Some((_, m)) => {
                assert_eq!(m, CTRL, "byte {b:#04x}");
                let name = got.unwrap();
                assert!(name.starts_with("Ctrl+"), "byte {b:#04x}: {name}");
                assert_eq!(FieldKey::of(&name), None, "byte {b:#04x}: a chord is no field key");
            }
        }
    }
    assert_eq!(named, NAMED.iter().filter(|n| n.3.is_some()).count());
    let pin = [(0x1B, "Escape"), (0x7F, "Delete"), (0x08, "BackSpace"), (0x0A, "Return"), (0x8F, "Page_Up"), (0x90, "Page_Down"), (0x1D, "Left"), (0x41, "A"), (0x13, "Ctrl+s"), (0x8E, "Ctrl+Return"), (0x81, "Ctrl+1")];
    for (b, name) in pin {
        assert_eq!(keys::ring(b).as_deref(), Some(name), "byte {b:#04x}");
    }
    assert_eq!((keys::ring(0x09), keys::ring(0x0D), keys::ring(0x00)), (None, None, None), "Tab, CR and NUL deliver no key");
}

/// The help tables' key columns as a person read them at 493947db6, before the names moved: the same spellings.
#[test]
fn vugfacekeynames_help_spellings_unchanged() {
    let col = |t: &[(&'static str, &'static str)]| t.iter().map(|r| r.0).collect::<Vec<&'static str>>();
    // SHELL (SR1553): the shell tool's row "w" after the edge tool's, old -> new: the one spelling added.
    // VUG-HOLE-FEATURE (SR1560): the hole tool's row "b" after the shell's: the one spelling added.
    // MODEL-KEYS (SR1649): three rows added, old -> new: ", (while pulling)" (the taper) and "v" (the sweep) after "d", "g" (the
    // grid) after "b"; every other spelling unchanged.
    // THREAD-CALLOUT (SR1671): one row added, old -> new: "m" (the thread) after "g"; every other spelling unchanged.
    assert_eq!(col(vugface_core::help::SHORTCUTS), ["h / 0", "1", "3", "7", "p", "l / c / a", "e", "o", "d", ", (while pulling)", "v", "Esc", "click", "middle / right drag", "Alt+drag", "wheel / pinch", "f / Shift+f", "w", "b", "g", "m", "i", "Tab", "Enter / Backspace", "Escape", "PageDown / PageUp", "r", "t", "u / U", "Up / Down, Delete, Enter", "s / Cmd+S", "Cmd+Shift+S", "d (outside a sketch)", "q", "x", "?"]);
    // FEA-KINDS (SR1495): one row added, "[ / ]" (the modes of a natural-frequency or buckling result); every spelling
    // before it unchanged. FEA-REACTIONS (SR1517): one row added, "n" (the force each support carries), after "v"; every
    // other spelling unchanged. FACE-CONTACT-KEY (SR1658): one row added, "j" (how two touching bodies hold), after "g".
    assert_eq!(col(vugface_core::study::KEYS), ["x", "Up / Down", "Left / Right", "Enter", "Delete / BackSpace", "r", "v", "n", "k / Shift+k", "g", "j", "c", "[ / ]", "PageDown / PageUp", "click", "pointer", "Esc", "h 1 3 7 u U ?"]);
    // MODEL-KEYS (SR1649): "v" and "g" added after "r": the sweep's and the grid's keys are base rows now.
    assert_eq!(col(vugface_core::study::SHADOWS), ["r", "v", "g", "c", "Up / Down", "Delete / BackSpace", "Enter", "Esc", "Tab", "PageDown / PageUp"]);
}
