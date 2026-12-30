// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-IMG-CROSSORIGIN and AETHER-MEDIA-CORS (LEDGER SR2022): a picture or a film that says `crossorigin` is asked for with CORS: it
//! is shown, and read by a canvas, with the other site's leave, and not shown without (HTML 2.5.4, Fetch 4.10). Row by row beside
//! Chromium 158 (evidence/wave36-seat/aetherwin/w12.txt, w13.txt). 127.0.0.1 is the page's site, localhost the other one.

use aether::AetherEngine;
use bandy::SMessage;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const CHROMIUM: &str = include_str!("../../../docs/dev/evidence/wave36-seat/aetherwin/w12.txt");
const PNG: &[u8] = include_bytes!("data/clean/dot.png");

type Asked = Arc<Mutex<Vec<String>>>;

fn plain(s: &str) -> String {
    [("%3A", ":"), ("%2F", "/"), ("%3F", "?"), ("%3D", "="), ("%26", "&"), ("%2C", ","), ("%20", " ")].iter().fold(s.to_string(), |s, (a, b)| s.replace(a, b))
}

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
                let field = |k: &str| t.lines().find_map(|l| l.split_once(": ").filter(|f| f.0.eq_ignore_ascii_case(k)).map(|f| f.1.to_string()));
                let query = path.split_once('?').map(|p| p.1).unwrap_or("");
                let has = |k: &str| query.split('&').find_map(|q| q.split_once('=').filter(|q| q.0 == k).map(|q| plain(q.1)));
                kept.lock().unwrap().push(format!("{} {} origin={} cookie={} mode={}", t.split(' ').next().unwrap(), plain(&path), field("origin").unwrap_or("None".into()), field("cookie").unwrap_or("None".into()), field("sec-fetch-mode").unwrap_or_default()));
                let mut leave = has("acao");
                let (mut head, mut body, mut kind) = ("200 OK\r\n".to_string(), PNG.to_vec(), "image/png");
                match path.split('?').next().unwrap() {
                    "/r" => (head, body) = (format!("302 Found\r\nLocation: {}\r\n", has("to").unwrap()), vec![]),
                    // A film in parts of a thousand; `leave` says on which parts leave is given.
                    "/parts" => {
                        let from: usize = field("range").and_then(|r| r["bytes=".len()..].split('-').next().unwrap().parse().ok()).unwrap_or(0);
                        body = vec![7; (3000 - from).min(1000)];
                        head = format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/3000\r\n", from + body.len() - 1);
                        let given = has("leave").unwrap();
                        leave = (given == "all" || given == "first" && from == 0 || given == "later" && from > 0).then(|| "*".into());
                    }
                    "/slow" => std::thread::sleep(Duration::from_millis(40)),
                    "/page" => {
                        std::thread::sleep(Duration::from_millis(40));
                        (body, kind) = (format!("<!doctype html><p>x</p><img id=a crossorigin src='http://localhost:{}/slow?acao=*'>", has("other").unwrap()).into(), "text/html");
                    }
                    "/app/sw.js" => (body, kind) = (b"var port = self.location.href.split(':')[2].split('/')[0]; self.addEventListener('fetch', e => { var u = e.request.url; if (u.includes('/app/own')) e.respondWith(fetch('/i')); if (u.includes('/app/opaque')) e.respondWith(fetch('http://localhost:' + port + '/i', { mode: 'no-cors' })); if (u.includes('/app/leave')) e.respondWith(fetch('http://localhost:' + port + '/i?acao=*', { mode: 'cors' })) })".to_vec(), "text/javascript"),
                    _ => {}
                }
                if let Some(a) = leave {
                    head += &format!("Access-Control-Allow-Origin: {}\r\n", if a == "me" { field("origin").unwrap_or("none".into()) } else { a });
                }
                if let Some(c) = has("cred") {
                    head += &format!("Access-Control-Allow-Credentials: {c}\r\n");
                }
                if has("keep").is_some() {
                    head += "Cache-Control: max-age=600\r\n";
                }
                let _ = write!(c, "HTTP/1.1 {head}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(&body);
            });
        }
    });
    (port, asked)
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap()
}

