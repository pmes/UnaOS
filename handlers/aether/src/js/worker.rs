//! AETHERWORKERS (LEDGER SR123): the page's `Worker` (HTML §10.2.6) over `crate::workers::dedicated`.
//!
//! CHARTER: Aether — binding (the page-facing half; the engine is `workers::dedicated`).
//!
//! `new Worker(url, { type, name })` parses `url` against the creating realm's base URL (a failure throws
//! "SyntaxError"), then decides and fetches on the creating thread, so the request is the CREATOR'S: the
//! worker URL must be same origin with it or a `data:` URL (HTML §10.2.4 "fetch a classic/module worker
//! script": request mode `same-origin`; a `data:` worker gets an opaque origin). The request runs under the
//! creator's request context with destination `worker` (`js::host::worker_request_context`,
//! `js::host::fetch_worker_script`, AETHERWORKERS2 SR125): `Sec-Fetch-Dest: worker`, mixed content and CSP
//! `worker-src` (falling back to `child-src`, `script-src`, `default-src`, `security/csp.rs` fallback_list) in
//! the precheck for http(s) and in `check_hop` for `data:`, and a response whose MIME type is not a JavaScript
//! MIME type refused. A refusal or a failed fetch is not an exception: the Worker object receives a simple
//! `error` event as a task (`worker-error` through the creator's inbox), as the spec's "fetch failure" path
//! says, and the console names the reason.
//!
//! AETHERWORKERS3 (SR129): the decisions above that need no network (the URL, same origin, CSP for a `data:`
//! URL) stay on the creating thread; the FETCH itself runs on the worker's thread (`workers::dedicated`
//! worker_main), asynchronously, under the request context captured here, so `new Worker()` never blocks
//! its creator on the network. The worker then takes its own policy container from the script response
//! (`csp::PolicyList::for_worker_response`; a `data:` worker keeps its creator's), and a `data:` worker gets
//! an opaque origin and no storage key. `new SharedWorker()` (HTML §10.2.6.4) is this file's second
//! binding, over `workers::shared`.
//!
//! The creator is the document on the page thread, or — a nested worker — the dedicated worker whose realm
//! runs this same binding (`workers::dedicated::creator`: its URL, origin, captured CSP and request context,
//! the owner document's storage key, and its own inbox serial, where the child's messages arrive as
//! `Cmd::Inbox` tasks).
//!
//! `worker.postMessage(message, transfer)` serializes through `js::ports`' `__msg_pack` (the
//! `js::broadcast` serializer with ArrayBuffer and MessagePort transfer) and sends one `message` task to the
//! worker; the worker's `postMessage` arrives as a `worker-message` inbox task here, which fires a trusted
//! MessageEvent (`data`, `origin` "", `ports`) — or `messageerror` when deserialization fails. An uncaught
//! worker error arrives as `worker-error` and fires a cancelable ErrorEvent (`message`, `filename`, `lineno`,
//! `colno`); not canceled, it is reported again one level up (the Window's `error` event, then the console; a
//! parent worker's global, then that worker's owner).
//! `terminate()` stops the worker (`dedicated::terminate`) and drops any of its messages still queued here.

use super::idl::{self, arg, num};
use js_core::vm::*;
use serde_json::json;

fn str_arg(vm: &mut Vm, ctx: &CallCtx, i: usize) -> JsResult<String> {
    let v = arg(vm, ctx, i);
    if v.is_nullish() {
        return Ok(String::new());
    }
    Ok(vm.to_string(&v)?.to_rust())
}

fn id_arg(vm: &mut Vm, ctx: &CallCtx, i: usize) -> JsResult<u64> {
    let v = arg(vm, ctx, i);
    let n = vm.to_number(&v)?;
    Ok(if n.is_finite() && n >= 0.0 { n as u64 } else { 0 })
}

/// Queues the simple `error` event a refused or failed worker script fetch fires at the Worker (`owner`: the
/// creating realm's inbox serial — the document's, or a worker's for a nested worker).
fn fail(owner: u64, id: u64, rule: &str, url: &str, why: &str) {
    crate::ledger::record_js(&format!("worker-{rule}:{}", super::clip(url, 48)));
    super::broadcast::post(owner, "worker-error", json!({ "id": id, "simple": true, "message": why }).to_string());
}

