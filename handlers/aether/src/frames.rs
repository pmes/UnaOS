//! AETHERFRAMES (LEDGER SR83): the browsing-context tree — HTML §7.1–7.3 navigables, Aether's side.
//!
//! Aether owns a TREE of documents. The top-level traversable is context [`TOP`] (the page the shell
//! loaded); every connected `<iframe>` of a context's document owns one child context, whose document
//! is another Document node in the page's ONE arena (as `DOMParser` / `createHTMLDocument` documents
//! already are, `js/dom.rs`), so the parent's script reaches `iframe.contentDocument` through the same
//! binding with no copying. Each child context has its own JavaScript realm and global (the script half,
//! `js/frames.rs`); all of them share the page's single event loop, as similar-origin windows do.
//!
//! This module is the data model and the paint seam only — no JavaScript types:
//!
//! - the tree itself: parent, container element, active document, URL, origin, the browsing-context
//!   name, the sandboxing flags snapshotted at navigation (§7.6.5), the document's readiness;
//! - origins: the serialization of a URL's origin; opaque origins (sandboxed without
//!   `allow-same-origin`, `data:` documents) are unique per context and never same-origin with
//!   anything else;
//! - [`replaced_size`]: the `<iframe>` replaced box's natural size (its `width`/`height` attributes,
//!   else 300×150, CSS 2.2 §10.3.2) — the hook layout (LAYOUTCORE's) calls for an iframe box;
//! - the child surfaces: each nested document is laid out and painted into its own pixel buffer
//!   (`AetherEngine::render_frame`), registered here by its container, and composed into the
//!   container's content box by `render::render_frame` through [`child_surface`].

use html_core::url;
use crate::dom::NodeRef;
use crate::frame_mail::{Post, Wid};
use crate::remote_frame::Remote;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// A browsing context's identity (stable for its life; never reused within a page).
pub type ContextId = u32;

/// The top-level traversable.
pub const TOP: ContextId = 0;

/// Deepest nesting a page may build (an `<iframe>` chain past this gets no context).
pub const MAX_DEPTH: usize = 16;

/// Most child contexts one page may hold at once.
pub const MAX_CONTEXTS: usize = 128;

/// The iframe sandboxing flag set (HTML §7.6.5), as the `allow-*` keywords that LIFT a restriction.
/// `None` on a context means "not sandboxed"; `Some` with every field false is the fully sandboxed set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sandbox {
    pub scripts: bool,
    pub same_origin: bool,
    pub forms: bool,
    pub popups: bool,
    /// A window it opens is not sandboxed.
    pub escape: bool,
    pub modals: bool,
    pub top_navigation: bool,
}

impl Sandbox {
    /// "Parse a sandboxing directive": the attribute's unordered set of unique space-separated tokens,
    /// ASCII case-insensitive; unknown tokens are ignored.
    pub fn parse(attr: &str) -> Sandbox {
        let mut s = Sandbox::default();
        for t in attr.split_ascii_whitespace() {
            match t.to_ascii_lowercase().as_str() {
                "allow-scripts" => s.scripts = true,
                "allow-same-origin" => s.same_origin = true,
                "allow-forms" => s.forms = true,
                "allow-popups" => s.popups = true,
                "allow-popups-to-escape-sandbox" => s.escape = true,
                "allow-modals" => s.modals = true,
                "allow-top-navigation" => s.top_navigation = true,
                _ => {}
            }
        }
        s
    }

    /// The flags of a frame with the `sandbox` attribute `own` in a document under `around` (HTML 7.1.5: what is forbidden
    /// around a frame is forbidden in it).
    pub fn within(around: Option<Sandbox>, own: Option<Sandbox>) -> Option<Sandbox> {
        match (around, own) {
            (Some(a), Some(b)) => Some(Sandbox {
                scripts: a.scripts && b.scripts,
                same_origin: a.same_origin && b.same_origin,
                forms: a.forms && b.forms,
                popups: a.popups && b.popups,
                escape: a.escape && b.escape,
                modals: a.modals && b.modals,
                top_navigation: a.top_navigation && b.top_navigation,
            }),
            (a, b) => a.or(b),
        }
    }
}

