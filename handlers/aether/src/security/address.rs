// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Where a page came from, and what of the person's own network it may reach.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! AETHER-PAGE-ADDRESS (LEDGER SR1893): the class of a document, this computer, a private network or the internet, is the class of
//! the address it was fetched from. The name is looked up once, by [`vet`], and the connection is made to what was found and to
//! nothing else (`http_core::host::Request::at`): the address looked at is the address dialled. The class goes with the document
//! ([`super::Came`]) and is never asked for by its name again, for a name can say something else the next time.
//!
//! AETHER-ADDRESS-SPACE (LEDGER SR1894): the rule holds for every kind of request, sockets, reports and icons too, at every hop.
//! AETHER-FRAME-CORS (SR1773) began it: a page from the internet may not reach into the person's own network. Chromium 158
//! asks the person first and, with nobody to ask, refuses without a connection (evidence/wave36-seat/aetherselect/space.txt, each
//! kind of request; aetherrealm/private.txt, frames); here it is refused.
//!
//! A document whose class is not known (out of the cache, behind a proxy that looks names up itself, given to the engine as text)
//! is judged by what its address says by itself, a name counts as the internet's, and its own site is let through.

use super::{origin::site_of, refusal, RequestContext};
use html_core::url::Url;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Computer,
    Private,
    Internet,
}

impl Space {
    pub fn of(ip: IpAddr) -> Space {
        let ip = match ip {
            IpAddr::V6(a) => a.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        #[cfg(test)]
        if ip == IpAddr::from([127, 99, 0, 1]) {
            return Space::Internet; // the tests' internet, on this computer (space_tests.rs)
        }
        if ip.is_loopback() || ip.is_unspecified() { Space::Computer } else if is_local(ip) { Space::Private } else { Space::Internet }
    }

    /// One of the person's own.
    pub fn is_near(self) -> bool {
        self != Space::Internet
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Space::Computer => "computer",
            Space::Private => "private",
            Space::Internet => "internet",
        }
    }

    pub(crate) fn named(n: &str) -> Option<Space> {
        [Space::Computer, Space::Private, Space::Internet].into_iter().find(|s| s.name() == n)
    }
}

/// Where a document that is asked for is found to be, for whoever loads it: of the address last connected for, and of no other. A
/// document that came out of the cache at the end of a redirect was found nowhere, wherever the redirect was.
#[derive(Clone, Debug, Default)]
pub struct Found(Arc<Mutex<Option<(String, Space)>>>, super::notice::Refused);

impl Found {
    /// The record of the document that is found: what its first requests are refused is noted before there is an engine (SR1948).
    pub(crate) fn refused(&self) -> super::notice::Refused {
        self.1.clone()
    }

    pub fn of(&self, url: &str) -> Option<Space> {
        self.0.lock().ok().and_then(|f| f.as_ref().filter(|f| f.0 == bare(url)).map(|f| f.1))
    }

    pub(crate) fn set(&self, url: &str, s: Option<Space>) {
        if let Ok(mut f) = self.0.lock() {
            *f = s.map(|s| (bare(url).to_string(), s));
        }
    }
}