/// Runs the page to its end, playing the player: each film it is asked for has one picture.
fn run(e: &mut AetherEngine) -> String {
    let end = Instant::now() + Duration::from_secs(60);
    let mut open: Vec<String> = Vec::new();
    loop {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 5);
        e.tick();
        e.render_frame();
        for m in e.take_media_requests() {
            match m {
                SMessage::MediaPoster { url } | SMessage::PlayMedia { url, .. } => open.push(url),
                SMessage::MediaError { .. } => _ = e.on_media_message(&m), // it goes over the bus and comes back
                _ => {}
            }
        }
        // A film that another element has open already is asked for once.
        let waits: Vec<String> = e.media_elements().iter().filter(|m| aether::media::ready_state(&m.node) == 0 && open.contains(&m.url)).map(|m| m.url.clone()).collect();
        for url in waits {
            e.on_media_message(&SMessage::MediaOpened { url: url.clone(), duration_ns: 1_000_000_000, width: 4, height: 4, video: "V_VP8".into(), audio: String::new(), real_video: true, audio_clock: false, info: String::new() });
            e.on_media_message(&SMessage::MediaFrame { url, pts_ns: 0, width: 4, height: 4, rgba: vec![200; 64], levels: vec![] });
        }
        let said = eval(e, "out.join('\\n')");
        if said.ends_with("done") {
            return said;
        }
        assert!(Instant::now() < end, "not done:\n{said}");
    }
}

const TOOLS: &str = "var out = [], E = encodeURIComponent, turns = async n => { for (var k = 0; k < n; k++) await new Promise(r => setTimeout(r, 0)) };
var load = (t, u, c) => new Promise(r => { var e = document.createElement(t); if (c !== null) e.setAttribute('crossorigin', c); e.onload = e.onloadeddata = () => r(e); e.onerror = () => r(null); if (t == 'video') e.muted = true; e.src = u; document.body.append(e) });
var read = e => { if (!e) return 'error'; var x = document.createElement('canvas').getContext('2d'); x.drawImage(e, 0, 0); try { x.getImageData(0, 0, 1, 1); return 'read' } catch (q) { return q.name } };";

const ROWS: &str = r##"(async () => { var n = 0; for (const t of ['img', 'video']) { const p = t == 'img' ? '/i' : '/v'; for (const [name, u] of [
  ['no header', B + p + '?'], ['*', B + p + '?acao=*'], ['*, cred true', B + p + '?acao=*&cred=true'], ['my origin', B + p + '?acao=me'], ['my origin, cred true', B + p + '?acao=me&cred=true'], ['my origin, cred TRUE', B + p + '?acao=me&cred=TRUE'], ['another origin', B + p + '?acao=http://x.localhost'], ['null', B + p + '?acao=null'],
  ['same site', A + p + '?'], ['same, on to * ', A + '/r?to=' + E(B + p + '?acao=*')], ['same, on to null', A + '/r?to=' + E(B + p + '?acao=null')], ['same, on to no header', A + '/r?to=' + E(B + p + '?')], ['* on to same, no header', B + '/r?acao=*&to=' + E(A + p + '?')], ['* on to same, *', B + '/r?acao=*&to=' + E(A + p + '?acao=*')], ['no header on to same', B + '/r?to=' + E(A + p + '?acao=*')], ['data:', 'data:image/svg+xml,' + E("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>")]])
  for (const c of [null, 'anonymous', '', 'nonsense', 'use-credentials']) { if (t == 'video' && name == 'data:') continue; if ((c === '' || c == 'nonsense') && name != '*') continue;
    out.push(t + ' | ' + name + ' | ' + (c === null ? 'none' : '"' + c + '"') + ' | ' + read(await load(t, u.startsWith('data:') ? u : u + (u.includes('/r?') ? '&t=' + t : '&n=' + n++), c))) }
  const k = B + p + '?keep=1&acao=*&k='; for (const [name, a, b] of [['plain, then anonymous', null, 'anonymous'], ['anonymous, then plain', 'anonymous', null], ['plain, then use-credentials', null, 'use-credentials']]) { const u = k + E(name); var x = read(await load(t, u, a)), y = read(await load(t, u, b)); out.push(t + ' | cached | ' + name + ' | ' + x + ' ' + y) }
  const g = B + p + '?keep=1&k=none' + t; var x = read(await load(t, g, null)), y = read(await load(t, g, 'anonymous')), z = read(await load(t, g, null)); out.push(t + ' | cached, no header | plain, anonymous, plain | ' + x + ' ' + y + ' ' + z);
  if (t == 'img') { var i = await load(t, B + p + '?acao=*&late=1', null); var a = read(i); i.crossOrigin = 'anonymous'; for (var w = 0; w < 400 && !(i.complete && w > 5); w++) await turns(1); out.push('img | set later | plain, then anonymous | ' + a + ' ' + read(i.naturalWidth ? i : null)) }
} out.push('done') })(); ''"##;

