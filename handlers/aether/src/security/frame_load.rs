// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-CORS (LEDGER SR1773): what the policies say of the document of a frame: how it is asked for, and whether the page
//! may show what came.

use super::{csp, RequestContext};
use crate::frames::Sandbox;

/// A navigation's request: no CORS, the target's own cookies as its site and the page's allow, `destination` "iframe" or
/// "document". On the page's thread.
pub fn context(destination: &str) -> RequestContext {
    RequestContext::for_page("navigate", "include", destination)
}

/// Whether the answer with `headers` at `url` may be shown inside documents of the origins `around`: each of them is asked
/// (CSP 3 6.4.2; HTML 7.4.6.4 the same for `X-Frame-Options: SAMEORIGIN`).
pub fn may_embed(around: &[String], url: &str, headers: &[(String, String)]) -> bool {
    around.iter().all(|o| super::may_embed(o, &(url, headers)))
}

/// What the enforced `sandbox` directives of `policies` leave a document, a tab's or a frame's: what one of them forbids is forbidden.
pub fn sandbox_of(policies: &[csp::Policy]) -> Option<Sandbox> {
    let each = policies.iter().filter(|p| !p.report_only).filter_map(|p| p.get("sandbox")).map(|l| Sandbox::parse(&l.join(" ")));
    each.fold(None, |all, one| Sandbox::within(all, Some(one)))
}

/// The same of an answer's headers.
pub fn sandbox(headers: &[(String, String)]) -> Option<Sandbox> {
    let own = headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("content-security-policy"));
    sandbox_of(&own.flat_map(|(_, v)| csp::Policy::parse_header(v, false)).collect::<Vec<_>>())
}
