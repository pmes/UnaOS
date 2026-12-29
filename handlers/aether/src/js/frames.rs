//! AETHERFRAMES (LEDGER SR83): the script half of the browsing-context tree (`crate::frames`).
//!
//! Every child browsing context gets its own js_core realm (`Vm::create_realm`): its own intrinsics
//! (`Object`, `Array`, …) and its own global object, which is branded as an EventTarget platform object
//! (`idl::T_ETARGET` with a target serial) so the binding's EventTarget methods, event handlers and
//! `dispatch` treat it as its own target (`TargetKey::Other`). The global's prototype is the top realm's
//! `Window.prototype`; the Window members that are per context (`window`/`self`/`frames`, `document`,
//! `location`, `top`, `parent`, `frameElement`, `length`, `name`, `opener`, `closed`, `origin`,
//! `postMessage`, `open`, `close`) are own natives that know their context; everything else on the top
//! global (the DOM interface objects, timers, the platform preludes) is copied over by reference — the
//! DOM bindings are one set over one arena, so a child's `document` is a Document of the page arena and
//! `iframe.contentDocument` is the same wrapper the child's script sees.
//!
//! Lifecycle (HTML §4.8.5, §7.3, §7.4), driven by [`service`] — the browsing-context task source,
//! run first in every `event_loop::fire_due_timers`, so it runs inside the loader's "spin the event loop
//! until nothing delays the load event" and the parent's `load` follows its iframes' — and by [`ensure`]
//! from every getter that must see the tree current:
//!
//! - an `<iframe>` connected to a context's document gets a child context with the initial
//!   `about:blank` document (`<html><head></head><body></body></html>`) at once; with no `src`/`srcdoc`
//!   (or `src` resolving to `about:blank`) only the iframe load event steps follow (a queued `load` at
//!   the element); otherwise a navigation is queued;
//! - a navigation fetches (`api::fetch::fetch_subdocument`; `srcdoc` is `about:srcdoc` with the
//!   parent's origin; `javascript:` URLs run in the child realm and a string result becomes the
//!   document), fires `beforeunload`/`pagehide`/`unload` at a document being replaced, creates a NEW
//!   Document, parses into it, runs its classic scripts in tree order in the child realm (unless
//!   sandboxed without `allow-scripts`), then fires `DOMContentLoaded`, `load` at the child window and
//!   `load` at the iframe;
//! - a change of `src`/`srcdoc` re-processes the iframe attributes; a container that is no longer
//!   connected destroys its context (children first): `pagehide` and `unload` fire at its window;
//! - the nesting guard refuses a navigation to a URL an ancestor already shows, and `crate::frames`
//!   caps depth and count.
//!
//! Origins: `contentDocument` is null and `contentWindow` / `parent` / `top` are the cross-origin
//! WindowProxy subset (HTML §7.2.3.3 — `window`/`self`/`frames`/`location`/`close`/`closed`/`focus`/
//! `blur`/`length`/`top`/`opener`/`parent`/`postMessage` and indices; anything else throws
//! "SecurityError"; a `location` that only takes `href =` and `replace()`) when the incumbent realm's
//! context is not same-origin with the target. `postMessage` (HTML §9.3.3) checks `targetOrigin`,
//! structured-clones the message (cycles, Map/Set, Date, RegExp, ArrayBuffer and views, Error; a
//! function, symbol or platform object is a "DataCloneError"), passes MessageChannel ports through
//! `transfer`, and queues a `MessageEvent` (data, origin, source, ports) on the target window.
//!
//! Honest gaps (ledgered where they occur): one realm per context for its whole life (WindowProxy
//! identity holds across navigations; a new document reuses the Window, which the spec does only for
//! the initial `about:blank`); the interface objects are the top realm's (`frames[0].Node === Node`);
//! module scripts in a nested document are skipped; `document.write` from a nested document's script
//! re-opens that document (it has no parser); XML documents are parsed as HTML; `loading=lazy` loads
//! eagerly (headless has no viewport intersection); removal is noticed at the next service, not inside
//! `removeChild`. (AETHERDEBT SR93: an event path inside a nested document now continues to its
//! window — [`window_target_of_document`] — and `isConnected` is true in any live context's document.)

#[path = "frames_follow.rs"]
mod follow;
#[path = "frames_load.rs"]
mod load;
#[path = "frames_message.rs"]
mod message;
#[path = "frames_open.rs"]
mod open;
#[path = "frames_remote.rs"]
mod remote;
#[path = "frames_scroll.rs"]
mod scroll;
#[path = "frames_tab.rs"]
mod tab;
#[path = "frames_windows.rs"]
pub(in crate::js) mod windows;
pub use follow::{element_hears, engines_hear, focus_is_here, focus_is_in, focus_is_of, window_hears, pressing, script_focuses, script_may_focus, top_focus, focus_moves, follow, form_base, frame_focus, has_focus, hears_no_focus, in_frame, key_target, maker_of, submit};
pub use load::Loads;
pub use message::post_message;
pub use scroll::{root_offset, scroll_args, scroll_root};
pub use tab::{act_begins, acted_in, held, held_members, leads_elsewhere, wished, Acted, NewTab, Tabs}; pub use open::{parse_boolean_feature, tokenize_features, window_open};

use html_core::url;
use crate::frames::{self as tree, ContextId, Readiness, Sandbox, TOP};
use crate::js::dom::{self, with_doc, with_doc_mut, wrap};
use crate::js::events;
use crate::js::idl::{self, arg, need, num, root, s, string, throw_dom};
use crate::js::{page, TargetKey, Task};
use html_core::NodeId;
use js_core::vm::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// The script-side record of one context.
pub(in crate::js) struct JsCtx {
    realm: u32,
    global: Obj,
    /// The target serial of a child global (`TargetKey::Other`); 0 for the top (`TargetKey::Window`).
    serial: u32,
    /// The document the context showed last (a discarded context's `document` still answers).
    last_doc: usize,
    location: Option<Obj>,
    /// SR1743: the window shows a document of another origin (`frames_windows.rs`).
    other: bool,
    /// The document whose script was refused aloud ([`scripts_allowed`] says it once a document).
    told: Option<usize>,
    /// AETHER-FRAME-REALM (SR1743): why its document, one of another origin, has no engine of its own.
    refused: Option<&'static str>,
}

/// A queued navigation of a child context.
pub(in crate::js) struct NavRequest {
    ctx: ContextId,
    url: String,
    srcdoc: Option<String>,
    /// SR1743: the origin of the document that asked, for one that has none of its own (`about:blank`); None: the parent's.
    by: Option<String>,
}

thread_local! {
    static JS: RefCell<HashMap<ContextId, JsCtx>> = RefCell::new(HashMap::new());
    static NAVS: RefCell<Vec<NavRequest>> = const { RefCell::new(Vec::new()) };
    /// (DOM version, arena size) at the last scan: an unchanged page needs no rescan.
    static LAST_SCAN: Cell<(u64, usize)> = const { Cell::new((u64::MAX, usize::MAX)) };
    static SCANNING: Cell<bool> = const { Cell::new(false) };
    static SERVICING: Cell<bool> = const { Cell::new(false) };
    /// The top realm's `__aether_clone` (rooted).
    static HELPERS: Cell<Option<Obj>> = const { Cell::new(None) };
    /// AETHERWPT3 (SR138): the auxiliary browsing contexts `window.open` created (HTML §7.3.1.4).
    static AUX: RefCell<HashMap<ContextId, Aux>> = RefCell::new(HashMap::new());
    /// Auxiliary contexts whose `close()` queued "definitely close" (HTML §7.2.2.1).
    static CLOSES: RefCell<Vec<ContextId>> = const { RefCell::new(Vec::new()) };
}

