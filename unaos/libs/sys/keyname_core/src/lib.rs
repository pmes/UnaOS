// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEYNAMECORE (LEDGER SR1399) — the names of keys as a ring-3 program receives them.
//!
//! CHARTER: Stria — shared-core (BP-handlers-4). THE CONTRACT, in one place: the byte table here ([`NAMED`]'s ring bytes,
//! the Ctrl chord bytes, [`ring_byte`] / [`ring_key`]) IS what the kernel hands a ring-3 program on its key read (the
//! kernel keyboard fold's bytes, `drivers/xhci/mod.rs` `hid_key_ascii`); a change to it is an ABI change. A program reads
//! a byte with [`ring_key`]: `Key::Char(c)` with modifiers 0 is one character, `Key::Named(n)` is a named key whose GTK
//! name is its [`NAMED`] row's, and a chord carries [`CTRL`] (the fold sends no Alt / Meta / Shift chord byte).
//!
//! Moved, not copied, out of `timeline_core::keys` (keys.rs at 5e8fc91f8, lines 40-74, 438-459, 527-571); `timeline_core::keys`
//! re-exports every public name under its old path, so Stria, its faces and the kernel Player read them as before; the bench's
//! ring-3 CAD program links this crate alone. `#![no_std]`, no alloc, `#![forbid(unsafe_code)]`, no dependencies.

#![no_std]
#![forbid(unsafe_code)]

/// The Ctrl modifier bit (GTK `Ctrl+`).
pub const CTRL: u8 = 1;
/// The Alt / Option modifier bit (`Alt+`).
pub const ALT: u8 = 2;
/// The Shift modifier bit (`Shift+`; a shifted character arriving as text carries none: `Z` is its own key).
pub const SHIFT: u8 = 4;
/// The Meta modifier bit (AppKit Cmd, GTK Super: `Meta+`).
pub const META: u8 = 8;

/// A named (non-character) key as the core names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Delete,
    KpDelete,
    BackSpace,
    Escape,
    Return,
    Insert,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    F3,
    /// VUGFACE-KEYNAMES: Tab, named so a face reads one spelling; last, so every earlier variant keeps its discriminant (the
    /// kernel Player ties `Named as u8`). No ring byte: Ctrl+i is Tab's byte 0x09 and the fold suppresses it ([`CTRL_SHARED`]).
    Tab,
}

/// A physical key: the character it types (as delivered: `Z` is Shift+z's text) or a named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Named(Named),
}

/// Each named key: `(key, its GTK name, its AppKit private-use character, the byte the UnaOS input ring delivers)`.
/// The ring bytes are the kernel keyboard fold's (`drivers/xhci/mod.rs` `hid_key_ascii`; una_abi's `KEY_LEFT` 0x1D,
/// `KEY_RIGHT` 0x1C, `KEY_DOWN` 0x1E, `KEY_UP` 0x1F, `KEY_ESC` 0x1B, `KEY_PGUP` 0x8F, `KEY_PGDN` 0x90; this crate does not link
/// una_abi), Delete 0x7F, BackSpace 0x08 and Return 0x0A (the fold sends LF for Return and keypad Enter). `None`: the fold
/// sends no byte for it: Home and End (owed NLE-JUMP-ENDS-KERNEL-BYTES, the bench's fold change), Insert, F3, keypad Delete,
/// Tab. The AppKit column is NSEvent's function-key character (`NSPageUpFunctionKey` U+F72C, `NSPageDownFunctionKey` U+F72D:
/// VUGFACE-KEYNAMES); `None` where AppKit sends a control character (BackSpace, Escape, Return, Tab) or no such key.
pub const NAMED: [(Named, &str, Option<char>, Option<u8>); 16] = [
    (Named::Delete, "Delete", Some('\u{f728}'), Some(0x7F)),
    (Named::KpDelete, "KP_Delete", None, None),
    (Named::BackSpace, "BackSpace", None, Some(0x08)),
    (Named::Escape, "Escape", None, Some(0x1B)),
    (Named::Return, "Return", None, Some(0x0A)),
    (Named::Insert, "Insert", None, None),
    (Named::Home, "Home", Some('\u{f729}'), None),
    (Named::End, "End", Some('\u{f72b}'), None),
    (Named::Left, "Left", Some('\u{f702}'), Some(0x1D)),
    (Named::Right, "Right", Some('\u{f703}'), Some(0x1C)),
    (Named::Up, "Up", Some('\u{f700}'), Some(0x1F)),
    (Named::Down, "Down", Some('\u{f701}'), Some(0x1E)),
    (Named::PageUp, "Page_Up", Some('\u{f72c}'), Some(0x8F)),
    (Named::PageDown, "Page_Down", Some('\u{f72d}'), Some(0x90)),
    (Named::F3, "F3", None, None),
    (Named::Tab, "Tab", None, None),
];

