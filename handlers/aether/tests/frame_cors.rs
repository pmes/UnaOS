// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-CORS (LEDGER SR1773): a page shows a page of another site, asked for as a navigation is. What is asked and what
//! script is told is Chromium 158's (docs/dev/evidence/wave36-seat/aetherrealm/cors.txt, private.txt). Two sites on loopback:
//! 127.0.0.1, the page's, and localhost.

use aether::{frames, AetherEngine};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Seen {
    /// Connections made, whether or not anything was asked on them.
    connected: AtomicUsize,
    /// The host asked, the path, the fields.
    asked: Mutex<Vec<(String, String, Vec<(String, String)>)>>,
    now: AtomicUsize,
    most: AtomicUsize,
    /// `/slow` answers when this is up.
    go: AtomicBool,
}

impl Seen {
    fn of(&self, path: &str) -> Vec<(String, Vec<(String, String)>)> {
        self.asked.lock().unwrap().iter().filter(|a| a.1 == path).map(|a| (a.0.clone(), a.2.clone())).collect()
    }
    fn field(&self, path: &str, name: &str) -> String {
        self.of(path).last().and_then(|a| a.1.iter().find(|f| f.0 == name).map(|f| f.1.clone())).unwrap_or_else(|| "-".into())
    }
}

fn serve() -> (Arc<Seen>, u16) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Seen::default());
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (Ok(mut c), seen) = (c, s2.clone()) else { continue };
            seen.connected.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut b = vec![0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let text = String::from_utf8_lossy(&b[..n]).to_string();
                let mut lines = text.split("\r\n");
                let path = lines.next().unwrap_or("").split(' ').nth(1).unwrap_or("/").to_string();
                let fields: Vec<(String, String)> = lines.take_while(|l| !l.is_empty()).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())).collect();
                let host = fields.iter().find(|f| f.0 == "host").map(|f| f.1.split(':').next().unwrap().to_string()).unwrap_or_default();
                seen.asked.lock().unwrap().push((host, path.clone(), fields));
                let now = seen.now.fetch_add(1, Ordering::SeqCst) + 1;
                seen.most.fetch_max(now, Ordering::SeqCst);
                let (p, q) = path.split_once('?').unwrap_or((&path, ""));
                let mut body = "<title>ok</title><body>ok<script>top.postMessage('ran ' + location.href, '*')</script>".to_string();
                let (mut status, mut more, mut ty) = ("200 OK", String::new(), "text/html");
                match p {
                    "/go" => (status, more) = ("302 Found", format!("Location: {q}\r\n")),
                    "/deny" => more = "X-Frame-Options: DENY\r\n".into(),
                    "/same" => more = "X-Frame-Options: SAMEORIGIN\r\n".into(),
                    "/anc" => more = "Content-Security-Policy: frame-ancestors 'self'\r\n".into(),
                    "/noscript" => more = "Content-Security-Policy: script-src 'none'\r\n".into(),
                    "/boxed" => {
                        more = "Content-Security-Policy: sandbox allow-scripts\r\n".into();
                        body = "<script>top.postMessage('boxed ' + origin, '*')</script>".into();
                    }
                    "/404" => status = "404 Not Found",
                    "/204" => (status, body) = ("204 No Content", String::new()),
                    "/text" => ty = "text/plain",
                    "/dl" => ty = "application/octet-stream",
                    "/hop" => body = format!("<iframe src='http://127.0.0.1:{port}/{q}'></iframe>"),
                    "/self" => body = format!("<iframe src='/{q}'></iframe>"),
                    "/ask" => body = format!("<script>fetch('http://127.0.0.1:{port}/asked', {{mode: 'no-cors', credentials: 'include'}})</script>"),
                    "/link" => body = "<a id=l href=/x>l</a><script>l.click()</script>".into(),
                    "/crowd" => std::thread::sleep(Duration::from_millis(5)),
                    "/slow" => {
                        let end = Instant::now() + Duration::from_secs(40);
                        while !seen.go.load(Ordering::SeqCst) && Instant::now() < end {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                    _ => {}
                }
                seen.now.fetch_sub(1, Ordering::SeqCst);
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (seen, port)
}

fn engine() -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-cors");
    AetherEngine::new()
}

