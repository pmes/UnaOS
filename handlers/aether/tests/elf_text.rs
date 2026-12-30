// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): AETHER.ELF's text (`unaos/crates/user-aether/src/txt.rs`, the file itself) on the host, its system calls
//! answered here: whatever a page does with its fonts and its allowance, the address bar's text is drawn.
#![allow(dead_code)]
extern crate alloc;
// The names txt.rs has for its other crates.
extern crate self as font8x8;
extern crate self as una_abi;
extern crate self as vein_ring3;
#[path = "../../../unaos/crates/user-aether/src/txt.rs"]
mod txt;
#[path = "../../../unaos/crates/user-aether/src/elide.rs"]
mod elide;

use layout_core::FontSel;
use std::sync::atomic::{AtomicU64, Ordering};
use txt::{Fonts, Part};

pub const ENOENT: i64 = -2;
pub mod legacy {
    pub static BASIC_LEGACY: [[u8; 8]; 128] = [[0; 8]; 128];
}
pub mod files {
    /// Noto Sans stands for the regular face, which is all that is there.
    pub fn read_whole(path: &[u8], _: usize) -> Result<Vec<u8>, i64> {
        if path != b"/system/fonts/DejaVuSans.ttf" {
            return Err(super::ENOENT);
        }
        Ok(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/noto-sans/NotoSans-Variable.ttf")).unwrap())
    }
}
static NOW: AtomicU64 = AtomicU64::new(1);
thread_local!(static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) });
fn now_ms() -> u64 {
    CLOCK.with(|c| c.get()).unwrap_or_else(|| NOW.load(Ordering::Relaxed))
}

const URL: &str = "https://example.com/where-am-i?q=1";
fn ink(t: &mut txt::Txt, s: &str, size: f32) -> Vec<(i32, i32, u8)> {
    let mut px = Vec::new();
    t.draw(0.0, 100.0, s, FontSel::default(), size, 0, &mut |x, y, a| px.push((x, y, a)));
    px
}
/// The review's page: large letters laid over each other, each larger than the cache keeps, until its allowance is gone.
fn page(fonts: &Fonts) -> usize {
    let mut blank = 0;
    for k in 0..120 {
        blank += ink(&mut fonts.0.borrow_mut(), ["A", "W", "M", "Q", "B"][k % 5], 1900.0 + (k % 7) as f32).is_empty() as usize;
    }
    blank
}

#[test]
fn a_page_cannot_blank_the_address() {
    let (t, why) = txt::load();
    assert!(why.is_none());
    let whole = ink(&mut Fonts::new(txt::load().0).ui(), URL, 13.0);
    assert!(whole.len() > 500);
    let fonts = Fonts::new(t);
    for paint in 0..4 {
        let blank = fonts.part(Part::Paint, || {
            let blank = page(&fonts);
            // The same words asked of the page's engine now are blank: its allowance is gone.
            assert!(paint > 0 || ink(&mut fonts.0.borrow_mut(), URL, 13.0).is_empty());
            blank
        });
        assert!(paint > 0 || blank > 0, "the page did not spend its allowance");
        // Titles the pages chose spend theirs.
        fonts.part(Part::Names, || {
            for k in 0..300 {
                ink(&mut fonts.ui(), &format!("{k} \u{416}\u{3a9}{}", char::from_u32(0x100 + k % 400).unwrap()), 600.0 + (k % 50) as f32);
            }
        });
        assert!(fonts.part(Part::Bar, || ink(&mut fonts.ui(), URL, 13.0)) == whole, "paint {paint}: the address is not all there");
        NOW.fetch_add(16, Ordering::Relaxed);
    }
    assert!(fonts.owed_paint());
}

/// The browser's own text is asked of its own engine everywhere.
#[test]
fn the_bar_never_asks_the_pages_engine() {
    let chrome = include_str!("../../../unaos/crates/user-aether/src/chrome.rs");
    assert!(!chrome.contains("fonts.0") && chrome.contains("Part::Bar"));
    let paint = include_str!("../../../unaos/crates/user-aether/src/paint.rs");
    let status = &paint[paint.find("pub fn status(").unwrap()..];
    assert!(!status[..status.find("\n}\n").unwrap()].contains("fonts.0"));
}

