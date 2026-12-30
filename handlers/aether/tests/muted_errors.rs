// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-SCRIPT-MUTED-ERRORS (LEDGER SR2015): what a page hears of an error in a script of another site, by the rows of
//! evidence/wave36-seat/aetherwin/w6.txt (Chromium 158). 127.0.0.1 is the page's site, localhost the other.

use aether::{net, security::initiator::Initiator, AetherEngine};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

type Page = std::sync::Arc<std::sync::Mutex<String>>;

const SCRIPTS: &[(&str, &str)] = &[
    ("/syntax.js", "SECRET word here"),
    ("/json.js", "{\"a\": \"SECRET\"}"),
    ("/throw.js", "throw new Error('SECRET')"),
    ("/str.js", "throw 'SECRET'"),
    ("/obj.js", "throw { SECRET: 1 }"),
    ("/type.js", "SECRET.x.y"),
    ("/later.js", "setTimeout(() => { throw new Error('SECRET') }, 0)"),
    ("/listen.js", "addEventListener('load', () => { throw 'SECRET' })"),
    ("/eval.js", "eval('throw new Error(\"SECRET\")')"),
    ("/evals.js", "eval('throw \"SECRET\"')"),
    ("/report.js", "reportError(new Error('SECRET'))"),
];

/// `/go?u` sends on to `u`; `?cors` on a script lets anyone read it; `/page` is what is put there.
fn serve() -> (u16, Page) {
    let page = Page::default();
    let shown = page.clone();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let shown = shown.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
                let (p, q) = path.split_once('?').unwrap_or((&path, ""));
                let more = if q == "cors" { "Access-Control-Allow-Origin: *\r\n" } else { "" };
                let (status, more, body) = match p {
                    "/go" => ("302 Found", format!("Location: {q}\r\nAccess-Control-Allow-Origin: *\r\n"), String::new()),
                    "/page" => ("200 OK", String::new(), shown.lock().unwrap().clone()),
                    _ => ("200 OK", more.to_string(), SCRIPTS.iter().chain(&[("/reject.js", "Promise.reject(new Error('SECRET')); Promise.reject('SECRET'); (async () => { throw 'SECRET' })()"), ("/theirs.js", "function theirs() { throw new Error('SECRET') }"), ("/calls.js", "mine()"), ("/x.json", "{\"k\":\"SECRET\"}"), ("/m.js", "export default 'SECRET'")]).find(|s| s.0 == p).map_or(String::new(), |s| s.1.to_string())),
                };
                let ty = if p == "/page" { "text/html" } else if p.ends_with(".json") { "application/json" } else { "text/javascript" };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (port, page)
}

const HEAD: &str = "<!doctype html><script>var out = []; function say(x) { out.push(String(x)) } function mine() { throw new Error('of the page') }
    onerror = (m, u, l, c, e) => { say('onerror ' + [m, u, l, c, e === null ? 'null' : 'a value']); return true };
    addEventListener('error', e => { if (e.target === window) say('event ' + [e.message, e.filename, e.lineno, e.colno, e.error === null ? 'null' : 'a value']) });
    for (const t of ['unhandledrejection', 'rejectionhandled']) addEventListener(t, e => say(t + ' ' + e.reason));</script>";
const MUTED: &str = "onerror Script error.,,0,0,null | event Script error.,,0,0,null";

/// What the page hears; `ahead`: the shell fetches it, and its scripts with it.
fn hears(site: &(u16, Page), body: &str, ahead: bool) -> String {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "muted_errors");
    let (at, html) = (format!("http://127.0.0.1:{}/page", site.0), format!("{HEAD}{}", body.replace("OWN", &format!("http://127.0.0.1:{}", site.0)).replace("OTHER", &format!("http://localhost:{}", site.0))));
    let mut e = AetherEngine::new();
    if ahead {
        *site.1.lock().unwrap() = html;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        e.load_page(rt.block_on(net::fetch_page_from(&at, &Initiator::person())).unwrap(), true);
    } else {
        e.load_html(&at, &html, true);
    }
    // A worker is a thread: what it says is waited for; and then a while, for what should not come.
    let (mut end, late) = (Instant::now() + Duration::from_millis(350), Instant::now() + Duration::from_secs(60));
    let mut said = String::new();
    while Instant::now() < end || body.contains("Worker(") && said.is_empty() && Instant::now() < late {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        let now = e.js_engine.as_mut().unwrap().eval_string("out.join(' | ')").unwrap();
        if now != said {
            (said, end) = (now, Instant::now() + Duration::from_millis(350));
        }
    }
    said
}