/// Where a context's active document is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    /// The initial `about:blank` a new child context starts with (HTML §7.3.1).
    InitialBlank,
    /// A navigation's document is being populated and its scripts run.
    Loading,
    /// The document has fired `load`.
    Complete,
}

/// One browsing context (a navigable and its active document).
#[derive(Clone, Debug)]
pub struct BrowsingContext {
    pub id: ContextId,
    /// None for [`TOP`].
    pub parent: Option<ContextId>,
    /// The `<iframe>` element (page-arena node id); None for [`TOP`].
    pub container: Option<usize>,
    /// The active document (page-arena Document node id).
    pub document: usize,
    pub url: String,
    /// The origin's serialization; that of [`nobody`] for an opaque origin (unique to this document).
    pub origin: String,
    /// The browsing-context name (`window.name`; the container's `name` attribute at creation).
    pub name: String,
    pub sandbox: Option<Sandbox>,
    pub readiness: Readiness,
    /// The container's (`src`, `srcdoc`) as last processed — a change re-runs "process the iframe
    /// attributes" (HTML §4.8.5).
    pub seen_attrs: (Option<String>, Option<String>),
    /// SR1744: where its content begins in the page's viewport, as the last event for it found it ([`client_at`]).
    pub corner: (f64, f64),
}

/// A painted nested document: BGRA rows, `width × height`.
#[derive(Clone, Debug)]
pub struct ChildSurface {
    pub width: u32,
    pub height: u32,
    pub pixels: Rc<Vec<u8>>,
}

#[derive(Default)]
pub(crate) struct Tree {
    contexts: Vec<BrowsingContext>,
    next: ContextId,
    /// (arena pointer, container id) → the container's painted surface.
    surfaces: HashMap<(usize, usize), ChildSurface>,
    /// Surfaces re-keyed into a paint snapshot's arena while that snapshot paints (nested frames).
    aliases: HashMap<(usize, usize), ChildSurface>,
    /// AETHER-FRAME-LIVE-VALUE (SR1740): the copy that is being laid out and painted: its document's address, and the
    /// page-arena id each of its nodes stands for.
    copy: Option<(usize, HashMap<usize, usize>)>,
    /// AETHER-FRAME-REALM (SR1743): the contexts whose document is in an engine of its own (here it is an empty one), this
    /// engine's mailbox, and the page-wide names of the contexts that have one.
    remotes: HashMap<ContextId, Remote>,
    /// SR1744: the box trees of this engine's frames as last painted (their owner is the engine's `FrameViews`).
    views: HashMap<ContextId, Rc<crate::frame_view::View>>,
    /// SR1772: how far each is scrolled.
    scrolls: crate::frame_scroll::Scrolls,
    /// SR1773: the documents that are on the way, and whether the page was told that it has too many frames.
    loads: crate::js::window::frames::Loads,
    told: bool,
    post: Option<Post>,
    wids: HashMap<ContextId, Wid>,
}

/// AETHER-FRAME-LIVE-VALUE (SR1740): a snapshot is on its way to a surface. Dropped, on whatever way out, the copy stands for
/// nothing any more: an arena that later takes its address, or an id used again, finds no entry.
pub struct Painting(());

impl Drop for Painting {
    fn drop(&mut self) {
        clear_aliases();
    }
}

thread_local! {
    static TREE: RefCell<Tree> = RefCell::new(Tree::default());
}

fn with<R>(f: impl FnOnce(&mut Tree) -> R) -> R {
    TREE.with(|t| f(&mut t.borrow_mut()))
}

/// A new page: the tree is just the top-level traversable showing `top_document` at `url`.
pub fn reset(top_document: usize, url: &str) {
    with(|t| {
        *t = Tree::default();
        // On a frame's own thread this engine is a part of a page: its window has a name there, and an origin and a sandbox.
        t.post = crate::remote_frame::take_post();
        t.wids.extend(t.post.as_ref().map(|p| (TOP, p.me)));
        t.contexts.push(BrowsingContext {
            id: TOP,
            parent: None,
            container: None,
            document: top_document,
            url: url.to_string(),
            origin: crate::frame_identity::context_origin().unwrap_or_else(|| url_origin(url)),
            name: crate::frame_identity::name(),
            sandbox: crate::frame_identity::get().and_then(|i| i.sandbox),
            readiness: Readiness::Complete,
            seen_attrs: (None, None),
            corner: (0.0, 0.0),
        });
        t.next = TOP + 1;
    });
}

