//! AETHERWORKERS (LEDGER SR123): `MessageChannel` / `MessagePort` (HTML §9.4.5) as a real task source, and the
//! transfer half of `postMessage` every messaging binding shares.
//!
//! CHARTER: Aether — binding (the realm-facing half of the port registry; both the page realm and a dedicated
//! worker's realm install it — `workers::dedicated` runs the same prelude).
//!
//! # The registry
//! A port is a process-wide id. [`reg`] holds, per id, its entangled peer and its OWNER — the document (page
//! realm, by `js::broadcast` inbox serial), the dedicated worker (by worker id), or `Transit` while a message
//! carrying it is in flight. `port.postMessage` serializes on the sender's realm and hands the text to
//! `__port('post')`, which looks up the PEER's owner under the registry lock and queues one task there: a
//! document gets an inbox message (`port-message`, run by `broadcast::poll` from `Engine::tick` and the
//! event-loop drivers), a worker gets a `Cmd::Port` on its thread's channel. A peer in transit buffers the
//! message in its entry; the realm that deserializes the carrying message ADOPTS the port (`__port('adopt')`),
//! which re-owns it and flushes that buffer, in order, to the new owner's queue — so messages posted while the
//! port was moving arrive before the ones posted after. Shipping a port moves the messages its old realm had
//! received but not yet dispatched (a port not yet started) into the same buffer. `close()` disentangles both
//! ends; a document or worker that goes away disentangles every port it owned ([`owner_gone`]).
//!
//! # The realm half (`PRELUDE`)
//! `MessagePort` (an EventTarget; `postMessage(message, transfer)`, `start()`, `close()`, `onmessage` —
//! setting it implicitly starts the port — and `onmessageerror`) keeps a port message queue that holds
//! messages until `start()`; each queued message is dispatched as its own task (a zero-delay timer, so the
//! microtask checkpoint runs between them). `MessageChannel` mints an entangled pair. `__msg_pack(message,
//! transfer)` is the "StructuredSerializeWithTransfer" every messaging binding calls (MessagePort, Worker,
//! the worker global): it validates the transfer list (ArrayBuffers and MessagePorts; a duplicate, a detached
//! buffer or an already shipped port throws DataCloneError), serializes through `js::broadcast`'s serializer
//! with each transferred port as an index into the message's port list, then ships the ports and detaches the
//! buffers. `__msg_fire` dispatches a MessageEvent with its `ports`: in the page through `js::net`'s trusted
//! `__net_fire`, whose MessageEvent init carries a `ports` member (a frozen array — `events.rs`'s
//! MessageEventInit has it since AETHERWORKERS2, SR125, so `new MessageEvent(type, { ports })` from script
//! carries its ports too and the per-dispatch stash is gone), in a worker through that realm's own
//! MessageEvent.
//!
//! # AETHERWORKERS3 (SR129)
//! - Transfer of ImageBitmap (closed on the sender) and OffscreenCanvas (detached: width/height 0,
//!   `getContext` / `transferToImageBitmap` throw InvalidStateError; one with a rendering context throws
//!   InvalidStateError) beside ArrayBuffer and MessagePort; `js::broadcast`'s serializer carries the bitmap's
//!   pixels and the canvas's size. A ReadableStream in a transfer list is a named DataCloneError.
//!   `structuredClone(value, { transfer })` runs this same pack.
//! - Port garbage collection (HTML §9.4.6), see the prelude's REG: a local pair holds itself, a port whose
//!   peer is elsewhere or in transit is held by the global, an unentangled one by nothing; the realm's
//!   FinalizationRegistry closes a collected port here (`collected`), and a port whose peer goes hears it
//!   (`port-unentangled`, [`notify_unentangled`]). Page-realm ports stay rooted by `js::events`'s
//!   EventTarget constructor (`other_targets`), so this collects worker-realm ports.
//! - A shared worker's client port closing ends its client ([`close`] → `workers::shared::port_closed`).

