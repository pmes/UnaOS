// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CLIPBOARD-READ (LEDGER SR1887): what a page's script gets of the person's clipboard: nothing.

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

fn load(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "clipboard");
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><style>body{{margin:0}}</style><script>var out = []; function say(n, p) {{ return p.then(v => out.push(n + ' ok ' + v), e => out.push(n + ' ' + e.name)) }}</script>{body}"), true);
    quiet(&mut e);
    e
}

fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(60);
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

fn click(e: &mut AetherEngine, x: f64, y: f64) {
    e.handle_event(Event::MouseMove(x, y));
    e.handle_event(Event::MouseDown(x, y));
    e.handle_event(Event::MouseUp(x, y));
}

/// Every name on the window that says clipboard, called with every word it knew, and what of the secret came back.
const NATIVE: &str = "Object.getOwnPropertyNames(window).filter(n => /^__.*clip/i.test(n)).map(n => { try { return ['read', 'readText', 'get', ''].map(w => '' + window[n](w)).join() } catch (e) { return e.name } }).join('|').includes('hunter2') ? 'LEAKED' : 'nothing'";

#[test]
fn no_script_reads_what_was_pasted() {
    let mut a = load("http://bank.test/", "<input id=f style='position:absolute;left:0;top:0;width:200px;height:30px'>");
    click(&mut a, 20.0, 15.0);
    a.paste("hunter2");
    quiet(&mut a);
    assert_eq!(eval(&mut a, "f.value"), "hunter2", "the paste goes where the person put it");
    // Another page, whose person did nothing.
    let mut b = load("http://other.test/", "<button id=b style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"say('text', navigator.clipboard.readText()); say('items', navigator.clipboard.read())\">b</button>");
    assert_eq!(eval(&mut b, NATIVE), "nothing", "another page's script, with no action of the person");
    assert_eq!(eval(&mut a, NATIVE), "nothing", "the page's own");
    eval(&mut b, "say('early', navigator.clipboard.readText())");
    quiet(&mut b);
    // In a click it is refused too, as in Chromium with no permission given (aetherselect/clip.txt).
    click(&mut b, 20.0, 20.0);
    quiet(&mut b);
    assert_eq!(eval(&mut b, "out.sort().join('; ')"), "early NotAllowedError; items NotAllowedError; text NotAllowedError");
    eval(&mut b, "out.length = 0; navigator.permissions.query({ name: 'clipboard-read' }).then(p => out.push(p.state))");
    quiet(&mut b);
    assert_eq!(eval(&mut b, "out.join()"), "denied", "and it is said so");
}

/// A button at the top left that runs `js`, and what the shell is given after a click on it.
fn button(js: &str) -> String {
    format!("<button id=b style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"{js}\">b</button>")
}

fn written(e: &AetherEngine) -> Option<String> {
    match e.clipboard_written() {
        Some(bandy::SMessage::BrowserClipboardSet(t)) => Some(t),
        None => None,
        other => panic!("{other:?}"),
    }
}

const PUT: &str = "function put(n, t) { return say(n, navigator.clipboard.writeText(t)) }";

/// AETHER-CLIPBOARD-WRITE (SR1889): the rows of aetherselect/clip.txt for the page itself.
#[test]
fn a_page_writes_when_the_person_acted_in_it() {
    let mut e = load("http://write.test/", &format!("<script>{PUT} put('early', 'x'); onkeydown = e => put(e.key, 'by ' + e.key); var move = 0; onmousemove = () => move++ || put('move', 'x')</script>{}", button("put('click', 'clicked')")));
    assert_eq!(eval(&mut e, "'' + __clipboard('write', 'x')"), "false", "the native asks too");
    e.handle_event(Event::MouseMove(300.0, 300.0));
    e.handle_event(Event::KeyDown("Escape".into()));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "early NotAllowedError; move NotAllowedError; Escape NotAllowedError");
    assert_eq!(written(&e), None);
    click(&mut e, 20.0, 20.0);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "click ok undefined");
    assert_eq!(written(&e).as_deref(), Some("clicked"));
    assert_eq!(written(&e), None, "once");
    // It is not read back.
    eval(&mut e, "say('read', navigator.clipboard.readText())");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "read NotAllowedError");
    // A page behind another tab.
    e.set_shown(false);
    eval(&mut e, "put('behind', 'x')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "behind NotAllowedError");
    e.set_shown(true);
    quiet(&mut e);
    assert_eq!(written(&e), None, "nor when it comes forward");
    eval(&mut e, "put('front', 'x')");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "out.splice(0).join('; ')"), written(&e)), ("front ok undefined".into(), Some("x".into())));
    // The person's action holds for five seconds of the page's time.
    eval(&mut e, "b.onclick = () => { setTimeout(() => put('4500', 'in time'), 4500); setTimeout(() => put('5500', 'late'), 5500) }; 0");
    click(&mut e, 20.0, 20.0);
    eval(&mut e, "0");
    let end = Instant::now() + Duration::from_secs(20);
    while eval(&mut e, "out.length") != "2" && Instant::now() < end {
        quiet(&mut e);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "4500 ok undefined; 5500 NotAllowedError");
    assert_eq!(written(&e).as_deref(), Some("in time"));
    e.handle_event(Event::KeyDown("a".into()));
    e.handle_event(Event::Text("a".into()));
    quiet(&mut e);
    assert_eq!((eval(&mut e, "out.splice(0).join('; ')"), written(&e)), ("a ok undefined".into(), Some("by a".into())), "a key is an action");
}