/// AETHERWPT3 (SR138): an auxiliary browsing context — a top-level traversable with no container, held in the
/// page's tree with no parent (`crate::frames` keeps it; [`container_live`] treats it as live).
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::js) struct Aux {
    /// The opener browsing context (HTML §7.3.1 "opener browsing context"); None after `noopener` or a
    /// `window.opener = null` disown.
    opener: Option<ContextId>,
    /// "is closing" (§7.2.2.1 `close()`): `closed` reads true before the queued close runs.
    closing: bool,
    /// Who made it, and whether it is to come in front (SR1949).
    maker: ContextId,
    front: bool,
}

fn aux(id: ContextId) -> Option<Aux> {
    AUX.with(|a| a.borrow().get(&id).copied())
}

fn is_aux(id: ContextId) -> bool {
    aux(id).is_some()
}

/// The live auxiliary contexts, in creation order.
fn aux_roots() -> Vec<ContextId> {
    let mut v: Vec<ContextId> = AUX.with(|a| a.borrow().keys().copied().collect());
    v.retain(|id| tree::get(*id).is_some());
    v.sort_unstable();
    v
}

/// A new page (called from `event_loop::reset`, inside `Engine::with_viewport`, once the page state
/// holds the new document): the tree is the top-level traversable alone.
pub fn reset() {
    JS.with(|j| j.borrow_mut().clear());
    NAVS.with(|n| n.borrow_mut().clear());
    LAST_SCAN.with(|l| l.set((u64::MAX, usize::MAX)));
    SCANNING.with(|b| b.set(false));
    SERVICING.with(|b| b.set(false));
    windows::reset();
    follow::reset();
    AUX.with(|a| a.borrow_mut().clear());
    CLOSES.with(|c| c.borrow_mut().clear());
    tree::reset(dom::main_doc(), &crate::js::page_url());
}

// =================================================================================================
// Contexts, realms, origins
// =================================================================================================

fn global_of(id: ContextId) -> Option<Obj> {
    JS.with(|j| j.borrow().get(&id).map(|c| c.global))
}

fn realm_of(id: ContextId) -> Option<u32> {
    JS.with(|j| j.borrow().get(&id).map(|c| c.realm))
}

fn ctx_of_realm(r: u32) -> ContextId {
    JS.with(|j| j.borrow().iter().find(|(_, c)| c.realm == r).map(|(k, _)| *k)).unwrap_or(TOP)
}

/// The realm that runs what is written in node `n`'s document (a handler, a `javascript:` link): that of its window.
pub fn realm_of_node(n: usize) -> u32 {
    tree::by_document(dom::node_document(n)).and_then(realm_of).unwrap_or(0)
}

/// The document of realm `r`'s window.
pub(in crate::js) fn document_of_realm(r: u32) -> usize {
    document_of(ctx_of_realm(r))
}

/// The realm of the window `this` is; of the running script's for a call on none.
pub(in crate::js) fn realm_of_window(vm: &Vm, this: &Value) -> u32 {
    match this {
        Value::Object(o) => ctx_of_global(*o).and_then(realm_of).unwrap_or(0),
        _ => vm.frames.last().map(|f| f.realm).unwrap_or(0),
    }
}

/// Runs `f` with realm `r` the running one.
pub fn in_realm<R>(vm: &mut Vm, r: u32, f: impl FnOnce(&mut Vm) -> R) -> R {
    let saved = std::mem::replace(&mut vm.cur_realm, r);
    let v = f(vm);
    vm.cur_realm = saved;
    v
}

/// The context whose global object is `o`.
pub fn ctx_of_global(o: Obj) -> Option<ContextId> {
    JS.with(|j| j.borrow().iter().find(|(_, c)| c.global == o).map(|(k, _)| *k))
}

/// The context of the incumbent realm: the realm of the script that called the running native (a
/// native pushes no frame, so the last frame is its caller's).
fn incumbent(vm: &Vm) -> ContextId {
    ctx_of_realm(vm.frames.last().map(|f| f.realm).unwrap_or(0))
}

/// The context's active document (a discarded one keeps answering with its last).
pub fn document_of(id: ContextId) -> usize {
    tree::get(id).map(|c| c.document).or_else(|| JS.with(|j| j.borrow().get(&id).map(|c| c.last_doc))).unwrap_or_else(dom::main_doc)
}

fn url_of(id: ContextId) -> String {
    if id == TOP {
        return crate::js::page_url();
    }
    tree::get(id).map(|c| c.url).unwrap_or_else(|| "about:blank".into())
}

fn origin_of(id: ContextId) -> String {
    if id == TOP {
        return crate::frame_identity::context_origin().unwrap_or_else(|| tree::url_origin(&crate::js::page_url()));
    }
    tree::get(id).map(|c| c.origin).unwrap_or_else(|| format!("null#{id}"))
}

fn same_origin(a: ContextId, b: ContextId) -> bool {
    a == b || tree::same_origin(&origin_of(a), &origin_of(b))
}

/// The event target a context's window is.
fn target_key(id: ContextId) -> Option<TargetKey> {
    if id == TOP {
        return Some(TargetKey::Window);
    }
    tree::get(id)?;
    JS.with(|j| j.borrow().get(&id).map(|c| TargetKey::Other(c.serial)))
}

/// Context `subject`'s window as context `viewer` may see it: one that shows a document of another origin is the cross-origin
/// subset itself. The page's own is for its own: script of another origin does not run in this engine, and what is left of a
/// document that did gets nothing.
fn window_seen_by(vm: &mut Vm, viewer: ContextId, subject: ContextId) -> Value {
    let _ = vm;
    match JS.with(|j| j.borrow().get(&subject).map(|c| (c.global, c.other))) {
        Some((g, other)) if other || same_origin(viewer, subject) => Value::Object(g),
        _ => Value::Null,
    }
}

/// Context `id`'s window as the running script may see it.
fn window_for(vm: &mut Vm, id: ContextId) -> Value {
    let inc = incumbent(vm);
    window_seen_by(vm, inc, id)
}

/// Whether context `c`'s container is still connected to its parent's active document.
fn container_live(c: &tree::BrowsingContext) -> bool {
    if is_aux(c.id) {
        return true;
    }
    let (Some(el), Some(p)) = (c.container, c.parent) else { return c.id == TOP };
    match tree::get(p) {
        Some(pc) => dom::root_of(el) == pc.document,
        None => false,
    }
}

/// The child contexts of `id` whose containers are connected, in tree order of the containers (HTML
/// "document-tree child navigables").
fn live_children(id: ContextId) -> Vec<ContextId> {
    let mut v: Vec<(usize, ContextId)> = tree::children(id)
        .into_iter()
        .filter_map(|k| {
            let c = tree::get(k)?;
            let el = c.container?;
            container_live(&c).then_some((el, k))
        })
        .collect();
    with_doc(|d| {
        v.sort_by(|a, b| {
            if a.0 == b.0 {
                std::cmp::Ordering::Equal
            } else if dom::precedes(d, a.0, b.0) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        })
    });
    v.into_iter().map(|(_, k)| k).collect()
}

/// `window.length` of context `id`.
pub fn child_count(vm: &mut Vm, id: ContextId) -> usize {
    ensure(vm);
    live_children(id).len()
}

/// The WindowProxy [[GetOwnProperty]] / named-properties half for child navigables: `window[i]` is the
/// i-th child (tree order), `window[name]` the first child whose browsing-context name is `name`.
pub fn named_or_indexed(vm: &mut Vm, owner: ContextId, key: &PropertyKey) -> Option<Value> {
    let id = match key {
        PropertyKey::Index(i) => {
            ensure(vm);
            live_children(owner).get(*i as usize).copied()
        }
        PropertyKey::Str(n) => {
            let n = n.to_rust();
            if n.is_empty() {
                return None;
            }
            ensure(vm);
            live_children(owner).into_iter().find(|k| tree::get(*k).is_some_and(|c| c.name == n))
        }
        _ => None,
    }?;
    Some(window_for(vm, id))
}

