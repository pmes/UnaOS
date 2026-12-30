// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SIZEREAD (LEDGER SR2075, cured by SR2078): a server that says no length, or never stops, against the 10 MiB a response may have. Loopback
//! only. The runner is demux_core's `sizes_kit`: a child process under a memory ceiling and a clock.

#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use aether::net;
use aether::security::initiator::Initiator;
use sizes_kit::within;
use std::io::{Read, Write};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// The memory the child may hold: a response's 10 MiB several times over.
const MB: usize = 128;

const WORKER: &str = "self.addEventListener('fetch', function (e) {
    if (e.request.url.endsWith('/app/go')) { e.respondWith(Response.redirect('/app/endless', 302)); } });";

/// A server that states no length. `/page` and `/sheet` are pages naming `/endless`; `/small` is 1 MiB, `/long` 256 MiB;
/// `/endless` goes on until the reader leaves. Two state a length: `/short` says 100 bytes and goes on, `/huge` says 2^64 - 1.
/// `/app/sw.js` is a service worker that sends `/app/go` on to `/app/endless` and answers nothing else.
fn serve() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
                let ty = if path.starts_with("/page") || path.starts_with("/sheet") { "text/html" } else { "application/octet-stream" };
                let ty = if path == "/app/sw.js" { "text/javascript" } else { ty };
                let says = match path.as_str() {
                    "/short" => "Content-Length: 100\r\n",
                    "/huge" => "Content-Length: 18446744073709551615\r\n",
                    _ => "",
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\n{says}Cache-Control: no-store\r\nConnection: close\r\n\r\n").as_bytes());
                let many = match path.as_str() {
                    "/page" => return drop(c.write_all(b"<script src='/endless'></script>")),
                    "/sheet" => return drop(c.write_all(b"<link rel=stylesheet href='/endless'>")),
                    "/app/sw.js" => return drop(c.write_all(WORKER.as_bytes())),
                    "/most" => 160,
                    "/small" => 16,
                    "/long" => 4096,
                    _ => u64::MAX,
                };
                let part = [b' '; 65536];
                for _ in 0..many {
                    if c.write_all(&part).is_err() {
                        break;
                    }
                }
            });
        }
    });
    at
}

fn wait<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
}

/// The control: a response of 1 MiB that states no length is read whole.
#[test]
fn a_small_response_without_a_length_is_read() {
    within("a_small_response_without_a_length_is_read", 30, MB, Vec::new, |_| {
        assert_eq!(wait(net::fetch_bytes(&format!("{}/small", serve()))).unwrap().len(), 1 << 20);
    });
}

#[test]
fn a_long_response_is_refused_at_the_cap() {
    within("a_long_response_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_bytes(&format!("{}/long", serve()))).is_err());
    });
}

#[test]
fn a_response_that_never_ends_is_refused_at_the_cap() {
    within("a_response_that_never_ends_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_bytes(&format!("{}/endless", serve()))).is_err());
    });
}

#[test]
fn an_answer_to_a_form_that_never_ends_is_refused_at_the_cap() {
    within("an_answer_to_a_form_that_never_ends_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        let ty = "application/x-www-form-urlencoded";
        assert!(wait(net::post_document_from(&format!("{}/endless", serve()), ty, "a=1", &Initiator::person())).is_err());
    });
}

#[test]
fn a_page_whose_script_never_ends_is_opened() {
    within("a_page_whose_script_never_ends_is_opened", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_page(&format!("{}/page", serve()))).is_ok());
    });
}

#[test]
fn a_page_whose_sheet_never_ends_is_opened() {
    within("a_page_whose_sheet_never_ends_is_opened", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_page(&format!("{}/sheet", serve()))).is_ok());
    });
}

/// SR2078: exactly the 10 MiB a response may have is read, with no length stated.
#[test]
fn a_response_of_the_whole_cap_is_read() {
    within("a_response_of_the_whole_cap_is_read", 30, MB, Vec::new, |_| {
        assert_eq!(wait(net::fetch_bytes(&format!("{}/most", serve()))).unwrap().len(), 10 << 20);
    });
}

/// SR2078: a server that sends more than the length it states, and one that states more than there is.
#[test]
fn a_length_that_lies_is_held() {
    within("a_length_that_lies_is_held", 30, MB, Vec::new, |_| {
        let at = serve();
        assert_eq!(wait(net::fetch_bytes(&format!("{at}/short"))).unwrap().len(), 100);
        assert!(wait(net::fetch_bytes(&format!("{at}/huge"))).is_err());
    });
}

/// SR2078, `network_document`: a page's service worker answers a navigation with a redirect that no worker takes, and the network is
/// asked for the rest.
#[test]
fn a_page_a_worker_sends_on_that_never_ends_is_refused_at_the_cap() {
    within("a_page_a_worker_sends_on_that_never_ends_is_refused_at_the_cap", 60, MB, Vec::new, |_| {
        aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "sizes_net");
        let at = serve();
        let mut e = aether::AetherEngine::new();
        let register = "<script>var out = null; navigator.serviceWorker.register('/app/sw.js', { scope: '/app/' }).then(\
            function () { out = 'ok'; }, function (x) { out = 'err:' + x; });</script>";
        e.load_html_styled(&format!("{at}/page"), register, &[], true);
        let js = e.js_engine.as_mut().unwrap();
        while js.eval_string("out").unwrap() == "null" {
            js.tick();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(js.eval_string("out").unwrap(), "ok");
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let said = rt.block_on(net::fetch_document_final(&format!("{at}/app/go"))).unwrap_err().to_string();
        assert_eq!(said, "Response body exceeds size limit");
    });
}

mod loopback; // SR1885: no request leaves this computer
