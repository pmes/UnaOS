//! Aether's layout. LAYOUTCORE (LEDGER SR76, AETHERMETAL M2): the engine — box generation, the taffy style
//! mapping, the inline formatting context, tables, margin collapsing, block widths — is `layout_core`
//! (unaos/libs/web/layout_core), the ONE engine the ring-3 APPS/AETHER.ELF lays out with too. This module is
//! the host's side of its seams:
//!
//! * `Dom` over [`NodeRef`] (html_core's arena behind the `Rc<RefCell<…>>` handle);
//! * `Fonts` over `fonts/` ([`HostFonts`]: the text_host face database, the shaper, `fonts::lines`);
//! * the `Host` hooks ([`AetherHost`]): the coverage ledger, `render::effects` gradients and shadows, the
//!   family-list registry, media / image intrinsic sizes, script-set `<option>` selectedness, `var()`;
//!
//! and the entry points the rest of the browser has always called (`compute_layout`, `build_tree`,
//! `remeasure`, …), with `LayoutTree` / `PaintStyle` the core's types for this host. `generated` (AETHERGEN,
//! SR71) stays here: it builds its boxes from the host's cascade output into the host document.

use crate::dom::NodeRef;
use layout_core::{Adv, FontSel, Line, NodeKind, TextMode};

pub(crate) mod generated;
pub mod inline;

pub use layout_core::{
    control_kind, default_font_size, default_italic, default_line_through, default_rtl, default_weight,
    default_white_space, is_inline, is_quirks, ua_font_size, Control, FontWeight, CONTROL_FONT_PX,
};

/// The box tree for this host's documents.
pub type LayoutTree = layout_core::LayoutTree<AetherHost>;
/// A box's paint style for this host (gradients and shadows are `render::effects`').
pub type PaintStyle = layout_core::PaintStyle<AetherHost>;

pub fn compute_layout(dom: &NodeRef) -> LayoutTree {
    compute_layout_sized(dom, 800.0, 600.0)
}

pub fn compute_layout_sized(dom: &NodeRef, vw: f32, vh: f32) -> LayoutTree {
    let mut tree = build_tree(dom, vw, vh);
    remeasure(&mut tree);
    tree
}

/// Builds the box tree WITHOUT the measuring layout pass (`layout_core::build_tree`). Records the viewport the
/// host's later parses (`css::parse_px`, the cascade) resolve `vw`/`vh` against, as the builder always did.
pub fn build_tree(dom: &NodeRef, vw: f32, vh: f32) -> LayoutTree {
    crate::css::set_viewport(vw, vh);
    layout_core::build_tree::<AetherHost>(dom, vw, vh)
}

/// Recomputes layout with real text measurement (`layout_core::remeasure` over [`HostFonts`]).
///
/// AETHERPAINTPERF2 (SR132): a twin [`build_tree_kept`] made for the kept tree goes through
/// `layout_core::remeasure_kept` instead — the kept tree takes the twin's values and its taffy passes re-lay only
/// the boxes whose style, children or measure inputs moved — and the kept tree is swapped into `tree`. The kept tree
/// is used only while the font generation is the one it was measured in (a web font that arrived changes every
/// run's measure without changing its inputs).
pub fn remeasure(tree: &mut LayoutTree) {
    let generation = crate::fonts::webfont::generation();
    let kept = if tree.kept_token != 0 {
        KEPT.with(|k| {
            let mut k = k.borrow_mut();
            if k.as_ref().is_some_and(|(t, _)| *t == tree.kept_token) {
                k.take().map(|(_, kept)| kept)
            } else {
                None
            }
        })
    } else {
        None
    };
    match kept {
        Some(mut kept) if kept.measure_epoch == generation => {
            if layout_core::remeasure_kept(tree, &mut kept, &HostFonts) {
                std::mem::swap(tree, &mut kept);
            }
        }
        _ => {
            tree.kept_token = 0;
            layout_core::remeasure(tree, &HostFonts);
        }
    }
    tree.measure_epoch = generation;
    // AETHERPAINTPERF (SR130) / AETHERPAINTPERF2 (SR132): the boxes taffy re-laid (the dirty boxes of each taffy pass).
    crate::perf::add_laid_out(tree.relaid);
}