const TELL: &str = "<script>var L = []; onmessage = e => L.push(e.data)</script>";

/// The page at `url` with a frame for each address.
fn page(e: &mut AetherEngine, url: &str, srcs: &[String]) {
    let frames: String = srcs.iter().enumerate().map(|(i, s)| format!("<iframe id=f{i} src=\"{s}\" onload=\"L.push('load {i}')\"></iframe>")).collect();
    e.load_html(url, &format!("<!doctype html>{TELL}{frames}"), true);
}

fn quiet(e: &mut AetherEngine) {
    let (end, mut still) = (Instant::now() + Duration::from_secs(90), 0);
    while still < 3 {
        assert!(Instant::now() < end, "never quiet");
        let moved = turn(e);
        still = if moved || frames::busy() { 0 } else { still + 1 };
    }
}

fn turn(e: &mut AetherEngine) -> bool {
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 200);
    let moved = e.tick();
    e.render_frame();
    moved
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

/// What script around frame `i` can say of it.
fn told(e: &mut AetherEngine, i: usize) -> String {
    eval(e, &format!("(function(f){{var d,w;try{{d=f.contentDocument&&f.contentDocument.URL}}catch(x){{d=x.name}}try{{w=f.contentWindow.location.href}}catch(x){{w=x.name}}return d+' '+w+' '+f.contentWindow.length+' '+L.filter(x=>x=='load {i}').length}})(f{i})"))
}

const SHUT: &str = "null SecurityError 0 1";

#[test]
fn a_page_of_another_site_is_shown_and_runs() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = engine();
    page(&mut e, &format!("{a}/page?q"), &[format!("{a}/x"), format!("{b}/y")]);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).sort().join()"), format!("ran {a}/x,ran {b}/y"));
    assert_eq!((told(&mut e, 0), told(&mut e, 1)), (format!("{a}/x {a}/x 0 1"), SHUT.into()));
    let f = |p: &str| ["sec-fetch-site", "sec-fetch-mode", "sec-fetch-dest", "referer", "origin", "upgrade-insecure-requests"].map(|n| seen.field(p, n)).join(" ");
    assert_eq!(f("/x"), format!("same-origin navigate iframe {a}/page?q - 1"));
    assert_eq!(f("/y"), format!("cross-site navigate iframe {a}/ - 1"));
    // A link in it is asked for by it, not by the page.
    page(&mut e, &format!("{a}/page"), &[format!("{b}/link")]);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).join()"), format!("ran {b}/x"));
    assert_eq!(f("/x"), format!("same-origin navigate iframe {b}/link - 1"));
}

