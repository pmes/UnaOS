//! AETHERAPIS (LEDGER SR145): the Clipboard API (Clipboard API and events §4 `ClipboardEvent` — its `clipboardData`
//! member is js/events.rs's; §5 `Clipboard` on `navigator.clipboard`: `read()`, `readText()`, `write()`,
//! `writeText()`; §5.2 `ClipboardItem` with `types`, `getType()`, `presentationStyle`, `supports()`) over the shell's
//! clipboard seam: the engine owns a text the page last wrote ([`take_written`], for the shell to send as
//! `BrowserClipboardSet`).
//!
//! AETHER-CLIPBOARD-WRITE (SR1889): a page writes when the person has just acted in it (the 5 s of `activation`), its document
//! has the focus, and it is the one that is shown; at most 1 MB of plain text (Chromium 158 but for the cap: evidence/wave36-seat/
//! aetherselect/clip.txt). A frame of another origin writes only when `allow` gave it `clipboard-write` as its document was loaded;
//! its engine sends the text to the page's, which asks again by what it knows itself. The native asks: it is in script's reach.
//!
//! AETHER-CLIPBOARD-READ (SR1887): no script reads the clipboard. `read()` and `readText()` are refused, as Chromium refuses them
//! with no permission given, and the engine does not keep what the person pasted: it goes into the field it was pasted into and
//! nowhere else. (It was kept, for the thread and not the page, and `__clipboard('read')` gave it to any script.)
//!
//! CHARTER: Aether — binding.

use super::idl::arg;
use super::window::frames as contexts;
use crate::frame_copy::MOST;
use crate::frame_mail::Mail;
use crate::frames;
use js_core::vm::*;
use std::cell::RefCell;

thread_local! {
    static WRITTEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The text the page last wrote with `navigator.clipboard.writeText()` (taken once), for the shell's clipboard.
pub fn take_written() -> Option<String> {
    WRITTEN.with(|w| w.borrow_mut().take())
}

/// Whether the script that is running may write now: the document of the script that called the wrapper, else that of the wrapper's.
fn may_write(vm: &Vm) -> bool {
    let caller = vm.frames.iter().rev().take(2).map(|f| f.realm).find(|r| *r != 0).unwrap_or(0);
    super::activation::has_transient() && !super::page(|p| p.behind) && contexts::has_focus(contexts::document_of_realm(caller)) && allowed()
}

/// Whether documents of this engine may write at all: a page may, a frame of another origin when it was allowed to.
fn allowed() -> bool {
    crate::frame_identity::get().is_none_or(|i| i.clipboard)
}

/// Text is on its way to the clipboard: to the shell, or out of a frame's engine to the one around it. `by_command`: from
/// js/copy_command.rs, and from nowhere else.
pub(super) fn hand_over(text: String, by_command: bool) {
    if crate::frame_identity::is_frame() {
        frames::with_post(|p| p.send(p.me, p.me, Mail::Wrote(text, by_command)));
    } else {
        WRITTEN.with(|w| *w.borrow_mut() = Some(text));
    }
}

/// The engine of frame `id` says that its page wrote. What it may, this side knows by itself: that it was allowed when it was
/// loaded (but for the copy command, which asks for no `allow`), that the frame has the focus, that the person clicked or typed in it just now, and how much is too much.
pub(crate) fn frame_wrote(id: frames::ContextId, text: String, by_command: bool) {
    let given = frames::remote(id, |r| (by_command || r.document.identity.clipboard) && r.given.is_some_and(|t| t.elapsed().as_millis() as f64 <= super::activation::TRANSIENT_MS)).unwrap_or(false);
    let focus = frames::get(id).and_then(|c| c.container).is_some_and(contexts::focus_is_in);
    if given && focus && text.len() <= MOST && !super::page(|p| p.behind) {
        hand_over(text, by_command);
    }
}

/// Whether `<iframe allow>` gives `clipboard-write` to a document of `origin` (Permissions Policy 9.1): `parent` is the origin
/// around it, `src` whether it is still of the origin its address in the page was.
pub(crate) fn allow_gives(allow: &str, origin: &str, parent: &str, src: bool) -> bool {
    let same = |o: &str| frames::same_origin(origin, o);
    let Some(list) = allow.split(';').map(|d| d.split_ascii_whitespace()).find_map(|mut d| (d.next()?.eq_ignore_ascii_case("clipboard-write")).then(|| d.collect::<Vec<_>>())) else {
        return same(parent);
    };
    if list.iter().any(|w| w.eq_ignore_ascii_case("'none'")) {
        return false;
    }
    list.is_empty() && src || list.iter().any(|w| match w.to_ascii_lowercase().as_str() {
        "*" => true,
        "'src'" => src,
        "'self'" => same(parent),
        w => same(&crate::security::origin::Origin::of(w).serialize()),
    })
}

pub fn reset() {
    WRITTEN.with(|w| *w.borrow_mut() = None);
}

fn native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let v = arg(vm, ctx, 0);
    let op = vm.to_string(&v)?.to_rust();
    // There is no word for reading: this native is in script's reach.
    match op.as_str() {
        "write" => {
            let t = arg(vm, ctx, 1);
            let text = vm.to_string(&t)?.to_rust();
            let may = may_write(vm) && text.len() <= MOST;
            if may {
                hand_over(text, false);
            }
            Ok(Value::Bool(may))
        }
        "may" => Ok(Value::Bool(allowed())),
        _ => Ok(Value::Undefined),
    }
}