thread_local! {
    /// AETHERPAINTPERF2 (SR132): the kept tree a twin targets, under the twin's token, from [`build_tree_kept`] to the
    /// [`remeasure`] that lays the twin out (or [`end_kept`]).
    static KEPT: std::cell::RefCell<Option<(u64, LayoutTree)>> = const { std::cell::RefCell::new(None) };
    static KEPT_TOKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// AETHERPAINTPERF2 (SR132): [`build_tree`] for a relayout of the document `kept` was laid out from: the fresh box tree
/// `layout_core::retarget`ed onto `kept`'s boxes (DOM nodes paired by arena id), `kept` held until the cascade's
/// [`remeasure`] lays the twin out on it. A fresh tree, and `kept` dropped, when the scopes are off, the viewport
/// changed, or the sheets carry `@container` rules (their second cascade round rebuilds the tree).
pub fn build_tree_kept(dom: &NodeRef, vw: f32, vh: f32, kept: Option<LayoutTree>, sheets: &[String]) -> LayoutTree {
    let fresh = build_tree(dom, vw, vh);
    let Some(kept) = kept else { return fresh };
    if !crate::perf::scoped() || kept.viewport != (vw, vh) || sheets.iter().any(|s| s.to_ascii_lowercase().contains("@container")) {
        return fresh;
    }
    let token = KEPT_TOKEN.with(|t| {
        t.set(t.get().wrapping_add(1).max(1));
        t.get()
    });
    let twin = layout_core::retarget(fresh, &kept, token, &|n: &NodeRef| n.id().0 as u64);
    KEPT.with(|k| *k.borrow_mut() = Some((token, kept)));
    twin
}

/// AETHERPAINTPERF2 (SR132): the relayout is over — a kept tree no remeasure took is dropped.
pub fn end_kept() {
    KEPT.with(|k| k.borrow_mut().take());
}

// ---- AETHERSTYLE3 (SR103): scroll containers' offsets across relayouts ---------------------------------

thread_local! {
    /// Each scroll container's offset by ELEMENT (a relayout rebuilds the boxes; the element keeps its scroll
    /// position, css-overflow-3 §2.3), and the thumb drag in progress: (element, axis, pointer start, offset start).
    static SCROLLED: std::cell::RefCell<std::collections::HashMap<(usize, html_core::NodeId), (f32, f32)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static SCROLL_DRAG: std::cell::Cell<Option<(usize, html_core::NodeId, u8, f32, f32)>> = const { std::cell::Cell::new(None) }; // AETHERPAGESCROLLPERDOCUMENT (SR1190): (document, element, ..)
    /// AETHERSTYLE3C (SR122): each snap container's snapped target per axis, by ELEMENT (css-scroll-snap-1 §5.5:
    /// after a relayout the container re-snaps to the same element, wherever it moved).
    static SNAPPED: std::cell::RefCell<std::collections::HashMap<(usize, html_core::NodeId), (Option<html_core::NodeId>, Option<html_core::NodeId>)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static SCROLL_DOCS: std::cell::RefCell<Vec<(usize, std::rc::Weak<std::cell::RefCell<html_core::Document>>)>> = const { std::cell::RefCell::new(Vec::new()) }; // AETHERSCROLLRESTOREPERDOCUMENT (SR1171): each keyed document, pinned until it dies
}

/// The snap containers of a tree (`scroll-snap-type` on a scroll container).
fn snap_containers(tree: &LayoutTree) -> Vec<taffy::NodeId> {
    tree.paint_map
        .iter()
        .filter(|(_, p)| p.snap_type.is_some_and(|(a, _)| a != 0))
        .map(|(id, _)| *id)
        .filter(|id| layout_core::scroll::snap_axes(tree, *id) != (false, false))
        .collect()
}

/// Records every box's current offset under its element.
pub(crate) fn remember_scroll(tree: &LayoutTree) {
    let Some(d) = scroll_doc(tree) else { return }; // AETHERSCROLLRESTOREPERDOCUMENT (SR1171): this document's entries only
    SCROLLED.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|k, _| k.0 != d);
        for (id, off) in &tree.scroll {
            if let Some(n) = tree.node_map.get(id) {
                m.insert((d, n.id()), *off);
            }
        }
    });
    SNAPPED.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|k, _| k.0 != d);
        let el = |t: Option<taffy::NodeId>| t.and_then(|t| tree.node_map.get(&t)).map(|n| n.id());
        for id in snap_containers(tree) {
            let (tx, ty) = layout_core::scroll::snapped_targets(tree, id);
            if let (Some(n), true) = (tree.node_map.get(&id), tx.is_some() || ty.is_some()) {
                m.insert((d, n.id()), (el(tx), el(ty)));
            }
        }
    });
}

/// Puts the recorded offsets back onto a freshly laid-out tree (clamped to the new scroll range).
pub(crate) fn restore_scroll(tree: &mut LayoutTree) {
    let Some(d) = scroll_doc(tree) else { return }; // AETHERSCROLLRESTOREPERDOCUMENT (SR1171): this document's entries only
    let saved: Vec<(html_core::NodeId, (f32, f32))> = SCROLLED.with(|m| m.borrow().iter().filter(|(k, _)| k.0 == d).map(|(k, v)| (k.1, *v)).collect());
    let boxes: Vec<(taffy::NodeId, html_core::NodeId)> = tree.node_map.iter().map(|(t, n)| (*t, n.id())).collect();
    if !saved.is_empty() {
        for &(tid, nid) in &boxes {
            if let Some((_, (x, y))) = saved.iter().find(|(k, _)| *k == nid) {
                layout_core::scroll::set_offset(tree, tid, *x, *y);
            }
        }
    }
    // AETHERSTYLE3C (SR122): every snap container re-snaps — to the element it was snapped to, else to the
    // nearest position from the restored offset — and its new offset is what is remembered for it.
    let snaps = snap_containers(tree);
    if snaps.is_empty() {
        return;
    }
    let targets = SNAPPED.with(|m| m.borrow().clone());
    let find = |n: Option<html_core::NodeId>| n.and_then(|n| boxes.iter().find(|(_, b)| *b == n).map(|(t, _)| *t));
    for id in snaps {
        let el = tree.node_map.get(&id).map(|n| n.id());
        let (tx, ty) = el.and_then(|e| targets.get(&(d, e)).copied()).unwrap_or((None, None));
        let off = layout_core::scroll::resnap(tree, id, (find(tx), find(ty)));
        if let Some(e) = el {
            SCROLLED.with(|m| {
                let mut m = m.borrow_mut();
                if off == (0.0, 0.0) {
                    m.remove(&(d, e));
                } else {
                    m.insert((d, e), off);
                }
            });
        }
    }
}

/// A new document: no element is scrolled.
pub(crate) fn forget_scroll(doc: Option<&NodeRef>) {
    let d = doc.map(|n| std::rc::Rc::as_ptr(n.arena()) as *const () as usize); // AETHERSCROLLRESTOREPERDOCUMENT (SR1171): ONE document
    SCROLLED.with(|m| m.borrow_mut().retain(|k, _| Some(k.0) != d));
    SCROLL_DRAG.with(|g| if g.get().is_some_and(|x| Some(x.0) == d) { g.set(None) }); // AETHERPAGESCROLLPERDOCUMENT (SR1190): this document's drag only
    SNAPPED.with(|m| m.borrow_mut().retain(|k, _| Some(k.0) != d));
    SCROLL_REQUESTS.with(|r| r.borrow_mut().retain(|q| Some(q.0) != d)); // AETHERPAGESCROLLPERDOCUMENT (SR1190): this document's requests only
    take_page_scroll(); // AETHERWINDOWSCROLLAPPLY (SR1177): a new document drops a pending page scroll (the slot is per thread)
    SMOOTH.with(|s| s.borrow_mut().retain(|k, _| Some(k.0) != d)); // AETHERPAGESCROLLPERDOCUMENT (SR1190): and its smooth scrolls
}