use super::idl::{arg, num};
use js_core::vm::*;
use serde_json::json;
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Where a port's messages go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A document's realm (its `js::broadcast` inbox serial).
    Doc(u64),
    /// A dedicated worker's realm (its worker id).
    Worker(u64),
    /// Inside a message in flight: the port's messages wait in its entry.
    Transit,
}

struct Ent {
    peer: Option<u64>,
    owner: Owner,
    /// AETHER-PORT-LOST (LEDGER SR2052): HTML 9.4.4, the port message queue: (serialized data, comma-separated port ids), of the port
    /// and not of the realm that has it. The realm is told that there is something and takes it from here; what it did not take
    /// goes with the port.
    pending: VecDeque<(String, String)>,
    /// AETHER-ID-OWNER (SR1770), in transit only: the realm that shipped it, until a message of that realm carries it.
    by: Option<Owner>,
    /// AETHER-ID-OWNER (SR1770), in transit only: the realm the message that carries it is for. No other may adopt it.
    to: Option<Owner>,
}

fn reg() -> MutexGuard<'static, HashMap<u64, Ent>> {
    static R: OnceLock<Mutex<HashMap<u64, Ent>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner())
}

static NEXT: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Set on a dedicated worker's thread: the realm that owns ports minted or adopted here.
    static WORKER: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Marks the current thread as dedicated worker `id`'s (its realm owns the ports it mints and adopts).
pub fn set_worker_owner(id: Option<u64>) {
    WORKER.with(|w| w.set(id));
}

/// AETHER-ID-OWNER (SR1770): port ids are counted up and script can call `__port`, so an id proves nothing: every operation
/// asks whose port it is. A message being sent from this realm to `to` (None: not known yet, its port is itself in transit)
/// carries `csv`: the ids this realm did ship, now bound for `to`; any other id is left out.
fn carry_in(r: &mut HashMap<u64, Ent>, csv: &str, to: Option<Owner>) -> String {
    let me = here();
    pass(r, csv, |e| e.by == Some(me), |e| (e.by, e.to) = (None, to))
}

/// The ids of `csv` in transit that `may` pass, each changed by `f`.
fn pass(r: &mut HashMap<u64, Ent>, csv: &str, may: impl Fn(&Ent) -> bool, f: impl Fn(&mut Ent)) -> String {
    let mut ids: Vec<&str> = Vec::new();
    for x in csv.split(',') {
        let Some(e) = x.parse().ok().and_then(|id: u64| r.get_mut(&id)) else { continue };
        if e.owner == Owner::Transit && may(e) {
            f(e);
            ids.push(x);
        }
    }
    ids.join(",")
}

/// [`carry_in`] for a message that does not go by a port (a worker's, a window's).
pub fn carry(csv: &str, to: Option<Owner>) -> String {
    if csv.is_empty() { String::new() } else { carry_in(&mut reg(), csv, to) }
}

/// The ids of a message carried `from` one address, now for another (it got its receiver, or goes on in a port's backlog).
fn bind_in(r: &mut HashMap<u64, Ent>, csv: &str, from: Option<Owner>, to: Option<Owner>) -> String {
    pass(r, csv, |e| e.by.is_none() && e.to == from, |e| e.to = to)
}

/// The ports of a message that came by a road of the engine's own are for the realm that reads it (SR1743).
pub fn arrive(csv: &str) -> String {
    if csv.is_empty() { String::new() } else { bind_in(&mut reg(), csv, None, Some(here())) }
}

/// A carried port that is for worker or document `to` (a shared worker's client port: which worker is known last).
pub fn bind(id: u64, to: Owner) {
    pass(&mut reg(), &id.to_string(), |e| e.by.is_none(), |e| e.to = Some(to));
}

pub(super) fn is_mine(id: u64) -> bool {
    reg().get(&id).is_some_and(|e| e.owner == here())
}

/// The owner a port minted or adopted on this thread gets.
pub fn here() -> Owner {
    match WORKER.with(Cell::get) {
        Some(w) => Owner::Worker(w),
        None => Owner::Doc(super::broadcast::doc()),
    }
}