fn bare(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

thread_local! {
    static ARRIVING: std::cell::RefCell<(Option<Space>, super::notice::Refused)> = std::cell::RefCell::default();
}

/// Says, right before the engine loads a document, where it was found, and what it was refused so far.
pub(crate) fn arriving(s: Option<Space>, refused: super::notice::Refused) {
    ARRIVING.with(|a| a.replace((s, refused)));
}

pub(super) fn arrived() -> (Option<Space>, super::notice::Refused) {
    ARRIVING.with(|a| a.take())
}

/// The field a frame's document has its place in, beside the ones it came with: a name no answer can have.
pub(crate) const FIELD: &str = ":space";

/// How long a name's addresses are kept: a page's hundred pictures ask once.
const KEPT: Duration = Duration::from_secs(20);

#[cfg(test)]
pub(crate) static LOOK_UP: Mutex<Option<fn(&str, u16) -> Vec<SocketAddr>>> = Mutex::new(None);

/// The addresses of `host`. An error when it has none: the connection would look again, and find what was not looked at.
fn look_up(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    static SEEN: Mutex<Vec<(String, u16, Instant, Vec<SocketAddr>)>> = Mutex::new(Vec::new());
    #[cfg(test)]
    if let Some(f) = *LOOK_UP.lock().unwrap_or_else(|e| e.into_inner()) {
        return Ok(f(host, port));
    }
    if let Ok(mut seen) = SEEN.lock() {
        seen.retain(|s| s.2.elapsed() < KEPT);
        if let Some(s) = seen.iter().find(|s| s.0 == host && s.1 == port) {
            return Ok(s.3.clone());
        }
    }
    if !gneiss_pal::api::dial::may_look_up() {
        return Err(format!("resolve {host}: a test asks no name server"));
    }
    let found: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(|e| format!("resolve {host}: {e}"))?.collect();
    if found.is_empty() {
        return Err(format!("resolve {host}: no addresses"));
    }
    if let Ok(mut seen) = SEEN.lock() {
        if seen.len() < 512 {
            seen.push((host.to_string(), port, Instant::now(), found.clone()));
        }
    }
    Ok(found)
}

/// Whether a request to `url` goes by a proxy, which looks names up itself (`http_core::host::ProxyMode::Env`).
fn proxied(url: &Url) -> bool {
    let set = |names: &[&str]| names.iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()));
    if set(&["NO_PROXY", "no_proxy"]).is_some_and(|l| http_core::host::no_proxy_matches(&l, &url.hostname())) {
        return false;
    }
    set(if url.scheme() == "https" { &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] } else { &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] }).is_some()
}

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
fn by_itself(url: &str) -> Option<Space> {
    let u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return Some(if u.scheme() == "file" { Space::Computer } else { Space::Internet });
    }
    let host = u.hostname().trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return Some(Space::Computer);
    }
    host.trim_start_matches('[').trim_end_matches(']').parse().ok().map(Space::of)
}

