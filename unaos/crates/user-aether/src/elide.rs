// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): how much of a text the browser shows of its own is shaped. An address, a link or a title may be megabytes
//! long, and once begun a text is shaped to its end; no more than [`MOST`] characters of one are shaped. The whole stays where it is
//! kept. `width` measures a text, in px.
//!
//! [`address`] is the one way the browser shows an address or a link's target that is not being edited.

use alloc::borrow::Cow;
use alloc::string::String;
use html_core::url::Url;

/// More characters do not fit a window.
pub const MOST: usize = 1024;

/// The first [`MOST`] characters.
pub fn head(s: &str) -> &str {
    &s[..s.char_indices().nth(MOST).map_or(s.len(), |(i, _)| i)]
}

/// `s`, or its two ends around an ellipsis, as much of them as `w` px hold. For a text that is no address.
pub fn middle<'a>(s: &'a str, w: f32, width: &mut dyn FnMut(&str) -> f32) -> Cow<'a, str> {
    if head(s).len() == s.len() && width(s) <= w {
        return Cow::Borrowed(s);
    }
    Cow::Owned(ends("", s, 0, w, width))
}

/// `before` whole, then `least` or more characters of `s` with an ellipsis in their middle.
fn ends(before: &str, s: &str, least: usize, w: f32, width: &mut dyn FnMut(&str) -> f32) -> String {
    let cut = |n: usize| {
        let a = s.char_indices().nth(n.div_ceil(2)).map_or(s.len(), |(i, _)| i);
        let b = s.char_indices().rev().take(n / 2).last().map_or(s.len(), |(i, _)| i);
        let mut t = String::from(before);
        t.push_str(&s[..a]);
        t.push('\u{2026}');
        t.push_str(&s[b.max(a)..]);
        t
    };
    cut(most(least, s.chars().take(MOST).count(), &mut |n| width(&cut(n)) <= w))
}

/// The largest of `lo..hi` that `fits`; `lo` when none does.
fn most(mut lo: usize, mut hi: usize, fits: &mut dyn FnMut(usize) -> bool) -> usize {
    while lo + 1 < hi {
        let n = (lo + hi) / 2;
        if fits(n) {
            lo = n;
        } else {
            hi = n;
        }
    }
    lo
}

/// An address, or a link's target (`base`: the page's address, which it may be relative to), as the browser shows it in `w` px:
/// never the user-info; always the scheme and the whole host with its port; what does not fit is taken out of the middle of the path,
/// query and fragment. Of a host that is itself too wide the end is shown, from a dot on, because whose it is stands there; never its
/// start alone. The host is as the parser writes it and the network is asked for (`xn--` stays). What does not parse is no address
/// and shown as plain text ([`middle`]).
pub fn address(s: &str, base: Option<&str>, w: f32, width: &mut dyn FnMut(&str) -> f32) -> String {
    let Some(a) = Address::of(s, base) else { return middle(s, w, width).into_owned() };
    let origin = alloc::format!("{}{}", a.scheme, a.host);
    let short = head(&origin).len() == origin.len();
    if short && !a.cut && head(&a.rest).len() == a.rest.len() {
        let whole = alloc::format!("{origin}{}", a.rest);
        if width(&whole) <= w {
            return whole;
        }
    }
    if a.host.is_empty() || short && width(&alloc::format!("{origin}/\u{2026}")) <= w {
        return ends(&origin, &a.rest, 1, w, width);
    }
    if short && width(&origin) <= w {
        return origin;
    }
    // The end of the host, and whether something follows it.
    for after in [if a.rest.len() > 1 { "/\u{2026}" } else { "" }, ""] {
        let from = |n: usize| &a.host[a.host.char_indices().rev().take(n).last().map_or(a.host.len(), |(i, _)| i)..];
        let show = |end: &str| alloc::format!("{}\u{2026}{end}{after}", a.scheme);
        let end = from(most(0, a.host.chars().rev().take(MOST).count() + 1, &mut |n| width(&show(from(n))) <= w));
        // From a dot on, when two labels are left then.
        let whole = end.find('.').map(|i| &end[i..]).filter(|e| e[1..].trim_end_matches('.').contains('.'));
        if !end.is_empty() {
            return show(whole.unwrap_or(end));
        }
    }
    alloc::format!("{}\u{2026}", a.scheme)
}

