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