/// The letters whose Ctrl fold lands on a dedicated key's byte (Ctrl+h BackSpace 0x08, Ctrl+i Tab 0x09, Ctrl+j LF 0x0A =
/// Return, Ctrl+m CR 0x0D): the kernel's fold suppresses them (`hid_key_ascii`), so they have no ring byte. Derived from the
/// fold by `keysdefault_ring_map_is_the_fold`.
pub const CTRL_SHARED: [char; 4] = ['h', 'i', 'j', 'm'];

/// The fold's Ctrl chord bytes beyond the letters: Ctrl + a main-row digit `0x80 | d` (`HID_KEY_CTRL_DIGIT`), Ctrl + `=`
/// 0x8C, Ctrl + `-` 0x8D, Ctrl + Return 0x8E (una_abi `KEY_CTRL_ENTER`).
pub const CTRL_DIGIT: u8 = 0x80;
pub const CTRL_EQUAL: u8 = 0x8C;
pub const CTRL_MINUS: u8 = 0x8D;
pub const CTRL_RETURN: u8 = 0x8E;

/// The byte the UnaOS input ring delivers for `key` + `mods`, as the kernel's keyboard fold sends it: a printable ASCII
/// character with no modifier is its byte; Ctrl alone with a lowercase letter is the letter's ASCII control byte (but
/// [`CTRL_SHARED`]); Ctrl alone with a digit, `=`, `-` or Return is the fold's chord byte; a named key with no modifier is
/// its [`NAMED`] byte. `None` for every other combination: the fold sends no byte of its own for it (Alt and Cmd chords
/// send nothing, Shift on a named key sends the bare key's byte; the ring's key events carry no modifier field, plan A1).
pub fn ring_byte(key: Key, mods: u8) -> Option<u8> {
    match key {
        Key::Char(c) if mods == 0 && (' '..='~').contains(&c) => Some(c as u8),
        Key::Char(c) if mods == CTRL && c.is_ascii_lowercase() && !CTRL_SHARED.contains(&c) => Some(c as u8 & 0x1F),
        Key::Char(c) if mods == CTRL && c.is_ascii_digit() => Some(CTRL_DIGIT | (c as u8 - b'0')),
        Key::Char('=') if mods == CTRL => Some(CTRL_EQUAL),
        Key::Char('-') if mods == CTRL => Some(CTRL_MINUS),
        Key::Named(Named::Return) if mods == CTRL => Some(CTRL_RETURN),
        Key::Named(n) if mods == 0 => NAMED.iter().find(|x| x.0 == n).and_then(|x| x.3),
        _ => None,
    }
}

/// The key + modifiers a ring byte names (the inverse of [`ring_byte`]); `None` for a byte no key delivers.
pub fn ring_key(b: u8) -> Option<(Key, u8)> {
    if let Some(n) = NAMED.iter().find(|n| n.3 == Some(b)) {
        return Some((Key::Named(n.0), 0));
    }
    match b {
        0x20..=0x7E => Some((Key::Char(b as char), 0)),
        0x01..=0x1A if !CTRL_SHARED.contains(&((b | 0x60) as char)) => Some((Key::Char((b | 0x60) as char), CTRL)),
        CTRL_DIGIT..=0x89 => Some((Key::Char((b'0' + (b - CTRL_DIGIT)) as char), CTRL)),
        CTRL_EQUAL => Some((Key::Char('='), CTRL)),
        CTRL_MINUS => Some((Key::Char('-'), CTRL)),
        CTRL_RETURN => Some((Key::Named(Named::Return), CTRL)),
        _ => None,
    }
}
