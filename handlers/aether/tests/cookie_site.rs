// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-COOKIE-SITE-MEDIA (LEDGER SR1892): what cookies go with each kind of request a page causes, and which are kept from the
//! answer: Chromium 158's (docs/dev/evidence/wave36-seat/aetherselect/cookies.txt, aethercookie/cookies2.txt). Two sites on
//! loopback, 127.0.0.1 (the page's) and localhost, and a second port of 127.0.0.1: the page's site, another origin.

use aether::{net, AetherEngine};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Asked = Arc<Mutex<Vec<(String, String, String)>>>;
const KINDS: [&str; 4] = ["strict=1; SameSite=Strict", "lax=1; SameSite=Lax", "none=1; SameSite=None; Secure", "plain=1"];
const ALL: &str = "lax none plain strict";

/// (host:port, path, the names of the cookies) of every request. `/go?u` sends on to `u`; `?keep` answers with one cookie of each kind.
fn serve() -> (Asked, u16) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let asked = Asked::default();
    let a2 = asked.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (Ok(mut c), asked) = (c, a2.clone()) else { continue };
            std::thread::spawn(move || {
                let mut b = vec![0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let text = String::from_utf8_lossy(&b[..n]).to_string();
                let path = text.split(' ').nth(1).unwrap_or("/").to_string();
                let field = |k: &str| text.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
                let mut names: Vec<String> = field("cookie").split("; ").filter_map(|c| c.split_once('=')).map(|(n, _)| n.to_string()).collect();
                names.sort();
                asked.lock().unwrap().push((field("host"), path.clone(), names.join(" ")));
                let (p, q) = path.split_once('?').unwrap_or((&path, ""));
                let mut more = String::new();
                if q == "keep" {
                    more = KINDS.iter().map(|k| format!("Set-Cookie: {k}; Path=/\r\n")).collect();
                }
                if !field("sec-websocket-key").is_empty() {
                    let key = gneiss_pal::api::http::ws::accept_key(&field("sec-websocket-key"));
                    let _ = write!(c, "HTTP/1.1 101 x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {key}\r\n{more}\r\n");
                    std::thread::sleep(Duration::from_secs(20));
                    return;
                }
                let mut status = "200 OK";
                if p.contains("/doc-box") {
                    more += "Content-Security-Policy: sandbox allow-scripts\r\n";
                }
                if p == "/go" {
                    status = "302 Found";
                    more += &format!("Location: {q}\r\n");
                }
                let kind = p.rsplit('/').next().unwrap_or("");
                let (ty, body): (&str, Vec<u8>) = match kind.split('-').next().unwrap_or("") {
                    "css" => ("text/css", b"p{}".to_vec()),
                    "img" | "bg" | "poster" => ("image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg' width='2' height='2'/>".to_vec()),
                    "script" => ("text/javascript", b"1".to_vec()),
                    "es" => ("text/event-stream", b"data: x\n\n".to_vec()),
                    "doc" => ("text/html", BODY.lock().unwrap().get(&path).cloned().unwrap_or_default().into_bytes()),
                    _ => ("application/octet-stream", b"x".to_vec()),
                };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(&body);
            });
        }
    });
    (asked, port)
}

/// What a `/…/doc-…` path answers with.
static BODY: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn bake(sites: &[&str]) {
    let jar = net::cookie_jar();
    for site in sites {
        let u = gneiss_pal::api::http::Url::parse(site).unwrap();
        for k in KINDS {
            assert!(jar.lock().unwrap().set_cookie(&u, &format!("{k}; Path=/"), 1_700_000_000, true));
        }
    }
}

/// The names `site` would be sent if a person typed it.
fn kept(site: &str) -> String {
    let u = gneiss_pal::api::http::Url::parse(site).unwrap();
    let mut v: Vec<String> = net::cookie_jar().lock().unwrap().cookie_header(&u, 1_700_000_001, true).unwrap_or_default().split("; ").filter_map(|c| c.split_once('=')).map(|(n, _)| n.to_string()).collect();
    v.sort();
    v.join(" ")
}

