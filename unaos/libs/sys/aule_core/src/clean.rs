// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The ONE cleaning of text a person did not write here: a log line, a branch name, a reason. What comes out can be put on a
//! terminal or in a window as it is.

use alloc::string::String;

/// A character that would move, hide or turn other text: C0, DEL, the 8-bit C1 controls (U+009B starts a sequence in some
/// terminals), the direction marks and overrides, the line and paragraph separators, the byte order mark; and those that take no room,
/// with which two names can look the same: zero-width letters, the soft hyphen, the invisible operators, empty letters (Hangul, Mongolian), the marks that choose a letter's form, annotation marks, tags.
fn harmful(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'
        | '\u{e0100}'..='\u{e01ef}')
}

/// The length of the complete escape sequence at the start of `s` (after its ESC), if there is one. A sequence that does not
/// end is not one: its text stays in sight, so a log cannot hide the rest of a line behind it. `open`: the end of a text sequence was
/// looked for before and there is none in the rest of this line, so it is not looked for again. `work` counts the bytes looked at.
fn sequence(s: &str, open: &mut bool, work: &mut usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut first = |from: usize, hit: &dyn Fn(usize) -> bool| {
        let at = (from..b.len()).find(|&i| hit(i));
        *work = work.saturating_add(at.unwrap_or(b.len()).saturating_sub(from) + 1);
        at
    };
    match b.first()? {
        b'[' => first(1, &|i| !(0x20..=0x3f).contains(&b[i])).filter(|&i| (0x40..=0x7e).contains(&b[i])).map(|i| i + 1),
        b']' | b'P' | b'X' | b'^' | b'_' if *open => None,
        b']' | b'P' | b'X' | b'^' | b'_' => {
            // One look forward, for whichever ending comes first: BEL, or ESC and a backslash.
            let end = first(1, &|i| b[i] == 7 || (b[i] == 0x1b && b.get(i + 1) == Some(&b'\\'))).map(|i| if b[i] == 7 { i + 1 } else { i + 2 });
            *open = end.is_none();
            end
        }
        b'(' | b')' => b.get(1).filter(|c| c.is_ascii_graphic()).map(|_| 2),
        _ => None,
    }
}

/// At most `max` characters of `bytes`, harmless, and how many more there were. Colour codes go, a tab is a space or more, any
/// other harmful character and any broken letter is shown as `?`. The end of the line itself (`\r`) goes, and so does the mark after a
/// sign that asks for its coloured form.
pub fn clean(bytes: &[u8], max: usize) -> (String, usize) {
    let (s, more, _) = counted(bytes, max, false);
    (s, more)
}

/// `name`: nothing goes unseen, not even that mark. And the bytes looked at: a line of any kind is read a few times at most.
pub(crate) fn counted(bytes: &[u8], max: usize, name: bool) -> (String, usize, usize) {
    let text = String::from_utf8_lossy(bytes);
    let mut rest = text.trim_end_matches(['\r', '\n']);
    let (mut out, mut n, mut more) = (String::new(), 0usize, 0usize);
    let (mut open, mut work, mut before) = (false, bytes.len(), ' ');
    while let Some(c) = rest.chars().next() {
        rest = rest.get(c.len_utf8()..).unwrap_or("");
        if c == '\u{1b}' && let Some(len) = sequence(rest, &mut open, &mut work) {
            rest = rest.get(len..).unwrap_or("");
            continue;
        }
        if c == '\u{fe0f}' && !name && matches!(before, '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}') {
            continue;
        }
        before = c;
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
    (out, more, work)
}

/// A path as a person can paste it into a shell, or nothing when it holds what [`clean`] would change.
pub fn pasted(path: &str) -> Option<String> {
    if path.is_empty() || field(path.as_bytes(), 4096) != path {
        return None;
    }
    let plain = path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+,@%=:".contains(&b));
    Some(if plain { path.into() } else { ["'", &path.replace('\'', "'\\''"), "'"].concat() })
}

/// [`clean`] for a short field: cut, with `…` where it was cut.
pub fn field(bytes: &[u8], max: usize) -> String {
    let (mut s, more, _) = counted(bytes, max, true);
    if more > 0 {
        s.pop();
        s.push('…');
    }
    s
}