/// F35: the status line and the titles have a share each. One that is spent has the window painted again after two seconds, not at once,
/// however many paints there are, and the other's words are there.
#[test]
fn a_spent_share_does_not_repaint_without_end() {
    let fonts = Fonts::new(txt::load().0);
    let start = 1 << 40;
    let mut asked = 0;
    for ms in (0..20_000u64).step_by(16) {
        CLOCK.with(|c| c.set(Some(start + ms)));
        if ms == 0 || fonts.owed_paint() {
            asked += 1;
            fonts.part(Part::Status, || {
                for k in 0..40 {
                    ink(&mut fonts.ui(), ["A", "W", "M", "Q", "B"][k % 5], 1900.0 + (k % 7) as f32);
                }
            });
            assert!(!fonts.part(Part::Names, || ink(&mut fonts.ui(), "A title", 13.0)).is_empty());
        }
    }
    CLOCK.with(|c| c.set(None));
    println!("{asked} paints in 20 s");
    assert!((2..=11).contains(&asked), "{asked}");
}

/// F36: of a link, an address or a title of any length no more is shaped than a window can show.
#[test]
fn a_long_text_is_shaped_no_further_than_it_shows() {
    let long: String = "https://example.com/".chars().chain((0..5_000_000u32).map(|k| char::from(b'a' + (k * 7 % 26) as u8))).chain("/end".chars()).collect();
    let fonts = Fonts::new(txt::load().0);
    let (asked, calls) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    let mut width = |s: &str| {
        asked.set(asked.get() + s.chars().count());
        calls.set(calls.get() + 1);
        fonts.ui().measure(s, FontSel::default(), 13.0)
    };
    let t = elide::middle(&long, 600.0, &mut width);
    assert!(t.starts_with("https://example.com/") && t.ends_with("/end") && t.contains('\u{2026}'));
    assert!((560.0..=600.0).contains(&width(&t)), "{t}");
    assert_eq!(elide::middle(URL, 600.0, &mut width), URL);
    assert!(elide::middle("\u{416}\u{416}\u{416}", 1.0, &mut width).chars().count() == 1);
    // The field: the caret anywhere, the part around it, and a click into it.
    let mut from = 0;
    for caret in [0, 500, 1023, 1024, 5000, 4990, 4000, long.len() / 2, long.len(), long.len() - 3, 0] {
        let (a, b) = elide::window(&long, from, caret);
        assert!(a <= caret && caret <= b && b - a <= elide::MOST, "{caret}: {a}..{b}");
        assert!((a == 0 || a < caret) && (b == long.len() || caret < b));
        assert_eq!(elide::window(&long, a, caret), (a, b), "it stays");
        assert_eq!(elide::shown(&long, a), (a, b));
        from = a;
    }
    elide::nearest(&long, 300.0, &mut width);
    println!("{} characters measured in {} calls", asked.get(), calls.get());
    assert!(asked.get() < 40_000);
    // Text of more than a byte a character, cut anywhere.
    let wide = "\u{416}\u{4e2d}a".repeat(2000);
    for i in 0..40 {
        let (a, b) = elide::window(&wide, i * 7, i * 211);
        assert!(wide.is_char_boundary(a) && wide.is_char_boundary(b));
    }
    // The place a click finds is the one that measuring every place finds.
    let short = "https://example.com/AVATAR/fi?q=To, W.";
    for x in 0..300 {
        let x = x as f32;
        let all = (0..=short.len()).min_by(|&a, &b| (width(&short[..a]) - x).abs().total_cmp(&(width(&short[..b]) - x).abs())).unwrap();
        assert_eq!(elide::nearest(short, x, &mut width), all, "{x}");
    }
}