/// A thumb drag starts on box `id` along `axis` at pointer coordinate `at` with the offset `start`.
pub(crate) fn begin_scroll_drag(tree: &LayoutTree, id: taffy::NodeId, axis: u8, at: f32, start: f32) {
    if let (Some(n), Some(doc)) = (tree.node_map.get(&id), scroll_doc(tree)) { // AETHERPAGESCROLLPERDOCUMENT (SR1190): the drag carries its document
        SCROLL_DRAG.with(|d| d.set(Some((doc, n.id(), axis, at, start))));
    }
}

/// The drag follows the pointer (document px); `false` when no drag is in progress.
pub(crate) fn continue_scroll_drag(tree: &mut LayoutTree, px: f32, py: f32, owed: &mut Vec<usize>) -> bool {
    let Some((_, nid, axis, at, start)) = SCROLL_DRAG.with(|d| d.get()).filter(|g| Some(g.0) == scroll_doc(tree)) else { return false }; // AETHERPAGESCROLLPERDOCUMENT (SR1190): another document's drag is not this tree's
    let Some(tid) = tree.node_map.iter().find(|(_, n)| n.id() == nid).map(|(t, _)| *t) else { return false };
    let delta = if axis == 1 { py - at } else { px - at };
    let v = layout_core::scroll::drag_offset(tree, tid, axis, start, delta);
    let (cx, cy) = layout_core::scroll::offset(tree, tid);
    if axis == 1 {
        layout_core::scroll::set_offset(tree, tid, cx, v);
    } else {
        layout_core::scroll::set_offset(tree, tid, v, cy);
    }
    if layout_core::scroll::offset(tree, tid) != (cx, cy) { owed.push(nid.0); } remember_scroll(tree); // AETHERSCROLLEVENTPANELROADS (SR1197): a thumb drag that moved the panel owes `scroll`
    true
}

/// The button went up: the drag ends.
pub(crate) fn end_scroll_drag() {
    SCROLL_DRAG.with(|d| d.set(None));
}

// ---- AETHERSTYLE3B (SR115): programmatic scrolling of an element (CSSOM View §7) --------------------------------

/// How a programmatic scroll moves (CSSOM View §5.1 `ScrollBehavior`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollBehavior {
    /// The element's `scroll-behavior` decides.
    Auto,
    Instant,
    Smooth,
}