/// A snapshot of context `id` (None once it is discarded).
pub fn get(id: ContextId) -> Option<BrowsingContext> {
    with(|t| t.contexts.iter().find(|c| c.id == id).cloned())
}

/// Every live context, the top first, then in creation order.
pub fn all() -> Vec<BrowsingContext> {
    with(|t| t.contexts.clone())
}

/// Changes context `id` in place (a no-op once it is discarded).
pub fn update(id: ContextId, f: impl FnOnce(&mut BrowsingContext)) {
    with(|t| {
        if let Some(c) = t.contexts.iter_mut().find(|c| c.id == id) {
            f(c);
        }
    });
}

/// "Create a new child navigable" (HTML §7.3.1): a context under `parent` whose container is the
/// element `container`, showing `document`. None when the page is at its depth or count cap.
pub fn create(parent: ContextId, container: usize, document: usize, url: &str, origin: &str, name: &str, sandbox: Option<Sandbox>) -> Option<ContextId> {
    if depth(parent) + 1 > MAX_DEPTH {
        too_many("frames-depth-cap");
        return None;
    }
    if with(|t| t.contexts.len() > MAX_CONTEXTS) {
        too_many("frames-count-cap");
        return None;
    }
    with(|t| {
        if !t.contexts.iter().any(|c| c.id == parent) {
            return None;
        }
        let id = t.next;
        t.next += 1;
        t.contexts.push(BrowsingContext {
            id,
            parent: Some(parent),
            container: Some(container),
            document,
            url: url.to_string(),
            origin: origin.to_string(),
            name: name.to_string(),
            sandbox,
            readiness: Readiness::InitialBlank,
            seen_attrs: (None, None),
            corner: (0.0, 0.0),
        });
        Some(id)
    })
}

/// The context whose container is element `el`.
pub fn by_container(el: usize) -> Option<ContextId> {
    with(|t| t.contexts.iter().find(|c| c.container == Some(el)).map(|c| c.id))
}

/// The context whose active document is `doc`.
pub fn by_document(doc: usize) -> Option<ContextId> {
    with(|t| t.contexts.iter().find(|c| c.document == doc).map(|c| c.id))
}

/// The child contexts of `id`, in creation order (the script half sorts them into tree order).
pub fn children(id: ContextId) -> Vec<ContextId> {
    with(|t| t.contexts.iter().filter(|c| c.parent == Some(id)).map(|c| c.id).collect())
}

/// The ancestors of `id`, nearest first.
pub fn ancestors(id: ContextId) -> Vec<ContextId> {
    let mut out = Vec::new();
    let mut cur = get(id).and_then(|c| c.parent);
    while let Some(p) = cur {
        if out.contains(&p) {
            break;
        }
        out.push(p);
        cur = get(p).and_then(|c| c.parent);
    }
    out
}

/// How many ancestors `id` has (0 for the top).
pub fn depth(id: ContextId) -> usize {
    ancestors(id).len()
}

/// AETHER-FRAME-POINTER (SR1744): a point of the page's viewport as the document of node `n` counts it, from its own corner.
pub fn client_at(n: usize, point: (f64, f64)) -> (f64, f64) {
    match by_document(crate::js::dom::root_document(n)).filter(|id| *id != TOP).and_then(get) {
        Some(c) => (point.0 - c.corner.0, point.1 - c.corner.1),
        None => point,
    }
}

pub(crate) fn keep_view(id: ContextId, v: Rc<crate::frame_view::View>) {
    TREE.with(|t| t.borrow_mut().views.insert(id, v));
}

pub(crate) fn loads<R>(f: impl FnOnce(&mut crate::js::window::frames::Loads) -> R) -> R {
    TREE.with(|t| f(&mut t.borrow_mut().loads))
}

