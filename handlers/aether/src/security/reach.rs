// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FILE-REACH (LEDGER SR2044): what a page may name at all, by the scheme of the address; before a cache, the disk or the
//! network is asked.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! From e1c5da0f1 (2026-10-05) a script road answered for a `file:` address from the disk, whoever asked: a page of the web could
//! read a JSON file of the person's by `import()`, run a script of theirs, and tell which files there are. Now one question comes
//! first ([`may_name`]), by Chromium 158's rows (evidence/wave36-seat/aetherwin/w5.txt): a page of the web reaches no file by any
//! road. A page that is a file itself reaches files as pictures, sheets, sound and scripts of the old kind; not as modules or
//! workers, whose content it could read. The page hears the same of a file it may not name, of one that is not there and of one
//! that cannot be read: [`NOT_LOADED`]. Only the console, which is the person's, names it.

/// All a page hears of a script that did not come from this computer.
pub const NOT_LOADED: &str = "Failed to load the script.";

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

/// Whether the document at `client` may name `url` for `road`.
pub fn may_name(client: &str, url: &str, road: Road) -> bool {
    let scheme = url.trim_start().split(':').next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" | "data" | "blob" => true,
        "file" => matches!(road, Road::Script | Road::Other) && client.starts_with("file:"),
        _ => road == Road::Other,
    }
}

/// The same for this thread's page. A refusal is a line of the console.
pub fn page_may_name(url: &str, road: Road) -> bool {
    let ok = may_name(&crate::js::page_url(), url, road);
    if !ok {
        crate::ledger::record_dom("address-not-the-webs");
        super::deferring(|| crate::js::host::console_out(2, &format!("Not allowed to load local resource: {}", crate::js::clip(url, 120))));
    }
    ok
}

/// The same for a script road, with what the page hears.
pub fn script(url: &str, module: bool) -> Result<(), String> {
    page_may_name(url, if module { Road::Module } else { Road::Script }).then_some(()).ok_or_else(|| NOT_LOADED.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_may_name_what() {
        let (web, file) = ("https://a.test/", "file:///home/u/a.html");
        for road in [Road::Script, Road::Module, Road::Worker, Road::Other] {
            for client in [web, "", "about:srcdoc", "data:text/html,x", "blob:https://a.test/1", "http://file:80/", file] {
                for url in ["http://b.test/x", "https://b.test/x", "data:,x", "blob:https://a.test/2"] {
                    assert!(may_name(client, url, road), "{client} {url} {road:?}");
                }
                let mine = client == file && matches!(road, Road::Script | Road::Other);
                for url in ["file:///x.js", "FILE:///x.js", " file:/x.js", "file://host/x.js", "file:x"] {
                    assert_eq!(may_name(client, url, road), mine, "{client} {url} {road:?}");
                }
                for url in ["chrome://x", "about:blank", "ftp://h/x", "view-source:file:///x", "nosuch:x", "x.js", ""] {
                    assert_eq!(may_name(client, url, road), road == Road::Other, "{client} {url} {road:?}");
                }
            }
        }
    }
}
