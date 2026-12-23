// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! `postMessage` between windows of one engine, and the realm's helpers for it (`js/frames.rs`'s, moved out of it for SR1743).

use super::*;

// =================================================================================================
// postMessage (HTML §9.3.3)
// =================================================================================================

/// `postMessage(message, targetOrigin, transfer)` / `postMessage(message, options)` on context
/// `target`'s window.
pub fn post_message(vm: &mut Vm, ctx: &CallCtx, target: ContextId) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "postMessage")?;
    let message = arg(vm, ctx, 0);
    let a1 = arg(vm, ctx, 1);
    let (target_origin, transfer) = match &a1 {
        Value::Undefined => ("/".to_string(), Value::Undefined),
        Value::Object(_) if !vm.is_callable(&a1) => {
            let to = idl::dict_member(vm, &a1, "targetOrigin")?;
            let tr = idl::dict_member(vm, &a1, "transfer")?;
            (if to.is_undefined() { "/".to_string() } else { string(vm, &to)? }, tr)
        }
        other => {
            let o = other.clone();
            (string(vm, &o)?, arg(vm, ctx, 2))
        }
    };
    let inc = incumbent(vm);
    let wanted = match target_origin.as_str() {
        "*" => None,
        "/" => Some(origin_of(inc)),
        t => match url::Url::parse(t) {
            Ok(u) => Some(tree::url_origin(&u.href())),
            Err(_) => {
                return throw_dom(vm, "SyntaxError", &format!("Failed to execute 'postMessage' on 'Window': Invalid target origin '{t}' in a call to 'postMessage'."));
            }
        },
    };
    // StructuredSerializeWithTransfer: a DataCloneError surfaces here, before the origin check drops
    // the message (as the spec orders it).
    let (data, ports) = match HELPERS.with(Cell::get) {
        Some((clone_fn, _)) => {
            let pair = vm.call(&Value::Object(clone_fn), &Value::Undefined, &[message, transfer])?;
            match pair.as_object() {
                Some(o) => (vm.get(o, &PropertyKey::Index(0))?, vm.get(o, &PropertyKey::Index(1))?),
                None => (Value::Undefined, Value::Undefined),
            }
        }
        None => (message, Value::Undefined),
    };
    if let Some(w) = wanted {
        if !tree::same_origin(&w, &origin_of(target)) {
            return Ok(Value::Undefined);
        }
    }
    let source = window_seen_by(vm, target, inc);
    let origin = tree::display_origin(&origin_of(inc)).to_string();
    let fp = vm.intr().function_proto;
    let f = vm.make_native_with("", 0, deliver_message, false, Some(fp), vec![num(target as f64), data, s(&origin), source, ports]);
    let r = root(vm, Value::Object(f));
    page(|p| p.tasks.push_back(Task::Callback(r)));
    Ok(Value::Undefined)
}

/// The posted message task: a `MessageEvent` at the target window, if it still has a context.
fn deliver_message(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let target = slot_id(vm, ctx);
    let Some(key) = target_key(target) else { return Ok(Value::Undefined) };
    let data = vm.native_slot(ctx.callee, 1);
    let origin = vm.native_slot(ctx.callee, 2);
    let source = vm.native_slot(ctx.callee, 3);
    let ports = vm.native_slot(ctx.callee, 4);
    let init = vm.new_plain_object();
    vm.create_data_property(init, PropertyKey::from_str("data"), data)?;
    vm.create_data_property(init, PropertyKey::from_str("origin"), origin)?;
    vm.create_data_property(init, PropertyKey::from_str("lastEventId"), s(""))?;
    vm.create_data_property(init, PropertyKey::from_str("source"), source)?;
    let e = events::new_event(vm, "MessageEvent", "message", false, false, Some(init));
    let ports = if ports.is_undefined() { Value::Object(vm.new_array(Vec::new())) } else { ports };
    vm.heap.get_mut(e).props.insert(PropertyKey::from_str("ports"), Prop::data(ports, E));
    events::dispatch(vm, e, key);
    Ok(Value::Undefined)
}

