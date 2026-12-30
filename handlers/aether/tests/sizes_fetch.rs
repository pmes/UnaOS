// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SIZECURE (LEDGER SR2079): a page's own `fetch()` of an answer that never ends and that the page does not read. Loopback only.
//! The runner is demux_core's `sizes_kit`: a child process under a memory ceiling and a clock.

#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use sizes_kit::within;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A server whose every answer goes on until the reader leaves, but `/small`, which is 1 MiB.
fn serve() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let small = b[..n].starts_with(b"GET /small");
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
                let mut sent = 0;
                while !(small && sent == 16) && c.write_all(&[b' '; 65536]).is_ok() {
                    sent += 1;
                }
            });
        }
    });
    at
}

/// A page that asks for `path`, does not read the answer, and lives for `secs`.
fn unread(path: &str, secs: u64) {
    let at = serve();
    let mut e = aether::AetherEngine::new();
    e.load_html_styled(&format!("{at}/page"), &format!("<script>var r = null; fetch('{path}').then(function (x) {{ r = x; }});</script>"), &[], true);
    let js = e.js_engine.as_mut().unwrap();
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        js.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(js.eval_string("r !== null && r.status").unwrap(), "200");
}

/// The control: the same page and ceiling, an answer that ends.
#[test]
fn a_small_answer_a_page_does_not_read_is_held() {
    within("a_small_answer_a_page_does_not_read_is_held", 30, 192, Vec::new, |_| unread("/small", 3));
}

#[test]
#[ignore = "SR2079 open: what a page's fetch() has not read is queued without a bound"]
fn an_answer_a_page_does_not_read_waits() {
    within("an_answer_a_page_does_not_read_waits", 40, 192, Vec::new, |_| unread("/endless", 20));
}

mod loopback; // SR1885: no request leaves this computer
