// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-TOP-SANDBOX (LEDGER SR2020): a page of the tab whose own Content-Security-Policy says `sandbox` is nobody's, and its frames
//! are in the sandbox with it (HTML 7.1.5, CSP 6.3.2; Chromium 158: evidence/wave36-seat/aetherwin/w10.txt).

use aether::{frames, AetherEngine};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const CHROMIUM: &str = include_str!("../../../docs/dev/evidence/wave36-seat/aetherwin/w10.txt");
const TOGETHER: &str = include_str!("../../../docs/dev/evidence/wave36-seat/aetherwin/w11.txt");

const FRAME: &str = "<script>var o = []; try { o.push('storage ' + localStorage.length) } catch (e) { o.push('storage ' + e.name) } try { o.push('parent ' + parent.document.URL) } catch (e) { o.push('parent ' + e.name) }
parent.postMessage('same: origin ' + self.origin + ' ' + o.join(' ') + ' cookie=' + (() => { try { return document.cookie } catch (e) { return e.name } })(), '*')</script>";
const PAGE: &str = r##"<!doctype html><iframe name=same src=/f></iframe><iframe name=blank></iframe><iframe name=srcdoc srcdoc="<script>parent.postMessage('srcdoc: origin ' + self.origin, '*')</script>"></iframe><form id=f action=/sent><button id=s>s</button></form><script>
var out = []; onmessage = e => out.push('from ' + e.origin + ' ' + e.data);
const T = (n, f) => { try { Promise.resolve(f()).then(v => out.push(n + ' ' + v), e => out.push(n + ' ' + e.name)) } catch (e) { out.push(n + ' ' + e.name) } };
T('origin', () => self.origin); T('location.origin', () => location.origin); T('localStorage', () => localStorage.length); T('sessionStorage', () => sessionStorage.length); T('cookie', () => '"' + document.cookie + '"'); T('set cookie', () => { document.cookie = 'a=1'; return 'ok' });
T('indexedDB', () => new Promise((r, j) => { var q = indexedDB.open('x'); q.onsuccess = () => r('opened'); q.onerror = () => j(q.error) })); T('caches', () => caches.keys().then(() => 'there')); T('locks', () => navigator.locks.request('x', () => 'held')); T('sw', () => navigator.serviceWorker.getRegistrations().then(() => 'there'));
T('blob', () => URL.createObjectURL(new Blob(['x'])).split('/')[0]); T('fetch', () => fetch('/f').then(r => r.status)); T('worker', () => { new Worker('/w.js'); return 'made' }); T('domain', () => { document.domain = document.domain; return 'set' });
T('history', () => { history.pushState(1, '', '/other'); return location.pathname }); T('broadcast', () => { new BroadcastChannel('x').postMessage(1); return 'ok' });
var late = () => { T('own frame', () => frames.same.document.URL); T('blank frame', () => frames.blank.document.URL); T('blank origin', () => frames.blank.origin); setTimeout(() => out.push('done'), 0) };
</script>"##;

type Asked = Arc<Mutex<Vec<String>>>;

/// A frame with a form and a frame in it, and what it says to have been sent.
const INNER: &str = "<form id=f action=/sent><button id=s>s</button></form><iframe name=in></iframe><script>var o = 'origin ' + self.origin + ' storage '; try { o += localStorage.length } catch (e) { o += e.name } try { o += ' inner ' + frames[0].origin } catch (e) { o += ' inner ' + e.name } setTimeout(() => { parent.postMessage(o, '*'); document.getElementById('s').click() }, 0)</script>";

fn serve(csp: &str, page: &str) -> (u16, Asked) {
    let (csp, page) = (csp.to_string(), page.to_string());
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, asked) = (l.local_addr().unwrap().port(), Asked::default());
    let kept = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0u8; 16384];
            let n = c.read(&mut b).unwrap_or(0);
            let t = String::from_utf8_lossy(&b[..n]).to_string();
            let path = t.split(' ').nth(1).unwrap_or("/").to_string();
            let field = |k: &str| t.lines().find_map(|l| l.split_once(": ").filter(|f| f.0.eq_ignore_ascii_case(k)).map(|f| f.1.to_string())).unwrap_or("None".into());
            kept.lock().unwrap().push(format!("{path} cookie={} origin={} site={}", field("cookie"), field("origin"), field("sec-fetch-site")));
            let (body, policy) = match path.split('?').next().unwrap() {
                "/p" => (page.as_str(), if csp.is_empty() { String::new() } else { format!("Content-Security-Policy: {csp}\r\n") }),
                "/f" => (FRAME, String::new()),
                "/inner" => (INNER, String::new()),
                "/sent" => ("<script>parent.postMessage('form sent', '*')</script>", String::new()),
                _ => ("", String::new()),
            };
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{policy}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (port, asked)
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap()
}

