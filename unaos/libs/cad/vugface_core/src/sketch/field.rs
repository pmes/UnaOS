// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The sketch face: the free text road with a caret (VUGFACE-FILE-CAP SR1513: moved whole from sketch.rs).

use super::*;

// ---- VUGFACECOMMANDCARET (LEDGER SR587): the free text road with a caret ----
// VUGFACESAVEASCARET (SR593): both free text fields hold a caret and call [`type_text_at`] directly, with [`caret_key`]
// for the moves: the `:` command line (deviation.rs `Viewer::line_key`) and the Save As field (lib.rs
// `Viewer::save_as_key`); `type_text`, the caret-at-the-end caller (VUGFACESAVEAS SR539), retired with its last caller.
// The caller owns Enter and Esc, as with [`type_into`].

/// The byte offset of char `i` in `s` (its length past the last char).
fn char_byte(s: &str, i: usize) -> usize {
    s.char_indices().nth(i).map_or(s.len(), |(b, _)| b)
}

/// A typed key into a free text at the caret `at` (in chars, clamped to the text): a non-control character is inserted
/// before the caret and the caret steps past it, Backspace removes the char before the caret, Delete (`del`) the char
/// after it (each true even with nothing to remove). False when the key is none of them (a key name such as `Shift_L`).
pub fn type_text_at(buf: &mut String, at: &mut usize, ch: Option<char>, back: bool, del: bool) -> bool {
    let n = buf.chars().count();
    *at = (*at).min(n);
    if back {
        if *at > 0 {
            *at -= 1;
            buf.remove(char_byte(buf, *at));
        }
        return true;
    }
    if del {
        if *at < n {
            buf.remove(char_byte(buf, *at));
        }
        return true;
    }
    match ch {
        Some(c) if !c.is_control() => {
            buf.insert(char_byte(buf, *at), c);
            *at += 1;
        }
        _ => return false,
    }
    true
}

// VUGFACEFIELDKEYS (LEDGER SR599): ONE key-name table for the free text fields. The Save As field (lib.rs
// `Viewer::save_as_key`) and the `:` line (deviation.rs `Viewer::line_key`) read [`FieldKey::of`] once per key; a key
// the table names is never typed (the one-char Cocoa codes are private-use chars, not `is_control`, and an unhandled
// one used to land in the text as a glyph). photo.rs's PageDown / PageUp page a card: a view key, not a field key.
// VUGFACEFIELDKEYSREST (SR605): every key-name reader of the face reads it (fillet.rs, journal.rs, photo.rs, the sketch's
// Esc / erase arms and [`Design::typed_key`]); [`field_char`] beside it is the one typed char.

/// A free text field's named keys, read in ONE place. VUGFACE-KEYNAMES (SR1467): from keyname_core's GTK names only
/// ([`crate::keys::named`]); the Cocoa function-key codes, the ASCII controls and the aliases are the edge's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKey {
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    Backspace,
    Delete,
    Enter,
    Escape,
}

impl FieldKey {
    /// The field key a key name spells; None for a typed character or a key no field reads (`Shift_L`, `Tab`).
    pub fn of(k: &str) -> Option<FieldKey> {
        use crate::keys::Named;
        Some(match crate::keys::named(k)? {
            Named::Left => FieldKey::Left,
            Named::Right => FieldKey::Right,
            Named::Home => FieldKey::Home,
            Named::End => FieldKey::End,
            Named::Up => FieldKey::Up,
            Named::Down => FieldKey::Down,
            Named::BackSpace => FieldKey::Backspace,
            Named::Delete => FieldKey::Delete,
            Named::Return => FieldKey::Enter,
            Named::Escape => FieldKey::Escape,
            _ => return None,
        })
    }
}

/// The caret's moves in a free text: Left / Right one char, Home / End to the ends ([`FieldKey::of`] read the name,
/// never typed). Some(whether the caret moved), None for every other field key.
pub fn caret_key(buf: &str, at: &mut usize, k: FieldKey) -> Option<bool> {
    let n = buf.chars().count();
    let was = (*at).min(n);
    *at = match k {
        FieldKey::Left => was.saturating_sub(1),
        FieldKey::Right => (was + 1).min(n),
        FieldKey::Home => 0,
        FieldKey::End => n,
        _ => return None,
    };
    Some(*at != was)
}

// VUGFACEFIELDKEYSREST (LEDGER SR605): THE one typed char of a key, beside the table. fillet.rs `key`, journal.rs `key`,
// [`Design::typed_key`], lib.rs `Viewer::save_as_key` and deviation.rs `Viewer::line_key` read it (five ch blocks before).

/// A key's one typed char: None whenever [`FieldKey::of`] names the key (a named key is never typed), else the key's one
/// char; None for a longer name (`Shift_L`, `Tab`) and for a character no field types (VUGFACE-KEYNAMES SR1467:
/// [`crate::keys::untypable`], a control or an AppKit function-key character that reached the core un-named).
pub fn field_char(k: &str) -> Option<char> {
    if FieldKey::of(k).is_some() {
        return None;
    }
    let mut it = k.chars();
    match (it.next(), it.next()) {
        (Some(c), None) if !crate::keys::untypable(c) => Some(c),
        _ => None,
    }
}
