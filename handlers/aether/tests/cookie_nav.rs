// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-NAVIGATION-COOKIES (LEDGER SR1896): the cookies a navigation is sent with, by who caused it: Chromium 158's
//! (docs/dev/evidence/wave36-seat/aethercookie/cookies2.txt, cookies3.txt). 127.0.0.1 is the page's site, localhost another. The
//! shell's part is played by [`Shell`], as `vessels/aether-shell` has it (`the_shell_says_who`).

use aether::security::initiator::Initiator;
use aether::{chrome::host, forms::HttpMethod, net, AetherEngine};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const KINDS: [&str; 4] = ["strict=1; SameSite=Strict", "lax=1; SameSite=Lax", "none=1; SameSite=None; Secure", "plain=1"];
const ALL: &str = "lax none plain strict";
const LED: &str = "lax none plain";

type Asked = Arc<Mutex<Vec<String>>>;

/// Every request: `METHOD host path [cookies]`. `/go?u` sends on to `u`, `/dl` is a download, `/box` sandboxes itself; any other
/// path answers with what `pages` has for it.
fn serve(pages: impl Fn(&str, u16) -> String + Send + Sync + 'static) -> (Asked, u16) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (asked, pages) = (Asked::default(), Arc::new(pages));
    let a2 = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (asked, pages) = (a2.clone(), pages.clone());
            std::thread::spawn(move || {
                let mut b = vec![0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let text = String::from_utf8_lossy(&b[..n]).to_string();
                let mut first = text.split(' ');
                let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("/").trim_end_matches('?').to_string());
                let field = |k: &str| text.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
                let mut names: Vec<String> = field("cookie").split("; ").filter_map(|c| c.split_once('=')).map(|(n, _)| n.to_string()).collect();
                names.sort();
                asked.lock().unwrap().push(format!("{method} {} {path} [{}]", field("host").split(':').next().unwrap(), names.join(" ")));
                let (p, q) = path.split_once('?').unwrap_or((&path, ""));
                let (mut status, mut more, mut ty) = ("200 OK", String::new(), "text/html");
                match p {
                    "/go" => (status, more) = ("302 Found", format!("Location: {q}\r\n")),
                    "/dl" => ty = "application/octet-stream",
                    "/box" => more = "Content-Security-Policy: sandbox allow-scripts allow-forms allow-top-navigation\r\n".into(),
                    _ => {}
                }
                let body = pages(p, port);
                let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(head.as_bytes());
                if method != "HEAD" {
                    let _ = c.write_all(body.as_bytes());
                }
            });
        }
    });
    (asked, port)
}

/// What the shell does of a tab: `Tab::navigate`, `Tab::load`, the end of `Tab::handle`.
struct Shell {
    e: AetherEngine,
    rt: tokio::runtime::Runtime,
    asked: Asked,
    saved: Vec<String>,
}

impl Shell {
    fn new(asked: &Asked) -> Shell {
        let mut e = AetherEngine::new();
        e.handle_event(aether::api::events::Event::Resize(400, 300));
        Shell { e, rt: tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(), asked: asked.clone(), saved: Vec::new() }
    }

    fn navigate(&mut self, url: &str, from: Initiator) {
        match self.rt.block_on(host::probe_from(url, &from)) {
            host::Probe::Document => self.load(url, true, from),
            host::Probe::Download { url, name, total } => {
                let d = self.rt.block_on(host::download_from(1, 1, url, name, total, &from, |_| {}));
                self.saved.push(d.error.unwrap_or_default());
            }
        }
    }

    fn load(&mut self, url: &str, add: bool, from: Initiator) {
        let page = self.rt.block_on(net::fetch_page_from(url, &from));
        self.e.arriving(from);
        match page {
            Ok(p) => self.e.load_page(p, add),
            Err(e) => self.e.load_error_page(url, &e.to_string()),
        }
        self.turns();
    }

    fn typed(&mut self, url: &str) {
        self.navigate(url, Initiator::person());
        self.after();
    }

    fn turns(&mut self) {
        let end = Instant::now() + Duration::from_secs(60);
        let mut still = 0;
        while still < 3 {
            assert!(Instant::now() < end, "never quiet");
            aether::event_loop::settle(self.e.js_engine.as_mut().unwrap(), 100);
            let moved = self.e.tick();
            self.e.render_frame();
            still = if moved || aether::frames::busy() { 0 } else { still + 1 };
        }
    }