thread_local! {
    /// Scrolls asked for since the last frame: (element, x or keep, y or keep, behavior).
    static SCROLL_REQUESTS: std::cell::RefCell<Vec<(usize, html_core::NodeId, Option<f32>, Option<f32>, ScrollBehavior)>> = // AETHERPAGESCROLLPERDOCUMENT (SR1190): (document, element, ..)
        const { std::cell::RefCell::new(Vec::new()) };
    /// Smooth scrolls in flight, by element.
    static SMOOTH: std::cell::RefCell<std::collections::HashMap<(usize, html_core::NodeId), layout_core::scroll::SmoothScroll>> = // AETHERPAGESCROLLPERDOCUMENT (SR1190): by (document, element)
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// An element's scroll offset (`scrollLeft`, `scrollTop`) as the page's laid-out tree last recorded it —
/// mid-way through a smooth scroll, where it is now. (0, 0) for an element that is not scrolled.
pub fn element_scroll_offset(el: html_core::NodeId) -> (f32, f32) {
    let Some(d) = crate::js::page(|p| p.doc.as_ref().map(|n| std::rc::Rc::as_ptr(n.arena()) as *const () as usize)) else { return (0.0, 0.0) }; // AETHERSCROLLRESTOREPERDOCUMENT (SR1171): the page's document
    SCROLLED.with(|m| m.borrow().get(&(d, el)).copied()).unwrap_or((0.0, 0.0))
}

/// A script scrolls `el` to `x` / `y` (None: that axis stays): `scrollTop =`, `scrollLeft =`, `scrollTo()`,
/// `scroll()`; `scrollBy()` passes the current offset plus its delta. Applied on the next frame
/// ([`scroll_frame`]) against the page's tree — clamped, snapped on a snap container, animated when smooth.
pub fn request_element_scroll(el: html_core::NodeId, x: Option<f32>, y: Option<f32>, behavior: ScrollBehavior) {
    let Some(d) = crate::js::page(|p| p.doc.as_ref().and_then(doc_key)) else { return }; SCROLL_REQUESTS.with(|r| r.borrow_mut().push((d, el, x, y, behavior))); // AETHERPAGESCROLLPERDOCUMENT (SR1190): the script page's document
}

/// One frame of programmatic scrolling: the queued requests start (or jump), the smooth scrolls advance.
/// `true` when an offset moved (the frame repaints).
pub(crate) fn scroll_frame(tree: &mut LayoutTree, owed: &mut Vec<usize>) -> bool {
    let Some(d) = scroll_doc(tree) else { return false }; // AETHERPAGESCROLLPERDOCUMENT (SR1190): this tree's document's requests and flights only
    let reqs = take_requests(d);
    let busy = SMOOTH.with(|s| s.borrow().keys().any(|k| k.0 == d));
    if reqs.is_empty() && !busy {
        return false;
    }
    let now = crate::css::anim::now_ms();
    let tid_of = |tree: &LayoutTree, el: html_core::NodeId| tree.node_map.iter().find(|(_, n)| n.id() == el && n.is_element()).map(|(t, _)| *t);
    let mut moved = false;
    for (el, x, y, behavior) in reqs {
        let Some(tid) = tid_of(tree, el) else { continue };
        let cur = layout_core::scroll::offset(tree, tid);
        let to = layout_core::scroll::scroll_target(tree, tid, x.unwrap_or(cur.0), y.unwrap_or(cur.1));
        let smooth = match behavior {
            ScrollBehavior::Smooth => true,
            ScrollBehavior::Instant => false,
            ScrollBehavior::Auto => layout_core::scroll::smooth_behavior(tree, tid),
        };
        if smooth && to != cur {
            SMOOTH.with(|s| s.borrow_mut().insert((d, el), layout_core::scroll::SmoothScroll::new(cur, to, now)));
        } else {
            SMOOTH.with(|s| s.borrow_mut().remove(&(d, el)));
            if layout_core::scroll::set_offset(tree, tid, to.0, to.1) != cur { moved = true; owed.push(el.0); } // AETHERSCROLLEVENTPANELROADS (SR1197): a script scroll that moved the panel owes `scroll`
        }
    }
    let flights: Vec<(html_core::NodeId, layout_core::scroll::SmoothScroll)> = SMOOTH.with(|s| s.borrow().iter().filter(|(k, _)| k.0 == d).map(|(k, v)| (k.1, *v)).collect());
    for (el, f) in flights {
        let ((x, y), done) = f.at(now);
        match tid_of(tree, el) {
            Some(tid) => {
                let cur = layout_core::scroll::offset(tree, tid);
                if layout_core::scroll::set_offset(tree, tid, x, y) != cur { moved = true; owed.push(el.0); } // AETHERSCROLLEVENTPANELROADS (SR1197): each smooth step that moved owes `scroll`
            }
            None => {
                SMOOTH.with(|s| s.borrow_mut().remove(&(d, el)));
                continue;
            }
        }
        if done {
            SMOOTH.with(|s| s.borrow_mut().remove(&(d, el)));
        }
    }
    if moved {
        remember_scroll(tree);
    }
    moved || SMOOTH.with(|s| s.borrow().keys().any(|k| k.0 == d))
}

/// The (submit value, display label) of a `<select>`'s selected option (`layout_core::select_selected_option`).
pub(crate) fn select_selected_option(select: &NodeRef) -> Option<(String, String)> {
    layout_core::select_selected_option::<AetherHost>(select)
}

/// UA default font FAMILY per element (`layout_core::default_family`).
pub fn default_family(tag: &str, inherited: u16) -> u16 {
    layout_core::default_family::<AetherHost>(tag, inherited)
}

/// The family-list id of `Arial` (the control font's computed family).
pub fn control_family() -> u16 {
    static ID: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *ID.get_or_init(|| crate::fonts::intern_family_list(vec![crate::fonts::Family::Named("Arial".into())]))
}

// ---- the Host hooks --------------------------------------------------------------------------------------

/// The host browser's side of `layout_core::Host`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AetherHost;

impl layout_core::Host for AetherHost {
    type Node = NodeRef;
    type Gradient = crate::render::effects::Gradient;
    type Shadow = crate::render::effects::Shadow;

    fn record_css(what: &str) {
        crate::ledger::record_css(what);
    }
    fn parse_gradient(value: &str) -> Option<Self::Gradient> {
        crate::render::effects::parse_gradient(value)
    }
    fn parse_box_shadow(value: &str) -> Vec<Self::Shadow> {
        crate::render::effects::parse_box_shadow(value)
    }
    fn shadow_is_inset(s: &Self::Shadow) -> bool {
        s.inset
    }
    fn parse_color_alpha(value: &str) -> Option<((u8, u8, u8), f32)> {
        crate::render::effects::parse_color_alpha(value)
    }
    fn intern_family_list(value: &str) -> Option<u16> {
        crate::fonts::parse_family_list(value).map(crate::fonts::intern_family_list)
    }
    fn control_family() -> u16 {
        control_family()
    }
    fn parse_object_fit(value: &str) -> Option<u8> {
        crate::media::parse_object_fit(value)
    }
    fn custom_prop(name: &str) -> Option<String> {
        crate::css::custom_prop(name)
    }
    fn transform_text(text: &str, tt: u8) -> String {
        crate::render::transform_text(text, tt)
    }
    fn media_intrinsic(node: &NodeRef) -> Option<(f32, f32)> {
        if let Some(el) = node.as_element() {
            match el.name.local.as_ref() {
                // AETHERFRAMES (SR83): a nested browsing context's box (the iframe's own size rules).
                "iframe" => return crate::frames::replaced_size(node),
                // AETHERCANVAS (SR85): HTML §4.12.5 — the bitmap's width/height attributes, else 300×150.
                "canvas" => {
                    let attrs = el.attributes.borrow();
                    let px = |n: &str| attrs.get(n).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| *v >= 0.0);
                    return Some((px("width").unwrap_or(300.0), px("height").unwrap_or(150.0)));
                }
                "svg" => return svg_intrinsic(node), // AETHERSVGINLINEPAINT (SR1287): width / height / viewBox, else 300x150
                _ => {}
            }
        }
        crate::media::intrinsic_size(node)
    }
    fn img_intrinsic(node: &NodeRef) -> Option<(f32, f32)> {
        crate::images::img_density_size(node, crate::images::SELECTION_VIEWPORT) // AETHERMEDIA SR107: <picture>; AETHERIMGDENSITYCORRECTED (SR1229): the selected source's decoded size / its pixel density
    }
    /// AETHERIMGALT (SR681): an eager image absent from the store and not in flight (`images::pending`, CODECSIZE SR10642)
    /// has failed (fetch / decode error, refused, over the fetch cap, no source); a `loading=lazy` one
    /// absent is still pending (`images::request_lazy` installs it later) until it settles failed (AETHERIMGLAZYBROKEN SR1228).
    fn img_state(node: &NodeRef) -> layout_core::ImgState {
        let Some(src) = crate::images::img_source(node, crate::images::SELECTION_VIEWPORT) else { return layout_core::ImgState::Failed };
        if crate::images::get(&src).is_some() {
            return layout_core::ImgState::Loaded;
        }
        let lazy = node.as_element().is_some_and(|e| crate::images::is_lazy(&e.attributes.borrow()));
        let abs = crate::images::resolve(&crate::images::page_base(), &src);
        if crate::images::pending(&abs) || lazy && !crate::images::failed(&abs) { layout_core::ImgState::Pending } else { layout_core::ImgState::Failed } // AETHERIMGLAZYBROKEN (SR1228): a settled-failed lazy img is broken: its alt text shows
    }
    fn option_selected(node: &NodeRef) -> Option<bool> {
        crate::js::option_selectedness(node)
    }
}