/// A frame that was refused, one that failed and one that loaded are one to the script around them; where no document came,
/// the empty one stays and nothing is told.
#[test]
fn script_is_told_nothing_of_a_refusal() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = engine();
    let shut = ["/deny", "/same", "/anc", "/x", "/404", "/text", "/noscript"].map(|p| format!("{b}{p}"));
    page(&mut e, &format!("{a}/page"), &shut);
    quiet(&mut e);
    for i in 0..shut.len() {
        assert_eq!(told(&mut e, i), SHUT, "{}", shut[i]);
    }
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).sort().join()"), format!("ran {b}/404,ran {b}/x"), "what was refused, or may run nothing, ran nothing");
    // The page's own site: the first is nobody's, the others are the page's to read.
    page(&mut e, &format!("{a}/page"), &["/deny", "/same", "/anc"].map(|p| format!("{a}{p}")));
    quiet(&mut e);
    assert_eq!([0, 1, 2].map(|i| told(&mut e, i)), [SHUT.into(), format!("{a}/same {a}/same 0 1"), format!("{a}/anc {a}/anc 0 1")]);
    // Every document around it is asked, not the nearest one.
    seen.asked.lock().unwrap().clear();
    page(&mut e, &format!("{a}/page"), &[format!("{b}/hop?same"), format!("{b}/hop?anc"), format!("{b}/hop?x")]);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).join()"), format!("ran {a}/x"));
    assert_eq!(seen.of("/same").len() + seen.of("/anc").len(), 2);
    // The nearest is of its own site and the page is not.
    seen.asked.lock().unwrap().clear();
    page(&mut e, &format!("{a}/page"), &[format!("{b}/self?same"), format!("{b}/self?anc"), format!("{b}/self?x")]);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).join()"), format!("ran {b}/x"));
    assert_eq!(seen.of("/same").len() + seen.of("/anc").len(), 2);
    // Nobody there, and no document.
    page(&mut e, &format!("{a}/page"), &["http://localhost:1/".into(), format!("{b}/204"), format!("{b}/dl"), "file:///etc/hostname".into()]);
    quiet(&mut e);
    assert_eq!([0, 1, 2, 3].map(|i| told(&mut e, i)), [SHUT, "about:blank about:blank 0 0", "about:blank about:blank 0 0", "about:blank about:blank 0 0"]);
    // Its own policy boxes it.
    page(&mut e, &format!("{a}/page"), &[format!("{a}/boxed")]);
    quiet(&mut e);
    assert_eq!((told(&mut e, 0), eval(&mut e, "L.filter(x => x[0] == 'b').join()")), (SHUT.into(), "boxed null".into()));
}

/// `frame-src` at every hop: a chain that starts well and one that ends well are refused alike.
#[test]
fn frame_src_is_asked_at_every_hop() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = engine();
    aether::security::set_document_headers(&format!("{a}/policed"), &[("content-security-policy".into(), "frame-src 'self' blob:".into())]);
    page(&mut e, &format!("{a}/policed"), &[format!("{b}/x"), format!("{a}/x"), format!("{a}/go?{b}/y"), format!("{b}/go?{a}/z"), "data:text/html,<script>top.postMessage('ran data','*')</script>".into()]);
    quiet(&mut e);
    assert_eq!([0, 2, 3, 4].map(|i| told(&mut e, i)), [SHUT; 4]);
    assert_eq!((told(&mut e, 1), eval(&mut e, "L.filter(x => x.startsWith('ran')).join()")), (format!("{a}/x {a}/x 0 1"), format!("ran {a}/x")));
    let asked: Vec<String> = seen.asked.lock().unwrap().iter().map(|a| format!("{}{}", a.0, a.1.split('?').next().unwrap())).collect();
    assert_eq!(asked.iter().filter(|a| *a != "127.0.0.1/x").collect::<Vec<_>>(), ["127.0.0.1/go"], "the refused were not asked for");
}

