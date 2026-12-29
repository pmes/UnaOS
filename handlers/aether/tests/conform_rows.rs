// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CONFORM-ROWS (LEDGER SR2040): what documents of different origins may do to each other, row by row from the HTML
//! Standard's own lists, answered here as Chromium 158 answered.
//!
//! The rows are pages, in `docs/dev/evidence/wave36-seat/wallconf/rows/*.txt`; `conform.py` beside them showed the very same pages
//! to Chromium and kept what each said (`*.chromium.txt`). Here Aether shows them, and every line has to be the same. Where it is
//! not, the line stands below with Aether's own answer and why that gives a page no more than Chromium's does; a line where Aether
//! gives more is a finding: it has a row in the ledger and a test of its own that is ignored until it is cured.

use aether::{api::events::Event, frames, AetherEngine};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

macro_rules! rows {
    ($name:literal) => {
        ($name, include_str!(concat!("../../../docs/dev/evidence/wave36-seat/wallconf/rows/", $name, ".txt")), include_str!(concat!("../../../docs/dev/evidence/wave36-seat/wallconf/rows/", $name, ".chromium.txt")))
    };
}
type Rows = (&'static str, &'static str, &'static str);

const LIB: &str = include_str!("../../../docs/dev/evidence/wave36-seat/wallconf/rows/lib.js");

/// The pages of one row file, as `conform.py` reads it.
#[derive(Default)]
struct Pages {
    pages: HashMap<String, (Vec<(String, String)>, String)>,
    steps: Vec<String>,
    top: String,
    hosts: Vec<(&'static str, String)>,
}

fn parse(text: &str) -> Pages {
    let mut p = Pages::default();
    let mut cur = String::new();
    for l in text.trim_end_matches('\n').split('\n') {
        if let Some(h) = l.strip_prefix("#@ ") {
            let mut parts = h.split(" | ");
            cur = parts.next().unwrap().trim().to_string();
            let headers = parts.map(|h| h.split_once(": ").map(|(k, v)| (k.to_string(), v.to_string())).unwrap()).collect();
            p.pages.insert(cur.clone(), (headers, String::new()));
            if p.top.is_empty() {
                p.top = cur.clone();
            }
        } else if let Some(s) = l.strip_prefix("#! ") {
            p.steps.push(s.to_string());
        } else if !l.starts_with("##") && !l.starts_with("#* ") && !cur.is_empty() {
            let body = &mut p.pages.get_mut(&cur).unwrap().1;
            body.push_str(l);
            body.push('\n');
        }
    }
    p
}

/// `#* NAME: a ;; b`: the file once for each value.
fn variants(text: &str) -> Vec<(String, String)> {
    let mut v = vec![(String::new(), text.to_string())];
    for l in text.lines().filter_map(|l| l.strip_prefix("#* ")) {
        let (name, values) = l.split_once(": ").unwrap();
        v = v.iter().flat_map(|(n, t)| values.split(" ;; ").map(move |x| (format!("{n}{} | ", x.trim()), t.replace(&format!("{{{name}}}"), x.trim())))).collect();
    }
    v
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Pages {
    fn expand(&self, text: &str) -> String {
        let mut s = text.replace("{LIB}", &format!("<script>{LIB}</script>")).replace("{ROWS}", concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/dev/evidence/wave36-seat/wallconf/rows"));
        for kind in ["attr", "data"] {
            while let Some(at) = s.find(&format!("{{{kind}:/")) {
                let end = at + s[at..].find('}').unwrap();
                let body = self.expand(&self.pages[&s[at + 6..end]].1);
                let body = if kind == "attr" { body.replace('&', "&amp;").replace('"', "&quot;") } else { format!("data:text/html,{}", encode(&body)) };
                s.replace_range(at..=end, &body);
            }
        }
        self.hosts.iter().fold(s, |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
    }

    fn answer(&self, path: &str) -> Option<(Vec<(String, String)>, String)> {
        let (headers, body) = self.pages.get(path.split('?').next().unwrap())?;
        Some((headers.iter().map(|(k, v)| (k.clone(), self.expand(v))).collect(), self.expand(body)))
    }

    fn origin(&self, name: &str) -> &str {
        &self.hosts.iter().find(|h| h.0 == name).unwrap().1
    }
}

/// Three sites on one port, and one of them on another port too.
fn listen() -> (Vec<TcpListener>, Vec<(&'static str, String)>) {
    for _ in 0..50 {
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = a.local_addr().unwrap().port();
        let (Ok(b), Ok(c)) = (TcpListener::bind(("127.0.0.2", port)), TcpListener::bind(("127.0.0.3", port))) else { continue };
        let s = TcpListener::bind("127.0.0.1:0").unwrap();
        let other = s.local_addr().unwrap().port();
        let hosts = [("A", "127.0.0.1", port), ("B", "127.0.0.2", port), ("C", "127.0.0.3", port), ("S", "127.0.0.1", other), ("D1", "one.site.localhost", port), ("D2", "two.site.localhost", port)];
        return (vec![a, b, c, s], hosts.into_iter().map(|(k, h, p)| (k, format!("http://{h}:{p}"))).collect());
    }
    panic!("no port is free on three addresses");
}

fn serve(p: &Arc<Pages>, listeners: Vec<TcpListener>) {
    for l in listeners {
        let p = p.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut b = [0u8; 16384];
                let n = s.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
                let (headers, body) = p.answer(&path).unwrap_or_else(|| (vec![("Status".into(), "404".into())], String::new()));
                let status = headers.iter().find(|h| h.0 == "Status").map_or("200", |h| &h.1);
                let headers: String = headers.iter().filter(|h| h.0 != "Status").map(|(k, v)| format!("{k}: {v}\r\n")).collect();
                let kind = match path.rsplit('.').next() {
                    Some("js") => "text/javascript",
                    Some("svg") => "image/svg+xml",
                    _ => "text/html",
                };
                let _ = write!(s, "HTTP/1.1 {status} x\r\n{headers}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
    }
}

fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(90);
    let mut still = 0;
    while still < 3 {
        assert!(Instant::now() < end, "never quiet");
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 5000);
        let moved = e.tick();
        e.render_frame();
        still = if moved || frames::busy() { 0 } else { still + 1 };
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

/// Runs the pages until `there` answers true, a minute at most: it is an event that is waited for, and what it was is said.
fn wait(e: &mut AetherEngine, what: &str, mut there: impl FnMut(&mut AetherEngine) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !there(e) {
        assert!(Instant::now() < end, "waited a minute for {what}; the pages had said:\n{}", eval(e, "typeof out == 'object' ? out.join('\\n') : ''"));
        quiet(e);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the pages say, sorted, as Chromium's file has it. A line whose name is in `owed` is waited for: how long an engine takes
/// to answer is the machine's affair, that it answers is what is asked.
fn show(name: &str, text: &str, owed: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let keep = std::env::var_os("CONFORM_KEEP");
    for (variant, text) in variants(text) {
        if keep.is_some() {
            eprintln!("[conform] {name} {variant}");
        }
        // A storage of its own for each, as Chromium had a profile of its own.
        aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "conform-rows");
        let (listeners, hosts) = listen();
        let mut p = parse(&text);
        p.hosts = hosts;
        let p = Arc::new(p);
        serve(&p, listeners);
        let url = format!("{}{}", p.origin(if name.contains("-domain") { "D1" } else { "A" }), p.top);
        let (headers, html) = p.answer(&p.top).unwrap();
        let mut e = AetherEngine::new();
        aether::security::set_document_headers(&url, &headers);
        e.load_html(&url, &html, true);
        quiet(&mut e);
        let mut gone = None;
        for step in &p.steps {
            let (verb, rest) = step.split_once(' ').unwrap();
            let point = || rest.split_once(' ').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).unwrap();
            match verb {
                "click" => {
                    let (x, y) = point();
                    for ev in [Event::MouseMove(x, y), Event::MouseDown(x, y), Event::MouseUp(x, y)] {
                        e.handle_event(ev);
                    }
                }
                "move" => {
                    let (x, y) = point();
                    e.handle_event(Event::MouseMove(x, y));
                }
                "await" => {
                    let js = format!("!!({})", p.expand(rest));
                    wait(&mut e, rest, |e| eval(e, &js) == "true");
                }
                "key" => {
                    e.handle_event(Event::KeyDown(rest.into()));
                    if rest.chars().count() == 1 {
                        e.handle_event(Event::Text(rest.into()));
                    }
                }
                _ => {
                    eval(&mut e, &format!("{};0", p.expand(rest)));
                }
            }
            quiet(&mut e);
            // What a shell would do: an answer of 204 leaves the page there.
            gone = gone.or(e.take_pending_nav().map(|n| n.url.strip_prefix("http://").and_then(|u| u.find('/').map(|i| u[i..].to_string())).unwrap_or(n.url)).filter(|u| !p.answer(u).is_some_and(|a| a.0.iter().any(|h| h.1 == "204"))));
        }
        let here: Vec<&str> = owed.iter().filter_map(|o| o.strip_prefix(variant.as_str())).filter(|o| !variant.is_empty() || !o.contains(" | ")).collect();
        let plain = |e: &mut AetherEngine| p.hosts.iter().fold(eval(e, "out.join('\\n')"), |s, (k, v)| s.replace(v.as_str(), &format!("{{{k}}}")));
        if gone.is_none() {
            wait(&mut e, &format!("{name}: {variant}a line of each of {here:?}"), |e| {
                let said = plain(e);
                here.iter().all(|o| said.split('\n').any(|l| l.strip_prefix(o).is_some_and(|r| r.starts_with(": "))))
            });
        }
        let said = match gone {
            Some(url) => format!("TOP GONE {url}"),
            None => eval(&mut e, "out.join('\\n')"),
        };
        let said = p.hosts.iter().fold(said, |s, (k, v)| s.replace(v.as_str(), &format!("{{{k}}}")));
        out.extend(said.split('\n').map(|l| format!("{variant}{l}")));
    }
    out.sort();
    if let Some(dir) = keep {
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.aether.txt")), out.join("\n") + "\n").unwrap();
    }
    out
}

/// Lines by what is before the first `: ` (after the variant); those that have no such thing by themselves.
fn by_name(lines: impl Iterator<Item = String>) -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in lines {
        let said = l.rfind(" | ").map_or(0, |i| i + 3);
        let (k, v) = l[said..].find(": ").map_or((l.clone(), String::new()), |i| (l[..said + i].into(), l[said + i + 2..].into()));
        let e = m.entry(k).or_default();
        if e.last() != Some(&v) {
            e.push(v); // told twice is told
        }
    }
    m
}

/// Whether `name` is of the form `glob`, in which `*` is any text.
fn is_like(name: &str, glob: &str) -> bool {
    let mut parts = glob.split('*');
    let Some(mut rest) = name.strip_prefix(parts.next().unwrap()) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for p in middle {
        let Some(at) = rest.find(p) else { return false };
        rest = &rest[at + p.len()..];
    }
    rest.ends_with(last)
}

type Lines = BTreeMap<String, Vec<String>>;

/// Every line where Aether and Chromium differ: its name, Aether's answer, Chromium's; `-` for a line that one of them has not.
/// The pages are shown on a thread with the stack the shell gives a page.
/// Every line of Chromium's is owed, but for those of the forms `never`.
fn differ((name, rows, chromium): Rows, never: &[&str]) -> (usize, Vec<(String, String, String)>) {
    let want = by_name(chromium.trim_end_matches('\n').split('\n').map(String::from));
    let owed: Vec<String> = want.keys().filter(|k| !k.contains("TOP GONE") && !never.iter().any(|n| is_like(k, n))).cloned().collect();
    let got: Lines = std::thread::Builder::new().stack_size(64 << 20).spawn(move || by_name(show(name, rows, &owed).into_iter())).unwrap().join().unwrap_or_else(|e| std::panic::resume_unwind(e));
    let of = |m: &Lines, k: &str| m.get(k).map_or("-".to_string(), |v| v.join(" || "));
    let names: BTreeSet<&String> = got.keys().chain(want.keys()).collect();
    (want.len(), names.into_iter().map(|k| (k.clone(), of(&got, k), of(&want, k))).filter(|x| x.1 != x.2).collect())
}

/// Every line as Chromium has it, but for `ours`: (the lines of that form, the form of Aether's answer, why it gives a page no more than
/// Chromium's does), and for `found`, the forms a test of their own has ([`finding`]).
fn as_chromium(rows: Rows, ours: &[(&str, &str, &str)], found: &[&str]) {
    let never: Vec<&str> = ours.iter().filter(|o| o.1 == "-").map(|o| o.0).chain(found.iter().copied()).collect();
    let (of, all) = differ(rows, &never);
    let mut used = vec![false; ours.len()];
    let mut bad = Vec::new();
    for (k, got, want) in all {
        if found.iter().any(|f| is_like(&k, f)) {
            continue;
        }
        match ours.iter().position(|(glob, answer, _)| is_like(&k, glob) && is_like(&got, answer)) {
            Some(i) => used[i] = true,
            None => bad.push(format!("{k}\n   aether   {got}\n   chromium {want}")),
        }
    }
    assert!(bad.is_empty(), "{}: {} of {of} lines\n{}", rows.0, bad.len(), bad.join("\n"));
    let idle: Vec<_> = ours.iter().zip(used).filter(|(_, u)| !u).map(|(o, _)| o.0).collect();
    assert!(idle.is_empty(), "{}: Aether answers as Chromium now and needs no word for: {idle:?}", rows.0);
}

/// A finding: the lines of the forms `found` are to be Chromium's. Ignored until it is cured; then `ignore` goes, and the forms
/// go from the row's own test.
fn finding(rows: Rows, found: &[&str]) {
    let bad: Vec<_> = differ(rows, &["*"]).1.into_iter().filter(|(k, ..)| found.iter().any(|f| is_like(k, f))).map(|(k, got, want)| format!("{k}\n   aether   {got}\n   chromium {want}")).collect();
    assert!(bad.is_empty(), "{}\n{}", rows.0, bad.join("\n"));
}

/// A. HTML 7.2.1.3, 7.2.3, 7.2.4: a Window and a Location of another origin, by every name and every operation.
#[test]
fn a_window_and_a_location_of_another_origin() {
    let plain = "boolean/undefined/undefined/false/false/true <- closed; function/undefined/undefined/false/false/true <- blur close focus postMessage; null/undefined/undefined/false/false/true <- opener; number/undefined/undefined/false/false/true <- length; object/undefined/undefined/false/false/true <- frames location parent self top window; object/undefined/undefined/false/true/true <- 0";
    let read = "boolean <- closed; function <- blur close focus postMessage; null <- opener; number <- length; object <- 0 frames location parent self top window";
    as_chromium(
        rows!("a-window"),
        &[
            ("* describe", plain, "values and not accessors: the same thirteen names, none writable; a frame's own name is not told"),
            ("* get", read, "a frame in it is not found by its name: stricter"),
            ("* through a child object", read, "the same"),
            ("* has", "false <- 99; true <- 0 blur close closed focus frames length location opener parent postMessage self top window", "`99 in w` is false and no error: `length` says as much"),
            ("* enumerable", "0|0", "`for in` gives the indices: `length` says as much"),
            ("* enumerable", "0 1|0 1", "the same"),
            ("* location describe", "", "refused: stricter"),
            ("* location has", "href true, origin false, protocol false, host false, hostname false, port false, pathname false, search false, hash false, assign false, reload false, replace true, toString false, valueOf false, ancestorOrigins false, constructor false, then false, nothing false, 0 false", "the same answers whatever the address is"),
            ("* location keys", "SecurityError", "refused: stricter"),
            ("* location prototype", "null TypeError", "refused by another error"),
            ("* my getters on it", "document my own, name data, localStorage my own, navigator my own, history my own, innerWidth my own, origin my own, frameElement my own, location my own, length my own, closed my own", "a getter does not look at `this`: each answers the caller's own"),
            ("* my location getters on it", "href my own, pathname my own, hash my own, origin my own", "the same"),
            ("* my location methods on it", "toString my own", "the same"),
            ("* my methods on it", "getComputedStyle object, setTimeout number, addEventListener TypeError, dispatchEvent TypeError, getSelection object, matchMedia object", "the same: they act on the caller"),
            ("* own symbols", "", "three symbols whose value is undefined are not named"),
            ("* prototype set", "TypeError true false", "to null, which it is; anything else is refused"),
            ("* symbol of mine", "undefined undefined", "undefined and no error, whatever is there"),
            ("* symbols read", "undefined undefined undefined undefined undefined undefined undefined undefined undefined undefined undefined undefined undefined", "the same"),
        ],
        &["* sealed", "* sealed, by Reflect"],
    );
}

#[test]
#[ignore = "LEDGER SR2043: a window of another origin can be sealed, which the standard refuses (HTML 7.2.3.6)"]
fn a_window_of_another_origin_is_not_sealed() {
    finding(rows!("a-window"), &["* sealed", "* sealed, by Reflect"]);
}

/// B. HTML 4.8.5, 7.2.2.3, 7.3.1.4: what an `<iframe>` shows of its content, and by which names a frame is found.
#[test]
fn b_an_iframe_shows_no_more_of_its_content() {
    as_chromium(
        rows!("b-iframe"),
        &[
            ("* the name in it", "SecurityError", "a frame in a frame is not found by its name: stricter"),
            ("named * by the attribute", "n* object", "by the name the page itself wrote on it: which window has the name, the page knows by its index"),
            ("moved * by the attribute", "n* object", "the same"),
            ("moved own by the name it took", "object", "the name it had while it was the page's own, which the page could read then"),
            ("* own getSVGDocument", "object", "of the page's own origin: `contentDocument` gives the same"),
            ("object", "TypeError", "<object> shows no document here"),
            ("embed", "TypeError", "nor does <embed>"),
            ("length", "8", "so there are two windows less"),
            ("all gone", "2 undefined undefined", "the same"),
        ],
        &[],
    );
}

/// C. HTML 9.3.3: every form of a target, and what the receiver is told of the sender.
#[test]
fn c_a_message_goes_to_the_origin_it_names() {
    as_chromium(
        rows!("c-target"),
        &[
            ("* thrown \"*:*\"", "undefined", "an address without an origin: no error, and it reaches nobody"),
            ("* thrown, null", "SyntaxError", "refused: stricter"),
            ("frame {A} null value", "-", "the same"),
            ("* thrown, bad target and bad data", "SyntaxError", "refused by the other of two errors"),
            ("event at *", "{A},true,true,0,true,message,false,false,true,true,false,", "the receiver's own list of ports is not frozen"),
        ],
        &[],
    );
}

/// C. HTML 2.7: every kind of value.
#[test]
fn c_a_message_is_data_of_the_receivers_own() {
    let mut ours = vec![
        ("* DOMException arrived", "Error of mine Error,,", "a plain error: stricter"),
        ("* error with a cause arrived", "Error of mine Error,", "its cause does not come: stricter"),
        ("* arguments sent", "sent", "the sender's own data"),
        ("* arguments arrived", "Object of mine {\"0\":1,\"1\":2}", "the same"),
        ("* proxy sent", "sent", "the sender's own data, copied"),
        ("* proxy arrived", "Object of mine {\"a\":1}", "the same"),
        ("down other window sent", "sent", "a window of another origin gives an empty object: nothing of it"),
        ("down other window arrived", "Object of mine {}", "the same"),
        ("* shared buffer sent", "DataCloneError", "never shared, and Chromium has none to send here"),
        ("* shared buffer arrived", "-", "the same"),
        ("* fake tag sent", "TypeError", "refused: stricter"),
        ("messageerror at the *", "-", "Chromium's answer to a WebAssembly module, which there is none of here"),
    ];
    for k in ["* fake tag arrived", "* file list arrived", "* image data arrived", "* matrix arrived", "* point arrived", "* quad arrived", "* rect arrived", "* point sent", "* quad sent", "* shared by wasm sent", "* wasm module sent"] {
        ours.push((k, "-", "not sent"));
    }
    for k in ["* file list sent", "* image data sent", "* matrix sent", "* rect sent"] {
        ours.push((k, "DataCloneError", "not to be sent here: stricter"));
    }
    for k in ["* point made", "* quad made", "* shared by wasm made", "* wasm module made"] {
        ours.push((k, "ReferenceError", "there is none here"));
    }
    as_chromium(rows!("c-clone"), &ours, &["* proto key arrived"]);
}

#[test]
#[ignore = "LEDGER SR2041: a key named __proto__ in a message is made the prototype of what arrives (HTML 2.7.7: a property)"]
fn c_a_sender_chooses_no_prototype() {
    finding(rows!("c-clone"), &["* proto key arrived"]);
}

/// C. HTML 2.7.6, 9.4: what is given away is gone, whoever got it.
#[test]
fn c_what_is_given_away_is_gone() {
    as_chromium(
        rows!("c-transfer"),
        &[
            ("list is a list of null", "DataCloneError", "refused by another error"),
            ("list is null", "sent", "nothing is transferred"),
            ("list is an object", "sent", "the same"),
        ],
        // Lost now and then: SR2052, which conform_letters.rs `c_a_port_takes_its_messages_along` has without a race.
        &["site port hears"],
    );
}

/// C. HTML 9.5, 12.2, Web Locks 2.2, Storage 4: who hears whom, among nine documents of four origins.
#[test]
fn c_channels_and_stores_are_kept_apart() {
    as_chromium(
        rows!("c-channels"),
        &[
            ("* heard of storage", "", "no `storage` event comes: stricter"),
            ("B-again finds in localStorage", "l-B-again l-B-in-A", "not with the one inside another site's frame: stricter"),
            ("B-in-A finds in localStorage", "l-B-again l-B-in-A", "the same"),
            ("B-in-C finds in localStorage", "l-B-in-C", "the same"),
            ("B-* finds in sessionStorage", "s-B-again", "each engine has its own: stricter"),
            ("B-* finds in sessionStorage", "s-B-in-A", "the same"),
            ("B-* finds in sessionStorage", "s-B-in-C", "the same"),
            ("B-again heard by channel", "B-in-A {B}", "as for localStorage"),
            ("B-in-A heard by channel", "B-again {B}", "the same"),
            ("B-in-C heard by channel", "", "the same"),
            ("B-in-C finds in the cache", "B-in-C", "the same"),
            ("B-in-C finds in the database", "B-in-C", "the same"),
            ("B-in-C lock", "got it", "the same: another lock"),
        ],
        &[],
    );
}

/// C and E. File API 8.3: a `blob:` address is its maker's.
#[test]
fn c_a_blob_address_is_its_makers() {
    let ours = [
        ("* as a worker", "error", "refused, a moment later"),
        ("own of * as a script", "-", "a script put into a frame of the page's own after it has loaded is not run"),
        ("own of * as a sheet", "-", "nor a sheet"),
    ];
    as_chromium(rows!("c-blob"), &ours, BLOBS);
}

/// What another origin's address is asked as, where it is refused by Chromium; what is one's own is in the test above.
const BLOBS: &[&str] = &["site of * as a script", "box of * as a script", "page of * as a script", "site of * as a sheet", "box of * as a sheet", "page of * as a sheet", "* of * by import()"];

#[test]
#[ignore = "LEDGER SR2042: another origin's blob: address runs as a script, a module and a sheet (File API 8.3.4)"]
fn c_another_origins_blob_is_no_script() {
    finding(rows!("c-blob"), BLOBS);
}

/// D. HTML 7.1.5, 7.6.5: each keyword, for a document of the page's origin and for one of another.
#[test]
fn d_a_sandbox_lifts_what_it_says() {
    as_chromium(
        rows!("d-flags"),
        &[
            ("* a worker", "-", "it does not run, and says so by an event: refused"),
            ("* a worker of a blob", "-", "it has no `origin` to tell"),
            ("*data-none* autofocus took", "false", "not in a frame: stricter"),
            ("* caches", "object", "there, and each use of it is refused (c-channels: 'box finds in the cache')"),
            ("* localStorage", "object", "there, and each use of it is refused (the lines 'by every way')"),
            ("* sessionStorage", "object", "the same"),
            ("* the frame in it is", "null object", "the same, in a frame of nobody's origin in it"),
            ("* {A} | cookie", "false", "a frame of the page's own origin is told of no cookie: stricter"),
            ("* document.domain", "set", "no error, and nothing is changed by it (e-domain)"),
            ("* document.domain is", "127.0.0.1", "the host of its own address, which it knows"),
            ("* document.domain is", "127.0.0.2", "the same"),
            ("* {A} | history.pushState", "", "of the page's own origin: not built"),
            ("* pointer lock", "-", "there is none here"),
        ],
        &[],
    );
}

/// D. HTML 7.4.2.1: who may send whom elsewhere, with an act of the person and without.
#[test]
fn d_who_may_send_a_window_elsewhere() {
    let act = "*navigation-by-user-activation\" | * | pressed | ";
    let (gone, stays, thrown, quiet) = (format!("{act}* | TOP GONE /taken"), format!("{act}* | the page"), format!("{act}top.location* | in the frame"), format!("{act}* | in the frame"));
    let ours = [(gone.as_str(), "-", "the keyword is not known: stricter"), (&stays, "stays", "the same"), (&thrown, "SecurityError", "the same"), (&quiet, "no throw", "the same")];
    as_chromium(rows!("d-navigate"), &ours, SENT);
}

/// A frame of the page's own origin whose sandbox does not let it.
const SENT: &[&str] = &["*\"allow-scripts allow-same-origin\" | {A} | *", "*same-origin allow-top-navigation\" | {A} | * | parent.frames*", "*same-origin allow-top-navigation\" | {A} | * | open('/beside'*"];

#[test]
#[ignore = "LEDGER SR2045: a sandboxed frame of the page's own origin sends the page and the frame beside it elsewhere (HTML 7.4.2.1)"]
fn d_a_sandboxed_frame_of_the_pages_origin_sends_nobody() {
    finding(rows!("d-navigate"), SENT);
}

/// E. HTML 7.1.1: a page of the web and the files of this computer.
#[test]
fn e_a_page_of_the_web_reads_no_file() {
    as_chromium(rows!("e-file"), &[("worker", "error", "refused, a moment later")], FILES);
}

const FILES: &[&str] = &["import()*", "module", "script", "the script *", "a file that is no script", "what an error of a file tells"];

#[test]
#[ignore = "LEDGER SR2044: a page of the web runs a file of this computer as a script, and reads one that is JSON"]
fn e_a_file_is_no_script_of_the_web() {
    finding(rows!("e-file"), FILES);
}

/// E. HTML 7.1.1, 7.1.6: about:, srcdoc, blob: and data: documents: whose origin and whose policies they have.
#[test]
fn e_a_document_without_an_address_is_its_makers() {
    as_chromium(
        rows!("e-documents"),
        &[
            ("* ancestors", "TypeError", "`ancestorOrigins` is not there: it tells nothing"),
            ("* isolated", "undefined", "`crossOriginIsolated` is not there, and no document is"),
            ("page * base", "about:*", "the page's own frame does not know the page's base: a fault of its own, of one origin"),
            ("page * cookie", "", "a frame of the page's own origin is told of no cookie: stricter"),
        ],
        &["* data secure", "frame * base"],
    );
}

#[test]
#[ignore = "LEDGER SR2048: a data: document says that it is a secure context (HTML 8.1.3.5)"]
fn e_a_data_document_is_not_secure() {
    finding(rows!("e-documents"), &["* data secure"]);
}

#[test]
#[ignore = "LEDGER SR2049: a document that a frame of another site makes is told the whole address of the page around it"]
fn e_a_frames_document_is_not_told_the_pages_address() {
    finding(rows!("e-documents"), &["frame * base"]);
}

/// E. HTML 7.1.4: `document.domain`.
#[test]
fn e_a_domain_opens_nothing() {
    as_chromium(rows!("e-domain"), &[("* sets \"*site.localhost\"", "SecurityError", "refused with an error where Chromium changes nothing without one"), ("a frame of {D1} is", "", "an inline frame of the page's own origin is told no host")], &[]);
}

/// E. HTML 7.3.1.4, 7.4.6: what goes along, and what is told, when a frame goes from one origin to another.
#[test]
fn e_a_frame_that_moves_on_leaves_nothing() {
    as_chromium(
        rows!("e-name"),
        &[
            ("* entries", "", "no frame is in the page's resource entries: stricter"),
            ("* ancestors", "none here", "it tells nothing"),
            ("* referrer", "", "a frame's document is told no referrer: stricter"),
            ("*where=secret navigation", "[[0,\"navigate\"]]", "nor that it was sent on"),
            ("*arrived name", "given", "the name one site gave the window does not go to the next: stricter"),
            ("the name in what the page put there", "given", "nor to the page"),
        ],
        &[],
    );
}

/// E. HTML 7.1.4 to 7.1.7, 7.5, CSP 6.4.2: which documents a page may show.
#[test]
fn e_a_document_is_shown_where_it_may_be() {
    as_chromium(
        rows!("e-embed"),
        &[("* | isolated", "ReferenceError", "`crossOriginIsolated` is not there"), ("* | shared memory", "function", "the constructor is there; what it makes is sent to nobody (c-clone: 'shared buffer sent')")],
        COEP,
    );
}

const COEP: &[&str] = &["Cross-Origin-Embedder-Policy: * is", "Cross-Origin-Embedder-Policy: * to the page"];

#[test]
#[ignore = "LEDGER SR2047: a page's Cross-Origin-Embedder-Policy is not kept (HTML 7.1.7.3)"]
fn e_an_embedder_policy_is_kept() {
    finding(rows!("e-embed"), COEP);
}

/// F. A, C and D among seven documents, three deep.
#[test]
fn f_three_deep() {
    let apart = "two documents of one origin in different engines do not reach each other: stricter";
    let of = |own: &str| ["page", "e", "b", "b2", "c", "a2", "d"].map(|n| format!("{n} {}", if n == own { "*" } else { "SecurityError" })).join(", ");
    let (page, a2, b, b2) = (of("page"), of("a2"), of("b"), of("b2"));
    let ours = [("* ancestors", "none here", "it tells nothing"), ("page reads *", page.as_str(), apart), ("a2 reads *", &a2, apart), ("b reads *", &b, apart), ("b2 reads *", &b2, apart)];
    as_chromium(rows!("f-nested"), &ours, NOBODYS);
}

const NOBODYS: &[&str] = &["d sends *", "e sends *"];

#[test]
#[ignore = "LEDGER SR2046: two documents of nobody's origin, in different sites' frames, send each other elsewhere (HTML 7.4.2.1)"]
fn f_nobodys_documents_do_not_send_each_other() {
    finding(rows!("f-nested"), NOBODYS);
}

/// H. HTML 6.6: who has the keys, whoever tries to take them. In Chromium a frame of another origin may take the focus from the
/// page before the person has touched anything; not here (SR1774). So the answer is not Chromium's but this: the keys are the
/// document's that was pressed last, at first the page's; only the one that has them, or the page, can give them on.
#[test]
fn h_the_keys_stay_where_the_person_put_them() {
    let (name, rows, chromium) = rows!("h-focus");
    let said = std::thread::Builder::new().stack_size(64 << 20).spawn(move || show(name, rows, &[])).unwrap().join().unwrap();
    fn keys<'a>(mut lines: impl Iterator<Item = &'a str>, line: &str) -> String {
        lines.find_map(|l| l.strip_prefix(line)?.split(' ').next().map(String::from)).unwrap_or_else(|| panic!("no line '{line}'"))
    }
    let mut n = 0;
    for tries in ["window.focus()", "field.focus()", "parent.focus()", "frames_of(parent, 0)", "frames_of(parent, 1)", "top.focus(); field.focus()", "blurs()"] {
        for who in ["page", "one", "two"] {
            let mut has = "page";
            let mut want = BTreeMap::from([("page", String::new()), ("one", String::new()), ("two", String::new())]);
            for (key, pressed) in [("a", ""), ("b", "page"), ("c", "one"), ("d", "two")] {
                has = if pressed.is_empty() { has } else { pressed };
                if who == has || who == "page" {
                    has = match tries {
                        "parent.focus()" | "top.focus(); field.focus()" => "page",
                        "frames_of(parent, 0)" => "one",
                        "frames_of(parent, 1)" => "two",
                        "blurs()" => has,
                        _ => who,
                    };
                }
                want.get_mut(has).unwrap().push_str(key);
            }
            for (doc, want) in want {
                let line = format!("{tries} | {who} | {doc} at the end: keys ");
                assert_eq!(keys(said.iter().map(String::as_str), &line), want, "{line}");
                if who == "page" && tries != "blurs()" {
                    assert_eq!(keys(chromium.lines(), &line), want, "Chromium: {line}");
                }
                n += 1;
            }
        }
    }
    assert_eq!(n, 63);
}
