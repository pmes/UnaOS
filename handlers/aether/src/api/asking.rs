// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-IMG-CROSSORIGIN (LEDGER SR2022): how a picture or a film with `crossorigin` is asked for.
//!
//! CHARTER: Aether, the web platform's security model.

use super::fetch::{policed_send, HttpReq};

/// A request with CORS for a picture or a film, made on the page's thread and asked off it.
pub(crate) struct Asking {
    ctx: crate::security::RequestContext,
    sw: Option<(crate::workers::sw::SwHandle, u64)>,
}

/// What came with leave, or from the page's own origin.
pub(crate) struct Given {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    body: Body,
}

enum Body {
    Whole(Option<Vec<u8>>),
    Net(gneiss_pal::api::http::blocking::Response),
}

impl Given {
    /// The next piece as it comes; None at the end.
    pub fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        match &mut self.body {
            Body::Whole(b) => Ok(b.take()),
            Body::Net(r) => r.chunk().map_err(|e| e.to_string()),
        }
    }
    /// The whole of it, if it is no more than `cap` (LEDGER SR2106).
    pub fn whole(self, cap: usize) -> Result<Vec<u8>, String> {
        match self.body {
            Body::Whole(b) => b.filter(|b| b.len() <= cap).ok_or(format!("larger than {} MiB", cap >> 20)),
            Body::Net(mut r) => crate::net::read_within(&mut r, cap),
        }
    }
}

impl Asking {
    pub fn new(url: &str, destination: &str, credentials: bool) -> Asking {
        let mut ctx = crate::security::RequestContext::for_subresource(destination, true);
        ctx.mode = "cors".into();
        ctx.credentials = if credentials { "include" } else { "same-origin" }.into();
        Asking { ctx, sw: crate::workers::sw::fetch_handle(crate::images::bare(url)) }
    }

    /// Asks for `url`, or for the part `range` of it. An error is a refusal, by any hop or by the last answer, or no answer at all.
    pub fn get(&self, url: &str, range: Option<&str>) -> Result<Given, String> {
        let url = crate::images::bare(url);
        let mut headers = Vec::new();
        if let Some(r) = range {
            headers = vec![("Range".to_string(), r.to_string()), (":as-stored".to_string(), String::new())];
        }
        if let Some((h, client)) = &self.sw {
            use crate::workers::sw::{SwAnswer, SwRequest};
            match h.fetch(&SwRequest { method: "GET", url, headers: &headers[..headers.len().min(1)], body: &[], client: *client, mode: &self.ctx.mode, destination: &self.ctx.destination }) {
                SwAnswer::Respond(r) if r.kind == "opaque" => return Err("an answer that may not be read".into()),
                SwAnswer::Respond(r) => return Ok(Given { status: r.status, headers: r.headers, body: Body::Whole(Some(r.body)) }),
                SwAnswer::Error(e) => return Err(e),
                SwAnswer::Network => {}
            }
        }
        let req = HttpReq { method: "GET".into(), url: url.to_string(), headers, body: Vec::new(), redirect: "follow".into(), timeout_ms: 0 };
        let ex = policed_send(&req, &self.ctx)?;
        let headers = ex.resp.headers().iter().map(|(k, v)| (k.to_ascii_lowercase(), v.to_string())).collect();
        Ok(Given { status: ex.resp.status().as_u16(), headers, body: Body::Net(ex.resp) })
    }
}