// ---- the Dom seam --------------------------------------------------------------------------------------------

impl layout_core::DomNode for NodeRef {
    fn kind(&self) -> NodeKind {
        self.with_doc(|d, id| match d.data(id) {
            html_core::NodeData::Element(_) => NodeKind::Element,
            html_core::NodeData::Text(_) => NodeKind::Text,
            html_core::NodeData::Comment(_) => NodeKind::Comment,
            html_core::NodeData::Doctype { .. } => NodeKind::Doctype,
            html_core::NodeData::Document => NodeKind::Document,
            _ => NodeKind::Other,
        })
    }
    fn tag(&self) -> Option<String> {
        self.local_name()
    }
    fn attr(&self, name: &str) -> Option<String> {
        let el = self.as_element()?;
        let attrs = el.attributes.borrow();
        attrs.get(name).map(str::to_string)
    }
    // AETHERSTYLE3B (SR115): a referenced SVG `<filter>` is serialized for svg_core with every attribute.
    fn attrs(&self) -> Vec<(String, String)> {
        let Some(el) = self.as_element() else { return Vec::new() };
        let attrs = el.attributes.borrow();
        attrs.map.iter().map(|(n, a)| (n.local.to_string(), a.value.to_string())).collect()
    }
    fn text(&self) -> String {
        self.text_contents()
    }
    fn control_value(&self) -> Option<String> { dir_auto_control_value(self) } // AETHERDIRAUTOINPUTVALUE (SR1199)
    fn children(&self) -> Vec<NodeRef> {
        contents_children(self, box_children(self)) // AETHERSHADOWRENDER (SR1262): the flat tree (tail block); AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): display: contents splices (tail block)
    }
    fn parent(&self) -> Option<NodeRef> {
        NodeRef::parent(self)
    }
    fn same(&self, other: &NodeRef) -> bool {
        self == other
    }
    fn doctype(&self) -> Option<(String, String, String)> {
        self.as_doctype().map(|d| (d.name, d.public_id, d.system_id))
    }
    fn preceding_siblings(&self) -> Vec<NodeRef> {
        NodeRef::preceding_siblings(self).collect()
    }
    fn following_siblings(&self) -> Vec<NodeRef> {
        NodeRef::following_siblings(self).collect()
    }
    fn ancestors(&self) -> Vec<NodeRef> {
        NodeRef::ancestors(self).collect()
    }
    fn descendants(&self) -> Vec<NodeRef> {
        NodeRef::descendants(self).collect()
    }
    fn is_element(&self) -> bool {
        NodeRef::is_element(self)
    }
}

impl layout_core::Dom for NodeRef {
    type Node = NodeRef;
    fn root(&self) -> NodeRef {
        self.clone()
    }
}

// ---- the Fonts seam ------------------------------------------------------------------------------------------

/// `layout_core::Fonts` over `fonts/`: the same face lookups, shaper and line breaker the layout called before
/// the move, so the host's numbers do not move with it.
pub struct HostFonts;

fn sel_of(s: FontSel) -> crate::fonts::FontSel {
    crate::fonts::FontSel { family: s.family, weight: s.weight, italic: s.italic, stretch: s.stretch, no_synth: 0 }
}

fn advancer_of(a: &Adv) -> crate::fonts::lines::Advancer {
    crate::fonts::lines::Advancer::new(sel_of(a.sel), a.size, a.letter_spacing)
        .with_word_spacing(a.word_spacing)
        .with_dir(a.rtl).with_small_caps(a.small_caps)
}

fn mode_of(m: &TextMode) -> crate::fonts::lines::TextMode {
    crate::fonts::lines::TextMode {
        white_space: m.white_space,
        word_break: m.word_break,
        overflow_wrap: m.overflow_wrap,
        letter_spacing: m.letter_spacing,
        word_spacing: m.word_spacing,
        rtl: m.rtl,
        lead: m.lead,
        trail: m.trail, break_before: m.break_before, hyphens: m.hyphens, tab_size: m.tab_size, line_break: m.line_break, // AETHERLINEBREAKFACTS (SR1281)
    }
}

