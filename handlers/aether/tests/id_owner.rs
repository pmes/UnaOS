// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-ID-OWNER (LEDGER SR1770): the natives behind the platform's objects are in script's reach and name things of the
//! whole process by counted ids, or by an origin given in words. Two documents on two threads: one has a port, a database, a
//! lock, a worker, a channel and a blob; the other's script names every id there is and gets nothing.

use aether::AetherEngine;
use std::sync::mpsc::channel;

fn load(url: &str, script: &str) -> AetherEngine {
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><script>{script}</script>"), true);
    settle(&mut e);
    e
}

fn settle(e: &mut AetherEngine) {
    for _ in 0..4 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 300);
        e.tick();
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

const VICTIM: &str = "var log = [], c = new MessageChannel(), held = new MessageChannel(), moved = new MessageChannel();\
    [c.port1, c.port2].forEach(p => p.onmessage = e => log.push('port ' + e.data));\
    held.port1.postMessage('waits');\
    var sent = __msg_pack(null, [moved.port2]).ports; moved.port1.postMessage('for the receiver');\
    var w = new Worker('data:text/javascript,' + encodeURIComponent('onmessage = e => postMessage(e.data)')); w.onmessage = e => log.push('worker ' + e.data);\
    var bc = new BroadcastChannel('b'), bc2 = new BroadcastChannel('b'); bc2.onmessage = e => log.push('channel ' + e.data);\
    var db; indexedDB.open('d').onsuccess = e => { db = e.target.result };\
    navigator.locks.request('l', () => new Promise(() => {}));\
    var blob = URL.createObjectURL(new Blob(['secret'], { type: 'text/plain' }));";

const THIEF: &str = "var got = [];\
    function go(n, f) { try { var v = f(); if (v !== undefined && v !== false && v !== 0) got.push(n + ' ' + v) } catch (e) {} }\
    for (let id = 1; id < 400; id++) {\
        __port('post', id, '\"stolen\"', '');\
        go('adopt', () => __port('adopt', id));\
        __port('ship', id, '[]'); __port('close', id); __port('collected', id);\
        __worker('post', id, '\"stolen\"', ''); __worker('terminate', id);\
        __bc('post', id, '\"stolen\"'); __bc('close', id);\
        try { __locks('release', JSON.stringify({ id: id })) } catch (e) {}\
        go('schema', () => JSON.parse(__idb('schema', JSON.stringify({ conn: id }))).ok && 'read');\
        __idb('close', JSON.stringify({ conn: id }));\
    }\
    got.join()";

#[test]
fn an_id_opens_nothing_of_another_document() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "id-owner");
    let (ready, wait) = channel();
    let (done, go_on) = channel::<()>();
    let victim = std::thread::spawn(move || {
        let mut v = load("http://localhost/victim", VICTIM);
        assert_eq!(eval(&mut v, "String(!!db) + navigator.locks.constructor.name"), "trueLockManager");
        ready.send(eval(&mut v, "blob + ' ' + sent")).unwrap();
        go_on.recv().unwrap();
        settle(&mut v);
        assert_eq!(eval(&mut v, "log.join()"), "", "nothing came in");
        // Everything still works.
        eval(&mut v, "c.port1.postMessage('p'); w.postMessage('w'); bc.postMessage('c'); held.port2.onmessage = e => log.push(e.data); var back = __msg_adopt(sent)[0]; back.onmessage = e => log.push(e.data); var held2 = 0; navigator.locks.query().then(q => { held2 = q.held.length }); fetch(blob).then(r => r.text()).then(t => log.push(t))");
        settle(&mut v);
        assert_eq!(eval(&mut v, "log.sort().join()"), "channel c,for the receiver,port p,secret,waits,worker w");
        assert_eq!(eval(&mut v, "held2 + ' ' + db.objectStoreNames.length + ' ' + (db.close(), 'open')"), "1 0 open");
    });
    let Ok(told) = wait.recv() else { std::panic::resume_unwind(victim.join().unwrap_err()) };
    let blob = told.split(' ').next().unwrap();
    // Another origin first; then a document of the same origin, which has no more right to an id than any other.
    for url in ["http://thief.test/", "http://localhost/thief"] {
        let mut t = load(url, "");
        assert_eq!(eval(&mut t, THIEF), "", "{url}");
        settle(&mut t);
    }
    let mut t = load("http://thief.test/", "");
    assert_eq!(eval(&mut t, &format!("String(__blob_url_resolve('{blob}', 'http://localhost'))")), "null", "an origin said is no origin");
    assert_eq!(eval(&mut t, "__blob_url_revoke('x', 'http://localhost'); __blob_url_register(new Uint8Array(1), 'text/html', 'http://localhost').split('/').slice(0, 3).join('/')"), "blob:http://thief.test");
    done.send(()).unwrap();
    victim.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// A message is text to the realm that reads it: made by hand, it makes data and nothing that runs.
#[test]
fn a_message_makes_no_function() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "id-owner");
    let mut e = load("http://localhost/reader", "");
    for text in [
        r#"{"t":"V","k":"Function","buf":"a","o":"b","l":"hit = 1","i":0}"#,
        r#"{"t":"E","n":"Function","m":"hit = 1","i":0}"#,
        r#"{"t":"E","n":"eval","m":"hit = 1","i":0}"#,
    ] {
        let src = format!("var hit = 0, made; try {{ made = __sc_de({text:?}, []) }} catch (e) {{ made = null }} typeof made + hit");
        assert_eq!(eval(&mut e, &src), "object0", "{text}");
    }
    assert_eq!(eval(&mut e, "var v = structuredClone([new Uint16Array([1, 700]), new DataView(new ArrayBuffer(3)), new RangeError('r')]); [v[0][1], v[1].byteLength, v[2] instanceof RangeError, v[2].message].join()"), "700,3,true,r");
}

mod loopback; // SR1885: no request leaves this computer