/// Eight frames of other sites have an engine; the ninth is shown and runs nothing.
#[test]
fn the_ninth_runs_nothing() {
    let (_, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = engine();
    page(&mut e, &format!("{a}/page"), &(0..9).map(|i| format!("{b}/x?{i}")).collect::<Vec<_>>());
    quiet(&mut e);
    assert_eq!(eval(&mut e, "[L.filter(x => x.startsWith('ran')).length, L.filter(x => x.startsWith('load')).length].join()"), "8,9");
    assert_eq!([0, 4, 8].map(|i| told(&mut e, i)), [SHUT; 3]);
}

/// A page of 1,000 iframes: six are asked for at a time, 128 in all, and the console says it once.
#[test]
fn a_thousand_frames() {
    let (seen, port) = serve();
    let mut e = engine();
    page(&mut e, &format!("http://127.0.0.1:{port}/page"), &(0..1000).map(|i| format!("http://127.0.0.1:{port}/crowd?{i}")).collect::<Vec<_>>());
    quiet(&mut e);
    let (all, most) = (seen.asked.lock().unwrap().len(), seen.most.load(Ordering::SeqCst));
    assert!((100..=128).contains(&all) && (2..=6).contains(&most), "{all} asked for, {most} at once");
    assert_eq!(aether::js::console_lines().iter().filter(|l| l.1.contains("more frames than Aether shows")).count(), 1);
}

/// An answer nobody waits for any more is not shown: another address, no iframe, another page.
#[test]
fn a_late_answer_is_dropped() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    for site in [&a, &b] {
        let hold = |e: &mut AetherEngine| {
            seen.go.store(false, Ordering::SeqCst);
            let n = seen.of("/slow").len();
            page(e, &format!("{a}/page"), &[format!("{site}/slow")]);
            let end = Instant::now() + Duration::from_secs(20);
            while seen.of("/slow").len() == n {
                assert!(Instant::now() < end);
                turn(e);
            }
        };
        let free = |e: &mut AetherEngine| {
            seen.go.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(150));
            quiet(e);
        };
        let mut e = engine();
        hold(&mut e);
        eval(&mut e, &format!("f0.src = '{site}/new'"));
        free(&mut e);
        assert_eq!(eval(&mut e, "L.sort().join()"), format!("load 0,ran {site}/new"), "{site}: another address");
        hold(&mut e);
        eval(&mut e, "f0.srcdoc = 'here'");
        free(&mut e);
        assert_eq!(eval(&mut e, "L.join() + f0.contentDocument.body.textContent"), "load 0here", "{site}: a document of the page's");
        hold(&mut e);
        eval(&mut e, "var f = f0; f.remove()");
        free(&mut e);
        assert_eq!(eval(&mut e, "L.join() + f.contentWindow"), "null", "{site}: no iframe");
        hold(&mut e);
        e.load_html(&format!("{a}/other"), &format!("<!doctype html>{TELL}<iframe id=f0></iframe>"), true);
        free(&mut e);
        assert_eq!(eval(&mut e, "L.join() + ' ' + f0.contentWindow.location.href"), " about:blank", "{site}: another page");
    }
}

/// `data:`, `blob:` and `javascript:` frames, as they were.
#[test]
fn the_other_schemes() {
    let (_, port) = serve();
    let mut e = engine();
    let html = r#"<iframe id=f0 src="data:text/html,<script>top.postMessage('ran ' + origin, '*')</script>" onload="L.push('load 0')"></iframe>
        <iframe id=f1 src="javascript:'<p>made</p>'" onload="L.push('load 1')"></iframe><iframe id=f2 onload="L.push('load 2')"></iframe>
        <script>f2.src = URL.createObjectURL(new Blob(["<scr" + "ipt>top.postMessage('ran ' + origin, '*')</scr" + "ipt>"], {type: 'text/html'}))</script>"#;
    e.load_html(&format!("http://127.0.0.1:{port}/page"), &format!("<!doctype html>{TELL}{html}"), true);
    quiet(&mut e);
    assert_eq!(told(&mut e, 0), SHUT);
    assert_eq!(eval(&mut e, "f1.contentDocument.body.textContent"), "made");
    assert!(told(&mut e, 2).starts_with("blob:http://127.0.0.1"), "{}", told(&mut e, 2));
    assert_eq!(eval(&mut e, "L.filter(x => x.startsWith('ran')).sort().join()"), format!("ran http://127.0.0.1:{port},ran null"));
}

