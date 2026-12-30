// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SIZEREAD-2 (LEDGER SR2106): the roads on which Aether reads a response outside `net::body_within` (sizes_net.rs has those), each against a
//! server that never stops. Loopback only. The runner is demux_core's `sizes_kit`: a child process under a memory ceiling and a clock.

#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use aether::AetherEngine;
use sizes_kit::within;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// The memory the child may hold: what a script, a sheet, a font or a picture may be, 10 MiB, many times over.
const MB: usize = 192;

/// What the server was made to send of its endless answers. `read_to_end` makes an ordinary error of a full heap, so a road can end well and
/// have filled the memory first: the ceiling alone does not tell.
static SENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Runs `road` over an endless answer; what was taken of it stays by the 10 MiB such a response may be (and what lies in the sockets).
fn stops(test: &str, road: impl FnOnce(String)) {
    within(test, 45, MB, Vec::new, |_| {
        road(serve());
        let sent = SENT.load(std::sync::atomic::Ordering::Relaxed) >> 20;
        assert!(sent <= 32, "{sent} MiB were taken");
    });
}

/// `/x.css`, `/x.js`, `/x.png` and `/film` are endless and state no length; the same with `/s/` before it is small and whole. `/turn` sends on to
/// `/s/x.png` and never ends its own body. Everything may be read by anyone.
fn serve() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0u8; 16384];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
                let kind = [(".css", "text/css"), (".js", "text/javascript"), (".png", "image/png")].iter().find(|k| path.ends_with(k.0)).map_or("text/html", |k| k.1);
                let head = match path.as_str() {
                    "/film" => "206 Partial Content\r\nContent-Range: bytes 0-1048575/1048576\r\n",
                    "/turn" => "302 Found\r\nLocation: /s/x.png\r\n",
                    _ => "200 OK\r\n",
                };
                let _ = c.write_all(format!("HTTP/1.1 {head}Content-Type: {kind}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").as_bytes());
                let whole: &[u8] = match path.as_str() {
                    "/s/x.css" => b"p { color: red }",
                    "/s/x.js" => b"var ran = 1;",
                    "/s/x.png" => include_bytes!("data/clean/dot.png"),
                    "/film" | "/turn" | "/x.css" | "/x.js" | "/x.png" => {
                        while c.write_all(&[b' '; 65536]).is_ok() {
                            SENT.fetch_add(65536, std::sync::atomic::Ordering::Relaxed);
                        }
                        return;
                    }
                    _ => b"<!doctype html><p>x</p>",
                };
                let _ = c.write_all(whole);
            });
        }
    });
    at
}

/// A page at `at` whose script asks for something and says `out` once it has it or not; what it said.
fn page(at: &str, script: &str) -> String {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "sizes_roads");
    let mut e = AetherEngine::new();
    e.load_html(&format!("{at}/p"), &format!("<!doctype html><body><script>var out = ''; var ask = (t, k, u) => {{ var e = document.createElement(t); e.onload = () => out = 'load'; e.onerror = () => out = 'error'; if (t == 'link') e.rel = 'stylesheet'; e[k] = u; document.body.append(e); }}; {script}</script>"), true);
    let end = Instant::now() + Duration::from_secs(40);
    while Instant::now() < end {
        e.tick();
        e.render_frame();
        let said = e.js_engine.as_mut().unwrap().eval_string("out").unwrap();
        if !said.is_empty() {
            return said;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    "nothing".into()
}

/// The picture at `url` by the road of a lazy one: how many settled.
fn lazy(at: &str, crossorigin: Option<&str>, path: &str) -> bool {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "sizes_roads");
    let mut e = AetherEngine::new();
    e.load_html(&format!("{at}/p"), "<!doctype html><p>x</p>", true);
    let url = aether::images::kept_as(&format!("{at}{path}"), crossorigin);
    aether::images::request_lazy(&url);
    let end = Instant::now() + Duration::from_secs(40);
    while Instant::now() < end {
        if aether::images::take_lazy_loaded() > 0 {
            return aether::images::get(&url).is_some();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the picture never settled");
}

/// The controls: the same roads with small answers.
#[test]
fn small_answers_are_read_on_every_road() {
    within("small_answers_are_read_on_every_road", 60, MB, Vec::new, |_| {
        let at = serve();
        assert!(lazy(&at, None, "/s/x.png") && lazy(&at, Some("anonymous"), "/s/x.png"));
        assert_eq!(page(&at, "ask('link', 'href', '/s/x.css')"), "load");
        assert_eq!(page(&at, "ask('script', 'src', '/s/x.js')"), "load");
    });
}

#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_lazy_picture_that_never_ends_is_refused() {
    stops("a_lazy_picture_that_never_ends_is_refused", |at| assert!(!lazy(&at, None, "/x.png")));
}

/// The road of SR2022, which came to trunk after SR2078's cure: it counts, but to a film's gigabyte, and in memory.
#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_picture_asked_for_with_cors_that_never_ends_is_refused() {
    stops("a_picture_asked_for_with_cors_that_never_ends_is_refused", |at| assert!(!lazy(&at, Some("anonymous"), "/x.png")));
}

#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_sheet_a_script_adds_that_never_ends_is_refused() {
    stops("a_sheet_a_script_adds_that_never_ends_is_refused", |at| assert_eq!(page(&at, "ask('link', 'href', '/x.css')"), "error"));
}

#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_script_a_script_adds_that_never_ends_is_refused() {
    stops("a_script_a_script_adds_that_never_ends_is_refused", |at| assert_eq!(page(&at, "ask('script', 'src', '/x.js')"), "error"));
}

#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_workers_script_that_never_ends_is_refused() {
    stops("a_workers_script_that_never_ends_is_refused", |at| {
        assert_eq!(page(&at, "try { var w = new Worker('/x.js'); w.onerror = () => out = 'error' } catch (x) { out = 'error' }"), "error");
    });
}

/// A film is asked for a mebibyte at a time; the part that comes is read whole, whatever was asked.
#[test]
#[ignore = "red: LEDGER SR2106"]
fn a_films_part_that_never_ends_is_refused() {
    stops("a_films_part_that_never_ends_is_refused", |at| {
        let to = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sizes_roads_{}", std::process::id()));
        assert!(aether::media::fetch_to_cache(&format!("{at}/film"), &to, 1 << 20, aether::security::RequestContext::none()).is_err());
    });
}

/// Held: a redirect whose own body never ends is followed, and its body is let go.
#[test]
fn a_redirect_whose_body_never_ends_is_followed() {
    within("a_redirect_whose_body_never_ends_is_followed", 20, MB, Vec::new, |_| {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        assert!(!rt.block_on(aether::net::fetch_bytes(&format!("{}/turn", serve()))).unwrap().is_empty());
    });
}
