//! Script processing (HTML §4.12.1) driven by the HTML parser, `document.write` (§8.4.3), and the end
//! of parsing (§13.2.7).
//!
//! The document is parsed by html_core one token at a time ([`html_core::TreeBuilder::step_token`]).
//! When the tree builder pops a `<script>` at its end tag, the element is *prepared*:
//!
//! - inline classic scripts run at once (parser-blocking), with `document.currentScript` the element;
//! - external classic scripts without `defer`/`async` are parser-blocking: fetched (pre-fetched by the
//!   page load when possible, else synchronously through http_core / the file system) and run before
//!   the parser continues; a `load` (or `error`) event follows at the element;
//! - `defer` classic scripts and (non-`async`) module scripts, inline or external, join the "list of
//!   scripts that will execute when the document has finished parsing", in document order;
//! - `async` scripts join the "set of scripts that will execute as soon as possible" and run as tasks
//!   once parsing has finished (every resource is already available, so "as soon as possible" is the
//!   first turn after the parser yields).
//!
//! While a parser-inserted script runs, `document.write` inserts its markup at the insertion point
//! (the tokenizer position just after `</script>`) and spins the parser over exactly that input
//! before returning; a script written that way runs nested, and a written external script becomes the
//! pending parsing-blocking script, run when the writing script returns.
//!
//! Scripts inserted through DOM methods ("non-parser-inserted") are prepared when they become connected
//! (inline classic: at once; external or module: queued as tasks); scripts parsed by `innerHTML`,
//! `DOMParser` and friends are marked "already started" and never run.
//!
//! The arena: html_core's `TreeBuilder` owns the `Document` it builds. The page arena (what wrappers and
//! layout see) holds that same document whenever JavaScript can run: the loader swaps it into the arena
//! around every script and back to the tree builder for parsing.

use super::dom::{self, attr_value, with_doc};
use super::idl::throw_dom;
use super::{page, Engine, TargetKey};
use crate::dom::NodeRef;
use html_core::{Document, NodeId, Step, TokenizerOpts, Tokenizer, TreeBuilder};
use js_core::vm::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How a prepared script runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptKind {
    Classic,
    Module,
    /// `<script type="importmap">` (HTML §4.12.1.1 step 11; registered at once when prepared — AETHERJS2).
    ImportMap,
}

/// A prepared script element's record.
#[derive(Clone, Debug)]
pub struct ScriptRec {
    pub kind: ScriptKind,
    pub url: Option<String>,
    /// The source (inline text, or the fetched resource); Err for a failed fetch.
    pub source: Option<Result<String, String>>,
    pub external: bool,
}

pub(super) struct ParserCtx {
    tb: TreeBuilder,
    tz: Tokenizer,
    /// The document node the parser builds into is `Document::ROOT` of the main arena.
    /// A written external script waiting to block the parser.
    blocking: Option<usize>,
    /// The list of scripts that will execute when the document has finished parsing.
    deferred: Vec<usize>,
    /// The set of scripts that will execute as soon as possible.
    asap: Vec<usize>,
    /// The parser is inside an "end of script" (a script it prepared is running).
    nesting: u32,
}

