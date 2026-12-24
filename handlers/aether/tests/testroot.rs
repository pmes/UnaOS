//! AETHERTESTROOTS (LEDGER SR696): an integration binary re-rooted by `aether::storage::init_root` keeps every
//! file Aether writes under its process root — the storage buckets, the HTTP cache, the font index
//! (`fonts::db_cache_dir`, registered by `init_root` before the first engine) and the bookmarks file
//! (`chrome::host::bookmarks_path`) — and none under the platform data directory.
//!
//! CHARTER: Aether — the engine half's integration test of the one storage root (`storage`, `fonts`, `chrome::host`).

use aether::AetherEngine;

#[test]
fn every_path_sits_under_the_process_root() {
    let root = aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "testroot");
    let mut engine = AetherEngine::new();
    engine.load_html_styled("https://testroot.kat/", "<p style=\"font-family: sans-serif\">root</p>", &[], true);

    let platform = aether::storage::platform_data_dir();
    assert_eq!(aether::storage::root_dir(), root);
    assert_eq!(aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "other"), root, "one root per process");
    let fonts = aether::fonts::db_cache_dir();
    let bookmarks = aether::chrome::host::bookmarks_path().expect("a bookmarks path");
    let http = aether::storage::http_cache_dir();
    for p in [&fonts, &bookmarks, &http] {
        assert!(p.starts_with(&root), "{p:?} under {root:?}");
        assert!(!p.starts_with(&platform), "{p:?} never under the platform data directory");
    }
    let db = text_host::db::db();
    if !db.faces.is_empty() && db.discover_cache() == "miss" {
        assert!(fonts.join(text_host::db_cache::index_file(&db.config.dirs)).is_file(), "the font index was written under the root"); // the index is named after the font directory list since SR767 (AETHERFONTDBCACHEKEYED); pin updated by the seat after the full-suite audit of 2026-12-01
    }
}

/// AETHER-LOOPBACK-GUARD (LEDGER SR1885): every test binary of aether has the guard, no product code arms one, and what it lets
/// through is this computer.
#[test]
fn every_binary_is_guarded() {
    use std::path::{Path, PathBuf};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |f: &Path| std::fs::read_to_string(f).unwrap_or_default();
    for f in std::fs::read_dir(dir.join("tests")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "rs")).chain([dir.join("src/lib.rs")]) {
        assert!(read(&f).lines().any(|l| l.starts_with("mod loopback;") || l.contains("#[cfg(test)] #[path = \"../tests/loopback/mod.rs\"] mod loopback;")), "{f:?} has no `mod loopback;`");
    }
    fn sources(at: PathBuf, out: &mut Vec<PathBuf>) {
        for f in std::fs::read_dir(at).into_iter().flatten().flatten().map(|f| f.path()) {
            if f.is_dir() {
                if !f.ends_with("tests") && !f.ends_with("target") {
                    sources(f, out);
                }
            } else if f.extension().is_some_and(|e| e == "rs") {
                out.push(f);
            }
        }
    }
    let mut all = Vec::new();
    ["libs", "handlers", "vessels", "tools"].iter().for_each(|d| sources(dir.join("../..").join(d), &mut all));
    let arms: Vec<_> = all.iter().filter(|f| { let t = read(f); t.contains("set_guard") && (t.contains("dial::") || f.ends_with("dial.rs")) }).collect();
    assert!(arms.len() == 1 && arms[0].ends_with("gneiss_pal/src/api/dial.rs"), "only a test may arm a guard: {arms:?}");
    let near = |u: &str, at: &[&str]| loopback::near(&gneiss_pal::api::http::Url::parse(u).unwrap(), &at.iter().map(|a| a.parse().unwrap()).collect::<Vec<_>>());
    for (url, at, is) in [
        ("http://127.0.0.1:81/", &[][..], true),
        ("https://localhost/", &[], true),
        ("http://a.localhost:9/x", &[], true),
        ("http://[::1]/", &[], true),
        ("https://cdn.example.org/x", &[], false),
        ("http://localhost.example/", &[], false),
        ("http://192.168.0.1/", &[], false),
        ("http://page.test/", &["127.0.0.1:80"], true),
        ("http://page.test/", &["127.0.0.1:80", "8.8.8.8:80"], false),
        ("http://127.0.0.1/", &["8.8.8.8:80"], false),
    ] {
        assert_eq!(near(url, at), is, "{url} {at:?}");
    }
}

/// An armed guard stays, whatever the code under test does; and it panics with the address on the thread that asks.
#[test]
fn an_armed_guard_stays() {
    use gneiss_pal::api::{dial, http::Url};
    assert!(!dial::set_guard(|_, _| ()), "it was armed before the first test, and a second one is refused");
    let url = Url::parse("https://cdn.example.org/x.css").unwrap();
    let asked = std::panic::catch_unwind(|| loopback::judge(&url, &[]));
    let said = *asked.expect_err("it panics").downcast::<String>().unwrap();
    assert!(said.contains("https://cdn.example.org/x.css"), "{said}");
    // Through the client itself: the guard that is set is still the one that panics. If it did not, the connection would go to
    // the listener here and never to the second address (TEST-NET-1, nobody's).
    let here = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std::thread::spawn({ let l = here.try_clone().unwrap(); move || drop(l.accept()) });
    let at = vec![("outside.test".to_string(), here.local_addr().unwrap()), ("outside.test".to_string(), "192.0.2.1:80".parse().unwrap())];
    let client = gneiss_pal::api::http::blocking::ClientBuilder::new().resolve(at).build().unwrap();
    let sent = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loopback::unrecorded(|| client.get("http://outside.test/").send().is_ok())));
    assert!(sent.is_err(), "a request to another machine panics after the attempt to disarm");
}

mod loopback; // SR1885: no request leaves this computer
