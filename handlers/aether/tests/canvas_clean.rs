// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CANVAS-CLEAN (LEDGER SR2019): a page draws the pictures and films of any site and reads back none that is not its own (HTML
//! 4.12.5.1.16). Every source, every way into a canvas and every way out, against Chromium 158 (evidence/wave36-seat/aetherwin/
//! w9.txt). 127.0.0.1 is the page's site, localhost the other one.

use aether::AetherEngine;
use bandy::SMessage;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const CHROMIUM: &str = include_str!("../../../docs/dev/evidence/wave36-seat/aetherwin/w9.txt");
const PNG: &[u8] = include_bytes!("data/clean/dot.png");

/// Where Aether is stricter than Chromium: it asks for no leave yet (AETHER-IMG-CROSSORIGIN, AETHER-MEDIA-CORS).
const STRICTER: [&str; 2] = ["another, crossorigin", "film of another, crossorigin"];
/// Not made here: the stream is refused whole, and the last row is of what is always given.
const NOT_ASKED: [&str; 2] = ["stream", "put on a tainted one, measured"];

fn serve() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let t = String::from_utf8_lossy(&b[..n]).to_string();
                let path = t.split(' ').nth(1).unwrap_or("/").to_string();
                let to = path.split_once("to=").map(|p| p.1.replace("%3A", ":").replace("%2F", "/"));
                let (status, kind, body): (String, &str, Vec<u8>) = match path.split('?').next().unwrap() {
                    "/r" => (format!("302 Found\r\nLocation: {}", to.unwrap()), "text/plain", vec![]),
                    "/page" => ("200 OK".into(), "text/html", format!("<!doctype html><link rel=stylesheet href=http://localhost:{port}/d/s.css><link rel=stylesheet href=/e/t.css><p class=x>x</p><p class=y>y</p><img id=own src=/i><img id=red src='/r?to=http://localhost:{port}/i'><img id=other src=http://localhost:{port}/i>").into()),
                    "/d/s.css" => ("200 OK".into(), "text/css", b".x { background: url(named.png) }".to_vec()),
                    "/e/t.css" => ("200 OK".into(), "text/css", b".y { background: url(moved.png) }".to_vec()),
                    "/e/moved.png" => (format!("302 Found\r\nLocation: http://localhost:{port}/i"), "text/plain", vec![]),
                    _ => ("200 OK".into(), "image/png", PNG.to_vec()),
                };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(&body);
            });
        }
    });
    port
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap()
}

/// Runs the page, playing the player: each film it is asked for has one picture.
fn until(e: &mut AetherEngine, done: &str) -> String {
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 20);
        e.tick();
        e.render_frame();
        for m in e.take_media_requests() {
            let (SMessage::MediaPoster { url } | SMessage::PlayMedia { url, .. }) = m else { continue };
            e.on_media_message(&SMessage::MediaOpened { url: url.clone(), duration_ns: 1_000_000_000, width: 4, height: 4, video: "V_VP8".into(), audio: String::new(), real_video: true, audio_clock: false, info: String::new() });
            e.on_media_message(&SMessage::MediaFrame { url, pts_ns: 0, width: 4, height: 4, rgba: vec![200; 64], levels: vec![] });
        }
        let said = eval(e, "out.join('\\n')");
        if said.ends_with(done) {
            return said;
        }
        assert!(Instant::now() < end, "not done:\n{said}");
    }
}

const TOOLS: &str = "var out = [], cv = () => { var c = document.createElement('canvas'); c.width = c.height = 8; return c }, x = c => c.getContext('2d');
var T = async f => { try { var r = await f(); return r === undefined ? 'ok' : String(r) } catch (e) { return e.name } };
var reads = async c => [await T(() => { x(c).getImageData(0, 0, 1, 1) }), await T(() => { c.toDataURL() }), await T(() => new Promise((r, j) => { try { c.toBlob(b => r(b ? 'ok' : 'null')) } catch (e) { j(e) } }))].join(' ');";