#[test]
fn another_sites_script_says_nothing() {
    let site = serve();
    for ahead in [false, true] {
        for (path, _) in SCRIPTS {
            let own = hears(&site, &format!("<script src=OWN{path}></script>"), ahead);
            assert!(own.matches("onerror Uncaught ").count() == 1 && own.contains("a value") && !own.contains("Script error."), "{path}, its own, {ahead}: {own}");
            assert_eq!(hears(&site, &format!("<script src=OTHER{path}></script>"), ahead), MUTED, "{path}, {ahead}");
            let cors = hears(&site, &format!("<script crossorigin src='OTHER{path}?cors'></script>"), ahead);
            assert_eq!(cors.replace("localhost", "127.0.0.1").replace("?cors", ""), own, "{path}, with CORS, {ahead}");
            assert_eq!(hears(&site, &format!("<script crossorigin src='OTHER{path}'></script>"), ahead), "", "{path}: without the other site's leave it does not run, {ahead}");
            // By a redirect, there and back.
            assert_eq!(hears(&site, &format!("<script src='OWN/go?OTHER{path}'></script>"), ahead), MUTED, "{path}, sent on, {ahead}");
            assert_eq!(hears(&site, &format!("<script src='OTHER/go?OWN{path}'></script>"), ahead), MUTED, "{path}, sent back, {ahead}");
        }
        // Promises are not reported at all.
        assert_eq!(hears(&site, "<script src=OWN/reject.js></script>", ahead).matches("unhandledrejection").count(), 3);
        assert_eq!(hears(&site, "<script src=OTHER/reject.js></script>", ahead), "", "{ahead}");
        // The page's own error in the middle of the other's script is the page's; what the page catches it has.
        let mine = hears(&site, "<script src=OTHER/calls.js></script>", ahead);
        assert!(mine.starts_with("onerror Uncaught Error: of the page,") && !mine.contains("Script error."), "{ahead}: {mine}");
        let caught = hears(&site, "<script src=OTHER/theirs.js></script><script>try { theirs() } catch (e) { say('caught ' + e.message) } theirs()</script>", ahead);
        assert_eq!(caught, format!("caught SECRET | {MUTED}"), "{ahead}");
        // A frame of the page's origin the same.
        let framed = hears(&site, "<iframe srcdoc=\"<script src='OTHER/throw.js'></script>\"></iframe>", ahead);
        assert!(!framed.contains("SECRET"), "{ahead}: {framed}");
    }
}

/// What came for a plain `<script src>` is not a module's to have.
#[test]
fn what_was_fetched_without_cors_stays_there() {
    let site = serve();
    for ahead in [false, true] {
        for (body, want) in [
            ("<script src=OTHER/x.json></script><script type=module>import('OTHER/x.json', { with: { type: 'json' } }).then(m => say('read ' + m.default.k), e => say('no'))</script>", "no"),
            ("<script src=OTHER/m.js></script><script type=module>import('OTHER/m.js').then(m => say('read ' + m.default), e => say('no'))</script>", "no"),
            ("<script type=module src=OTHER/m.js onload=say('ran') onerror=say('no')></script>", "no"),
        ] {
            let got = hears(&site, body, ahead);
            assert!(got.split(" | ").last() == Some(want) && !got.contains("SECRET"), "{ahead} {body}: {got}");
        }
    }
}

#[test]
fn importscripts_of_another_site() {
    let site = serve();
    let worker = |src: &str| hears(&site, &format!("<script>var w = new Worker(URL.createObjectURL(new Blob([`onerror = (m, u, l, c, e) => {{ postMessage('in it ' + [m, u, l, c, e === null ? 'null' : 'a value']) }}; try {{ importScripts('{src}'); postMessage('done') }} catch (e) {{ postMessage('caught ' + (e.name || typeof e) + ' ' + (e.message || e)) }}`]))); w.onmessage = e => say(e.data); w.onerror = e => {{ say('outside ' + [e.message, e.filename, e.lineno]); e.preventDefault() }}</script>"), false);
    for path in ["/syntax.js", "/throw.js", "/str.js", "/eval.js"] {
        let own = worker(&format!("OWN{path}"));
        assert!(own.starts_with("caught ") && !own.contains("NetworkError"), "{path}: {own}");
        let got = worker(&format!("OTHER{path}"));
        assert!(got.starts_with("caught NetworkError ") && !got.contains("SECRET"), "{path}: {got}");
        let got = worker(&format!("OWN/go?OTHER{path}"));
        assert!(got.starts_with("caught NetworkError ") && !got.contains("SECRET"), "{path}, sent on: {got}");
    }
    assert!(worker("OWN/later.js").contains("in it Uncaught Error: SECRET"));
    assert_eq!(worker("OTHER/later.js"), "done | in it Script error.,,0,0,null | outside Script error.,,0");
}