/// Whether the document of `ctx` may ask for `url`: the addresses to connect to, and to no other; none when the address says it
/// by itself or nothing depends on it. A document that is asked for, the whole window's or a frame's, has its place noted
/// ([`RequestContext::found`]).
pub fn vet(ctx: &RequestContext, url: &str) -> Result<Vec<SocketAddr>, String> {
    let window = ctx.mode == "navigate" && ctx.destination == "document";
    let document = window || ctx.destination == "iframe";
    if document {
        ctx.found.set(url, None);
    }
    let page = if ctx.client_url.starts_with("http") || ctx.client_url.starts_with("file:") { &ctx.client_url } else { &ctx.top_url };
    let itself = by_itself(url);
    // The whole window may go anywhere: the person sees where he is.
    let free = window || !ctx.has_page || ctx.space.map_or_else(|| by_itself(page).is_some_and(Space::is_near) || site_of(page) == site_of(url), Space::is_near);
    if !free && itself.is_some_and(Space::is_near) {
        return Err(refused(ctx, page, url, itself));
    }
    if document {
        ctx.found.set(url, itself);
    }
    if itself.is_some() || free && !document {
        return Ok(Vec::new());
    }
    let u = Url::parse(url).map_err(|e| e.to_string())?;
    let (host, by_proxy) = (u.hostname(), proxied(&u));
    let mut at = match look_up(&host, u.port_or_default().unwrap_or(80)) {
        Ok(at) => at,
        Err(_) if by_proxy => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let near = at.iter().map(|a| Space::of(a.ip())).find(|s| s.is_near());
    if !free && near.is_some() {
        return Err(refused(ctx, page, url, near));
    }
    if by_proxy {
        return Ok(Vec::new());
    }
    if document {
        // A name with addresses of two classes: the first one's, and only those are dialled.
        let s = Space::of(at[0].ip());
        at.retain(|a| Space::of(a.ip()) == s);
        ctx.found.set(url, Some(s));
    }
    Ok(at)
}

fn refused(ctx: &RequestContext, page: &str, url: &str, near: Option<Space>) -> String {
    near.into_iter().for_each(|s| ctx.refused.note(s));
    let what = if ctx.destination == "iframe" { "show" } else { "load" };
    let where_ = if ctx.destination == "iframe" { format!("in a frame of '{page}'") } else { format!("for '{page}'") };
    let why = format!("Refused to {what} '{}' {where_}: it is on this computer or in a private network, and the page is not.", crate::js::clip(url, 160));
    refusal("private-address", url, &why, None)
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

    /// SR1893: a document is where it was found when it was asked for, and only at the address it was found for.
    #[test]
    fn a_document_is_where_it_was_found() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        static PORT: AtomicUsize = AtomicUsize::new(0);
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        // 127.0.0.1 answers; the second time the name is looked up it is an address of the internet.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        PORT.store(l.local_addr().unwrap().port() as usize, Ordering::SeqCst);
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("").to_string();
                let more = if path == "/kept" { "Cache-Control: max-age=600\r\n" } else { "Cache-Control: no-store\r\n" };
                let (st, more) = match path.strip_prefix("/go?") {
                    Some(to) => ("302 Found", format!("{more}Location: {to}\r\n")),
                    None => ("200 OK", more.to_string()),
                };
                let _ = write!(c, "HTTP/1.1 {st}\r\nContent-Type: text/html\r\n{more}Content-Length: 2\r\nConnection: close\r\n\r\nok");
            }
        });
        *LOOK_UP.lock().unwrap() = Some(|host, port| {
            let n = ASKED.fetch_add(1, Ordering::SeqCst);
            let far = host.starts_with("far") || host.starts_with("turns") && n > 0;
            vec![SocketAddr::new(if far { "203.0.113.7" } else { "127.0.0.1" }.parse().unwrap(), port)]
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let port = PORT.load(Ordering::SeqCst);
        let from = crate::security::initiator::Initiator::person();
        let url = format!("http://turns.test:{port}/");
        let page = rt.block_on(crate::net::fetch_page_from(&url, &from)).expect("the address looked at is the one dialled");
        assert_eq!((page.base_url.as_str(), ASKED.load(Ordering::SeqCst)), (url.as_str(), 1), "one look, by whoever dials");
        assert_eq!(from.found(&url), Some(Space::Computer));
        let mut e = crate::AetherEngine::new();
        e.arriving(from);
        e.load_page(page, true);
        let here = |e: &crate::AetherEngine| { let _pg = crate::js::scope(&e.js_engine); crate::security::page_space() };
        assert_eq!(here(&e), Some(Space::Computer), "it goes with the document");
        assert_eq!(ASKED.load(Ordering::SeqCst), 1, "and is not asked for again");
        e.js_engine.as_mut().unwrap().eval_string("history.pushState(null, '', '/moved')").unwrap();
        e.tick();
        assert_eq!(here(&e), Some(Space::Computer), "whatever address it gives itself");
        e.load_html(&url, "<p>text", true);
        assert_eq!(here(&e), None, "the next document has its own");
        // Out of the cache it was found nowhere, not by the way there either.
        let kept = format!("http://near.test:{port}/kept");
        for (want, u) in [(Some(Space::Computer), kept.clone()), (None, kept.clone()), (None, format!("http://near.test:{port}/go?{kept}"))] {
            let from = crate::security::initiator::Initiator::person();
            let page = rt.block_on(crate::net::fetch_page_from(&u, &from)).unwrap();
            assert_eq!((page.base_url.as_str(), from.found(&page.base_url)), (kept.as_str(), want), "{u}");
        }
        // What a name says now is what counts for what a page asks of it, its own name too.
        let page = |space| RequestContext { has_page: true, client_url: "http://far.test/".into(), space, destination: "iframe".into(), ..RequestContext::none() };
        assert!(vet(&page(Some(Space::Internet)), "http://near.test/").is_err());
        assert!(vet(&page(Some(Space::Private)), "http://near.test/").is_ok());
        let far = vet(&page(Some(Space::Internet)), "http://far.test:81/").unwrap();
        assert_eq!(far, ["203.0.113.7:81".parse::<SocketAddr>().unwrap()], "to be dialled, and nothing else");
        *LOOK_UP.lock().unwrap() = Some(|_, port| vec![SocketAddr::new("127.0.0.1".parse().unwrap(), port)]);
        assert!(vet(&page(Some(Space::Internet)), "http://far.test/").is_err(), "a page of the internet whose own name is suddenly this computer");
        *LOOK_UP.lock().unwrap() = Some(|_, port| vec![SocketAddr::new("203.0.113.7".parse().unwrap(), port), SocketAddr::new("127.0.0.1".parse().unwrap(), port)]);
        assert!(vet(&page(Some(Space::Internet)), "http://far.test/").is_err(), "one of its addresses is enough");
        *LOOK_UP.lock().unwrap() = None;
        assert!(vet(&page(Some(Space::Internet)), "http://no-such-name.invalid/").is_err(), "a name that is not found is not left to be looked up again");
    }
}