/// `document.defaultView` of a nested document: its context's window (null when it has none).
pub fn window_of_document(_vm: &mut Vm, doc: usize) -> Value {
    match tree::by_document(doc).and_then(global_of) {
        Some(g) => Value::Object(g),
        None => Value::Null,
    }
}

/// The origin of the incumbent realm's context when it is a NESTED context (None for the top's:
/// the caller uses the page's) — AETHERDEBT SR93, storage keys.
pub fn incumbent_origin(vm: &Vm) -> Option<String> {
    let id = incumbent(vm);
    (id != TOP).then(|| origin_of(id))
}

/// Is `doc` the active document of a live browsing context (the top's, or a child context whose
/// container has not been discarded)? AETHERDEBT SR93: `isConnected` and the event path read it.
pub fn is_active_document(doc: usize) -> bool {
    doc == dom::main_doc() || tree::by_document(doc).is_some()
}

/// The event target of the window whose active document is `doc` when that is a NESTED context's
/// (DOM §2.9 "get the parent" of a Document: its relevant global — AETHERDEBT SR93; the top's Window
/// is `js/events.rs`'s own step).
pub fn window_target_of_document(doc: usize) -> Option<TargetKey> {
    let id = tree::by_document(doc).filter(|&id| id != TOP)?;
    target_key(id)
}

/// AETHER-FRAME-GATE (SR1742): every document's nodes share the page's interface objects, so script in any document of this
/// engine can run code as the page. A document of another origin has an engine of its own (AETHER-FRAME-REALM, SR1743); one
/// that could not get one is shown here, and only what is certainly of the page's origin runs here. Asked at every road that compiles text found in a document (leaks.txt lists them): may the text of
/// node `n` run?
pub(in crate::js) fn scripts_allowed(n: usize) -> bool {
    // Its node document, and the document it stands in when that is another.
    [dom::node_document(n), dom::root_document(n)].into_iter().filter(|&d| dom::kind(d) == dom::NK::Document).all(|doc| {
        if doc == dom::main_doc() {
            return true;
        }
        let Some(id) = tree::by_document(doc) else { return false }; // no window shows it: scripting is disabled (HTML 8.1.3.4)
        let Some(why) = refusal(id) else { return true };
        let first = JS.with(|j| j.borrow_mut().get_mut(&id).is_some_and(|c| c.told.replace(doc) != Some(doc)));
        if first {
            crate::ledger::record_dom(&format!("frames-scripts-not-run:{why}"));
            crate::js::host::console_out(1, &format!("Aether does not run the scripts of the frame {}: {why}.", crate::js::clip(&url_of(id), 120)));
        }
        false
    })
}

/// Why context `id` runs no script. It fails closed: a frame inside a refused one is refused, whatever its own address says,
/// and an `about:` document has its parent's origin only because the parent passed here too.
fn refusal(id: ContextId) -> Option<&'static str> {
    if id == TOP {
        return None;
    }
    let Some(c) = tree::get(id) else { return Some("its window is gone") };
    if c.sandbox.is_some_and(|s| !s.scripts) {
        return Some("its sandbox allows none");
    }
    if c.sandbox.is_some_and(|s| !s.same_origin) || !same_origin(id, TOP) || c.origin == "file://" && !c.url.starts_with("about:") {
        return Some(JS.with(|j| j.borrow().get(&id).and_then(|c| c.refused)).unwrap_or("it is not of the page's origin"));
    }
    refusal(c.parent?)
}

/// AETHER-FRAME-LEAK (SR1741): element `el` as document `doc` may name it: itself in its own document, for a document around
/// that one the `<iframe>` it is shown in, else nothing.
pub fn seen_from(doc: usize, el: usize) -> Option<usize> {
    let mut at = el;
    loop {
        let d = dom::root_document(at);
        if d == doc {
            return Some(at);
        }
        at = tree::get(tree::by_document(d)?)?.container?;
    }
}

/// AETHER-FRAME-SELECT (SR1886; SR1741): the document whose Selection `getSelection()` answers: the one it is asked of, else the
/// calling script's. None to a script of another origin.
pub(in crate::js) fn selection_document(vm: &mut Vm, this: &Value) -> Option<usize> {
    let id = match dom::node_of(vm, this) {
        Some(d) => tree::by_document(d)?,
        None => incumbent(vm),
    };
    same_origin(incumbent(vm), id).then(|| document_of(id))
}

/// `document.location` of a nested document.
pub fn location_of_document(vm: &mut Vm, doc: usize) -> Value {
    match tree::by_document(doc) {
        Some(id) if id != TOP => location_obj(vm, id),
        _ => Value::Null,
    }
}

/// `document.readyState` of a nested document.
pub fn readiness_of_document(doc: usize) -> &'static str {
    match tree::by_document(doc).and_then(tree::get).map(|c| c.readiness) {
        Some(Readiness::Loading) => "loading",
        _ => "complete",
    }
}

/// The URL of the document a nested context shows (None for a document with no context).
pub fn url_of_document(doc: usize) -> Option<String> {
    tree::by_document(doc).map(url_of)
}

// =================================================================================================
// Creating a child context
// =================================================================================================

/// Replaces `doc`'s children with the parse of `markup` (its scripts marked parser-inserted and
/// already started: [`run_scripts`] runs them in the context's realm). Returns whether the parse set
/// quirks mode.
fn populate(doc: usize, markup: &str) -> bool {
    let parsed = html_core::parse_document(markup, crate::dom::parse_opts());
    let quirks = parsed.quirks_mode != html_core::QuirksMode::NoQuirks;
    let kids = dom::children_of(doc);
    with_doc_mut(|d| {
        for k in kids {
            d.detach(NodeId(k));
        }
    });
    let top: Vec<NodeId> = parsed.children(html_core::Document::ROOT).collect();
    for t in top {
        let id = with_doc_mut(|d| {
            let c = crate::dom::import_tree(d, &parsed, t, false);
            d.append(NodeId(doc), c);
            c.0
        });
        let ids: Vec<usize> = with_doc(|d| std::iter::once(NodeId(id)).chain(d.descendants(NodeId(id))).map(|i| i.0).collect());
        for i in ids {
            dom::set_node_doc(i, doc);
            let (is_script, template) = with_doc(|d| match d.element(NodeId(i)) {
                Some(e) => (e.is_html("script"), e.template_contents),
                None => (false, None),
            });
            if is_script {
                page(|p| {
                    p.started.insert(i);
                    p.parser_inserted.insert(i);
                });
            }
            if let Some(t) = template {
                let inner: Vec<usize> = with_doc(|d| std::iter::once(t).chain(d.descendants(t)).map(|x| x.0).collect());
                for x in inner {
                    dom::set_node_doc(x, doc);
                }
            }
        }
    }
    crate::js::touch();
    crate::css::note_change(crate::js::page(|p| p.version), crate::css::Change::Children { parent: doc, added: dom::children_of(doc) }); // AETHERPAINTPERF2 (SR132): a nested document (detached from the page's: no restyle)
    quirks
}

/// "Create a new child navigable" for the `<iframe>` element `container` of context `parent`'s document:
/// the initial `about:blank` document, the realm and its global. None at the tree's caps.
fn create_child(vm: &mut Vm, parent: ContextId, container: usize) -> Option<ContextId> {
    let doc = dom::new_document(true, "text/html", "about:blank");
    populate(doc, "");
    let name = dom::attr_value(container, "name").unwrap_or_default();
    let sandbox = Sandbox::within(tree::get(parent).and_then(|c| c.sandbox), dom::attr_value(container, "sandbox").map(|v| Sandbox::parse(&v)));
    // The initial about:blank's origin is its creator's (the parent document's), unless sandboxed.
    let origin = origin_of(parent);
    let id = tree::create(parent, container, doc, "about:blank", &origin, &name, sandbox)?;
    if sandbox.is_some_and(|s| !s.same_origin) {
        tree::update(id, |c| c.origin = format!("null#{id}"));
    }
    attach_realm(vm, id, doc);
    if !same_origin(id, TOP) {
        windows::make_other(vm, id);
    }
    Some(id)
}