/// F40: what is shown of an address: never the user-info, always the scheme and the whole host, or its end.
#[test]
fn an_address_shows_whose_it_is() {
    let fonts = Fonts::new(txt::load().0);
    let show = |s: &str, base: Option<&str>, w: f32| {
        let t = elide::address(s, base, w, &mut |s| fonts.ui().measure(s, FontSel::default(), 13.0));
        let wide = fonts.ui().measure(&t, FontSel::default(), 13.0);
        assert!(wide <= w && t.chars().count() <= elide::MOST + 32, "{wide} px of {w}: {t}");
        t
    };
    let x = "x".repeat(5000);
    let login = "/accounts/login";
    // What fits is whole, and a long path loses its middle.
    assert_eq!(show(URL, None, 600.0), URL);
    let t = show(&format!("https://bank.example/{x}"), None, 300.0);
    assert!(t.starts_with("https://bank.example/xx") && t.contains("x\u{2026}x"), "{t}");
    // User-info, of any length, with a path of any length, an `@` in it, and in every spelling the parser takes.
    for said in ["https://bank.example-X@evil.example/", "https:bank.example-X@evil.example/", "HTTPS:\\\\bank.example-X@evil.example\\", " ht\ttps:/\n/bank.example@X@evil.example/", "https://bank.example:X@evil.example:443/"] {
        for rest in [String::new(), format!("{x}{login}"), format!("{x}@bank.example{login}"), format!("?{x}#@{login}"), format!("{}{login}", "x".repeat(100_000))] {
            for user in ["", "x", &x] {
                let t = show(&(said.replace('X', user) + &rest), None, 300.0);
                assert!(t.starts_with("https://evil.example/"), "{said} {t}");
                assert!(rest.is_empty() && t == "https://evil.example/" || t.contains('\u{2026}') && (t.ends_with("login") || t.ends_with('x')), "{t}");
            }
        }
    }
    // A host of 300 characters, and one that is only wider than the place: its end, from a dot on.
    let long = format!("{}evil.example", "accounts.bank.example.".repeat(13));
    assert!(long.len() > 290);
    for (host, w) in [(long.as_str(), 300.0), ("accounts.bank.example.evil.example", 180.0), ("accounts.bank.example.evil.example", 100.0)] {
        for rest in ["", "/", login, &format!("/{x}")] {
            let t = show(&format!("https://{host}{rest}"), None, w);
            assert!(t.starts_with("\u{2026}.") && t.ends_with(".evil.example"), "{t}");
        }
    }
    let t = show(&format!("https://{long}:8443/"), None, 300.0);
    assert!(t.ends_with(".evil.example:8443"), "{t}");
    // A label too wide for any place is not shown at all.
    assert_eq!(show(&format!("https://{}.example/", "a".repeat(900)), None, 200.0), "\u{2026}");
    // Another alphabet: as the parser writes it, which is what the address field showed before.
    let t = show("https://b\u{fc}cher.example/\u{fc}", None, 600.0);
    assert_eq!(t, "https://xn--bcher-kva.example/%C3%BC");
    assert_eq!(show("https://xn--bcher-kva.example/", None, 600.0), "https://xn--bcher-kva.example/");
    // Right to left, and the characters that turn text around: in the path as percent signs, and the host stands.
    let t = show("https://evil.example/\u{202e}elpmaxe.knab//:sptth/\u{5d0}\u{5d1}", None, 600.0);
    assert!(t.starts_with("https://evil.example/%E2%80%AEelpmaxe") && t.is_ascii(), "{t}");
    // `data:` and `file:` have no host to show.
    let t = show(&format!("data:text/html,https://bank.example/{}", x.repeat(200)), None, 300.0);
    assert!(t.starts_with("data:text/html,") && t.contains('\u{2026}'), "{t}");
    assert_eq!(show("data:text/plain,a@b", None, 600.0), "data:text/plain,a@b");
    assert_eq!(show("file:///system/doc/a b@c#d.html", None, 600.0), "file:///system/doc/a b@c#d.html");
    let t = show(&format!("file:///system/{x}/end.html"), None, 300.0);
    assert!(t.starts_with("file:///system/x") && t.ends_with("/end.html"), "{t}");
    // A link counts from its page.
    assert_eq!(show("keys.html", Some("file:///system/doc/welcome.html"), 600.0), "file:///system/doc/keys.html");
    assert_eq!(show("//u@evil.example/a", Some("https://bank.example/b"), 600.0), "https://evil.example/a");
    assert_eq!(show("../c?d", Some("https://me@bank.example/a/b"), 600.0), "https://bank.example/c?d");
    // What is no address is plain text.
    assert_eq!(show("https://exa mple/", None, 600.0), "https://exa mple/");
    let t = show(&format!("no address {x} end"), None, 300.0);
    assert!(t.starts_with("no address xx") && t.ends_with("x\u{2026}"), "{t}");
    // Five megabytes of user-info: read through once, shaped not at all.
    let vast = format!("https://{}@evil.example{login}", "x".repeat(5_000_000));
    let t0 = std::time::Instant::now();
    assert_eq!(show(&vast, None, 600.0), "https://evil.example/accounts/login");
    println!("5 MB of user-info: {} ms", t0.elapsed().as_millis());
    // For a line of a page: all of it, but the user-info.
    assert_eq!(elide::address_text("https://u:p@evil.example/a?b"), "https://evil.example/a?b");
}

