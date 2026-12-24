// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-COOKIE-SITE-MEDIA (LEDGER SR1892): a client that asks, at every hop, what the hop may carry.
//!
//! CHARTER: shared host library (gneiss_pal); the rule itself is its caller's.
//!
//! A cookie jar in a client sends each host its own cookies, whoever asks. A web page may not have that: what a request carries
//! goes by the page that causes it, and a redirect is another question than the request it answers. A client made with
//! [`Hops`] has no jar. Before each hop that goes to the network it asks for the `Cookie` field, or is refused; after the head
//! of each answer it hands over the `Set-Cookie` values. An answer out of the cache is no hop: nothing is asked and nothing kept.

use super::http::{Error, Url};
use http_core::{h1::ResponseHead, host::Request};
use std::net::SocketAddr;
use std::sync::Arc;

/// What one hop carries.
#[derive(Clone, Debug, Default)]
pub struct Carry {
    pub cookie: Option<String>,
    /// The addresses to connect to, and to no other; empty: the host is looked up (SR1893).
    pub at: Vec<SocketAddr>,
}

/// Asked on the thread that sends, once a hop.
pub trait Hops: Send + Sync {
    /// What the request to `url` carries, or why it is not made.
    fn before(&self, url: &Url, method: &str) -> Result<Carry, String>;
    /// The `Set-Cookie` values of the answer to it.
    fn after(&self, url: &Url, method: &str, set_cookie: &[&str]);
}

pub(crate) type Hook = Option<Arc<dyn Hops>>;

pub(crate) fn before(hook: &Hook, wire: &mut Request) -> Result<(), Error> {
    let Some(h) = hook else { return Ok(()) };
    let carry = h.before(&wire.url, &wire.method).map_err(Error::new)?;
    wire.at = carry.at;
    if let Some(c) = carry.cookie.filter(|_| !wire.headers.contains("cookie")) {
        let _ = wire.headers.set("Cookie", &c);
    }
    Ok(())
}

/// The same off the caller's thread, which may be the one that draws: a rule may look a name up.
pub(crate) async fn before_elsewhere(hook: &Hook, mut wire: Request) -> Result<Request, Error> {
    if hook.is_none() {
        return Ok(wire);
    }
    let (hook, (tx, rx)) = (hook.clone(), tokio::sync::oneshot::channel());
    let t = std::thread::Builder::new().name("http-before".into()).spawn(move || {
        let r = before(&hook, &mut wire).map(|()| wire);
        let _ = tx.send(r);
    });
    t.map_err(|e| Error::new(e.to_string()))?;
    rx.await.map_err(|_| Error::new("the rule of a request failed"))?
}

