// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-CORS (LEDGER SR1773): a frame may not look from the internet into the person's own network.
//!
//! A page that came from the internet may not show a document of this computer or of a private network in a frame: a router's or a
//! printer's page would act on a click the person thinks is the page's. Chromium 158 asks the person first and, with nobody to
//! ask, refuses without a connection (evidence/wave36-seat/aetherrealm/private.txt); here it is refused. The address a name
//! was found to have is the one the connection is made to, so a name cannot change its mind in between.
//!
//! What the page's own address was is not kept (owed: AETHER-ADDRESS-SPACE), so a page with a name counts as the internet's; a
//! frame of its own site is let through, for that is what the page itself may fetch anyway.

use super::{origin::site_of, refusal, RequestContext};
use html_core::url::Url;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

/// Whether `ip` is one of this computer or of a private network.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || o[0] == 0 || o[0] == 100 && (64..128).contains(&o[1])
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_local(IpAddr::V4(v4)),
            None => a.is_loopback() || a.is_unspecified() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// What the host of `url` says by itself: Some for an address or a name of this computer, None for a name that must be looked up.
fn by_itself(url: &str) -> Option<bool> {
    let u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return Some(u.scheme() == "file");
    }
    let host = u.hostname().trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return Some(true);
    }
    host.trim_start_matches('[').trim_end_matches(']').parse().ok().map(is_local)
}

/// Whether the document of `ctx` may have `url` in a frame. The addresses its name has, to connect to one of them and no other;
/// none when nothing was asked.
pub fn vet(ctx: &RequestContext, url: &str) -> Result<Vec<(String, SocketAddr)>, String> {
    let page = if ctx.client_url.starts_with("http") || ctx.client_url.starts_with("file:") { &ctx.client_url } else { &ctx.top_url };
    if !ctx.has_page || by_itself(page) == Some(true) || site_of(page) == site_of(url) {
        return Ok(Vec::new());
    }
    let refused = || {
        let why = format!("Refused to show '{}' in a frame of '{page}': it is on this computer or in a private network, and the page is not.", crate::js::clip(url, 160));
        Err(refusal("private-address", url, &why, None))
    };
    match by_itself(url) {
        Some(true) => refused(),
        Some(false) => Ok(Vec::new()),
        None => {
            let u = Url::parse(url).map_err(|e| e.to_string())?;
            let host = u.hostname();
            // A name that has no address here fails by itself, or a proxy looks it up.
            let Ok(found) = (host.as_str(), u.port_or_default().unwrap_or(80)).to_socket_addrs() else { return Ok(Vec::new()) };
            let found: Vec<SocketAddr> = found.collect();
            if found.iter().any(|a| is_local(a.ip())) {
                return refused();
            }
            Ok(found.into_iter().map(|a| (host.clone(), a)).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_address_is_local() {
        for (ip, local) in [
            ("127.0.0.1", true), ("127.9.9.9", true), ("10.1.2.3", true), ("172.16.0.1", true), ("172.32.0.1", false), ("192.168.1.1", true), ("169.254.169.254", true),
            ("100.64.0.1", true), ("100.128.0.1", false), ("0.0.0.0", true), ("0.1.2.3", true), ("8.8.8.8", false), ("::1", true), ("::", true), ("fe80::1", true), ("fd00::1", true),
            ("::ffff:192.168.1.1", true), ("::ffff:8.8.8.8", false), ("2606:4700::1", false),
        ] {
            assert_eq!(is_local(ip.parse().unwrap()), local, "{ip}");
        }
    }

    #[test]
    fn frame_address_by_page() {
        let from = |page: &str, top: &str| RequestContext { has_page: true, client_url: page.into(), top_url: top.into(), ..RequestContext::none() };
        for (page, top, url, ok) in [
            ("https://example.com/", "", "http://127.0.0.1/", false),
            ("https://example.com/", "", "http://localhost:631/", false),
            ("https://example.com/", "", "http://printer.localhost./", false),
            ("https://example.com/", "", "http://192.168.0.1/admin", false),
            ("https://example.com/", "", "http://[::1]/", false),
            // Ways to write an address that are one address.
            ("https://example.com/", "", "http://2130706433/", false),
            ("https://example.com/", "", "http://0x7f.1/", false),
            ("https://example.com/", "", "http://8.8.8.8/", true),
            ("data:text/html,x", "https://example.com/", "http://127.0.0.1/", false),
            ("data:text/html,x", "http://127.0.0.1/", "http://127.0.0.1:81/", true),
            ("http://127.0.0.1:80/", "", "http://localhost:81/", true),
            ("http://192.168.0.2/", "", "http://192.168.0.1/", true),
            ("file:///home/a.html", "", "http://127.0.0.1/", true),
            ("http://8.8.8.8/", "", "http://127.0.0.1/", false),
            ("http://page.test/", "", "http://127.0.0.1/", false),
            ("http://page.test/", "", "http://10.0.0.1/", false),
            // Out into the internet, from anywhere, this rule says nothing (and looks nothing up).
            ("http://127.0.0.1/", "", "https://example.com/", true),
            ("http://localhost/", "", "http://8.8.8.8/", true),
            ("http://192.168.0.2/", "", "http://8.8.8.8/", true),
        ] {
            assert_eq!(vet(&from(page, top), url).is_ok(), ok, "{page} {top} {url}");
        }
    }
}