/// What is left out before an address is parsed never touches its host.
#[test]
fn a_shortened_address_has_the_same_host() {
    let bits = ["https:", "http:", "foo:", "ht\ttp:", "/", "//", "\\", "@", ":", "?", "#", "a.example", "evil.example", "b", " ", "\n", "data:", "81", "xxxxxxxxxxxxxxxxxxxx"];
    let mut r = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        (r >> 20) as usize % n
    };
    let mut parsed = 0;
    for _ in 0..20_000 {
        let mut s: String = (0..next(9)).map(|_| bits[next(bits.len())]).collect();
        s += &["/", "?", "#", "x", "@"][next(5)].repeat(1 + next(2));
        s += &"y".repeat(2100 + next(300));
        s += ["", "@bank.example/", "/@c", ":80"][next(4)];
        let base = [None, Some("https://page.example/p")][next(2)];
        let t = elide::address(&s, base, 1e9, &mut |s| s.len() as f32);
        let Ok(u) = html_core::url::Url::parse_str_with_base(&s, base) else { continue };
        let Some(_) = u.host().filter(|_| u.scheme() != "file" && u.scheme().len() <= 16) else { continue };
        parsed += 1;
        let host = u.host_str();
        let whole = format!("{}://{host}", u.scheme());
        assert!(host.len() > 1000 || t.starts_with(&whole) && !t[whole.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '.' || c == '@'), "{s:?}: {t}");
    }
    println!("{parsed} addresses");
    assert!(parsed > 5000);
}

/// F42: a registrable domain is shown whole or not at all, in any width; the path goes first, then the scheme, then the labels before it.
#[test]
fn a_registrable_domain_is_whole_or_not_there() {
    let fonts = Fonts::new(txt::load().0);
    let mut width = |s: &str| fonts.ui().measure(s, FontSel::default(), 11.0);
    let mut show = |s: &str, w: f32| elide::address(s, None, w, &mut width);
    // The address field with all its buttons has 114 px, a tab at the top 92.
    for (s, field) in [
        ("https://notmybank.com/login", "notmybank.com"),
        ("https://signin.bank.com/login", "signin.bank.com"),
        ("https://wwwwebay.com/login", "wwwwebay.com"),
        ("https://login.ebay.com/login", "login.ebay.com"),
        ("http://a.very.long.name.evilbank.co.uk/", "\u{2026}.evilbank.co.uk"),
        ("https://the-shop-of-notmybank.com/login", "\u{2026}"),
        ("https://notmybank.com:99999/login", "\u{2026}"),
    ] {
        assert_eq!(show(s, 114.0), field, "{s}");
    }
    let sixty = format!("{}.com", "a-bank.".replace('.', "-").repeat(8));
    assert_eq!(sixty.len(), 60);
    assert_eq!(show(&format!("https://www.{sixty}/login"), 200.0), "\u{2026}");
    for (host, own) in [
        ("notmybank.com", "notmybank.com"),
        ("signin.bank.com", "bank.com"),
        ("a.b.c.d.evilbank.co.uk", "evilbank.co.uk"),
        ("bank.com.someone.github.io", "someone.github.io"),
        ("192.168.10.20", "192.168.10.20"),
        ("[2001:db8::1:2:3]", "[2001:db8::1:2:3]"),
        ("localhost", "localhost"),
        ("www.bank.com.", "bank.com."),
        ("secure.xn--bcher-kva.example", "xn--bcher-kva.example"),
        (&sixty, &sixty),
    ] {
        for port in ["", ":8443"] {
            for path in ["/", "/accounts/login"] {
                let (whole, own) = (format!("{host}{port}"), format!("{own}{port}"));
                let mut before = 0;
                for w in 0..500 {
                    let t = show(&format!("https://{whole}{path}"), w as f32);
                    // The forms, from the narrowest on.
                    let form = if t == "\u{2026}" {
                        0
                    } else if t.strip_prefix('\u{2026}').is_some_and(|e| e.starts_with('.') && whole.ends_with(e) && e.ends_with(&format!(".{own}"))) {
                        1
                    } else if t == whole {
                        2
                    } else {
                        assert!(t.starts_with(&format!("https://{whole}")), "{w}: {t}");
                        3
                    };
                    assert!(form >= before, "{w}: {t}");
                    before = form;
                }
            }
        }
    }
}