pub fn install(vm: &mut Vm) {
    let g = vm.realm().global;
    let fo = vm.make_native("__clipboard", 2, native as NativeFn, false);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__clipboard"), Prop::data(Value::Object(fo), WC));
    if let Err(e) = vm.run_script_str(PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("clipboard-prelude-failed:{}", super::clip(&m, 64)));
        eprintln!("[aether] clipboard prelude failed: {m}");
    }
}

const PRELUDE: &str = r#"
(function () {
    var hide = function (o, name, v) {
        Object.defineProperty(o, name, { value: v, writable: true, configurable: true, enumerable: false });
    };
    var TOKEN = {};
    var ITEMS = new WeakMap();
    var MANDATORY = ['text/plain', 'text/html', 'image/png'];
    var blobOf = function (v, type) {
        if (typeof Blob === 'function' && v instanceof Blob) { return v; }
        return new Blob([String(v)], { type: type });
    };
    class ClipboardItem {
        constructor(items, options) {
            if (items === null || typeof items !== 'object') { throw new TypeError("Failed to construct 'ClipboardItem': parameter 1 is not of type 'record'."); }
            var keys = Object.keys(items);
            if (keys.length === 0) { throw new TypeError("Failed to construct 'ClipboardItem': Empty dictionary argument"); }
            var map = new Map();
            keys.forEach(function (k) {
                var v = items[k];
                map.set(k, Promise.resolve(v).then(function (x) {
                    if (typeof x === 'string' || (typeof Blob === 'function' && x instanceof Blob)) { return blobOf(x, k); }
                    throw new TypeError("Failed to construct 'ClipboardItem': item is neither a string nor a Blob");
                }));
            });
            var style = options && options.presentationStyle !== undefined ? String(options.presentationStyle) : 'unspecified';
            if (['unspecified', 'inline', 'attachment'].indexOf(style) < 0) { throw new TypeError("Failed to construct 'ClipboardItem': presentationStyle is not a valid enum value"); }
            ITEMS.set(this, { map: map, style: style });
        }
        get presentationStyle() { return ITEMS.get(this).style; }
        get types() { return Object.freeze(Array.from(ITEMS.get(this).map.keys())); }
        getType(type) {
            var it = ITEMS.get(this);
            type = String(type);
            if (!it.map.has(type)) { return Promise.reject(new DOMException('The type was not found', 'NotFoundError')); }
            return it.map.get(type);
        }
        static supports(type) { return MANDATORY.indexOf(String(type)) >= 0; }
    }
    Object.defineProperty(ClipboardItem.prototype, Symbol.toStringTag, { value: 'ClipboardItem', configurable: true });
    hide(globalThis, 'ClipboardItem', ClipboardItem);
    var notAllowed = function (what) { return Promise.reject(new DOMException(what, 'NotAllowedError')); };
    class Clipboard extends EventTarget {
        constructor(tok) { super(); if (tok !== TOKEN) { throw new TypeError('Illegal constructor'); } }
        readText() { return notAllowed('Read permission denied.'); }
        read() { return notAllowed('Read permission denied.'); }
        writeText(text) {
            return __clipboard('write', String(text)) ? Promise.resolve() : notAllowed('Write permission denied.');
        }
        write(data) {
            if (!__activation('transient')) { return notAllowed('Write permission denied.'); }
            var list;
            try { list = Array.from(data); } catch (e) { return Promise.reject(new TypeError("Failed to execute 'write' on 'Clipboard': The provided value cannot be converted to a sequence.")); }
            for (var i = 0; i < list.length; i++) {
                if (!(list[i] instanceof ClipboardItem)) { return Promise.reject(new TypeError("Failed to execute 'write' on 'Clipboard': parameter 1 is not of type 'ClipboardItem'.")); }
            }
            return Promise.all(list.map(function (it) {
                var types = it.types;
                for (var j = 0; j < types.length; j++) { if (!ClipboardItem.supports(types[j]) && types[j].indexOf('web ') !== 0) { throw new DOMException('Type ' + types[j] + ' not supported on write.', 'NotAllowedError'); } }
                return it.types.indexOf('text/plain') >= 0 ? it.getType('text/plain').then(function (b) { return b.text(); }) : Promise.resolve(null);
            })).then(function (texts) {
                var text = texts.filter(function (t) { return t !== null; }).join('');
                if (!__clipboard('write', text)) { throw new DOMException('Write permission denied.', 'NotAllowedError'); }
            });
        }
    }
    Object.defineProperty(Clipboard.prototype, Symbol.toStringTag, { value: 'Clipboard', configurable: true });
    hide(globalThis, 'Clipboard', Clipboard);
    var cb = null;
    if (typeof Navigator === 'function') {
        Object.defineProperty(Navigator.prototype, 'clipboard', {
            get: function () { if (!cb) { cb = new Clipboard(TOKEN); } return cb; },
            configurable: true, enumerable: true
        });
    }
})();
"#;