thread_local! {
    static PARSER: RefCell<Option<Box<ParserCtx>>> = const { RefCell::new(None) };
    static SCRIPTS: RefCell<HashMap<usize, ScriptRec>> = RefCell::new(HashMap::new());
    /// `document.open()`ed documents with no parser: their written markup so far.
    static OPENED: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    /// The executing script is external and was not inserted by the parser (`document.write` is ignored).
    static EXTERNAL_ASYNC_RUNNING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The arena length up to which the parser's insertions have been handed to the DOM hooks (nodes
    /// at or past it were created since: by the parser, or by a script — see [`parser_inserted`]).
    static PARSED_UPTO: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Every node created so far is known to the DOM hooks (a script's nodes went through the binding's
/// own mutation algorithms; only what the parser makes from here on is new to them).
fn mark_parsed_upto() {
    let n = with_doc(|d| d.nodes.len());
    PARSED_UPTO.with(|w| w.set(n));
}

/// The parser's insertions since the last call, handed to the DOM's insertion hooks (AETHERDEBT SR93,
/// the AETHERSHADOW owed loader hook). The tree builder works on the document while it is out of the
/// page arena, so nothing it inserts passes through the binding's mutation algorithms; here, each time
/// the document comes back to the arena (a script end tag, a `document.write` returning, EOF), the
/// nodes created since then are walked once:
///
/// - template contents ownership: a new subtree under a template's contents takes that contents'
///   node document; a new `<template>`'s contents take the template contents owner;
/// - declarative shadow roots for the templates that are closed (not an ancestor of `current`, the
///   script the parser stopped at — the parser may still be appending into an open one);
/// - for each new node whose parent existed before (the top of an inserted subtree), DOM "insert"'s
///   steps (`dom::inserted_steps`): the childList record for MutationObservers (one record per node,
///   as the parser inserts them one at a time), slot assignment, and connectedCallback / upgrade for
///   the custom elements that became connected (a definition registered before the parser reached
///   the element now upgrades it, HTML §13.2.6.1 "create an element for the token" at the next
///   script boundary); a new declarative shadow root under an older host is connected the same way;
/// - `settle`: the observer microtask and the custom element reactions run before `current` does.
fn parser_inserted(vm: &mut Vm, current: Option<usize>) {
    let from = PARSED_UPTO.with(|w| w.get());
    let to = with_doc(|d| d.nodes.len());
    if from >= to {
        return;
    }
    // Template contents ownership.
    let tops: Vec<(usize, usize)> = with_doc(|d| {
        (from..to).filter_map(|i| d.parent(NodeId(i)).filter(|p| p.0 < from).map(|p| (i, p.0))).collect()
    });
    for &(n, p) in &tops {
        let doc = dom::node_document(p);
        if doc != dom::main_doc() {
            let ids: Vec<usize> = with_doc(|d| std::iter::once(NodeId(n)).chain(d.descendants(NodeId(n))).map(|i| i.0).collect());
            for i in ids {
                dom::set_node_doc(i, doc);
            }
        }
    }
    let templates: Vec<usize> =
        with_doc(|d| (from..to).filter(|&i| d.element(NodeId(i)).is_some_and(|e| e.template_contents.is_some())).collect());
    for t in templates {
        dom::set_template_contents_doc(t, dom::node_document(t));
    }
    // Declarative shadow roots: templates that are closed.
    let open: Vec<usize> = match current {
        Some(c) => with_doc(|d| {
            let mut v = Vec::new();
            let mut cur = Some(NodeId(c));
            while let Some(n) = cur {
                v.push(n.0);
                cur = d.parent(n).or_else(|| {
                    (0..d.nodes.len()).find(|&i| d.element(NodeId(i)).and_then(|e| e.template_contents) == Some(n)).map(NodeId)
                });
            }
            v
        }),
        None => Vec::new(),
    };
    let fresh = |i: usize| i >= from && !open.contains(&i);
    super::shadow::attach_declarative_where(Document::ROOT.0, &fresh);
    let end = with_doc(|d| d.nodes.len());
    PARSED_UPTO.with(|w| w.set(end));
    for i in from..end { super::html::img_update_data(i); } // AETHERIMGLOADEVENT (SR1217): parser-inserted imgs queue their load / error (run in the_end's spin, before window load)
    // DOM "insert" steps for the top of each inserted subtree (still in the tree after the pass).
    with_doc(|d| {
        for i in from..end {
            let n = NodeId(i);
            match d.parent(n) {
                Some(p) if p.0 < from => {
                    crate::dom::inserted_steps(d, p, &[n], d.prev_sibling(n), d.next_sibling(n));
                }
                None => {
                    if let Some(h) = crate::dom::shadow::host_of(d, n).filter(|h| h.0 < from) {
                        crate::dom::shadow::refresh(d, n);
                        if crate::dom::shadow::is_connected(d, h) {
                            crate::dom::custom::connected(d, n);
                        }
                    }
                }
                _ => {}
            }
        }
    });
    super::mutation::settle(vm);
}

fn arena() -> crate::dom::Arena {
    dom::arena()
}

/// Moves the document out of the tree builder into the page arena (JavaScript may now run).
fn doc_to_arena(ctx: &mut ParserCtx) {
    std::mem::swap(&mut ctx.tb.doc, &mut *arena().borrow_mut());
}

/// Moves the document back to the tree builder (parsing continues).
fn doc_to_parser(ctx: &mut ParserCtx) {
    std::mem::swap(&mut ctx.tb.doc, &mut *arena().borrow_mut());
}

/// Runs `f` with the parser context taken out of its slot (so that a nested `document.write` can
/// take it again), putting it back after.
fn with_ctx<R>(f: impl FnOnce(&mut ParserCtx) -> R) -> Option<R> {
    let mut ctx = PARSER.with(|p| p.borrow_mut().take())?;
    let r = f(&mut ctx);
    PARSER.with(|p| *p.borrow_mut() = Some(ctx));
    Some(r)
}

fn take_ctx() -> Option<Box<ParserCtx>> {
    PARSER.with(|p| p.borrow_mut().take())
}

fn put_ctx(ctx: Box<ParserCtx>) {
    PARSER.with(|p| *p.borrow_mut() = Some(ctx));
}

// =================================================================================================
// Loading a document
// =================================================================================================

/// What the shell pre-fetched for a page: external script sources by absolute URL.
#[derive(Default, Clone)]
pub struct Prefetched {
    pub scripts: HashMap<String, String>,
}

/// Loads `html` as the document at `url`: parses it with script execution interleaved, runs "the
/// end" (deferred scripts, DOMContentLoaded, async scripts, load), and drains the boot event loop.
/// Returns the document and its engine.
pub fn load(url: &str, html: &str, pre: Prefetched, viewport: (f32, f32), external_css: Vec<String>) -> (NodeRef, Engine) {
    SCRIPTS.with(|s| s.borrow_mut().clear());
    OPENED.with(|s| s.borrow_mut().clear());
    PARSER.with(|p| *p.borrow_mut() = None);
    super::cssom::reset();
    let arena: crate::dom::Arena = Rc::new(RefCell::new(Document::new()));
    let doc = NodeRef::from_arena(arena.clone(), Document::ROOT);
    let mut engine = Engine::with_viewport(doc.clone(), viewport.0, viewport.1, external_css);
    engine.set_location(url);
    page(|p| p.script_sources = pre.scripts);

    // UNAOS_JSPRELUDE=<file>: a diagnostic script of our own, before the page's, in the same realm.
    if let Ok(path) = std::env::var("UNAOS_JSPRELUDE") {
        match std::fs::read_to_string(&path) {
            Ok(src) => {
                if let Err(e) = engine.execute(&src) {
                    eprintln!("[jsprelude] ERR: {e}");
                }
            }
            Err(e) => eprintln!("[jsprelude] cannot read {path}: {e}"),
        }
    }

    // Virtual time stands still while the document loads (scripts take no page time, as under
    // Chromium's virtual time): a timer a script arms fires on the page clock's next advance — after
    // `load` unless it is already due — whatever the host's speed. The clock runs again after load.
    let was_frozen = crate::event_loop::clock_frozen();
    crate::event_loop::freeze_clock();
    let tb = TreeBuilder::new(crate::dom::parse_opts());
    let tz = Tokenizer::from_str(html, TokenizerOpts { processing_instructions: false });
    let mut ctx = Box::new(ParserCtx { tb, tz, blocking: None, deferred: Vec::new(), asap: Vec::new(), nesting: 0 });
    // The tree builder starts with the (empty) document; the arena holds a placeholder while parsing.
    doc_to_parser(&mut ctx);
    // Everything the new document holds before the first token is known to the hooks.
    let known = ctx.tb.doc.nodes.len();
    PARSED_UPTO.with(|w| w.set(known));
    put_ctx(ctx);
    parse_until_eof(&mut engine.vm);
    the_end(&mut engine, was_frozen);
    (doc, engine)
}

/// The main parse loop: tokens until EOF, preparing each script the tree builder hands over.
fn parse_until_eof(vm: &mut Vm) {
    loop {
        let Some(mut ctx) = take_ctx() else { return };
        let step = ctx.tb.step_token(&mut ctx.tz, None);
        let ready = ctx.tb.script_ready.take();
        if let Some(el) = ready {
            doc_to_arena(&mut ctx);
            put_ctx(ctx);
            parser_inserted(vm, Some(el.0));
            prepare_parser_script(vm, el.0);
            // A written external script blocks the parser until it has run.
            loop {
                let blocking = with_ctx(|c| c.blocking.take()).flatten();
                match blocking {
                    Some(b) => {
                        run_script_now(vm, b);
                    }
                    None => break,
                }
            }
            mark_parsed_upto();
            let Some(mut ctx) = take_ctx() else { return };
            doc_to_parser(&mut ctx);
            put_ctx(ctx);
            continue;
        }
        if step == Step::Eof {
            ctx.tb.finish();
            doc_to_arena(&mut ctx);
            // Keep the context (with the deferred lists) for the end; the arena now owns the doc.
            put_ctx(ctx);
            parser_inserted(vm, None);
            return;
        }
        put_ctx(ctx);
    }
}

/// The script's type (HTML §4.12.1.1 "prepare the script element" steps 8–11): classic, module, or
/// not a script at all (a data block).
fn script_kind(el: usize) -> Option<ScriptKind> {
    let ty = attr_value(el, "type");
    let lang = attr_value(el, "language");
    let essence = match (ty, lang) {
        (Some(t), _) if !t.trim().is_empty() => t.trim().to_ascii_lowercase(),
        (None, Some(l)) if !l.is_empty() => format!("text/{}", l.to_ascii_lowercase()),
        _ => return Some(ScriptKind::Classic),
    };
    let essence = essence.split(';').next().unwrap_or("").trim().to_string();
    const JS: &[&str] = &[
        "application/ecmascript", "application/javascript", "application/x-ecmascript", "application/x-javascript",
        "text/ecmascript", "text/javascript", "text/javascript1.0", "text/javascript1.1", "text/javascript1.2",
        "text/javascript1.3", "text/javascript1.4", "text/javascript1.5", "text/jscript", "text/livescript",
        "text/x-ecmascript", "text/x-javascript",
    ];
    if JS.contains(&essence.as_str()) {
        return Some(ScriptKind::Classic);
    }
    if essence == "module" {
        return Some(ScriptKind::Module);
    }
    if essence == "importmap" {
        return Some(ScriptKind::ImportMap);
    }
    None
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

/// Fetches an external script's source: the page's pre-fetched set first, then the network/disk (with the
/// element's `crossorigin` and `integrity`, AETHERORIGIN SR86; a pre-fetched source has its integrity
/// checked by the caller).
fn fetch_source(url: &str, el: usize, kind: ScriptKind) -> Result<String, String> {
    crate::security::reach::script(url, kind == ScriptKind::Module)?; // SR2044
    let crossorigin = attr_value(el, "crossorigin");
    if let Some(s) = super::muted::fetched_ahead(url, kind == ScriptKind::Module || crossorigin.is_some()) { // SR2015
        super::timeline::note_resource(url, "script", s.len()); // AETHERWPT3 (SR138): Resource Timing §4.6
        return Ok(s);
    }
    let integrity = attr_value(el, "integrity").unwrap_or_default();
    let r = super::host::fetch_script(url, kind == ScriptKind::Module, crossorigin.as_deref(), &integrity);
    if let Ok(s) = &r {
        super::timeline::note_resource(url, "script", s.len());
    }
    if let Err(e) = &r {
        crate::ledger::record_js(&format!("script-fetch-failed:{}", super::clip(url, 48)));
        if std::env::var("UNAOS_JSDEBUG").is_ok() {
            eprintln!("[jsdebug] fetch {url} failed: {e}");
        }
    }
    r
}

/// Builds the script record of `el` (steps of "prepare the script element" that decide type, source
/// and URL). None when it is not a script to run.
fn make_record(el: usize) -> Option<ScriptRec> {
    let kind = script_kind(el)?;
    if kind == ScriptKind::Classic && attr_value(el, "nomodule").is_some() {
        return None;
    }
    match attr_value(el, "src") {
        Some(src) => {
            let url = dom::resolve_url(dom::node_document(el), &src);
            Some(ScriptRec { kind, url, source: None, external: true })
        }
        None => Some(ScriptRec { kind, url: None, source: Some(Ok(inline_text(el))), external: false }),
    }
}

/// "prepare the script element" for a parser-inserted script at its end tag.
fn prepare_parser_script(vm: &mut Vm, el: usize) {
    page(|p| {
        p.parser_inserted.insert(el);
    });
    if page(|p| p.started.contains(&el)) {
        return;
    }
    // A script with no src and empty text is not started (step 4); being parser-inserted, it never will be.
    if attr_value(el, "src").is_none() && inline_text(el).is_empty() {
        return;
    }
    page(|p| p.started.insert(el));
    let Some(rec) = make_record(el) else { return };
    if !dom::is_connected(el) {
        return;
    }
    let is_async = attr_value(el, "async").is_some();
    let is_defer = attr_value(el, "defer").is_some();
    let kind = rec.kind;
    let external = rec.external;
    SCRIPTS.with(|s| s.borrow_mut().insert(el, rec));
    let writing = with_ctx(|c| c.nesting).unwrap_or(0) > 0;
    match (kind, external) {
        (ScriptKind::Classic, false) => run_script_now(vm, el),
        (ScriptKind::Classic, true) if is_async => {
            with_ctx(|c| c.asap.push(el));
        }
        (ScriptKind::Classic, true) if is_defer => {
            with_ctx(|c| c.deferred.push(el));
        }
        (ScriptKind::Classic, true) => {
            if writing {
                // A script document.write wrote: it becomes the pending parsing-blocking script.
                with_ctx(|c| c.blocking = Some(el));
            } else {
                // §13.2.6.4.8: the parser waits for the pending parsing-blocking script — "spin the
                // event loop until … ready": the tasks and timers already due get their turns while
                // the script's fetch is outstanding.
                spin_event_loop(vm);
                run_script_now(vm, el);
            }
        }
        (ScriptKind::Module, _) if is_async => {
            with_ctx(|c| c.asap.push(el));
        }
        (ScriptKind::Module, _) => {
            with_ctx(|c| c.deferred.push(el));
        }
        // §4.12.1.1 step 32: an import map "immediately executes" — it must be in place before the
        // modules after it resolve their specifiers.
        (ScriptKind::ImportMap, _) => run_script_now(vm, el),
    }
}

/// One turn of the event loop while the parser waits: queued tasks, then the timers due now.
fn spin_event_loop(vm: &mut Vm) {
    let batch: Vec<super::Task> = page(|p| p.tasks.drain(..).collect());
    for t in batch {
        match t {
            super::Task::Script(id) => run_script_now(vm, id),
            super::Task::Event(target, ty, bubbles) => {
                super::events::fire_simple(vm, target, &ty, bubbles, false);
            }
            super::Task::Callback(r) => {
                let f = super::idl::rooted(vm, r);
                super::idl::unroot(vm, r);
                super::invoke(vm, "task", &f, &Value::Undefined, &[]);
            }
            super::Task::Rejection(r) => super::fire_rejection(vm, r, false),
            super::Task::RejectionHandled(r) => super::fire_rejection(vm, r, true),
        }
        super::checkpoint(vm);
    }
    crate::event_loop::fire_due_timers(vm);
    super::checkpoint(vm);
}

/// Fetches (when needed) and executes a prepared script, firing `load`/`error` for external ones.
fn run_script_now(vm: &mut Vm, el: usize) {
    let Some(mut rec) = SCRIPTS.with(|s| s.borrow().get(&el).cloned()) else { return };
    // AETHERORIGIN (SR86): the document's policies are (re)read and the page half armed before any script
    // runs; then CSP (inline: nonce/hash/'unsafe-inline'; external: the pre-request check) and mixed content
    // gate the element — a refused external script fires `error`, a refused inline one simply never runs.
    crate::security::csp::arm(vm);
    let gate_parser_inserted = page(|p| p.parser_inserted.contains(&el));
    let inline_src = if rec.external { None } else { rec.source.as_ref().and_then(|r| r.as_ref().ok()).cloned() };
    if !crate::security::script_allowed(el, rec.url.as_deref().filter(|_| rec.external), inline_src.as_deref(), gate_parser_inserted) {
        crate::security::csp::arm(vm);
        if rec.external {
            super::events::fire_simple(vm, TargetKey::Node(el), "error", false, false);
        }
        return;
    }
    if rec.kind == ScriptKind::ImportMap {
        // External import maps are not supported (§4.12.1.1 step 27: "fire an event named error").
        if rec.external {
            super::events::fire_simple(vm, TargetKey::Node(el), "error", false, false);
        } else {
            let text = rec.source.clone().and_then(|r| r.ok()).unwrap_or_default();
            register_import_map(vm, el, &text);
        }
        return;
    }
    if rec.source.is_none() {
        rec.source = Some(match &rec.url {
            Some(u) => fetch_source(u, el, rec.kind).and_then(|text| {
                // SRI on the text (a pre-fetched source included); eligible when same-origin or CORS-mode.
                let eligible = attr_value(el, "crossorigin").is_some()
                    || rec.kind == ScriptKind::Module
                    || crate::security::origin::Origin::of(u).same_origin(&crate::frame_identity::origin_of(&super::page_url()));
                if crate::security::script_integrity_ok(el, u, &text, eligible) { Ok(text) } else { Err("integrity".into()) }
            }),
            None => Err("unresolvable script URL".into()),
        });
        SCRIPTS.with(|s| s.borrow_mut().insert(el, rec.clone()));
    }
    let src = match rec.source.clone().unwrap() {
        Ok(s) => s,
        Err(_) => {
            super::events::fire_simple(vm, TargetKey::Node(el), "error", false, false);
            return;
        }
    };
    let debug = std::env::var("UNAOS_JSDEBUG").is_ok();
    if let Ok(dir) = std::env::var("UNAOS_JSDUMP") {
        let _ = std::fs::create_dir_all(&dir);
        let n = page(|p| p.started.len());
        let _ = std::fs::write(format!("{dir}/script-{n:03}.js"), &src);
    }
    let parser_inserted = page(|p| p.parser_inserted.contains(&el));
    if rec.external && !parser_inserted {
        EXTERNAL_ASYNC_RUNNING.with(|c| c.set(c.get() + 1));
    }
    let r = match rec.kind {
        ScriptKind::Classic => {
            let prev = page(|p| std::mem::replace(&mut p.current_script, Some(el)));
            let nest = with_ctx(|c| {
                c.nesting += 1;
            })
            .is_some();
            // HTML "execute the script element": currentScript stays set through "run the classic
            // script", whose "clean up after running script" performs the microtask checkpoint — so
            // microtasks the script queued still see it (Chromium agrees: oracle page 16).
            let r = super::run_classic(vm, &src, "script");
            if nest {
                with_ctx(|c| c.nesting -= 1);
            }
            page(|p| p.current_script = prev);
            r.map(|_| ())
        }
        ScriptKind::Module => run_module(vm, el, &rec, &src),
        ScriptKind::ImportMap => Ok(()),
    };
    if rec.external && !parser_inserted {
        EXTERNAL_ASYNC_RUNNING.with(|c| c.set(c.get().saturating_sub(1)));
    }
    if debug {
        let head: String = src.chars().take(60).filter(|c| !c.is_control()).collect();
        match &r {
            Ok(()) => eprintln!("[jsdebug] script ok | head: {head}"),
            Err(_) => eprintln!("[jsdebug] script ERR | head: {head}"),
        }
    }
    if rec.external {
        super::events::fire_simple(vm, TargetKey::Node(el), "load", false, false);
    }
}

/// HTML "register an import map" (§8.1.5.6) for an inline `<script type="importmap">`: the document's base
/// URL is the map's; a structurally invalid map is a TypeError reported like a script's, dropped entries
/// are console warnings.
fn register_import_map(vm: &mut Vm, el: usize, text: &str) {
    let base = dom::base_url(dom::node_document(el));
    match super::importmap::register(text, &base) {
        Ok(warnings) => {
            for w in warnings {
                super::host::console_out(1, &w);
            }
        }
        Err(msg) => {
            let e = vm.type_error(&msg);
            super::events::report_exception(vm, &e);
        }
    }
}

fn module_rejected(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let e = vm.arg(ctx, 0);
    super::events::report_exception(vm, &e);
    Ok(Value::Undefined)
}

/// Runs a module script (fetch-the-descendants through `Host::load_module`, link, evaluate). An
/// evaluation error — synchronous or from top-level await — is reported like a classic script's.
fn run_module(vm: &mut Vm, el: usize, rec: &ScriptRec, src: &str) -> Result<(), Value> {
    let name = match &rec.url {
        Some(u) => u.clone(),
        None => {
            let n = page(|p| {
                p.inline_module_seq += 1;
                p.inline_module_seq
            });
            let base = dom::base_url(dom::node_document(el));
            format!("{base}#inline-module-{n}") // AETHERCORSPLATFORMFIXES (SR1283): the map key; the record is named `base` itself (run_module_keyed)
        }
    };
    let r = super::enter(vm, "module", |vm| -> Result<Option<Obj>, Value> {
        let p = run_module_keyed(vm, &name, src)?; // AETHERCORSPLATFORMFIXES (SR1283): `import.meta.url` is the base URL, the map keeps the unique key
        Ok(Some(p))
    });
    let out = match r {
        Some(Ok(Some(p))) => {
            // Handle the evaluation promise: a rejection is a script error, not an unhandled rejection.
            let state = match &vm.heap.get(p).kind {
                Kind::Promise(d) => Some((d.state, d.result.clone())),
                _ => None,
            };
            match state {
                Some((PromiseState::Rejected, reason)) => {
                    if let Kind::Promise(d) = &mut vm.heap.get_mut(p).kind {
                        d.handled = true;
                    }
                    vm.rejected_unhandled.retain(|&q| q != p);
                    super::events::report_exception(vm, &reason);
                    Err(reason)
                }
                Some((PromiseState::Pending, _)) => {
                    let fp = vm.intr().function_proto;
                    let rej = vm.make_native_with("", 1, module_rejected, false, Some(fp), Vec::new());
                    js_core::builtins::promise::perform_then(vm, p, Value::Undefined, Value::Object(rej), None);
                    Ok(())
                }
                _ => Ok(()),
            }
        }
        Some(Ok(None)) => Ok(()),
        Some(Err(e)) => {
            super::events::report_exception(vm, &e);
            Err(e)
        }
        None => Err(Value::str("js engine poisoned")),
    };
    if super::stack_empty() {
        super::checkpoint(vm);
    }
    out
}

/// HTML §13.2.7 "the end", then the boot event-loop drain.
fn the_end(engine: &mut Engine, was_frozen: bool) {
    let vm = &mut engine.vm;
    let Some(ctx) = take_ctx() else { return };
    let deferred = ctx.deferred.clone();
    let asap = ctx.asap.clone();
    drop(ctx);
    let doc = dom::main_doc();
    page(|p| p.ready_state = "interactive");
    super::timeline::nav_mark(vm, "domInteractive"); // AETHERWPT3 (SR138): Navigation Timing L2 §3
    super::events::fire_simple(vm, TargetKey::Node(doc), "readystatechange", false, false);
    super::checkpoint(vm);
    for el in deferred {
        run_script_now(vm, el);
        super::checkpoint(vm);
    }
    super::timeline::nav_mark(vm, "domContentLoadedEventStart");
    super::events::fire_simple(vm, TargetKey::Node(doc), "DOMContentLoaded", true, false);
    super::checkpoint(vm);
    super::timeline::nav_mark(vm, "domContentLoadedEventEnd");
    for el in asap {
        run_script_now(vm, el);
        super::checkpoint(vm);
    }
    // "Spin the event loop until … nothing delays the load event": the tasks the scripts queued
    // (dynamically inserted scripts — which do delay load — and messages) run, and timers already due
    // on the page clock fire; the clock is not advanced, so a 20 ms timer still fires after `load`, as
    // in Chromium (script oracle page 12).
    for _ in 0..64 {
        let n = engine.run_tasks() + crate::event_loop::fire_due_timers(&mut engine.vm);
        engine.checkpoint();
        if n == 0 && !engine.has_tasks() {
            break;
        }
    }
    window_load_tail(&mut engine.vm, false); // AETHERWINDOWLOADWAITSIMAGES (SR1223): the load tail, owed while an eager img of the document is in flight (the live tick fires it)
    crate::event_loop::boot_drain(engine);
    if !was_frozen {
        crate::event_loop::thaw_clock();
    }
    engine.drain_raf();
    crate::event_loop::boot_drain(engine);
}

// =================================================================================================
// Dynamically inserted scripts
// =================================================================================================

/// Post-insertion steps for a node that was inserted (DOM "insert" → HTML script element steps): every
/// connected, not-yet-started script among its inclusive descendants is prepared.
pub fn node_inserted(vm: &mut Vm, n: usize) {
    // The top realm runs the main document's scripts only (a nested document is connected too, but
    // its scripts are its context's, js/frames.rs).
    if !dom::in_main_document(n) {
        return;
    }
    let scripts: Vec<usize> = with_doc(|d| {
        std::iter::once(NodeId(n))
            .chain(d.descendants(NodeId(n)))
            .filter(|i| d.element(*i).is_some_and(|e| e.is_html("script")))
            .map(|i| i.0)
            .collect()
    });
    for s in scripts {
        prepare_dynamic_script(vm, s);
    }
}

/// "children changed steps" of a script element: a connected, unstarted, script-created script whose
/// text arrives now is prepared.
pub fn children_changed(vm: &mut Vm, parent: usize) {
    let is_script = with_doc(|d| d.element(NodeId(parent)).is_some_and(|e| e.is_html("script")));
    if is_script && dom::in_main_document(parent) && !page(|p| p.parser_inserted.contains(&parent)) {
        prepare_dynamic_script(vm, parent);
    }
}

fn prepare_dynamic_script(vm: &mut Vm, el: usize) {
    if page(|p| p.started.contains(&el) || p.parser_inserted.contains(&el)) {
        return;
    }
    // A parser-created script whose end tag has not been seen yet is the parser's to prepare.
    if PARSER.with(|p| p.borrow().is_some()) && page(|p| p.current_script.is_none()) && !super::stack_empty() {
        // (only scripts can insert nodes while parsing; this branch is for completeness)
    }
    if attr_value(el, "src").is_none() && inline_text(el).is_empty() {
        return;
    }
    page(|p| p.started.insert(el));
    let Some(rec) = make_record(el) else { return };
    let kind = rec.kind;
    let external = rec.external;
    SCRIPTS.with(|s| s.borrow_mut().insert(el, rec));
    if (kind == ScriptKind::Classic && !external) || kind == ScriptKind::ImportMap {
        run_script_now(vm, el);
    } else {
        page(|p| p.tasks.push_back(super::Task::Script(el)));
    }
}

/// Runs a queued script task (an async or dynamically inserted script whose source is available).
pub fn execute_ready_script(vm: &mut Vm, el: usize) {
    run_script_now(vm, el);
}

// =================================================================================================
// document.write / open / close
// =================================================================================================

/// `document.write(text)` (HTML §8.4.3).
pub fn document_write(vm: &mut Vm, doc: usize, text: &str) -> JsResult<()> {
    let main = dom::main_doc();
    if doc == main && PARSER.with(|p| p.borrow().is_some()) {
        // An active parser with an insertion point: a script it is running wrote.
        let nesting = with_ctx(|c| c.nesting).unwrap_or(0);
        if nesting > 0 {
            write_into_parser(vm, text);
            return Ok(());
        }
    }
    if EXTERNAL_ASYNC_RUNNING.with(|c| c.get()) > 0 && doc == main && !OPENED.with(|o| o.borrow().contains_key(&doc)) {
        super::host::console_out(1, "Failed to execute 'write' on 'Document': It isn't possible to write into a document from an asynchronously-loaded external script unless it is explicitly opened.");
        return Ok(());
    }
    // No insertion point: document.open() first (once), then the markup accumulates.
    if !OPENED.with(|o| o.borrow().contains_key(&doc)) {
        document_open(vm, doc)?;
    }
    OPENED.with(|o| o.borrow_mut().entry(doc).or_default().push_str(text));
    reparse_opened(vm, doc);
    Ok(())
}

/// Inserts `text` at the parser's insertion point and spins the parser over it.
fn write_into_parser(vm: &mut Vm, text: &str) {
    let writer = page(|p| p.current_script);
    mark_parsed_upto();
    let Some(mut ctx) = take_ctx() else { return };
    let limit = ctx.tz.insert_at_cursor(text);
    doc_to_parser(&mut ctx);
    loop {
        if ctx.blocking.is_some() {
            break;
        }
        let step = ctx.tb.step_token(&mut ctx.tz, Some(limit));
        if let Some(el) = ctx.tb.script_ready.take() {
            doc_to_arena(&mut ctx);
            put_ctx(ctx);
            parser_inserted(vm, Some(el.0));
            prepare_parser_script(vm, el.0);
            mark_parsed_upto();
            let Some(c) = take_ctx() else { return };
            ctx = c;
            doc_to_parser(&mut ctx);
            continue;
        }
        if step != Step::Token {
            break;
        }
        if ctx.tz.position() >= limit {
            // Drain tokens already queued for the written text, then stop at the insertion point.
            continue;
        }
    }
    doc_to_arena(&mut ctx);
    put_ctx(ctx);
    parser_inserted(vm, writer);
}

/// `document.open()`: an opened document's content is replaced by what is written to it.
pub fn document_open(vm: &mut Vm, doc: usize) -> JsResult<()> {
    let main = dom::main_doc();
    if doc == main && PARSER.with(|p| p.borrow().is_some()) {
        // Opening a document that is being parsed is ignored (it has an active parser).
        return Ok(());
    }
    if !dom::is_html_doc(doc) {
        return throw_dom(vm, "InvalidStateError", "Only HTML documents can be opened.");
    }
    OPENED.with(|o| o.borrow_mut().insert(doc, String::new()));
    let kids = dom::children_of(doc);
    dom::with_doc_mut(|d| {
        for k in kids {
            d.detach(NodeId(k));
        }
    });
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Children { parent: doc, added: Vec::new() }); // AETHERPAINTPERF2 (SR132): the opened document emptied
    crate::ledger::record_dom("document.open-replaces-document");
    Ok(())
}

/// `document.close()`.
pub fn document_close(vm: &mut Vm, doc: usize) -> JsResult<()> {
    if OPENED.with(|o| o.borrow_mut().remove(&doc)).is_some() {
        let _ = vm;
    }
    Ok(())
}

/// Re-parses an opened document's accumulated markup into it (its scripts marked already started).
fn reparse_opened(vm: &mut Vm, doc: usize) {
    let markup = OPENED.with(|o| o.borrow().get(&doc).cloned()).unwrap_or_default();
    let parsed = html_core::parse_document(&markup, crate::dom::parse_opts());
    let kids = dom::children_of(doc);
    dom::with_doc_mut(|d| {
        for k in kids {
            d.detach(NodeId(k));
        }
    });
    let top: Vec<NodeId> = parsed.children(Document::ROOT).collect();
    for t in top {
        let id = dom::with_doc_mut(|d| crate::dom::import_tree(d, &parsed, t, false).0);
        dom::with_doc_mut(|d| d.append(NodeId(doc), NodeId(id)));
        let ids: Vec<usize> = with_doc(|d| std::iter::once(NodeId(id)).chain(d.descendants(NodeId(id))).map(|i| i.0).collect());
        for i in ids {
            dom::set_node_doc(i, doc);
            if with_doc(|d| d.element(NodeId(i)).is_some_and(|e| e.is_html("script"))) {
                page(|p| p.started.insert(i));
            }
        }
    }
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Children { parent: doc, added: dom::children_of(doc) }); // AETHERPAINTPERF2 (SR132): the re-parsed document
    let _ = vm;
}

// ---- AETHERJSREALMSTORESREST (LEDGER SR1214): the parser and the script records follow the engine running script (named tail block) ----
pub(super) fn realm_swap(r: &mut super::Realm) { super::swap_ref(&PARSER, &mut r.parser); super::swap_ref(&SCRIPTS, &mut r.scripts); super::swap_ref(&OPENED, &mut r.opened); super::swap_cell(&EXTERNAL_ASYNC_RUNNING, &mut r.external_async_running); super::swap_cell(&PARSED_UPTO, &mut r.parsed_upto); }

// ---- AETHERWINDOWLOADWAITSIMAGES (LEDGER SR1223): the window's load waits for the document's eager images in flight (named tail block) ----

/// AETHERWINDOWLOADWAITSIMAGES (SR1223): HTML §13.2.7 "the end", its load tail (readiness "complete", `readystatechange`,
/// the window's `load`, the Navigation Timing marks), run by `the_end` and, while the readiness still reads "interactive",
/// by each live tick (`AetherEngine::tick`, after its script turn). It waits while an eager (`loading` != lazy) img of the
/// main document has its selected source in flight on the off-thread road (`images::pending`, the in-flight set): the
/// road's settle (`images::take_lazy_loaded`) queues the img's `load` / `error` a tick earlier, so the window's `load`
/// follows them; a lazy, broken, stored or data: img never waits. `force` (the settle road's end, `event_loop::settle`)
/// fires an owed load whatever is still in flight, so a driver that never ticks never loses it.
pub fn window_load_tail(vm: &mut Vm, force: bool) {
    if page(|p| p.ready_state) != "interactive" {
        return;
    }
    let waits = !force && load_blocked(vm); // AETHERWINDOWLOADWAITSSUBRESOURCES (SR1236): every wait through the ONE predicate
    if waits {
        return;
    }
    let doc = dom::main_doc();
    page(|p| p.ready_state = "complete");
    super::timeline::nav_mark(vm, "domComplete");
    super::events::fire_simple(vm, TargetKey::Node(doc), "readystatechange", false, false);
    super::checkpoint(vm);
    super::timeline::nav_mark(vm, "loadEventStart");
    super::events::fire_simple(vm, TargetKey::Window, "load", false, false);
    super::checkpoint(vm);
    super::timeline::nav_mark(vm, "loadEventEnd");
}

// ---- AETHERWINDOWLOADWAITSSUBRESOURCES (LEDGER SR1236): the load tail's ONE predicate over the subsystems' in-flight facts (named tail block) ----

/// AETHERWINDOWLOADWAITSSUBRESOURCES (SR1236): HTML "delay the load event": true while something the window's `load` waits
/// for is in flight, each arm an existing subsystem fact (no set of its own): an eager (`loading` != lazy) img of the main
/// document with its selected source on the off-thread road (`images::pending`, SR1223's test, moved here), or a queued
/// navigation of a child context under the top (`frames::navs_pending`; `frames::ensure` first, so an iframe a timer
/// inserted or re-pointed after the tick's `frames::service` gets its navigation queued). Stylesheets inserted by script,
/// image inputs, posters, CSS images and fonts are never in flight on the engine today (owed on the handlers sheet).
fn load_blocked(vm: &mut Vm) -> bool {
    super::window::frames::ensure(vm);
    if super::window::frames::navs_pending() {
        return true;
    }
    if crate::css::stylesheets_block_load() { return true; } // AETHERLOADWAITSSTYLESHEETS (SR1250): a blocking stylesheet, its @imports or the parser links' seed still owed
    let imgs: Vec<usize> = with_doc(|d| (0..d.nodes.len()).filter(|&i| d.element(NodeId(i)).is_some_and(|e| e.is_html("img"))).collect());
    imgs.into_iter().any(|i| {
        dom::in_main_document(i)
            && !dom::node_ref(i).as_element().is_some_and(|e| crate::images::is_lazy(&e.attributes.borrow()))
            && super::html::img_selected_url(i).is_some_and(|u| crate::images::pending(&u))
    })
}

// ---- AETHERCORSPLATFORMFIXES (LEDGER SR1283): an inline module's import.meta.url (named tail block) ----

/// AETHERCORSPLATFORMFIXES (SR1283): `Vm::run_module` (the same load / link / evaluate) with the record NAMED by the
/// script's base URL — HTML §8.1.3: an inline module script's base URL is the document's, and `import.meta.url` reads the
/// record's name — while the module map keeps the unique `<base>#inline-module-<n>` KEY (`Vm::load_module` finds modules
/// by key), so two inline modules never alias each other nor an external module at the document's own URL.
fn run_module_keyed(vm: &mut Vm, key: &str, src: &str) -> JsResult<Obj> {
    let url = key.find("#inline-module-").map_or(key, |i| &key[..i]);
    let m = vm.module_from_source(js_core::string::JsStr::from_str(url), src)?;
    if let Some(e) = vm.modules.iter_mut().rev().find(|(_, x)| *x == m) {
        e.0 = js_core::string::JsStr::from_str(key);
    }
    vm.load_requested(m)?;
    vm.link_module(m)?;
    vm.evaluate_module(m)
}
