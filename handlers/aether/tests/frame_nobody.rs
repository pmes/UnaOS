// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-OPAQUE-NAME (LEDGER SR2046): two documents of nobody's origin, each in an engine of its own and each the first frame of
//! another site's frame, are two origins (HTML 7.1.1): neither is the other's in anything that is asked by origin.
//! 127.0.0.1 is the page's site, localhost the frames'.

use aether::AetherEngine;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

/// What each of the two does. The first makes a blob, the second asks for it; everything is told to the page, and the page hands the blob on.
const COMMON: &str = "var say = x => top.postMessage(String(x), '*'), me = MINE;
say(me + ' origin ' + self.origin);
for (const k of ['localStorage', 'indexedDB', 'caches', 'locks']) { try { var v = k == 'locks' ? navigator.locks.request('l', () => 1) : k == 'indexedDB' ? indexedDB.open('x') : k == 'caches' ? caches.keys() : self[k]; Promise.resolve(v && v.then ? v : 'there').then(() => say(me + ' ' + k + ' there'), e => say(me + ' ' + k + ' ' + e.name)) } catch (e) { say(me + ' ' + k + ' ' + e.name) } }
var ch = new BroadcastChannel('c'); ch.onmessage = e => say(me + ' HEARD ' + e.data);
onmessage = e => { if (e.data.blob) { fetch(e.data.blob).then(r => r.text()).then(t => say(me + ' READ ' + t), e => say(me + ' blob refused')); var i = new Image; i.onload = () => say(me + ' READ picture'); i.src = e.data.blob; URL.revokeObjectURL(e.data.blob) }
  else if (e.data == 'go') { ch.postMessage('channel of ' + me); var o = top.frames[2 - me].frames[0]; o.postMessage('letter of ' + me, '/'); try { o.location = 'data:text/html,<script>top.postMessage(\"MOVED by ' + me + '\", \"*\")<\\/script>'; say(me + ' moved it') } catch (e) { say(me + ' refused ' + e.name) } }
  else say(me + ' HEARD ' + e.data) };
if (me == 1) { mine = URL.createObjectURL(new Blob(['the text of 1'])); say('blob ' + mine); setInterval(() => 0, 50) }
say(me + ' ready')";

fn serve() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0u8; 16384];
            let n = c.read(&mut b).unwrap_or(0);
            let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
            let who = if path.contains('1') { "1" } else { "2" };
            let inner = format!("<script>{}</script>", COMMON.replace("MINE", who)).replace('%', "%25").replace('#', "%23").replace('&', "&amp;").replace('"', "&quot;");
            let body = format!("<!doctype html><iframe src=\"data:text/html,{inner}\"></iframe>");
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    port
}

#[test]
fn two_of_nobodys_share_nothing() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame_nobody");
    let port = serve();
    let mut e = AetherEngine::new();
    let page = format!(
        "<!doctype html><script>var out = [], ready = 0, blob; onmessage = e => {{ out.push(e.data); if (e.data.startsWith('blob ')) blob = e.data.slice(5);
if (e.data.endsWith(' ready') && ++ready == 2) {{ frames[1].frames[0].postMessage({{ blob: blob }}, '*'); setTimeout(() => {{ for (const f of [0, 1]) frames[f].frames[0].postMessage('go', '*') }}, 500); setTimeout(() => out.push('end'), 2500) }} }}</script>
<iframe src=http://localhost:{port}/1></iframe><iframe src=http://localhost:{port}/2></iframe>"
    );
    e.load_html(&format!("http://127.0.0.1:{port}/"), &page, true);
    let end = Instant::now() + Duration::from_secs(60);
    let said = loop {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        let said = e.js_engine.as_mut().unwrap().eval_string("out.join('\\n')").unwrap();
        if said.ends_with("end") {
            break said;
        }
        assert!(Instant::now() < end, "no end: {said}");
    };
    for me in [1, 2] {
        for want in [format!("{me} origin null"), format!("{me} ready"), format!("{me} localStorage SecurityError"), format!("{me} indexedDB SecurityError"), format!("{me} caches SecurityError"), format!("{me} locks SecurityError")] {
            assert!(said.lines().any(|l| l == want), "{want} in\n{said}");
        }
        assert!(!said.contains(&format!("{me} HEARD")), "{said}");
    }
    assert!(said.contains("2 blob refused"), "{said}");
    for bad in ["READ", "MOVED"] {
        assert!(!said.contains(bad), "{said}");
    }
}