fn turn(e: &mut AetherEngine) {
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
    e.tick();
    e.render_frame();
}

fn open(port: u16) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "top_sandbox");
    let page = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(aether::net::fetch_page(&format!("http://127.0.0.1:{port}/p"))).unwrap();
    let mut e = AetherEngine::new();
    e.load_page(page, true);
    e
}

fn until(e: &mut AetherEngine, what: &str) {
    let end = Instant::now() + Duration::from_secs(60);
    while !eval(e, "out.join('\\n')").contains(what) || frames::busy() {
        assert!(Instant::now() < end, "never {what}: {}", eval(e, "out.join('\\n')"));
        turn(e);
    }
}

/// What the page at `/p` says of itself, sorted, the port written `P`; whether its form was sent; and what was asked for.
fn says(csp: &str) -> (Vec<String>, bool, Vec<String>) {
    let (port, asked) = serve(csp, PAGE);
    let mut e = open(port);
    until(&mut e, "srcdoc: ");
    until(&mut e, "same: ");
    eval(&mut e, "late(); ''");
    until(&mut e, "done");
    let mut out: Vec<String> = eval(&mut e, "out.join('\\n')").replace(&port.to_string(), "P").lines().filter(|l| *l != "done").map(String::from).collect();
    out.sort();
    eval(&mut e, "s.click(); ''");
    turn(&mut e);
    let sent = e.take_pending_nav().is_some();
    let asked = asked.lock().unwrap().iter().map(|a| a.replace("site=None", "site=none")).collect();
    (out, sent, asked)
}

/// Chromium's rows of `csp`, of the names the page here says too.
fn chromium(csp: &str, names: &[String]) -> Vec<String> {
    let name = |l: &str| if l.starts_with("from ") { l.split(' ').nth(2).unwrap().to_string() } else { l.split(['"']).next().unwrap().rsplit_once(' ').map_or(l, |x| x.0).trim().to_string() };
    let ours: Vec<String> = names.iter().map(|l| name(l)).collect();
    let part = CHROMIUM.split("## ").find(|p| p.lines().next() == Some(csp)).unwrap();
    let mut v: Vec<String> = part.lines().skip(1).filter_map(|l| l.strip_prefix("  ")).filter(|l| ours.contains(&name(l))).map(|l| l.replace("a.localhost", "127.0.0.1")).collect();
    v.sort();
    v
}

#[test]
fn a_page_in_its_own_sandbox_is_nobodys() {
    for csp in ["sandbox allow-scripts", "sandbox allow-scripts allow-popups allow-forms"] {
        let (out, sent, asked) = says(csp);
        // A worker that may not be made is an error at the worker here, and none is made.
        let mut want = chromium(csp, &out);
        assert!(want.len() >= 21, "{want:?}");
        want.iter_mut().filter(|l| l.starts_with("worker ")).for_each(|l| *l = "worker made".into());
        want.sort();
        assert_eq!(out, want, "{csp}");
        assert!(!asked.iter().any(|a| a.starts_with("/w.js")), "{asked:?}");
        assert_eq!(sent, csp.contains("allow-forms"), "{csp}");
        // What it asks for goes without the site's cookies, as from nobody.
        let to: Vec<&String> = asked.iter().filter(|a| a.starts_with("/f ")).collect();
        assert_eq!(to.len(), 2, "{asked:?}");
        for a in to {
            assert!(a.contains("cookie=None") && a.contains("site=cross-site"), "{a}");
        }
        assert!(asked.contains(&"/f cookie=None origin=null site=cross-site".to_string()), "{asked:?}");
    }
    // Two policies: what one forbids is forbidden.
    let (out, sent, _) = says("sandbox allow-scripts allow-same-origin, sandbox allow-scripts allow-forms");
    assert!(out.contains(&"origin null".to_string()) && out.contains(&"localStorage SecurityError".to_string()) && !sent, "{out:?}");
}

