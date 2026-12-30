// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-NAVIGATION-COOKIES (LEDGER SR1896): who caused a navigation.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! A person who types an address goes there as himself. A link, a form, a script of one site that leads to another does not carry
//! the person's Strict cookies there, and a form that posts not his Lax ones either: that is what keeps a page from acting at a
//! site the person is logged in to (Chromium 158, evidence/wave36-seat/aethercookie/cookies2.txt, cookies3.txt). The engine
//! records the [`Initiator`] when a navigation is staged, keeps it with the entry of the session history that came of it, and hands
//! it to the shell with the navigation. Script has no say in it: nothing outside this crate makes one but [`Initiator::person`].

use super::{address::Found, origin::{site_of, Origin}, page_sandboxed, RequestContext};

/// `Found`: where the document it leads to is, once that is asked for; it goes with the navigation from the shell's fetch to the
/// engine's load (SR1893).
#[derive(Clone, Debug, Default)]
pub struct Initiator(Who, Found);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Who {
    /// The address bar, a bookmark, the command line.
    #[default]
    Person,
    /// A document of this address, or of this origin.
    Document(String),
    /// A document without an origin.
    NoOrigin,
}

impl Initiator {
    pub fn person() -> Initiator {
        Initiator::default()
    }

    /// The document this engine shows, at `url`; in the scope of its page.
    pub(crate) fn document(url: &str) -> Initiator {
        if url.is_empty() {
            return Initiator::person();
        }
        Initiator(if page_sandboxed() { Who::NoOrigin } else { Who::Document(url.to_string()) }, Found::default())
    }

    /// Whether what it leads to may be a file of this computer (SR2044): the person's own word, or a page that is one.
    pub(crate) fn may_open_files(&self) -> bool {
        match &self.0 {
            Who::Person => true,
            Who::Document(u) => u.starts_with("file:"),
            Who::NoOrigin => false,
        }
    }

    /// Whether it may lead to `url`; when not, the console says so and the page stays, as in Chromium. SR2016: a page leads the tab
    /// to an address the parser reads and the tab can show: the web, or a file for a page that is one. Where a frame goes, the page
    /// around it decides.
    pub(crate) fn leads(&self, url: &str) -> bool {
        if self.0 == Who::Person {
            return true;
        }
        let parsed = html_core::url::Url::parse(url).ok();
        let why = match parsed.as_ref().map(|u| u.scheme()) {
            Some("http" | "https") => return true,
            Some("file") if self.may_open_files() => return true,
            Some("file") => "Not allowed to load local resource",
            _ if crate::frame_identity::is_frame() => return true,
            Some("data") => "Not allowed to navigate top frame to data URL",
            _ => "A page may not take the tab to this address",
        };
        crate::js::host::console_out(2, &format!("{why}: {}", crate::js::clip(url, 120)));
        false
    }

    /// A frame's document, by its origin as its own engine says it.
    pub(crate) fn frame(origin: &str) -> Initiator {
        Initiator(if origin.starts_with("http") { Who::Document(origin.to_string()) } else { Who::NoOrigin }, Found::default())
    }

    /// Where the document it led to was found.
    pub(crate) fn found(&self, url: &str) -> Option<super::address::Space> {
        self.1.of(url)
    }

    /// The record of what that document is refused.
    pub(crate) fn refused(&self) -> super::notice::Refused {
        self.1.refused()
    }

    /// Before it is asked for: what was found by an earlier request is not known of this one.
    pub(crate) fn forget(&self) {
        self.1.set("", None);
    }

    /// The same cause, for another request: what is found for one is not known of the other.
    pub(crate) fn again(&self) -> Initiator {
        Initiator(self.0.clone(), Found::default())
    }

    /// The request of the navigation.
    pub fn context(&self) -> RequestContext {
        let (url, origin) = match &self.0 {
            // An address typed is asked for with everything; it is a navigation all the same.
            Who::Person => return RequestContext { mode: "navigate".into(), destination: "document".into(), found: self.1.clone(), ..RequestContext::none() },
            Who::Document(u) => (u.clone(), Origin::of(u)),
            Who::NoOrigin => (String::new(), Origin::opaque()),
        };
        RequestContext {
            has_page: true,
            foreign: url.is_empty(),
            top_site: site_of(&url),
            top_url: url.clone(),
            client_url: url,
            client_origin: origin,
            mode: "navigate".into(),
            destination: "document".into(),
            found: self.1.clone(),
            ..RequestContext::none()
        }
    }
}

/// Who caused each entry of the session history, by its place there (`chrome::history` is linked by AETHER.ELF, which has no
/// [`Initiator`]). Back, Forward and reload ask for an entry again as it was asked for then.
#[derive(Clone, Debug, Default)]
pub(crate) struct Trail(Vec<Initiator>);

impl Trail {
    /// A new entry at `index`; what was after the one before it is gone.
    pub(crate) fn arrived(&mut self, index: usize, from: Initiator) {
        self.0.resize(index, Initiator(Who::NoOrigin, Found::default()));
        self.0.push(from);
    }

    /// The document shown made an entry of its own at `index` (`pushState`, a fragment).
    pub(crate) fn same_document(&mut self, index: usize) {
        let from = index.checked_sub(1).map(|i| self.at(i)).unwrap_or_default();
        self.arrived(index, from);
    }

    /// An entry nothing is known of is nobody's, never a person's.
    pub(crate) fn at(&self, index: usize) -> Initiator {
        self.0.get(index).cloned().unwrap_or(Initiator(Who::NoOrigin, Found::default()))
    }
}