/// F43: a host no name can have is not parsed, a long user-info is not either, and one address is taken apart one time.
#[test]
fn a_long_host_does_not_hold_the_browser() {
    let mut width = |s: &str| s.chars().count() as f32;
    let cjk: String = (0..90_000u32).filter_map(|i| char::from_u32(if i < 20_000 { 0x4e00 + i } else { 0x20000 + i % 40_000 })).collect();
    let long = "https: address too long to show";
    let t0 = std::time::Instant::now();
    assert_eq!(elide::address(&format!("https://{cjk}.example/"), None, 600.0, &mut width), long);
    assert_eq!(elide::address(&format!("//u@{cjk}.example/a"), Some("https://page.example/"), 600.0, &mut width), long);
    assert_eq!(elide::address(&format!("https:{cjk}@{cjk}.example/a"), None, 600.0, &mut width), long);
    assert_eq!(elide::address("a", Some(&format!("https://{cjk}.example/")), 600.0, &mut width), long);
    assert_eq!(elide::address(&format!("file://{cjk}/a"), Some("file:///a"), 600.0, &mut width), "file: address too long to show");
    assert_eq!(elide::address(&format!("https://{cjk}@evil.example/a"), None, 600.0, &mut width), "https://evil.example/a");
    // A long name of a file next to the page is no host.
    let name = "a".repeat(2000);
    for s in [name.clone(), format!("https:{name}")] {
        let t = elide::address(&s, Some("https://page.example/b"), 600.0, &mut width);
        assert!(t.starts_with("https://page.example/aaa") && t.ends_with("aaa"), "{t}");
    }
    // A path that leads up from far away: where to is not said.
    let up = format!("https://a.example/{}{}/evil", "b/".repeat(50_000), "../".repeat(50_000));
    assert_eq!(elide::address(&up, None, 600.0, &mut width), "https://a.example/\u{2026}");
    println!("long hosts: {} ms", t0.elapsed().as_millis());
    // Kept: 1,000 paints of a link of 1 MB, with tabs beside it.
    let kept = elide::Addresses::default();
    let link = format!("https://evil.example/{}", "\u{4e2d}".repeat(350_000));
    let tabs: Vec<String> = (0..20).map(|k| format!("https://u@tab{k}.example/")).collect();
    let once = std::time::Instant::now();
    let first = kept.show(&link, None, 60.0, &mut width);
    let once = once.elapsed();
    for k in 0..1000 {
        assert_eq!(kept.show(&link, None, 60.0, &mut width), first);
        assert_eq!(kept.show(&tabs[k % 20], None, 60.0, &mut width), format!("https://tab{}.example/", k % 20));
    }
    println!("1 MB: {} us", once.as_micros());
    // The same text from another page is another address.
    assert_eq!(kept.show("x", Some("https://a.example/"), 60.0, &mut width), "https://a.example/x");
    assert_eq!(kept.show("x", Some("https://b.example/"), 60.0, &mut width), "https://b.example/x");
}