/// The realm and global of a new context `id` showing `doc` (an iframe's child navigable, or an auxiliary
/// context's top-level traversable).
fn attach_realm(vm: &mut Vm, id: ContextId, doc: usize) {
    let realm = vm.create_realm();
    let g = vm.realms[realm as usize].global;
    root(vm, Value::Object(g));
    JS.with(|j| {
        j.borrow_mut().insert(id, JsCtx { realm, global: g, serial: 0, last_doc: doc, location: None, other: false, told: None, refused: None });
    });
    dress(vm, id, realm, g);
}

/// Makes the global `g` of the new `realm` the window of context `id`.
fn dress(vm: &mut Vm, id: ContextId, realm: u32, g: Obj) {
    let saved = vm.cur_realm;
    // The members below are the binding's natives: they belong to the top realm, as every binding
    // native does (a native runs in its own realm; `events::target_of` compares against that realm's
    // global, so the child global resolves to its own target serial).
    vm.cur_realm = 0;
    let serial = page(|p| {
        p.target_serial += 1;
        p.target_serial
    });
    vm.heap.get_mut(g).kind = Kind::Internal(vec![Value::Symbol(idl::brand()), Value::Number(idl::T_ETARGET as f64), Value::Number(serial as f64)]);
    if let Some(w) = dom::iface("Window") {
        vm.heap.get_mut(g).proto = Some(w.proto);
    }
    let r = root(vm, Value::Object(g));
    page(|p| {
        p.other_targets.insert(serial, (g, r));
    });
    JS.with(|j| {
        if let Some(c) = j.borrow_mut().get_mut(&id) {
            (c.realm, c.serial, c.location, c.other) = (realm, serial, None, false);
        }
    });
    define_window_members(vm, id, g);
    let top_g = windows::platform().unwrap_or(vm.realms[0].global);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__aether_parent"), Prop::data(Value::Object(top_g), WC));
    vm.cur_realm = realm;
    let r = crate::js::enter(vm, "frame-realm", |vm| vm.run_script_str(SETUP).map(|_| ()));
    vm.cur_realm = saved;
    if let Some(Err(e)) = r {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("frame-realm-setup-failed:{}", crate::js::clip(&m, 64)));
    }
}

/// The per-context Window members, as own properties of the child global.
fn define_window_members(vm: &mut Vm, id: ContextId, g: Obj) {
    member_accessor(vm, g, id, "window", w_self, None, true);
    member_accessor(vm, g, id, "document", w_document, None, true);
    member_accessor(vm, g, id, "location", w_location, Some(w_location_set), true);
    member_accessor(vm, g, id, "top", w_top, None, true);
    member_accessor(vm, g, id, "self", w_self, Some(w_replace), false);
    member_accessor(vm, g, id, "frames", w_self, Some(w_replace), false);
    member_accessor(vm, g, id, "parent", w_parent, Some(w_replace), false);
    member_accessor(vm, g, id, "frameElement", w_frame_element, None, false);
    member_accessor(vm, g, id, "length", w_length, Some(w_replace), false);
    member_accessor(vm, g, id, "name", w_name, Some(w_name_set), false);
    member_accessor(vm, g, id, "opener", w_opener, Some(w_opener_set), false);
    member_accessor(vm, g, id, "closed", w_closed, None, false);
    member_accessor(vm, g, id, "origin", w_origin, Some(w_replace), false);
    member_op(vm, g, id, "postMessage", 1, w_post_message);
    member_op(vm, g, id, "open", 0, w_open);
    member_op(vm, g, id, "close", 0, w_close);
    for name in ["stop", "blur"] {
        member_op(vm, g, id, name, 0, w_noop);
    }
    member_op(vm, g, id, "focus", 0, follow::w_focus);
    scroll::members(vm, id, g);
}

fn member_accessor(vm: &mut Vm, g: Obj, id: ContextId, name: &str, get: NativeFn, set: Option<NativeFn>, unforgeable: bool) {
    let fp = vm.intr().function_proto;
    let slots = vec![num(id as f64), s(name)];
    let gf = vm.make_native_with(&format!("get {name}"), 0, get, false, Some(fp), slots.clone());
    let sf = set.map(|f| vm.make_native_with(&format!("set {name}"), 1, f, false, Some(fp), slots));
    let flags = if unforgeable { E } else { E | C };
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop { slot: Slot::Accessor(Some(gf), sf), flags });
}

fn member_op(vm: &mut Vm, g: Obj, id: ContextId, name: &str, len: u32, f: NativeFn) {
    let fp = vm.intr().function_proto;
    let fo = vm.make_native_with(name, len, f, false, Some(fp), vec![num(id as f64), s(name)]);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(fo), WEC));
}

fn slot_id(vm: &Vm, ctx: &CallCtx) -> ContextId {
    match vm.native_slot(ctx.callee, 0) {
        Value::Number(n) if n.is_finite() && n >= 0.0 => n as ContextId,
        _ => TOP,
    }
}

fn slot_str(vm: &Vm, ctx: &CallCtx, i: usize) -> String {
    match vm.native_slot(ctx.callee, i) {
        Value::String(st) => st.to_rust(),
        _ => String::new(),
    }
}

/// Runs in the child realm once its own members are in place: the rest of the top global's own
/// properties are shared by reference, and the EventTarget operations get global-bound twins (a bare
/// `addEventListener(…)` in the child's script passes `undefined` as `this`, which the binding would
/// read as the TOP window).
const SETUP: &str = r#"
(function (P, G) {
    var own = Object.prototype.hasOwnProperty;
    var names = Object.getOwnPropertyNames(P);
    for (var i = 0; i < names.length; i++) {
        var k = names[i];
        if (k === '__aether_parent' || own.call(G, k)) { continue; }
        var d = Object.getOwnPropertyDescriptor(P, k);
        if (d) { try { Object.defineProperty(G, k, d); } catch (e) {} }
    }
    var ET = P.EventTarget && P.EventTarget.prototype;
    if (ET) {
        ['addEventListener', 'removeEventListener', 'dispatchEvent'].forEach(function (m) {
            var f = ET[m];
            var w = function () { return f.apply(this === undefined || this === null ? G : this, arguments); };
            Object.defineProperty(G, m, { value: w, writable: true, enumerable: true, configurable: true });
        });
    }
    delete G.__aether_parent;
})(globalThis.__aether_parent, globalThis);
"#;

// =================================================================================================
// The child Window members
// =================================================================================================

fn w_self(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(global_of(id).map(Value::Object).unwrap_or(Value::Null))
}

fn w_document(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let d = document_of(id);
    Ok(wrap(vm, d))
}

fn w_top(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    if tree::get(id).is_none() {
        return Ok(Value::Null);
    }
    // AETHERWPT3 (SR138): the top-level traversable of the context's tree — TOP for an iframe of the page, the
    // auxiliary context itself (or the one an iframe sits in) for a `window.open` window.
    let top = tree::ancestors(id).last().copied().unwrap_or(id);
    if top == TOP {
        return Ok(windows::top(vm)); // SR1743: in a frame's engine the page's, which is elsewhere
    }
    Ok(window_for(vm, top))
}

fn w_parent(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    // HTML §7.2.4 `parent`: a top-level traversable's (an auxiliary context's) parent is itself.
    match tree::get(id) {
        Some(c) => Ok(window_for(vm, c.parent.unwrap_or(id))),
        None => Ok(Value::Null),
    }
}