/// Stricter than Chromium, which gives a film that was once read with leave to a `<video>` that asks for none.
const STRICTER: [(&str, &str); 2] = [("video | cached | anonymous, then plain", "read SecurityError"), ("video | cached, no header | plain, anonymous, plain", "SecurityError error SecurityError")];

fn start(port: u16) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "cors_pictures");
    aether::media::set_cache_dir(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cors_pictures_{}", std::process::id())));
    let mut e = AetherEngine::new();
    e.load_html(&format!("http://127.0.0.1:{port}/p"), "<!doctype html><body>", true);
    eval(&mut e, &format!("{TOOLS} var A = 'http://127.0.0.1:{port}', B = 'http://localhost:{port}'; ''"));
    e
}

fn cookie(at: &str) {
    let at = gneiss_pal::api::http::Url::parse(at).unwrap();
    assert!(aether::net::cookie_jar().lock().unwrap().set_cookie(&at, "c=1; Path=/; SameSite=None; Secure", 1_700_000_000, true));
}

#[test]
fn leave_is_asked_and_kept_to() {
    let (port, asked) = serve();
    let mut e = start(port);
    eval(&mut e, ROWS);
    let said = run(&mut e);
    let (mut wrong, mut rows) = (Vec::new(), 0);
    for want in CHROMIUM.lines().take_while(|l| *l != "done") {
        rows += 1;
        let (name, answer) = want.rsplit_once(" | ").unwrap();
        let answer = STRICTER.iter().find(|s| s.0 == name).map_or(answer, |s| s.1);
        let got = said.lines().filter_map(|l| l.rsplit_once(" | ")).find(|r| r.0 == name).map_or("no row", |r| r.1);
        if got != answer {
            wrong.push(format!("{name}: chromium {answer}, aether {got}"));
        }
    }
    assert_eq!(rows, 106, "the rows of w12.txt");
    assert!(wrong.is_empty(), "{} of {rows}:\n{}", wrong.len(), wrong.join("\n"));
    let asked = asked.lock().unwrap().clone();
    assert!(asked.iter().all(|a| a.starts_with("GET ")), "no question before it: {asked:?}");
    let to: Vec<&str> = asked.iter().filter(|a| a.contains("/i?acao=*&n=")).map(|a| a.split_once(" origin=").unwrap().1).collect();
    assert_eq!(to.len(), 5, "{asked:?}");
    assert!(to[0].starts_with("None ") && !to[0].ends_with("mode=cors"), "{to:?}");
    assert!(to[1..].iter().all(|t| t.starts_with(&format!("http://127.0.0.1:{port} ")) && t.ends_with("mode=cors")), "{to:?}");
}

/// Whose cookies go: none to another origin without `use-credentials`; its own with it, as with a plain picture; the page's to itself.
#[test]
fn cookies_go_by_the_mode() {
    let (port, asked) = serve();
    cookie(&format!("http://localhost:{port}/"));
    cookie(&format!("http://127.0.0.1:{port}/"));
    let mut e = start(port);
    eval(&mut e, "(async () => { for (const t of ['img', 'video']) for (const c of [null, 'anonymous', 'use-credentials']) for (const at of [A, B]) await load(t, at + '/' + t + '?acao=me&cred=true&w=' + c + (at == A ? 'own' : 'other'), c); out.push('done') })(); ''");
    run(&mut e);
    let asked = asked.lock().unwrap().clone();
    let got = |t: &str, w: &str| asked.iter().find(|a| a.contains(&format!("/{t}?acao=me&cred=true&w={w} "))).unwrap_or_else(|| panic!("{t} {w}: {asked:?}")).contains("cookie=c=1");
    for t in ["img", "video"] {
        assert_eq!(["nullown", "nullother", "anonymousown", "anonymousother", "use-credentialsown", "use-credentialsother"].map(|w| got(t, w)), [true, true, true, false, true, true], "{t}");
    }
}