/// AETHERWORKERS3 (SR129): the console message of a failed worker script fetch (`e`: the fetch's error, a
/// refusal string or a network message) — the worker thread reports it as the simple `error` event's reason.
pub(crate) fn script_failure_message(url: &str, e: &str) -> String {
    let m = super::host::refusal_message(e);
    if m.contains("Content Security Policy") {
        format!("Refused to create a worker from '{url}' because it violates the document's Content Security Policy (worker-src).")
    } else {
        format!("Failed to load the worker script '{url}': {m}")
    }
}

/// `__worker(op, …)`: `spawn(url, type, name, navigatorJson)` → id; `post(id, data, ports)`; `terminate(id)`.
fn worker_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let op = str_arg(vm, ctx, 0)?;
    match op.as_str() {
        "spawn" => {
            let input = str_arg(vm, ctx, 1)?;
            let kind = if str_arg(vm, ctx, 2)? == "module" { crate::workers::dedicated::Kind::Module } else { crate::workers::dedicated::Kind::Classic };
            let name = str_arg(vm, ctx, 3)?;
            let navigator = str_arg(vm, ctx, 4)?;
            // The creating realm's facts (AETHERWORKERS2, SR125): the document's on the page thread; on a worker
            // thread (a nested worker) the owning worker's, captured when it started.
            let cr = match crate::workers::dedicated::creator() {
                Some(c) => c,
                None => {
                    let doc = super::broadcast::doc();
                    crate::workers::dedicated::Creator {
                        base: crate::frame_identity::base_of(super::page_url()),
                        doc,
                        owner: doc,
                        parent: None,
                        storage_key: crate::storage::page_storage_key().unwrap_or_default(),
                        secure: crate::storage::page_is_secure(),
                        ctx: super::host::worker_request_context(),
                    }
                }
            };
            let on_page = cr.parent.is_none();
            let Ok(url) = html_core::url::Url::parse(&cr.base).and_then(|b| b.join(&input)).map(|u| u.to_string()) else {
                return idl::throw_dom(vm, "SyntaxError", &format!("Failed to construct 'Worker': The URL '{input}' is invalid."));
            };
            let id = crate::workers::dedicated::next_id();
            use crate::security::origin::Origin;
            let me = if on_page { crate::frame_identity::origin_of(&cr.base) } else { Origin::of(&cr.base) };
            if !url.starts_with("data:") && !me.same_origin(&Origin::of(&url)) {
                let msg = format!("Failed to construct 'Worker': Script at '{url}' cannot be accessed from origin '{}'.", me.serialize());
                crate::security::refuse("worker-same-origin", &url, &msg);
                fail(cr.owner, id, "refused", &url, &msg);
                return Ok(num(id as f64));
            }
            // Mixed content and CSP `worker-src` under the creator's context: an http(s) URL in the fetch's
            // precheck (destination `worker`), any other scheme (`data:`) here.
            let csp_msg = |url: &str| format!("Refused to create a worker from '{url}' because it violates the document's Content Security Policy (worker-src).");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                if let Err(e) = cr.ctx.check_hop(&url, false) {
                    if on_page {
                        crate::security::drain();
                    }
                    let m = super::host::refusal_message(&e);
                    let why = if m.contains("Content Security Policy") { csp_msg(&url) } else { m };
                    fail(cr.owner, id, "refused", &url, &why);
                    return Ok(num(id as f64));
                }
            }
            // AETHERWORKERS3 (SR129): the script is fetched on the worker's own thread, asynchronously, under
            // the request context captured here (`Spawn::ctx`); its failure arrives as the same simple `error`.
            let sp = crate::workers::dedicated::Spawn {
                id,
                doc: cr.doc,
                owner: cr.owner,
                parent: cr.parent,
                url: url.clone(),
                kind,
                name,
                source: None,
                storage_key: cr.storage_key,
                navigator,
                secure: cr.secure,
                ctx: cr.ctx,
                shared: false,
            };
            if let Err(e) = crate::workers::dedicated::spawn(sp) {
                fail(cr.owner, id, "thread-failed", &url, &format!("Failed to start the worker: {e}"));
            }
            Ok(num(id as f64))
        }
        "shared" => shared_native(vm, ctx),
        "post" => {
            let id = id_arg(vm, ctx, 1)?;
            let data = str_arg(vm, ctx, 2)?;
            let ports = str_arg(vm, ctx, 3)?;
            if crate::workers::dedicated::made_here(id) { // SR1770: a realm speaks to its own workers
                let ports = super::ports::carry(&ports, Some(super::ports::Owner::Worker(id)));
                crate::workers::dedicated::post(id, data, ports);
            }
            Ok(Value::Undefined)
        }
        "terminate" => {
            let id = id_arg(vm, ctx, 1)?;
            if crate::workers::dedicated::made_here(id) {
                crate::workers::dedicated::terminate(id);
            }
            Ok(Value::Undefined)
        }
        _ => vm.throw_type("__worker: unknown operation"),
    }
}