const ROWS: &str = r##"(async () => {
 const load = (t, u, c) => new Promise((r, j) => { var e = document.createElement(t); if (c) e.crossOrigin = c; e.onload = e.onloadeddata = () => r(e); e.onerror = () => j({ name: 'no load' }); e.src = u; if (t == 'video') e.muted = true; document.body.append(e) });
 const S = { 'same site': () => load('img', A + '/i'), 'another site': () => load('img', B + '/i'), 'another, crossorigin': () => load('img', B + '/i?cors=1', 'anonymous'), 'another gives leave, not asked': () => load('img', B + '/i?cors=2'),
  'same, sent to another': () => load('img', A + '/r?to=' + encodeURIComponent(B + '/i')), 'another, sent back': () => load('img', B + '/r?to=' + encodeURIComponent(A + '/i')), 'data:': () => load('img', 'data:image/svg+xml,' + encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><rect width='4' height='4'/></svg>")),
  'blob:': async () => load('img', URL.createObjectURL(await (await fetch(A + '/i')).blob())), 'film of the same': () => load('video', A + '/v'), 'film of another': () => load('video', B + '/v'), 'film of another, crossorigin': () => load('video', B + '/v?cors=1', 'anonymous') };
 for (const n in S) { let s; try { s = await S[n]() } catch (e) { out.push(n + ' | ' + e.name); continue }
  const row = async (w, f) => out.push(n + ' | ' + w + ' | ' + await T(f));
  await row('drawImage', async () => { var c = cv(); x(c).drawImage(s, 0, 0); return reads(c) });
  if (!/^(same site|another site|film of another)$/.test(n)) continue;
  await row('drawn outside', async () => { var c = cv(); x(c).drawImage(s, 100, 100); return reads(c) });
  await row('drawn with alpha 0', async () => { var c = cv(); x(c).globalAlpha = 0; x(c).drawImage(s, 0, 0); return reads(c) });
  await row('drawn 0 wide', async () => { var c = cv(); x(c).drawImage(s, 0, 0, 0, 0); return reads(c) });
  await row('pattern made', async () => { var c = cv(); x(c).createPattern(s, 'repeat'); return reads(c) });
  await row('pattern set', async () => { var c = cv(); x(c).fillStyle = x(c).createPattern(s, 'repeat'); return reads(c) });
  await row('pattern filled', async () => { var c = cv(); x(c).fillStyle = x(c).createPattern(s, 'repeat'); x(c).fillRect(0, 0, 9, 9); return reads(c) });
  await row('pattern stroked', async () => { var c = cv(); x(c).strokeStyle = x(c).createPattern(s, 'repeat'); x(c).strokeRect(1, 1, 3, 3); return reads(c) });
  await row('canvas of canvas', async () => { var c = cv(), d = cv(); x(c).drawImage(s, 0, 0); x(d).drawImage(c, 0, 0); return reads(d) });
  await row('bitmap', async () => { var c = cv(); x(c).drawImage(await createImageBitmap(s), 0, 0); return reads(c) });
  await row('bitmap of a tainted canvas', async () => { var c = cv(), d = cv(); x(c).drawImage(s, 0, 0); x(d).drawImage(await createImageBitmap(c), 0, 0); return reads(d) });
  await row('bitmap cloned', async () => { var c = cv(); x(c).drawImage(structuredClone(await createImageBitmap(s)), 0, 0); return reads(c) });
  await row('bitmap transferred', async () => { var b = await createImageBitmap(s), c = cv(); x(c).drawImage(structuredClone(b, { transfer: [b] }), 0, 0); return reads(c) });
  await row('offscreen', async () => { var o = new OffscreenCanvas(8, 8); x(o).drawImage(s, 0, 0); return [await T(() => { x(o).getImageData(0, 0, 1, 1) }), await T(() => o.convertToBlob().then(() => {})), await T(async () => { var c = cv(); x(c).drawImage(o.transferToImageBitmap(), 0, 0); return reads(c) }), 'then ' + await T(() => { x(o).getImageData(0, 0, 1, 1) })].join(' ') });
  await row('width set again', async () => { var c = cv(); x(c).drawImage(s, 0, 0); c.width = 8; return reads(c) });
  await row('reset()', async () => { var c = cv(); x(c).drawImage(s, 0, 0); x(c).reset(); return reads(c) });
  await row('cleared', async () => { var c = cv(); x(c).drawImage(s, 0, 0); x(c).clearRect(0, 0, 9, 9); return reads(c) });
  await row('webgl', async () => { var g = document.createElement('canvas').getContext('webgl'); g.bindTexture(g.TEXTURE_2D, g.createTexture()); var d = cv(); x(d).drawImage(s, 0, 0); return [await T(() => g.texImage2D(g.TEXTURE_2D, 0, g.RGBA, g.RGBA, g.UNSIGNED_BYTE, s)), await T(() => g.texImage2D(g.TEXTURE_2D, 0, g.RGBA, g.RGBA, g.UNSIGNED_BYTE, d)), await T(() => g.texSubImage2D(g.TEXTURE_2D, 0, 0, 0, g.RGBA, g.UNSIGNED_BYTE, s))].join(' ') });
 }
 out.push('done') })(); ''"##;