/// Tells `owner` that there is one more message for `port` (a port in transit has nobody to tell: who adopts it is told).
fn tell(owner: Owner, port: u64) {
    match owner {
        Owner::Doc(d) => {
            super::broadcast::post(d, "port-message", json!({ "port": port }).to_string());
        }
        Owner::Worker(w) => {
            crate::workers::dedicated::deliver_port(w, port);
        }
        Owner::Transit => {}
    }
}

/// AETHERWORKERS3 (SR129): removes `id` from the registry (the caller holds the lock) and disentangles its peer;
/// answers (whether it was there, the peer that lost its partner and that peer's owner).
fn unlink(r: &mut HashMap<u64, Ent>, id: u64) -> (bool, Option<(u64, Owner)>) {
    let Some(e) = r.remove(&id) else { return (false, None) };
    let mut lost = None;
    if let Some(pid) = e.peer {
        if let Some(p) = r.get_mut(&pid) {
            p.peer = None;
            lost = Some((pid, p.owner));
        }
    }
    (true, lost)
}

/// AETHERWORKERS3 (SR129): tells the realm owning `port` that its peer is gone (HTML §9.4.6: an unentangled port
/// is no longer kept alive by its peer), so that realm's collector may close it when nothing else holds it.
fn notify_unentangled(port: u64, owner: Owner) {
    let payload = json!({ "port": port }).to_string();
    match owner {
        Owner::Doc(d) => {
            super::broadcast::post(d, "port-unentangled", payload);
        }
        Owner::Worker(w) => {
            crate::workers::dedicated::deliver_inbox(w, "port-unentangled", payload);
        }
        // Adopted later: `adopt` answers 0 for its peer.
        Owner::Transit => {}
    }
}

/// Disentangles every port `owner` held (a document retired, a worker ended).
pub fn owner_gone(owner: Owner) {
    let (gone, lost): (Vec<u64>, Vec<(u64, Owner)>) = {
        let mut r = reg();
        let gone: Vec<u64> = r.iter().filter(|(_, e)| e.owner == owner).map(|(id, _)| *id).collect();
        let mut lost = Vec::new();
        for id in &gone {
            if let (_, Some(l)) = unlink(&mut r, *id) {
                lost.push(l);
            }
        }
        (gone, lost)
    };
    // AETHERWORKERS3 (SR129): outside the registry lock — a shared worker whose last client port this was ends,
    // and the surviving peers' realms hear that they are unentangled.
    for id in gone {
        crate::workers::shared::port_closed(id);
    }
    for (port, o) in lost {
        if o != owner {
            notify_unentangled(port, o);
        }
    }
}

/// AETHERWORKERS3 (SR129): closes port `id` from the engine side (both ends disentangle) — a shared worker
/// connection that failed closes the inside port it had shipped.
pub fn close(id: u64) {
    let (removed, lost) = unlink(&mut reg(), id);
    if removed {
        crate::workers::shared::port_closed(id);
    }
    if let Some((port, owner)) = lost {
        notify_unentangled(port, owner);
    }
}

/// AETHERWORKERS3 (SR129): how many registered ports `owner` holds (host tests observe port collection).
pub fn owned_by(owner: Owner) -> usize {
    reg().values().filter(|e| e.owner == owner).count()
}

/// `broadcast::retire`'s hook: the document's ports disentangle.
pub fn doc_gone(doc: u64) {
    owner_gone(Owner::Doc(doc));
}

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