/// The top realm's hidden helpers: StructuredSerialize/Deserialize in one pass (same agent, so the
/// serialized form never needs to exist) and the cross-origin WindowProxy subset.
pub(super) const PRELUDE: &str = r#"
(function () {
    var hide = function (name, v) {
        Object.defineProperty(globalThis, name, { value: v, writable: false, enumerable: false, configurable: false });
    };
    var cloneErr = function (what) {
        return new DOMException("Failed to execute 'postMessage' on 'Window': " + what + " could not be cloned.", 'DataCloneError');
    };
    var clone = function (v, transfer) {
        var ports = [];
        var moved = 0;
        if (transfer !== undefined && transfer !== null) {
            if (typeof transfer !== 'object' || typeof transfer[Symbol.iterator] !== 'function') {
                throw new TypeError("Failed to execute 'postMessage' on 'Window': The provided value cannot be converted to a sequence.");
            }
            var list = Array.from(transfer);
            for (var i = 0; i < list.length; i++) {
                var t = list[i];
                if (t instanceof ArrayBuffer) { moved++; }
                else if (t !== null && typeof t === 'object' && typeof t.postMessage === 'function') {
                    if (ports.indexOf(t) >= 0) { throw new DOMException("Failed to execute 'postMessage' on 'Window': Message port is a duplicate of an earlier port.", 'DataCloneError'); }
                    ports.push(t);
                }
                else { throw cloneErr('Value at index ' + i); }
            }
        }
        var memory = new Map();
        var walk = function (x) {
            if (typeof x === 'symbol') { throw cloneErr(String(x)); }
            if (typeof x === 'function') { throw cloneErr(x.name ? 'function ' + x.name : 'A function'); }
            if (x === null || typeof x !== 'object') { return x; }
            if (memory.has(x)) { return memory.get(x); }
            if (ports.indexOf(x) >= 0) { memory.set(x, x); return x; }
            var tag = Object.prototype.toString.call(x);
            var out, k, keys, i;
            switch (tag) {
            case '[object Boolean]': out = Object(Boolean.prototype.valueOf.call(x)); break;
            case '[object Number]': out = Object(Number.prototype.valueOf.call(x)); break;
            case '[object String]': out = Object(String.prototype.valueOf.call(x)); break;
            case '[object BigInt]': out = Object(BigInt.prototype.valueOf.call(x)); break;
            case '[object Date]': out = new Date(Date.prototype.getTime.call(x)); break;
            case '[object RegExp]': out = new RegExp(x.source, x.flags); break;
            case '[object ArrayBuffer]': out = x.slice(0); break;
            case '[object Map]':
                out = new Map(); memory.set(x, out);
                x.forEach(function (val, key) { out.set(walk(key), walk(val)); });
                return out;
            case '[object Set]':
                out = new Set(); memory.set(x, out);
                x.forEach(function (val) { out.add(walk(val)); });
                return out;
            case '[object Error]':
                var C = { EvalError: EvalError, RangeError: RangeError, ReferenceError: ReferenceError, SyntaxError: SyntaxError, TypeError: TypeError, URIError: URIError }[x.name] || Error;
                out = Object.prototype.hasOwnProperty.call(x, 'message') ? new C(String(x.message)) : new C();
                break;
            case '[object Array]':
                out = new Array(x.length); memory.set(x, out);
                keys = Object.keys(x);
                for (i = 0; i < keys.length; i++) { out[keys[i]] = walk(x[keys[i]]); }
                return out;
            case '[object Object]':
            case '[object Arguments]':
                out = {}; memory.set(x, out);
                keys = Object.keys(x);
                for (i = 0; i < keys.length; i++) { k = keys[i]; out[k] = walk(x[k]); }
                return out;
            default:
                if (ArrayBuffer.isView(x)) {
                    var buf = walk(x.buffer);
                    out = x instanceof DataView ? new DataView(buf, x.byteOffset, x.byteLength) : new x.constructor(buf, x.byteOffset, x.length);
                    break;
                }
                throw cloneErr(tag.slice(8, -1) + ' object');
            }
            memory.set(x, out);
            return out;
        };
        var data = walk(v);
        if (moved) { __ledger('postMessage-transfer-arraybuffer-copied'); }
        return [data, Object.freeze(ports)];
    };
    hide('__aether_clone', clone);

    var XO = ['window', 'self', 'location', 'close', 'closed', 'focus', 'blur', 'frames', 'length', 'top', 'opener', 'parent', 'postMessage'];
    var secErr = function (k) {
        return new DOMException("Blocked a frame from accessing a cross-origin frame (property '" + String(k) + "').", 'SecurityError');
    };
    var isIndex = function (k) { return typeof k === 'string' && /^(0|[1-9][0-9]*)$/.test(k); };
    var xo = function (w) {
        var loc = null, me = null;
        var locProxy = function () {
            if (loc) { return loc; }
            loc = new Proxy(Object.create(null), {
                get: function (t, k) {
                    if (k === 'replace') { return function replace(u) { w.location.replace(u); }; }
                    if (k === 'then' || typeof k === 'symbol') { return undefined; }
                    throw secErr('location.' + String(k));
                },
                set: function (t, k, v) {
                    if (k === 'href') { w.location.href = v; return true; }
                    throw secErr('location.' + String(k));
                },
                has: function (t, k) { return k === 'href' || k === 'replace'; },
                getOwnPropertyDescriptor: function (t, k) { throw secErr('location.' + String(k)); },
                defineProperty: function (t, k) { throw secErr('location.' + String(k)); },
                deleteProperty: function (t, k) { throw secErr('location.' + String(k)); },
                ownKeys: function () { return ['href', 'replace']; },
                getPrototypeOf: function () { return null; },
                setPrototypeOf: function (t, p) { return p === null; },
            });
            return loc;
        };
        me = new Proxy(Object.create(null), {
            get: function (t, k) {
                if (isIndex(k)) { return w[k]; }
                if (k === 'window' || k === 'self' || k === 'frames') { return me; }
                if (k === 'location') { return locProxy(); }
                if (k === 'then' || typeof k === 'symbol') { return undefined; }
                if (XO.indexOf(k) >= 0) { return w[k]; }
                throw secErr(k);
            },
            set: function (t, k, v) {
                if (k === 'location') { w.location.href = v; return true; }
                throw secErr(k);
            },
            has: function (t, k) { return isIndex(k) ? w[k] !== undefined : XO.indexOf(k) >= 0; },
            getOwnPropertyDescriptor: function (t, k) {
                if (isIndex(k) && w[k] !== undefined) { return { value: w[k], writable: false, enumerable: true, configurable: true }; }
                if (XO.indexOf(k) >= 0) { return { value: me[k], writable: false, enumerable: false, configurable: true }; }
                throw secErr(k);
            },
            defineProperty: function (t, k) { throw secErr(k); },
            deleteProperty: function (t, k) { throw secErr(k); },
            ownKeys: function () {
                var out = [];
                for (var i = 0; i < w.length; i++) { out.push(String(i)); }
                return out.concat(XO);
            },
            getPrototypeOf: function () { return null; },
            setPrototypeOf: function (t, p) { return p === null; },
        });
        return me;
    };
    hide('__aether_xo', xo);
})();
"#;
