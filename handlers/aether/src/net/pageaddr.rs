// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Aether, shared-core (R104). AETHER-ELF-FILE-REACH (LEDGER SR10590): how AETHER.ELF turns an address into what it
//! reads: std-free (core + alloc, html_core's URL), linked into `unaos/crates/user-aether/src/net.rs` by `#[path]` as fetchseq
//! is, so the tests below drive the bytes the image builds. MOVED from user-aether (main.rs `resolve`, net.rs `is_net`), not
//! copied.
//!
//! The rule itself is `security::reach::may_name`. It is asked of the address as the URL parser read it, never as the page
//! spelt it: the parser drops tabs, line ends and leading control characters, and lowers the scheme.

use alloc::string::String;

use super::fetchseq::is_net_scheme;
use crate::security::reach::{may_name, Road};

/// Whose address it is. Private: a caller names its road ([`link`], [`picture`], [`icon`], [`given`]), and the road says whose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Person,
    Page,
}

/// The http(s) URL or the volume path, and the fragment; or why not.
pub type To = Result<(String, Option<String>), &'static [u8]>;

/// A link of the page at `cur`, by the pointer or by Enter.
pub fn link(cur: &str, href: &str) -> To {
    resolve(cur, href, By::Page)
}

/// A picture or an image input of the page at `cur`.
pub fn picture(cur: &str, src: &str) -> To {
    resolve(cur, src, By::Page)
}

/// The icon of the page at `cur`.
pub fn icon(cur: &str, href: &str) -> To {
    resolve(cur, href, By::Page)
}

/// What the person typed in the address field, gave on the command line, or gave to a second launch, while `cur` is shown. It may
/// be a file. A program that hands over an address out of a document passes http and https alone (LUMEN.ELF `open_link`).
pub fn given(cur: &str, address: &str) -> To {
    resolve(cur, address, By::Person)
}

/// Whether a first launch opens its argument: an http(s) URL, a `file:` address, or a volume path (Quarry hands over the path of
/// the file the person opened).
pub fn opens_at_launch(arg: &str) -> bool {
    is_net(arg) || arg.starts_with('/') || html_core::url::Url::parse(arg).is_ok_and(|u| u.scheme() == "file")
}

/// An absolute http(s) URL (what `net::fetch` takes and what a network page's `path` is).
pub fn is_net(s: &str) -> bool {
    let b = s.as_bytes();
    let pre = |p: &[u8]| b.len() > p.len() && b[..p.len()].eq_ignore_ascii_case(p);
    pre(b"http://") || pre(b"https://")
}