/// A frame past the caps stays empty; the page's console is told once.
fn too_many(what: &str) {
    crate::ledger::record_dom(what);
    if !with(|t| std::mem::replace(&mut t.told, true)) {
        crate::js::host::console_out(1, &format!("This page has more frames than Aether shows ({MAX_CONTEXTS}, {MAX_DEPTH} deep); the others stay empty."));
    }
}

/// The size context `id` was last laid out at.
pub(crate) fn view_size(id: ContextId) -> Option<(u32, u32)> {
    TREE.with(|t| t.borrow().views.get(&id).map(|v| v.size))
}

pub(crate) fn drop_view(id: ContextId) {
    TREE.with(|t| t.borrow_mut().views.remove(&id));
}

pub(crate) fn scrolls<R>(f: impl FnOnce(&mut crate::frame_scroll::Scrolls) -> R) -> R {
    TREE.with(|t| f(&mut t.borrow_mut().scrolls))
}

pub(crate) fn sweep_views() {
    TREE.with(|t| {
        let t = &mut *t.borrow_mut();
        let live = &t.contexts;
        t.views.retain(|id, _| live.iter().any(|c| c.id == *id));
    });
    let live: Vec<ContextId> = all().into_iter().map(|c| c.id).collect();
    crate::frame_scroll::sweep(&live);
}

/// Where the box of node `n` of a frame's document begins, as painted, counted from that frame's corner.
pub fn box_at(n: usize) -> Option<(f64, f64)> {
    let id = by_document(crate::js::dom::root_document(n)).filter(|id| *id != TOP)?;
    TREE.with(|t| t.borrow().views.get(&id).cloned())?.origin(n, crate::frame_scroll::offset(id))
}

/// How far box `n` of a frame's document is scrolled, as last painted.
pub fn box_offset(n: usize) -> Option<(f32, f32)> {
    let id = by_document(crate::js::dom::root_document(n)).filter(|id| *id != TOP)?;
    TREE.with(|t| t.borrow().views.get(&id).cloned())?.scrolled(n)
}

/// Discards context `id` and every descendant (HTML "destroy a child navigable"). Returns the ids
/// removed, descendants before their ancestors.
pub fn remove(id: ContextId) -> Vec<ContextId> {
    if id == TOP {
        return Vec::new();
    }
    let mut out = Vec::new();
    for k in children(id) {
        out.extend(remove(k));
    }
    with(|t| {
        if let Some(c) = t.contexts.iter().find(|c| c.id == id) {
            if let Some(el) = c.container {
                t.surfaces.retain(|k, _| k.1 != el);
            }
        }
        t.remotes.remove(&id); // its engine ends
        if let (Some(w), Some(p)) = (t.wids.remove(&id), &t.post) {
            p.hub.remove(w);
        }
        t.contexts.retain(|c| c.id != id);
    });
    out.push(id);
    out
}

/// AETHER-FRAME-REALM (SR1743): this engine's mailbox, the page's made when it is first wanted. `f` does not touch the tree.
pub fn with_post<R>(f: impl FnOnce(&Post) -> R) -> R {
    with(|t| {
        if t.post.is_none() {
            let p = Post::of_page();
            t.wids.insert(TOP, p.me);
            t.post = Some(p);
        }
        f(t.post.as_ref().expect("made above"))
    })
}

/// Whether this engine is part of a page of several.
pub fn has_post() -> bool {
    with(|t| t.post.is_some())
}

/// The page-wide name of context `id`'s window.
pub fn wid_of(id: ContextId) -> Option<Wid> {
    if let Some(w) = with(|t| t.wids.get(&id).copied()) {
        return Some(w);
    }
    let parent = match get(id)?.parent {
        Some(p) => Some(wid_of(p)?),
        None if id == TOP => return Some(with_post(|p| p.me)),
        None => None,
    };
    let w = with_post(|p| p.hub.add(parent, &p.address));
    with(|t| t.wids.insert(id, w));
    Some(w)
}

/// The context of this engine whose window is `w`.
pub fn by_wid(w: Wid) -> Option<ContextId> {
    with(|t| t.wids.iter().find(|(_, x)| **x == w).map(|(id, _)| *id))
}

