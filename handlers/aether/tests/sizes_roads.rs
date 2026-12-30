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

/// Runs `road` over an endless answer; what was taken of it stays by the `cap` MiB of that road (and what lies in the sockets).
fn stops(test: &str, cap: usize, road: impl FnOnce(String)) {
    within(test, 45, MB, Vec::new, |_| {
        road(serve());
        let sent = SENT.load(std::sync::atomic::Ordering::Relaxed) >> 20;
        assert!(sent <= cap + 16, "{sent} MiB were taken where {cap} may be");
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
                let bare = path.split('?').next().unwrap();
                if bare == "/big.png" {
                    let mut png = pixel_core::png::encode::encode_rgba(1024, 1024, &[200; 4 << 20]).unwrap();
                    png.resize(6 << 20, 0); // what stands behind the end is not read
                    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", png.len()).as_bytes());
                    let _ = c.write_all(&png);
                    return;
                }
                let head = match bare {
                    "/film" => "206 Partial Content\r\nContent-Range: bytes 0-1048575/1048576\r\n",
                    "/turn" => "302 Found\r\nLocation: /s/x.png\r\n",
                    _ => "200 OK\r\n",
                };
                let _ = c.write_all(format!("HTTP/1.1 {head}Content-Type: {kind}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").as_bytes());
                let whole: &[u8] = match bare {
                    "/s/x.css" => b"p { color: red }",
                    "/s/x.js" => b"var ran = 1;",
                    "/s/x.png" => include_bytes!("data/clean/dot.png"),
                    "/long.vtt" => {
                        let _ = c.write_all(b"WEBVTT\n\n");
                        return (0..176).for_each(|_| _ = c.write_all(&[b' '; 65536])); // 11 MiB
                    }
                    "/film" | "/turn" | "/x.css" | "/x.js" | "/x.png" => {
                        // What a reader that keeps the beginning would show.
                        let _ = c.write_all(if bare == "/x.css" { b"body { color: rgb(1, 2, 3) }" } else { b"var ran = 1;" });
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
    e.load_html(&format!("{at}/p"), &format!("<!doctype html><body><script>var out = ''; var ask = (t, k, u, c) => {{ var e = document.createElement(t); if (c) e.setAttribute('crossorigin', c); e.onload = () => out = 'load'; e.onerror = () => out = 'error'; if (t == 'link') e.rel = 'stylesheet'; e[k] = u; document.body.append(e); }}; {script}</script>"), true);
    let end = Instant::now() + Duration::from_secs(40);
    while Instant::now() < end {
        e.tick();
        e.render_frame();
        for m in e.take_media_requests() {
            if let bandy::SMessage::MediaError { .. } = m {
                e.on_media_message(&m); // it goes over the bus and comes back
            }
        }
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
        for asked in ["ask('link', 'href', '/s/x.css')", "ask('script', 'src', '/s/x.js')", "ask('img', 'src', '/s/x.png')", "ask('img', 'src', '/s/x.png', 'anonymous')"] {
            assert_eq!(page(&at, asked), "load", "{asked}");
        }
    });
}

#[test]
fn a_lazy_picture_that_never_ends_is_refused() {
    stops("a_lazy_picture_that_never_ends_is_refused", 64, |at| assert!(!lazy(&at, None, "/x.png")));
}

/// The road of SR2022, which came to trunk after SR2078's cure: it counts, but to a film's gigabyte, and in memory.
#[test]
fn a_picture_asked_for_with_cors_that_never_ends_is_refused() {
    stops("a_picture_asked_for_with_cors_that_never_ends_is_refused", 64, |at| assert!(!lazy(&at, Some("anonymous"), "/x.png")));
}

#[test]
fn a_sheet_a_script_adds_that_never_ends_is_refused() {
    stops("a_sheet_a_script_adds_that_never_ends_is_refused", 4, |at| assert_eq!(page(&at, "ask('link', 'href', '/x.css')"), "error"));
}

#[test]
fn a_script_a_script_adds_that_never_ends_is_refused() {
    stops("a_script_a_script_adds_that_never_ends_is_refused", 4, |at| assert_eq!(page(&at, "ask('script', 'src', '/x.js')"), "error"));
}

#[test]
fn a_workers_script_that_never_ends_is_refused() {
    stops("a_workers_script_that_never_ends_is_refused", 4, |at| {
        assert_eq!(page(&at, "try { var w = new Worker('/x.js'); w.onerror = () => out = 'error' } catch (x) { out = 'error' }"), "error");
    });
}

/// What a page is told of a picture that is refused: `error`, on both roads, as Chromium tells it of a load that failed; it is not shown, and has no size.
#[test]
fn a_refused_picture_is_an_error_to_the_page() {
    stops("a_refused_picture_is_an_error_to_the_page", 64, |at| assert_eq!(page(&at, "ask('img', 'src', '/x.png')"), "error"));
}

#[test]
fn a_picture_refused_with_cors_is_an_error_to_the_page() {
    stops("a_picture_refused_with_cors_is_an_error_to_the_page", 64, |at| assert_eq!(page(&at, "ask('img', 'src', '/x.png', 'anonymous')"), "error"));
}

/// Nothing of a refused answer is used: no rule of the sheet, no statement of the script, no size of the picture.
#[test]
fn the_beginning_of_a_refused_answer_is_not_used() {
    let all = "var n = 3, no = () => { if (!--n) out = [typeof ran, getComputedStyle(document.body).color == 'rgb(1, 2, 3)', i.naturalWidth, i.complete].join(' ') }; var i = document.createElement('img'), l = document.createElement('link'), s = document.createElement('script'); \
        for (const e of [i, l, s]) { e.onerror = no; e.onload = () => out = 'loaded ' + e.tagName; } l.rel = 'stylesheet'; l.href = '/x.css'; i.src = '/x.png'; s.src = '/x.js'; document.body.append(i, l, s)";
    stops("the_beginning_of_a_refused_answer_is_not_used", 78, |at| assert_eq!(page(&at, all), "undefined false 0 true"));
}

/// A film's subtitles are read whole into memory once they are here: no more of them than of a sheet.
#[test]
fn a_text_track_past_its_room_is_an_error() {
    within("a_text_track_past_its_room_is_an_error", 45, MB, Vec::new, |_| {
        aether::media::set_cache_dir(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sizes_roads_text_{}", std::process::id())));
        let ask = "var v = document.createElement('video'), t = document.createElement('track'); t.onload = () => out = 'load'; t.onerror = () => out = 'error'; t.src = '/long.vtt'; t.default = true; v.append(t); document.body.append(v); t.track.mode = 'showing'";
        assert_eq!(page(&serve(), ask), "error");
    });
}

/// The film's element has its `error` too, on both roads; and a text track that never ends.
#[test]
fn a_refused_film_is_an_error_to_the_page() {
    stops("a_refused_film_is_an_error_to_the_page", 1, |at| {
        aether::media::set_cache_dir(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sizes_roads_film_{}", std::process::id())));
        assert_eq!(page(&at, "ask('video', 'src', '/film')"), "error");
        assert_eq!(page(&at, "ask('video', 'src', '/film?2', 'anonymous')"), "error");
    });
}

/// SR2117: the pictures of one page are held together to nothing. Fifty lazy ones, each a file of 6 MiB and 1,024 by 1,024 decoded.
#[test]
#[ignore = "red: LEDGER SR2117"]
fn the_pictures_of_a_page_are_held_together() {
    within("the_pictures_of_a_page_are_held_together", 120, 4096, Vec::new, |_| {
        let at = serve();
        aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "sizes_roads");
        let mut e = AetherEngine::new();
        e.load_html(&format!("{at}/p"), "<!doctype html><p>x</p>", true);
        let held = |k: &str| std::fs::read_to_string("/proc/self/status").unwrap().lines().find_map(|l| l.strip_prefix(k)?.trim().trim_end_matches(" kB").parse::<usize>().ok()).unwrap() >> 10;
        let before = held("VmRSS:");
        (0..50).for_each(|k| aether::images::request_lazy(&format!("{at}/big.png?{k}")));
        let (mut n, end) = (0, Instant::now() + Duration::from_secs(100));
        while n < 50 && Instant::now() < end {
            n += aether::images::take_lazy_loaded();
            std::thread::sleep(Duration::from_millis(2));
        }
        let (most, after) = (held("VmHWM:") - before, held("VmRSS:") - before);
        assert!(n == 50 && most <= 64, "{n} pictures, 300 MiB of files, 200 decoded: {most} MiB at the most, {after} after");
    });
}

/// A film is asked for a mebibyte at a time; the part that comes is read whole, whatever was asked.
#[test]
fn a_films_part_that_never_ends_is_refused() {
    stops("a_films_part_that_never_ends_is_refused", 1, |at| {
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

mod loopback; // SR1885: no request leaves this computer
