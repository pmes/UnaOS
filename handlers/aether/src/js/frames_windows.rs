// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): a window as script of another origin has it (HTML 7.2.3.3), whichever engine it is in.
//!
//! A window is named by its number in the page's directory (`crate::frame_mail::Hub`), and all that another origin may do to
//! it goes by that number: a message, a navigation, its place in the tree. The script side has one object for it, for good:
//!
//! - a context of this engine's tree keeps the object it was made with (`contentWindow`), whatever it shows. While that is a
//!   document of the page's origin the object is that document's global; when it is one of another origin the object's insides
//!   are changed for the cross-origin subset ([`make_other`]), and back for a new global ([`make_own`]). The old global lives
//!   on for the closures that have it, under a handle nothing hands out;
//! - a window that is in no context here (the page around a frame's engine, a frame beside it) has an object made when it is
//!   first met ([`window`]).

use super::*;
use crate::frame_mail::{Mail, Wid};

/// The objects of the windows that are elsewhere, and the maker of the subset's handler. Follows the engine running script.
#[derive(Default)]
pub(in crate::js) struct Windows {
    made: HashMap<Wid, Obj>,
    maker: Option<Obj>,
    /// The page's global as the platform made it, before any script of the page ran ([`keep_platform`]).
    platform: Option<Obj>,
}

thread_local! {
    static WINDOWS: RefCell<Windows> = RefCell::new(Windows::default());
}

pub(super) fn reset() {
    WINDOWS.with(|w| *w.borrow_mut() = Windows::default());
}

pub(in crate::js) fn realm_swap(w: &mut Windows) {
    crate::js::swap_ref(&WINDOWS, w);
}

/// The traps of the subset. `win` is the engine's, given to this function and to nothing else; `w` holds what is called by
/// script directly, so that the engine sees who calls.
const MAKER: &str = r#"
(function (win) {
    var XO = ['window', 'self', 'location', 'closed', 'frames', 'length', 'top', 'opener', 'parent', 'blur', 'close', 'focus', 'postMessage'];
    var FN = { __proto__: null, close: 1, focus: 1, blur: 1, postMessage: 1 };
    var err = function (k) {
        return new DOMException("Blocked a frame from accessing a cross-origin frame (property '" + String(k) + "').", 'SecurityError');
    };
    var isIndex = function (k) { return typeof k === 'string' && /^(0|[1-9][0-9]*)$/.test(k); };
    return function (id, me, w) {
        var loc = null;
        var no = function (what) { return function (t, k) { throw err(what + String(k)); }; };
        var location = function () {
            return loc = loc || new Proxy(Object.create(null), {
                get: function (t, k) {
                    if (k === 'replace') { return w.replace; }
                    if (k === 'then' || typeof k === 'symbol') { return undefined; }
                    throw err('location.' + String(k));
                },
                set: function (t, k, v) {
                    if (k === 'href') { win('go', id, String(v)); return true; }
                    throw err('location.' + String(k));
                },
                has: function (t, k) { return k === 'href' || k === 'replace'; },
                getOwnPropertyDescriptor: no('location.'), defineProperty: no('location.'), deleteProperty: no('location.'),
                ownKeys: function () { return ['href', 'replace']; },
                getPrototypeOf: function () { return null; }, setPrototypeOf: function (t, p) { return p === null; },
            });
        };
        var get = function (k) {
            if (isIndex(k)) {
                var f = win('at', id, Number(k));
                if (f === undefined) { throw err(k); }
                return f;
            }
            if (k === 'window' || k === 'self' || k === 'frames') { return me; }
            if (k === 'location') { return location(); }
            if (FN[k]) { return w[k]; }
            if (k === 'then' || typeof k === 'symbol') { return undefined; }
            if (XO.indexOf(k) >= 0) { return win(k, id); }
            throw err(k);
        };
        var shown = function (k) { return isIndex(k) ? win('at', id, Number(k)) !== undefined : XO.indexOf(k) >= 0; };
        return {
            get: function (t, k) { return get(k); },
            set: function (t, k, v) {
                if (k === 'location') { win('go', id, String(v)); return true; }
                throw err(k);
            },
            has: function (t, k) {
                if (shown(k)) { return true; }
                if (k === 'then' || typeof k === 'symbol' || isIndex(k)) { return false; }
                throw err(k);
            },
            getOwnPropertyDescriptor: function (t, k) {
                if (k === 'then' || typeof k === 'symbol') { return { value: undefined, writable: false, enumerable: false, configurable: true }; }
                if (!shown(k)) { throw err(k); }
                return { value: get(k), writable: false, enumerable: isIndex(k), configurable: true };
            },
            defineProperty: no(''), deleteProperty: no(''),
            ownKeys: function () {
                var out = [];
                for (var i = 0, n = win('length', id); i < n; i++) { out.push(String(i)); }
                return out.concat(XO, 'then');
            },
            getPrototypeOf: function () { return null; }, setPrototypeOf: function (t, p) { return p === null; },
        };
    };
})
"#;