/// Context `id` is shown by `r` from now on, or by this engine; the one it was shown by is handed out.
pub fn set_remote(id: ContextId, r: Option<Remote>) -> Option<Remote> {
    with(|t| match r {
        Some(r) => t.remotes.insert(id, r),
        None => t.remotes.remove(&id),
    })
}

pub fn remote<R>(id: ContextId, f: impl FnOnce(&mut Remote) -> R) -> Option<R> {
    with(|t| t.remotes.get_mut(&id).map(f))
}

pub fn is_remote(id: ContextId) -> bool {
    with(|t| t.remotes.contains_key(&id))
}

/// The contexts whose engine painted since the last call.
pub fn new_pictures() -> Vec<ContextId> {
    with(|t| t.remotes.iter_mut().filter_map(|(id, r)| r.take_picture().then_some(*id)).collect())
}

/// Whether a frame's engine, or a letter that came from one, has work outstanding: who waits for the page to be quiet waits on
/// real time for it.
pub fn busy() -> bool {
    with(|t| t.loads.any() || t.post.as_ref().is_some_and(Post::waiting) || t.remotes.values().any(Remote::busy))
}

/// Whether a frame's engine has not loaded its document yet (the page's `load` waits for it).
pub fn loading() -> bool {
    with(|t| t.loads.any() || t.remotes.values().any(|r| !r.loaded))
}

/// Every child context, descendants before their ancestors (the order nested surfaces paint in).
pub fn post_order() -> Vec<ContextId> {
    fn walk(id: ContextId, out: &mut Vec<ContextId>) {
        for k in children(id) {
            walk(k, out);
            out.push(k);
        }
    }
    let mut out = Vec::new();
    walk(TOP, &mut out);
    out
}

// -------------------------------------------------------------------------------------------------
// Origins (HTML §7.5)
// -------------------------------------------------------------------------------------------------

/// The serialization of `url`'s origin ("null" when it is opaque or unparsable).
pub fn url_origin(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) if u.scheme() == "file" => "file://".to_string(),
        Ok(u) => u.origin(),
        Err(_) => "null".to_string(),
    }
}

/// AETHER-OPAQUE-NAME (LEDGER SR2046): the name of a new origin of nobody's: no other has it, in this engine or in any other of the
/// program, and none can be guessed. Names are compared as text, and an engine's own count of its contexts starts at 1 in each.
/// Script is shown "null" ([`display_origin`]).
pub fn nobody() -> String {
    let name: String = crate::api::platform::entropy(16).iter().map(|b| format!("{b:02x}")).collect();
    format!("null#{name}")
}

/// Same origin: equal tuple origins. An opaque origin is same-origin only with itself, and the
/// serialization "null" (an origin nobody owns) with nothing.
pub fn same_origin(a: &str, b: &str) -> bool {
    a == b && a != "null"
}

/// The origin as script sees it (`window.origin`, `MessageEvent.origin`): opaque ones read "null".
pub fn display_origin(origin: &str) -> &str {
    if origin.starts_with("null") {
        "null"
    } else {
        origin
    }
}

// -------------------------------------------------------------------------------------------------
// The replaced box and the child surfaces (the layout and render seams)
// -------------------------------------------------------------------------------------------------

/// HTML "rules for parsing dimension values" for a non-negative length (a percentage is resolved by
/// layout against the containing block, so it is not a natural size: None).
fn parse_dimension(v: &str) -> Option<f32> {
    let t = v.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if digits.is_empty() || t[digits.len()..].starts_with('%') {
        return None;
    }
    let n: f32 = digits.trim_end_matches('.').parse().ok()?;
    (n.is_finite()).then_some(n)
}

/// The natural size of an `<iframe>` replaced box: its `width`/`height` attributes (presentational
/// hints, HTML §15.4.3), else the CSS 2.2 §10.3.2 default 300×150. None when `node` is not an iframe.
pub fn replaced_size(node: &NodeRef) -> Option<(f32, f32)> {
    let el = node.as_element()?;
    if el.name.local.as_ref() != "iframe" {
        return None;
    }
    let attrs = el.attributes.borrow();
    let w = attrs.get("width").and_then(parse_dimension).unwrap_or(300.0);
    let h = attrs.get("height").and_then(parse_dimension).unwrap_or(150.0);
    Some((w, h))
}

