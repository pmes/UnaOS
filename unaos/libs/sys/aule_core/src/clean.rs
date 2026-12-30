// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The ONE cleaning of text a person did not write here: a log line, a branch name, a reason. What comes out can be put on a
//! terminal or in a window as it is.

use alloc::string::String;

/// A character that would move, hide or turn other text: C0, DEL, the 8-bit C1 controls (U+009B starts a sequence in some
/// terminals), the direction marks and overrides, the line and paragraph separators, the byte order mark.
fn harmful(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2066}'..='\u{206f}' | '\u{feff}')
}

/// The length of the complete escape sequence at the start of `s` (after its ESC), if there is one. A sequence that does not
/// end is not one: its text stays in sight, so a log cannot hide the rest of a line behind it.
fn sequence(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    match b.first()? {
        b'[' => b.iter().skip(1).position(|c| !(0x20..=0x3f).contains(c)).map(|i| i + 1).filter(|&i| (0x40..=0x7e).contains(&b[i])).map(|i| i + 1),
        b']' | b'P' | b'X' | b'^' | b'_' => {
            let end = b.iter().position(|&c| c == 7).map(|i| i + 1);
            let st = s.find("\u{1b}\\").map(|i| i + 2);
            match (end, st) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        }
        b'(' | b')' => b.get(1).filter(|c| c.is_ascii_graphic()).map(|_| 2),
        _ => None,
    }
}

/// At most `max` characters of `bytes`, harmless, and how many more there were. Colour codes go, a tab is a space or more, any
/// other harmful character and any broken letter is shown as `?`. The end of the line itself (`\r`) goes.
pub fn clean(bytes: &[u8], max: usize) -> (String, usize) {
    let text = String::from_utf8_lossy(bytes);
    let mut rest = text.trim_end_matches(['\r', '\n']);
    let (mut out, mut n, mut more) = (String::new(), 0usize, 0usize);
    while let Some(c) = rest.chars().next() {
        rest = rest.get(c.len_utf8()..).unwrap_or("");
        if c == '\u{1b}' && let Some(len) = sequence(rest) {
            rest = rest.get(len..).unwrap_or("");
            continue;
        }
        let (c, times) = match c {
            '\t' => (' ', 4 - n % 4),
            '\u{fffd}' => ('?', 1),
            c if harmful(c) => ('?', 1),
            c => (c, 1),
        };
        for _ in 0..times {
            if n < max {
                out.push(c);
                n += 1;
            } else {
                more = more.saturating_add(1);
            }
        }
    }
    (out, more)
}

/// [`clean`] for a short field: cut, with `…` where it was cut.
pub fn field(bytes: &[u8], max: usize) -> String {
    let (mut s, more) = clean(bytes, max);
    if more > 0 {
        s.pop();
        s.push('…');
    }
    s
}