/// Keeps what the platform put on the page's global. A frame of the page's origin gets its global from this and not from the
/// page's as it is by then: what the page's script put there, or put in the platform's place, is the page's.
pub fn keep_platform(vm: &mut Vm) {
    let g = vm.realms[0].global;
    let kept = vm.new_object(None);
    root(vm, Value::Object(kept));
    let props: Vec<(PropertyKey, Prop)> = vm.heap.get(g).props.iter().map(|(k, p)| (k.clone(), p.clone())).collect();
    for (k, p) in props {
        vm.heap.get_mut(kept).props.insert(k, p);
    }
    WINDOWS.with(|w| w.borrow_mut().platform = Some(kept));
}

pub(super) fn platform() -> Option<Obj> {
    WINDOWS.with(|w| w.borrow().platform)
}

fn maker(vm: &mut Vm) -> Option<Obj> {
    if let Some(m) = WINDOWS.with(|w| w.borrow().maker) {
        return Some(m);
    }
    let saved = std::mem::replace(&mut vm.cur_realm, 0);
    let make = vm.run_script_str(MAKER).and_then(|f| {
        let win = Value::Object(vm.make_native("", 3, win, false));
        vm.call(&f, &Value::Undefined, &[win])
    });
    vm.cur_realm = saved;
    let m = make.ok()?.as_object()?;
    root(vm, Value::Object(m));
    WINDOWS.with(|w| w.borrow_mut().maker = Some(m));
    Some(m)
}

/// The insides of the cross-origin subset of window `id`, for the object `me`.
fn subset(vm: &mut Vm, id: Wid, me: Obj) -> Option<ObjectData> {
    let maker = maker(vm)?;
    let saved = std::mem::replace(&mut vm.cur_realm, 0);
    let w = vm.new_object(None);
    let kept = root(vm, Value::Object(w));
    let fp = vm.intr().function_proto;
    for (name, len, f) in [("postMessage", 1, wid_post as NativeFn), ("focus", 0, wid_focus), ("blur", 0, w_noop), ("close", 0, w_noop), ("replace", 1, wid_replace)] {
        let f = vm.make_native_with(name, len, f, false, Some(fp), vec![num(id as f64)]);
        vm.heap.get_mut(w).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(f), WEC));
    }
    let handler = vm.call(&Value::Object(maker), &Value::Undefined, &[num(id as f64), Value::Object(me), Value::Object(w)]);
    let target = vm.new_object(None);
    idl::unroot(vm, kept);
    vm.cur_realm = saved;
    let handler = handler.ok()?.as_object()?;
    Some(ObjectData::new(None, Kind::Proxy(Some(Box::new(ProxyData { target, handler, callable: false, ctor: false, revoked: false })))))
}

/// The insides of two objects change places: who holds one of them holds it still.
fn exchange(vm: &mut Vm, a: Obj, b: Obj) {
    let x = std::mem::replace(vm.heap.get_mut(a), ObjectData::new(None, Kind::Ordinary));
    let y = std::mem::replace(vm.heap.get_mut(b), x);
    *vm.heap.get_mut(a) = y;
}

/// Realm `r`'s global is object `g` from now on.
fn global_is(vm: &mut Vm, r: u32, g: Obj) {
    let env = {
        let realm = &mut vm.realms[r as usize];
        realm.global = g;
        realm.global_env
    };
    if let Kind::GlobalEnv(e) = &mut vm.heap.get_mut(env).kind {
        e.object = g;
    }
}