/// With `allow-same-origin` it is its site's, as with no policy, but for its form.
#[test]
fn a_page_that_keeps_its_origin_keeps_all() {
    let unseen = |mut v: Vec<String>| {
        v.retain(|l| !l.starts_with("cookie ")); // what an earlier page set
        v.iter_mut().for_each(|l| *l = l.split(" cookie=").next().unwrap().to_string());
        v
    };
    let (kept, sent, _) = says("sandbox allow-scripts allow-same-origin");
    assert!(kept.contains(&"origin http://127.0.0.1:P".to_string()) && kept.contains(&"set cookie ok".to_string()) && !sent, "{kept:?}");
    let (none, sent, _) = says("");
    assert!(sent);
    assert_eq!(unseen(kept.clone()), unseen(none));
    assert_eq!(unseen(kept.clone()), unseen(chromium("sandbox allow-scripts allow-same-origin", &kept)));
}

/// Without `allow-scripts` nothing runs, by any road.
#[test]
fn no_script_without_leave() {
    let page = "<!doctype html><body onload='window.a = 1'><script>window.b = 2</script><img src=x onerror='window.c = 3'><script type=module>window.d = 4</script><script src='data:text/javascript,window.e=5'></script><a id=l href='javascript:window.f = 6'>l</a><button id=k onclick='window.g = 7'>k</button>";
    for (csp, want) in [("", "1,2,3,4,5,6,7"), ("sandbox", ",,,,,,"), ("sandbox allow-same-origin allow-forms", ",,,,,,"), ("sandbox allow-scripts allow-same-origin, sandbox allow-same-origin", ",,,,,,")] {
        let (port, _) = serve(csp, page);
        let mut e = open(port);
        eval(&mut e, "l.click(); k.click(); ''");
        (0..10).for_each(|_| turn(&mut e));
        assert_eq!(eval(&mut e, "[window.a, window.b, window.c, window.d, window.e, window.f, window.g].join()"), want, "{csp:?}");
    }
}

/// A frame's own `sandbox` and the page's: what either forbids is forbidden in it.
#[test]
fn a_frame_is_in_the_pages_sandbox_too() {
    let mut wrong = Vec::new();
    let rows: Vec<Vec<&str>> = TOGETHER.lines().map(|l| l.split(" | ").collect()).collect();
    assert_eq!(rows.len(), 20);
    for r in rows {
        let own = r[1].strip_prefix("own \"").map(|o| format!("sandbox='{}'", o.trim_end_matches('"'))).unwrap_or_default();
        let (port, _) = serve(if r[0] == "no policy" { "" } else { r[0] }, &format!("<!doctype html><script>var out = []; onmessage = e => out.push(e.data)</script><iframe src=/inner {own}></iframe>"));
        let mut e = open(port);
        for _ in 0..25 {
            turn(&mut e);
            std::thread::sleep(Duration::from_millis(20));
        }
        // Chromium's frame was gone before it said what it was, when its form was sent.
        let got = eval(&mut e, "out.join('; ')").replace(&format!("127.0.0.1:{port}"), "a.localhost:P");
        let ok = match r[2] {
            "silent" => got.is_empty(),
            "form sent" => got.ends_with("; form sent"),
            said => got == said.replace(" popup false", ""),
        };
        if !ok {
            wrong.push(format!("{r:?}\n   aether {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two tabs with the same page: neither passes for the other, and nothing goes between them.
#[test]
fn two_tabs_of_nobodys_share_nothing() {
    let page = "<!doctype html><script>var out = [], ch = new BroadcastChannel('c'); ch.onmessage = e => out.push('heard ' + e.data);
var url = URL.createObjectURL(new Blob(['mine'])); var ask = u => { ch.postMessage('letter'); fetch(u).then(r => r.text()).then(t => out.push('read ' + t), e => out.push('refused')) }</script>";
    // Each tab has a thread of its own.
    let run = |csp: &str| {
        let (port, _) = serve(csp, page);
        let mut a = open(port);
        let blob = eval(&mut a, "url");
        let b = std::thread::spawn(move || {
            let mut b = open(port);
            eval(&mut b, &format!("ask('{blob}'); URL.revokeObjectURL('{blob}'); ''"));
            until(&mut b, "re");
            eval(&mut b, "url.split('/')[0] + ' ' + out.join()")
        });
        let b = b.join().unwrap();
        (0..10).for_each(|_| turn(&mut a));
        eval(&mut a, "ask(url); ''");
        until(&mut a, "re");
        (b, eval(&mut a, "out.join()"))
    };
    assert_eq!(run("sandbox allow-scripts"), ("blob:null refused".into(), "read mine".into()));
    // Without the policy the same two hear each other, and the second takes the first one's address away.
    assert_eq!(run(""), ("blob:http: read mine".into(), "heard letter,refused".into()));
}
