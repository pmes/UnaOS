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

use super::{origin::{site_of, Origin}, page_sandboxed, RequestContext};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Initiator(Who);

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
        Initiator(if page_sandboxed() { Who::NoOrigin } else { Who::Document(url.to_string()) })
    }

    /// A frame's document, by its origin as its own engine says it.
    pub(crate) fn frame(origin: &str) -> Initiator {
        Initiator(if origin.starts_with("http") { Who::Document(origin.to_string()) } else { Who::NoOrigin })
    }

    /// The request of the navigation.
    pub fn context(&self) -> RequestContext {
        let (url, origin) = match &self.0 {
            Who::Person => return RequestContext::none(),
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
        self.0.resize(index, Initiator(Who::NoOrigin));
        self.0.push(from);
    }

    /// The document shown made an entry of its own at `index` (`pushState`, a fragment).
    pub(crate) fn same_document(&mut self, index: usize) {
        let from = index.checked_sub(1).map(|i| self.at(i)).unwrap_or_default();
        self.arrived(index, from);
    }

    /// An entry nothing is known of is nobody's, never a person's.
    pub(crate) fn at(&self, index: usize) -> Initiator {
        self.0.get(index).cloned().unwrap_or(Initiator(Who::NoOrigin))
    }
}