    fn go(&mut self, nav: aether::forms::OpenDocument, from: Initiator) {
        match nav.method {
            HttpMethod::Get => self.navigate(&nav.url, from),
            HttpMethod::Post => {
                let (html, url) = self.rt.block_on(net::post_document_from(&nav.url, nav.content_type.as_deref().unwrap_or_default(), &nav.body.unwrap_or_default(), &from)).unwrap();
                self.e.arriving(from);
                self.e.load_html(&url, &html, true);
                self.turns();
            }
        }
    }

    /// Carries out what the page staged, and what that page stages.
    fn after(&mut self) {
        for _ in 0..4 {
            if let Some(nav) = self.e.take_pending_nav() {
                let from = self.e.nav_initiator();
                self.go(nav, from);
            } else if let Some(url) = self.e.take_pending_traversal() {
                self.load(&url, false, self.e.entry_initiator());
            } else {
                return;
            }
        }
    }

    fn eval(&mut self, src: &str) {
        let r = self.e.js_engine.as_mut().unwrap().eval_string(src);
        assert!(r.is_ok(), "{r:?}");
        self.turns();
        self.after();
    }

    fn click(&mut self) {
        self.e.handle_event(aether::api::events::Event::MouseDown(20.0, 20.0));
        self.e.handle_event(aether::api::events::Event::MouseUp(20.0, 20.0));
        self.turns();
        self.after();
    }

    fn walk(&mut self, by: i32) {
        let url = self.e.traverse(by).expect("another document");
        self.load(&url, false, self.e.entry_initiator());
    }

    fn reload(&mut self) {
        let url = self.e.current_url();
        self.load(&url, false, self.e.entry_initiator());
    }

    /// The last request for `path` that was no probe.
    fn last(&self, path: &str) -> String {
        self.asked.lock().unwrap().iter().filter(|a| a.contains(&format!(" {path} ")) && !a.starts_with("HEAD")).last().cloned().unwrap_or_else(|| "never".into())
    }
}

static ONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "cookie-nav");
    let jar = net::cookie_jar();
    *jar.lock().unwrap() = gneiss_pal::api::http::CookieJar::new();
    for site in ["http://127.0.0.1/", "http://localhost/"] {
        for k in KINDS {
            assert!(jar.lock().unwrap().set_cookie(&gneiss_pal::api::http::Url::parse(site).unwrap(), &format!("{k}; Path=/"), 1_700_000_000, true));
        }
    }
    g
}

const AT: &str = "style='position:absolute;left:0;top:0;width:90px;height:90px'";

