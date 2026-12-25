// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-ADDRESS-SPACE (LEDGER SR1894): what a page may reach, kind by kind: Chromium 158's (docs/dev/evidence/wave36-seat/
//! aetherselect/space.txt). 127.99.0.1 stands for the internet here (`Space::of`), 127.0.0.1 is this computer: both are loopback,
//! so every request is a real one and none leaves.

use super::address::Space;
use crate::{net, AetherEngine};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Asked = Arc<Mutex<Vec<String>>>;

/// What was asked of `ip`, `path`s. `/go?u` sends on; `pages` has the documents. The same port for every address: `port`, or any.
fn serve(ip: &str, port: u16, pages: &'static [(&'static str, &'static str)]) -> (Asked, u16) {
    let l = std::net::TcpListener::bind((ip, port)).unwrap();
    let port = l.local_addr().unwrap().port();
    let asked = Asked::default();
    let a2 = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let asked = a2.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 8192];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("").to_string();
                asked.lock().unwrap().push(path.clone());
                let (st, more) = match path.split_once('?') {
                    Some(("/go", to)) => ("302 Found", format!("Location: {to}\r\n")),
                    _ => ("200 OK", String::new()),
                };
                let body = pages.iter().find(|p| p.0 == path).map_or(String::new(), |p| p.1.replace("PORT", &port.to_string()));
                let ty = if path.contains("css") { "text/css" } else { "text/html" };
                let _ = write!(c, "HTTP/1.1 {st}\r\nContent-Type: {ty}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (asked, port)
}

const KINDS: [&str; 15] = ["audio", "bg", "css", "css-import", "es", "fetch", "fetchnc", "font", "frame", "img", "module", "script", "track", "ws", "xhr"];

/// The kinds without `bg`: in a test build the painter asks for no background but of 127.0.0.1 (`render::css_image_should_ask`), so
/// none comes to the tests' internet. It goes by the road of the pictures.
fn to_the_internet() -> Vec<&'static str> {
    KINDS.into_iter().filter(|k| *k != "bg").collect()
}

/// The script that asks `at` for one of each.
fn ask(at: &str) -> String {
    format!("(function(){{var U='{at}/',B='b'+U.replace(/\\W/g,''),a=(n,o)=>{{var e=Object.assign(document.createElement(n),o);document.body.appendChild(e);return e}};
        a('img',{{src:U+'img'}});a('link',{{rel:'stylesheet',href:U+'css'}});a('style',{{textContent:`@import '${{U}}css-import'; @font-face{{font-family:Sp;src:url('${{U}}font')}} .${{B}}{{background:url('${{U}}bg')}}`}});
        a('p',{{textContent:'x',className:B}}).style.cssText='font-family:Sp;position:fixed;left:0;top:0';var v=a('audio',{{src:U+'audio'}}),t=document.createElement('track');t.default=true;t.src=U+'track';v.appendChild(t);
        a('script',{{src:U+'script'}});a('script',{{type:'module',src:U+'module'}});a('iframe',{{src:U+'frame'}});new EventSource(U+'es');new WebSocket(U.replace('http','ws')+'ws');
        fetch(U+'fetch').catch(()=>0);fetch(U+'fetchnc',{{mode:'no-cors'}}).catch(()=>0);var x=new XMLHttpRequest();x.open('GET',U+'xhr');x.send();return ''}})()")
}

fn turn(e: &mut AetherEngine) {
    crate::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
    e.tick();
    e.render_frame();
    std::thread::sleep(Duration::from_millis(4));
}

fn open(url: &str) -> AetherEngine {
    // Kept by address, for a while: this process's own, emptied once.
    static FILMS: std::sync::Once = std::sync::Once::new();
    let films = std::env::temp_dir().join(format!("aether-space-{}", std::process::id()));
    FILMS.call_once(|| { let _ = std::fs::remove_dir_all(&films); });
    crate::media::set_cache_dir(&films);
    let mut e = AetherEngine::new();
    e.handle_event(crate::api::events::Event::Resize(400, 300));
    e.load_html(url, "<!doctype html><body>", true);
    turn(&mut e);
    e
}

/// The same, found where `space` says.
fn open_at(url: &str, space: Option<Space>) -> AetherEngine {
    let mut e = open("http://127.0.0.1/before");
    let from = super::initiator::Initiator::person();
    from.context().found.set(url, space);
    e.arriving(from);
    e.load_html(url, "<!doctype html><body>", true);
    turn(&mut e);
    e
}

