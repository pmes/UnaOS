// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-COOKIE-SITE-MEDIA (LEDGER SR1892): the one rule of what a request of the engine's may carry.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! A picture, a sheet, a font, a film: each was asked for by a client that held the whole jar, so any page had them asked with
//! the person's login at any site. Which cookies go goes by the page: whose site it is, whose documents are around the one that
//! asks, and whether the kind takes credentials to another origin at all (Chromium 158, evidence/wave36-seat/aetherselect/
//! cookies.txt). [`RequestContext`] has always known that; a [`Rule`] is one of them, made on the page's thread, asked by the client
//! before each hop and told what each answer sets. `net::client` and `net::blocking_client_builder` take a context, so no road
//! has a client without one (`no_road_without_the_rule`, tests/cookie_site.rs).

use super::{cookie_header, keep_cookies, origin::Origin, RequestContext};
use gneiss_pal::api::hops::{Carry, Hops};
use gneiss_pal::api::http::Url;
use std::sync::Arc;

pub struct Rule {
    ctx: RequestContext,
}

impl Rule {
    pub fn of(ctx: RequestContext) -> Arc<dyn Hops> {
        Arc::new(Rule { ctx })
    }

    fn credentials(&self, url: &str) -> bool {
        self.ctx.include_credentials(&Origin::of(url))
    }
}

/// The `Cookie` field of a request that no client of ours sends (a WebSocket's handshake).
pub fn cookie(ctx: &RequestContext, url: &str) -> Option<String> {
    ctx.include_credentials(&Origin::of(url)).then(|| cookie_header(ctx, url, "GET"))?.filter(|c| !c.is_empty())
}

impl Hops for Rule {
    fn before(&self, url: &Url, method: &str) -> Result<Carry, String> {
        let url = url.href();
        let cookie = if self.credentials(&url) { cookie_header(&self.ctx, &url, method) } else { None };
        // SR1893: a document's name is looked up here, and what is found is what is dialled.
        let at = if self.ctx.mode == "navigate" { super::address::vet(&self.ctx, &url)? } else { Vec::new() };
        Ok(Carry { cookie, at })
    }

    /// What is not kept is not said: a page's console need not list what each picture of another site tried to leave.
    fn after(&self, url: &Url, method: &str, set_cookie: &[&str]) {
        let url = url.href();
        if self.credentials(&url) {
            keep_cookies(&self.ctx, &url, method, set_cookie.iter().copied());
        }
    }
}