#[test]
fn by_who_caused_it() {
    let _one = alone();
    let (asked, port) = serve(|p, port| {
        let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
        match p {
            "/link" => format!("<a {AT} href='{b}/end'>x</a>"),
            "/link-own" => format!("<a {AT} href='{a}/end'>x</a>"),
            "/top" => format!("<a {AT} target=_top href='{b}/end'>x</a>"),
            "/get" => format!("<form action='{b}/end'><button {AT}>x</button></form>"),
            "/post" => format!("<form method=post action='{b}/end'><button {AT}>x</button></form>"),
            "/post-own" => format!("<form method=post action='{a}/end'><button {AT}>x</button></form>"),
            "/script" => format!("<script>location = '{b}/end'</script>"),
            "/way" => format!("<a {AT} href='{b}/go?{a}/end'>x</a>"),
            "/box" => format!("<a {AT} href='{a}/end'>x</a>"),
            _ => "<p>end".into(),
        }
    });
    let a = format!("http://127.0.0.1:{port}");
    let mut s = Shell::new(&asked);
    s.typed(&format!("http://localhost:{port}/end"));
    assert_eq!(s.last("/end"), format!("GET localhost /end [{ALL}]"), "typed");
    s.typed(&format!("http://localhost:{port}/go?{a}/end"));
    assert_eq!(s.last("/end"), format!("GET 127.0.0.1 /end [{ALL}]"), "typed, sent on");
    for (page, want) in [
        ("/link", format!("GET localhost /end [{LED}]")),
        ("/link-own", format!("GET 127.0.0.1 /end [{ALL}]")),
        ("/top", format!("GET localhost /end [{LED}]")),
        ("/get", format!("GET localhost /end [{LED}]")),
        // Chromium sends an unmarked cookie younger than two minutes with this; here it stays at home at any age.
        ("/post", "POST localhost /end [none]".to_string()),
        ("/post-own", format!("POST 127.0.0.1 /end [{ALL}]")),
        ("/script", format!("GET localhost /end [{LED}]")),
        ("/way", format!("GET 127.0.0.1 /end [{ALL}]")),
        ("/box", format!("GET 127.0.0.1 /end [{LED}]")),
    ] {
        asked.lock().unwrap().clear();
        s.typed(&format!("{a}{page}"));
        if page != "/script" {
            s.click();
        }
        let got = s.last("/end").replace("/end?", "/end");
        assert_eq!(got, want, "{page}");
        assert!(!asked.lock().unwrap().iter().any(|r| r.starts_with("HEAD localhost") && r.contains("strict")), "{page}: the probe before it too: {:?}", asked.lock().unwrap());
    }
    for (src, want) in [
        ("var f = document.createElement('form'); f.method = 'post'; f.action = 'B/end'; document.body.appendChild(f); f.submit()", "POST localhost /end [none]".to_string()),
        ("location.replace('B/end')", format!("GET localhost /end [{LED}]")),
        // What a page may say of itself changes nothing.
        ("history.pushState(null, '', '/end2'); document.title = 'http://localhost/'; location = 'B/end'", format!("GET localhost /end [{LED}]")),
    ] {
        asked.lock().unwrap().clear();
        s.typed(&format!("{a}/page"));
        s.eval(&src.replace('B', &format!("http://localhost:{port}")));
        assert_eq!(s.last("/end"), want, "{src}");
    }
    // No road there at all: a page's `<meta refresh>` is not followed.
    asked.lock().unwrap().clear();
    s.e.load_html(&format!("{a}/page"), &format!("<meta http-equiv=refresh content='0;url=http://localhost:{port}/end'>"), true);
    s.turns();
    s.after();
    assert_eq!(s.last("/end"), "never");
    // A new window: none without an act (SR1949); with one a tab, asked for as the page's.
    let open = [format!("window.open('http://localhost:{port}/end')"), format!("var f = document.createElement('form'); f.method = 'post'; f.target = '_blank'; f.action = 'http://localhost:{port}/end'; document.body.appendChild(f); f.submit()")];
    for (js, want) in open.iter().zip([format!("GET localhost /end [{LED}]"), "POST localhost /end [none]".to_string()]) {
        s.e.load_html(&format!("{a}/page"), "<p style='position:fixed;inset:0'>x</p>", true);
        s.eval(js);
        assert!(s.e.take_new_tabs().is_empty() && s.last("/end") == "never", "{js}: no act");
        s.e.handle_event(aether::api::events::Event::MouseDown(20.0, 20.0));
        s.eval(js);
        let tab = s.e.take_new_tabs().pop().expect("a tab");
        s.go(tab.nav, tab.from); // the shell gives it a tab of its own
        assert_eq!(s.last("/end"), want, "{js}");
        asked.lock().unwrap().clear();
    }
}

/// The frame that moves the page is the one that caused it, not the page around it.
#[test]
fn a_frame_that_moves_the_page() {
    let _one = alone();
    let (asked, port) = serve(|p, port| {
        let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
        let frame = |at: &str, more: &str| format!("<iframe {more} style='border:0;position:absolute;left:0;top:0' src='{at}'></iframe>");
        match p {
            "/own" => frame(&format!("{a}/f?{b}"), ""),
            "/other-a" => frame(&format!("{b}/fa"), ""),
            "/other-b" => frame(&format!("{b}/fb"), ""),
            "/boxed" => frame(&format!("{a}/fa"), "sandbox='allow-scripts allow-top-navigation'"),
            "/f" | "/fb" => format!("<div {AT} onclick=\"top.location='{b}/end'\">x</div>"),
            "/fa" => format!("<a {AT} target=_top href='{a}/end'>x</a>"),
            _ => "<p>end".into(),
        }
    });
    let mut s = Shell::new(&asked);
    for (page, want) in [
        ("/own", format!("GET localhost /end [{LED}]")),
        ("/other-a", format!("GET 127.0.0.1 /end [{LED}]")),
        ("/other-b", format!("GET localhost /end [{ALL}]")),
        ("/boxed", format!("GET 127.0.0.1 /end [{LED}]")),
    ] {
        asked.lock().unwrap().clear();
        s.typed(&format!("http://127.0.0.1:{port}{page}"));
        s.click();
        let end = Instant::now() + Duration::from_secs(30);
        while s.last("/end") == "never" && Instant::now() < end {
            s.turns();
            s.after();
        }
        assert_eq!(s.last("/end"), want, "{page}");
    }
}