/// The kinds that came to `asked`, once it has all of `want` or nothing more comes.
fn came(e: &mut AetherEngine, asked: &Asked, want: usize) -> String {
    let end = Instant::now() + if want == 0 { Duration::from_secs(3) } else { Duration::from_secs(40) };
    loop {
        turn(e);
        let mut v: Vec<String> = asked.lock().unwrap().iter().map(|p| p[1..].to_string()).filter(|p| KINDS.contains(&p.as_str())).collect();
        v.sort();
        v.dedup();
        if want > 0 && v.len() >= want || Instant::now() > end {
            return v.join(" ");
        }
    }
}

#[test]
fn space_a_page_of_the_internet_reaches_nothing_here() {
    let (near, port) = serve("127.0.0.1", 0, &[]);
    let (far, far_port) = serve("127.99.0.1", 0, &[]);
    // A page for each round.
    let page = || open(&format!("http://127.99.0.1:{far_port}/page"));
    let mut e = page();
    e.js_engine.as_mut().unwrap().eval_string(&ask(&format!("http://127.0.0.1:{port}"))).unwrap();
    assert_eq!(came(&mut e, &near, 0), "", "nothing is asked");
    // Nor by an address of the internet that sends it on.
    let mut e = page();
    e.js_engine.as_mut().unwrap().eval_string(&ask(&format!("http://127.99.0.1:{far_port}/go?http://127.0.0.1:{port}"))).unwrap();
    came(&mut e, &near, 0);
    let sent = far.lock().unwrap().iter().filter(|p| p.starts_with("/go?")).count();
    assert!(sent >= to_the_internet().len(), "each was sent on: {:?}", far.lock().unwrap());
    assert!(near.lock().unwrap().is_empty(), "{:?}", near.lock().unwrap());
    // The same script finds everything where it may.
    let mut e = page();
    e.js_engine.as_mut().unwrap().eval_string(&ask(&format!("http://127.99.0.1:{far_port}"))).unwrap();
    assert_eq!(came(&mut e, &far, to_the_internet().len()), to_the_internet().join(" "));
}

#[test]
fn space_a_page_of_this_computer_reaches_both() {
    let (near, port) = serve("127.0.0.1", 0, &[]);
    let (far, far_port) = serve("127.99.0.1", 0, &[]);
    let (other, other_port) = serve("127.0.0.1", 0, &[]);
    for (asked, at, want) in [(&other, format!("http://127.0.0.1:{other_port}"), KINDS.to_vec()), (&far, format!("http://127.99.0.1:{far_port}"), to_the_internet())] {
        let mut e = open(&format!("http://127.0.0.1:{port}/page"));
        e.js_engine.as_mut().unwrap().eval_string(&ask(&at)).unwrap();
        assert_eq!(came(&mut e, asked, want.len()), want.join(" "), "{at}");
    }
    assert!(near.lock().unwrap().is_empty());
}

const PAGE: &str = "<!doctype html><link rel=stylesheet href='http://127.0.0.1:PORT/css'><script src='http://127.0.0.1:PORT/script'></script><img src='http://127.0.0.1:PORT/img'><link rel=icon href='http://127.0.0.1:PORT/icon'><style>@font-face{font-family:P;src:url('http://127.0.0.1:PORT/font')} p{background:url('http://127.0.0.1:PORT/bg')}</style><p>x";

/// What the page load itself asks for, before there is an engine, and the icon the shell asks for after it.
#[test]
fn space_a_page_load() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (near, port) = serve("127.0.0.1", 0, &[("/page", PAGE)]);
    let (far, _) = serve("127.99.0.1", port, &[("/page", PAGE)]);
    for (from, want) in [("127.99.0.1", vec![]), ("127.0.0.1", vec!["/bg", "/css", "/font", "/icon", "/img", "/page", "/script"])] {
        let page = rt.block_on(net::fetch_page(&format!("http://{from}:{port}/page"))).unwrap();
        rt.block_on(net::fetch_favicon(page.favicon.as_deref().unwrap()));
        let mut got = near.lock().unwrap().clone();
        got.sort();
        got.dedup();
        assert_eq!(got, want, "{from}");
    }
    assert_eq!(*far.lock().unwrap(), ["/page"]);
}