/// Context `id` shows a document of another origin: what its window lets see is the subset, and the document before it is over
/// (its timers and its frames of animation do not run any more).
pub(super) fn make_other(vm: &mut Vm, id: ContextId) {
    let Some((g, realm, false)) = JS.with(|j| j.borrow().get(&id).map(|c| (c.global, c.realm, c.other))) else { return };
    let made = tree::wid_of(id).and_then(|w| subset(vm, w, g));
    // Without the subset the object shows nothing at all.
    let data = made.unwrap_or_else(|| ObjectData::new(None, Kind::Ordinary));
    let old = vm.alloc(data);
    exchange(vm, g, old);
    global_is(vm, realm, old);
    JS.with(|j| {
        if let Some(c) = j.borrow_mut().get_mut(&id) {
            (c.other, c.location) = (true, None);
        }
    });
    let theirs = |vm: &mut Vm, f: &Value| f.as_object().is_some_and(|f| vm.function_realm(f).is_ok_and(|r| r == realm));
    let timers = std::mem::take(&mut vm.timers);
    let mut kept = Vec::with_capacity(timers.len());
    for t in timers {
        if !theirs(vm, &t.callback) {
            kept.push(t);
        }
    }
    kept.append(&mut vm.timers);
    vm.timers = kept;
    crate::event_loop::set_armed(vm.timers.len());
    for (h, r) in page(|p| p.raf.clone()) {
        let f = idl::rooted(vm, r);
        if theirs(vm, &f) {
            page(|p| p.raf.retain(|x| x.0 != h));
            idl::unroot(vm, r);
        }
    }
}

/// Context `id`, which showed a document of another origin, shows one of the page's: a new realm, and its global is the window
/// the page has had all along.
pub(super) fn make_own(vm: &mut Vm, id: ContextId) {
    let Some((g, true)) = JS.with(|j| j.borrow().get(&id).map(|c| (c.global, c.other))) else { return };
    let realm = vm.create_realm();
    let made = vm.realms[realm as usize].global;
    exchange(vm, g, made);
    global_is(vm, realm, g);
    vm.realms[realm as usize].global_this = Value::Object(g);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("globalThis"), Prop::data(Value::Object(g), WC));
    dress(vm, id, realm, g);
}

/// The object of window `w`: a context's own, or the one of a window elsewhere.
pub(super) fn window(vm: &mut Vm, w: Wid) -> Value {
    if let Some(g) = tree::by_wid(w).and_then(global_of) {
        return Value::Object(g);
    }
    if let Some(o) = WINDOWS.with(|x| x.borrow().made.get(&w).copied()) {
        return Value::Object(o);
    }
    let o = vm.new_object(None);
    root(vm, Value::Object(o));
    let Some(d) = subset(vm, w, o) else { return Value::Null };
    let made = vm.alloc(d);
    exchange(vm, o, made);
    WINDOWS.with(|x| x.borrow_mut().made.insert(w, o));
    Value::Object(o)
}

/// The window at the top of the page, and the one around this engine's: itself but in a frame's engine.
pub fn global_top(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(top(vm))
}

pub fn global_parent(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let up = if crate::frame_identity::is_frame() && tree::has_post() { tree::with_post(|p| p.hub.parent(p.me)) } else { None };
    Ok(match up {
        Some(w) => window(vm, w),
        None => Value::Object(vm.realms[0].global),
    })
}

pub(super) fn top(vm: &mut Vm) -> Value {
    if crate::frame_identity::is_frame() && tree::has_post() {
        let w = tree::with_post(|p| p.hub.top);
        return window(vm, w);
    }
    Value::Object(vm.realms[0].global)
}

/// The directory's tree is this engine's: which windows are under each of its contexts, in tree order.
pub(super) fn publish() {
    if !tree::has_post() {
        return;
    }
    for c in tree::all() {
        if tree::is_remote(c.id) {
            continue; // what is under it is its engine's to say
        }
        let below: Vec<Wid> = live_children(c.id).into_iter().filter_map(tree::wid_of).collect();
        if let Some(w) = tree::wid_of(c.id) {
            let origin = origin_of(c.id);
            tree::with_post(|p| {
                p.hub.order(w, below);
                p.hub.shows(w, &origin, c.sandbox);
            });
        }
    }
}