/// Cookies go by the site of the page and of every document around the frame; a frame is no top-level navigation, so another
/// site's `Lax` ones stay at home.
#[test]
fn cookies_by_the_page_and_all_around() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = engine();
    for site in [&a, &b] {
        for c in ["strict=1; SameSite=Strict", "lax=1; SameSite=Lax", "none=1; SameSite=None; Secure", "plain=1"] {
            let u = gneiss_pal::api::http::Url::parse(site).unwrap();
            assert!(aether::net::cookie_jar().lock().unwrap().set_cookie(&u, c, 1_700_000_000, true));
        }
    }
    let sorted = |p: &str| {
        let mut v: Vec<String> = seen.field(p, "cookie").split("; ").map(str::to_string).collect();
        v.sort();
        v.join(" ")
    };
    page(&mut e, &format!("{a}/page"), &[format!("{a}/x"), format!("{b}/y"), format!("{b}/go?{a}/z"), format!("{b}/hop?inner"), format!("{b}/ask")]);
    quiet(&mut e);
    let all = "lax=1 none=1 plain=1 strict=1";
    assert_eq!((sorted("/x").as_str(), sorted("/y").as_str()), (all, "none=1"), "the page's site, and another's");
    assert_eq!(sorted("/z"), all, "to the page's site by way of another");
    assert_eq!(sorted("/inner"), "none=1", "the page's site inside another's");
    assert_eq!(sorted("/asked"), "none=1", "asked of the page's site by a script of another's");
    // The same over https, and for a window of its own: asked of the rule itself.
    let u = gneiss_pal::api::http::Url::parse("https://elsewhere.example/").unwrap();
    for c in ["strict=1; SameSite=Strict", "lax=1; SameSite=Lax", "none=1; SameSite=None; Secure", "plain=1"] {
        assert!(aether::net::cookie_jar().lock().unwrap().set_cookie(&u, c, 1_700_000_000, true));
    }
    e.load_html("https://here.example/", "<p>x", true);
    let asks = aether::security::frame_load::context("iframe");
    assert_eq!(aether::security::cookie_header(&asks, "https://elsewhere.example/", "GET").as_deref(), Some("none=1"));
    let mut top = aether::security::cookie_header(&aether::security::frame_load::context("document"), "https://elsewhere.example/", "GET").unwrap().split("; ").map(str::to_string).collect::<Vec<_>>();
    top.sort();
    assert_eq!(top.join(" "), "lax=1 none=1 plain=1", "a window of its own is a top-level navigation");
}

/// A page from the internet does not reach into the person's own network by a frame: nothing is even asked.
#[test]
fn a_frame_does_not_reach_into_the_persons_network() {
    let (seen, port) = serve();
    let mut e = engine();
    for from in ["http://8.8.8.8/", "http://page.test/"] {
        page(&mut e, from, &[format!("http://127.0.0.1:{port}/x"), format!("http://localhost:{port}/x")]);
        quiet(&mut e);
        // Script sees what it sees of any frame of another site; the console says it, once for each.
        assert_eq!([0, 1].map(|i| told(&mut e, i)), [SHUT; 2], "{from}");
        assert_eq!((seen.connected.load(Ordering::SeqCst), eval(&mut e, "L.filter(x => x.startsWith('ran')).length")), (0, "0".into()), "{from}");
        assert_eq!(aether::js::console_lines().iter().filter(|l| l.1.contains("Refused to show")).count(), 2, "{from}");
    }
    // Nor by a frame of nobody's in it.
    e.load_html("http://8.8.8.8/", &format!("<!doctype html>{TELL}<iframe id=f0 sandbox=allow-scripts srcdoc=\"<iframe src='http://127.0.0.1:{port}/x'></iframe>\"></iframe>"), true);
    quiet(&mut e);
    assert_eq!(seen.connected.load(Ordering::SeqCst), 0);
    // By script it is any frame of another site that loaded: all that can be asked of the two is the same.
    let all = "(function(f, i){var t = g => {try {return String(g())} catch (x) {return x.name + ': ' + x.message}}, w = f.contentWindow;\
        return [() => f.contentDocument, () => w.document, () => w.location.href, () => w.length, () => w.closed, () => w.frames === w, () => w.parent === window, () => w.top === window, () => w.opener, () => w.origin, () => w.name,\
        () => Object.getOwnPropertyNames(w).join(), () => w.frameElement, () => w.postMessage(1, '*'), () => f.offsetWidth + 'x' + f.offsetHeight, () => L.filter(x => x == 'load ' + i).length,\
        () => performance.getEntriesByType('resource').length].map(t).join('|')})";
    let mut say = |from: &str, src: String| {
        page(&mut e, from, &[src]);
        quiet(&mut e);
        eval(&mut e, &format!("{all}(f0, 0)"))
    };
    let refused = say("http://page.test/", format!("http://127.0.0.1:{port}/x"));
    let (before, loaded) = (seen.connected.load(Ordering::SeqCst), say("http://page.localhost/", format!("http://127.0.0.1:{port}/x")));
    assert_eq!((before, seen.connected.load(Ordering::SeqCst)), (0, 1));
    assert_eq!(refused, loaded);
    assert!(refused.starts_with("null|SecurityError"), "{refused}");
    // A page of this computer may.
    page(&mut e, &format!("http://localhost:{port}/page"), &[format!("http://127.0.0.1:{port}/x")]);
    quiet(&mut e);
    assert_eq!((seen.connected.load(Ordering::SeqCst), eval(&mut e, "L.filter(x => x.startsWith('ran')).length")), (2, "1".into()));
}