/// A frame is where its own document came from: one of the internet in a page of this computer reaches nothing here, and what a
/// page makes itself is where the page is.
#[test]
fn space_a_frame_has_its_own_place() {
    const ASK: &str = "<!doctype html><body><script>fetch('http://127.0.0.1:PORT/fetch', {mode: 'no-cors'}).catch(() => 0).then(() => fetch('/asked'))</script>";
    let (near, port) = serve("127.0.0.1", 0, &[("/f", ASK)]);
    let (far, _) = serve("127.99.0.1", port, &[("/f", ASK)]);
    let mut e = open_at(&format!("http://127.0.0.1:{port}/page"), Some(Space::Computer));
    let done = |e: &mut AetherEngine, asked: &Asked| {
        let end = Instant::now() + Duration::from_secs(40);
        while !asked.lock().unwrap().iter().any(|p| p == "/asked") {
            assert!(Instant::now() < end, "{:?}", asked.lock().unwrap());
            turn(e);
        }
    };
    let frame = |e: &mut AetherEngine, more: &str| { e.js_engine.as_mut().unwrap().eval_string(&format!("var f = document.createElement('iframe'); {more}; document.body.appendChild(f); ''")).unwrap(); };
    frame(&mut e, &format!("f.src = 'http://127.99.0.1:{port}/f'"));
    done(&mut e, &far);
    assert!(near.lock().unwrap().is_empty(), "{:?}", near.lock().unwrap());
    // One of another origin on this computer, and one made here without an origin.
    frame(&mut e, &format!("f.src = 'http://localhost:{port}/f'"));
    done(&mut e, &near);
    assert_eq!(near.lock().unwrap().drain(..).filter(|p| p == "/fetch").count(), 1);
    frame(&mut e, &format!("f.sandbox = 'allow-scripts'; f.srcdoc = \"<script>fetch('http://127.0.0.1:{port}/fetch', {{mode: 'no-cors'}})<\" + \"/script>\""));
    assert_eq!(came(&mut e, &near, 1), "fetch");
    // The same made by a page of the internet is there.
    near.lock().unwrap().clear();
    let mut e = open(&format!("http://127.99.0.1:{port}/page"));
    frame(&mut e, &format!("f.sandbox = 'allow-scripts'; f.srcdoc = \"<script>fetch('http://127.0.0.1:{port}/fetch', {{mode: 'no-cors'}})<\" + \"/script>\""));
    assert_eq!(came(&mut e, &near, 0), "");
}