impl layout_core::Fonts for HostFonts {
    fn has_face(&self, sel: FontSel) -> bool {
        crate::fonts::face(&sel_of(sel)).is_some()
    }
    fn measure(&self, run: &str, adv: &Adv) -> f32 {
        advancer_of(adv).str(run)
    }
    fn line_metrics(&self, sel: FontSel, size: f32) -> (f32, f32, f32) {
        match crate::fonts::face(&sel_of(sel)) {
            Some(f) => crate::fonts::line_metrics(f, size),
            None => (size * 0.8, size * 0.2, 0.0),
        }
    }
    fn x_height(&self, sel: FontSel, size: f32) -> f32 {
        match crate::fonts::face(&sel_of(sel)) {
            Some(f) => {
                let m = f.metrics();
                m.x_height * size / m.units_per_em as f32
            }
            None => size * 0.5,
        }
    }
    fn fallback_metrics(&self, run: &str, adv: &Adv) -> Vec<(f32, f32, f32)> {
        let Some(primary) = crate::fonts::face(&sel_of(adv.sel)) else { return Vec::new() };
        let shaped = advancer_of(adv).shape(run);
        let mut seen: Vec<u32> = vec![primary.id];
        let mut out = Vec::new();
        for g in &shaped.glyphs {
            if seen.contains(&g.face.id) {
                continue;
            }
            seen.push(g.face.id);
            out.push(crate::fonts::line_metrics(g.face, adv.size));
        }
        out
    }
    fn line_height(&self, sel: FontSel, size: f32, mult: f32) -> f32 {
        match crate::fonts::face(&sel_of(sel)) {
            Some(f) => crate::fonts::line_height(f, size, mult),
            None if mult < 0.0 => layout_core::paint::line_height_length_px(mult),
            None if mult > 0.0 => size * mult,
            None => size,
        }
    }
    fn baseline_offset(&self, sel: FontSel, size: f32, mult: f32) -> f32 {
        match crate::fonts::face(&sel_of(sel)) {
            Some(f) => crate::fonts::baseline_offset(f, size, mult),
            None => size * 0.8,
        }
    }
    fn break_lines(&self, text: &str, mode: &TextMode, adv: &Adv, max_w: f32, start_x: f32, first_n: usize, prior: bool) -> Vec<Line> {
        crate::fonts::lines::break_lines_from(&advancer_of(adv), text, &mode_of(mode), max_w, start_x, first_n, prior)
            .into_iter()
            .map(|l| Line { text: l.text, width: l.width })
            .collect()
    }
}

// ---- AETHERSCROLLRESTOREPERDOCUMENT (LEDGER SR1171): the scroll memory keyed by document (named tail block) ----

/// AETHERSCROLLRESTOREPERDOCUMENT (SR1171): the key of `tree`'s document in SCROLLED / SNAPPED — its arena's address (every
/// box of one tree is a node of one arena; an iframe snapshot is a fresh arena of its own). The arena is registered
/// with a `Weak` that keeps its allocation, so the address cannot name another document while an entry carries it; a
/// document that has died is pruned here (its entries, then its `Weak`). Called before any SCROLLED / SNAPPED borrow.
pub(crate) fn doc_key(n: &NodeRef) -> Option<usize> { // AETHERPAGESCROLLPERDOCUMENT (SR1190): generalised from a tree to any node of the document
    let arena = n.arena();
    let d = std::rc::Rc::as_ptr(arena) as *const () as usize;
    let dead: Vec<usize> = SCROLL_DOCS.with(|r| {
        let mut r = r.borrow_mut();
        let dead: Vec<usize> = r.iter().filter(|(_, w)| w.strong_count() == 0).map(|(k, _)| *k).collect();
        r.retain(|(_, w)| w.strong_count() > 0);
        if !r.iter().any(|(k, _)| *k == d) {
            r.push((d, std::rc::Rc::downgrade(arena)));
        }
        dead
    });
    if !dead.is_empty() {
        SCROLLED.with(|m| m.borrow_mut().retain(|k, _| !dead.contains(&k.0)));
        SNAPPED.with(|m| m.borrow_mut().retain(|k, _| !dead.contains(&k.0)));
        forget_dead_docs(&dead); // AETHERPAGESCROLLPERDOCUMENT (SR1190): and the page scroll, requests, smooth scrolls and drag
    }
    Some(d)
}

// ---- AETHERPAGESCROLLPERDOCUMENT (LEDGER SR1190): page scroll and script scrolls keyed by document (named tail block) ----

/// AETHERPAGESCROLLPERDOCUMENT (SR1190): the key of `tree`'s document (SR1171's [`doc_key`] on any of its boxes' nodes).
fn scroll_doc(tree: &LayoutTree) -> Option<usize> {
    doc_key(tree.node_map.values().next()?)
}

/// AETHERPAGESCROLLPERDOCUMENT (SR1190): document `d`'s queued script scrolls, taken; every other document's stay queued.
fn take_requests(d: usize) -> Vec<(html_core::NodeId, Option<f32>, Option<f32>, ScrollBehavior)> {
    SCROLL_REQUESTS.with(|r| {
        let mut r = r.borrow_mut();
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *r).into_iter().partition(|q| q.0 == d);
        *r = rest;
        mine.into_iter().map(|(_, el, x, y, b)| (el, x, y, b)).collect()
    })
}

/// AETHERPAGESCROLLPERDOCUMENT (SR1190): the documents [`doc_key`]'s sweep found dead lose their queued scrolls, smooth
/// scrolls, thumb drag and page scroll.
fn forget_dead_docs(dead: &[usize]) {
    SCROLL_REQUESTS.with(|r| r.borrow_mut().retain(|q| !dead.contains(&q.0)));
    SMOOTH.with(|s| s.borrow_mut().retain(|k, _| !dead.contains(&k.0)));
    SCROLL_DRAG.with(|g| if g.get().is_some_and(|x| dead.contains(&x.0)) { g.set(None) });
    crate::css::forget_page_scroll(dead);
}

// ---- AETHERDIRAUTOINPUTVALUE (LEDGER SR1199): the live form-control value layout_core's dir=auto reads (named tail block) ----

/// AETHERDIRAUTOINPUTVALUE (SR1199): `DomNode::control_value` over the ONE value road paint, a11y and submission read
/// (`forms::control_value`: the dirty value the user or a script set, else the default value), for input / textarea.
fn dir_auto_control_value(n: &NodeRef) -> Option<String> {
    matches!(n.local_name().as_deref(), Some("input" | "textarea")).then(|| crate::forms::control_value(n))
}

// ---- AETHERWINDOWSCROLLAPPLY (LEDGER SR1177): the page's script scroll request slot (named tail block) ----

