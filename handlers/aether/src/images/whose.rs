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
//! from elsewhere is remembered here by the name it is kept under. No leave of the other site is asked for yet
//! (AETHER-IMG-CROSSORIGIN, AETHER-MEDIA-CORS), so none counts.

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

/// Whether what this thread's page shows from `url` is not the page's to read.
pub fn theirs(url: &str) -> bool {
    if url.starts_with("data:") || url.starts_with("blob:") {
        return false; // made by the page, or refused before there was a picture
    }
    let page = crate::frame_identity::origin_of(&crate::js::page_url());
    !Origin::of(url).same_origin(&page) || ELSEWHERE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(url))
}
