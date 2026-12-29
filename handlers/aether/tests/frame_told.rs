// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-BASE-LEAK (LEDGER SR2049): what a frame of another site, and every document made in it, is told of the page around
//! it: its origin and nothing else (Chromium 158: evidence/wave36-seat/aetherwin/w7.txt). 127.0.0.1 is the page's site, localhost
//! the frame's.

use aether::{frames, AetherEngine};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

type Asked = Arc<Mutex<Vec<String>>>;

/// `/f` is the frame's document; everything asked is kept: path, `Referer`, `Cookie`.
const FRAME: &str = r##"<!doctype html><script>function say(x) { top.postMessage(String(x), '*') }
function look(n, w) { var d = w.document, o = [];
  for (const [k, f] of Object.entries({ url: () => d.URL, uri: () => d.documentURI, href: () => w.location.href, base: () => d.baseURI, element: () => d.documentElement.baseURI, referrer: () => d.referrer, origin: () => w.origin, name: () => w.name,
    ancestors: () => [...(w.location.ancestorOrigins || [])].join(), a: () => { var a = d.createElement('a'); a.href = 'rel'; return a.href }, img: () => { var a = d.createElement('img'); a.src = 'rel.png'; return a.src }, form: () => d.createElement('form').action,
    request: () => new w.Request('rel').url, entries: () => w.performance.getEntries().map(e => e.name).join(), made: () => d.implementation.createHTMLDocument().baseURI, parsed: () => new w.DOMParser().parseFromString('x', 'text/html').baseURI, error: () => { try { new w.URL('rel') } catch (e) { return e.message } } })) { try { o.push(k + '=' + f()) } catch (e) { o.push(k + '!' + e.name + ' ' + e.message) } }
  say(n + ': ' + o.join(' ; ')) }
var by = i => document.getElementById(i); onerror = (m, u) => say('onerror ' + m + ' ' + u);</script>
<iframe id=e></iframe><iframe id=s srcdoc="<iframe id=g></iframe><iframe id=h srcdoc='x'></iframe>"></iframe><iframe id=b src="about:blank#x"></iframe><img src=/img><script>
look('frame', window); look('empty', by('e').contentWindow);
setTimeout(() => { var s = by('s'), e = by('e'), g = s.contentDocument;
  look('srcdoc', s.contentWindow); look('empty in srcdoc', g.getElementById('g').contentWindow); look('srcdoc in srcdoc', g.getElementById('h').contentWindow); look('blank#x', by('b').contentWindow);
  for (const [n, w] of [['srcdoc', s.contentWindow], ['empty', e.contentWindow]]) { w.eval("fetch('from-" + n + "')"); for (const t of ['iframe', 'img', 'script']) { var i = w.document.createElement(t); i.src = t + '-of-' + n; w.document.body.append(i) } }
  setTimeout(() => say('done'), 400) }, 300)</script>"##;

fn serve() -> (u16, Asked) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, asked) = (l.local_addr().unwrap().port(), Asked::default());
    let kept = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let kept = kept.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let t = String::from_utf8_lossy(&b[..n]).to_string();
                let path = t.split(' ').nth(1).unwrap_or("/").to_string();
                let field = |k: &str| t.lines().find_map(|l| l.split_once(": ").filter(|f| f.0.eq_ignore_ascii_case(k)).map(|f| f.1.to_string())).unwrap_or_default();
                kept.lock().unwrap().push(format!("{path} referer={} cookie={}", field("referer"), field("cookie")));
                let body = if path == "/f" { FRAME } else { "" };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nSet-Cookie: own=1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (port, asked)
}

fn told(port: u16, kind: &str, until: &str) -> Vec<String> {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame_told");
    let mut e = AetherEngine::new();
    e.load_html(&format!("http://127.0.0.1:{port}/deep/p?secret=path"), &format!("<!doctype html><title>secret title</title><script>var out = []; onmessage = e => out.push(e.data)</script><iframe {kind} name=given style='width:600px;height:300px'></iframe>"), true);
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        let said = e.js_engine.as_mut().unwrap().eval_string("out.join('\\n')").unwrap();
        if said.contains(until) && !frames::busy() {
            return said.lines().map(String::from).collect();
        }
        assert!(Instant::now() < end, "never {until}: {said}");
    }
}

#[test]
fn a_frame_is_told_the_pages_origin_alone() {
    let (port, asked) = serve();
    let (page, site) = (format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"));
    let said = told(port, &format!("src={site}/f"), "done");
    let documents: Vec<&String> = said.iter().filter(|l| l.contains(": url=")).collect();
    assert_eq!(documents.len(), 6, "{said:#?}");
    for l in &said {
        assert!(!l.contains("secret") && !l.contains("/deep"), "{l}");
        // What is there of the page is its origin, as an ancestor's and as the referrer.
        for part in l.split(" ; ").filter(|p| p.contains("127.0.0.1")) {
            assert!(part.starts_with("ancestors=") || part.ends_with(&format!("referrer={page}/")), "{part} in {l}");
        }
    }
    for l in documents {
        for want in [format!("base={site}/f"), format!("element={site}/f"), format!("a={site}/rel"), format!("img={site}/rel.png"), format!("request={site}/rel"), format!("origin={site}")] {
            assert!(l.split(" ; ").any(|p| p == want), "{want} in {l}");
        }
    }
    let asked = asked.lock().unwrap().clone();
    for name in ["from-srcdoc", "from-empty", "iframe-of-srcdoc", "iframe-of-empty", "img-of-srcdoc"] {
        assert!(asked.iter().any(|a| a.starts_with(&format!("/{name} "))), "{name} is asked of the frame's own place: {asked:#?}");
    }
    assert!(asked.iter().all(|a| !a.contains("secret") && !a.contains("/deep")), "{asked:#?}");
}

/// What the page makes itself has the page's base, in an engine of its own too, as in Chromium; so has what is made in that.
#[test]
fn a_srcdoc_of_the_pages_has_the_pages_base() {
    let (port, _) = serve();
    let inner = FRAME.replace('&', "&amp;").replace('"', "&quot;");
    for kind in ["", "sandbox=allow-scripts"] {
        // It is asked of itself alone: the frames in it are not there yet, or, sandboxed too, not its to look into.
        let said = told(port, &format!("{kind} srcdoc=\"{inner}\""), "frame: ");
        for l in said.iter().filter(|l| l.starts_with("frame: ")) {
            assert!(l.contains(&format!("base=http://127.0.0.1:{port}/deep/p?secret=path")) && l.contains(&format!("a=http://127.0.0.1:{port}/deep/rel ")), "{kind}: {l}");
        }
    }
}
