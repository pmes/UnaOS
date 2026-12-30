// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10642; review C35, C36): a page is shown before its pictures, they come beside the engine's thread, and
//! Stop, another page and the tab's end stop them. A server on 127.0.0.1; nothing else is asked.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const PAGE: &str = "<html><body style='margin:0'><img id=a src=/fast.png><img id=b src=/slow.png>\
    <script>window.onload=function(){var g=function(i){return document.getElementById(i).naturalWidth};\
    document.body.id='loaded '+g('a')+' '+g('b')}</script></body></html>";

fn png(w: u32) -> Vec<u8> {
    gneiss_pal::dsp::image::encode_rgba(w, 1, &vec![200; w as usize * 4]).unwrap()
}

/// The server: `/slow.png` begins (an image, 1,000,000 bytes said) and ends when told; what became of its connection is told back.
fn serve() -> (u16, Sender<()>, Receiver<bool>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (go, wait) = channel::<()>();
    let (tell, told) = channel();
    let wait = std::sync::Arc::new(std::sync::Mutex::new(wait));
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (wait, tell) = (wait.clone(), tell.clone());
            std::thread::spawn(move || answer(c, &wait, &tell));
        }
    });
    (port, go, told)
}

fn answer(mut c: TcpStream, wait: &std::sync::Mutex<Receiver<()>>, tell: &Sender<bool>) {
    let mut rd = BufReader::new(c.try_clone().unwrap());
    let (mut first, mut line) = (String::new(), String::new());
    let _ = rd.read_line(&mut first);
    while rd.read_line(&mut line).is_ok_and(|n| n > 2) {
        line.clear();
    }
    let mut send = |ty: &str, b: &[u8]| {
        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
        c.write_all(b).is_ok()
    };
    match first.split_whitespace().nth(1).unwrap_or("") {
        "/page" => send("text/html", PAGE.as_bytes()),
        "/fast.png" => send("image/png", &png(3)),
        "/slow.png" => {
            let done = wait.lock().unwrap().recv_timeout(Duration::from_secs(20)).is_ok();
            let _ = tell.send(done);
            send("image/png", &png(5))
        }
        _ => send("text/html", b"<html><title>other</title></html>"),
    };
}

fn open(port: u16) -> aether::AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "page_images"); // nothing under the person's own directories
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut e = aether::AetherEngine::new();
    let t = Instant::now();
    let page = rt.block_on(aether::net::fetch_page_first(&format!("http://127.0.0.1:{port}/page"))).unwrap();
    e.load_page(page, true);
    e.render_frame();
    assert!(t.elapsed() < Duration::from_secs(10), "the page waits for no picture");
    e
}

/// The body's id: what the page's `onload` said.
fn said(e: &aether::AetherEngine) -> String {
    let body = e.document.as_ref().and_then(|d| d.select("body").ok()?.next());
    body.and_then(|b| b.attributes.borrow().get("id").map(String::from)).unwrap_or_default()
}

fn tick_until(e: &mut aether::AetherEngine, f: impl Fn(&aether::AetherEngine) -> bool) -> bool {
    let t = Instant::now();
    while !f(e) && t.elapsed() < Duration::from_secs(10) {
        e.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    f(e)
}

#[test]
fn a_page_is_shown_first_and_its_load_event_follows_the_last_picture() {
    let (port, go, _told) = serve();
    let mut e = open(port);
    let at = |n: &str| format!("http://127.0.0.1:{port}/{n}.png");
    assert!(e.images_loading());
    assert!(tick_until(&mut e, |_| aether::images::has(&at("fast"))), "the first shows while the second is still to come");
    assert!(e.images_loading() && !aether::images::has(&at("slow")) && said(&e).is_empty());
    go.send(()).unwrap();
    assert!(tick_until(&mut e, |e| said(e) == "loaded 3 5"), "{}", said(&e));
    assert!(!e.images_loading());
}

#[test]
fn stop_ends_the_pictures_and_the_page_stays() {
    let (port, _go, _told) = serve();
    let mut e = open(port);
    let fast = format!("http://127.0.0.1:{port}/fast.png");
    assert!(tick_until(&mut e, |_| aether::images::has(&fast)));
    let t = Instant::now();
    e.stop_images();
    assert!(!e.images_loading());
    assert!(tick_until(&mut e, |e| said(e) == "loaded 3 0"), "{}", said(&e));
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn another_page_owes_nothing_of_the_last() {
    let (port, _go, _told) = serve();
    let mut e = open(port);
    assert!(e.images_loading());
    e.load_html("about:blank", "<html><title>blank</title></html>", true);
    assert!(!e.images_loading());
}