/// One jar in a process, so one test at a time.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "cookie-site");
    // Films are kept by address, and a port comes round again: what an earlier run kept would not be asked for.
    let films = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cookie-site-media");
    let _ = std::fs::remove_dir_all(&films);
    aether::media::set_cache_dir(&films);
    *net::cookie_jar().lock().unwrap() = gneiss_pal::api::http::CookieJar::new();
    g
}

/// The cookies the request for `path` came with; waits for it, turning the engine.
fn came(asked: &Asked, e: &mut Option<AetherEngine>, path: &str) -> String {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(a) = asked.lock().unwrap().iter().find(|a| a.1 == path) {
            return if a.2.is_empty() { "-".into() } else { a.2.clone() };
        }
        assert!(Instant::now() < end, "never asked for {path}: {:?}", asked.lock().unwrap());
        if let Some(e) = e {
            turn(e);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn turn(e: &mut AetherEngine) {
    if let Some(js) = e.js_engine.as_mut() {
        aether::event_loop::settle(js, 50);
    }
    e.tick();
    e.render_frame();
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

/// What each kind is asked with: of the page's own origin, of its site, of another site. A font, a module, a plain EventSource
/// and a track carry none to any other origin.
fn want(kind: &str) -> [&'static str; 3] {
    match kind {
        "font" | "module" | "es" | "track" => [ALL, "-", "-"],
        _ => [ALL, ALL, "none"],
    }
}

fn check(asked: &Asked, e: &mut Option<AetherEngine>, kinds: &[&str], tag: &str, want: impl Fn(&str) -> [&'static str; 3]) {
    let mut bad = Vec::new();
    for k in kinds {
        let got = ["own", "site", "other"].map(|w| came(asked, e, &format!("/{w}/{k}-{tag}")));
        if got != want(k).map(str::to_string) {
            bad.push(format!("{k}: {got:?}, not {:?}", want(k)));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The three places a page asks: (name, address).
fn places(port: u16, second: u16) -> [(&'static str, String); 3] {
    [("own", format!("http://127.0.0.1:{port}")), ("site", format!("http://127.0.0.1:{second}")), ("other", format!("http://localhost:{port}"))]
}

const FROM_THE_PAGE: [&str; 5] = ["css", "script", "font", "img", "bg"];

#[test]
fn a_page_load() {
    let _one = alone();
    let ((asked, port), (asked2, second)) = (serve(), serve());
    bake(&["http://127.0.0.1/", "http://localhost/"]);
    let mut html = "<!doctype html><p>x".to_string();
    for (w, at) in places(port, second) {
        html += &format!("<link rel=stylesheet href='{at}/{w}/css-p'><script src='{at}/{w}/script-p'></script><script type=module src='{at}/{w}/module-p'></script><img src='{at}/{w}/img-p'><link rel=stylesheet crossorigin href='{at}/{w}/css-anon'><script crossorigin src='{at}/{w}/script-anon'></script><link rel=stylesheet crossorigin=use-credentials href='{at}/{w}/css-cred'><script type=module crossorigin=use-credentials src='{at}/{w}/script-cred'></script><style>@font-face{{font-family:F{w};src:url('{at}/{w}/font-p')}} p{{background:url('{at}/{w}/bg-p')}}</style>");
    }
    BODY.lock().unwrap().insert("/doc-p".into(), html);
    let page = rt().block_on(net::fetch_page(&format!("http://127.0.0.1:{port}/doc-p"))).expect("the page loads");
    asked.lock().unwrap().extend(asked2.lock().unwrap().drain(..));
    assert_eq!(came(&asked, &mut None, "/doc-p"), ALL, "the document a person asked for");
    // Ahead of the page: all but a module, and a script that says `crossorigin`, of another origin (SR2015).
    check(&asked, &mut None, &FROM_THE_PAGE, "p", want);
    check(&asked, &mut None, &["css"], "anon", |_| [ALL, "-", "-"]);
    check(&asked, &mut None, &["css", "script"], "cred", |_| [ALL, ALL, "none"]);
    assert_eq!(["/own/module-p", "/own/script-anon"].map(|p| came(&asked, &mut None, p)), [ALL, ALL]);
    let left = ["/site/module-p", "/site/script-anon", "/other/module-p", "/other/script-anon"];
    assert!(!asked.lock().unwrap().iter().any(|a| left.contains(&a.1.as_str())), "asked for ahead of the page, without CORS");
    // Those the page asks for itself, with CORS.
    let mut e = AetherEngine::new();
    e.load_page(page, true);
    let mut e = Some(e);
    for path in &left[..2] {
        came(&asked2, &mut e, path);
    }
    asked.lock().unwrap().extend(asked2.lock().unwrap().drain(..));
    check(&asked, &mut e, &["module"], "p", want);
    check(&asked, &mut e, &["script"], "anon", |_| [ALL, "-", "-"]);
}

const LATER: [&str; 10] = ["img", "css", "css-import", "font", "video", "audio", "track", "es", "escred", "ws"];

/// The script that asks for one of each kind of `at` under the name `w`.
fn ask_all(w: &str, at: &str, tag: &str) -> String {
    let u = |k: &str| format!("{at}/{w}/{k}-{tag}");
    format!(
        "(function(){{var a=(n,o)=>{{var e=Object.assign(document.createElement(n),o);document.body.appendChild(e);return e}};
        a('img',{{src:'{}'}});a('link',{{rel:'stylesheet',href:'{}'}});
        a('style',{{textContent:`@import '{}'; @font-face{{font-family:L{w};src:url('{}')}}`}});a('p',{{textContent:'x'}}).style.fontFamily='L{w}';
        a('video',{{src:'{}'}});var v=a('audio',{{src:'{}'}});var t=document.createElement('track');t.default=true;t.src='{}';v.appendChild(t);
        new EventSource('{}');new EventSource('{}',{{withCredentials:true}});new WebSocket('{}'.replace('http','ws'));return ''}})()",
        u("img"), u("css"), u("css-import"), u("font"), u("video"), u("audio"), u("track"), u("es"), u("escred"), u("ws")
    )
}

fn open(url: &str, html: &str) -> Option<AetherEngine> {
    let mut e = AetherEngine::new();
    e.handle_event(aether::api::events::Event::Resize(400, 300));
    e.load_html(url, html, true);
    turn(&mut e);
    Some(e)
}

fn eval(e: &mut Option<AetherEngine>, src: &str) -> String {
    e.as_mut().unwrap().js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|x| format!("THROW {x}"))
}

#[test]
fn what_script_and_the_cascade_ask_for_later() {
    let _one = alone();
    let ((asked, port), (asked2, second)) = (serve(), serve());
    bake(&["http://127.0.0.1/", "http://localhost/"]);
    let mut e = open(&format!("http://127.0.0.1:{port}/page"), "<!doctype html><body>");
    for (w, at) in places(port, second) {
        eval(&mut e, &ask_all(w, &at, "l"));
    }
    for k in LATER {
        came(&asked2, &mut e, &format!("/site/{k}-l"));
    }
    asked.lock().unwrap().extend(asked2.lock().unwrap().drain(..));
    check(&asked, &mut e, &LATER, "l", want);
}

/// By way of another site to the page's own: the way there carries that site's, the end carries the page's.
#[test]
fn a_redirect_is_asked_anew() {
    let _one = alone();
    let (asked, port) = serve();
    bake(&["http://127.0.0.1/", "http://localhost/"]);
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut e = open(&format!("{a}/page"), "<!doctype html><body>");
    for (n, from, to) in [("there", &b, &a), ("away", &a, &b)] {
        for k in ["img", "css", "video"] {
            let u = format!("{from}/go?{to}/{n}/{k}-r");
            let (tag, rest) = match k { "css" => ("link", format!("e.rel='stylesheet';e.href='{u}'")), "img" => ("img", format!("e.src='{u}'")), _ => ("video", format!("e.src='{u}'")) };
            eval(&mut e, &format!("(function(){{var e=document.createElement('{tag}');{rest};document.body.appendChild(e);return ''}})()"));
            assert_eq!(came(&asked, &mut e, &format!("/{n}/{k}-r")), if n == "there" { ALL } else { "none" }, "{k} {n}, the end");
            assert_eq!(came(&asked, &mut e, &format!("/go?{to}/{n}/{k}-r")), if n == "there" { "none" } else { ALL }, "{k} {n}, the way");
        }
    }
}

/// A frame of another site asks its own site for things, and so does a frame without an origin: neither is the page's site.
#[test]
fn frames_that_are_not_the_pages_site() {
    let _one = alone();
    let (asked, port) = serve();
    bake(&["http://127.0.0.1/", "http://localhost/"]);
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    for (tag, at) in [("fb", &b), ("fs", &a)] {
        BODY.lock().unwrap().insert(format!("/doc-{tag}"), format!("<!doctype html><body><script>{}</script>", ask_all("in", at, tag)));
    }
    let mut e = open(&format!("{a}/page"), &format!("<!doctype html><iframe src='{b}/doc-fb'></iframe><iframe sandbox='allow-scripts' src='{a}/doc-fs'></iframe>"));
    for k in LATER {
        assert_eq!(came(&asked, &mut e, &format!("/in/{k}-fb")), "none", "{k} of a frame of another site");
        // Without an origin nothing is its own origin, so what goes only there goes without.
        assert_eq!(came(&asked, &mut e, &format!("/in/{k}-fs")), if want(k)[1] == "-" { "-" } else { "none" }, "{k} of a frame without an origin");
    }
}

/// A page that its own policy leaves without an origin is of no site: not even its own address is.
#[test]
fn a_page_its_own_policy_sandboxes() {
    let _one = alone();
    let (asked, port) = serve();
    bake(&["http://127.0.0.1/"]);
    let a = format!("http://127.0.0.1:{port}");
    let html = format!("<!doctype html><link rel=stylesheet href='/in/css-p'><script src='/in/script-p'></script><img src='/in/img-p'><script>{};fetch('/in/fetch-l',{{mode:'no-cors',credentials:'include'}})</script>", ask_all("in", &a, "l"));
    BODY.lock().unwrap().insert("/doc-box".into(), html);
    let page = rt().block_on(net::fetch_page(&format!("{a}/doc-box"))).expect("the page loads");
    let mut e = Some(AetherEngine::new());
    e.as_mut().unwrap().load_page(page, true);
    for (k, tag) in [("css", "p"), ("script", "p"), ("img", "p"), ("img", "l"), ("css", "l"), ("video", "l"), ("escred", "l"), ("ws", "l"), ("fetch", "l")] {
        assert_eq!(came(&asked, &mut e, &format!("/in/{k}-{tag}")), "none", "{k}-{tag}");
    }
}

/// What is kept from an answer goes by the same rule.
#[test]
fn what_is_kept_from_the_answer() {
    let _one = alone();
    let (asked, port) = serve();
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let mut bad = Vec::new();
    for (site, at, page_of) in [("http://localhost/", &b, "other"), ("http://127.0.0.1/", &a, "own")] {
        for k in ["img", "css", "font", "video", "escred", "ws"] {
            *net::cookie_jar().lock().unwrap() = gneiss_pal::api::http::CookieJar::new();
            let mut e = open(&format!("{a}/page"), "<!doctype html><body>");
            let u = format!("{at}/{page_of}/{k}-k?keep");
            let src = match k {
                "css" => format!("a('link').rel='stylesheet';l.href='{u}'"),
                "font" => format!("a('style').textContent=\"@font-face{{font-family:K;src:url('{u}')}}\";a('p').textContent='x';l.style.fontFamily='K'"),
                "escred" => format!("new EventSource('{u}',{{withCredentials:true}})"),
                "ws" => format!("new WebSocket('{u}'.replace('http','ws'))"),
                _ => format!("a('{k}').src='{u}'"),
            };
            eval(&mut e, &format!("(function(){{var l,a=n=>document.body.appendChild(l=document.createElement(n));{src};return ''}})()"));
            came(&asked, &mut e, &format!("/{page_of}/{k}-k?keep"));
            let want = match (page_of, k) { ("own", _) => ALL, (_, "font") => "", _ => "none" };
            let end = Instant::now() + Duration::from_secs(if want.is_empty() { 1 } else { 20 });
            while Instant::now() < end && (want.is_empty() || kept(site).is_empty()) {
                turn(e.as_mut().unwrap());
                std::thread::sleep(Duration::from_millis(3));
            }
            if kept(site) != want {
                bad.push(format!("{k} of {at}: kept {:?}, not {want:?}", kept(site)));
            }
        }
    }
    // The page load's own road, an answer of another site and one of the page's.
    for (at, site, want) in [(&b, "http://localhost/", "none"), (&a, "http://127.0.0.1/", ALL)] {
        *net::cookie_jar().lock().unwrap() = gneiss_pal::api::http::CookieJar::new();
        BODY.lock().unwrap().insert("/doc-k".into(), format!("<img src='{at}/img-k2?keep'>"));
        rt().block_on(net::fetch_page(&format!("{a}/doc-k"))).unwrap();
        if kept(site) != want {
            bad.push(format!("a page load's picture of {at}: kept {:?}, not {want:?}", kept(site)));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Script has no way of its own into the jar of another site.
#[test]
fn no_script_plants_a_cookie_elsewhere() {
    let _one = alone();
    let mut e = open("http://127.0.0.1/page", "<!doctype html><body>");
    eval(&mut e, "Object.getOwnPropertyNames(globalThis).filter(n => /cookie/i.test(n) && typeof globalThis[n] === 'function').forEach(n => { try { globalThis[n]('ws://localhost/', ['planted=1; SameSite=None; Secure', 'planted2=1']) } catch (x) {} })");
    assert_eq!(kept("http://localhost/"), "");
}

/// A page saved whole: what the cache does not hold is asked for as the page asked.
#[test]
fn save_as() {
    let _one = alone();
    let (asked, port) = serve();
    bake(&["http://127.0.0.1/", "http://localhost/"]);
    let (a, b) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let e = open(&format!("{a}/page"), &format!("<!doctype html><title>s</title><img loading=lazy style='position:absolute;top:90000px' src='{a}/own/img-s'><img loading=lazy style='position:absolute;top:90000px' src='{b}/other/img-s'>")).unwrap();
    let (_, html) = aether::chrome::host::page_save(&e, true).unwrap();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cookie-site-save");
    std::fs::create_dir_all(&dir).unwrap();
    aether::chrome::host::save_bytes_at(&dir.join("s.mhtml"), &html).unwrap();
    assert_eq!((came(&asked, &mut None, "/own/img-s").as_str(), came(&asked, &mut None, "/other/img-s").as_str()), (ALL, "none"));
}

/// No road of the engine makes a client by itself: what is not made by `net` has no rule, and is one of these, for its reason.
#[test]
fn no_road_without_the_rule() {
    fn sources(at: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for f in std::fs::read_dir(at).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() { sources(&f, out) } else if f.extension().is_some_and(|e| e == "rs") { out.push(f) }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    sources(&src, &mut all);
    assert!(all.len() > 100);
    let mut found = BTreeMap::new();
    for f in all {
        let name = f.strip_prefix(&src).unwrap().display().to_string();
        if name.ends_with("tests.rs") || name.contains("tests/") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for w in ["ClientBuilder::new", "Client::builder", "Client::new", "Agent::new", "ws::connect", ".cookie_jar(", "TcpStream::connect", "ClientBuilder::default", "Client::default"] {
            let n = text.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.matches(w).count()).sum::<usize>();
            if n > 0 {
                found.insert(format!("{name} {w}"), n);
            }
        }
    }
    let want = [
        ("api/fetch.rs ClientBuilder::new", 1), // the policed exchange: asks the rule itself, hop by hop
        ("api/websockets.rs ws::connect", 1),   // its Cookie field and its Set-Cookie are the rule's
        ("net/mod.rs Client::builder", 1),      // the engine's one shared client; `net::client` gives it the rule
        ("net/mod.rs ClientBuilder::new", 1),   // `net::blocking_client_builder`, with the rule
    ];
    assert_eq!(found, want.map(|(k, n)| (k.to_string(), n)).into());
}

mod loopback; // SR1885: no request leaves this computer
