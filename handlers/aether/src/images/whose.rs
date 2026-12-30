// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CANVAS-CLEAN (LEDGER SR2019): whose a picture or a film is that a page shows.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! A page shows the pictures of any site, asked for with the person's cookies there, and may not read them: a canvas they were drawn
//! on, and all that is made of it, gives script no pixel (HTML 4.12.5.1.16). A picture is the page's own by its address and by where
//! it came from: its address may have sent on to another origin, a service worker may have answered with what it may not read itself,
//! and a sheet of another site names its pictures under the page's address in the store (`net::collect_css_image_refs`). What came
//! from elsewhere is remembered here by the name it is kept under. 
//!
//! AETHER-IMG-CROSSORIGIN, AETHER-MEDIA-CORS (LEDGER SR2022): what an element with `crossorigin` shows is kept under a name of its own
//! ([`kept_as`]): the address, how it was asked for, and whose page asked. Under such a name there is only what a CORS request of that
//! kind brought and the other site allowed (`api::asking::Asking`), so the one question ([`theirs`]) stays one. A page writes no such
//! name: what it writes is cut off where one would begin.

use crate::security::origin::Origin;
use std::collections::HashSet;
use std::sync::Mutex;

static ELSEWHERE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The picture kept under `key` was not there: it came from `from`, which may itself have been sent on, or from nobody who may be
/// named (the empty address).
pub fn came_from(key: &str, from: &str) {
    if key == from {
        return;
    }
    let mut known = ELSEWHERE.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_default();
    if known.contains(from) || !Origin::of(key).same_origin(&Origin::of(from)) {
        known.insert(key.to_string());
    }
}

/// Where the part begins that says how a picture or a film was asked for.
const LEAVE: &str = "#aether-cors-";

/// The name that an element's picture or film at `url` is kept under, `crossorigin` as its attribute is (HTML 2.5.4).
pub fn kept_as(url: &str, crossorigin: Option<&str>) -> String {
    let url = bare(url);
    let own = url.trim().is_empty() || ["data:", "blob:"].iter().any(|s| url.trim_start().get(..5).is_some_and(|u| u.eq_ignore_ascii_case(s)));
    let Some(mode) = crossorigin.filter(|_| !own) else { return url.to_string() };
    let page = crate::js::page_url();
    let who = crate::frame_identity::context_origin().unwrap_or_else(|| Origin::of(&page).serialize());
    let who: String = crypto_core::sha2::sha256(who.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("{url}{LEAVE}{}-{who}", if mode.trim().eq_ignore_ascii_case("use-credentials") { 'c' } else { 'a' })
}

/// The address alone.
pub fn bare(url: &str) -> &str {
    url.find(LEAVE).map_or(url, |i| &url[..i])
}

/// Whether `url` is the name of what is asked for with CORS, and then whether with the person's cookies.
pub fn leave(url: &str) -> Option<bool> {
    url.find(LEAVE).map(|i| url[i + LEAVE.len()..].starts_with('c'))
}

/// Whether what this thread's page shows from `url` is not the page's to read.
pub fn theirs(url: &str) -> bool {
    if leave(url).is_some() {
        return false;
    }
    if url.starts_with("data:") || url.starts_with("blob:") {
        return false; // made by the page, or refused before there was a picture
    }
    let page = crate::frame_identity::origin_of(&crate::js::page_url());
    !Origin::of(url).same_origin(&page) || ELSEWHERE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(url))
}
