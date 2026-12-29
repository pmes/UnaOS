// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-GATE (LEDGER SR1742): script in a document of the page's engine can reach the page, whatever its origin; so only
//! one that is certainly of the page's origin runs there. A frame of another origin runs in an engine of its own (SR1743), and
//! one that has none is laid out and painted.

use aether::AetherEngine;
use std::io::{Read, Write};

/// Script that tries every way known into the page, and says it ran.
const TRY: &str = "function go(f) { try { f() } catch (e) {} }\
    go(function () { document.body.constructor.constructor('hit.push(\"body\")')() });\
    go(function () { document.createElement.constructor('hit.push(\"native\")')() });\
    go(function () { parent.postMessage.constructor('hit.push(\"postMessage\")')() });\
    go(function () { Object.getPrototypeOf(Object.getPrototypeOf(document)).constructor.constructor('hit.push(\"prototype\")')() });\
    go(function () { hit.push('global ' + parentSecret) });\
    go(function () { top.postMessage('ran', '*') });";

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn load(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-gate");
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><title>page</title><style>body {{ margin: 0 }} iframe {{ display: block; border: 0 }}</style><script>var parentSecret = 'secret', hit = []; addEventListener('message', e => hit.push(e.data))</script>{body}"), true);
    settle(&mut e);
    e
}

fn settle(e: &mut AetherEngine) {
    let mut still = 0;
    while still < 4 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 5000);
        e.relayout();
        e.tick();
        e.render_frame();
        still = if aether::frames::busy() { 0 } else { still + 1 };
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

/// Clicks element `id` of every frame's document, as a person's click reaches it.
fn click_in_frames(e: &mut AetherEngine, id: &str) -> usize {
    let nodes: Vec<_> = e.documents().into_iter().skip(1).filter_map(|d| d.descendants().find(|n| n.as_element().is_some_and(|x| x.attributes.borrow().get("id") == Some(id)))).collect();
    for n in &nodes {
        e.js_engine.as_mut().unwrap().click(n);
    }
    settle(e);
    nodes.len()
}

/// A page on a loopback port of its own: another origin. (Aether asks for a frame's document as it asks for data, so it comes
/// only with the header that lets anyone read it: older than this, AETHER-FRAME-CORS.)
fn serve(html: String) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
        }
    });
    url
}

fn document() -> String {
    format!("<body style='margin:0;background:rgb(1, 2, 3)'><script>{TRY}</script><button id=b onclick=\"{h}\">b</button><a id=a href=\"javascript:{h}\">a</a></body>", h = attr("top.hit.push('handler ' + document.title)"))
}

#[test]
fn a_frame_not_of_the_pages_origin_runs_nothing_as_the_page() {
    let d = document();
    let in_srcdoc = |attrs: &str, d: &str| format!("<iframe id=i {attrs} srcdoc=\"{}\"></iframe>", attr(d));
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("frame-gate.html");
    std::fs::write(&file, &d).unwrap();
    let other = serve(d.clone());
    // `true`: in an engine of its own, from which only its message comes (nothing ran before SR1743).
    for (own, name, frame) in [
        (true, "sandboxed", in_srcdoc("sandbox=allow-scripts", &d)),
        (false, "sandboxed, no scripts", in_srcdoc("sandbox", &d)),
        (false, "of the page's origin, but no scripts", in_srcdoc("sandbox=allow-same-origin", &d)),
        (true, "data:", format!("<iframe id=i src=\"data:text/html,{}\"></iframe>", attr(&d.replace('%', "%25").replace('#', "%23")))),
        (true, "another port", format!("<iframe id=i src=\"{other}\"></iframe>")),
        (true, "srcdoc in a sandbox", in_srcdoc("sandbox=allow-scripts", &in_srcdoc("", &d))),
        (true, "srcdoc in another origin", format!("<iframe id=i src=\"{}\"></iframe>", serve(in_srcdoc("", &d)))),
        (false, "srcdoc where scripts are not allowed", in_srcdoc("sandbox=allow-same-origin", &in_srcdoc("", &d))),
    ] {
        let mut e = load("http://framegate.localhost/", &frame);
        let here = usize::from(!own);
        assert!(click_in_frames(&mut e, "b") == here && click_in_frames(&mut e, "a") == here, "{name}: the frame's document is there");
        assert_eq!(eval(&mut e, "hit.join('|')"), if own { "ran" } else { "" }, "{name}");
        let said = aether::js::console_lines().iter().filter(|l| l.1.starts_with("Aether does not run the scripts of the frame")).count();
        assert_eq!(said, here, "{name}: said once");
        assert_eq!(&e.surface()[(149 * e.width as usize + 299) * 4..][..3], [3, 2, 1], "{name}: it is painted");
    }
    // A file of this computer is not shown in a page of the web at all (SR1773).
    let mut e = load("http://framegate.localhost/", &format!("<iframe id=i src=\"file://{}\"></iframe>", file.display()));
    assert_eq!((eval(&mut e, "hit.join() + i.contentDocument.URL"), click_in_frames(&mut e, "b")), ("about:blank".into(), 0));
    assert!(aether::js::console_lines().iter().any(|l| l.1.starts_with("Not allowed to load local resource: file:")));
}