/// `__port(op, …)`: `pair()` → `[a, b]`; `post(id, data, ports)`; `take(id)` → `[data, ports]` or null; `ship(id, backlogJson)`; `adopt(id)`;
/// `close(id)`.
fn port_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let op = str_arg(vm, ctx, 0)?;
    match op.as_str() {
        "pair" => {
            let a = NEXT.fetch_add(2, Ordering::Relaxed) + 1;
            let b = a + 1;
            let owner = here();
            {
                let mut r = reg();
                r.insert(a, Ent { peer: Some(b), owner, pending: VecDeque::new(), by: None, to: None });
                r.insert(b, Ent { peer: Some(a), owner, pending: VecDeque::new(), by: None, to: None });
            }
            let arr = vm.new_array(vec![num(a as f64), num(b as f64)]);
            Ok(Value::Object(arr))
        }
        "post" => {
            let id = id_arg(vm, ctx, 1)?;
            let data = str_arg(vm, ctx, 2)?;
            let ports = str_arg(vm, ctx, 3)?;
            let mut r = reg();
            let Some(peer) = r.get(&id).filter(|e| e.owner == here()).and_then(|e| e.peer) else { return Ok(Value::Undefined) };
            // Whom it will reach is known when it is taken.
            let ports = carry_in(&mut r, &ports, None);
            let Some(pe) = r.get_mut(&peer) else { return Ok(Value::Undefined) };
            pe.pending.push_back((data, ports));
            tell(pe.owner, peer);
            Ok(Value::Undefined)
        }
        "take" => {
            let id = id_arg(vm, ctx, 1)?;
            let taken = {
                let mut r = reg();
                let next = r.get_mut(&id).filter(|e| e.owner == here()).and_then(|e| e.pending.pop_front());
                next.map(|(data, ports)| { let ports = bind_in(&mut r, &ports, None, Some(here())); (data, ports) })
            };
            let Some((data, ports)) = taken else { return Ok(Value::Null) };
            let (data, ports) = (super::idl::s(&data), super::idl::s(&ports));
            Ok(Value::Object(vm.new_array(vec![data, ports])))
        }
        "ship" => {
            let id = id_arg(vm, ctx, 1)?;
            let backlog = str_arg(vm, ctx, 2)?;
            let backlog: Vec<(String, String)> = serde_json::from_str::<Vec<(String, String)>>(&backlog).unwrap_or_default();
            let mut r = reg();
            let backlog: Vec<(String, String)> = backlog.into_iter().map(|(d, p)| { let p = bind_in(&mut r, &p, Some(here()), None); (d, p) }).collect();
            if let Some(e) = r.get_mut(&id).filter(|e| e.owner == here()) {
                (e.owner, e.by, e.to) = (Owner::Transit, Some(here()), None);
                let later = std::mem::take(&mut e.pending);
                e.pending = backlog.into();
                e.pending.extend(later);
            }
            Ok(Value::Undefined)
        }
        "adopt" => {
            // AETHERWORKERS3 (SR129): answers the port's peer id (0: unentangled), so the adopting realm knows
            // whether the pair is local to it (collectable together) or spans realms (held by the global).
            let id = id_arg(vm, ctx, 1)?;
            let owner = here();
            let mut r = reg();
            let mut peer = 0u64;
            if let Some(e) = r.get_mut(&id).filter(|e| e.owner == Owner::Transit && (e.to == Some(owner) || e.by == Some(owner))) {
                (e.owner, e.by, e.to) = (owner, None, None);
                peer = e.peer.unwrap_or(0);
                (0..e.pending.len()).for_each(|_| tell(owner, id));
            }
            Ok(num(peer as f64))
        }
        // AETHERWORKERS3 (SR129): the realm's collector found port `id` unreachable (its FinalizationRegistry
        // callback): it closes as `close()` would.
        "collected" => {
            let id = id_arg(vm, ctx, 1)?;
            if is_mine(id) {
                close(id);
            }
            Ok(Value::Undefined)
        }
        // AETHERWORKERS3 (SR129): how many registered ports this realm owns.
        "live" => Ok(num(owned_by(here()) as f64)),
        "close" => {
            let id = id_arg(vm, ctx, 1)?;
            if is_mine(id) {
                close(id);
            }
            Ok(Value::Undefined)
        }
        _ => vm.throw_type("__port: unknown operation"),
    }
}

/// Registers `__port` and runs the prelude in `vm`'s realm. The realm must already have `EventTarget`,
/// `DOMException`, `__net_handlers`, the serializer (`js::broadcast::SERIALIZE`) and timers; the page realm
/// also has `__net_fire` and `__inbox_on`, a worker realm its own `MessageEvent`.
pub fn install_into(vm: &mut Vm) {
    let g = vm.realm().global;
    let fo = vm.make_native("__port", 4, port_native as NativeFn, false);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__port"), Prop::data(Value::Object(fo), WC));
    if let Err(e) = vm.run_script_str(PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("ports-prelude-failed:{}", super::clip(&m, 64)));
        eprintln!("[aether] ports prelude failed: {m}");
    }
}

