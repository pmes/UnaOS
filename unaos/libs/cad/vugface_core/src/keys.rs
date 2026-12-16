// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACE-KEYNAMES (LEDGER SR1467): THE FACE CORE'S KEY VOCABULARY IS keyname_core's. A key reaches the core as a name:
//! a named key's [`NAMED`] GTK name (`Escape`, `BackSpace`, `Page_Down`, `Tab`), one printable character (`e`, `Z`, `7`),
//! or a host chord the host's own rows read (`Meta+s`); the modifier bits are keyname_core's [`CTRL`] / [`ALT`] /
//! [`SHIFT`] / [`META`]. The core reads no host spelling: an AppKit function-key character, an ASCII control (`\u{7f}`,
//! `\u{1b}`, `\r`, `\t`), a GTK alias (`KP_Enter`, `Next`, `Prior`, `Backspace`) and a host's own modifier bits are
//! translated ONCE, at the face's edge (the host face: vessels/vug-view `keys.rs`; the UnaOS face: [`ring`]).

use alloc::format;
use alloc::string::{String, ToString};

pub use keyname_core::{ALT, CTRL, META, NAMED, Named, SHIFT};

/// The named key a key name spells: its [`NAMED`] GTK name, nothing else (no AppKit character, no control character, no
/// alias); None for any other spelling.
pub fn named(k: &str) -> Option<Named> {
    NAMED.iter().find(|n| n.1 == k).map(|n| n.0)
}

/// THE UnaOS FACE'S EDGE: the key name a ring byte delivers ([`keyname_core::ring_key`]): a printable byte its character,
/// a named key its [`NAMED`] GTK name, a Ctrl chord `Ctrl+` and its key; None for a byte no key delivers.
pub fn ring(b: u8) -> Option<String> {
    let (k, m) = keyname_core::ring_key(b)?;
    let name = match k {
        keyname_core::Key::Char(c) => c.to_string(),
        keyname_core::Key::Named(n) => NAMED.iter().find(|x| x.0 == n)?.1.to_string(),
    };
    Some(if m & CTRL != 0 { format!("Ctrl+{name}") } else { name })
}

/// A character no field types: an ASCII or C1 control, or an AppKit private-use function-key character
/// (U+F700..=U+F8FF). The edge names those keys before the core sees them; one that arrives raw types nothing.
pub fn untypable(c: char) -> bool {
    c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c)
}