fn w_frame_element(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let Some(c) = tree::get(id) else { return Ok(Value::Null) };
    let (Some(el), Some(p)) = (c.container, c.parent) else { return Ok(Value::Null) };
    // HTML §7.2.2.2: null unless the container's node document is same origin-domain with the caller.
    let inc = incumbent(vm);
    if !same_origin(inc, p) {
        return Ok(Value::Null);
    }
    Ok(wrap(vm, el))
}

fn w_length(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(num(child_count(vm, id) as f64))
}

fn w_name(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(s(&tree::get(id).map(|c| c.name).unwrap_or_default()))
}

fn w_name_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let v = string(vm, &arg(vm, ctx, 0))?;
    tree::update(id, |c| c.name = v);
    Ok(Value::Undefined)
}

/// HTML §7.2.2.1 `opener` getter: the opener browsing context's WindowProxy, or null.
fn w_opener(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    if tree::get(id).is_none() {
        return Ok(Value::Null);
    }
    match aux(id).and_then(|a| a.opener) {
        Some(o) => Ok(window_for(vm, o)),
        None => Ok(Value::Null),
    }
}

/// The `opener` setter: null disowns the opener; anything else becomes an own data property.
fn w_opener_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    if matches!(arg(vm, ctx, 0), Value::Null) {
        if tree::get(id).is_some() {
            AUX.with(|a| {
                if let Some(x) = a.borrow_mut().get_mut(&id) {
                    x.opener = None;
                }
            });
        }
        return Ok(Value::Undefined);
    }
    w_replace(vm, ctx)
}

/// `closed`: the context is gone, or it "is closing".
fn w_closed(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(Value::Bool(tree::get(id).is_none() || aux(id).is_some_and(|a| a.closing)))
}

/// HTML §7.2.2.1 `close()`: only a top-level traversable that is script-closable (every auxiliary context
/// here was created by script) closes; it is marked closing at once and "definitely close" is queued
/// ([`service`]). An iframe's window ignores it.
fn w_close(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    if tree::get(id).is_none() {
        return Ok(Value::Undefined);
    }
    let queued = AUX.with(|a| match a.borrow_mut().get_mut(&id) {
        Some(x) if !x.closing => {
            x.closing = true;
            true
        }
        _ => false,
    });
    if queued {
        CLOSES.with(|c| c.borrow_mut().push(id));
    }
    Ok(Value::Undefined)
}

fn w_origin(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(s(tree::display_origin(&origin_of(id))))
}

/// [Replaceable]: a write defines an own data property that shadows the accessor.
fn w_replace(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let name = slot_str(vm, ctx, 1);
    let v = arg(vm, ctx, 0);
    if let Some(g) = global_of(id) {
        vm.heap.get_mut(g).props.insert(PropertyKey::from_str(&name), Prop::data(v, WEC));
    }
    Ok(Value::Undefined)
}

fn w_noop(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Undefined)
}

/// `window.open()` from a nested or auxiliary document (AETHERWPT3, SR138: the window open steps).
fn w_open(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    window_open(vm, ctx, id)
}

fn w_post_message(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    post_message(vm, ctx, id)
}

fn w_location(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    Ok(location_obj(vm, id))
}

fn w_location_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let v = string(vm, &arg(vm, ctx, 0))?;
    navigate_ctx(vm, id, &v)?;
    Ok(Value::Undefined)
}

// =================================================================================================
// A nested context's Location (HTML §7.10.4)
// =================================================================================================

const LOC_PARTS: [&str; 9] = ["href", "origin", "protocol", "host", "hostname", "port", "pathname", "search", "hash"];

/// Context `id`'s Location: an object inheriting `Location.prototype` whose URL members read and
/// navigate THIS context (the prototype's members are the top document's).
fn location_obj(vm: &mut Vm, id: ContextId) -> Value {
    if let Some(o) = JS.with(|j| j.borrow().get(&id).and_then(|c| c.location)) {
        return Value::Object(o);
    }
    let saved = vm.cur_realm;
    vm.cur_realm = 0;
    let proto = dom::iface("Location").map(|i| i.proto).unwrap_or_else(|| vm.intr().object_proto);
    let o = vm.new_object(Some(proto));
    let fp = vm.intr().function_proto;
    for part in LOC_PARTS {
        let slots = vec![num(id as f64), s(part)];
        let gf = vm.make_native_with(&format!("get {part}"), 0, loc_get, false, Some(fp), slots.clone());
        let sf = (part != "origin").then(|| vm.make_native_with(&format!("set {part}"), 1, loc_set, false, Some(fp), slots));
        vm.heap.get_mut(o).props.insert(PropertyKey::from_str(part), Prop { slot: Slot::Accessor(Some(gf), sf), flags: E });
    }
    for (name, f, len) in [("assign", loc_assign as NativeFn, 1), ("replace", loc_assign, 1), ("reload", loc_reload, 0), ("toString", loc_get, 0)] {
        let part = if name == "toString" { "href" } else { name };
        let fo = vm.make_native_with(name, len, f, false, Some(fp), vec![num(id as f64), s(part)]);
        vm.heap.get_mut(o).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(fo), E));
    }
    vm.cur_realm = saved;
    root(vm, Value::Object(o));
    JS.with(|j| {
        if let Some(c) = j.borrow_mut().get_mut(&id) {
            c.location = Some(o);
        }
    });
    Value::Object(o)
}

fn loc_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let part = slot_str(vm, ctx, 1);
    let u = url_of(id);
    Ok(s(&match url::Url::parse(&u) {
        Ok(p) => crate::js::html::url_part(&p, &part),
        Err(_) if part == "href" => u,
        Err(_) => String::new(),
    }))
}

fn loc_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let part = slot_str(vm, ctx, 1);
    let v = string(vm, &arg(vm, ctx, 0))?;
    if part == "href" {
        navigate_ctx(vm, id, &v)?;
        return Ok(Value::Undefined);
    }
    let Ok(mut u) = url::Url::parse(&url_of(id)) else { return Ok(Value::Undefined) };
    crate::js::html::set_url_part(&mut u, &part, &v);
    navigate_ctx(vm, id, &u.href())?;
    Ok(Value::Undefined)
}

fn loc_assign(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let which = slot_str(vm, ctx, 1);
    need(vm, ctx, 1, "Location", &which)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    navigate_ctx(vm, id, &v)?;
    Ok(Value::Undefined)
}

fn loc_reload(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    let u = url_of(id);
    queue_nav(id, u, None);
    Ok(Value::Undefined)
}

fn strip_fragment(u: &str) -> &str {
    u.split('#').next().unwrap_or(u)
}

/// Navigates child context `id` to `input` (parsed against its document's base URL, else its
/// parent's — an `about:blank` document has no base of its own here). A fragment-only change is a
/// same-document navigation (`hashchange`); anything else is queued for the next service.
fn navigate_ctx(vm: &mut Vm, id: ContextId, input: &str) -> JsResult<()> {
    if id == TOP {
        return Ok(());
    }
    let Some(c) = tree::get(id) else { return Ok(()) };
    let url = dom::resolve_url(c.document, input).or_else(|| c.parent.and_then(|p| dom::resolve_url(document_of(p), input)));
    let Some(url) = url else {
        return throw_dom(vm, "SyntaxError", &format!("Failed to set the 'href' property on 'Location': '{input}' is not a valid URL."));
    };
    if url.contains('#') && strip_fragment(&url) == strip_fragment(&c.url) && c.readiness == Readiness::Complete {
        let doc = c.document;
        tree::update(id, |c| c.url = url.clone());
        page(|p| {
            if let Some(m) = p.docs.get_mut(&doc) {
                m.url = url.clone();
            }
        });
        if let Some(t) = target_key(id) {
            page(|p| p.tasks.push_back(Task::Event(t, "hashchange".into(), false)));
        }
        return Ok(());
    }
    queue_nav(id, url, None);
    Ok(())
}

fn queue_nav(ctx: ContextId, url: String, srcdoc: Option<String>) {
    load::forget(ctx);
    NAVS.with(|q| {
        let mut q = q.borrow_mut();
        q.retain(|n| n.ctx != ctx);
        q.push(NavRequest { ctx, url, srcdoc, by: None });
    });
}

