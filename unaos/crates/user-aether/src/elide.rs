// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): how much of a text the browser shows of its own is shaped. An address, a link or a title may be megabytes
//! long, and once begun a text is shaped to its end; no more than [`MOST`] characters of one are shaped. The whole stays where it is
//! kept. `width` measures a text, in px.
//!
//! [`address`] is the one way the browser shows an address or a link's target that is not being edited.

use alloc::borrow::Cow;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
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

/// A host written longer than this is not parsed to be shown: no such name can be looked up, and to write one in ASCII takes time that
/// grows with the square of its length.
const HOST: usize = 1024;
/// What is said of it, after the scheme.
pub const TOO_LONG: &str = "address too long to show";
/// Of what follows the host no more bytes than this are parsed.
const TAIL: usize = 64 << 10;

/// An address, or a link's target (`base`: the page's address, which it may be relative to), as the browser shows it in `w` px:
/// never the user-info; the scheme and the whole host with its port; what does not fit is taken out of the middle of the path, query and
/// fragment. The host is as the parser writes it and the network is asked for (`xn--` stays).
///
/// A host too wide for that loses whole labels from its left, and never one of its registrable domain (`psl_core`; an IP address is one
/// piece). Then the scheme goes. What stands in front says what is missing: `https://….` or `….` labels, `…//` the scheme alone, and
/// `[…]` a part of the registrable domain itself, which is then cut at its left.
///
/// What does not parse is shown as plain text, without what would be its user-info.
pub fn address(s: &str, base: Option<&str>, w: f32, width: &mut dyn FnMut(&str) -> f32) -> String {
    Address::of(s, base).show(w, width)
}

/// [`address`] for a page's text, which is laid out in lines: all of one that is not long.
pub fn address_text(s: &str) -> String {
    address(s, None, 0.0, &mut |_| 0.0)
}

/// The addresses shown lately, taken apart: the header and the status line are painted again and again.
#[derive(Default)]
pub struct Addresses(RefCell<Vec<(String, Option<String>, Rc<Address>)>>);

impl Addresses {
    /// More than the tabs a window shows.
    const KEPT: usize = 32;
    /// Bytes of addresses, but for the last one.
    const BYTES: usize = 1 << 20;

    /// [`address`].
    pub fn show(&self, s: &str, base: Option<&str>, w: f32, width: &mut dyn FnMut(&str) -> f32) -> String {
        self.get(s, base).show(w, width)
    }
    /// [`address_text`].
    pub fn text(&self, s: &str) -> String {
        self.show(s, None, 0.0, &mut |_| 0.0)
    }
    fn get(&self, s: &str, base: Option<&str>) -> Rc<Address> {
        let mut kept = self.0.borrow_mut();
        if let Some(i) = kept.iter().position(|(a, b, _)| a == s && b.as_deref() == base) {
            kept[..=i].rotate_right(1);
            return kept[0].2.clone();
        }
        let a = Rc::new(Address::of(s, base));
        kept.insert(0, (String::from(s), base.map(String::from), a.clone()));
        let mut bytes = 0;
        let mut n = 0;
        kept.retain(|(a, b, _)| {
            bytes += a.len() + b.as_ref().map_or(0, |b| b.len());
            n += 1;
            n == 1 || n <= Self::KEPT && bytes <= Self::BYTES
        });
        a
    }
}

struct Address {
    /// With its `:` or `://`, and with what is wrapped around the address (`blob:`).
    scheme: String,
    /// With its port.
    host: String,
    /// The length of the host without the port.
    name: usize,
    /// All of what is no address.
    rest: String,
    /// Some of the rest was left out.
    cut: bool,
}