/// [`address`] for a page's text, which is laid out in lines: all of one that is not long.
pub fn address_text(s: &str) -> String {
    address(s, None, 0.0, &mut |_| 0.0)
}

struct Address {
    /// With its `:` or `://`.
    scheme: String,
    /// With its port.
    host: String,
    rest: String,
    /// Some of the rest was left out.
    cut: bool,
}

impl Address {
    fn of(s: &str, base: Option<&str>) -> Option<Address> {
        // A file's address as the browser writes it (`chrome::url_of`): the path is the volume's own, not percent-encoded.
        if let Some(path) = s.strip_prefix("file://").filter(|p| p.starts_with('/')) {
            let (rest, cut) = without_middle(path, 0);
            return Some(Address { scheme: String::from("file://"), host: String::new(), rest: rest.into_owned(), cut });
        }
        let (s, cut) = without_middle(s, authority_end(s));
        let u = Url::parse_str_with_base(&s, base).ok()?;
        let mut scheme = String::from(u.scheme());
        if scheme.len() > 16 {
            scheme.truncate(16); // ASCII, and nothing the browser opens
            scheme.push('\u{2026}');
        }
        scheme.push_str(if u.host().is_some() { "://" } else { ":" });
        Some(Address { scheme, host: u.host_str(), rest: alloc::format!("{}{}{}", u.pathname(), u.search(), u.hash()), cut })
    }
}

/// `s` without what is far from both ends of its part from byte `at` on, so that a megabyte is not parsed at every paint; and whether
/// something was left out.
fn without_middle(s: &str, at: usize) -> (Cow<'_, str>, bool) {
    let tail = &s[at..];
    let a = head(tail).len();
    let b = tail.char_indices().rev().take(MOST).last().map_or(0, |(i, _)| i);
    if b <= a {
        return (Cow::Borrowed(s), false);
    }
    (Cow::Owned(alloc::format!("{}{}", &s[..at + a], &tail[b..])), true)
}

/// A byte of `s` that no user-info, host or port reaches: at the end of its authority or after it. Late when in doubt.
fn authority_end(s: &str) -> usize {
    let b = s.as_bytes();
    let start = b.iter().position(|&c| c > b' ').unwrap_or(b.len());
    let colon = b[start..].iter().position(|&c| matches!(c, b':' | b'/' | b'\\' | b'?' | b'#')).map(|i| start + i).filter(|&i| b[i] == b':');
    let mut at = colon.map_or(start, |i| i + 1);
    if let Some(c) = colon {
        let scheme = &s[start..c];
        let plain = scheme.bytes().next().is_some_and(|c| c.is_ascii_alphabetic()) && scheme.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c));
        if plain && !html_core::url::is_special(&scheme.to_ascii_lowercase()) && b.get(at).is_some_and(|&c| c > b' ' && c != b'/') {
            return at; // `data:`, `javascript:`, `mailto:`: no authority
        }
    }
    while b.get(at).is_some_and(|&c| c <= b' ' || matches!(c, b'/' | b'\\')) {
        at += 1;
    }
    b[at..].iter().position(|&c| matches!(c, b'/' | b'?' | b'#')).map_or(b.len(), |i| at + i)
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

/// The byte of a field's whole text that a click `x` px from the start of the part shown from byte `from` on is nearest to.
pub fn place(text: &str, from: usize, x: f32, width: &mut dyn FnMut(&str) -> f32) -> usize {
    let (a, b) = shown(text, from);
    a + nearest(&text[a..b], x, width)
}