/// Sent on through another site and back to the page's own: the page's cookies stay at home, for `fetch` as for a picture, since the
/// other site chose the address (Fetch 4.6; Chromium: w12.txt). `include` sends them.
#[test]
fn no_cookies_for_what_another_site_sent_back() {
    let (port, asked) = serve();
    cookie(&format!("http://127.0.0.1:{port}/"));
    let mut e = start(port);
    eval(&mut e, "(async () => { const u = w => B + '/r?acao=me&cred=true&to=' + E(A + '/i?acao=me&cred=true&w=' + w);
        for (const c of ['same-origin', 'include']) out.push(await fetch(u('f-' + c), { credentials: c }).then(r => r.type, x => x.name));
        for (const c of ['anonymous', 'use-credentials']) out.push(read(await load('img', u('i-' + c), c)));
        out.push(await fetch(A + '/i?acao=me&w=f-own').then(r => r.type), 'done') })(); ''");
    assert_eq!(run(&mut e), "cors\ncors\nread\nread\nbasic\ndone");
    let asked = asked.lock().unwrap().clone();
    let got = |w: &str| { let a = asked.iter().find(|a| a.starts_with("GET /i?") && a.contains(&format!("&w={w} "))).unwrap_or_else(|| panic!("{w}: {asked:?}")); (a.contains("cookie=c=1"), a.contains("origin=null")) };
    assert_eq!(["f-same-origin", "f-include", "i-anonymous", "i-use-credentials", "f-own"].map(got), [(false, true), (true, true), (false, true), (true, true), (true, false)]);
}

/// The name holds who asked and how: what one origin got leave for, or what came without cookies, answers nobody and nothing else.
#[test]
fn leave_is_for_who_asked_and_how() {
    let (port, asked) = serve();
    let (second, _) = serve();
    for t in ["img", "video"] {
        let u = format!("http://localhost:{port}/{t}?acao=http://127.0.0.1:{port}&one=1");
        for (at, want) in [(port, "read"), (second, "error"), (port, "read")] {
            let mut e = start(at);
            eval(&mut e, &format!("load('{t}', '{u}', 'anonymous').then(v => out.push(read(v), 'done')); ''"));
            assert_eq!(run(&mut e), format!("{want}\ndone"), "{t} {at}");
        }
        // Allowed without cookies, and not with them.
        let mut e = start(port);
        eval(&mut e, &format!("(async () => {{ for (const c of ['anonymous', 'use-credentials', 'anonymous', null]) out.push(read(await load('{t}', B + '/{t}?acao=me&two=1', c))); out.push('done') }})(); ''"));
        assert_eq!(run(&mut e), "read\nerror\nread\nSecurityError\ndone", "{t}");
        let n = asked.lock().unwrap().iter().filter(|a| a.contains(&format!("/{t}?acao=me&two=1"))).count();
        assert!(n >= 3, "each is asked for: {n}");
    }
}

/// A film that comes in parts: leave is needed for each (Chromium: w13.txt).
#[test]
fn every_part_of_a_film_needs_leave() {
    let (port, _) = serve();
    let mut e = start(port);
    eval(&mut e, "(async () => { for (const c of [null, 'anonymous']) for (const l of ['all', 'first', 'later', 'none']) out.push(c + ' ' + l + ' ' + read(await load('video', B + '/parts?leave=' + l, c))); out.push('done') })(); ''");
    let said = run(&mut e);
    assert_eq!(said, "null all SecurityError\nnull first SecurityError\nnull later SecurityError\nnull none SecurityError\nanonymous all read\nanonymous first error\nanonymous later error\nanonymous none error\ndone");
}

/// No page gives itself leave: the name that a picture with leave is kept under, written by the page, is a picture asked for like any.
#[test]
fn the_name_is_not_the_leave() {
    let (port, _) = serve();
    let mut e = start(port);
    let mut own = String::new();
    let marks = ["#aether-cors-a", "#aether-cors-c", "#aether-cors-a-0123456789abcdef#aether-cors-a", "#x"];
    for m in marks {
        let m = m.replace('#', "\\x23");
        own += &format!("out.push(read(await load('img', B + '/i?m=1{m}', null)) + ' ' + read(await load('img', B + '/i?m=2{m}', 'anonymous')) + ' ' + read(await load('video', B + '/v?m=1{m}', null)));");
    }
    eval(&mut e, &format!("(async () => {{ {own}
        var i = await load('img', B + '/i?acao=*', 'anonymous'), v = await load('video', B + '/v?acao=*', 'anonymous'); out.push([i.currentSrc == B + '/i?acao=*', v.currentSrc == B + '/v?acao=*', i.src == i.currentSrc].join()); out.push('done') }})(); ''"));
    assert_eq!(run(&mut e), format!("{}true,true,true\ndone", "SecurityError error SecurityError\n".repeat(marks.len())));
}