impl Address {
    fn show(&self, w: f32, width: &mut dyn FnMut(&str) -> f32) -> String {
        let origin = alloc::format!("{}{}", self.scheme, self.host);
        let short = head(&origin).len() == origin.len();
        if short && !self.cut && head(&self.rest).len() == self.rest.len() {
            let whole = alloc::format!("{origin}{}", self.rest);
            if width(&whole) <= w {
                return whole;
            }
        }
        if self.host.is_empty() || short && width(&alloc::format!("{origin}/\u{2026}")) <= w {
            return ends(&origin, &self.rest, 1, w, width);
        }
        if short && width(&origin) <= w {
            return origin;
        }
        let host = self.host.as_str();
        let own = registrable(&host[..self.name]);
        // The places the host may be cut at, the shortest end first.
        let dots: Vec<usize> = host[..own].char_indices().rev().filter(|&(i, c)| c == '.' && i > 0 && host.len() - i <= MOST).map(|(i, _)| i).collect();
        let labels = |before: &str, after: &str, width: &mut dyn FnMut(&str) -> f32| {
            let show = |n: usize| alloc::format!("{before}\u{2026}{}{after}", &host[dots[n - 1]..]);
            let n = if dots.is_empty() { 0 } else { most(1, dots.len() + 1, &mut |n| width(&show(n)) <= w) };
            Some(n).filter(|&n| n > 0).map(show).filter(|t| width(t) <= w)
        };
        let after = if self.rest.len() > 1 { "/\u{2026}" } else { "" };
        if let Some(t) = labels(&self.scheme, after, width).or_else(|| labels(&self.scheme, "", width)) {
            return t;
        }
        let whole = alloc::format!("\u{2026}//{host}");
        if head(&whole).len() == whole.len() && width(&whole) <= w {
            return whole;
        }
        if let Some(t) = labels("", "", width) {
            return t;
        }
        let end = &host[own..];
        let cut = |n: usize| alloc::format!("[\u{2026}]{}", &end[end.char_indices().rev().take(n).last().map_or(end.len(), |(i, _)| i)..]);
        cut(most(0, end.chars().take(MOST).count() + 1, &mut |n| width(&cut(n)) <= w))
    }

    fn of(s: &str, base: Option<&str>) -> Address {
        // The browser's own name for a file (`chrome::url_of`): the path is the volume's, not percent-encoded. A link has a base.
        if let Some(path) = s.strip_prefix("file://").filter(|p| p.starts_with('/') && base.is_none()) {
            let (path, cut) = tail(path);
            return Address::hostless(String::from("file://"), escaped(&volume_path(&path)), cut);
        }
        // As the parser starts.
        let mut s: Cow<str> = Cow::Borrowed(s.trim_matches(|c: char| c <= ' '));
        if s.contains(['\t', '\n', '\r']) {
            s = Cow::Owned(s.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect());
        }
        // An address inside another.
        let (mut around, mut base) = (String::new(), base);
        for n in 0.. {
            let Some(c) = scheme(&s).filter(|&c| wraps(&s[..c], &s[c + 1..])) else { break };
            around.push_str(&short_scheme(&s[..c]));
            around.push(':');
            if n == 3 {
                return Address::hostless(around, String::from("\u{2026}"), false);
            }
            s = Cow::Owned(String::from(s[c + 1..].trim_start_matches(|c: char| c <= ' ')));
            base = None;
        }
        let mut a = Address::plain(&s, base);
        a.scheme.insert_str(0, &around);
        a
    }

    /// One that is not inside another.
    fn plain(s: &str, base: Option<&str>) -> Address {
        let own = scheme(s);
        let place = authority(s, base);
        let too_long = |s: &str, a: &(usize, usize)| {
            let host = &s[a.0..a.1];
            host.len() - host.rfind('@').map_or(0, |i| i + 1) > HOST
        };
        if place.as_ref().is_some_and(|a| too_long(s, a)) || base.is_some_and(|b| authority(b, None).is_some_and(|a| too_long(b, &a))) {
            let scheme = own.map(|c| &s[..c]).or_else(|| base.and_then(|b| scheme(b).map(|c| &b[..c]))).unwrap_or("");
            return Address::hostless(short_scheme(scheme) + ": ", String::from(TOO_LONG), false);
        }
        // The parser is not given the user-info, which may be long, but that there was one.
        let (start, end) = place.unwrap_or_else(|| own.map_or((0, 0), |c| (c + 1, c + 1)));
        let front = match s[start..end].rfind('@') {
            Some(i) => alloc::format!("{}x@{}", &s[..start], &s[start + i + 1..end]),
            None => String::from(&s[..end]),
        };
        let (rest, cut) = tail(&s[end..]);
        // Dots that lead upwards, in a part that is not parsed: where they lead is not said.
        let lost = cut && rest.len() == 1;
        let Ok(u) = Url::parse_str_with_base(&(front + &rest), base) else {
            return Address::hostless(String::new(), escaped(&no_user(s)), false);
        };
        let host = u.host_str();
        let mut scheme = short_scheme(u.scheme());
        scheme.push_str(if u.host().is_some() { "://" } else { ":" });
        let path = if u.scheme() == "file" { volume_path(&html_core::url::percent::percent_decode_str(&u.pathname())) } else { u.pathname() };
        let rest = if lost { String::from("/") } else { escaped(&alloc::format!("{path}{}{}", u.search(), u.hash())) };
        Address { scheme, name: u.hostname().len().min(host.len()), host, rest, cut }
    }

    fn hostless(scheme: String, rest: String, cut: bool) -> Address {
        Address { scheme, host: String::new(), name: 0, rest, cut }
    }
}

