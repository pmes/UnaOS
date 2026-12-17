// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACE-KEYNAMES (LEDGER SR1468): THE HOST FACE'S EDGE. The face core reads keyname_core's names and bits only
//! (`vugface_core::keys`); the host spellings are translated here, ONCE, before any road sees a key or a press:
//! [`name`] for every key (`Viewer::key`, which `BrowserKey` and each `BrowserText` character reach) and [`mods`] for
//! the button presses' bandy wire bits (`Viewer::input`).

use vugface_core::keys::{ALT, CTRL, META, NAMED, SHIFT};

/// A host key spelling as the name the core reads: an AppKit function-key character its [`NAMED`] GTK name; the ASCII
/// controls the hosts send (`\u{7f}` / `\u{8}` BackSpace: AppKit's Backspace key sends DEL; `\u{1b}` Escape; `\r` / `\n`
/// Return; `\t` Tab); the GTK / browser aliases (`KP_Enter` Return, `Next` / `PageDown` Page_Down, `Prior` / `PageUp`
/// Page_Up, `Backspace` BackSpace); every other spelling as it came (a GTK name, a character, a chord like `Meta+s`).
pub fn name(k: &str) -> String {
    let mut cs = k.chars();
    if let (Some(c), None) = (cs.next(), cs.next()) {
        if let Some(n) = NAMED.iter().find(|n| n.2 == Some(c)) {
            return n.1.to_string();
        }
        let named = match c {
            '\u{7f}' | '\u{8}' => "BackSpace",
            '\u{1b}' => "Escape",
            '\r' | '\n' => "Return",
            '\t' => "Tab",
            _ => return k.to_string(),
        };
        return named.to_string();
    }
    match k {
        "KP_Enter" => "Return",
        "Next" | "PageDown" => "Page_Down",
        "Prior" | "PageUp" => "Page_Up",
        "Backspace" => "BackSpace",
        _ => k,
    }
    .to_string()
}

/// bandy's wire modifier bits (`MOD_SHIFT` 1, `MOD_CONTROL` 2, `MOD_ALT` 4, `MOD_SUPER` 8) as the core's (keyname_core's
/// SHIFT 4, CTRL 1, ALT 2, META 8); any other bit is dropped.
pub const fn mods(wire: u8) -> u8 {
    let mut m = 0;
    if wire & bandy::MOD_SHIFT != 0 {
        m |= SHIFT;
    }
    if wire & bandy::MOD_CONTROL != 0 {
        m |= CTRL;
    }
    if wire & bandy::MOD_ALT != 0 {
        m |= ALT;
    }
    if wire & bandy::MOD_SUPER != 0 {
        m |= META;
    }
    m
}
