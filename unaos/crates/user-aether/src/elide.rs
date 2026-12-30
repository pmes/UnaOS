// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): how much of a text the browser shows of its own is shaped. An address, a link or a title may be megabytes
//! long, and once begun a text is shaped to its end; no more than [`MOST`] characters of one are looked at. The whole stays where it is
//! kept. `width` measures a text, in px.

use alloc::borrow::Cow;
use alloc::string::String;

/// More characters do not fit a window.
pub const MOST: usize = 1024;

/// The first [`MOST`] characters.
pub fn head(s: &str) -> &str {
    &s[..s.char_indices().nth(MOST).map_or(s.len(), |(i, _)| i)]
}

/// `s`, or its two ends around an ellipsis, as much of them as `w` px hold.
pub fn middle<'a>(s: &'a str, w: f32, width: &mut dyn FnMut(&str) -> f32) -> Cow<'a, str> {
    if head(s).len() == s.len() && width(s) <= w {
        return Cow::Borrowed(s);
    }
    let cut = |n: usize| {
        let a = s.char_indices().nth(n.div_ceil(2)).map_or(s.len(), |(i, _)| i);
        let b = s.char_indices().rev().take(n / 2).last().map_or(s.len(), |(i, _)| i);
        let mut t = String::from(&s[..a]);
        t.push('\u{2026}');
        t.push_str(&s[b.max(a)..]);
        t
    };
    // `lo` characters fit, or there is nothing less; `hi` do not.
    let (mut lo, mut hi) = (0, s.chars().take(MOST).count());
    while lo + 1 < hi {
        let n = (lo + hi) / 2;
        if width(&cut(n)) <= w {
            lo = n;
        } else {
            hi = n;
        }
    }
    Cow::Owned(cut(lo))
}

fn boundary(s: &str, i: usize) -> usize {
    (0..=i.min(s.len())).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0)
}

/// The part of a text in a field that is shown from byte `from` on: all of one that is not long.
pub fn shown(text: &str, from: usize) -> (usize, usize) {
    if head(text).len() == text.len() {
        return (0, text.len());
    }
    let from = boundary(text, from);
    (from, from + head(&text[from..]).len())
}

/// The part to show with the caret at `caret`: the one shown until now while the caret is inside it, else one around the caret.
pub fn window(text: &str, from: usize, caret: usize) -> (usize, usize) {
    let (a, b) = shown(text, from);
    let caret = boundary(text, caret);
    if (a == 0 || a < caret) && (b == text.len() || caret < b) && a <= caret && caret <= b {
        return (a, b);
    }
    let before = text[..caret].char_indices().rev().take(MOST / 2).last().map_or(caret, |(i, _)| i);
    shown(text, before)
}

/// The byte of `text` whose place is nearest to `x` px from its start. Few of the places are measured: they grow along the text.
pub fn nearest(text: &str, x: f32, width: &mut dyn FnMut(&str) -> f32) -> usize {
    let text = head(text);
    let at: alloc::vec::Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    // The first place not left of `x`.
    let k = at.partition_point(|&i| width(&text[..i]) < x);
    let mut best = (0, f32::MAX);
    for &i in &at[k.saturating_sub(2)..(k + 2).min(at.len())] {
        let d = (width(&text[..i]) - x).abs();
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}
