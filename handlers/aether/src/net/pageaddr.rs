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

/// Whose address it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The person's: typed in the address field, on the command line, or given to a second launch. It may be a file.
    Person,
    /// The page's: a link, a picture, an icon.
    Page,
}

/// An absolute http(s) URL (what `net::fetch` takes and what a network page's `path` is).
pub fn is_net(s: &str) -> bool {
    let b = s.as_bytes();
    let pre = |p: &[u8]| b.len() > p.len() && b[..p.len()].eq_ignore_ascii_case(p);
    pre(b"http://") || pre(b"https://")
}

/// Resolve `href`, named by `by`, against the page at `cur` (a network page is its own base, any other is `file://<cur>`; WHATWG
/// URL): the http(s) URL or the volume path, and the fragment; or why not.
pub fn resolve(cur: &str, href: &str, by: By) -> Result<(String, Option<String>), &'static [u8]> {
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

    const WEB: [&str; 4] = ["http://a.test/", "https://a.test/d/p.html?q=1", "HTTP://a.test/x", "https://file/x"];
    /// The page is the volume's; the last is the new-tab page, the browser's own list of files and addresses.
    const VOLUME: [&str; 3] = ["/system/doc/welcome.html", "/home/u/a b.html", "/aether:newtab"];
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
            for href in FILE {
                assert_eq!(resolve(page, href, By::Page), Err(b"file-refused" as &[u8]), "{page} {href:?}");
            }
            for href in ["file:", "file:///", "file://host/share/x", "file:///system/doc/keys.html#top", "file:///aether:newtab"] {
                assert_eq!(resolve(page, href, By::Page), Err(b"file-refused" as &[u8]), "{page} {href:?}");
            }
        }
    }

    #[test]
    fn a_page_of_the_volume_names_files() {
        for page in VOLUME {
            for href in FILE.into_iter().filter(|h| *h != "file:home/u/x.png") {
                assert_eq!(resolve(page, href, By::Page), Ok((String::from("/home/u/x.png"), None)), "{page} {href:?}");
            }
            assert_eq!(resolve(page, "https://b.test/x", By::Page), Ok((String::from("https://b.test/x"), None)));
        }
        assert_eq!(resolve(VOLUME[0], "keys.html#top", By::Page), Ok((String::from("/system/doc/keys.html"), Some(String::from("top")))));
    }

    #[test]
    fn the_person_opens_a_file_from_any_page() {
        for page in WEB.into_iter().chain(VOLUME) {
            assert_eq!(resolve(page, "file:///home/u/x.png", By::Person), Ok((String::from("/home/u/x.png"), None)), "{page}");
            assert_eq!(resolve(page, " FILE:/home/u/x.png", By::Person), Ok((String::from("/home/u/x.png"), None)), "{page}");
        }
    }

    #[test]
    fn a_relative_address_on_a_page_of_the_web_stays_there() {
        let long = "../".repeat(40) + "home/u/x.png";
        for href in ["x.png", "/home/u/x.png", "//home/u/x.png", "\\\\home\\u\\x.png", "./file:/home/u/x.png", "/file:///x", "?file:///x", "#file:///x", "", &long] {
            let (at, _) = resolve(WEB[1], href, By::Page).unwrap();
            assert!(at.starts_with("https://"), "{href:?} {at}");
        }
        for href in ["about:blank", "javascript:x", "view-source:file:///x", "ftp://h/x", "blob:file:///x", "data:,x"] {
            assert_eq!(resolve(WEB[1], href, By::Page), Err(b"not-a-file-url" as &[u8]), "{href}");
        }
    }
}