// ---- AETHERJSREALMSTORESREST2 (LEDGER SR1232): the page's written clipboard text follows the engine running script (PLATFORM stays: the platform clipboard) (named tail block) ----
pub(super) fn realm_swap(r: &mut super::Realm) { super::swap_ref(&WRITTEN, &mut r.clipboard_written); }

#[cfg(test)]
mod tests {
    use super::*;

    /// What a frame's engine says it wrote is held against what the page's side knows, whatever that engine asked itself.
    #[test]
    fn frame_wrote_is_checked() {
        for (allow, by_command) in [(true, false), (false, false), (false, true)] {
            let mut e = crate::AetherEngine::new();
            let give = if allow { "allow=clipboard-write" } else { "" };
            e.load_html("http://wrote.test/", &format!("<iframe id=i sandbox=allow-scripts {give} srcdoc='<p>x</p>'></iframe>"), true);
            for _ in 0..6 {
                crate::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
                e.tick();
                e.render_frame();
            }
            let _pg = crate::js::scope(&e.js_engine);
            let id = frames::post_order()[0];
            let wrote = |n: usize| {
                frame_wrote(id, "x".repeat(n), by_command);
                take_written().map(|t| t.len())
            };
            assert_eq!(wrote(1), None, "the person did nothing in it");
            let el = frames::get(id).unwrap().container.unwrap();
            let el = crate::js::dom::node_ref(el);
            e.set_focus(Some(el));
            assert_eq!(wrote(1), None, "it has the focus and no click");
            let given = |ago: u64| frames::remote(id, |r| r.given = std::time::Instant::now().checked_sub(std::time::Duration::from_millis(ago)));
            given(5200);
            assert_eq!(wrote(1), None, "a click too long ago");
            given(0);
            assert_eq!(wrote(1), (allow || by_command).then_some(1), "allowed: {allow}, by the command: {by_command}");
            assert_eq!(wrote(MOST), (allow || by_command).then_some(MOST), "at the cap");
            assert_eq!(wrote(MOST + 1), None, "one over");
            crate::js::page(|p| p.behind = true);
            assert_eq!(wrote(1), None, "behind another tab");
            crate::js::page(|p| p.behind = false);
            e.set_focus(None);
            assert_eq!(wrote(1), None, "the focus has gone elsewhere");
        }
    }

    #[test]
    fn frame_allow_lists() {
        let (f, p) = ("http://b.test", "http://a.test");
        for (allow, src, want) in [
            ("", true, false), ("clipboard-write", true, true), ("clipboard-write", false, false), ("clipboard-write 'src'", true, true), ("clipboard-write 'src'", false, false),
            ("clipboard-write *", false, true), ("camera *; CLIPBOARD-WRITE *", false, true), ("clipboard-write 'none'", true, false), ("clipboard-write 'self'", true, false),
            ("clipboard-write http://b.test", false, true), ("clipboard-write http://a.test", true, false), ("clipboard-writes", true, false), ("clipboard-read", true, false),
        ] {
            assert_eq!(allow_gives(allow, f, p, src), want, "{allow} {src}");
        }
        assert!(allow_gives("", p, p, true), "a frame of the origin around it needs no word");
    }
}