/// A report of a page's policy is a request too, and so is what Save As lacks.
#[test]
fn space_reports_and_save_as() {
    let (near, port) = serve("127.0.0.1", 0, &[]);
    for (from, want) in [("127.99.0.1", 0), ("127.0.0.1", 2)] {
        near.lock().unwrap().clear();
        let page = format!("http://{from}:{port}/policed");
        super::set_document_headers(&page, &[("content-security-policy".into(), format!("connect-src 'none'; report-uri http://127.0.0.1:{port}/report"))]);
        let mut e = open(&page);
        e.js_engine.as_mut().unwrap().eval_string("fetch('/x').catch(() => 0); ''").unwrap();
        e.load_html(&format!("http://{from}:{port}/saved"), &format!("<img loading=lazy style='position:absolute;top:90000px' src='http://127.0.0.1:{port}/lacks'>"), true);
        let (_, html) = crate::chrome::host::page_save(&e, true).unwrap();
        let dir = std::env::temp_dir().join(format!("aether-space-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::chrome::host::save_bytes_at(&dir.join("s.mhtml"), &html).unwrap();
        let end = Instant::now() + Duration::from_secs(if want == 0 { 2 } else { 20 });
        while near.lock().unwrap().len() < want.max(1) && Instant::now() < end {
            turn(&mut e);
        }
        let mut got = near.lock().unwrap().clone();
        got.sort();
        assert_eq!(got, ["/lacks", "/report"][..want].to_vec(), "{from}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A page whose document was found on this computer counts so by any name, and one of the internet by none.
#[test]
fn space_goes_by_where_it_was_found() {
    for (space, asks) in [(Some(Space::Computer), 1), (Some(Space::Private), 1), (Some(Space::Internet), 0), (None, 0)] {
        let (near, port) = serve("127.0.0.1", 0, &[]);
        let mut e = open_at("http://some.name.test/page", space);
        e.js_engine.as_mut().unwrap().eval_string(&format!("document.body.appendChild(new Image()).src = 'http://127.0.0.1:{port}/img'; ''")).unwrap();
        assert_eq!(came(&mut e, &near, asks), ["", "img"][asks], "{space:?}");
    }
}

/// A worker asks as itself: a page's as the page, a service worker's as its site.
#[test]
fn space_and_cookies_of_a_service_worker() {
    let (near, port) = serve("127.0.0.1", 0, &[]);
    let ask = |script: &str, key: &str, mode: &str| {
        let ctx = super::RequestContext { mode: mode.into(), credentials: "include".into(), ..super::RequestContext::for_service_worker(script, key) };
        let u = format!("http://127.0.0.1:{port}/sw");
        let ck = super::cookie_header(&ctx, &u, "GET").unwrap_or_default();
        let req = crate::api::fetch::HttpReq { method: "GET".into(), url: u, headers: vec![("Cookie".into(), "made=up".into())], body: Vec::new(), redirect: "follow".into(), timeout_ms: 5_000 };
        (crate::api::fetch::http_sync_for(req, ctx).map(|r| r.status).unwrap_or(0), near.lock().unwrap().drain(..).count(), ["strict=1", "none=1"].map(|c| ck.contains(c)))
    };
    let site = gneiss_pal::api::http::Url::parse("http://127.0.0.1/").unwrap();
    for c in ["strict=1; SameSite=Strict", "none=1; SameSite=None; Secure"] {
        assert!(net::cookie_jar().lock().unwrap().set_cookie(&site, c, 1_700_000_000, true));
    }
    assert_eq!(ask("http://127.0.0.1:1/sw.js", "http://127.0.0.1:1", "no-cors"), (200, 1, [true, true]), "its own site");
    assert_eq!(ask("http://localhost:1/sw.js", "http://localhost:1", "no-cors"), (200, 1, [false, true]), "another site here");
    assert_eq!(ask("http://127.0.0.1:1/sw.js", "http://127.0.0.1:1^http://localhost", "no-cors"), (200, 1, [false, true]), "its site inside another's page");
    for mode in ["no-cors", "cors"] {
        assert_eq!(ask("https://some.name.test/sw.js", "https://some.name.test", mode), (0, 0, [false, true]), "of the internet: nothing is asked, {mode}");
    }
}

// ---- AETHER-ADDRESS-NOTICE (LEDGER SR1948): what the person is told of it.

/// Every kind of request that is refused notes it with its page, by whatever thread: one engine a kind, and none for one that fails.
#[test]
fn notice_of_every_kind() {
    let (near, port) = serve("127.0.0.1", 0, &[]);
    let (_far, far_port) = serve("127.99.0.1", 0, &[]);
    let told = |e: &mut AetherEngine, wait: u64| {
        let end = Instant::now() + Duration::from_secs(wait);
        while e.refused_here().is_none() && Instant::now() < end {
            turn(e);
        }
        e.refused_here()
    };
    let on = format!("http://127.0.0.1:{port}");
    for (kind, js) in [
        ("img", format!("new Image().src='{on}/img'")),
        ("fetch", format!("fetch('{on}/fetch').catch(()=>0)")),
        ("sent on", format!("fetch('/go?{on}/fetch').catch(()=>0)")),
        ("ws", format!("new WebSocket('ws://127.0.0.1:{port}/ws')")),
        ("es", format!("new EventSource('{on}/es')")),
        ("css", format!("document.head.appendChild(Object.assign(document.createElement('link'),{{rel:'stylesheet',href:'{on}/css'}}))")),
        ("frame", format!("document.body.appendChild(document.createElement('iframe')).src='{on}/frame'")),
        ("in a frame", format!("var f=document.createElement('iframe');f.sandbox='allow-scripts';f.srcdoc=\"<script>fetch('{on}/fetch').catch(()=>0)<\"+\"/script>\";document.body.appendChild(f)")),
        ("worker", format!("new Worker(URL.createObjectURL(new Blob([\"fetch('{on}/fetch').catch(()=>0)\"])))")),
    ] {
        let mut e = open(&format!("http://127.99.0.1:{far_port}/page"));
        assert_eq!((e.refused_here(), e.notice()), (None, None), "{kind}: before");
        e.js_engine.as_mut().unwrap().eval_string(&format!("{js}; ''")).unwrap();
        assert!(told(&mut e, 30).is_some_and(|s| s.contains("a program on this computer")), "{kind}");
        assert_eq!(e.notice().as_deref(), e.refused_here(), "{kind}: the line says it too");
        // The next document was refused nothing.
        e.load_html(&format!("http://127.99.0.1:{far_port}/next"), "<p>x", true);
        assert_eq!((e.refused_here(), e.notice()), (None, None), "{kind}: the next document");
    }
    assert!(near.lock().unwrap().is_empty());
    // What fails for another reason, and what a page of this computer asks for, is no refusal of this kind.
    for (page, js) in [(format!("http://127.99.0.1:{far_port}/page"), "fetch('http://127.99.0.1:1/').catch(()=>0)".to_string()), (format!("http://127.0.0.1:{port}/page"), format!("fetch('{on}/fetch').catch(()=>0)"))] {
        let mut e = open(&page);
        e.js_engine.as_mut().unwrap().eval_string(&format!("{js}; ''")).unwrap();
        assert_eq!(told(&mut e, 2), None, "{page}");
    }
}

/// A picture that is in the page as it comes is asked for before there is an engine: it is noted with the page all the same. A
/// device of the network is called one.
#[test]
fn notice_of_a_page_load() {
    const NEAR: &str = "<!doctype html><img src='http://127.0.0.1:PORT/img'>";
    const NET: &str = "<!doctype html><img src='http://192.168.255.254/img'>";
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (_far, port) = serve("127.99.0.1", 0, &[("/near", NEAR), ("/net", NET), ("/none", "<p>x")]);
    for (path, want) in [("near", Some("program on this computer")), ("net", Some("device on your home network")), ("none", None)] {
        let url = format!("http://127.99.0.1:{port}/{path}");
        let from = super::initiator::Initiator::person();
        let page = rt.block_on(net::fetch_page_from(&url, &from)).unwrap();
        let record = from.refused();
        assert_eq!(record.sentence().is_some(), want.is_some(), "{path}: noted by the load itself");
        let mut e = AetherEngine::new();
        e.arriving(from);
        e.load_page(page, true);
        assert_eq!((e.refused_here().is_some(), e.notice().is_some()), (want.is_some(), want.is_some()), "{path}");
        assert!(want.is_none_or(|w| e.refused_here().unwrap().contains(w)), "{path}: {:?}", e.refused_here());
        // The engine asks for the picture once more by itself, so that alone would show nothing: it is the same record.
        record.note(if path == "net" { Space::Computer } else { Space::Private });
        assert!(e.refused_here().is_some_and(|s| s.contains(if path == "none" { "on your home network" } else { "this computer and" })), "{path}: {:?}", e.refused_here());
    }
}

/// A page cannot bring the line back by asking again, nor by another address it gives itself; and no script, in the page or in a
/// frame, learns from anything it can look at whether it was noted before.
#[test]
fn notice_is_not_the_pages_to_use() {
    let (_far, port) = serve("127.99.0.1", 0, &[]);
    let mut e = open(&format!("http://127.99.0.1:{port}/page"));
    let look = "var seen = []; async function look() { var r; try { r = await fetch('http://127.0.0.1:1/x') } catch (e) { r = e } seen.push([r.name, r.message, r.stack ? r.stack.length : 0, performance.getEntriesByType('resource').filter(x => x.name.includes('127.0.0.1')).length, Object.getOwnPropertyNames(window).filter(n => /refus|notice|told/i.test(n)).length].join()) }";
    e.js_engine.as_mut().unwrap().eval_string(&format!("{look}; look(); ''")).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while e.refused_here().is_none() {
        assert!(Instant::now() < end);
        turn(&mut e);
    }
    assert!(e.notice().is_some());
    e.told.long_ago();
    assert_eq!(e.notice(), None, "it has been shown");
    for i in 0..20 {
        e.js_engine.as_mut().unwrap().eval_string(&format!("look(); history.pushState(null, '', '/p{i}'); new Image().src = 'http://127.0.0.1:{}/'; ''", i + 1)).unwrap();
        turn(&mut e);
        assert_eq!(e.notice(), None, "asked again, {i}");
    }
    assert!(e.refused_here().is_some(), "for the page's information it stays");
    let end = Instant::now() + Duration::from_secs(30);
    while e.js_engine.as_mut().unwrap().eval_string("'' + seen.length").unwrap() != "21" {
        assert!(Instant::now() < end);
        turn(&mut e);
    }
    let kinds = e.js_engine.as_mut().unwrap().eval_string("[...new Set(seen.map(s => s.replace(/,\\d+,(\\d+)$/, ',$1')))].join('; ')").unwrap();
    assert!(!kinds.contains(';') && kinds.ends_with(",0"), "the first and every later one look alike: {kinds}");
}

/// Behind another tab nothing is said, and nothing is lost: the line comes when the person sees the page.
#[test]
fn notice_waits_for_the_person() {
    let mut e = open("http://127.99.0.1:1/page");
    e.set_shown(false);
    e.js_engine.as_mut().unwrap().eval_string("fetch('http://127.0.0.1:1/').catch(() => 0); ''").unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while e.refused_here().is_none() {
        assert!(Instant::now() < end);
        turn(&mut e);
    }
    assert_eq!(e.notice(), None);
    e.set_shown(true);
    assert!(e.notice().is_some());
}
