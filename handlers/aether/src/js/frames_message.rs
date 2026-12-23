// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! `postMessage` between windows of one engine, and the realm's helpers for it (`js/frames.rs`'s, moved out of it for SR1743).

use super::*;
use crate::frame_mail::{Mail, Wid};

// =================================================================================================
// postMessage (HTML §9.3.3)
// =================================================================================================

/// `postMessage(message, targetOrigin, transfer)` / `postMessage(message, options)` on context
/// `target`'s window.
pub fn post_message(vm: &mut Vm, ctx: &CallCtx, target: ContextId) -> JsResult<Value> {
    post_to(vm, ctx, Some(target), 0)
}

/// The same on window `to` of the page, whichever engine it is in (SR1743).
pub(super) fn post(vm: &mut Vm, ctx: &CallCtx, to: Wid) -> JsResult<Value> {
    post_to(vm, ctx, tree::by_wid(to).filter(|id| !tree::is_remote(*id)), to)
}

/// `target`: the context here, or None for the window `to` elsewhere.
fn post_to(vm: &mut Vm, ctx: &CallCtx, target: Option<ContextId>, to: Wid) -> JsResult<Value> {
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
    let origin = tree::display_origin(&origin_of(inc)).to_string();
    let Some(target) = target else {
        // Text goes to another engine: the platform's own serializer, and the ports it ships.
        let list = call_page(vm, "__msg_xfer", &[transfer, s("Window")])?;
        let pkt = call_page(vm, "__msg_pack", &[message, list])?;
        let Some(o) = pkt.as_object() else { return Ok(Value::Undefined) };
        let mut text = |k: &str| {
            let v = vm.get(o, &PropertyKey::from_str(k))?;
            string(vm, &v)
        };
        let (data, ports) = (text("data")?, text("ports")?);
        let ports = crate::js::ports::carry(&ports, None);
        if let Some(from) = tree::wid_of(inc) {
            tree::with_post(|p| p.send(from, to, Mail::Message { origin, wanted, data, ports }));
        }
        return Ok(Value::Undefined);
    };
    // StructuredSerializeWithTransfer: a DataCloneError surfaces here, before the origin check drops
    // the message (as the spec orders it).
    let (data, ports) = match HELPERS.with(Cell::get) {
        Some(clone_fn) => {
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
    fire(vm, key, "message", [data, origin, source, ports])
}

/// A `MessageEvent` of type `ty` at a window.
fn fire(vm: &mut Vm, key: TargetKey, ty: &str, [data, origin, source, ports]: [Value; 4]) -> JsResult<Value> {
    let init = vm.new_plain_object();
    vm.create_data_property(init, PropertyKey::from_str("data"), data)?;
    vm.create_data_property(init, PropertyKey::from_str("origin"), origin)?;
    vm.create_data_property(init, PropertyKey::from_str("lastEventId"), s(""))?;
    vm.create_data_property(init, PropertyKey::from_str("source"), source)?;
    let e = events::new_event(vm, "MessageEvent", ty, false, false, Some(init));
    let ports = if ports.is_undefined() { Value::Object(vm.new_array(Vec::new())) } else { ports };
    vm.heap.get_mut(e).props.insert(PropertyKey::from_str("ports"), Prop::data(ports, E));
    events::dispatch(vm, e, key);
    Ok(Value::Undefined)
}

/// Calls one of the platform's functions on the page's global. A page that put its own there talks to itself.
fn call_page(vm: &mut Vm, name: &str, args: &[Value]) -> JsResult<Value> {
    let g = vm.realms[0].global;
    let f = vm.get(g, &PropertyKey::from_str(name))?;
    vm.call(&f, &Value::Undefined, args)
}

/// A message that came from another engine, at context `id`'s window (SR1743): the origin it is meant for is asked here, where
/// the document is, and its text is read as a stranger's.
pub(super) fn arrived(vm: &mut Vm, id: ContextId, from: Wid, [origin, data, ports]: [&str; 3], wanted: Option<&str>) {
    let Some(key) = target_key(id) else { return };
    let mine = origin_of(id);
    if let Some(w) = wanted.filter(|w| !tree::same_origin(w, &mine)) {
        return windows::drop_letter(tree::display_origin(w), tree::display_origin(&mine));
    }
    let there = tree::with_post(|p| p.hub.exists(from));
    let source = if there { windows::window(vm, from) } else { Value::Null };
    let ports = crate::js::ports::arrive(ports);
    let r = crate::js::enter(vm, "frame-message", |vm| {
        let ports = call_page(vm, "__msg_adopt", &[s(&ports)])?;
        let data = call_page(vm, "__sc_de", &[s(data), ports.clone()]);
        Ok::<_, Value>((data, ports))
    });
    let _ = match r {
        Some(Ok((Ok(data), ports))) => fire(vm, key, "message", [data, s(origin), source, ports]),
        Some(_) => fire(vm, key, "messageerror", [Value::Null, s(origin), source, Value::Undefined]),
        None => return,
    };
    crate::js::checkpoint(vm);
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
})();
"#;