thread_local! {
    /// The viewport scroll a script asked for since the last frame (absolute document px; the last request of a frame
    /// wins). Applied by `AetherEngine::tick` through the wheel road's Scroll arm. Per thread, not per document: owed
    /// under AETHER-SCROLL-REQUESTS-PER-DOCUMENT.
    static PAGE_SCROLL_REQUEST: std::cell::Cell<Option<(f64, f64)>> = const { std::cell::Cell::new(None) };
}

/// A script scrolls the viewport to (`x`, `y`): `window.scrollTo` / `scrollBy` / `scroll`, the root's `scrollTop =`,
/// `scrollIntoView`'s viewport step. Replaces any request not yet applied.
pub fn request_page_scroll(x: f64, y: f64) {
    PAGE_SCROLL_REQUEST.with(|r| r.set(Some((x, y))));
}

/// The viewport scroll asked for and not yet applied, if any (the JS mirror serves it until the frame applies).
pub fn pending_page_scroll() -> Option<(f64, f64)> {
    PAGE_SCROLL_REQUEST.with(|r| r.get())
}

/// Takes the pending viewport scroll request (the frame applies it, or a new document drops it).
pub(crate) fn take_page_scroll() -> Option<(f64, f64)> {
    PAGE_SCROLL_REQUEST.with(|r| r.take())
}

// ---- AETHERSCROLLENDEVENT (LEDGER SR1201): whether a scroll of an element is still in progress (named tail block) ----

/// AETHERSCROLLENDEVENT (SR1201): `true` while the element with DOM id `el` has a smooth flight in [`SMOOTH`] or a
/// thumb drag held in [`SCROLL_DRAG`] — its scroll has not ended, so the engine's flush owes it no `scrollend` yet.
pub(crate) fn scroll_in_progress(el: usize) -> bool {
    SCROLL_DRAG.with(|d| d.get()).is_some_and(|(_, n, ..)| n.0 == el) || SMOOTH.with(|s| s.borrow().keys().any(|k| k.1.0 == el)) // SR1190's (document, element) keys, composed at the fold
}

// ---- AETHERAUDITJSSMALLFIXES (LEDGER SR1263): the queued script scroll of an element, for the same-task read-back (named tail block) ----

/// AETHERAUDITJSSMALLFIXES (SR1263): the page document's scrolls of `el` queued since the last frame, folded as the frame
/// will apply them (the last value per axis, the last behaviour); None when none is queued. `scrollTop` / `scrollLeft`
/// read it back in the same task (js/cssom.rs `element_scroll_now`); the queue itself is untouched.
pub fn pending_element_scroll(el: html_core::NodeId) -> Option<(Option<f32>, Option<f32>, ScrollBehavior)> {
    let d = crate::js::page(|p| p.doc.as_ref().and_then(doc_key))?;
    SCROLL_REQUESTS.with(|r| {
        r.borrow().iter().filter(|q| q.0 == d && q.1 == el).fold(None, |acc: Option<(Option<f32>, Option<f32>, ScrollBehavior)>, q| {
            let (x, y) = acc.map(|a| (a.0, a.1)).unwrap_or((None, None));
            Some((q.2.or(x), q.3.or(y), q.4))
        })
    })
}

// ---- AETHERSHADOWRENDER (LEDGER SR1262): the box tree walks the flat tree (named tail block) ----

thread_local! {
    /// AETHERSHADOWRENDER (SR1262): the flat-tree child walks [`box_children`] made on this thread (a document with no shadow
    /// root never makes one).
    static FLAT_WALKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// AETHERSHADOWRENDER (SR1262): the flat-tree child walks made on this thread (tests).
#[allow(dead_code)]
pub(crate) fn flat_walks() -> u64 {
    FLAT_WALKS.with(|c| c.get())
}

/// AETHERSHADOWRENDER (SR1262): the children layout_core builds boxes from (CSS Scoping §2.2 the flat tree): a document with no
/// shadow root keeps its light children (one `shadow::any` lookup); else `shadow::flat_children` (a host's shadow root's
/// children, a slot's assigned nodes or fallback) with each shadow-tree `<slot>` spliced into its own flat children: the UA
/// `slot { display: contents }` (layout_core has no `contents`, so a slot generates no box). A host's unassigned light
/// children get no box.
fn box_children(n: &NodeRef) -> Vec<NodeRef> {
    use crate::dom::shadow;
    if !n.with_doc(|d, _| shadow::any(d)) {
        return NodeRef::children(n).collect();
    }
    FLAT_WALKS.with(|c| c.set(c.get() + 1));
    let mut out = Vec::new();
    for c in n.flat_children() {
        if c.with_doc(|d, id| shadow::is_slot(d, id) && shadow::is_shadow_root(d, shadow::root(d, id))) {
            out.extend(box_children(&c));
        } else {
            out.push(c);
        }
    }
    out
}

// ---- AETHERSVGINLINEPAINT (LEDGER SR1287): an inline <svg>'s natural size from width / height / viewBox (named tail block) ----

/// AETHERSVGINLINEPAINT (SR1287): the replaced road's natural size of an inline `<svg>` (CSS Images 3 §4 over SVG 2 §8.2):
/// `width` / `height` as a number, `Npx` or `Nem` (`%` and other units count as absent); the ratio is the viewBox's, else
/// width / height. Both given: themselves; one given: the other by the ratio (no ratio: 300 / 150); viewBox only: 300 wide
/// by the ratio (Chromium fills the container: owed AETHER-SVG-INLINE-RATIO-FILL); nothing: 300x150.
fn svg_intrinsic(node: &NodeRef) -> Option<(f32, f32)> {
    let el = node.as_element()?;
    let (wa, ha, vb) = {
        let a = el.attributes.borrow();
        (a.get("width").map(str::to_string), a.get("height").map(str::to_string), a.get("viewBox").map(str::to_string))
    };
    let em = std::cell::OnceCell::new();
    let len = |v: Option<String>| v.and_then(|v| svg_length(&v, || *em.get_or_init(|| svg_font_px(node))));
    let (w, h) = (len(wa), len(ha));
    let vb: Vec<f32> = vb.map(|v| v.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|t| t.parse().ok()).collect()).unwrap_or_default();
    let ratio = (vb.len() == 4 && vb[2] > 0.0 && vb[3] > 0.0).then(|| vb[2] / vb[3]).or(w.zip(h).filter(|p| p.1 > 0.0).map(|(w, h)| w / h));
    Some(match (w, h, ratio) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(r)) => (w, w / r),
        (Some(w), None, None) => (w, 150.0),
        (None, Some(h), Some(r)) => (h * r, h),
        (None, Some(h), None) => (300.0, h),
        (None, None, Some(r)) => (300.0, 300.0 / r),
        (None, None, None) => (300.0, 150.0),
    })
}