/// AETHERWORKERS3 (SR129): the simple `error` event a SharedWorker object gets when it cannot connect.
fn shared_fail(doc: u64, object: u64, rule: &str, url: &str, why: &str) {
    crate::ledger::record_js(&format!("sharedworker-{rule}:{}", super::clip(url, 48)));
    super::broadcast::post(doc, "sharedworker-error", json!({ "id": object, "message": why }).to_string());
}

/// AETHERWORKERS3 (SR129): `__worker('shared', url, type, name, navigatorJson, insidePortId, outsidePortId)` →
/// the SharedWorker object's id. HTML §10.2.6.4 on the page thread: the URL parsed against the document's base
/// (a failure throws SyntaxError), same origin with the document or a `data:` URL, CSP `worker-src` for a
/// `data:` URL here (an http(s) URL in the fetch's precheck on the worker thread, destination `sharedworker`);
/// then `workers::shared::connect` with the document's storage key, request context and the shipped inside
/// port. A refusal is a simple `error` event at the object (and the inside port closes), never an exception.
fn shared_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let input = str_arg(vm, ctx, 1)?;
    let kind = if str_arg(vm, ctx, 2)? == "module" { crate::workers::dedicated::Kind::Module } else { crate::workers::dedicated::Kind::Classic };
    let name = str_arg(vm, ctx, 3)?;
    let navigator = str_arg(vm, ctx, 4)?;
    let inside = id_arg(vm, ctx, 5)?;
    let outside = id_arg(vm, ctx, 6)?;
    if super::ports::carry(&inside.to_string(), None).is_empty() || !super::ports::is_mine(outside) {
        return vm.throw_type("Illegal invocation"); // SR1770: not a channel this realm made
    }
    if crate::workers::dedicated::creator().is_some() {
        crate::js::ports::close(inside);
        return vm.throw_type("SharedWorker is not exposed in a worker.");
    }
    let doc = super::broadcast::doc();
    let base = crate::frame_identity::base_of(super::page_url());
    let Ok(url) = html_core::url::Url::parse(&base).and_then(|b| b.join(&input)).map(|u| u.to_string()) else {
        crate::js::ports::close(inside);
        return idl::throw_dom(vm, "SyntaxError", &format!("Failed to construct 'SharedWorker': The URL '{input}' is invalid."));
    };
    let object = crate::workers::dedicated::next_id();
    use crate::security::origin::Origin;
    let me = crate::frame_identity::origin_of(&base);
    if !url.starts_with("data:") && !me.same_origin(&Origin::of(&url)) {
        let msg = format!("Failed to construct 'SharedWorker': Script at '{url}' cannot be accessed from origin '{}'.", me.serialize());
        crate::security::refuse("sharedworker-same-origin", &url, &msg);
        crate::js::ports::close(inside);
        shared_fail(doc, object, "refused", &url, &msg);
        return Ok(num(object as f64));
    }
    let mut rctx = super::host::worker_request_context();
    rctx.destination = "sharedworker".into();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        if let Err(e) = rctx.check_hop(&url, false) {
            crate::security::drain();
            crate::js::ports::close(inside);
            shared_fail(doc, object, "refused", &url, &script_failure_message(&url, &e));
            return Ok(num(object as f64));
        }
    }
    let key = crate::storage::page_storage_key();
    let c = crate::workers::shared::Connect {
        match_key: key.clone().unwrap_or_else(|| format!("opaque:{doc}")),
        storage_key: key.unwrap_or_default(),
        url: url.clone(),
        name,
        kind,
        doc,
        object,
        inside_port: inside,
        outside_port: outside,
        navigator,
        secure: crate::storage::page_is_secure(),
        ctx: rctx,
    };
    if let Err(why) = crate::workers::shared::connect(c) {
        crate::js::ports::close(inside);
        shared_fail(doc, object, "connect-failed", &url, &why);
    }
    Ok(num(object as f64))
}