/// Queues a navigation a document of `origin` in another engine asked for.
fn queue_nav_by(ctx: ContextId, url: String, origin: String) {
    queue_nav(ctx, url, None);
    NAVS.with(|q| q.borrow_mut().iter_mut().filter(|n| n.ctx == ctx).for_each(|n| n.by = Some(origin.clone())));
}

fn is_about_blank(u: &str) -> bool {
    u.split(['#', '?']).next() == Some("about:blank")
}

/// HTML §4.8.5 "process the iframe attributes" for child `id` of element `el`.
fn process_attributes(id: ContextId, el: usize, initial: bool) {
    let src = dom::attr_value(el, "src");
    let srcdoc = dom::attr_value(el, "srcdoc");
    tree::update(id, |c| c.seen_attrs = (src.clone(), srcdoc.clone()));
    if let Some(sd) = srcdoc {
        queue_nav(id, "about:srcdoc".into(), Some(sd));
        return;
    }
    let url = src.as_deref().map(str::trim).filter(|v| !v.is_empty()).and_then(|v| dom::resolve_url(dom::node_document(el), v));
    match url {
        Some(u) if !is_about_blank(&u) => queue_nav(id, u, None),
        _ if initial => {
            // The iframe load event steps for the initial about:blank.
            page(|p| p.tasks.push_back(Task::Event(TargetKey::Node(el), "load".into(), false)));
        }
        _ => queue_nav(id, "about:blank".into(), None),
    }
}

// =================================================================================================
// The browsing-context task source
// =================================================================================================

/// Brings the tree in line with the DOM: destroys the contexts whose containers left their documents,
/// creates the contexts of newly connected `<iframe>`s, re-processes changed `src`/`srcdoc`. A no-op
/// when the DOM has not changed since the last scan. Returns how many contexts changed.
fn scan(vm: &mut Vm) -> usize {
    let key = || (page(|p| p.version), with_doc(|d| d.nodes.len()));
    if LAST_SCAN.with(Cell::get) == key() || SCANNING.with(|b| b.replace(true)) {
        return 0;
    }
    let mut n = 0;
    for c in tree::all() {
        if c.id == TOP || tree::get(c.id).is_none() {
            continue;
        }
        if !container_live(&c) {
            discard(vm, c.id);
            n += 1;
        }
    }
    let mut queue = vec![TOP];
    queue.extend(aux_roots());
    let mut i = 0;
    while i < queue.len() {
        let id = queue[i];
        i += 1;
        let Some(c) = tree::get(id) else { continue };
        let iframes: Vec<usize> = with_doc(|d| {
            d.query_all(NodeId(c.document), |d, x| d.element(x).is_some_and(|e| e.is_html("iframe"))).into_iter().map(|x| x.0).collect()
        });
        for el in iframes {
            match tree::by_container(el) {
                None => {
                    if let Some(child) = create_child(vm, id, el) {
                        process_attributes(child, el, true);
                        n += 1;
                    }
                }
                Some(child) => {
                    let src = dom::attr_value(el, "src");
                    let srcdoc = dom::attr_value(el, "srcdoc");
                    let seen = tree::get(child).map(|c| c.seen_attrs).unwrap_or_default();
                    if seen.1 != srcdoc || (seen.0 != src && src.is_some()) {
                        process_attributes(child, el, false);
                        n += 1;
                    } else if seen.0 != src {
                        tree::update(child, |c| c.seen_attrs = (src, srcdoc));
                    }
                }
            }
        }
        queue.extend(tree::children(id));
    }
    LAST_SCAN.with(|l| l.set(key()));
    SCANNING.with(|b| b.set(false));
    if n > 0 {
        windows::publish();
    }
    n
}

/// The tree current before a getter answers (`contentWindow`, `frames[i]`, `length`, …).
pub fn ensure(vm: &mut Vm) {
    if crate::js::engine_poisoned() {
        return;
    }
    scan(vm);
}

/// The browsing-context task source: the scan, then every queued navigation (each a task: fetch,
/// populate, scripts, `DOMContentLoaded`, `load` at the window, `load` at the iframe). Called first in
/// every `event_loop::fire_due_timers`. Returns how many tasks ran.
pub fn service(vm: &mut Vm) -> usize {
    if crate::js::engine_poisoned() || SERVICING.with(|b| b.replace(true)) {
        return 0;
    }
    let mut n = scan(vm) + remote::service(vm) + load::service(vm);
    // AETHERWPT3 (SR138): "definitely close" each auxiliary context whose close() ran (HTML §7.3.1.5: prompt to
    // unload, then destroy — `beforeunload`, then `pagehide` / `unload` children first).
    let closes: Vec<ContextId> = CLOSES.with(|c| std::mem::take(&mut *c.borrow_mut()));
    for id in closes {
        if let Some(t) = target_key(id) {
            events::fire_simple_cancelable(vm, t, "beforeunload");
        }
        discard(vm, id);
        n += 1;
    }
    let navs: Vec<NavRequest> = NAVS.with(|q| std::mem::take(&mut *q.borrow_mut()));
    for nav in navs {
        if crate::js::engine_poisoned() {
            break;
        }
        if navigate_now(vm, nav) {
            n += 1;
        }
    }
    SERVICING.with(|b| b.set(false));
    n
}

/// "Destroy a child navigable" for `id` (descendants first): `pagehide` and `unload` at its window,
/// then the context leaves the tree. Its realm and global live on for script that still holds them.
fn discard(vm: &mut Vm, id: ContextId) {
    for k in tree::children(id) {
        discard(vm, k);
    }
    if tree::get(id).is_none() {
        return;
    }
    unload_events(vm, id, false);
    tree::remove(id);
    load::forget(id);
    NAVS.with(|q| q.borrow_mut().retain(|n| n.ctx != id));
}

/// The events of unloading context `id`'s active document (HTML §7.4.2.4): `beforeunload` (only when
/// a navigation replaces it), `pagehide`, `unload`.
fn unload_events(vm: &mut Vm, id: ContextId, navigating: bool) {
    let Some(t) = target_key(id) else { return };
    if navigating {
        events::fire_simple_cancelable(vm, t, "beforeunload");
    }
    events::fire_simple(vm, t, "pagehide", false, false);
    events::fire_simple(vm, t, "unload", false, false);
    crate::js::checkpoint(vm);
}