pub(crate) fn after(hook: &Hook, req: &Request, head: &ResponseHead) {
    let Some(h) = hook else { return };
    let set: Vec<&str> = head.headers.get_all("set-cookie").collect();
    if !set.is_empty() {
        h.after(&req.url, &req.method, &set);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::http::{blocking, CacheMode, Client, CookieJar, HttpCache};
    use std::io::{Read, Write};
    use std::sync::Mutex;
    use std::time::Duration;

    /// Says what it was asked; refuses `/no`.
    #[derive(Default)]
    struct Told(Mutex<Vec<String>>);

    impl Hops for Told {
        fn before(&self, url: &Url, method: &str) -> Result<Carry, String> {
            self.0.lock().unwrap().push(format!("{method} {}", url.pathname()));
            if url.pathname() == "/no" {
                return Err("not this one".into());
            }
            Ok(Carry { at: Vec::new(), cookie: Some(format!("for={}", &url.pathname()[1..])) })
        }
        fn after(&self, url: &Url, _: &str, set: &[&str]) {
            self.0.lock().unwrap().push(format!("{} set {}", url.pathname(), set.join(",")));
        }
    }

    /// Answers with what it was sent as `Cookie`; `/go-x` sends on to `/x`, `/old` may be shown stale while it is asked again.
    fn serve() -> (u16, Arc<Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, seen) = (l.local_addr().unwrap().port(), Arc::new(Mutex::new(Vec::new())));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                let t = String::from_utf8_lossy(&b[..n]).to_string();
                let path = t.split(' ').nth(1).unwrap_or("").to_string();
                let cookie = t.lines().filter_map(|l| l.strip_prefix("Cookie: ")).collect::<Vec<_>>().join(" and ");
                s2.lock().unwrap().push(format!("{path} {cookie}"));
                let (st, more) = match path.strip_prefix("/go-") {
                    Some(to) => ("302 Found", format!("Location: /{to}\r\n")),
                    None if path == "/old" => ("200 OK", "Cache-Control: max-age=0, stale-while-revalidate=600\r\n".into()),
                    None => ("200 OK", "Cache-Control: no-store\r\n".into()),
                };
                let _ = write!(c, "HTTP/1.1 {st}\r\n{more}Set-Cookie: from={}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok", &path[1..]);
            }
        });
        (port, seen)
    }

    fn drain<T>(m: &Mutex<Vec<T>>) -> Vec<T> {
        std::mem::take(&mut *m.lock().unwrap())
    }

    #[test]
    fn each_hop_is_asked() {
        let (port, seen) = serve();
        let told = Arc::new(Told::default());
        let jar = Arc::new(Mutex::new(CookieJar::new()));
        jar.lock().unwrap().set_cookie(&Url::parse("http://127.0.0.1/").unwrap(), "jar=1", 0, true);
        let at = |p: &str| format!("http://127.0.0.1:{port}{p}");
        // Whichever is said last, a client with a rule has no jar.
        let c = blocking::ClientBuilder::new().hops(told.clone()).cookie_jar(jar.clone()).build().unwrap();
        assert_eq!(c.get(&at("/go-a")).send().unwrap().text().unwrap(), "ok");
        assert_eq!(drain(&told.0), ["GET /go-a", "/go-a set from=go-a", "GET /a", "/a set from=a"]);
        assert_eq!(drain(&seen), ["/go-a for=go-a", "/a for=a"]);
        // Refused at the first hop, and on the way: nothing is asked of the place itself.
        assert!(c.get(&at("/no")).send().err().unwrap().to_string().contains("not this one"));
        assert!(c.get(&at("/go-no")).send().is_err());
        assert_eq!(drain(&seen), ["/go-no for=go-no"]);
        drain(&told.0);
        // The async client the same, for whom each request says.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let shared = Client::builder().hops(Arc::new(Told::default())).build().unwrap();
        let text = rt.block_on(async { shared.with_hops(told.clone()).get(at("/go-b")).send().await.unwrap().text().await.unwrap() });
        assert_eq!((text.as_str(), drain(&told.0)), ("ok", ["GET /go-b", "/go-b set from=go-b", "GET /b", "/b set from=b"].map(String::from).to_vec()));
        assert!(rt.block_on(shared.with_hops(told.clone()).get(at("/go-no")).send()).is_err());
        assert_eq!(drain(&seen), ["/go-b for=go-b", "/b for=b", "/go-no for=go-no"]);
        assert_eq!(jar.lock().unwrap().cookies().len(), 1, "nothing went into the jar");
    }

    /// Out of the cache nothing is asked; what is asked again behind it goes by the rule too.
    #[test]
    fn the_cache_is_no_hop() {
        let (port, seen) = serve();
        let told = Arc::new(Told::default());
        let c = blocking::ClientBuilder::new().hops(told.clone()).cache(Arc::new(HttpCache::memory(1 << 20))).build().unwrap();
        let get = |mode| c.get(&format!("http://127.0.0.1:{port}/old")).cache_mode(mode).send().unwrap().text().unwrap();
        get(CacheMode::Default);
        drain(&told.0);
        drain(&seen);
        assert_eq!(get(CacheMode::ForceCache), "ok");
        assert!(drain(&told.0).is_empty() && drain(&seen).is_empty());
        assert_eq!(get(CacheMode::Default), "ok");
        for _ in 0..2000 {
            if told.0.lock().unwrap().len() == 2 { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((drain(&told.0), drain(&seen)), (vec!["GET /old".to_string(), "/old set from=old".into()], vec!["/old for=old".to_string()]));
    }

    /// SR1893: the addresses a rule gives are the ones connected to, and a connection that is kept open for one of them serves no
    /// request that was given another.
    #[test]
    fn the_address_given_is_the_one_dialled() {
        struct To(Mutex<Vec<std::net::SocketAddr>>);
        impl Hops for To {
            fn before(&self, _: &Url, _: &str) -> Result<Carry, String> {
                Ok(Carry { cookie: None, at: vec![self.0.lock().unwrap()[0]] })
            }
            fn after(&self, _: &Url, _: &str, _: &[&str]) {}
        }
        let one = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = one.local_addr().unwrap().port();
        let two = std::net::TcpListener::bind(("127.0.0.2", port)).unwrap();
        for l in [one, two] {
            let me = l.local_addr().unwrap().ip().to_string();
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    let me = me.clone();
                    std::thread::spawn(move || {
                        let mut b = [0u8; 4096];
                        while c.read(&mut b).is_ok_and(|n| n > 0) {
                            let _ = write!(c, "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\r\n{me}", me.len());
                        }
                    });
                }
            });
        }
        let to = Arc::new(To(Mutex::new(Vec::new())));
        let (rt, url) = (tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(), format!("http://name.test:{port}/"));
        let (c, d) = (blocking::ClientBuilder::new().hops(to.clone()).build().unwrap(), Client::builder().no_proxy().hops(to.clone()).build().unwrap());
        for at in ["127.0.0.1", "127.0.0.2", "127.0.0.2", "127.0.0.1"] {
            *to.0.lock().unwrap() = vec![std::net::SocketAddr::new(at.parse().unwrap(), port)];
            assert_eq!(c.get(&url).send().unwrap().text().unwrap(), at);
            assert_eq!(rt.block_on(async { d.get(&url).send().await.unwrap().text().await.unwrap() }), at);
        }
    }
}