/// Where the registrable domain starts in `host`: 0 for an address of numbers, for one label, and for a public suffix itself.
fn registrable(host: &str) -> usize {
    psl_core::registrable_domain(host).map_or(0, |d| host.strip_suffix('.').unwrap_or(host).len() - d.len())
}

/// The place of the `:` after a scheme.
fn scheme(s: &str) -> Option<usize> {
    let c = s.bytes().position(|c| !(c.is_ascii_alphanumeric() || b"+-.".contains(&c)))?;
    (s.as_bytes()[c] == b':' && s.as_bytes()[0].is_ascii_alphabetic()).then_some(c)
}

fn short_scheme(s: &str) -> String {
    let mut o = s[..s.len().min(16)].to_ascii_lowercase(); // ASCII
    if s.len() > 16 {
        o.push('\u{2026}'); // nothing the browser opens
    }
    o
}

/// Whether what follows `scheme:` is an address of its own.
fn wraps(scheme: &str, inner: &str) -> bool {
    let is = |a: &str| scheme.eq_ignore_ascii_case(a);
    let inner = inner.trim_start_matches(|c: char| c <= ' ').as_bytes();
    is("blob") || is("view-source") || is("filesystem") || !html_core::url::is_special(&scheme.to_ascii_lowercase()) && !is("data") && !is("javascript") && !is("mailto") && inner.len() > 5 && inner[..4].eq_ignore_ascii_case(b"http") && matches!(&inner[4..6], [b':', _] | [b's' | b'S', b':'])
}

/// The user-info, host and port in `s` (without tabs and newlines), where the parser finds them. `None`: `s` has none of its own.
fn authority(s: &str, base: Option<&str>) -> Option<(usize, usize)> {
    let own = scheme(s).map(|c| &s[..c]);
    let its = base.and_then(|b| scheme(b).map(|c| &b[..c]));
    let kind = own.or(its)?.to_ascii_lowercase();
    let special = html_core::url::is_special(&kind);
    let net = special && kind != "file";
    let slash = |c: u8| c == b'/' || special && c == b'\\';
    let at = own.map_or(0, |o| o.len() + 1);
    let n = s.as_bytes()[at..].iter().take_while(|&&c| slash(c)).count();
    if n < 2 && !(net && own.is_some() && !its.is_some_and(|b| b.eq_ignore_ascii_case(&kind))) {
        return None;
    }
    let start = at + if net { n } else { 2 };
    let end = s.as_bytes()[start..].iter().position(|&c| slash(c) || matches!(c, b'/' | b'?' | b'#')).map_or(s.len(), |i| start + i);
    Some((start, end))
}

/// What follows a host, or the two ends of a long one, or `/` where the ends alone would lead elsewhere; and whether it was cut.
fn tail(s: &str) -> (Cow<'_, str>, bool) {
    if s.len() <= TAIL {
        return (Cow::Borrowed(s), false);
    }
    if s.contains("..") || s.contains("%2e") || s.contains("%2E") {
        return (Cow::Borrowed("/"), true);
    }
    let b = s.char_indices().rev().take(MOST).last().map_or(0, |(i, _)| i);
    (Cow::Owned(alloc::format!("{}{}", head(s), &s[b..])), true)
}

/// A volume's path without `.` and `..`.
fn volume_path(path: &str) -> String {
    let mut o: Vec<&str> = Vec::new();
    let mut last = "";
    for part in path.split('/').skip(1) {
        last = part;
        match part {
            "." => {}
            ".." => drop(o.pop()),
            _ => o.push(part),
        }
    }
    if matches!(last, "." | "..") {
        o.push("");
    }
    alloc::format!("/{}", o.join("/"))
}

/// `s`, which does not parse, without what stands before an `@` in its first part.
fn no_user(s: &str) -> String {
    let own = scheme(s);
    let end = s.find(['?', '#']).unwrap_or(s.len());
    // As in an address of the web, where `\` is `/`.
    let front = if own.is_none_or(|c| html_core::url::is_special(&s[..c].to_ascii_lowercase())) { s[..end].replace('\\', "/") } else { String::from(&s[..end]) };
    let at = own.map_or(0, |c| c + 1);
    let at = at + front[at..].bytes().take_while(|&c| c == b'/').count();
    let stop = front[at..].find('/').map_or(end, |i| at + i);
    let host = front[at..stop].rfind('@').map_or(at, |i| at + i + 1);
    alloc::format!("{}{}{}", &front[..at], &front[host..], &s[end..])
}

/// `s` with the characters that cannot be seen, or that turn the text around them, as percent signs.
fn escaped(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        let hidden = c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}');
        if hidden {
            for b in c.encode_utf8(&mut [0; 4]).bytes() {
                o.push_str(&alloc::format!("%{b:02X}"));
            }
        } else {
            o.push(c);
        }
    }
    o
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
    let at: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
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