/// SR1287: an svg `width` / `height` value in px: a number, `Npx`, or `Nem` against `em()`; None for `%` / other units.
fn svg_length(v: &str, em: impl FnOnce() -> f32) -> Option<f32> {
    let v = v.trim();
    let n = |t: &str| t.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    if let Some(t) = v.strip_suffix("px") { return n(t); }
    if let Some(t) = v.strip_suffix("em").filter(|t| !t.ends_with('r')) { return n(t).map(|k| k * em()); }
    n(v)
}

/// SR1287: the element's font-size for an `em` attribute: the cascaded font-size chain from the root down (`em` / `%`
/// multiply, an absolute value through `css::parse_font_size`), 16px at the root. One author cascade per DOM version
/// (cssom's `cascaded_declared` cache), only for an svg whose width / height is in em.
fn svg_font_px(node: &NodeRef) -> f32 {
    let mut chain: Vec<NodeRef> = std::iter::once(node.clone()).chain(NodeRef::ancestors(node)).collect();
    chain.reverse();
    let mut fs = 16.0f32;
    for n in chain.iter().filter(|n| n.is_element()) {
        let Some(v) = crate::js::cssom::svg_cascaded(n, "font-size") else { continue };
        let v = v.trim();
        let num = |t: &str| t.trim().parse::<f32>().ok();
        if let Some(k) = v.strip_suffix("em").filter(|t| !t.ends_with('r')).and_then(num) {
            fs *= k;
        } else if let Some(k) = v.strip_suffix('%').and_then(num) {
            fs *= k / 100.0;
        } else if let Some(px) = crate::css::parse_font_size(v) {
            fs = px;
        }
    }
    fs
}

// ---- AETHERPSEUDOPLACEHOLDERSELECTION (LEDGER SR1269): a `display: contents` element's children are its parent's box children (named tail block) ----

thread_local! {
    /// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): by document (its arena's address, `doc_key`'s value), the elements whose last
    /// cascade computed `display: contents` (true: a replaced / form element, which computes `none`, css-display-3 App. B).
    /// A document with none has no entry, so a page without `contents` pays one empty check per child walk.
    static CONTENTS: std::cell::RefCell<Vec<(usize, std::collections::HashMap<html_core::NodeId, bool>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn arena_key(n: &NodeRef) -> usize {
    std::rc::Rc::as_ptr(n.arena()) as *const () as usize
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): records `set` as `n`'s document's contents elements; true when it differs from
/// the set the document's box tree was built with (the caller's cue to rebuild).
pub(crate) fn set_contents(n: &NodeRef, set: std::collections::HashMap<html_core::NodeId, bool>) -> bool {
    let d = arena_key(n);
    CONTENTS.with(|c| {
        let mut c = c.borrow_mut();
        let old = c.iter().position(|e| e.0 == d);
        if old.map_or(set.is_empty(), |i| c[i].1 == set) {
            return false;
        }
        if let Some(i) = old {
            c.swap_remove(i);
        }
        if !set.is_empty() {
            c.push((d, set));
        }
        true
    })
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): whether element `id` of `n`'s document is a contents element (Some(true): one
/// that computes `none`); None otherwise or when no document has one.
pub(crate) fn contents_flag(n: &NodeRef, id: html_core::NodeId) -> Option<bool> {
    CONTENTS.with(|c| {
        let c = c.borrow();
        if c.is_empty() {
            return None;
        }
        let d = arena_key(n);
        c.iter().find(|e| e.0 == d).and_then(|e| e.1.get(&id).copied())
    })
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): `n`'s document's contents elements (cascaded although they have no box).
pub(crate) fn contents_ids(n: &NodeRef) -> Vec<html_core::NodeId> {
    let d = arena_key(n);
    CONTENTS.with(|c| c.borrow().iter().find(|e| e.0 == d).map(|e| e.1.keys().copied().collect()).unwrap_or_default())
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): drops the dead documents' sets (`css::forget_dead_cascades`).
pub(crate) fn forget_contents(dead: &[usize]) {
    CONTENTS.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0)));
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the box children: each contents child replaced by ITS box children (through the
/// same accessor, so nested contents and SR1262's flat tree compose), a replaced / form contents child by none.
fn contents_children(n: &NodeRef, kids: Vec<NodeRef>) -> Vec<NodeRef> {
    if CONTENTS.with(|c| c.borrow().is_empty()) {
        return kids;
    }
    let flags: Vec<Option<bool>> = kids.iter().map(|k| if k.is_element() { contents_flag(n, k.id()) } else { None }).collect();
    let mut out = Vec::with_capacity(kids.len());
    for (k, f) in kids.into_iter().zip(flags) {
        match f {
            None => out.push(k),
            Some(true) => {}
            Some(false) => out.extend(layout_core::DomNode::children(&k)),
        }
    }
    out
}
