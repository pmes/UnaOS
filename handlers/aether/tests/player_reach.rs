// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-PLAYER-REACH (LEDGER SR2017): what a page can make the player open. The player is asked by a text it takes for the name of
//! a file, so what is asked is counted here: from a page of the web, whatever its own address is, nothing but what Aether fetched for
//! it (Chromium 158: evidence/wave36-seat/aetherwin/w8.txt).

use aether::AetherEngine;

mod loopback; // SR1885: no request leaves this computer

/// Pages with a path of their own, without one, and of nobody.
const PAGES: [&str; 8] =
    ["http://127.0.0.1:1/p", "data:text/html,x", "about:blank", "about:srcdoc", "blob:http://127.0.0.1:1/1", "javascript:void 0", "nosuch:x", ""];

const ADDRESSES: [&str; 17] = [
    "/F", "//127.0.0.1:1/F", "///127.0.0.1:1/F", "F", "a/b", "./F", "../F", "mediasource:/F", "mediasource:file:///F", "MediaSource:/F", " \\x01mediasource:/F", "file:///F", "\\x01fi\\tle:///F",
    "\\x01file://[x/F", "nosuch:/F", "data:audio/wav;base64,UklGRg==", "blob:http://127.0.0.1:1/2",
];

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap()
}

/// Loads `html` at `page`, lets it run, and gives all the player is asked to open.
fn asked(e: &mut AetherEngine, page: &str, html: &str, script: &str) -> Vec<String> {
    e.load_html(page, html, true);
    if !script.is_empty() {
        eval(e, &format!("{script}; ''"));
    }
    let mut out = Vec::new();
    for _ in 0..3 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        out.extend(e.take_media_requests().iter().map(|m| format!("{m:?}")));
    }
    out.retain(|m| m.starts_with("PlayMedia") || m.starts_with("MediaPoster"));
    out
}

#[test]
fn a_page_of_the_web_asks_the_player_for_no_file() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("player_reach");
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "player_reach");
    aether::media::set_cache_dir(&dir);
    let cache = format!("url: \"file://{}/", dir.display());
    let mut e = AetherEngine::new();
    let mut open = Vec::new();
    for page in PAGES {
        let list = ADDRESSES.map(|a| format!("'{a}'")).join(", ");
        let script = format!("for (const a of [{list}]) for (const t of ['video', 'audio']) {{
            var m = document.createElement(t); m.src = a; document.body.append(m); m.play().catch(() => 0);
            var n = document.createElement(t), s = document.createElement('source'); s.src = a; n.append(s); document.body.append(n); n.play().catch(() => 0);
            var l = document.createElement(t); l.muted = l.autoplay = true; document.body.append(l); l.src = a; l.load() }}");
        open.extend(asked(&mut e, page, "<!doctype html><body>", &script).into_iter().filter(|m| !m.contains(&cache)).map(|m| format!("{page:?}: {m}")));
        // In the markup, as a page of any kind has it.
        let html: String = ADDRESSES.iter().map(|a| a.replace("\\x01", "\u{1}").replace("\\t", "\t")).map(|a| format!("<video autoplay muted src=\"{a}\"></video><audio controls src=\"{a}\"></audio><video><source src=\"{a}\"></video>")).collect();
        open.extend(asked(&mut e, page, &format!("<!doctype html><body>{html}"), "").into_iter().filter(|m| !m.contains(&cache)).map(|m| format!("{page:?} markup: {m}")));
    }
    assert!(open.is_empty(), "{} asked:\n{}", open.len(), open.join("\n"));
}

#[test]
fn what_is_refused_is_an_error_and_says_nothing_of_the_file() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "player_reach");
    let mut e = AetherEngine::new();
    for (page, a) in [("data:text/html,x", "/etc/passwd"), ("data:text/html,x", "/none"), ("http://127.0.0.1:1/p", "mediasource:/etc/passwd"), ("http://127.0.0.1:1/p", "mediasource:/none"), ("http://127.0.0.1:1/p", "file:///etc/passwd")] {
        asked(&mut e, page, "<!doctype html><body>", &format!("var on = [], v = document.createElement('video'); for (const k of ['loadstart', 'error', 'loadedmetadata', 'stalled']) v['on' + k] = () => on.push(k); v.src = '{a}'; document.body.append(v); var p = ''; v.play().then(() => p = 'played', x => p = x.name)"));
        assert_eq!(eval(&mut e, "[on, v.error && v.error.code, v.error && v.error.message, v.networkState, v.readyState, v.videoWidth, p].join('|')"), "loadstart,error|4|MEDIA_ELEMENT_ERROR: Format error|3|0|0|NotSupportedError", "{page} {a}");
    }
}

/// What stays: a page that is a file has the film beside it, and a page that names none that works still gets the next `<source>`.
#[test]
fn a_page_that_is_a_file_has_its_films() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("player_reach");
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "player_reach");
    aether::media::set_cache_dir(&dir);
    let mut e = AetherEngine::new();
    let got = asked(&mut e, "file:///home/u/page.html", "<!doctype html><video src=film.webm></video><video><source src='mediasource:/x'><source src='nosuch:x'><source src='other.webm'></video><video src='mediasource:/x'></video>", "");
    assert_eq!(got, ["MediaPoster { url: \"file:///home/u/film.webm\" }", "MediaPoster { url: \"file:///home/u/other.webm\" }"]);
}

/// What an address is that has nothing to be resolved against: none, for every reader (pictures, fonts, films, links, a PDF's links).
#[test]
fn an_address_without_a_base_is_none() {
    use aether::images::resolve;
    for base in ["data:text/html,x", "about:blank", "about:srcdoc", "blob:http://a.test/1", "javascript:void 0", "nosuch:x", "x", ""] {
        for a in ["/F", "//F", "a/b", "../F", "?q", "", "\u{1}/F", "http://[x/F", "file://[x/F"] {
            assert_eq!(resolve(base, a), "", "{base:?} {a:?}");
        }
        // One that is whole needs no base.
        for a in ["http://b.test/x", "https://b.test/x", "data:,x", "file:///F", "mailto:x"] {
            assert_eq!(resolve(base, a), a, "{base:?} {a:?}");
        }
    }
    assert_eq!(resolve("http://a.test/d/p", "http://[x/F"), "");
    assert_eq!(resolve("http://a.test/d/p", "../F"), "http://a.test/F");
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "player_reach");
    let mut e = AetherEngine::new();
    asked(&mut e, "data:text/html,x", "<!doctype html><body>", "var v = document.createElement('video'); v.src = '/F'; document.body.append(v)");
    assert_eq!(eval(&mut e, "v.currentSrc"), "");
}
