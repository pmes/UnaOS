// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FILE-REACH (LEDGER SR2044, SR10590): what a page may name at all, by the scheme of the address; before a cache, the disk
//! or the network is asked.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! [`may_name`] and [`Road`] have SR2044's names, signatures and rows (e01e4e38d): one rule for both faces. The scheme is read as
//! the URL standard reads it, which SR2044's was not. This file is std-free (core + alloc): APPS/AETHER.ELF links it by `#[path]`
//! (unaos/crates/user-aether/src/main.rs). For the merge with SR2044: QUEUE, AETHER-ELF-REACH-MERGE.

use alloc::string::String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    /// `<script src>` without `type=module`.
    Script,
    /// A module, `import()`, what a module imports, and JSON and CSS by either.
    Module,
    /// A worker's script and all it loads.
    Worker,
    /// A picture, a sheet, a font, a film, a text track.
    Other,
}

/// The scheme `url` is of, named by the document at `client`; None for one that no address can have.
///
/// As the URL standard reads it: C0 controls and spaces go from both ends, tabs and line ends from everywhere, and there is a scheme
/// only if the first character is an ASCII letter and the first of `:` `/` `\` `?` `#` is the colon. Any other address is relative
/// and of the client's own scheme: `/wiki/Help:Contents` on a page of https is https. Stricter than the standard in one thing:
/// a letter, then a character no scheme can hold, then a colon (`fi le:x`) is refused, where the standard has it relative.
pub fn scheme(client: &str, url: &str) -> Option<String> {
    match own_scheme(url) {
        Ok(Some(s)) => Some(s),
        Ok(None) => Some(own_scheme(client).ok().flatten().unwrap_or_default()),
        Err(()) => None,
    }
}

/// The scheme written in `url` itself: Ok(None) for a relative address, Err for one that is refused.
fn own_scheme(url: &str) -> Result<Option<String>, ()> {
    let ends = url.trim_matches(|c: char| c <= ' ');
    let read: String = ends.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let Some((s, rest)) = read.find([':', '/', '\\', '?', '#']).map(|i| read.split_at(i)) else { return Ok(None) };
    if !rest.starts_with(':') || !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Ok(None);
    }
    if !s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')) {
        return Err(());
    }
    Ok(Some(s.to_ascii_lowercase()))
}

/// Whether the document at `client` may name `url` for `road`.
pub fn may_name(client: &str, url: &str, road: Road) -> bool {
    let Some(scheme) = scheme(client, url) else { return false };
    match scheme.as_str() {
        "http" | "https" | "data" | "blob" => true,
        "file" => matches!(road, Road::Script | Road::Other) && client.starts_with("file:"),
        _ => road == Road::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROADS: [Road; 4] = [Road::Script, Road::Module, Road::Worker, Road::Other];
    const WEB: &str = "https://a.test/";
    const FILE: &str = "file:///home/u/a.html";

    #[test]
    fn a_file_is_a_file_however_it_is_spelt() {
        for url in [
            "file:///x", "FILE:///x", " FILE:/x", "\x01file:///x", "\x00\x1f file:///x", "fi\tle:///x", "fi\nle:///x", "f\ri\tl\ne\t:///x",
            "\t\nfile:///x \x01", "file:x", "file:",
        ] {
            for road in ROADS {
                assert!(!may_name(WEB, url, road), "{url:?} {road:?}");
                assert_eq!(may_name(FILE, url, road), matches!(road, Road::Script | Road::Other), "{url:?} {road:?}");
            }
        }
    }

    /// The standard calls these relative, so on a page of the web they are no file either way; refusing them can open nothing, and a
    /// reader that took one for `file:` would find it refused.
    #[test]
    fn a_scheme_with_a_character_no_scheme_can_hold_is_refused() {
        for url in ["file\x00:///x", "fi\x01le:///x", "fi le:///x", "fi le:x", "f\u{131}le:///x", "htt\x00p://b.test/x"] {
            for road in ROADS {
                assert!(!may_name(WEB, url, road) && !may_name(FILE, url, road), "{url:?} {road:?}");
            }
        }
    }

    #[test]
    fn a_relative_address_is_of_the_pages_scheme() {
        for url in [
            "/wiki/Help:Contents", "search?q=a:b", "#t=1:30", "//host:8080/x", "/etc/passwd", "//host/x", "\\\\host\\x:y", "a\\b:c", "img/a:b.png",
            "1file:x", ":x", "\u{a0}file:///x", "%66ile:///x", "./file:///x", "x.js", "",
        ] {
            assert_eq!(scheme(WEB, url).as_deref(), Some("https"), "{url:?}");
            assert_eq!(scheme(FILE, url).as_deref(), Some("file"), "{url:?}");
            for road in ROADS {
                assert!(may_name(WEB, url, road), "{url:?} {road:?}");
                assert_eq!(may_name(FILE, url, road), matches!(road, Road::Script | Road::Other), "{url:?} {road:?}");
                assert_eq!(may_name("about:srcdoc", url, road), road == Road::Other, "{url:?} {road:?}");
            }
        }
    }

    #[test]
    fn the_web_and_the_rest_go_as_before() {
        for road in ROADS {
            for url in ["http://b.test/x", " HTTPS://b.test/x", "ht\ntp://b.test/x", "data:,x", "blob:https://a.test/2", "https://b.test/file:///x"] {
                assert!(may_name(WEB, url, road), "{url:?} {road:?}");
            }
            for url in ["chrome://x", "about:blank", "ftp://h/x", "view-source:file:///x", "nosuch:x"] {
                assert_eq!(may_name(WEB, url, road), road == Road::Other, "{url:?} {road:?}");
            }
        }
    }
}
