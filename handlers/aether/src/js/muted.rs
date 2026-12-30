// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-SCRIPT-MUTED-ERRORS (LEDGER SR2015): what goes wrong in a script of another site is not the page's to read.
//!
//! CHARTER: Aether, binding.
//!
//! A page may run a script of any site and may not read it. An error says part of what is in it: `<script src>` of a page of the
//! person's bank said, by the word that is no script, a word of that page. So a script that came from another origin without CORS,
//! by any redirect, is muted (HTML 8.1.4.2; Chromium 158: evidence/wave36-seat/aetherwin/w6.txt): what is thrown in it is reported
//! as "Script error." with no file, place or value, and a promise it rejects is not reported. The console, which is the person's,
//! has it whole. What the page catches itself it has, as in Chromium.
//!
//! The scripts the shell fetched ahead of the page were asked for without CORS. One of another origin is given from there to a plain
//! `<script src>` only ([`fetched_ahead`]), never to a module, an `import()` or a script that says `crossorigin`: those ask again.

use super::page;

/// The script of this address came from another origin without CORS. For as long as the page is there, whatever comes of the same
/// address later.
pub fn add(url: &str) {
    page(|p| p.muted.insert(url.to_string()));
}

/// `file`: as a frame names it. Of what no script's name is known (a string thrown in what `eval` made), any muted one may be the maker.
pub fn is(file: &str) -> bool {
    page(|p| p.muted.contains(file) || file == "<anonymous>" && !p.muted.is_empty())
}

/// The text of `url` that the shell fetched with the page. `cors`: for a use that needs the other site's leave.
pub fn fetched_ahead(url: &str, cors: bool) -> Option<String> {
    let text = page(|p| p.script_sources.get(url).cloned())?;
    if !crate::security::origin::Origin::of(url).same_origin(&crate::frame_identity::origin_of(&super::page_url())) {
        if cors {
            return None;
        }
        add(url);
    }
    Some(text)
}