fn key_of(node: &NodeRef) -> (usize, usize) {
    (Rc::as_ptr(node.arena()) as usize, node.id().0)
}

/// Registers the painted surface of the nested document whose container is `container`.
pub fn set_child_surface(container: &NodeRef, s: ChildSurface) {
    let k = key_of(container);
    with(|t| {
        t.surfaces.insert(k, s);
    });
}

/// Forgets every painted surface (a new frame's paint replaces them).
pub fn clear_surfaces() {
    with(|t| {
        t.surfaces.clear();
        t.aliases.clear();
        t.copy = None;
    });
}

/// While the snapshot `snap` (a copy of a nested document, `map` pairing page-arena ids with the
/// snapshot's) paints, its own `<iframe>` elements find the surfaces their page-arena twins
/// registered, and every copied node knows its [`original`].
#[must_use]
pub fn alias_surfaces(page_node: &NodeRef, snap: &NodeRef, map: &[(usize, usize)]) -> Painting {
    let src = Rc::as_ptr(page_node.arena()) as usize;
    let dst = Rc::as_ptr(snap.arena()) as usize;
    with(|t| {
        for &(a, b) in map {
            if let Some(s) = t.surfaces.get(&(src, a)).cloned() {
                t.aliases.insert((dst, b), s);
            }
        }
        t.copy = Some((snap.arena().as_ptr() as usize, map.iter().map(|&(a, b)| (b, a)).collect()));
    });
    Painting(())
}

/// AETHER-FRAME-LIVE-VALUE (SR1740): the page-arena node that node `id` of `doc` is a copy of, while `doc` is the snapshot
/// being painted. What a person or a script put into a control is kept by the page's own node: the painter and the cascade
/// ask it here. No script runs while a copy lives, so nothing of this is seen by one.
pub fn original(doc: *const html_core::Document, id: usize) -> Option<usize> {
    with(|t| t.copy.as_ref().filter(|c| c.0 == doc as usize)?.1.get(&id).copied())
}

/// Drops the snapshot aliases (the snapshot is gone after its paint).
fn clear_aliases() {
    with(|t| {
        t.aliases.clear();
        t.copy = None;
    });
}

/// The painted surface of the nested document `node` (an `<iframe>`) shows, if one is registered —
/// what `render::render_frame` composes into the container's content box.
pub fn child_surface(node: &NodeRef) -> Option<ChildSurface> {
    let k = key_of(node);
    with(|t| t.surfaces.get(&k).or_else(|| t.aliases.get(&k)).cloned())
}

/// Copies nested document `document` (a Document node of `any`'s arena) into a fresh arena whose
/// `Document::ROOT` is the copy, for layout and the cascade (both walk from `ROOT`). Returns the copy's
/// Document node and the (page-arena id, copy id) pairs of every node copied.
pub fn snapshot(any: &NodeRef, document: usize) -> (NodeRef, Vec<(usize, usize)>) {
    let src_arena = any.arena().clone();
    let mut dst = html_core::Document::new();
    let mut map = Vec::new();
    {
        let src = src_arena.borrow();
        dst.quirks_mode = html_core::QuirksMode::NoQuirks;
        let kids: Vec<html_core::NodeId> = src.children(html_core::NodeId(document)).collect();
        for k in kids {
            let c = crate::dom::import_tree(&mut dst, &src, k, false);
            dst.append(html_core::Document::ROOT, c);
            let a: Vec<usize> = std::iter::once(k).chain(src.descendants(k)).map(|n| n.0).collect();
            let b: Vec<usize> = std::iter::once(c).chain(dst.descendants(c)).map(|n| n.0).collect();
            map.extend(a.into_iter().zip(b));
        }
    }
    (NodeRef::from_arena(Rc::new(RefCell::new(dst)), html_core::Document::ROOT), map)
}

// ---- AETHERJSREALMSTORESREST2 (LEDGER SR1232): the browsing-context tree follows the engine running script (named tail block) ----
pub(crate) fn realm_swap(t: &mut Tree) { crate::js::swap_ref(&TREE, t); }