/// Back, Forward and reload ask again as it was asked then; what the page there does itself is its own.
#[test]
fn an_entry_keeps_who_caused_it() {
    let _one = alone();
    let (asked, port) = serve(|p, port| if p == "/link" { format!("<a {AT} href='http://localhost:{port}/end'>x</a>") } else { "<p>end".into() });
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let (led, all) = (format!("GET localhost /end [{LED}]"), format!("GET localhost /end [{ALL}]"));
    let mut s = Shell::new(&asked);
    let mut then = |what: &str, want: &str, f: &mut dyn FnMut(&mut Shell)| {
        asked.lock().unwrap().clear();
        f(&mut s);
        assert_eq!(s.last("/end"), want, "{what}");
    };
    then("a link", &led, &mut |s| { s.typed(&format!("{a}/link")); s.click() });
    then("reloaded by the person", &led, &mut |s| s.reload());
    then("an entry the page made itself, reloaded", "never", &mut |s| { s.eval("history.pushState(null, '', '/end2')"); s.reload(); assert_eq!(s.last("/end2"), format!("GET localhost /end2 [{LED}]")); s.eval("history.back()") });
    then("Back by the person", &led, &mut |s| { s.typed(&format!("{a}/on")); s.walk(-1) });
    then("history.back() by a page of the same site", &led, &mut |s| { s.typed(&format!("{b}/on")); s.eval("history.back()") });
    then("Forward", &led, &mut |s| { s.walk(-1); s.walk(1) });
    then("location.reload() by the page there", &all, &mut |s| s.eval("location.reload()"));
    then("typed", &all, &mut |s| s.typed(&format!("{b}/end")));
    then("reloaded", &all, &mut |s| s.reload());
    then("history.back() by a page of another site to what was typed", &all, &mut |s| { s.typed(&format!("{a}/on")); s.eval("history.back()") });
}

/// A navigation a page staged, and the person was quicker: it is still that page's.
#[test]
fn a_page_that_is_gone_caused_it_still() {
    let _one = alone();
    let (asked, port) = serve(|_, _| "<p>x".into());
    let mut s = Shell::new(&asked);
    s.typed(&format!("http://127.0.0.1:{port}/page"));
    s.e.js_engine.as_mut().unwrap().eval_string(&format!("location = 'http://localhost:{port}/end'")).unwrap();
    s.e.tick();
    s.navigate(&format!("http://localhost:{port}/other"), Initiator::person());
    s.after();
    let got = s.last("/end");
    assert!(got == "never" || got == format!("GET localhost /end [{LED}]"), "{got}");
}

#[test]
fn a_download() {
    let _one = alone();
    let home = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cookie-nav-home");
    std::fs::create_dir_all(&home).unwrap();
    // No other thread of this test reads the environment: `alone`.
    unsafe { std::env::set_var("HOME", &home); std::env::set_var("XDG_CONFIG_HOME", &home) };
    let (asked, port) = serve(|p, port| if p == "/link" { format!("<a {AT} href='http://localhost:{port}/dl'>x</a>") } else { "data".into() });
    let mut s = Shell::new(&asked);
    s.typed(&format!("http://localhost:{port}/dl"));
    assert_eq!(s.last("/dl"), format!("GET localhost /dl [{ALL}]"), "typed");
    s.typed(&format!("http://127.0.0.1:{port}/link"));
    s.click();
    assert_eq!((s.last("/dl"), s.saved.len()), (format!("GET localhost /dl [{LED}]"), 2), "a page's link");
}

/// The shell passes on who caused each navigation: it has no call that does not say.
#[test]
fn the_shell_says_who() {
    let t = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vessels/aether-shell/src/main.rs")).unwrap();
    let n = |w: &str| t.matches(w).count();
    assert_eq!([n("fetch_page("), n("probe("), n("post_document_typed("), n("download_in_tab("), n("fetch_document")], [0; 5]);
    assert_eq!([n("fetch_page_from("), n("probe_from("), n("post_document_from("), n("download_from("), n(".arriving(from)")], [1, 1, 1, 1, 2]);
    assert_eq!((n("Initiator::person()"), n("entry_initiator()"), n("nav_initiator()")), (1, 4, 1), "a person only where an address was typed or opened");
}

mod loopback; // SR1885: no request leaves this computer
