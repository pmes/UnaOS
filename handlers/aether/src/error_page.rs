// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-ERROR-PAGE (LEDGER SR2016): the page Aether writes when a load fails.
//!
//! CHARTER: Aether, engine.
//!
//! The address and the reason are not Aether's words: a page chooses the address, a server part of the reason. Both are printed as
//! text, and the document runs no script, asks for nothing and is of nobody's origin (Chromium 158,
//! evidence/wave36-seat/aetherwin/w8.txt), so what might still get into it does nothing.

/// Such a document's policy.
const POLICY: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// `text` as markup that shows it, in an element or a quoted attribute.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The markup for the failure of `url`, whose document from here on has [`POLICY`].
pub(crate) fn page(url: &str, error: &str) -> String {
    crate::security::set_document_headers(url, &[("content-security-policy".into(), POLICY.into())]);
    format!(
        "<html><head><title>Error</title></head><body style=\"background-color: #f8d7da; color: #721c24; padding: 20px; font-family: sans-serif;\"><h1>Navigation Error</h1><p>Failed to load {}: {}</p></body></html>",
        escape(url),
        escape(error)
    )
}