/// Installs `Worker` (after `js::ports`, whose transfer helpers it uses).
pub fn install(vm: &mut Vm) {
    let g = vm.realm().global;
    let fo = vm.make_native("__worker", 5, worker_native as NativeFn, false);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__worker"), Prop::data(Value::Object(fo), WC));
    if let Err(e) = vm.run_script_str(PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("worker-prelude-failed:{}", super::clip(&m, 64)));
        eprintln!("[aether] worker prelude failed: {m}");
    }
}

const PRELUDE: &str = r#"
(function () {
    var hide = function (name, v) {
        Object.defineProperty(globalThis, name, { value: v, writable: true, configurable: true, enumerable: false });
    };
    var ST = new WeakMap(), BY_ID = new Map();
    var st = function (o) {
        var s = (o !== null && typeof o === 'object') ? ST.get(o) : undefined;
        if (s === undefined) { throw new TypeError('Illegal invocation'); }
        return s;
    };
    var navSnapshot = function () {
        var n = globalThis.navigator || {};
        try {
            return JSON.stringify({ userAgent: n.userAgent, appName: n.appName, appVersion: n.appVersion, platform: n.platform,
                language: n.language, languages: n.languages ? Array.from(n.languages) : undefined, hardwareConcurrency: n.hardwareConcurrency });
        } catch (e) { return '{}'; }
    };
    class Worker extends EventTarget {
        constructor(url, options) {
            if (arguments.length < 1) { throw new TypeError("Failed to construct 'Worker': 1 argument required, but only 0 present."); }
            var o = options === undefined || options === null ? {} : options;
            if (typeof o !== 'object' && typeof o !== 'function') {
                throw new TypeError("Failed to construct 'Worker': The provided value is not of type 'WorkerOptions'.");
            }
            var type = o.type === undefined ? 'classic' : String(o.type);
            if (type !== 'classic' && type !== 'module') {
                throw new TypeError("Failed to construct 'Worker': Failed to read the 'type' property from 'WorkerOptions': The provided value '" + type + "' is not a valid enum value of type WorkerType.");
            }
            if (o.credentials !== undefined && ['omit', 'same-origin', 'include'].indexOf(String(o.credentials)) < 0) {
                throw new TypeError("Failed to construct 'Worker': The provided value '" + o.credentials + "' is not a valid enum value of type RequestCredentials.");
            }
            var name = o.name === undefined ? '' : String(o.name);
            super();
            var id = __worker('spawn', String(url), type, name, navSnapshot());
            ST.set(this, { id: id, terminated: false });
            BY_ID.set(id, this);
        }
        postMessage(message, transfer) {
            var s = st(this);
            if (arguments.length < 1) { throw new TypeError("Failed to execute 'postMessage' on 'Worker': 1 argument required, but only 0 present."); }
            var pkt = __msg_pack(message, __msg_xfer(transfer, 'Worker'));
            if (s.terminated) { return; }
            __worker('post', s.id, pkt.data, pkt.ports);
        }
        terminate() {
            var s = st(this);
            if (s.terminated) { return; }
            s.terminated = true;
            BY_ID.delete(s.id);
            __worker('terminate', s.id);
        }
    }
    __net_handlers(Worker.prototype, ['message', 'messageerror', 'error']);
    Object.defineProperty(Worker.prototype, Symbol.toStringTag, { value: 'Worker', configurable: true });
    hide('Worker', Worker);

    // AETHERWORKERS3 (SR129): SharedWorker (HTML §10.2.6.4), [Exposed=Window] — a document realm only (a worker
    // realm runs this prelude too, and has `__w_post`).
    if (typeof __w_post !== 'function') {
        var SST = new WeakMap(), SBY_ID = new Map();
        class SharedWorker extends EventTarget {
            constructor(url, options) {
                if (arguments.length < 1) { throw new TypeError("Failed to construct 'SharedWorker': 1 argument required, but only 0 present."); }
                // (DOMString or WorkerOptions) options = {}: an object (or null) is the dictionary, anything else its name.
                var o = options === undefined ? {} : options;
                var name = '', type = 'classic';
                if (o === null || typeof o === 'object' || typeof o === 'function') {
                    o = o || {};
                    type = o.type === undefined ? 'classic' : String(o.type);
                    if (type !== 'classic' && type !== 'module') {
                        throw new TypeError("Failed to construct 'SharedWorker': Failed to read the 'type' property from 'WorkerOptions': The provided value '" + type + "' is not a valid enum value of type WorkerType.");
                    }
                    if (o.credentials !== undefined && ['omit', 'same-origin', 'include'].indexOf(String(o.credentials)) < 0) {
                        throw new TypeError("Failed to construct 'SharedWorker': The provided value '" + o.credentials + "' is not a valid enum value of type RequestCredentials.");
                    }
                    name = o.name === undefined ? '' : String(o.name);
                } else {
                    name = String(o);
                }
                var href = String(url);
                super();
                var ch = new MessageChannel();
                var outside = ch.port1;
                var inside = __msg_pack(null, [ch.port2]).ports;
                var id = __worker('shared', href, type, name, navSnapshot(), inside, __port_id(outside));
                SST.set(this, { id: id, port: outside });
                SBY_ID.set(id, this);
            }
            get port() {
                var s = (this !== null && typeof this === 'object') ? SST.get(this) : undefined;
                if (s === undefined) { throw new TypeError('Illegal invocation'); }
                return s.port;
            }
        }
        __net_handlers(SharedWorker.prototype, ['error']);
        Object.defineProperty(SharedWorker.prototype, Symbol.toStringTag, { value: 'SharedWorker', configurable: true });
        hide('SharedWorker', SharedWorker);
        __inbox_on('sharedworker-error', function (m) {
            var w = SBY_ID.get(m.id);
            if (!w) { return; }
            console.error(m.message);
            __net_fire(w, 'Event', 'error', undefined);
        });
    }
    __inbox_on('worker-message', function (m) {
        var w = BY_ID.get(m.id);
        if (!w) { return; }
        __msg_dispatch(w, m.data, m.ports);
    });
    __inbox_on('worker-error', function (m) {
        var w = BY_ID.get(m.id);
        if (!w) { return; }
        if (m.simple) {
            console.error(m.message);
            __net_fire(w, 'Event', 'error', undefined);
            return;
        }
        // HTML §10.2.5 (AETHERWORKERS2, SR125): a cancelable ErrorEvent at the Worker; not canceled, the error is
        // reported again in the global the Worker object lives in — one level up: the Window (then the console),
        // or, for a nested worker, the parent worker's global and on to its own owner.
        var init = { message: m.message, filename: m.filename, lineno: m.lineno, colno: m.colno };
        if (!__net_fire(w, 'ErrorEvent', 'error', init, true)) { return; }
        if (typeof __w_forward_error === 'function') {
            if (__w_error(m.message, m.filename, m.lineno, m.colno, null)) { __w_forward_error(m.message, m.filename, m.lineno, m.colno); }
            return;
        }
        if (__net_fire(globalThis, 'ErrorEvent', 'error', init, true)) {
            console.error(m.message + ' (worker ' + m.filename + ':' + m.lineno + ')');
        }
    });
})();
"#;