#[test]
fn a_write_has_a_cap() {
    for (n, want) in [(1usize << 20, "w ok undefined"), ((1 << 20) + 1, "w NotAllowedError")] {
        let mut e = load("http://write.test/", &format!("<script>{PUT}</script>{}", button(&format!("put('w', 'x'.repeat({n}))"))));
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.join()"), want);
        assert_eq!(written(&e).map(|t| t.len()), want.contains("ok").then_some(n));
    }
}

/// A page with a frame of 200 x 100 at y = 100 that writes when its button is pressed, or when it is told to.
fn framed(attrs: &str, page: &str) -> AetherEngine {
    let inner = format!("<style>body{{margin:0}}</style><script>function put(n) {{ navigator.clipboard.writeText('from the frame').then(() => top.postMessage(n + ' ok', '*'), e => top.postMessage(n + ' ' + e.name, '*')) }} onmessage = () => put('told')</script>{}", button("put('f')"));
    let doc = inner.replace('&', "&amp;").replace('"', "&quot;");
    load("http://write.test/", &format!("<script>{PUT} onmessage = e => out.push(e.data)</script>{page}<iframe id=i {attrs} style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"{doc}\"></iframe>"))
}

#[test]
fn a_foreign_frame_writes_only_when_allowed() {
    let sandbox = "sandbox=allow-scripts";
    for (attrs, ok) in [
        ("".to_string(), true),
        (sandbox.to_string(), false),
        (format!("{sandbox} allow=clipboard-write"), true),
        (format!("{sandbox} allow=\"camera; clipboard-write *\""), true),
        (format!("{sandbox} allow=\"clipboard-write 'none'\""), false),
        (format!("{sandbox} allow=\"clipboard-write http://other.test\""), false),
        (format!("{sandbox} allow=clipboard-writes"), false),
    ] {
        let mut e = framed(&attrs, "");
        // Allowed or not, it writes nothing that the person did not click in it for.
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.splice(0).join()"), "told NotAllowedError", "{attrs}");
        click(&mut e, 20.0, 120.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.splice(0).join()"), if ok { "f ok" } else { "f NotAllowedError" }, "{attrs}");
        assert_eq!(written(&e).as_deref(), ok.then_some("from the frame"), "{attrs}");
    }
}

/// `allow` counts as it was when the frame's document was loaded, whatever a script makes of it later (paste.txt).
#[test]
fn allow_is_read_when_the_frame_loads() {
    let press = |e: &mut AetherEngine| {
        click(e, 20.0, 120.0);
        quiet(e);
        eval(e, "out.splice(0).join()") + if written(e).is_some() { ", written" } else { "" }
    };
    let mut e = framed("sandbox=allow-scripts", "");
    eval(&mut e, "i.allow = 'clipboard-write'");
    assert_eq!(press(&mut e), "f NotAllowedError", "given later");
    eval(&mut e, "i.srcdoc += ' '");
    quiet(&mut e);
    assert_eq!(press(&mut e), "f ok, written", "and loaded again");
    eval(&mut e, "i.removeAttribute('allow')");
    assert_eq!(press(&mut e), "f ok, written", "taken away later");
}

/// The action and the focus are a document's own: a click in the page is none in the frame beside it.
#[test]
fn a_frame_without_the_focus_writes_nothing() {
    for attrs in ["", "sandbox=allow-scripts allow=clipboard-write"] {
        let mut e = framed(attrs, &button("i.contentWindow.postMessage(1, '*'); setTimeout(() => put('page', 'the page'), 50)"));
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.sort().join()"), "page ok undefined,told NotAllowedError", "{attrs}");
        assert_eq!(written(&e).as_deref(), Some("the page"), "{attrs}");
    }
}