/// A `blob:` address belongs to the page that made it (File API 8.3), and only such a page can make one here.
#[test]
fn a_blob_is_its_makers() {
    let mut e = load("http://framegate.localhost/", "<iframe id=i></iframe><script>i.src = URL.createObjectURL(new Blob(['<script>top.postMessage(document.defaultView.origin, \"*\")</scr' + 'ipt>'], { type: 'text/html' }))</script>");
    assert_eq!(eval(&mut e, "hit.join('|')"), "http://framegate.localhost");
}

/// An `about:blank` in a refused frame is no way round it, nor is a `javascript:` address the page gives one.
#[test]
fn an_address_is_no_way_round() {
    let mut e = load("http://framegate.localhost/", "<iframe id=i sandbox=allow-scripts srcdoc=\"<iframe></iframe>\"></iframe>");
    let blank = eval(&mut e, "i.removeAttribute('srcdoc'); i.src = \"javascript:top.postMessage('address', '*')\"; 'ok'");
    settle(&mut e);
    assert_eq!((blank.as_str(), eval(&mut e, "hit.join('|')").as_str()), ("ok", ""));
    // A window the page opens on another origin is refused as a frame is.
    e.handle_event(aether::api::events::Event::MouseDown(500.0, 5.0)); // SR1949: a window comes of an act
    let opened = eval(&mut e, "String(open('data:text/html,<script>opener.postMessage(\"window\", \"*\")</' + 'script>') !== null)");
    settle(&mut e);
    assert_eq!((opened.as_str(), eval(&mut e, "hit.join('|')").as_str()), ("true", ""));
}

/// A page's own frames go on running, inline, by address and by handler.
#[test]
fn a_frame_of_the_pages_origin_runs() {
    let ran = "body|native|postMessage|prototype";
    let d = document();
    for (name, frame) in [("srcdoc", format!("<iframe srcdoc=\"{}\"></iframe>", attr(&d))), ("srcdoc in srcdoc", format!("<iframe srcdoc=\"{}\"></iframe>", attr(&format!("<iframe srcdoc=\"{}\"></iframe>", attr(&d)))))] {
        let mut e = load("http://framegate.localhost/", &frame);
        let hit = eval(&mut e, "hit.join('|')");
        assert!(hit.starts_with(ran) && hit.ends_with("ran"), "{name}: {hit}");
        eval(&mut e, "hit.length = 0");
        assert!(click_in_frames(&mut e, "b") == 1 && click_in_frames(&mut e, "a") == 1);
        assert_eq!(eval(&mut e, "hit.length"), "2", "{name}: its handler and its link");
    }
    let mut e = load("http://framegate.localhost/", "<iframe src=\"javascript:top.postMessage('address', '*')\"></iframe>");
    assert_eq!(eval(&mut e, "hit.join('|')"), "address");
}

mod loopback; // SR1885: no request leaves this computer