fn escape_text(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The markup a response becomes (HTML §7.4.6 "loading a document" by type): HTML as is, XML parsed
/// as HTML (ledgered), plain text in a `<pre>`, an image in an `<img>`. OPENANYTYPE (SR408): an image is tested before
/// XML (an `image/svg+xml` document is drawn by the image path, not parsed as markup), and `video/*` / `audio/*` is a
/// media document (HTML §7.4.6.4: the media element of the response's URL, with controls); the open verb's local files
/// (`chrome::host` `local_any`) are its second caller.
pub(crate) fn markup_for(r: &crate::api::fetch::SubDocument) -> String {
    let ct = r.content_type.as_str();
    if ct.is_empty() || ct.contains("html") && !ct.contains("xml") {
        return r.body.clone();
    }
    if ct.starts_with("image/") {
        return format!("<html><body style=\"margin:0\"><img src=\"{}\"></body></html>", escape_text(&r.url).replace('"', "&quot;"));
    }
    if ct.starts_with("video/") || ct.starts_with("audio/") {
        let tag = if ct.starts_with("video/") { "video" } else { "audio" };
        return format!("<html><body style=\"margin:0\"><{tag} src=\"{}\" controls autoplay></{tag}></body></html>", escape_text(&r.url).replace('"', "&quot;"));
    }
    if ct.contains("xml") {
        crate::ledger::record_dom("frames-xml-parsed-as-html");
        return r.body.clone();
    }
    format!("<html><head></head><body><pre>{}</pre></body></html>", escape_text(&r.body))
}

/// Percent-decodes a `javascript:` URL's script.
fn percent_decode(v: &str) -> String {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&v[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One navigation of a child context (HTML §7.4.2), run as a task. False when nothing happened.
fn navigate_now(vm: &mut Vm, nav: NavRequest) -> bool {
    let Some(c) = tree::get(nav.ctx) else { return false };
    // AETHERWPT3 (SR138): an auxiliary context has no container.
    let container = c.container;
    if container.is_none() && !is_aux(nav.ctx) {
        return false;
    }
    if is_aux(nav.ctx) && !["about:", "data:", "blob:", "javascript:"].iter().any(|s| nav.url.starts_with(s)) {
        tab::leaves(nav.ctx, nav.url); // SR1949: a tab of the shell's
        return true;
    }
    if !container_live(&c) {
        return false;
    }
    // The nesting guard: a URL an ancestor already shows is not navigated to.
    if !nav.url.starts_with("about:") && !nav.url.starts_with("javascript:") {
        let me = strip_fragment(&nav.url).to_string();
        let around = crate::frame_identity::get().map(|i| i.ancestors).unwrap_or_default();
        if tree::ancestors(nav.ctx).into_iter().map(url_of).chain(around).any(|a| strip_fragment(&a) == me) {
            crate::ledger::record_dom("frames-recursive-navigation-refused");
            return false;
        }
    }
    let parent_origin = c.parent.map(origin_of).unwrap_or_else(|| c.origin.clone());
    let sandbox = sandbox_of(&c);
    // SR1773: an address of the web is asked for elsewhere, and the answer comes later (`load::service`).
    let bare = nav.url.split(':').next().unwrap_or("").to_ascii_lowercase();
    if matches!(bare.as_str(), "http" | "https") && nav.srcdoc.is_none() {
        if !load::begin(&c, &nav.url, nav.by.as_deref()) {
            load::refused(vm, &c);
        }
        return true;
    }
    load::forget(nav.ctx);
    if bare == "file" && !crate::js::page_url().starts_with("file:") {
        crate::ledger::record_dom("frame-file-refused");
        crate::js::host::console_out(2, &format!("Not allowed to load local resource: {}", crate::js::clip(&nav.url, 120)));
        return false;
    }
    if matches!(bare.as_str(), "data" | "blob") && !load::may_show(&c, &nav.url) {
        load::refused(vm, &c);
        return true;
    }
    // `javascript:` URLs: the script runs in the context's realm; a string result is the new document.
    // AETHERWPT3 (SR138): the encoding the response was decoded from (HTML §13.2.3), for document.characterSet.
    let mut charset: &'static str = "UTF-8";
    let (url, markup, ctype, origin) = if let Some(sd) = nav.srcdoc {
        ("about:srcdoc".to_string(), sd, "text/html".to_string(), parent_origin)
    } else if is_about_blank(&nav.url) {
        (nav.url.clone(), String::new(), "text/html".to_string(), nav.by.unwrap_or(parent_origin))
    } else if let Some(code) = nav.url.strip_prefix("javascript:") {
        // SR1743: a document in an engine of its own is of another origin than whoever asks (HTML 7.4.2.3.2: no road).
        if sandbox.is_some_and(|s| !s.scripts) || tree::is_remote(nav.ctx) || !scripts_allowed(c.document) {
            return false;
        }
        let Some(realm) = realm_of(nav.ctx) else { return false };
        let src = percent_decode(code);
        let saved = vm.cur_realm;
        vm.cur_realm = realm;
        let r = crate::js::run_classic(vm, &src, "javascript-url");
        vm.cur_realm = saved;
        match r {
            Ok(Value::String(st)) => (c.url.clone(), st.to_rust(), "text/html".to_string(), origin_of(nav.ctx)),
            _ => return true,
        }
    } else {
        match crate::api::fetch::fetch_subdocument(&nav.url) {
            Ok(r) => {
                charset = r.charset;
                let o = if r.url.starts_with("data:") { "null".to_string() } else { tree::url_origin(&r.url) };
                let m = markup_for(&r);
                (r.url.clone(), m, if r.content_type.is_empty() { "text/html".to_string() } else { r.content_type.clone() }, o)
            }
            Err(e) => {
                crate::ledger::record_dom(&format!("frames-fetch-failed:{}", crate::js::clip(&nav.url, 48)));
                if std::env::var("UNAOS_JSDEBUG").is_ok() {
                    eprintln!("[frames] fetch {} failed: {e}", nav.url);
                }
                (nav.url.clone(), String::new(), "text/html".to_string(), tree::url_origin(&nav.url))
            }
        }
    };
    enter(vm, &c, remote::Given { url: &url, markup: &markup, charset, origin: &origin, sandbox, headers: &[] }, &ctype);
    true
}

/// The sandbox a document in context `c` is in, by the attribute as it is now and what is around it.
fn sandbox_of(c: &tree::BrowsingContext) -> Option<Sandbox> {
    match c.container {
        Some(el) => Sandbox::within(c.parent.and_then(tree::get).and_then(|p| p.sandbox), dom::attr_value(el, "sandbox").map(|v| Sandbox::parse(&v))),
        None => c.sandbox,
    }
}

/// Context `c` gets document `d`, in an engine of its own or here.
fn enter(vm: &mut Vm, c: &tree::BrowsingContext, d: remote::Given, ctype: &str) {
    // The document being replaced unloads (one in an engine of its own ends with its engine).
    if c.readiness != Readiness::InitialBlank && !tree::is_remote(c.id) {
        unload_events(vm, c.id, true);
    }
    let origin = if d.sandbox.is_some_and(|s| !s.same_origin) || d.origin == "null" { format!("null#{}", c.id) } else { d.origin.to_string() };
    let d = remote::Given { origin: &origin, ..d };
    if !remote::offer(vm, c, d) {
        show(vm, c.id, d, ctype);
    }
}

/// The document that a navigation of context `id` got, shown by this engine: parsed, its scripts run, its events fired.
fn show(vm: &mut Vm, id: ContextId, d: remote::Given, ctype: &str) {
    let remote::Given { url, markup, charset, origin, sandbox, .. } = d;
    let container = tree::get(id).and_then(|c| c.container);
    if tree::same_origin(origin, &origin_of(TOP)) { windows::make_own(vm, id) } else { windows::make_other(vm, id) }
    // A new Document for the new entry.
    let doc = dom::new_document(true, ctype, url);
    let quirks = populate(doc, markup);
    page(|p| {
        if let Some(m) = p.docs.get_mut(&doc) {
            m.quirks = quirks;
            m.charset = charset.to_string();
        }
    });
    tree::update(id, |c| {
        c.document = doc;
        c.url = url.to_string();
        c.origin = origin.to_string();
        c.sandbox = sandbox;
        c.readiness = Readiness::Loading;
    });
    JS.with(|j| {
        if let Some(jc) = j.borrow_mut().get_mut(&id) {
            jc.last_doc = doc;
        }
    });
    run_scripts(vm, id, doc);
    // "The end" of the nested document, then the iframe load event steps.
    tree::update(id, |c| c.readiness = Readiness::Complete);
    events::fire_simple(vm, TargetKey::Node(doc), "DOMContentLoaded", true, false);
    crate::js::checkpoint(vm);
    if let Some(t) = target_key(id) {
        events::fire_simple(vm, t, "load", false, false);
        crate::js::checkpoint(vm);
    }
    if let Some(container) = container {
        if tree::get(id).is_some_and(|c| container_live(&c)) {
            events::fire_simple(vm, TargetKey::Node(container), "load", false, false);
            crate::js::checkpoint(vm);
        }
    }
}

/// Whether script element `el` is a classic script (HTML §4.12.1.1 steps 8–11); Some(false) for a
/// module, None for a data block.
fn script_kind(el: usize) -> Option<bool> {
    let ty = dom::attr_value(el, "type");
    let lang = dom::attr_value(el, "language");
    let essence = match (ty, lang) {
        (Some(t), _) if !t.trim().is_empty() => t.trim().to_ascii_lowercase(),
        (None, Some(l)) if !l.is_empty() => format!("text/{}", l.to_ascii_lowercase()),
        _ => return Some(true),
    };
    let essence = essence.split(';').next().unwrap_or("").trim().to_string();
    if essence == "module" {
        return Some(false);
    }
    let js = essence.ends_with("javascript") || essence.ends_with("ecmascript") || essence.starts_with("text/javascript1.") || matches!(essence.as_str(), "text/jscript" | "text/livescript");
    js.then_some(true)
}

fn inline_text(el: usize) -> String {
    with_doc(|d| {
        d.children(NodeId(el))
            .filter_map(|c| match d.data(c) {
                html_core::NodeData::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Runs nested document `doc`'s classic scripts in tree order, in context `id`'s realm, with
/// `document.currentScript` set; an external script's `load`/`error` fires at its element.
fn run_scripts(vm: &mut Vm, id: ContextId, doc: usize) {
    let Some(realm) = realm_of(id) else { return };
    let scripts: Vec<usize> = with_doc(|d| {
        d.query_all(NodeId(doc), |d, x| d.element(x).is_some_and(|e| e.is_html("script"))).into_iter().map(|x| x.0).collect()
    });
    if !scripts.iter().any(|&el| script_kind(el).is_some()) || !scripts_allowed(doc) {
        return;
    }
    for el in scripts {
        if crate::js::engine_poisoned() {
            break;
        }
        // A script an earlier one removed (or a document.write re-open replaced) does not run.
        if dom::root_of(el) != doc {
            continue;
        }
        match script_kind(el) {
            Some(true) => {}
            Some(false) => {
                crate::ledger::record_js("frames-module-script-skipped");
                continue;
            }
            None => continue,
        }
        if dom::attr_value(el, "nomodule").is_some() {
            continue;
        }
        let (src, external) = match dom::attr_value(el, "src") {
            Some(v) => {
                let fetched = dom::resolve_url(doc, &v).map(|u| match crate::js::muted::fetched_ahead(&u, false) {
                    Some(t) => crate::security::reach::script(&u, false).map(|()| t),
                    None => crate::js::host::fetch_script_text(&u),
                });
                match fetched {
                    Some(Ok(t)) => (t, true),
                    _ => {
                        events::fire_simple(vm, TargetKey::Node(el), "error", false, false);
                        continue;
                    }
                }
            }
            None => {
                let t = inline_text(el);
                if t.is_empty() {
                    continue;
                }
                (t, false)
            }
        };
        let saved = vm.cur_realm;
        vm.cur_realm = realm;
        let prev = page(|p| p.current_script.replace(el));
        let _ = crate::js::run_classic(vm, &src, "frame-script");
        page(|p| p.current_script = prev);
        vm.cur_realm = saved;
        if external {
            events::fire_simple(vm, TargetKey::Node(el), "load", false, false);
        }
    }
}

// =================================================================================================
// HTMLIFrameElement
// =================================================================================================

fn iframe_content_document(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    ensure(vm);
    let Some(id) = tree::by_container(el) else { return Ok(Value::Null) };
    let inc = incumbent(vm);
    if !same_origin(inc, id) {
        return Ok(Value::Null);
    }
    match tree::get(id) {
        Some(c) => Ok(wrap(vm, c.document)),
        None => Ok(Value::Null),
    }
}

fn iframe_content_window(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    ensure(vm);
    match tree::by_container(el) {
        Some(id) => Ok(window_for(vm, id)),
        None => Ok(Value::Null),
    }
}

/// `loading` reflects the enumerated attribute (invalid and missing value default "eager").
fn iframe_loading_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    let lazy = dom::attr_value(el, "loading").is_some_and(|v| v.eq_ignore_ascii_case("lazy"));
    Ok(s(if lazy { "lazy" } else { "eager" }))
}

fn iframe_loading_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    dom::set_attr(vm, el, "loading", &v);
    Ok(Value::Undefined)
}

/// The `sandbox` token list, cached under a number of its own (`js/dom.rs` has the others).
const SO_SANDBOX: u8 = 80;

/// `iframe.sandbox` ([SameObject, PutForwards=value] DOMTokenList; LEDGER SR1771): without it a script that sandboxes a frame
/// before it loads it sandboxed nothing.
fn iframe_sandbox_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    Ok(dom::cached(vm, el, SO_SANDBOX, |vm| dom::make_collection(vm, dom::CK_TOKENS, el, "sandbox", "")))
}

fn iframe_sandbox_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = dom::this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    dom::set_attr(vm, el, "sandbox", &v);
    Ok(Value::Undefined)
}

// =================================================================================================
// Installation (top realm)
// =================================================================================================

/// Installs the frames surface into the top realm (`window::install` calls it last): the helpers, the
/// top context's record, and `HTMLIFrameElement`'s `contentDocument` / `contentWindow` /
/// `getSVGDocument()` / `loading`.
pub fn install(vm: &mut Vm) {
    if let Err(e) = vm.run_script_str(message::PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("frames-prelude-failed:{}", crate::js::clip(&m, 64)));
        eprintln!("[aether] frames prelude failed: {m}");
    }
    let g = vm.realm().global;
    let c = vm.get(g, &PropertyKey::from_str("__aether_clone")).ok().and_then(|v| v.as_object());
    if let Some(c) = c {
        root(vm, Value::Object(c));
        HELPERS.with(|h| h.set(Some(c)));
    }
    let realm = vm.cur_realm;
    JS.with(|j| {
        j.borrow_mut().insert(TOP, JsCtx { realm, global: g, serial: 0, last_doc: dom::main_doc(), location: None, other: false, told: None, refused: None });
    });
    if let Some(i) = dom::iface("HTMLIFrameElement") {
        idl::attr(vm, i.proto, "contentDocument", iframe_content_document, None);
        idl::attr(vm, i.proto, "contentWindow", iframe_content_window, None);
        idl::attr(vm, i.proto, "loading", iframe_loading_get, Some(iframe_loading_set));
        idl::attr(vm, i.proto, "sandbox", iframe_sandbox_get, Some(iframe_sandbox_set));
        idl::op(vm, i.proto, "getSVGDocument", 0, iframe_content_document);
    }
}

// ---- AETHERWINDOWLOADWAITSSUBRESOURCES (LEDGER SR1236): the queued-navigation fact the window's load reads (named tail block) ----

/// AETHERWINDOWLOADWAITSSUBRESOURCES (SR1236): a navigation of a context under the top is queued on `NAVS` and not yet run
/// by [`service`] (an auxiliary context's never holds the opener's load). Read by `js::loader::load_blocked`.
pub fn navs_pending() -> bool {
    tree::loading() || NAVS.with(|q| q.borrow().iter().any(|n| tree::ancestors(n.ctx).contains(&TOP)))
}

// ---- AETHERJSREALMSTORESREST2 (LEDGER SR1232): the browsing-context script state and the frame tree it indexes follow the engine running script (named tail block) ----
pub(in crate::js) fn realm_swap(r: &mut crate::js::Realm) { crate::js::swap_ref(&JS, &mut r.js_frames); crate::js::swap_ref(&NAVS, &mut r.navs); crate::js::swap_cell(&LAST_SCAN, &mut r.last_scan); crate::js::swap_cell(&HELPERS, &mut r.frames_helpers); windows::realm_swap(&mut r.frame_windows); follow::realm_swap(&mut r.frame_focus); crate::js::swap_ref(&AUX, &mut r.aux); crate::js::swap_ref(&CLOSES, &mut r.closes); tree::realm_swap(&mut r.frame_tree); }
