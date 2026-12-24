// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-POLICY-STAYS (LEDGER SR1897): the policies a document came with are the document's, whatever address it gives itself
//! (HTML 7.4.4; Chromium 158, docs/dev/evidence/wave36-seat/aethercookie/policy.txt).

use aether::AetherEngine;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

fn serve() -> (Arc<Mutex<Vec<String>>>, u16) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let a2 = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0u8; 8192];
            let n = c.read(&mut b).unwrap_or(0);
            let t = String::from_utf8_lossy(&b[..n]).to_string();
            a2.lock().unwrap().push(t.split(' ').nth(1).unwrap_or("").to_string());
            let policy = if t.contains(" /answer ") { "Content-Security-Policy: connect-src 'none'; img-src 'none'\r\n" } else { "" };
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\n{policy}Content-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
    });
    (asked, port)
}

fn turn(e: &mut AetherEngine) {
    for _ in 0..12 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Asks for one of each kind of thing a policy speaks of.
fn ask(e: &mut AetherEngine, at: &str, tag: &str) {
    e.js_engine.as_mut().unwrap().eval_string(&format!("{}; ''", script(at, tag))).unwrap();
    turn(e);
}

fn script(at: &str, tag: &str) -> String {
    format!("fetch('{at}/fetch-{tag}').catch(() => 0); new EventSource('{at}/es-{tag}'); new WebSocket('{at}/ws-{tag}'.replace('http', 'ws')); var x = new XMLHttpRequest(); x.open('GET', '{at}/xhr-{tag}'); x.send(); document.documentElement.appendChild(document.createElement('img')).src = '{at}/img-{tag}'")
}

/// What was asked for under `tag`, sorted.
fn asked_for(asked: &Arc<Mutex<Vec<String>>>, tag: &str) -> String {
    let mut v: Vec<String> = asked.lock().unwrap().iter().filter_map(|p| p.strip_suffix(&format!("-{tag}")).map(|p| p[1..].to_string())).collect();
    v.sort();
    v.dedup();
    v.join(" ")
}

const ALL: &str = "es fetch img ws xhr";
const MOVES: [&str; 5] = ["", "history.pushState(null, '', '/moved')", "history.replaceState(null, '', '/moved?q')", "location.hash = 'x'", "history.pushState(null, '', '/a'); history.pushState(null, '', '/b'); history.back()"];

#[test]
fn a_page_does_not_shed_its_policies() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "policy-stays");
    let (asked, port) = serve();
    let a = format!("http://127.0.0.1:{port}");
    let mut bad = Vec::new();
    for (i, how) in MOVES.iter().enumerate() {
        let page = format!("{a}/page{i}");
        aether::security::set_document_headers(&page, &[("content-security-policy".into(), format!("connect-src 'none'; img-src 'none'; report-to r")), ("reporting-endpoints".into(), format!("r=\"{a}/report-held{i}\"")), ("referrer-policy".into(), "no-referrer".into())]);
        let mut e = AetherEngine::new();
        e.load_html(&page, "<!doctype html><body>", true);
        e.js_engine.as_mut().unwrap().eval_string(&format!("{how}; ''")).unwrap();
        turn(&mut e);
        ask(&mut e, &a, &format!("held{i}"));
        if aether::security::document_referrer_policy() != aether::security::referrer::ReferrerPolicy::NoReferrer {
            bad.push(format!("{how:?}: the referrer policy"));
        }
        if asked_for(&asked, &format!("held{i}")) != "report" {
            bad.push(format!("{how:?}: asked for {:?}, and only its report endpoint should be", asked_for(&asked, &format!("held{i}"))));
        }
        // The next document is another, at another address or at this one again, and has none of them.
        for (n, next) in [format!("{a}/next{i}"), page.clone()].iter().enumerate() {
            aether::security::set_document_headers(next, &[]);
            e.load_html(next, "<!doctype html><body>", n == 0);
            ask(&mut e, &a, &format!("free{i}{n}"));
            if asked_for(&asked, &format!("free{i}{n}")) != ALL {
                bad.push(format!("{how:?}: the next document asked for {:?}", asked_for(&asked, &format!("free{i}{n}"))));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The sandbox of a page's own policy too: it stays of no origin, and so of no site.
#[test]
fn a_page_does_not_leave_its_sandbox() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "policy-stays");
    for how in MOVES {
        aether::security::set_document_headers("http://127.0.0.1/boxed", &[("content-security-policy".into(), "sandbox allow-scripts".into())]);
        let mut e = AetherEngine::new();
        e.load_html("http://127.0.0.1/boxed", "<!doctype html><body>", true);
        // Chromium refuses pushState to a document without an origin unless the address differs in its fragment alone.
        let _ = e.js_engine.as_mut().unwrap().eval_string(&format!("try {{ {how} }} catch (x) {{}} ''"));
        turn(&mut e);
        for (road, ctx) in [("fetch", aether::security::frame_load::context("iframe")), ("a picture", aether::security::RequestContext::for_subresource("image", true))] {
            assert!(ctx.foreign && ctx.client_origin.serialize() == "null", "{how:?}, {road}");
        }
    }
}

/// The document that answers a form comes with its policies as any other.
#[test]
fn the_answer_to_a_form() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "policy-stays");
    let (asked, port) = serve();
    let a = format!("http://127.0.0.1:{port}");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for (path, want) in [("/answer", ""), ("/plain", ALL)] {
        let (_, url) = rt.block_on(aether::net::post_document_typed(&format!("{a}{path}"), "text/plain", "x")).unwrap();
        let mut e = AetherEngine::new();
        e.load_html(&url, "<!doctype html><body>", true);
        ask(&mut e, &a, &path[1..]);
        assert_eq!(asked_for(&asked, &path[1..]), want, "{path}");
    }
}

/// A document made in the page has the page's (Chromium: written anew, `about:blank`, `srcdoc`), after `pushState` too.
#[test]
fn what_a_page_makes_has_its_policies() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "policy-stays");
    let (asked, port) = serve();
    let a = format!("http://127.0.0.1:{port}");
    let made = |i: usize, tag: &str| {
        let html = format!("<body><script>{}<\\/script>", script(&a, tag).replace('\'', "\\'"));
        match i {
            0 => format!("document.open(); document.write('<body><p>anew'); document.close(); {}", script(&a, tag)),
1 => format!("var f = document.body.appendChild(document.createElement('iframe')); f.contentDocument.open(); f.contentDocument.write('<body><p>anew'); f.contentDocument.close(); f.contentWindow.eval(\"{}\")", script(&a, tag)),
            _ => format!("var f = document.createElement('iframe'); f.srcdoc = '{html}'; document.body.appendChild(f)"),
        }
    };
    let mut bad = Vec::new();
    for held in [true, false] {
        for i in 0..3 {
            for moved in ["", "history.pushState(null, '', '/moved'); "] {
                let page = format!("{a}/maker");
                let csp = if held { vec![("content-security-policy".to_string(), "connect-src 'none'; img-src 'none'".to_string())] } else { Vec::new() };
                aether::security::set_document_headers(&page, &csp);
                let mut e = AetherEngine::new();
                e.load_html(&page, "<!doctype html><body>", true);
                let tag = format!("m{i}{}{}", held as u8, moved.len());
                e.js_engine.as_mut().unwrap().eval_string(&format!("{moved}{}; ''", made(i, &tag))).unwrap();
                turn(&mut e);
                turn(&mut e);
                let got = asked_for(&asked, &tag);
                if got != if held { "" } else { ALL } {
                    bad.push(format!("made {i}, held {held}, {moved:?}: {got:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

mod loopback; // SR1885: no request leaves this computer