/// The page's install (after `js::broadcast`, which provides the serializer and the inbox).
pub fn install(vm: &mut Vm) {
    install_into(vm);
}

/// MessagePort, MessageChannel and the shared transfer helpers.
pub const PRELUDE: &str = r#"
(function () {
    var hide = function (name, v) {
        Object.defineProperty(globalThis, name, { value: v, writable: true, configurable: true, enumerable: false });
    };
    var PAGE = typeof __net_fire === 'function';
    var TOKEN = {};
    var ST = new WeakMap(), BY_ID = new Map(), CH = new WeakMap();
    // ---- AETHERWORKERS3 (SR129): ports and garbage collection (HTML §9.4.6). A port whose entangled peer lives in
    // this realm is held by that peer (`s.peer`, a strong edge in the ST ephemeron): the pair is collected
    // together when neither is reachable. A port whose peer is in another realm or in transit is held by the
    // global ("as if the relevant global object has a strong reference": BY_ID holds it). An unentangled port
    // is held by nothing. BY_ID otherwise holds a WeakRef; the FinalizationRegistry closes a collected port in
    // the registry (`__port('collected')`). Page-realm ports are rooted by js/events.rs's EventTarget
    // constructor (`other_targets`), so in practice this collects worker-realm ports.
    var REG = (typeof FinalizationRegistry === 'function' && typeof WeakRef === 'function')
        ? new FinalizationRegistry(function (id) { __port('collected', id); }) : null;
    var holdStrong = function (p, s) { BY_ID.set(s.id, { w: null, s: p }); };
    var holdWeak = function (p, s) { BY_ID.set(s.id, REG === null ? { w: null, s: p } : { w: new WeakRef(p), s: null }); };
    var portOf = function (id) {
        var e = BY_ID.get(Number(id));
        if (!e) { return undefined; }
        return e.s || e.w.deref();
    };
    var unpair = function (s) {
        var q = s.peer;
        if (!q) { return; }
        s.peer = null;
        var qs = ST.get(q);
        qs.peer = null;
        if (!qs.closed && !qs.shipped) { holdStrong(q, qs); }
    };
    // ---- AETHERWORKERS3 (SR129): OffscreenCanvas transfer state (HTML §4.12.5.3.2): a canvas with a rendering
    // context cannot be transferred; a transferred (detached) one has no bitmap and refuses getContext.
    var OCX = new WeakSet(), DET = new WeakSet();
    if (typeof OffscreenCanvas === 'function') {
        (function () {
            var P = OffscreenCanvas.prototype;
            var gd = Object.getOwnPropertyDescriptor(P, 'getContext');
            var td = Object.getOwnPropertyDescriptor(P, 'transferToImageBitmap');
            if (gd && typeof gd.value === 'function') {
                var gc = gd.value;
                Object.defineProperty(P, 'getContext', { value: function getContext(contextId) {
                    if (DET.has(this)) { throw new DOMException("Failed to execute 'getContext' on 'OffscreenCanvas': Cannot get a context from a detached OffscreenCanvas.", 'InvalidStateError'); }
                    var c = gc.apply(this, arguments);
                    if (c !== null && c !== undefined) { OCX.add(this); }
                    return c;
                }, writable: gd.writable, enumerable: gd.enumerable, configurable: gd.configurable });
            }
            if (td && typeof td.value === 'function') {
                var tb = td.value;
                Object.defineProperty(P, 'transferToImageBitmap', { value: function transferToImageBitmap() {
                    if (DET.has(this)) { throw new DOMException("Failed to execute 'transferToImageBitmap' on 'OffscreenCanvas': Cannot transfer an ImageBitmap from a detached OffscreenCanvas.", 'InvalidStateError'); }
                    return tb.apply(this, arguments);
                }, writable: td.writable, enumerable: td.enumerable, configurable: td.configurable });
            }
        })();
    }
    var EMPTY = Object.freeze([]);
    var dce = function (m) { return new DOMException(m, 'DataCloneError'); };
    var tagOf = function (x) { return Object.prototype.toString.call(x).slice(8, -1); };
    var st = function (o) {
        var s = (o !== null && typeof o === 'object') ? ST.get(o) : undefined;
        if (s === undefined) { throw new TypeError('Illegal invocation'); }
        return s;
    };

    // ---- the MessageEvent a message task fires (with its ports)
    var fireMsg = function (t, type, data, origin, ports) {
        if (PAGE) {
            return __net_fire(t, 'MessageEvent', type, { data: data, origin: origin, ports: ports.length ? Object.freeze(ports.slice()) : EMPTY });
        }
        var e = new MessageEvent(type, { data: data, origin: origin, ports: ports });
        if (typeof __w_trust === 'function') { __w_trust(e); }
        return t.dispatchEvent(e);
    };
    // Kept for callers that registered it before the stash went (a no-op listener).
    var stash = function () {};

    // ---- StructuredSerializeWithTransfer (HTML §2.7.6) for every messaging binding
    var xferList = function (t, iface) {
        if (t === undefined || t === null) { return []; }
        if (typeof t !== 'object' && typeof t !== 'function') {
            throw new TypeError("Failed to execute 'postMessage' on '" + iface + "': The provided value is not of type '(sequence<object> or StructuredSerializeOptions)'.");
        }
        if (typeof t[Symbol.iterator] === 'function') { return Array.from(t); }
        return t.transfer === undefined ? [] : Array.from(t.transfer);
    };
    var pack = function (message, list) {
        var xp = new Map(), bufs = [], bmps = [], ocs = new Set();
        list.forEach(function (x, i) {
            if (x instanceof MessagePort) {
                if (xp.has(x)) { throw dce('Port at index ' + i + ' is a duplicate of an earlier port.'); }
                if (ST.get(x).shipped) { throw dce('Port at index ' + i + ' is already neutered.'); }
                xp.set(x, xp.size);
            } else if (tagOf(x) === 'ArrayBuffer') {
                if (bufs.indexOf(x) >= 0) { throw dce('ArrayBuffer at index ' + i + ' is a duplicate of an earlier ArrayBuffer.'); }
                if (typeof x.detached === 'boolean' && x.detached) { throw dce('ArrayBuffer at index ' + i + ' is already detached.'); }
                bufs.push(x);
            } else if (typeof ImageBitmap === 'function' && x instanceof ImageBitmap) {
                // AETHERWORKERS3 (SR129): HTML §4.12.5.3.4 ImageBitmap transfer steps (the source is closed after).
                if (bmps.indexOf(x) >= 0) { throw dce('ImageBitmap at index ' + i + ' is a duplicate of an earlier ImageBitmap.'); }
                if (!(x.width > 0 && x.height > 0)) { throw dce('ImageBitmap at index ' + i + ' is already detached.'); }
                bmps.push(x);
            } else if (typeof OffscreenCanvas === 'function' && x instanceof OffscreenCanvas) {
                // AETHERWORKERS3 (SR129): HTML §4.12.5.3.2 OffscreenCanvas transfer steps.
                if (ocs.has(x)) { throw dce('OffscreenCanvas at index ' + i + ' is a duplicate of an earlier OffscreenCanvas.'); }
                if (DET.has(x)) { throw dce('OffscreenCanvas at index ' + i + ' is already detached.'); }
                if (OCX.has(x)) { throw new DOMException('OffscreenCanvas at index ' + i + ' could not be transferred because it has a rendering context.', 'InvalidStateError'); }
                ocs.add(x);
            } else if (typeof ReadableStream === 'function' && x instanceof ReadableStream) {
                // AETHERWORKERS3 (SR129): refused by name — see the evidence table (transferable streams).
                throw dce('ReadableStream at index ' + i + ' could not be transferred: transferable streams are not supported.');
            } else {
                throw dce('Value at index ' + i + ' does not have a transferable type.');
            }
        });
        var text = __sc_ser(message, xp, ocs);
        var ids = [];
        xp.forEach(function (i, p) {
            var s = ST.get(p);
            s.shipped = true;
            s.closed = true;
            BY_ID.delete(s.id);
            if (REG !== null) { REG.unregister(p); }
            unpair(s);
            ids[i] = s.id;
            // What this realm received but has not dispatched travels with the port.
            __port('ship', s.id, JSON.stringify(s.q));
            s.q = [];
        });
        bufs.forEach(function (b) { ArrayBuffer.prototype.transfer.call(b, 0); });
        bmps.forEach(function (b) { b.close(); });
        ocs.forEach(function (c) { DET.add(c); c.width = 0; c.height = 0; });
        return { data: text, ports: ids.join(',') };
    };
    var adoptAll = function (csv) {
        if (!csv) { return []; }
        return String(csv).split(',').map(function (x) {
            var id = Number(x);
            var p = new MessagePort(TOKEN, id);
            var peer = Number(__port('adopt', id));
            var s = ST.get(p);
            var q = peer ? portOf(peer) : undefined;
            if (!peer) {
                holdWeak(p, s);
            } else if (q !== undefined && !ST.get(q).shipped && !ST.get(q).closed) {
                // Both ends now live in this realm: they hold each other.
                s.peer = q;
                ST.get(q).peer = p;
                holdWeak(p, s);
                holdWeak(q, ST.get(q));
            }
            return p;
        });
    };
    // One message task at its target: the ports adopted, the data deserialized (messageerror on failure).
    var dispatch = function (target, text, csv) {
        var ports = adoptAll(csv);
        var data;
        try { data = __sc_de(text, ports); }
        catch (e) { fireMsg(target, 'messageerror', null, '', []); return; }
        fireMsg(target, 'message', data, '', ports);
    };

    // ---- MessagePort / MessageChannel
    var drainOne = function (p) {
        var s = ST.get(p);
        s.backlog--;
        if (s.closed || s.q.length === 0) { return; }
        var m = s.q.shift();
        dispatch(p, m[0], m[1]);
    };
    var schedule = function (p, s) {
        while (s.backlog < s.q.length) {
            s.backlog++;
            setTimeout(function () { drainOne(p); }, 0);
        }
    };
    class MessagePort extends EventTarget {
        constructor(token, id) {
            if (token !== TOKEN) { throw new TypeError('Illegal constructor'); }
            super();
            var s = { id: id, started: false, closed: false, shipped: false, q: [], backlog: 0, peer: null };
            ST.set(this, s);
            holdStrong(this, s);
            if (REG !== null) { REG.register(this, id, this); }
        }
        postMessage(message, transfer) {
            var s = st(this);
            if (arguments.length < 1) {
                throw new TypeError("Failed to execute 'postMessage' on 'MessagePort': 1 argument required, but only 0 present.");
            }
            var list = xferList(transfer, 'MessagePort');
            var self = list.indexOf(this);
            if (self >= 0) { throw dce("Failed to execute 'postMessage' on 'MessagePort': Port at index " + self + ' is a source port.'); }
            var pkt = pack(message, list);
            if (s.closed || s.shipped) { return; }
            __port('post', s.id, pkt.data, pkt.ports);
        }
        start() {
            var s = st(this);
            if (s.started || s.shipped) { return; }
            s.started = true;
            schedule(this, s);
        }
        close() {
            var s = st(this);
            if (s.closed) { return; }
            s.closed = true;
            s.q = [];
            BY_ID.delete(s.id);
            if (REG !== null) { REG.unregister(this); }
            // The surviving local peer is unentangled: nothing holds it any more but script.
            var q = s.peer;
            if (q) { s.peer = null; ST.get(q).peer = null; holdWeak(q, ST.get(q)); }
            __port('close', s.id);
        }
    }
    __net_handlers(MessagePort.prototype, ['message', 'messageerror']);
    (function () {
        // HTML §9.4.5: the first set of `onmessage` enables the port message queue (an implicit start()).
        var d = Object.getOwnPropertyDescriptor(MessagePort.prototype, 'onmessage');
        Object.defineProperty(MessagePort.prototype, 'onmessage', {
            configurable: true, enumerable: true, get: d.get,
            set: function (f) { d.set.call(this, f); this.start(); },
        });
    })();
    Object.defineProperty(MessagePort.prototype, Symbol.toStringTag, { value: 'MessagePort', configurable: true });
    class MessageChannel {
        constructor() {
            var ids = __port('pair');
            var a = new MessagePort(TOKEN, ids[0]), b = new MessagePort(TOKEN, ids[1]);
            var sa = ST.get(a), sb = ST.get(b);
            sa.peer = b;
            sb.peer = a;
            holdWeak(a, sa);
            holdWeak(b, sb);
            CH.set(this, [a, b]);
        }
        get port1() { var c = CH.get(this); if (!c) { throw new TypeError('Illegal invocation'); } return c[0]; }
        get port2() { var c = CH.get(this); if (!c) { throw new TypeError('Illegal invocation'); } return c[1]; }
    }
    Object.defineProperty(MessageChannel.prototype, Symbol.toStringTag, { value: 'MessageChannel', configurable: true });
    hide('MessagePort', MessagePort);
    hide('MessageChannel', MessageChannel);

    // There is a message for port `id` (inbox / worker command): it is taken from the port's own queue, so a port that went on
    // meanwhile has it still (SR2052). Kept here until the port is started, dispatched as its own task after any backlog.
    hide('__port_deliver', function (id) {
        var p = portOf(id);
        if (!p) { return; }
        var s = ST.get(p);
        if (s.closed) { return; }
        var m = __port('take', id);
        if (m === null) { return; }
        var text = m[0], csv = m[1];
        if (s.started && s.q.length === 0) { dispatch(p, text, csv); return; }
        s.q.push([text, csv]);
        if (s.started) { schedule(p, s); }
    });
    hide('__msg_xfer', xferList);
    hide('__msg_pack', pack);
    hide('__msg_fire', fireMsg);
    hide('__msg_stash', stash);
    hide('__msg_dispatch', dispatch);
    // AETHERWORKERS3 (SR129): a shared worker's `connect` adopts its inside port; SharedWorker reads a port's id.
    hide('__msg_adopt', adoptAll);
    hide('__port_id', function (p) { return st(p).id; });
    // AETHERWORKERS3 (SR129): the peer of port `id` is gone (closed, collected, its realm ended): the port is
    // unentangled, held by nothing but script.
    hide('__port_unentangled', function (id) {
        var p = portOf(id);
        if (!p) { return; }
        var s = ST.get(p);
        if (s.closed || s.shipped) { return; }
        if (s.peer) { ST.get(s.peer).peer = null; s.peer = null; }
        holdWeak(p, s);
    });
    // AETHERWORKERS3 (SR129): structuredClone(value, { transfer }) over the same StructuredSerializeWithTransfer
    // as postMessage (HTML §2.7.11): ArrayBuffers, MessagePorts (re-adopted in this realm), ImageBitmaps and
    // OffscreenCanvases move; anything else in the list throws DataCloneError.
    Object.defineProperty(globalThis, 'structuredClone', {
        value: function structuredClone(value, options) {
            if (arguments.length < 1) { throw new TypeError("Failed to execute 'structuredClone': 1 argument required, but only 0 present."); }
            var list = [];
            if (options !== undefined && options !== null) {
                if (typeof options !== 'object' && typeof options !== 'function') {
                    throw new TypeError("Failed to execute 'structuredClone': The provided value is not of type 'StructuredSerializeOptions'.");
                }
                if (options.transfer !== undefined) { list = Array.from(options.transfer); }
            }
            var pkt = pack(value, list);
            return __sc_de(pkt.data, adoptAll(pkt.ports));
        },
        writable: true, configurable: true, enumerable: false,
    });
    if (typeof __inbox_on === 'function') {
        __inbox_on('port-message', function (m) { __port_deliver(m.port); });
        __inbox_on('port-unentangled', function (m) { __port_unentangled(m.port); });
    }
})();
"#;