fn wid_slot(vm: &Vm, ctx: &CallCtx) -> Wid {
    match vm.native_slot(ctx.callee, 0) {
        Value::Number(n) => n as Wid,
        _ => 0,
    }
}

/// `win(op, id, …)` of [`MAKER`], called from a trap.
fn win(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let op = string(vm, &arg(vm, ctx, 0))?;
    let id = match arg(vm, ctx, 1) {
        Value::Number(n) => n as Wid,
        _ => return Ok(Value::Undefined),
    };
    ensure(vm); // a frame taken out is gone at once
    let hub = tree::with_post(|p| p.hub.clone());
    Ok(match op.as_str() {
        "closed" => Value::Bool(!hub.exists(id)),
        "length" => num(hub.children(id).len() as f64),
        "at" => match arg(vm, ctx, 2) {
            Value::Number(n) => hub.children(id).get(n as usize).copied().map_or(Value::Undefined, |w| window(vm, w)),
            _ => Value::Undefined,
        },
        "top" if hub.exists(id) => window(vm, hub.top),
        "parent" if hub.exists(id) => window(vm, hub.parent(id).unwrap_or(id)),
        "go" => {
            // The trap is the last frame, whoever wrote to the window the one before.
            let by = vm.frames.iter().rev().nth(1).map_or(TOP, |f| ctx_of_realm(f.realm));
            let url = string(vm, &arg(vm, ctx, 2))?;
            go(vm, by, id, &url)?;
            Value::Undefined
        }
        _ => Value::Null,
    })
}

fn wid_replace(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Location", "replace")?;
    let (by, to) = (incumbent(vm), wid_slot(vm, ctx));
    let url = string(vm, &arg(vm, ctx, 0))?;
    go(vm, by, to, &url)?;
    Ok(Value::Undefined)
}

/// Asks that window `to` show `url`, as a document of context `by` writes it.
pub(super) fn go(vm: &mut Vm, by: ContextId, to: Wid, url: &str) -> JsResult<()> {
    let Some(url) = dom::resolve_url(document_of(by), url) else {
        return throw_dom(vm, "SyntaxError", &format!("Failed to set the 'href' property on 'Location': '{url}' is not a valid URL."));
    };
    let (Some(from), origin) = (tree::wid_of(by), origin_of(by)) else { return Ok(()) };
    if url.starts_with("javascript:") || !may_navigate(from, to) {
        crate::ledger::record_dom("frame-navigation-refused");
        return throw_dom(vm, "SecurityError", &format!("Unsafe attempt to initiate navigation for a frame of another origin to '{}'.", crate::js::clip(&url, 120)));
    }
    tree::with_post(|p| p.send(from, to, Mail::Navigate { url, origin }));
    Ok(())
}

/// Whether a document of window `from` may navigate window `to` (HTML 7.4.2.1 "allowed by sandboxing to navigate", and
/// Chromium's rule for the rest, windows-chromium.txt): itself and what is under it; the page if a sandbox says so, or,
/// without one, if a person has used the frame; and without a sandbox any window that is of its origin or inside one that is.
pub(super) fn may_navigate(from: Wid, to: Wid) -> bool {
    let hub = tree::with_post(|p| p.hub.clone());
    if hub.is_within(to, from) {
        return true;
    }
    match hub.sandbox(from) {
        Some(s) => to == hub.top && s.top_navigation,
        None => to == hub.top && hub.used(from) || hub.around_is_of(to, from),
    }
}

/// `focus()` of a window of another origin: of a frame here, or, from a frame that has the focus, of a window elsewhere.
fn wid_focus(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let to = wid_slot(vm, ctx);
    if follow::script_may_focus() {
        match tree::by_wid(to) {
            Some(id) => follow::focus_window(vm, id),
            None if crate::frame_identity::is_frame() => tree::with_post(|p| p.send(p.me, to, Mail::Focus)),
            None => {}
        }
    }
    Ok(Value::Undefined)
}

fn wid_post(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let to = wid_slot(vm, ctx);
    message::post(vm, ctx, to)
}

pub(super) fn drop_letter(why: &str, to: &str) {
    crate::js::host::console_out(1, &format!("Failed to execute 'postMessage' on 'DOMWindow': The target origin provided ('{why}') does not match the recipient window's origin ('{to}')."));
}
