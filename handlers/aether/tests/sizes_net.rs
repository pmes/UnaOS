// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SIZEREAD (LEDGER SR2075): a server that says no length, or never stops, against the 10 MiB a response may have. Loopback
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

/// A server that states no length anywhere. `/page` and `/sheet` are pages naming `/endless`; `/small` is 1 MiB, `/long` 256 MiB;
/// `/endless` goes on until the reader leaves.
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
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").as_bytes());
                let many = match path.as_str() {
                    "/page" => return drop(c.write_all(b"<script src='/endless'></script>")),
                    "/sheet" => return drop(c.write_all(b"<link rel=stylesheet href='/endless'>")),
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
#[ignore = "SR2075 open: a response is read whole and then compared with its cap"]
fn a_long_response_is_refused_at_the_cap() {
    within("a_long_response_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_bytes(&format!("{}/long", serve()))).is_err());
    });
}

#[test]
#[ignore = "SR2075 open: a response that never ends is read without end (fetch_bytes, the road of a font)"]
fn a_response_that_never_ends_is_refused_at_the_cap() {
    within("a_response_that_never_ends_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_bytes(&format!("{}/endless", serve()))).is_err());
    });
}

#[test]
#[ignore = "SR2075 open: the answer to a form that never ends is read without end"]
fn an_answer_to_a_form_that_never_ends_is_refused_at_the_cap() {
    within("an_answer_to_a_form_that_never_ends_is_refused_at_the_cap", 30, MB, Vec::new, |_| {
        let ty = "application/x-www-form-urlencoded";
        assert!(wait(net::post_document_from(&format!("{}/endless", serve()), ty, "a=1", &Initiator::person())).is_err());
    });
}

#[test]
#[ignore = "SR2075 open: a page's script that never ends is read without end"]
fn a_page_whose_script_never_ends_is_opened() {
    within("a_page_whose_script_never_ends_is_opened", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_page(&format!("{}/page", serve()))).is_ok());
    });
}

#[test]
#[ignore = "SR2075 open: a page's sheet that never ends is read without end"]
fn a_page_whose_sheet_never_ends_is_opened() {
    within("a_page_whose_sheet_never_ends_is_opened", 30, MB, Vec::new, |_| {
        assert!(wait(net::fetch_page(&format!("{}/sheet", serve()))).is_ok());
    });
}