/// F44, F45: a file's address leads where it says; and no form shows a user-info or a character that turns the text around.
#[test]
fn no_form_of_an_address_deceives() {
    let mut width = |s: &str| s.chars().count() as f32;
    let mut show = |s: &str, base: Option<&str>| elide::address(s, base, 600.0, &mut width);
    let page = Some("file:///system/doc/welcome.html");
    for base in [None, page] {
        assert_eq!(show("file:///system/doc/keys.html/../../../home/u/x.html", base), "file:///home/u/x.html");
        assert_eq!(show("file:///a/./b/..", base), "file:///a/");
        assert_eq!(show("file:///\u{202e}lmth.elpmaxe.knab//:sptth", base), "file:///%E2%80%AElmth.elpmaxe.knab//:sptth");
    }
    assert_eq!(show("file:///system/doc/%2e%2e/%2E%2e/home/u/x.html", page), "file:///home/u/x.html");
    assert_eq!(show("file:///system/doc/%2e%2e%2f%2e%2e%2fhome/u", page), "file:///home/u");
    assert_eq!(show("../%E2%80%AEx y", page), "file:///system/%E2%80%AEx y");
    for (s, want) in [
        ("https://bank.example@evil.example:99999/", "https://evil.example:99999/"),
        ("https://bank.example@evil.example:99999", "https://evil.example:99999"),
        ("https:bank.example@a@evil.example:99999/@b", "https:evil.example:99999/@b"),
        ("https://evil.example:99999\\@bank.example/", "https://evil.example:99999/@bank.example/"),
        ("foo://bank.example\\@evil.example:99999/", "foo://evil.example:99999/"),
        ("bank.example@evil.example/x", "evil.example/x"),
        ("https://exa mple/\u{202e}\u{200b}", "https://exa mple/%E2%80%AE%E2%80%8B"),
        ("view-source:https://bank.example@evil.example/", "view-source:https://evil.example/"),
        ("VIEW-source: https://bank.example@evil.example:99999/", "view-source:https://evil.example:99999/"),
        ("blob:https://bank.example@evil.example/1-2", "blob:https://evil.example/1-2"),
        ("blob:view-source:https:bank.example@evil.example/", "blob:view-source:https://evil.example/"),
        ("jar:http://bank.example@evil.example/", "jar:http://evil.example/"),
        ("jar:ftp://bank.example@evil.example/", "jar:ftp://evil.example/"),
        ("x:ws:bank.example@evil.example/", "x:ws://evil.example/"),
        ("x:y://bank.example@evil.example/", "x:y://evil.example/"),
        ("jar:FTP://bank.example@evil.example:99999/", "jar:FTP://evil.example:99999/"),
        ("x:jar:view-source: wss:\\\\bank.example@evil.example/", "x:jar:view-source:wss://evil.example/"),
        ("a:b:c:d:e:f:g:h:i:https://bank.example@evil.example/", "a:b:c:d:\u{2026}"),
        ("a:b:c", "a:b:c"),
        ("data:https://bank.example@evil.example/", "data:https://evil.example/"),
        ("mailto:me@bank.example", "mailto:me@bank.example"),
    ] {
        for base in [None, Some("https://page.example/")] {
            if base.is_some() && !s.contains(':') || s.starts_with("https:b") && base.is_some() {
                continue; // a file beside the page
            }
            assert_eq!(show(s, base), want, "{s}");
        }
    }
    assert_eq!(show("https:http://bank.example@evil.example/", Some("https://page.example/")), "https://page.example/http://bank.example@evil.example/");
    assert_eq!(show(&"blob:".repeat(100_000), None), "blob:blob:blob:blob:\u{2026}");
    let long = format!("view-source:https://{}@evil.example/", "x".repeat(100_000));
    assert_eq!(show(&long, None), "view-source:https://evil.example/");
}

/// F48: a host with an empty label is one piece. F49: an address that does not parse costs its start, and is kept beside the others.
#[test]
fn an_odd_address_is_cheap_and_whole() {
    let mut width = |s: &str| s.chars().count() as f32;
    for w in 0..60 {
        let host = "signin.the-bank-of-example.com..";
        let t = elide::address(&format!("https://{host}/"), None, w as f32, &mut width);
        assert!(t == "\u{2026}" || t == host || t.starts_with(&format!("https://{host}")), "{w}: {t}");
        let t = elide::address("foo://www.a.EVIL.CO.UK/", None, w as f32, &mut width);
        assert!(t == "\u{2026}" || t.trim_end_matches('/').ends_with("EVIL.CO.UK"), "{w}: {t}");
    }
    let hidden = "\u{200b}".repeat(1_390_000);
    let vast = format!("https://x:99999/{hidden}");
    let kept = elide::Addresses::default();
    let tabs: Vec<String> = (0..20).map(|k| format!("http://tab{k}.example/")).collect();
    let t0 = std::time::Instant::now();
    let first = kept.show(&vast, None, 1e9, &mut width);
    let once = t0.elapsed();
    assert!(first.starts_with("https://x:99999/%E2%80%8B%E2") || first == "\u{2026}", "{first}");
    let t0 = std::time::Instant::now();
    for k in 0..200 {
        assert_eq!(kept.show(&vast, None, 1e9, &mut width), first);
        kept.show(&tabs[k % 20], None, 60.0, &mut width);
    }
    println!("4 MB that do not parse: {} us, then {} us", once.as_micros(), t0.elapsed().as_micros() / 200);
    // The user-info goes, however far away its end is.
    let far = format!("https://{}@evil.example:99999/a", "x".repeat(1_000_000));
    assert_eq!(elide::address(&far, None, 600.0, &mut width), "https://evil.example:99999/a");
}
