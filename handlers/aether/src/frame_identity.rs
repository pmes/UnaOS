// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): who the document of this thread is, when it is a frame's in an engine of its own.
//!
//! CHARTER: Aether, engine.
//!
//! A page's origin, its site and its base are read from its address all over the engine. A frame's are not: a sandboxed one is
//! of no origin whatever its address says, an `about:` one is of the origin and the base of whoever made it, and the site its
//! storage and its cookies are kept by is the page's around it. A thread that runs a frame enters one [`Identity`] before
//! anything else and never leaves it; the readers ask here first. On every other thread each answer is what it always was.

use crate::frames::Sandbox;
use crate::security::{csp::PolicyList, origin::Origin};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Said once by the engine around the frame, for one document.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    /// The serialized origin; None for an opaque one.
    pub origin: Option<String>,
    /// The name of its origin as the page around it has it, an opaque one's too (SR2046).
    pub known_as: String,
    /// The address of the page all the frames are in.
    pub top_url: String,
    /// Between the page and this frame there is a document of another site than the page's.
    pub foreign_between: bool,
    /// The base of a document whose own address is an `about:` one.
    pub base: String,
    /// The policies such a document has from whoever made it.
    pub policies: Option<Arc<PolicyList>>,
    pub sandbox: Option<Sandbox>,
    /// The browsing context's name.
    pub name: String,
    pub charset: String,
    /// The addresses of the documents around it, the nearest first.
    pub ancestors: Vec<String>,
    /// Their origins.
    pub ancestor_origins: Vec<String>,
    /// Its scripts may put text on the clipboard: `allow` of its `<iframe>` when its document was loaded (SR1889).
    pub clipboard: bool,
    /// Where its document came from (SR1893).
    pub space: Option<crate::security::address::Space>,
    /// The record of the page around it: what it is refused is noted there too, and it cannot read it (SR1948).
    pub refused: crate::security::notice::Refused,
}

struct Me {
    id: Identity,
    /// Its opaque origin, one for its whole life.
    opaque: Origin,
}

thread_local! {
    static ME: RefCell<Option<Rc<Me>>> = const { RefCell::new(None) };
}

pub fn enter(id: Identity) {
    ME.with(|m| *m.borrow_mut() = Some(Rc::new(Me { id, opaque: Origin::opaque() })));
}

fn me() -> Option<Rc<Me>> {
    ME.with(|m| m.borrow().clone())
}

/// This thread's, when it runs a frame.
pub fn get() -> Option<Identity> {
    me().map(|m| m.id.clone())
}

/// Whether this thread runs a frame.
pub fn is_frame() -> bool {
    ME.with(|m| m.borrow().is_some())
}

/// Whether this thread's document is of nobody's origin: a frame's by what the page says, a tab's by its own policy (SR2020).
pub fn is_opaque() -> bool {
    me().map_or_else(crate::security::page_sandboxed, |m| m.id.origin.is_none())
}

/// The origin of this thread's page at `url`, as its requests and its policies have it.
pub fn origin_of(url: &str) -> Origin {
    match me() {
        Some(m) => m.id.origin.as_deref().map_or_else(|| m.opaque.clone(), Origin::of),
        None => crate::security::page_nobody().map_or_else(|| Origin::of(url), |n| n.0),
    }
}

/// The same, serialized for script (`self.origin`); None where its address says it.
pub fn serialized() -> Option<String> {
    me().map_or_else(|| crate::security::page_sandboxed().then(|| "null".into()), |m| Some(m.id.origin.clone().unwrap_or_else(|| "null".into())))
}

/// The same as [`crate::frames`] compares origins: an opaque one is itself and nothing else.
pub fn context_origin() -> Option<String> {
    me().map_or_else(|| crate::security::page_nobody().map(|n| n.1), |m| Some(m.id.origin.clone().unwrap_or_else(|| m.id.known_as.clone())))
}

fn site_beside(id: &Identity) -> String {
    let top = crate::security::origin::site_of(&id.top_url);
    // A document of the page's site inside another site's is not the page's own: what it keeps is kept apart.
    if id.foreign_between { format!("{top}^") } else { top }
}

/// The site requests, cookies and storage of this thread's page at `url` are kept by: the page's all the frames are in.
pub fn top_site(url: &str) -> String {
    me().map_or_else(|| crate::security::origin::site_of(url), |m| site_beside(&m.id))
}

/// The address of the page all the frames are in, for this thread's page at `url`.
pub fn top_url(url: &str) -> String {
    me().map_or_else(|| url.to_string(), |m| m.id.top_url.clone())
}

/// Whether this thread runs a frame that is of another site than the page, or inside one that is: nothing it asks for is asked
/// for by the page's site, whatever site it is asked of (Chromium, evidence/wave36-seat/aetherrealm/cors.txt).
pub fn is_foreign() -> bool {
    use crate::security::origin::site_of;
    me().is_some_and(|m| m.id.foreign_between || m.id.origin.as_deref().map(site_of) != Some(site_of(&m.id.top_url)))
}

/// The storage key of `origin` in this thread's page at `url` (`storage::storage_key`, with the page all the frames are in).
pub fn storage_key(url: &str, origin: &str) -> String {
    let Some(m) = me() else { return crate::storage::storage_key(url, origin) };
    let (top, site) = (site_beside(&m.id), crate::security::origin::site_of(origin));
    if site == top && !origin.starts_with("null") { origin.to_string() } else { format!("{origin}^{top}") }
}

/// The base of a document at `url` that has no `<base>`.
pub fn base_of(url: String) -> String {
    match me() {
        Some(m) if url.starts_with("about:") && !m.id.base.is_empty() => m.id.base.clone(),
        _ => url,
    }
}

/// The browsing context's name, and the encoding its document was read in.
pub fn name() -> String {
    me().map(|m| m.id.name.clone()).unwrap_or_default()
}

pub fn charset() -> String {
    me().map(|m| m.id.charset.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| "UTF-8".into())
}

/// The policies a document at `url` starts with from whoever made it.
pub fn inherited(url: &str) -> Option<Arc<PolicyList>> {
    me()?.id.policies.clone().filter(|_| url.starts_with("about:") || url.starts_with("data:") || url.starts_with("blob:"))
}

#[cfg(test)]
mod tests {
    /// SR2046: the frame's engine knows its nameless document by the name the page gave it, and what is made in it has it too.
    #[test]
    fn a_frame_is_known_by_one_name() {
        std::thread::Builder::new().stack_size(16 << 20).spawn(|| {
            let name = crate::frames::nobody();
            super::enter(super::Identity { known_as: name.clone(), top_url: "http://a.test/".into(), ..Default::default() });
            assert_eq!((super::context_origin(), super::serialized()), (Some(name.clone()), Some("null".into())));
            let mut e = crate::AetherEngine::new();
            e.load_html("http://b.test/f", "<!doctype html><iframe></iframe>", true);
            let _p = crate::js::scope(&e.js_engine);
            let all = crate::frames::all();
            assert_eq!((all.len(), all.iter().filter(|c| c.origin == name).count()), (2, 2));
        }).unwrap().join().unwrap();
    }
}