fn fetch(url: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "cors_pictures");
    let page = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(aether::net::fetch_page(url)).unwrap();
    let mut e = AetherEngine::new();
    e.load_page(page, true);
    e
}

/// With the page: the shell fetches ahead without CORS, so what says `crossorigin` is left to the page; the same address with and
/// without is two pictures; and a sheet's picture never stands under the name of one with leave.
#[test]
fn a_page_that_comes_with_its_pictures() {
    let (port, asked) = serve();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0u8; 8192];
            let _ = c.read(&mut b);
            let sheet: String = ["#aether-cors-a", "#aether-cors-c"].iter().map(|m| format!("p {{ background: url(http://localhost:{port}/i?m=4{m}) }}")).collect();
            let body = format!("<!doctype html><style>{sheet}</style><p>x</p><img id=a src='http://localhost:{port}/i?m=4'><img id=b crossorigin src='http://localhost:{port}/i?m=4'><img id=c crossorigin src='http://localhost:{port}/i?acao=*'><img id=d src='http://localhost:{port}/i?acao=*'>");
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let mut e = fetch(&format!("http://127.0.0.1:{at}/p"));
    eval(&mut e, &format!("{TOOLS} (async () => {{ for (var k = 0; k < 400 && (k < 5 || [a, b, c, d].some(i => !i.complete)); k++) await turns(1); out.push([a, b, c, d].map(i => i.naturalWidth ? read(i) : 'not shown').join(), 'done') }})(); ''"));
    assert_eq!(run(&mut e), "SecurityError,not shown,read,SecurityError\ndone");
    let from: Vec<bool> = asked.lock().unwrap().iter().filter(|a| a.contains("/i?acao=* ")).map(|a| a.contains("origin=None")).collect();
    assert_eq!(from, [true, false], "ahead without CORS, and by the page with it");
}

/// A service worker's answer: its own site's and one it got with leave are shown and read; one it may not read itself is no answer to
/// a picture that asks for leave, and is shown and not read without. `blob:` and `data:` are the page's own, with `crossorigin` or not.
#[test]
fn what_a_worker_and_the_page_itself_give() {
    let (port, _) = serve();
    let mut e = start(port);
    eval(&mut e, "navigator.serviceWorker.register('/app/sw.js', { scope: '/app/' }).then(async r => { for (var k = 0; k < 4000 && !r.active; k++) await turns(1); out.push(r.active ? 'on' : 'off', 'done') }, x => out.push(x.name, 'done')); ''");
    assert_eq!(run(&mut e), "on\ndone");
    let mut e = AetherEngine::new();
    e.load_html(&format!("http://127.0.0.1:{port}/app/doc"), "<!doctype html><body>", true);
    eval(&mut e, &format!("{TOOLS} (async () => {{ for (const u of ['/app/own', '/app/leave', '/app/opaque']) out.push(u + ' ' + read(await load('img', u, 'anonymous')));
        var u = URL.createObjectURL(new Blob([Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='), c => c.charCodeAt(0))])); for (const c of [null, 'anonymous', 'use-credentials']) out.push(read(await load('img', u, c)));
        out.push('done') }})(); ''"));
    assert_eq!(run(&mut e), "/app/own read\n/app/leave read\n/app/opaque error\nread\nread\nread\ndone");
}

/// Prints how long a page and its one `crossorigin` picture take to be seen, each answer 40 ms away: for a person to read.
#[test]
#[ignore = "prints a time"]
fn how_long_it_takes() {
    let (port, _) = serve();
    let (mut page, mut picture) = (vec![], vec![]);
    for _ in 0..15 {
        let t = Instant::now();
        let mut e = fetch(&format!("http://127.0.0.1:{port}/page?other={port}"));
        e.render_frame();
        page.push(t.elapsed().as_millis());
        while eval(&mut e, "a.naturalWidth") == "0" {
            e.tick();
            e.render_frame();
            std::thread::sleep(Duration::from_millis(1));
        }
        picture.push(t.elapsed().as_millis());
    }
    page.sort();
    picture.sort();
    println!("TIME page seen {} ms, picture seen {} ms (median of 15)", page[7], picture[7]);
}