#[test]
fn as_chromium_every_source_by_every_way() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "canvas_clean");
    aether::media::set_cache_dir(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("canvas_clean_{}", std::process::id())));
    let port = serve();
    let mut e = AetherEngine::new();
    e.load_html(&format!("http://127.0.0.1:{port}/p"), "<!doctype html><body>", true);
    eval(&mut e, &format!("{TOOLS} var A = 'http://127.0.0.1:{port}', B = 'http://localhost:{port}'; {ROWS}"));
    let said = until(&mut e, "done");
    let mut wrong = Vec::new();
    let mut rows = 0;
    for want in CHROMIUM.lines().filter(|l| l.contains(" | ") && !NOT_ASKED.iter().any(|n| l.contains(&format!("| {n} |")))) {
        rows += 1;
        let name = want.rsplit_once(" | ").unwrap().0;
        let got = said.lines().find(|l| l.rsplit_once(" | ").is_some_and(|r| r.0 == name)).unwrap_or("no row");
        let strict = STRICTER.iter().any(|s| name.starts_with(&format!("{s} |"))) && got.ends_with("| SecurityError SecurityError SecurityError");
        if got != want && !strict {
            wrong.push(format!("chromium {want}\n  aether {got}"));
        }
    }
    assert_eq!(rows, 62, "the rows of w9.txt");
    assert!(wrong.is_empty(), "{} of {rows}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The pictures the shell fetched with the page: by where each came from, not by the name it is kept under. A picture that a sheet of
/// the other site names is kept under the page's own address too, and one that a sheet of the page's names, and that was sent on, under both.
#[test]
fn a_picture_that_came_with_the_page_is_whose_it_was() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "canvas_clean");
    let port = serve();
    let page = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(aether::net::fetch_page(&format!("http://127.0.0.1:{port}/page"))).unwrap();
    let mut e = AetherEngine::new();
    e.load_page(page, true);
    eval(&mut e, &format!("{TOOLS} (async () => {{ var named = new Image; named.src = '/named.png'; var moved = new Image; moved.src = '/moved.png'; document.body.append(named, moved); for (var k = 0; k < 20; k++) await new Promise(r => setTimeout(r, 0));
        for (const [n, i] of [['own', own], ['red', red], ['other', other], ['named', named], ['moved', moved]]) {{ var c = cv(); x(c).drawImage(i, 0, 0); out.push(n + ' ' + i.naturalWidth + ' ' + await T(() => {{ x(c).getImageData(0, 0, 1, 1) }})) }} out.push('done') }})().catch(e => out.push(e.name + e.message, 'done')); ''"));
    assert_eq!(until(&mut e, "done"), "own 1 ok\nred 1 SecurityError\nother 1 SecurityError\nnamed 1 SecurityError\nmoved 1 SecurityError\ndone");
}

/// A film is played from the cache, which outlives the program: it is the page's own only with a mark that says every part of it came
/// from the origin of its address. Without one, as those cached before there were marks, it plays and is not read.
#[test]
fn a_film_without_a_mark_is_shown_and_not_read() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "canvas_clean");
    aether::media::set_cache_dir(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("canvas_clean_{}", std::process::id())));
    let port = serve();
    let old = aether::media::cache_path(&format!("http://127.0.0.1:{port}/old"));
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "a film").unwrap();
    let mut e = AetherEngine::new();
    e.load_html(&format!("http://127.0.0.1:{port}/p"), "<!doctype html><body>", true);
    eval(&mut e, &format!("{TOOLS} (async () => {{ for (const u of ['/new', '/old', '/r?to=http://localhost:{port}/v', '/r?to=http://127.0.0.1:{port}/v']) {{
        var v = document.createElement('video'); v.muted = true; await new Promise(r => {{ v.onloadeddata = r; v.src = u; document.body.append(v) }}); var c = cv(); x(c).drawImage(v, 0, 0); out.push(v.videoWidth + ' ' + await T(() => {{ x(c).getImageData(0, 0, 1, 1) }})) }} out.push('done') }})(); ''"));
    assert_eq!(until(&mut e, "done"), "4 ok\n4 SecurityError\n4 SecurityError\n4 ok\ndone");
}
