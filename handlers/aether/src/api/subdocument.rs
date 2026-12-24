// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The document of a frame, fetched (`api/fetch.rs`'s, moved out of it for SR1743).

use super::fetch::*;

/// AETHERFRAMES (SR83): a nested document's response — what "navigate" fetches for an `<iframe>`.
pub struct SubDocument {
    /// The response URL (after redirects).
    pub url: String,
    /// The MIME type essence (lowercase, no parameters); empty when the response named none.
    pub content_type: String,
    pub status: u16,
    pub body: String,
    /// AETHERWPT3 (SR138): the encoding the body was decoded from (HTML §13.2.3; `document.characterSet`).
    pub charset: &'static str,
}

/// The MIME essence of a `Content-Type` value.
fn essence(v: &str) -> String {
    v.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// A local file's type from its extension (what a file server would send).
pub(crate) fn mime_for_path(path: &str) -> String {
    type_core::by_extension(path.split(['?', '#']).next().unwrap_or(path)).unwrap_or(type_core::TEXT_HTML).to_string() // MIMEONE (SR409): TYPECORE's one table, the text/html fallback kept
}

/// Fetches the resource an `<iframe>` navigates to (HTML §7.4.5 "populating a session history
/// entry", the fetch half): `about:blank` is the empty HTML document, `file:` and `data:` come from
/// disk / the URL itself (`js::host::fetch_script_text`), as UTF-8. `http(s):` is [`fetch_frame`]'s (SR1773).
pub fn fetch_subdocument(url: &str) -> Result<SubDocument, String> {
    let bare = url.split(['#', '?']).next().unwrap_or(url);
    if bare == "about:blank" || bare == "about:srcdoc" {
        return Ok(SubDocument { url: url.to_string(), content_type: "text/html".into(), status: 200, body: String::new(), charset: "UTF-8" });
    }
    if url.starts_with("about:") {
        return Err(format!("unsupported about: URL {url}"));
    }
    if let Some(rest) = url.strip_prefix("data:") {
        let meta = rest.split(',').next().unwrap_or("");
        let ct = essence(meta.trim_end_matches(";base64"));
        let body = crate::js::host::fetch_script_text(url)?;
        return Ok(SubDocument { url: url.to_string(), content_type: if ct.is_empty() { "text/plain".into() } else { ct }, status: 200, body, charset: "UTF-8" });
    }
    if url.starts_with("file://") {
        let body = crate::js::host::fetch_script_text(url)?;
        return Ok(SubDocument { url: url.to_string(), content_type: mime_for_path(url), status: 200, body, charset: "UTF-8" });
    }
    // AETHERWPT3 (SR138): a navigation to a blob: URL (Fetch §4.3 blob; navigations resolve across the origin
    // partition) — the Blob's bytes under its type, decoded as a response of that type.
    if url.starts_with("blob:") {
        let e = crate::api::blobstore::resolve(url, None).ok_or_else(|| format!("revoked or unknown blob URL {url}"))?;
        let ct = essence(&e.mime);
        let (body, charset) = if ct.is_empty() || ct.contains("html") {
            crate::dom::charset::decode_html(&e.bytes, &e.mime)
        } else {
            crate::dom::charset::decode_text(&e.bytes, &e.mime)
        };
        return Ok(SubDocument { url: url.to_string(), content_type: if ct.is_empty() { "text/plain".into() } else { ct }, status: 200, body, charset });
    }
    Err(format!("unsupported URL scheme: {url}"))
}

/// What came for a frame that asked the web for a document.
pub struct Got {
    pub document: SubDocument,
    /// The answer's fields, lowercase: for the policies, never for script.
    pub headers: Vec<(String, String)>,
    /// It is no document to show (204, 205, something to save): the frame keeps the one it has.
    pub stays: bool,
}

/// Most bytes of a frame's document.
const BODY_CAP: usize = 64 * 1024 * 1024;

/// Asks for the document at `url` for a frame, as `asks` says (`security::frame_load`). On a thread of its own; redirects are
/// followed, each asked of the page's policies first.
pub fn fetch_frame(url: &str, asks: crate::security::RequestContext) -> Result<Got, String> {
    let req = HttpReq {
        method: "GET".into(),
        url: url.to_string(),
        headers: vec![
            ("accept".into(), "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".into()),
            ("upgrade-insecure-requests".into(), "1".into()),
            (":top-level-site".into(), asks.top_url.clone()),
        ],
        body: Vec::new(),
        redirect: "follow".into(),
        timeout_ms: 30_000,
    };
    let mut log = LogGuard::begin(&asks, &req.method, url, true);
    let r = exchange(&req, &asks, &log);
    log.finish(r.as_ref().err().map(String::as_str));
    r
}

fn exchange(req: &HttpReq, asks: &crate::security::RequestContext, log: &LogGuard) -> Result<Got, String> {
    let Exchange { mut resp, mut headers, url, .. } = policed_send(req, asks)?;
    // SR1893: where it was found goes with its fields, under a name no answer can have.
    headers.retain(|(k, _)| !k.starts_with(':'));
    headers.extend(asks.found.of(&url).map(|s| (crate::security::address::FIELD.to_string(), s.name().to_string())));
    let status = resp.status().as_u16();
    log.head(status, &headers);
    let field = |n: &str| headers.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()).unwrap_or_default();
    let full = field("content-type");
    let ct = essence(&full);
    let saved = field("content-disposition").trim_start().to_ascii_lowercase().starts_with("attachment") || ct == "application/octet-stream";
    let stays = matches!(status, 204 | 205) || saved;
    let mut bytes = Vec::new();
    while let Some(c) = if stays { None } else { resp.chunk().map_err(|e| e.to_string())? } {
        bytes.extend_from_slice(&c);
        log.bytes(c.len());
        if bytes.len() > BODY_CAP {
            return Err("the document of a frame is larger than 64 MiB".into());
        }
    }
    // AETHERWPT3 (SR138): HTML 13.2.3: the BOM, the transport's charset, the <meta> prescan, the default.
    let html = ct.is_empty() || ct.contains("html");
    let (body, charset) = if html { crate::dom::charset::decode_html(&bytes, &full) } else { crate::dom::charset::decode_text(&bytes, &full) };
    Ok(Got { document: SubDocument { url, content_type: ct, status, body, charset }, headers, stays })
}