/// What a frame was refused for is said by the page it is in, and by no other page of the program.
#[test]
fn a_refusal_is_said_where_it_belongs() {
    let (seen, port) = serve();
    let stop = Arc::new(AtomicBool::new(false));
    let others: Vec<_> = (0..3)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut e = engine();
                while !stop.load(Ordering::SeqCst) {
                    e.load_html("http://127.0.0.1/other", "<p>x<script>fetch('data:,x')</script>", true);
                    turn(&mut e);
                    assert!(!aether::js::console_lines().iter().any(|l| l.1.contains("of 'http://page.test/said")), "another page says it");
                }
            })
        })
        .collect();
    let mut e = engine();
    for n in 0..12 {
        page(&mut e, &format!("http://page.test/said{n}"), &[format!("http://127.0.0.1:{port}/x")]);
        quiet(&mut e);
        assert_eq!(aether::js::console_lines().iter().filter(|l| l.1.contains("Refused to show")).count(), 1, "{n}");
    }
    stop.store(true, Ordering::SeqCst);
    others.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(seen.connected.load(Ordering::SeqCst), 0);
}

/// The page's `load` waits for every frame: one that is there, one that is refused, one that fails and one that is slow.
#[test]
fn the_page_loads_after_its_frames() {
    let (seen, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    // As a shell drives it: `settle` is a driver's, and gives an owed `load` when its time is up (SR1223).
    let live = |e: &mut AetherEngine| {
        e.tick();
        e.render_frame();
        std::thread::sleep(Duration::from_millis(4));
    };
    let mut e = engine();
    let srcs = [format!("{b}/x"), format!("{b}/deny"), "http://localhost:1/".into(), format!("{b}/slow")];
    let frames: String = srcs.iter().enumerate().map(|(i, s)| format!("<iframe src=\"{s}\" onload=\"L.push('load {i}')\"></iframe>")).collect();
    e.load_html(&format!("{a}/page"), &format!("<!doctype html><script>var L = []; addEventListener('load', () => L.push('page'))</script>{frames}"), true);
    let end = Instant::now() + Duration::from_secs(30);
    while eval(&mut e, "L.length") != "3" || seen.of("/slow").is_empty() {
        assert!(Instant::now() < end, "{}", eval(&mut e, "L.join()"));
        live(&mut e);
    }
    (0..20).for_each(|_| live(&mut e));
    assert_eq!(eval(&mut e, "L.sort().join() + document.readyState"), "load 0,load 1,load 2interactive");
    seen.go.store(true, Ordering::SeqCst);
    while eval(&mut e, "L.includes('page')") != "true" {
        assert!(Instant::now() < end, "no load");
        live(&mut e);
    }
    assert_eq!(eval(&mut e, "L.slice(3).join()"), "load 3,page");
}

mod loopback; // SR1885: no request leaves this computer