/// Resolve `href`, named by `by`, against the page at `cur` (a network page is its own base, any other is `file://<cur>`; WHATWG
/// URL).
fn resolve(cur: &str, href: &str, by: By) -> To {
    let base = if is_net(cur) { String::from(cur) } else { alloc::format!("file://{}", cur) }; // AETHERNET
    let u = html_core::url::Url::parse_str_with_base(href, Some(&base)).map_err(|_| b"bad-url" as &[u8])?;
    if by == By::Page && !may_name(&base, &u.serialize(true), Road::Other) {
        return Err(b"file-refused");
    }
    if is_net_scheme(u.scheme()) {
        return Ok((u.serialize(true), u.fragment().map(String::from))); // AETHERNET (SR110): fetched by net::fetch
    }
    if u.scheme() != "file" {
        return Err(b"not-a-file-url");
    }
    let path = html_core::url::percent::percent_decode_str(&u.pathname());
    Ok((path, u.fragment().map(String::from)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec::Vec;

    const WEB: [&str; 4] = ["http://a.test/", "https://a.test/d/p.html?q=1", "HTTP://a.test/x", "https://file/x"];
    /// The page is the volume's; the last is the new-tab page, the browser's own list of files and addresses.
    const VOLUME: [&str; 3] = ["/system/doc/welcome.html", "/home/u/a b.html", "/aether:newtab"];
    /// Every road of a page.
    const ROADS: [(fn(&str, &str) -> To, &str); 3] = [(link, "link"), (picture, "picture"), (icon, "icon")];
    /// One file, as pages spell it.
    const FILE: [&str; 13] = [
        "file:///home/u/x.png",
        "FILE:///home/u/x.png",
        "FiLe:/home/u/x.png",
        "file:/home/u/x.png",
        "file:home/u/x.png",
        "file:\\\\\\home\\u\\x.png",
        "file://localhost/home/u/x.png",
        "  file:///home/u/x.png  ",
        "\t\r\nfile:///home/u/x.png",
        "\x01\x00\x1ffile:///home/u/x.png",
        "fi\tle:///home/u/x.png",
        "f\ni\rle\t:///home/u/x.png",
        "file:///home/u/%78.png",
    ];

    #[test]
    fn a_page_of_the_web_names_no_file() {
        for page in WEB {
            for href in FILE.into_iter().chain(["file:", "file:///", "file://host/share/x", "file:///system/doc/keys.html#top", "file:///aether:newtab"]) {
                for (road, name) in ROADS {
                    assert_eq!(road(page, href), Err(b"file-refused" as &[u8]), "{name} {page} {href:?}");
                }
            }
        }
    }

    #[test]
    fn a_page_of_the_volume_names_files() {
        for page in VOLUME {
            for href in FILE.into_iter().filter(|h| *h != "file:home/u/x.png") {
                for (road, name) in ROADS {
                    assert_eq!(road(page, href), Ok((String::from("/home/u/x.png"), None)), "{name} {page} {href:?}");
                }
            }
            assert_eq!(link(page, "https://b.test/x"), Ok((String::from("https://b.test/x"), None)));
        }
        assert_eq!(link(VOLUME[0], "keys.html#top"), Ok((String::from("/system/doc/keys.html"), Some(String::from("top")))));
    }

    #[test]
    fn the_person_opens_a_file_from_any_page() {
        for page in WEB.into_iter().chain(VOLUME) {
            assert_eq!(given(page, "file:///home/u/x.png"), Ok((String::from("/home/u/x.png"), None)), "{page}");
            assert_eq!(given(page, " FILE:/home/u/x.png"), Ok((String::from("/home/u/x.png"), None)), "{page}");
        }
    }

    #[test]
    fn a_relative_address_on_a_page_of_the_web_stays_there() {
        let long = "../".repeat(40) + "home/u/x.png";
        for href in ["x.png", "/home/u/x.png", "//home/u/x.png", "\\\\home\\u\\x.png", "./file:/home/u/x.png", "/file:///x", "?file:///x", "#file:///x", "", &long] {
            let (at, _) = link(WEB[1], href).unwrap();
            assert!(at.starts_with("https://"), "{href:?} {at}");
        }
        for href in ["about:blank", "javascript:x", "view-source:file:///x", "ftp://h/x", "blob:file:///x", "data:,x"] {
            assert_eq!(link(WEB[1], href), Err(b"not-a-file-url" as &[u8]), "{href}");
        }
    }

    #[test]
    fn an_ordinary_link_with_a_colon_opens() {
        for (href, want) in [
            ("/wiki/Help:Contents", "https://a.test/wiki/Help:Contents"),
            ("search?q=a:b", "https://a.test/d/search?q=a:b"),
            ("#t=1:30", "https://a.test/d/p.html?q=1"),
            ("//host:8080/x", "https://host:8080/x"),
        ] {
            assert_eq!(link(WEB[1], href).unwrap().0, want, "{href}");
        }
    }

    /// The rule and the URL parser read one scheme in every string of up to four of these pieces: where the rule answers, the
    /// parser's address is of that scheme, so no spelling is one thing to the rule and `file:` to the parser.
    #[test]
    fn the_rule_and_the_parser_read_one_scheme() {
        const PIECES: [&str; 15] = ["", "file", "F", "http", "1", ":", "/", "\\", "?", "#", "\t", " ", "\x01", "+", "\u{e9}"];
        let (mut asked, mut read) = (0, 0);
        for base in ["https://a.test/d/p", "file:///home/u/a.html"] {
            for n in 0..PIECES.len().pow(4) {
                let (mut s, mut k) = (String::new(), n);
                for _ in 0..4 {
                    s.push_str(PIECES[k % PIECES.len()]);
                    k /= PIECES.len();
                }
                asked += 1;
                let Ok(u) = html_core::url::Url::parse_str_with_base(&s, Some(base)) else { continue };
                if let Some(ours) = crate::security::reach::scheme(base, &s) {
                    assert_eq!(ours, u.scheme(), "{s:?} on {base}");
                    read += 1;
                }
            }
        }
        assert!(asked == 2 * 15usize.pow(4) && read > asked / 2, "{asked} {read}");
    }

    #[test]
    fn a_first_launch_opens_a_file_or_a_page() {
        for arg in ["http://a.test/", "https://a.test/x", "file:///home/u/x.html", "FILE:/home/u/x.html", "/home/u/x.html"] {
            assert!(opens_at_launch(arg), "{arg}");
        }
        assert_eq!(given(VOLUME[0], "file:///home/u/x.html"), Ok((String::from("/home/u/x.html"), None)));
        assert_eq!(given(VOLUME[0], "/home/u/x.html"), Ok((String::from("/home/u/x.html"), None)));
        for arg in ["", "-x", "x.html", "about:blank", "javascript:x", "ftp://h/x"] {
            assert!(!opens_at_launch(arg), "{arg}");
        }
    }

    /// The program's callers, read from its source (it has no host build): each road is asked by the one caller that is that road,
    /// and only the command line, the address field and a second launch count as the person's.
    #[test]
    fn each_caller_asks_its_own_road() {
        // Every source file of the program, a new one too.
        fn read(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    read(&path, out);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    let code: Vec<String> = std::fs::read_to_string(&path).unwrap().lines().map(|l| l.split("//").next().unwrap_or("").to_string()).collect();
                    out.push((path.file_name().unwrap().to_string_lossy().into_owned(), code.join("\n")));
                }
            }
        }
        let mut files = Vec::new();
        read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/crates/user-aether/src"), &mut files);
        let file = |name: &str| files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1.clone();
        let (main, chrome, net, parts) = (file("main.rs"), file("chrome.rs"), file("net.rs"), file("parts.rs"));
        let body_in = |file: &str, head: &str| {
            let at = file.find(head).unwrap_or_else(|| panic!("no {head}"));
            let rest = &file[at..];
            rest[..rest.find("\n}").unwrap()].to_string()
        };
        let body = |head: &str| body_in(&main, head);
        let once = |s: &str, what: &str| assert_eq!(s.matches(what).count(), 1, "{what}");
        once(&body_in(&parts, "fn icon_of("), "net::icon(&page.path, ");
        once(&body_in(&parts, "pub fn begin("), "net::picture(&page.path, ");
        once(&body("fn follow_link("), "net::link(&page.path, href)");
        once(&body("fn leads_to("), "net::link(&page.path, "); // the status line: it opens nothing
        once(&body("fn open_given("), "net::given(&page.path, address)");
        once(&main, "follow_link(app, page, fonts, &h, b\"enter\")");
        once(&main, "follow_link(app, page, fonts, &h, b\"click\")");
        once(&main, "open_given(&mut app, &mut page, &mut fonts, &u, b\"argv\")");
        once(&chrome, "crate::open_given(app, page, fonts, &target, b\"omnibox\")");
        once(&chrome, "crate::open_given(app, page, fonts, arg, b\"open-arg\")");
        once(&chrome, "crate::net::given(&page.path, &u)");
        // No other caller, in any file: the definitions and the calls above are all there is.
        let of = |what: &str| {
            let mut n: Vec<(&str, usize)> = files.iter().map(|(f, s)| (f.as_str(), s.matches(what).count())).filter(|(_, n)| *n > 0).collect();
            n.sort();
            n
        };
        assert_eq!(of("net::given"), [("chrome.rs", 1), ("main.rs", 1)]);
        assert_eq!(of("net::link"), [("main.rs", 2)]);
        for road in ["net::picture", "net::icon"] {
            assert_eq!(of(road), [("parts.rs", 1)], "{road}");
        }
        assert_eq!(of("open_given"), [("chrome.rs", 2), ("main.rs", 2)]);
        assert_eq!(of("follow_link"), [("main.rs", 3)]);
        assert_eq!(of("go_to("), [("main.rs", 3)]);
        // Nor by a name that does not say `net::`: imported, renamed, or inside net.rs.
        for hidden in [" net::{", " net::*", "crate::net::{", "crate::net::*", "net as "] {
            assert_eq!(of(hidden), [], "{hidden}");
        }
        assert_eq!(of("pageaddr"), [("net.rs", 4)]);
        assert_eq!(net.matches("pageaddr::").count(), 2);
        for road in ["given(", "link(", "picture(", "icon("] {
            assert!(!net.contains(road), "net.rs: {road}");
        }
    }
}
