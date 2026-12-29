//! The box tree and the layout passes (moved from handlers/aether/src/layout/mod.rs): box generation from tag
//! defaults and `style=""` ([`build_tree`]), the cascade fold ([`apply_specs`]), and [`remeasure`] — formatting
//! contexts, inherited text properties, font-relative re-resolution, replaced sizes, the taffy passes, tables,
//! and the inline formatting contexts fed back until heights settle.

use crate::css::{self, ParseCx, SpecifiedStyle};
use crate::prelude::*;
use crate::{blockwidth, collapse, inline, table};
use crate::{Adv, Dom, DomNode, FontSel, FontWeight, Fonts, Host, NodeKind, NodeMap, PaintStyle, TextMode};
use taffy::prelude::*;

pub struct LayoutTree<H: Host> {
    pub taffy: taffy::TaffyTree,
    pub root_node: taffy::NodeId,
    /// Maps layout boxes back to DOM nodes.
    pub node_map: NodeMap<H::Node>,
    pub paint_map: NodeMap<PaintStyle<H>>,
    /// Viewport this tree lays out against (media queries + wrap width).
    pub viewport: (f32, f32),
    pub dirty: bool,
    /// Inline formatting contexts (CSS 2.2 §9.4.2) by their root box: the
    /// line-box fragments render paints in place of the root's children.
    pub inline: NodeMap<inline::InlineLayout>,
    /// Cells spanning rows, as (cell, the rows it spans), placed by the table pass and sized by
    /// `table::fix_rowspans` once the rows settle (was table.rs's thread-local).
    pub rowspans: Vec<(taffy::NodeId, Vec<taffy::NodeId>)>,
    /// AETHERSTYLE3 (SR103): each scroll container's scroll offset (css-overflow-3 §2.3), keyed by box; the
    /// host restores it from its per-element record after a relayout ([`crate::scroll`]).
    pub scroll: NodeMap<(f32, f32)>,
    /// AETHERSTYLE3 (SR103): where multi-column layout moved a block-level child of a multicol container
    /// from its single-column place (css-multicol-1 §3: the column box it fragments into); painters and hit
    /// tests add it to the child's origin ([`col_shift`]).
    pub col_shift: NodeMap<(f32, f32)>,
    /// AETHERSTYLE3 (SR103): each multicol container's used column geometry (the painter's column rules).
    pub multicol: NodeMap<crate::multicol::Columns>,
    /// AETHERSTYLE3B (SR115): a multicol container a `column-span: all` element splits — its column sets in
    /// order (css-multicol-1 §6.1); absent when the container is one set ([`LayoutTree::multicol`] alone).
    pub col_sets: NodeMap<Vec<crate::multicol::ColumnSet>>,
    /// AETHERSTYLE3C (SR122): a decorated box multi-column layout split across columns — its fragments in
    /// order (css-break-3 §5.4); painters draw the box once per fragment instead of at its single-column place.
    pub col_frags: NodeMap<Vec<crate::multicol::BoxFragment>>,
    /// AETHERFIT (SR189): each `position: fixed` box's viewport-relative border-box origin, per axis that has a
    /// definite inset (None: the box keeps its laid-out place) — the viewport is its containing block (CSS 2.2
    /// §10.1.3). Written by [`passes`] (`fixed_viewport`); painters, hit tests and `scroll::box_origin` read it.
    pub fixed_at: NodeMap<(Option<f32>, Option<f32>)>,
    /// AETHERPAINTPERF2 (SR132): the boxes taffy re-laid in the last [`remeasure`] / [`remeasure_kept`] — before each
    /// taffy pass, the dirty boxes reachable from the root through dirty boxes (a clean box is a cache hit and
    /// taffy does not descend into it), summed over the passes.
    pub relaid: u64,
    /// AETHERPAINTPERF2 (SR132): the host's measurement epoch the boxes were measured in (the host's font generation:
    /// a kept tree is laid out again only under the same one). Set and read by the host only.
    pub measure_epoch: u64,
    /// AETHERPAINTPERF2 (SR132): nonzero on a twin [`retarget`] built: the token of the kept tree it targets.
    pub kept_token: u64,
    /// AETHERPAINTPERF2 (SR132): each measured leaf's measure inputs at the last taffy pass (a kept tree re-measures
    /// a leaf only when they moved).
    measured: NodeMap<Measured>,
    /// AETHERPAINTPERF2 (SR132): the block-width placeholders (`blockwidth::apply`) a kept-tree remeasure left
    /// applied, with the specified style each replaced. No reader after layout reads those fields (width, the
    /// horizontal margins, align-self); [`apply_specs`] and the in-place [`remeasure`] put them back before
    /// they fold or lay out again.
    bw_pending: blockwidth::Saved,
    /// AETHERCAPTIONCSSOM (SR686): the boxes whose align-self `place_narrow_blocks` wrote, with the value (undone and re-derived by `rule_align_undo` at each `propagate_text_align`).
    rule_align: NodeMap<taffy::style::AlignSelf>,
    /// AETHERCENTERRESTYLEITEMS (SR782): the container align_items / justify_content `propagate_text_align` wrote, per field (undone by `rule_items_undo` before each walk; an author fold drops its field in `rule_items_drop`).
    rule_items: NodeMap<(Option<taffy::style::AlignItems>, Option<taffy::style::JustifyContent>)>,
    /// AETHERDEEP (SR10595): the boxes laid out beside their DOM parent's box ([`crate::Host::MAX_BOX_DEPTH`]), each with
    /// that parent's box, parents first; and what [`crate::flat::carry`] wrote over.
    pub(crate) flat: Vec<(taffy::NodeId, taffy::NodeId)>,
    pub(crate) flat_was: Vec<crate::flat::Was<H>>,
}

/// The multicol displacement of box `id` (0, 0 when it is not in a balanced column).
pub fn col_shift<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> (f32, f32) {
    tree.col_shift.get(&id).copied().unwrap_or((0.0, 0.0))
}

impl<H: Host> LayoutTree<H> {
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}

/// The cascaded style of each element (AETHERMETAL.md §M2's `ComputedStyles`): what [`layout`] folds onto the
/// element's boxes. `None` = no declaration applies.
pub trait ComputedStyles<H: Host> {
    fn style_of(&self, node: &H::Node) -> Option<Rc<SpecifiedStyle<H>>>;
}

/// THE entry (AETHERMETAL.md §M2): the box tree of `dom` from tag defaults and `style=""`, the cascaded
/// `styles` folded onto it, laid out at `viewport` with real text measurement.
pub fn layout<H: Host, D: Dom<Node = H::Node>, F: Fonts>(
    dom: &D,
    styles: &impl ComputedStyles<H>,
    fonts: &mut F,
    viewport: (f32, f32),
) -> LayoutTree<H> {
    let root = dom.root();
    let mut tree = build_tree::<H>(&root, viewport.0, viewport.1);
    let mut specs: Vec<(taffy::NodeId, Rc<SpecifiedStyle<H>>)> = Vec::new();
    for (tid, n) in &tree.node_map {
        if n.is_element() {
            if let Some(s) = styles.style_of(n) {
                specs.push((*tid, s));
            }
        }
    }
    apply_specs(&mut tree, &specs);
    remeasure(&mut tree, &*fonts);
    tree
}

/// The `Style` every box starts from. taffy 0.15's default `position` is `Static` (0.14's was `Relative`); a
/// relatively positioned box is the containing block of its absolutely positioned children, which is what the
/// box tree was built for (every parent a containing block), so boxes start `Relative`.
pub fn base_style() -> Style {
    Style { position: Position::Relative, ..Style::default() }
}

/// True when the iterator yields exactly one node and it is text.
fn exactly_one_text<N: DomNode>(mut it: impl Iterator<Item = N>) -> bool {
    matches!((it.next(), it.next()), (Some(n), None) if n.is_text())
}

/// Elements whose subtrees produce no boxes.
fn is_non_rendered(name: &str) -> bool {
    // noscript: scripting IS enabled here (page scripts run), so its
    // fallback content must not render. iframe/object/embed: no frame
    // support yet — an empty box is honest, raw content leaking is not.
    // option/optgroup: a <select>'s choices live in a popup, not in flow —
    // boxed, every select dumped its whole option list as page text.
    matches!(
        name,
        "head" | "script" | "style" | "title" | "meta" | "link" | "template"
            | "noscript" | "object" | "embed"
            | "option" | "optgroup" | "source"
    )
}

/// The (submit value, display label) of a `<select>`'s selected option (HTML §4.10.7 selectedness):
/// the last option whose selectedness is set — script-set selectedness (`option.selected`,
/// `select.value`) first, else the `selected` attribute — else the first option. Value is the
/// option's `value` attribute, falling back to its text; label is the option's text. Layout only
/// reads: it never writes attributes into the document.
pub fn select_selected_option<H: Host>(select: &H::Node) -> Option<(String, String)> {
    let mut first: Option<(String, String)> = None;
    let mut chosen: Option<(String, String)> = None;
    for desc in select.descendants() {
        if desc.tag().as_deref() != Some("option") {
            continue;
        }
        let label = desc.text().split_whitespace().collect::<Vec<_>>().join(" ");
        let attr_selected = desc.has_attr("selected");
        let value = desc.attr("value").unwrap_or_else(|| label.clone());
        let selected = H::option_selected(&desc).unwrap_or(attr_selected);
        let pair = (value, label);
        if selected {
            chosen = Some(pair.clone());
        }
        if first.is_none() {
            first = Some(pair);
        }
    }
    chosen.or(first)
}

/// Inline-level elements: they size to content and flow in wrapping rows.
pub fn is_inline(name: &str) -> bool {
    matches!(
        name,
        "a" | "span" | "b" | "strong" | "i" | "em" | "u" | "s" | "code" | "small" | "big"
            | "sup" | "sub" | "label" | "abbr" | "cite" | "q" | "time" | "img" | "wbr" | "br"
            | "video" | "audio" | "picture" | "svg" // AETHERSVGINLINEPAINT (SR1287): an inline svg sits on the text line (computed display inline)
            | "mark" | "del" | "ins" | "strike" | "var" | "dfn" | "kbd" | "samp" | "tt" | "acronym"
            | "bdi" | "bdo" | "data" | "output" | "nobr" | "font" | "ruby"
            | "td" | "th" | "button" | "input" | "select" | "textarea" // AETHERSELECTCONTROLSTATES (SR1280): a textarea is an inline-level control like input / select (its cols width, not the line)
    )
}

/// Quirks mode: no doctype at all, or anything other than a bare
/// `<!DOCTYPE html>`. Only the handful of rendering quirks this engine
/// actually implements key off it.
pub fn is_quirks<N: DomNode>(dom: &N) -> bool {
    let doc = if dom.kind() == NodeKind::Document {
        dom.clone()
    } else {
        let mut n = dom.clone();
        while let Some(p) = n.parent() {
            n = p;
        }
        n
    };
    for child in doc.children() {
        if let Some((name, public_id, system_id)) = child.doctype() {
            return !(name.eq_ignore_ascii_case("html") && public_id.is_empty() && system_id.is_empty());
        }
    }
    true
}

/// Table-internal boxes. They are neither block nor inline level: their
/// parent lays them out by table rules, so the inline/block machinery
/// (anonymous block boxes, the inline-with-block-children demotion) must
/// leave them alone.
pub(crate) fn is_table_part(name: &str) -> bool {
    matches!(
        name,
        "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" | "caption"
            | "colgroup" | "col"
    )
}

/// True when the node produces a box at all (mirrors the build-time skips).
fn generates_box<N: DomNode>(node: &N) -> bool {
    if let Some(tag) = node.tag() {
        if is_non_rendered(&tag) {
            return false;
        }
        if node.has_attr("hidden") || node.attr("aria-hidden").as_deref() == Some("true") {
            return false;
        }
        if tag == "input" && node.attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("hidden")) {
            return false;
        }
        true
    } else {
        node.is_text() && !node.text().trim().is_empty()
    }
}

/// A whitespace-only text node whose nearest box-generating siblings on
/// both sides are inline content (text or inline elements).
fn is_interelement_space<N: DomNode>(node: &N) -> bool {
    let inline_neighbour = |it: Vec<N>| it.into_iter().find(|n| generates_box(n)).is_some_and(|n| is_inline_node(&n));
    node.parent().is_some_and(|p| {
        p.tag().is_some_and(|t| !is_table_part(&t) || matches!(t.as_str(), "td" | "th" | "caption"))
    }) && inline_neighbour(node.preceding_siblings())
        && inline_neighbour(node.following_siblings())
}

/// True when a DOM node lays out as inline content (text or inline element).
pub fn is_inline_node<N: DomNode>(node: &N) -> bool {
    if node.is_text() {
        return true;
    }
    let Some(tag) = node.tag() else { return false };
    if !is_inline(&tag) {
        return false;
    }
    // Table cells flow by table rules whatever they contain.
    if is_table_part(&tag) {
        return true;
    }
    // Replaced media elements are inline boxes whatever their (never rendered) <source>
    // children are — testing those made a <video><source></video> a full-width block.
    if matches!(tag.as_str(), "video" | "audio" | "svg") { // AETHERSVGINLINEPAINT (SR1287): an svg's shape children never make it a block
        return true;
    }
    // An inline element that CONTAINS block-level children is broken around
    // them by CSS; the practical approximation is to lay it out as a block.
    // Treated as inline it shrank to fit while its block children still
    // wanted 100% — <span id=footer> wrapping the whole page footer came out
    // half width.
    // Tag-level test only (no recursion): the check runs at every level of
    // the build, and a subtree-deep test would make it quadratic.
    !node.children().into_iter().any(|c| generates_box(&c) && c.tag().is_some_and(|t| !is_inline(&t)))
}

/// Builds the box tree and lays it out with real text measurement.
pub fn compute_layout_sized<H: Host, F: Fonts + ?Sized>(dom: &H::Node, vw: f32, vh: f32, fonts: &F) -> LayoutTree<H> {
    let mut tree = build_tree::<H>(dom, vw, vh);
    remeasure(&mut tree, fonts);
    tree
}

/// Builds the box tree WITHOUT the measuring layout pass. Callers that
/// immediately run a cascade (which remeasures at the end) use this — the
/// double full layout per page load was a profiled cost.
pub fn build_tree<H: Host>(dom: &H::Node, vw: f32, vh: f32) -> LayoutTree<H> {
    // Inline `style="height:100vh"` resolves against this same viewport.
    let cx = ParseCx::new(vw, vh);
    let mut taffy = taffy::TaffyTree::new();
    let mut node_map = NodeMap::new();
    let mut paint_map = NodeMap::new();

    let mut flat = Vec::new();
    let root_node = build_boxes::<H>(dom, &mut taffy, &mut node_map, &mut paint_map, &mut flat, is_quirks(dom), &cx)
        .unwrap_or_else(|| taffy.new_leaf(base_style()).unwrap());

    LayoutTree {
        taffy,
        root_node,
        node_map,
        paint_map,
        viewport: (vw, vh),
        dirty: false,
        inline: NodeMap::new(),
        rowspans: Vec::new(),
        scroll: NodeMap::new(),
        col_shift: NodeMap::new(),
        multicol: NodeMap::new(),
        col_sets: NodeMap::new(),
        col_frags: NodeMap::new(),
        fixed_at: NodeMap::new(),
        relaid: 0,
        measure_epoch: 0,
        kept_token: 0,
        measured: NodeMap::new(),
        bw_pending: Vec::new(), rule_align: NodeMap::new(), rule_items: NodeMap::new(),
        flat, flat_was: Vec::new(),
    }
}

/// The most elements whose boxes may stand inside each other on a face that does not say otherwise
/// ([`crate::Host::MAX_BOX_DEPTH`]; AETHERDEEP, LEDGER SR10595; the cloud's SR2051). Every walk over the box tree recurses
/// once per box, taffy's included, so this bounds them all ([`drop_deep_anonymous`] sees to the boxes of no element). The same number as `html_core::MAX_TREE_DEPTH`, so a parsed page
/// is never flattened here; a script builds a document of any depth.
pub const MAX_BOX_DEPTH: usize = 512;

/// Builds the box (taffy node) subtree of one DOM node from TAG defaults and its `style` attribute;
/// `None` when the node generates no box. (The host's generated-content boxes are built through it too.)
pub fn build_taffy_tree<H: Host>(
    dom_node: &H::Node,
    taffy: &mut taffy::TaffyTree,
    node_map: &mut NodeMap<H::Node>,
    paint_map: &mut NodeMap<PaintStyle<H>>,
    quirks: bool,
    cx: &ParseCx,
) -> Option<taffy::NodeId> {
    build_boxes::<H>(dom_node, taffy, node_map, paint_map, &mut Vec::new(), quirks, cx)
}

/// [`build_taffy_tree`], `flat` taking the boxes laid out beside their DOM parent's (`LayoutTree::flat`).
///
/// At [`crate::Host::MAX_BOX_DEPTH`] an element that holds elements keeps the text before the first of them. The elements in
/// it follow it as its siblings, and the text after each stands in another box of the same element, as an inline box broken
/// around a block does: everything is there, in document order, in its own element's style.
///
/// What the parser placed beside its element ([`crate::DomNode::left`]) goes the same way: an element is laid out beside its
/// parent's box, a text stands in another box of its element. It has no box when that element has none or draws no children.
fn build_boxes<H: Host>(
    dom_node: &H::Node,
    taffy: &mut taffy::TaffyTree,
    node_map: &mut NodeMap<H::Node>,
    paint_map: &mut NodeMap<PaintStyle<H>>,
    flat: &mut Vec<(taffy::NodeId, taffy::NodeId)>,
    quirks: bool,
    cx: &ParseCx,
) -> Option<taffy::NodeId> {
    /// A node still to visit.
    enum Next<N> {
        Node(N),
        /// An element past the limit, and its DOM parent (an index into `parents`).
        Flat(N, usize),
        /// More text of an element at or past the limit, and that element's DOM parent when it is past.
        Rest(N, Vec<N>, Option<usize>),
        /// A text in its element's box.
        Own(N),
    }
    // AETHERDEEP (SR10595): the walk keeps its open elements in `open`, on the heap: one recursive frame was 5.9 KB, so
    // 43 nested elements ended AETHER.ELF on its 256 KiB stack.
    struct Open<N> {
        node: N,
        /// The children still to visit, the next one last (none under a textarea or a replaced element).
        walk: Vec<Next<N>>,
        kids: Vec<(taffy::NodeId, bool)>,
        /// Its DOM parent, when it is laid out beside that.
        up: Option<usize>,
        /// Its own place in `parents`, when its elements are laid out beside it.
        me: Option<usize>,
    }
    let limit = H::MAX_BOX_DEPTH.max(1);
    // The elements at or past the limit that others stand beside: the box, once built.
    let mut parents: Vec<Option<taffy::NodeId>> = Vec::new();
    // The elements the parser placed nodes beside, by id: their place in `parents`, once they have a box, and their DOM
    // parent's, when they are laid out beside it.
    type Left<N> = BTreeMap<u64, Option<(N, usize, Option<usize>)>>;
    let mut left: Left<H::Node> = BTreeMap::new();
    let enter = |node: H::Node, up: Option<usize>| -> Option<Open<H::Node>> {
        let walk = boxed_children(&node)?.into_iter().rev().map(Next::Node).collect();
        Some(Open { node, walk, kids: Vec::new(), up, me: None })
    };
    let note = |walk: &[Next<H::Node>], left: &mut Left<H::Node>| {
        for n in walk {
            if let Next::Node(n) = n && let Some(l) = n.left() {
                left.entry(l).or_default();
            }
        }
    };
    let mut open = vec![enter(dom_node.clone(), None)?];
    note(&open[0].walk, &mut left);
    let root_counts = dom_node.is_element() as usize;
    loop {
        let depth = open.len() + root_counts;
        let top = open.last_mut()?;
        if let Some(next) = top.walk.pop() {
            let (node, up) = match next {
                Next::Node(n) => (n, None),
                Next::Own(n) => {
                    let walk = boxed_children(&n).map(|_| Vec::new());
                    open.extend(walk.map(|walk| Open { node: n, walk, kids: Vec::new(), up: None, me: None }));
                    continue;
                }
                Next::Flat(n, up) => (n, Some(up)),
                Next::Rest(node, text, up) => {
                    let walk = text.into_iter().rev().map(Next::Own).collect();
                    open.push(Open { node, walk, kids: Vec::new(), up, me: None });
                    continue;
                }
            };
            let up = match node.left() {
                None => up,
                Some(l) => match left.get(&l) {
                    Some(Some((of, _, up))) if !node.is_element() => {
                        let rest = Next::Rest(of.clone(), vec![node], *up);
                        top.walk.push(rest);
                        continue;
                    }
                    Some(Some((_, me, _))) => Some(*me),
                    _ => continue,
                },
            };
            let Some(mut o) = enter(node, up) else { continue };
            note(&o.walk, &mut left);
            let holds = |w: &[Next<H::Node>]| w.iter().any(|n| matches!(n, Next::Node(n) if n.is_element() && boxed_children(n).is_some()));
            if depth >= limit && holds(&o.walk) {
                let me = parents.len();
                parents.push(None);
                o.me = Some(me);
                let (mut first, mut beside, mut text) = (None, Vec::new(), Vec::new());
                let mut close = |text: &mut Vec<H::Node>, beside: &mut Vec<Next<H::Node>>| {
                    let t = core::mem::take(text);
                    if first.is_none() {
                        first = Some(t);
                    } else if t.iter().any(|n| boxed_children(n).is_some()) {
                        beside.push(Next::Rest(o.node.clone(), t, up));
                    }
                };
                for n in o.walk.drain(..).rev() {
                    let Next::Node(n) = n else { continue };
                    if n.is_element() || n.left().is_some() {
                        close(&mut text, &mut beside);
                        beside.push(Next::Flat(n, me));
                    } else {
                        text.push(n);
                    }
                }
                close(&mut text, &mut beside);
                o.walk = first.unwrap_or_default().into_iter().rev().map(Next::Node).collect();
                top.walk.extend(beside.into_iter().rev());
            }
            open.push(o);
            continue;
        }
        let done = open.pop()?;
        let id = build_box::<H>(&done.node, done.kids, taffy, node_map, paint_map, quirks, cx);
        if let Some(me) = done.me {
            parents[me] = id;
        }
        if !left.is_empty() && id.is_some() && done.node.is_element() && !draws_no_children(&done.node) {
            if let Some(slot) = left.get_mut(&done.node.id()).filter(|s| s.is_none()) {
                let me = done.me.unwrap_or_else(|| {
                    parents.push(id);
                    parents.len() - 1
                });
                *slot = Some((done.node.clone(), me, done.up));
            }
        }
        if let (Some(id), Some(up)) = (id, done.up.and_then(|u| parents[u])) {
            flat.push((id, up));
        }
        let Some(parent) = open.last_mut() else { return id };
        if let Some(id) = id {
            parent.kids.push((id, is_inline_node(&done.node)));
        }
    }
}

/// The children of `dom_node` the box builder visits; `None` when the node itself generates no box.
fn boxed_children<N: DomNode>(dom_node: &N) -> Option<Vec<N>> {
    let node_tag = dom_node.tag();
    if let Some(t) = node_tag.as_deref() {
        if is_non_rendered(t) {
            return None;
        }
        // The HTML hidden attribute / aria-hidden remove the subtree.
        if dom_node.has_attr("hidden") || dom_node.attr("aria-hidden").as_deref() == Some("true") {
            return None;
        }
        // <input type=hidden> is a form value carrier, not a control:
        // the UA sheet gives it display:none. Pages carry many of them
        // (tokens, locale, charset); boxed, they paint as a stack of
        // phantom fields above the real content.
        if t == "input" && dom_node.attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("hidden")) {
            return None;
        }
        // <audio> without `controls` is display:none in the UA sheet.
        if t == "audio" && !dom_node.has_attr("controls") {
            return None;
        }
    } else if matches!(dom_node.kind(), NodeKind::Comment | NodeKind::Doctype) {
        // Comments and the doctype are not
        // rendered (they generate no box). Boxed, an empty block between
        // inline siblings split their line into anonymous blocks and
        // moved absolutely positioned media off their insets.
        return None;
    } else if dom_node.is_text() {
        // Whitespace-only text produces no box — except between two
        // inline siblings, where it is the word space of the line
        // ("<b>a</b> <i>b</i>"; css-text-3 §4.1.1 collapses it to one
        // space, or to nothing, in the whitespace pass).
        if dom_node.text().trim().is_empty() && !is_interelement_space(dom_node) {
            return None;
        }
    }
    Some(if draws_no_children(dom_node) { Vec::new() } else { dom_node.children() })
}

/// Whether the element's children never get boxes though it has one.
fn draws_no_children<N: DomNode>(dom_node: &N) -> bool {
    // <video>/<audio> are replaced elements: their <source>/<track>
    // children and fallback content never render; an <iframe>'s children are its fallback too
    // (HTML §4.8.5: never rendered when frames are supported — AETHERSUITE, SR131).
    // AETHERSVGINLINEPAINT (SR1287): an svg's children are drawn by its rasterizer, never boxed
    // A textarea's text is its VALUE, painted inside the control, not
    // flow content (the control is a leaf with an intrinsic size).
    dom_node.tag().is_some_and(|t| matches!(t.as_str(), "video" | "audio" | "iframe" | "svg" | "textarea"))
}

/// The box of one DOM node over the boxes of its children (`kids`: the box, and whether its node is inline).
fn build_box<H: Host>(
    dom_node: &H::Node,
    kids: Vec<(taffy::NodeId, bool)>,
    taffy: &mut taffy::TaffyTree,
    node_map: &mut NodeMap<H::Node>,
    paint_map: &mut NodeMap<PaintStyle<H>>,
    quirks: bool,
    cx: &ParseCx,
) -> Option<taffy::NodeId> {
    let node_tag = dom_node.tag();
    let dom_children = dom_node.children();
    let any_inline = kids.iter().any(|&(_, i)| i);
    let any_block = kids.iter().any(|&(_, i)| !i);
    // Mixed inline and block siblings: CSS wraps each run of consecutive
    // inline children in an ANONYMOUS BLOCK BOX, which is what keeps them
    // flowing on a shared line. Without it the whole container fell back
    // to a column and every inline sibling got its own full-width row —
    // two submit buttons meant to sit side by side stacked instead.
    let parent_tag = node_tag.clone();
    let table_container = parent_tag
        .as_deref()
        .is_some_and(|t| is_table_part(t) && !matches!(t, "td" | "th" | "caption"));
    let child_ids: Vec<taffy::NodeId> = if any_inline && any_block && !table_container {
        let mut out: Vec<taffy::NodeId> = Vec::new();
        let mut run: Vec<taffy::NodeId> = Vec::new();
        let mut flush = |run: &mut Vec<taffy::NodeId>,
                         out: &mut Vec<taffy::NodeId>,
                         taffy: &mut taffy::TaffyTree| {
            // A run of ONE keeps its place as a direct child: it already
            // had a line to itself, and boxing it would hide its own
            // alignment (the float/align_self approximation) from the
            // real container. Only runs that must SHARE a line need the
            // anonymous box.
            if run.len() < 2 {
                out.append(run);
                return;
            }
            let anon = Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                flex_wrap: taffy::style::FlexWrap::Wrap,
                align_items: taffy::style::AlignItems::BASELINE,
                size: Size { width: Dimension::percent(1.0), height: Dimension::auto() },
                ..base_style()
            };
            if let Ok(id) = taffy.new_with_children(anon, run) {
                paint_map.insert(id, PaintStyle::default());
                out.push(id);
            } else {
                out.append(run);
            }
            run.clear();
        };
        for &(id, inline) in &kids {
            if inline {
                run.push(id);
            } else {
                flush(&mut run, &mut out, taffy);
                out.push(id);
            }
        }
        flush(&mut run, &mut out, taffy);
        out
    } else {
        kids.iter().map(|&(id, _)| id).collect()
    };

    // A text run that is its box's ONLY child may shrink to the box's
    // width and wrap inside it (its min-content is its widest word).
    // With shrink 0 its flex base size was its max-content width capped
    // at the VIEWPORT, so every paragraph narrower than the viewport
    // painted past its own right edge. Runs that share a line with
    // siblings keep shrink 0: shrunk side by side, each would wrap into
    // its own column instead of flowing onto the next line.
    if let [only] = child_ids.as_slice() {
        let only_is_text = exactly_one_text(dom_children.iter().filter(|c| generates_box(*c)).cloned());
        if only_is_text {
            if let Ok(st) = taffy.style(*only) {
                let mut st = st.clone();
                st.flex_shrink = 1.0;
                let _ = taffy.set_style(*only, st);
            }
        }
    }

    let tag = node_tag.clone().unwrap_or_default();
    let inline = is_inline_node(dom_node);
    // A box whose rendered children are all inline content flows them as
    // a wrapping row (the inline-formatting-context approximation).
    let children_inline = !dom_children.is_empty()
        && dom_children
            .iter()
            .filter(|c| c.is_element() || c.is_text() && !c.text().trim().is_empty())
            .all(|c| is_inline_node(c));

    let mut style = Style {
        display: Display::Flex,
        flex_direction: if tag == "tr" || (children_inline && !child_ids.is_empty()) {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        },
        flex_wrap: if children_inline && !child_ids.is_empty() {
            taffy::style::FlexWrap::Wrap
        } else {
            taffy::style::FlexWrap::NoWrap
        },
        align_items: if children_inline && !child_ids.is_empty() {
            taffy::style::AlignItems::BASELINE
        } else {
            taffy::style::AlignItems::NORMAL
        },
        // Inline boxes keep their measured width; the row wraps instead
        // of shrinking them (shrunk text would draw more lines than the
        // measured height and overlap the next block).
        flex_shrink: if inline { 0.0 } else { 1.0 },
        // CSS initial `box-sizing: content-box` (taffy defaults to
        // border-box). html.css makes push buttons and selects
        // border-box; their UA min sizes below are border-box sizes.
        box_sizing: if ua_border_box(dom_node, &tag) {
            taffy::style::BoxSizing::BorderBox
        } else {
            taffy::style::BoxSizing::ContentBox
        },
        size: Size {
            width: if inline { Dimension::auto() } else { Dimension::percent(1.0) },
            height: Dimension::auto(),
        },
        // No UA minimum: an empty block box is zero-tall in CSS (form
        // controls get their intrinsic sizes in ua_control below).
        min_size: Size { width: LengthPercentageAuto::auto(), height: LengthPercentageAuto::auto() },
        margin: {
            let [t, r, b, l] = if inline { [0.0; 4] } else { ua_margin(&tag, nested_list(dom_node)) };
            Rect {
                top: LengthPercentageAuto::length(t),
                right: LengthPercentageAuto::length(r),
                bottom: LengthPercentageAuto::length(b),
                left: LengthPercentageAuto::length(l),
            }
        },
        padding: if matches!(tag.as_str(), "td" | "th") {
            // html.css: `td, th { padding: 1px }`.
            Rect::length(1.0)
        } else {
            Rect {
                left: LengthPercentage::length(if !inline && matches!(tag.as_str(), "ul" | "ol" | "menu" | "dir") { 40.0 } else { 0.0 }),
                right: LengthPercentage::length(0.0),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            }
        },
        border: if tag == "hr" {
            Rect { left: LengthPercentage::length(1.0), right: LengthPercentage::length(1.0), top: LengthPercentage::length(1.0), bottom: LengthPercentage::length(1.0) }
        } else {
            Rect::zero()
        },
        ..base_style()
    };

    ua_control(dom_node, &tag, &mut style);

    // <br>: a zero-height full-width item forces a wrap break in the
    // inline row without adding vertical space of its own.
    if tag == "br" {
        style.size.width = Dimension::percent(1.0);
        style.size.height = Dimension::length(0.0);
        style.min_size = Size { width: LengthPercentageAuto::auto(), height: LengthPercentageAuto::length(0.0) };
    }

    // Inline style="..." — paint properties plus width/height.
    let mut paint = PaintStyle::<H>::default();
    if !inline {
        if let Some(k) = ua_margin_em(&tag, nested_list(dom_node)) {
            let built = ua_margin(&tag, nested_list(dom_node))[0];
            paint.ua_vmargin = Some((k, built));
        }
    }
    // AETHERFILEFACE (SR463): html.css gives `input[type="file" i]` no background (initial): Chromium paints ButtonFace on
    // the inner Choose-File button only, which both rings' file paint draws over the button sub-box (`BUTTON_FACE`). AETHERIMAGEINPUTFACE (SR701): `input[type="image" i]` gets none either (`is_image_input`).
    if control_kind(dom_node) == Some(Control::Button) && !dom_node.attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("file")) && !is_image_input(dom_node) {
        // Chromium's ButtonFace.
        paint.background = Some(BUTTON_FACE);
    }
    if tag == "mark" {
        // html.css: `mark { background-color: yellow; color: black }`.
        paint.background = Some((255, 255, 0));
        paint.color = Some((0, 0, 0));
    }
    if tag == "hr" {
        // html.css: `hr { color: gray; border-style: inset; border-width: 1px }`
        // — an inset stroke paints its top/left darker than its bottom/right.
        let (dark, light) = ((154, 154, 154), (238, 238, 238));
        paint.border = Some([Some((1.0, dark)), Some((1.0, light)), Some((1.0, light)), Some((1.0, dark))]);
    }
    if dom_node.is_element() {
        // UA / presentational alignment defaults, applied BEFORE the
        // author cascade so any real rule wins: <center> and <th> centre
        // their content, and the legacy align="" attribute still aligns.
        // AETHERCENTERLAYOUT (SR421): html.css `center { text-align: -webkit-center }` and Blink's align=center|middle /
        // right are -webkit-center (5) / -webkit-right (6), which also place narrow block children
        // (`propagate_text_align`); `th` is -internal-center, inline content only (1).
        // AETHERCAPTIONUAALIGN (SR452): html.css `caption { text-align: -webkit-center }` (5, the seat's ruling: Blink over
        // the spec's center); a stylesheet, style="" or align= on the caption still wins, as for `th`.
        paint.text_align = match tag.as_str() {
            "center" => Some(5),
            "th" => Some(1),
            "caption" => Some(5),
            // The quirks-mode table quirk: a table does NOT inherit
            // text-align from its ancestors. Every legacy page that
            // wraps its layout table in <center> (Hacker News) relies
            // on it — without the reset the whole page centres.
            "table" if quirks => Some(0),
            _ => None,
        };
        // AETHERCAPTIONSIDE (SR460): a caption's align= is caption-side (`caption_side_attr`), never text-align.
        br_clear_hint::<H>(dom_node, &tag, &mut style, &mut paint, cx); if let Some(a) = dom_node.attr("align").filter(|a| tag != "caption" && !table_align_hint::<H>(a, &tag, &mut style, &mut paint, cx)) { // AETHERFLOATBFC (SR1292): br clear= first
            match a.trim().to_ascii_lowercase().as_str() {
                "center" | "middle" => paint.text_align = Some(5),
                "right" => paint.text_align = Some(6),
                "left" => paint.text_align = Some(7), // AETHERTEXTALIGNCODES (SR724): align=left is -webkit-left (7), not CSS left (4)
                _ => {}
            }
        }
        // AETHERCAPTIONSIDECSS (SR462): align= is the lowest-priority source of caption-side; style="" (below) and the
        // author cascade (`merge_paint` in `apply_specs`) overlay it.
        if tag == "caption" {
            paint.caption_side = caption_side_attr(dom_node);
        }
        if let Some(inline) = dom_node.attr("style") {
            let saved = paint.text_align;
            apply_inline_style::<H>(&inline, &mut style, &mut paint, cx);
            if paint.text_align.is_none() {
                paint.text_align = saved;
            }
        }
    }

    if let Ok(node_id) = taffy.new_with_children(style, &child_ids) {
        node_map.insert(node_id, dom_node.clone());
        paint_map.insert(node_id, paint);
        Some(node_id)
    } else {
        None
    }
}

/// The kind of form control a node is, by Chromium's UA rendering:
/// text-like field, checkbox, radio, push button, select, textarea.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    Field,
    Checkbox,
    Radio,
    Button,
    Select,
    Textarea,
}

pub fn control_kind<N: DomNode>(node: &N) -> Option<Control> {
    let tag = node.tag()?;
    match tag.as_str() {
        "button" => Some(Control::Button),
        "select" => Some(Control::Select),
        "textarea" => Some(Control::Textarea),
        "input" => {
            let t = node.attr("type").unwrap_or_else(|| "text".to_string()).trim().to_ascii_lowercase();
            Some(match t.as_str() {
                "checkbox" => Control::Checkbox,
                "radio" => Control::Radio,
                "submit" | "reset" | "button" | "image" | "file" | "color" => Control::Button,
                _ => Control::Field,
            })
        }
        _ => None,
    }
}

// ---- AETHERCAPTIONSIDE (SR460): a caption's align= is caption-side, never text-align ---------------------------

/// AETHERCAPTIONSIDE (SR460): the caption-side a `<caption>`'s align= presentation attribute maps to (Blink's
/// HTMLTableCaptionElement::CollectStyleForPresentationAttribute: align -> caption-side, whose parser keeps only
/// top | bottom, ASCII case-insensitive): Some(false) top, Some(true) bottom, None for any other value (left / right /
/// center are dropped, and never become text-align). AETHERCAPTIONSIDECSS (SR462): read into
/// `PaintStyle::caption_side` as the lowest-priority source (the cascade overlays it).
pub fn caption_side_attr<N: DomNode>(node: &N) -> Option<bool> {
    match node.attr("align")?.trim().to_ascii_lowercase().as_str() {
        "top" => Some(false),
        "bottom" => Some(true),
        _ => None,
    }
}

/// AETHERCAPTIONSIDE (SR460): a table is a flex column whose caption sits where the DOM put it (first); a caption
/// child whose caption-side is bottom moves after the table's other children, the rest keep their order.
/// AETHERCAPTIONSIDECSS (SR462): run once the cascade is folded (`apply_specs`), reading `PaintStyle::caption_side`
/// (align= under style="" under the author cascade); the property inherits, so a caption's used value is the first
/// one specified on itself or an ancestor box, top when none is. Idempotent: a second fold moves nothing.
/// AETHERCAPTIONCSSOM (SR686): every caption is placed by side (`caption_sides_around`): top ones before the rows, bottom ones after, each in DOM order.
fn caption_side_order<H: Host>(tree: &mut LayoutTree<H>) {
    if !tree.node_map.values().any(|n| n.tag().as_deref() == Some("caption")) {
        return;
    }
    let mut below: BTreeMap<u64, Vec<taffy::NodeId>> = BTreeMap::new();
    for (id, n) in &tree.node_map {
        if n.tag().as_deref() != Some("caption") {
            continue;
        }
        let Some(table) = tree.taffy.parent(*id) else { continue };
        if tree.node_map.get(&table).is_some_and(|t| t.tag().as_deref() == Some("table")) {
            below.entry(u64::from(table)).or_default().push(*id);
        }
    }
    for (table, caps) in below {
        let table = taffy::NodeId::from(table);
        let kids = tree.taffy.children(table).unwrap_or_default();
        let (moved, rest): (Vec<taffy::NodeId>, Vec<taffy::NodeId>) = kids.iter().copied().partition(|k| caps.contains(k));
        let rest = caption_sides_around(tree, table, moved, rest);
        if rest != kids {
            let _ = tree.taffy.set_children(table, &rest);
        }
    }
}

/// Chromium's control font: `font: -webkit-small-control` = 40/3 px (13.333333px; getComputedStyle reads 13.3333px). SR1023.
pub const CONTROL_FONT_PX: f32 = 40.0 / 3.0;

/// Single-line advance of `text` at `size` in the given family.
fn text_advance<F: Fonts + ?Sized>(fonts: &F, text: &str, family: u16, size: f32) -> f32 {
    let sel = FontSel::new(family, 400, false);
    if !fonts.has_face(sel) {
        return text.len() as f32 * size * 0.5;
    }
    fonts.measure(text, &Adv::new(sel, size, 0.0))
}

fn control_line_height<F: Fonts + ?Sized>(fonts: &F, family: u16) -> f32 {
    let sel = FontSel::new(family, 400, false);
    if fonts.has_face(sel) { fonts.line_height(sel, CONTROL_FONT_PX, 0.0) } else { 15.0 }
}

/// AETHERSUBMITCAPTION (SR410): one line of a button label in `family` at `size` (= `control_line_height`
/// at family 0 and the control font size).
fn button_line_height<F: Fonts + ?Sized>(fonts: &F, family: u16, size: f32) -> f32 {
    let sel = FontSel::new(family, 400, false);
    if fonts.has_face(sel) { fonts.line_height(sel, size, 0.0) } else { 15.0 * size / CONTROL_FONT_PX }
}

/// UA (html.css + Chromium's control theme) box metrics of form controls:
/// text fields `padding: 1px 2px; border: 2px inset` with one line of the
/// 13.333px control font and the `size=20` default width; checkbox and
/// radio 13x13 with their 3px/4px (radio 3px 3px 0 5px) margins; buttons
/// `padding: 1px 6px; border: 2px outset` (an image input none, a color input `border: 1px; padding: 1px 2px`,
/// html.css); select a 1px border around its
/// label and the arrow; textarea `padding: 2px; border: 1px` sized by
/// rows x cols of the monospace control font.
fn ua_control<N: DomNode>(node: &N, _tag: &str, style: &mut Style) {
    let Some(kind) = control_kind(node) else { return };
    let lp = LengthPercentage::length;
    let rect = |t: f32, r: f32, b: f32, l: f32| Rect { top: lp(t), right: lp(r), bottom: lp(b), left: lp(l) };
    match kind {
        Control::Field => {
            style.padding = rect(1.0, 2.0, 1.0, 2.0);
            style.border = rect(2.0, 2.0, 2.0, 2.0);
        }
        Control::Checkbox | Control::Radio => {
            style.size = Size { width: Dimension::length(13.0), height: Dimension::length(13.0) };
            style.padding = rect(0.0, 0.0, 0.0, 0.0);
            style.border = rect(0.0, 0.0, 0.0, 0.0);
            let m = if kind == Control::Radio { [3.0, 3.0, 0.0, 5.0] } else { [3.0, 3.0, 3.0, 4.0] };
            style.margin = Rect {
                top: LengthPercentageAuto::length(m[0]),
                right: LengthPercentageAuto::length(m[1]),
                bottom: LengthPercentageAuto::length(m[2]),
                left: LengthPercentageAuto::length(m[3]),
            };
            style.align_self = Some(taffy::style::AlignSelf::CENTER);
        }
        // AETHERFILEUAEDGES (SR459): html.css `input[type="file" i] { padding: initial; border: initial }`: the input has
        // no UA edges; its Choose-File button carries the push edges, inside the content `control_intrinsic` gives.
        Control::Button if node.tag().as_deref() == Some("input") && node.attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("file")) => {
            style.padding = rect(0.0, 0.0, 0.0, 0.0);
            style.border = rect(0.0, 0.0, 0.0, 0.0);
        }
        // AETHERIMAGEINPUTBOX (SR455): html.css `input[type="image" i] { padding: initial; border: initial }`, so an
        // image input has no UA edges and its border box is the image (or alt-label) size `control_intrinsic` gives.
        // AETHERIMAGEINPUTFETCH (SR461): the guard is the ONE node predicate `is_image_input`.
        Control::Button if is_image_input(node) => {
            style.padding = rect(0.0, 0.0, 0.0, 0.0);
            style.border = rect(0.0, 0.0, 0.0, 0.0);
        }
        // AETHERCOLORUAEDGES (SR458): html.css `input[type="color" i] { border: 1px; padding: 1px 2px }`, not the push
        // button's edges, so `control_intrinsic`'s 44 x 23 content keeps the 50 x 27 border box on Chromium's edges.
        Control::Button if node.tag().as_deref() == Some("input") && node.attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("color")) => {
            style.padding = rect(1.0, 2.0, 1.0, 2.0);
            style.border = rect(1.0, 1.0, 1.0, 1.0);
        }
        Control::Button => {
            // AETHERFILEUAEDGES (SR459): the push edges from their ONE source, `push_button_edges`.
            let (b, p) = push_button_edges();
            style.padding = rect(p.top, p.right, p.bottom, p.left);
            style.border = rect(b.top, b.right, b.bottom, b.left);
        }
        Control::Select => {
            style.padding = rect(0.0, 0.0, 0.0, 0.0);
            style.border = rect(1.0, 1.0, 1.0, 1.0);
        }
        Control::Textarea => {
            style.padding = rect(2.0, 2.0, 2.0, 2.0);
            style.border = rect(1.0, 1.0, 1.0, 1.0);
        }
    }
}

/// Intrinsic CONTENT size of a leaf form control (taffy adds its padding
/// and border, so author `box-sizing` works as in CSS): one control-font
/// line by the `size=20` average-character width for a field, the label
/// for a button-like input, the selected label plus the arrow for a
/// select, rows x cols of the monospace control font for a textarea.
/// AETHERSUBMITCAPTION (SR410): a button-like input's label is measured in the element's own font, `font`
/// = (family, size) — the author's family when one is set, else family 0 as before — so the caption the
/// painter centres fits the box (byte-identical at the UA defaults).
fn control_intrinsic<H: Host, F: Fonts + ?Sized>(node: &H::Node, fonts: &F, font: (u16, f32)) -> Option<(f32, f32)> {
    let kind = control_kind(node)?;
    let attr = |name: &str| node.attr(name);
    let lh = control_line_height(fonts, 0);
    match kind {
        Control::Field => {
            let size = attr("size").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(20.0);
            Some((size * 7.45, lh))
        }
        Control::Button if node.tag().as_deref() == Some("input") => {
            // AETHERBUTTONLABELONE (SR423): a push button's label is the ONE rule, `button_label`, the host paint
            // calls too. AETHERCONTROLINTRINSIC (SR448): image / file / color size by their own measured rules
            // (Chromium), each in the element's font through the same `text_advance` / `button_line_height`.
            let t = attr("type").unwrap_or_default();
            let adv = |s: &str| text_advance(fonts, s, font.0, font.1);
            let line = button_line_height(fonts, font.0, font.1);
            match t.trim().to_ascii_lowercase().as_str() {
                // The decoded image's size when the host has it; else a button labelled by Chromium's
                // HTMLInputElement::AltText: alt, else value when alt is missing, an empty result "Submit"
                // (IDS_FORM_INPUT_ALT).
                // AETHERIMAGEINPUTFETCH (SR461): the AltText rule is `image_alt_label`, the host's failure paint's too.
                "image" => H::img_intrinsic(node).or_else(|| {
                    let (alt, value) = (attr("alt"), attr("value"));
                    Some((adv(&image_alt_label(alt.as_deref(), value.as_deref())), line))
                }),
                // Chromium LayoutFileUploadControl: ceil(max(34 x "0" (kDefaultWidthNumChars), the button's border
                // box + 4 (kAfterButtonSpacing) + the status text)). AETHERFILEUAEDGES (SR459): the input has no UA
                // edges (ua_control's file arm), so this is the whole border box and the inner button's own edges
                // (`push_button_edges`) are inside it, the height the button's border box (line + 6).
                "file" => {
                    let (button, value) = (file_label(attr("multiple").is_some()).0, attr("value"));
                    let (b, p) = push_button_edges();
                    let (ew, eh) = (b.left + p.left + p.right + b.right, b.top + p.top + p.bottom + b.bottom);
                    Some((crate::fmath::ceil((34.0 * adv("0")).max(adv(button) + ew + 4.0 + adv(&*file_status(value.as_deref(), attr("multiple").is_some(), 1)))), line + eh))
                }
                // html.css: a fixed 50 x 27 swatch border box, font-independent. AETHERCOLORUAEDGES (SR458): over the color
                // arm's own edges in ua_control (border 1px + padding 1px 2px = 6 x 4), so the content is html.css's 44 x 23.
                "color" => Some((50.0 - 6.0, 27.0 - 4.0)),
                // AETHERPUSHTRIM (SR440): the push types through the ONE `is_push_type` predicate (a padded or
                // mixed-case type is the same push button); anything else keeps the Submit stand-in.
                _ => {
                    let value = attr("value");
                    let push = is_push_type(&t);
                    Some((adv(&button_label(if push { t.as_str() } else { "submit" }, value.as_deref())), line))
                }
            }
        }
        Control::Select => {
            let label = select_widest_label::<H, F>(node, fonts); // AETHERSELECTCONTROLSTATES (SR1280): the widest option label, not the selected one
            Some((label + 4.0 + 20.0, select_rows::<H>(node) * lh + 2.0)) // AETHERSELECTCONTROLSTATES (SR1280): a size / multiple list box is that many rows
        }
        Control::Textarea => {
            let rows = attr("rows").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(2.0);
            let cols = attr("cols").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(20.0);
            let cw = text_advance(fonts, "0", 2, CONTROL_FONT_PX);
            Some((cols * cw + 17.0, rows * control_line_height(fonts, 2)))
        }
        _ => None,
    }
}

/// AETHERBUTTONLABELONE (SR423): the caption a push-button `<input>` shows (HTML §4.10.5.1.18 / .20 / .21 and
/// the rendering section's button labels), the ONE rule both the intrinsic size (`control_intrinsic`) and the
/// host paint (`forms::button_label`) read: its `value` when present (an empty value is an empty caption), else
/// the UA default, "Submit" for a submit button, "Reset" for a reset button, nothing for a plain button. `ty` is
/// the raw type attribute (trimmed and compared ASCII case-insensitively here).
pub fn button_label<'a>(ty: &str, value: Option<&'a str>) -> alloc::borrow::Cow<'a, str> {
    use alloc::borrow::Cow;
    if let Some(v) = value {
        return Cow::Borrowed(v);
    }
    let ty = ty.trim();
    if ty.eq_ignore_ascii_case("submit") {
        Cow::Borrowed("Submit")
    } else if ty.eq_ignore_ascii_case("reset") {
        Cow::Borrowed("Reset")
    } else {
        Cow::Borrowed("")
    }
}

/// AETHERPUSHTRIM (SR440): whether an `<input>`'s raw `type` attribute names a push button (submit, reset, button),
/// trimmed and compared ASCII case-insensitively as `button_label` reads it: the ONE predicate the intrinsic size
/// (`control_intrinsic`), the host paint's push arm (render/mod.rs) and AETHER.ELF's caption (paint.rs) all call, so a
/// padded type (`type=" submit "`) is sized, labelled and painted as the same push button. Narrower than
/// `control_kind`'s `Control::Button` (which also covers image / file / color).
pub fn is_push_type(ty: &str) -> bool {
    let ty = ty.trim();
    ty.eq_ignore_ascii_case("submit") || ty.eq_ignore_ascii_case("reset") || ty.eq_ignore_ascii_case("button")
}

/// AETHERIMAGEINPUTBOX (SR455): whether an `<input>`'s raw `type` attribute names an image button, trimmed and compared
/// ASCII case-insensitively as `is_push_type` reads it: the ONE predicate `ua_control` (no UA edges) and the host paint
/// (no control frame, render/mod.rs) both call.
pub fn is_image_type(ty: &str) -> bool {
    ty.trim().eq_ignore_ascii_case("image")
}

/// AETHERIMAGEINPUTFETCH (SR461): whether a node is an `<input>` whose type `is_image_type` names: the ONE node predicate
/// `ua_control`'s image arm, the img sizing rule in `layout` (width / height attributes, else the decoded size), and the
/// host's image fetch (net `collect_image_urls`) and img paint (render/mod.rs) all call, so an image input rides an img's path.
pub fn is_image_input<N: DomNode>(node: &N) -> bool {
    node.tag().as_deref() == Some("input") && node.attr("type").is_some_and(|t| is_image_type(&t))
}

/// AETHERIMAGEINPUTFETCH (SR461): an image input's label when it has no image (Chromium's HTMLInputElement::AltText): `alt`,
/// else `value` when alt is missing, an empty result "Submit" (IDS_FORM_INPUT_ALT), through `button_label`. The ONE rule
/// `control_intrinsic` sizes the box by and the host render paints on a failed or missing image.
pub fn image_alt_label<'a>(alt: Option<&'a str>, value: Option<&'a str>) -> alloc::borrow::Cow<'a, str> {
    button_label("submit", alt.or(value).filter(|s| !s.is_empty()))
}

/// AETHERCONTROLINTRINSIC (SR448): a file input's two UA strings (Chromium's IDS_FORM_FILE_BUTTON_LABEL /
/// IDS_FORM_MULTIPLE_FILES_BUTTON_LABEL and IDS_FORM_FILE_NO_FILE_LABEL): the button's caption, "Choose Files"
/// with `multiple`, and the status text shown while no file is chosen. Read by `control_intrinsic`.
pub fn file_label(multiple: bool) -> (&'static str, &'static str) {
    (if multiple { "Choose Files" } else { "Choose File" }, "No file chosen")
}

/// AETHERFILEUAEDGES (SR459): html.css's push button edges (`padding: 1px 6px; border: 2px outset`) as taffy
/// (border, padding): the ONE source `ua_control`'s Button arm, `control_intrinsic`'s file arm (the Choose-File
/// button inside a file input with no edges of its own) and both rings' file paint read.
pub fn push_button_edges() -> (taffy::Rect<f32>, taffy::Rect<f32>) {
    let border = taffy::Rect { left: 2.0, right: 2.0, top: 2.0, bottom: 2.0 };
    let padding = taffy::Rect { left: 6.0, right: 6.0, top: 1.0, bottom: 1.0 };
    (border, padding)
}

/// AETHERFILEFACE (SR463): Chromium's ButtonFace, the ONE source of a push button's UA background (`build_taffy_tree`)
/// and of the face both rings' file paint draw on a file input's Choose-File button sub-box (the host's
/// `paint_file_color`, AETHER.ELF's paint.rs `file_color`), the input itself painting none.
pub const BUTTON_FACE: (u8, u8, u8) = UA_LIGHT.face; // AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the light row's face, (239, 239, 239)

/// AETHERFILECOLORPAINT (SR456): a color input's swatch (Chromium html.css: the input's 1px border and 1px 2px padding,
/// `::-webkit-color-swatch-wrapper { padding: 4px 2px }`, `::-webkit-color-swatch { border: 1px solid #777777 }`): the
/// swatch's border box sits (x, y) px in from the input's border box on each side, with a 1 px frame in the colour
/// round the value's fill (50 x 27 -> 40 x 15). Read by the host render's file/color arm and AETHER.ELF's paint.rs.
pub const COLOR_SWATCH: (f32, f32, (u8, u8, u8)) = (5.0, 6.0, (119, 119, 119));

// ---- AETHERCAPTIONCORE (SR438): a push button's caption geometry, one rule for both rings ----------------------

/// AETHERCAPTIONCORE (SR438): where a push button's caption sits: `x` the pen's left edge (sub-pixel, never
/// rounded), `top` the origin of its one line box, `clip` the padding box as (x0, y0, x1, y1) (html.css `input
/// { overflow: clip }`; a pixel (x, y) is inside when x >= x0 && x < x1 && y >= y0 && y < y1, in f32).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionBox {
    pub x: f32,
    pub top: f32,
    pub clip: (f32, f32, f32, f32),
}

impl CaptionBox {
    /// The baseline row: `top` plus the ring's offset from a line box's top to its baseline (`lead`, the
    /// half-leading rule `Fonts::baseline_offset` at `line-height: normal`), rounded half away from zero — what
    /// the host's `draw_lines` + text_host `draw_glyph` produce from `top`.
    pub fn baseline(&self, lead: f32) -> f32 {
        crate::fmath::round(self.top + lead)
    }
}

/// AETHERCAPTIONCORE (SR438): the ONE caption geometry both rings paint a push button's label by (the host's
/// render/mod.rs push arm, AETHERSUBMITCAPTION SR410, and AETHER.ELF's paint.rs `caption`, AETHER-ELFCAPTION
/// SR434): the border box at (`bx`, `by`) sized `bw` x `bh` with its taffy `border` / `padding` edges, the label
/// `text_w` wide (measured by the ring in the element's font) and the extents `ascent` / `descent` the line is
/// centred by. The label centres on both axes in the content box (an overflowing label stays centred: one line,
/// never wrapped), its inked line (ascent + descent) on the content box's middle, and clips to the padding box.
/// The arithmetic is the host's, expression for expression, so its pixels do not move. Pure, no font.
/// AETHERCAPTIONEXTENTS (SR453): both rings pass the font's RAW (unrounded) ascent / descent in px — the host's
/// `text_extents`, AETHER.ELF's txt.rs `extents` — so only the baseline is rounded, once, in [`CaptionBox::baseline`].
#[allow(clippy::too_many_arguments)]
pub fn caption_box(
    bx: f32,
    by: f32,
    bw: f32,
    bh: f32,
    border: taffy::Rect<f32>,
    padding: taffy::Rect<f32>,
    text_w: f32,
    ascent: f32,
    descent: f32,
) -> CaptionBox {
    let (pad, bord) = (padding, border);
    let inset_l = pad.left + bord.left;
    let inset_r = pad.right + bord.right;
    let content_x = bx + inset_l;
    let content_y = by + pad.top + bord.top;
    let content_w = (bw - inset_l - inset_r).max(0.0);
    let content_h = (bh - pad.top - bord.top - pad.bottom - bord.bottom).max(0.0);
    let center_y = content_y + content_h / 2.0;
    CaptionBox {
        x: content_x + (content_w - text_w) / 2.0,
        top: center_y - (ascent + descent) / 2.0,
        clip: (bx + bord.left, by + bord.top, bx + bw - bord.right, by + bh - bord.bottom),
    }
}

#[cfg(test)]
mod caption_box_kat {
    use super::{caption_box, CaptionBox};
    use taffy::Rect;

    fn edges(left: f32, right: f32, top: f32, bottom: f32) -> Rect<f32> {
        Rect { left, right, top, bottom }
    }

    /// A label narrower than the content box: centred on both axes, clipped to the padding box.
    #[test]
    fn captioncore_fits_kat() {
        let c = caption_box(10.0, 20.0, 100.0, 30.0, edges(2.0, 2.0, 2.0, 2.0), edges(6.0, 6.0, 1.0, 1.0), 40.0, 12.0, 3.0);
        // content box (18, 23) 84 x 24; x = 18 + (84 - 40) / 2; top = 23 + 12 - 7.5
        assert_eq!(c, CaptionBox { x: 40.0, top: 27.5, clip: (12.0, 22.0, 108.0, 48.0) });
        assert_eq!(c.baseline(12.0), 40.0); // 39.5 rounds half away from zero
        assert_eq!(c.baseline(11.0), 39.0); // 38.5 likewise
        assert_eq!(c.baseline(10.9), 38.0);
    }

    /// A label wider than the content box stays centred (its pen left of the content box); the clip is still
    /// the padding box, not the content box.
    #[test]
    fn captioncore_overflow_kat() {
        let c = caption_box(10.0, 20.0, 100.0, 30.0, edges(2.0, 2.0, 2.0, 2.0), edges(6.0, 6.0, 1.0, 1.0), 120.0, 12.0, 3.0);
        assert_eq!(c.x, 0.0); // 18 + (84 - 120) / 2
        assert!(c.x < 18.0);
        assert_eq!(c.top, 27.5);
        assert_eq!(c.clip, (12.0, 22.0, 108.0, 48.0));
    }

    /// Padding wider than the box: the content box clamps to 0 x 0 at its corner and the label centres on that
    /// point; fractional edges pass through unrounded; a negative baseline rounds away from zero too.
    #[test]
    fn captioncore_clamped_kat() {
        let c = caption_box(0.5, 0.25, 10.0, 6.0, edges(1.0, 1.0, 1.0, 1.0), edges(6.0, 6.0, 3.0, 3.0), 8.0, 4.0, 2.0);
        // content (7.5, 4.25) 0 x 0; x = 7.5 - 4; top = 4.25 - 3
        assert_eq!(c, CaptionBox { x: 3.5, top: 1.25, clip: (1.5, 1.25, 9.5, 5.25) });
        assert_eq!(c.baseline(0.25), 2.0);
        let n = CaptionBox { x: 0.0, top: -3.0, clip: (0.0, 0.0, 0.0, 0.0) };
        assert_eq!(n.baseline(0.5), -3.0); // -2.5 rounds away from zero
    }

    /// AETHERCAPTIONEXTENTS (SR453): a fractional (raw) extent centres the line unrounded; the same box fed the
    /// rounded extents lands its baseline one pixel higher — the pixel the two rings differed by.
    #[test]
    fn captionextents_fractional_kat() {
        let (b, p) = (edges(2.0, 2.0, 2.0, 2.0), edges(6.0, 6.0, 1.0, 1.0));
        let raw = caption_box(10.0, 20.0, 100.0, 30.0, b, p, 40.0, 11.75, 2.625);
        // content box (18, 23) 84 x 24, middle 35; top = 35 - 14.375 / 2
        assert_eq!(raw, CaptionBox { x: 40.0, top: 27.8125, clip: (12.0, 22.0, 108.0, 48.0) });
        assert_eq!(raw.baseline(12.75), 41.0); // 40.5625
        let rounded = caption_box(10.0, 20.0, 100.0, 30.0, b, p, 40.0, 12.0, 3.0);
        assert_eq!(rounded.top, 27.5);
        assert_eq!(rounded.baseline(12.75), 40.0); // 40.25
    }
}

/// Controls the UA sheet sizes as border-box: buttons, selects, and the
/// button-like / checkable inputs.
fn ua_border_box<N: DomNode>(node: &N, tag: &str) -> bool {
    match tag {
        "button" | "select" => true,
        "input" => node.is_element() && {
            let t = node.attr("type").unwrap_or_else(|| "text".to_string()).trim().to_ascii_lowercase();
            matches!(t.as_str(), "submit" | "reset" | "button" | "checkbox" | "radio" | "image" | "color" | "file")
        },
        _ => false,
    }
}

/// True when a list sits inside another list: the UA sheet drops the
/// block margins of nested lists (`ul ul, ol ul, ... { margin-block: 0 }`).
fn nested_list<N: DomNode>(node: &N) -> bool {
    let is_list = |n: &N| n.tag().is_some_and(|t| matches!(t.as_str(), "ul" | "ol" | "menu" | "dir" | "dl"));
    is_list(node) && node.ancestors().iter().any(|a| is_list(a) && a.tag().is_some_and(|t| t != "dl"))
}

/// UA default margins [top, right, bottom, left] in px — Chromium's html.css
/// (the WHATWG rendering section, §15.3.3 / §15.3.6 / §15.3.8): `em` values
/// resolve against the element's own UA font size.
fn ua_margin(tag: &str, nested_list: bool) -> [f32; 4] {
    let em = match tag {
        "pre" | "listing" | "xmp" | "plaintext" => 13.0, // monospace default size
        _ => default_font_size(tag, 16.0),
    };
    let v = |k: f32| [k * em, 0.0, k * em, 0.0];
    match tag {
        "body" => [8.0; 4],
        "p" | "dl" | "pre" | "listing" | "xmp" | "plaintext" => v(1.0),
        "ul" | "ol" | "menu" | "dir" => if nested_list { [0.0; 4] } else { v(1.0) },
        "blockquote" | "figure" => [em, 40.0, em, 40.0],
        "dd" => [0.0, 0.0, 0.0, 40.0],
        "h1" => v(0.67),
        "h2" => v(0.83),
        "h3" => v(1.0),
        "h4" => v(1.33),
        "h5" => v(1.67),
        "h6" => v(2.33),
        "hr" => v(0.5),
        "fieldset" => [0.0, 2.0, 0.0, 2.0],
        // Generic blocks have NO UA margin in CSS. (An old 2px-all-round
        // default accumulated once per nesting level.)
        _ => [0.0; 4],
    }
}

/// The em factor of an element's UA vertical margins (None = no em margin).
fn ua_margin_em(tag: &str, nested_list: bool) -> Option<f32> {
    match tag {
        "p" | "dl" | "pre" | "listing" | "xmp" | "plaintext" | "blockquote" | "figure" | "h3" => Some(1.0),
        "ul" | "ol" | "menu" | "dir" if !nested_list => Some(1.0),
        "h1" => Some(0.67),
        "h2" => Some(0.83),
        "h4" => Some(1.33),
        "h5" => Some(1.67),
        "h6" => Some(2.33),
        "hr" => Some(0.5),
        _ => None,
    }
}

/// UA default font FAMILY per element (html.css): code-ish tags are `monospace`; form controls take
/// Chromium's `-webkit-small-control` system font, whose computed family on Linux is `Arial`.
pub fn default_family<H: Host>(tag: &str, inherited: u16) -> u16 {
    match tag {
        "code" | "pre" | "kbd" | "samp" | "tt" | "textarea" | "listing" | "xmp" | "plaintext" => crate::MONO,
        "input" | "select" | "button" => H::control_family(),
        _ => inherited,
    }
}

/// UA default white-space per element (html.css): pre-ish elements
/// preserve, `nobr` does not wrap; everything else inherits.
pub fn default_white_space(tag: &str, inherited: u8) -> u8 {
    match tag {
        "pre" | "listing" | "xmp" | "plaintext" => 2,
        "nobr" => 1,
        "textarea" => 3,
        _ => inherited,
    }
}

/// UA default line-through (html.css: s, strike, del).
pub fn default_line_through(tag: &str, inherited: bool) -> bool {
    inherited || matches!(tag, "s" | "strike" | "del")
}

/// UA default font-weight per element (html.css: `b, strong { font-weight: bolder }`, headings and
/// `th` bold), shared by the measurer and the painter.
pub fn default_weight(tag: &str, inherited: u16) -> u16 {
    match tag {
        "b" | "strong" => FontWeight::Bolder.resolve(inherited),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => 700,
        "input" | "select" | "textarea" | "button" => 400, // AETHERCSSCONTROLUAFONT (SR1009): font: -webkit-small-control resets the weight
        _ => inherited,
    }
}

/// The inherited direction unless the element's `dir` attribute sets it (HTML §3.2.6.4 → the UA sheet's
/// `[dir=rtl] { direction: rtl }`); `dir=auto` takes [`dir_auto_rtl`] (AETHERDIRAUTOFIRSTSTRONG SR1165).
pub fn default_rtl<N: DomNode>(node: &N, inherited: bool) -> bool {
    if !node.is_element() {
        return inherited;
    }
    match node.attr("dir").map(|d| d.trim().to_ascii_lowercase()) {
        Some(d) if d == "rtl" => true,
        Some(d) if d == "ltr" => false,
        Some(d) if d == "auto" => dir_auto_value_strong(node).map_or_else(|| dir_auto_rtl(node, inherited), |s| s.unwrap_or(false)), _ => inherited, // AETHERDIRAUTOINPUTVALUE (SR1199): a text control's value, empty -> ltr
    }
}

/// UA default italic per element, shared by the measurer and the painter. AETHERCSSCONTROLUAFONT (SR1009): a form control is upright (font: -webkit-small-control).
pub fn default_italic(tag: &str, inherited: bool) -> bool {
    !matches!(tag, "input" | "select" | "textarea" | "button") && (inherited || matches!(tag, "i" | "em" | "cite" | "var" | "dfn" | "address"))
}

/// The used font size of an element with no author `font-size`: the UA
/// size for its tag, and the generic-monospace rule — an element whose
/// family switches to `monospace` from a proportional parent drops from
/// the 16px default to 13px (Chromium's default fixed font size), so
/// `<pre>`/`<code>` text is 13/16 of its surroundings.
pub fn ua_font_size(tag: &str, inherited: f32, inherited_family: u16, own_family: u16) -> f32 {
    let s = default_font_size(tag, inherited);
    let control = matches!(tag, "input" | "select" | "textarea" | "button");
    if own_family == 2 && inherited_family != 2 && !control { s * 13.0 / 16.0 } else { s }
}

/// UA default font sizes per element (shared with the renderer).
pub fn default_font_size(tag: &str, inherited: f32) -> f32 {
    match tag {
        // html.css: h1 2em, h2 1.5em, h3 1.17em, h4 1em, h5 .83em, h6 .67em
        // of the PARENT's size; `small` is `smaller` (/1.2).
        "h1" => inherited * 2.0,
        "h2" => inherited * 1.5,
        "h3" => inherited * 1.17,
        "h4" => inherited,
        "h5" => inherited * 0.83,
        "h6" => inherited * 0.67,
        "small" => inherited / 1.2,
        "big" => inherited * 1.2, // AETHERUAINSUNDERLINE (SR1203): html.css `big { font-size: larger }`
        "input" | "select" | "textarea" | "button" => CONTROL_FONT_PX,
        // vertical-align: super/sub with font-size: smaller (html.css).
        "sup" | "sub" => inherited / 1.2,
        _ => inherited,
    }
}

/// Walks the INHERITED text-align down the box tree and turns it into the
/// flex alignment of each box's own formatting context: a row (an inline
/// formatting context) aligns along its main axis, a column aligns its
/// children on the cross axis. Only boxes with no explicit alignment of
/// their own are touched, so a real `justify-content`/`text-align` rule
/// anywhere down the tree still wins.
fn propagate_text_align<H: Host>(tree: &mut LayoutTree<H>) {
    fn walk<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, inherited: Option<u8>) {
        let effective = tree.paint_map.get(&id).and_then(|p| p.text_align).or(inherited); logical_dir_resolve(tree, id); rtl_start_blocks(tree, id, effective); float_logical_align(tree, id); flex_dir_rtl(tree, id); // AETHERFLEXORDERRTL (SR1293): taffy's own direction on a real flex / grid container
        if let Some(align) = effective.filter(|&a| a != 0 && a != 4 && a != 7 && a != 8) {
            if let Ok(st) = tree.taffy.style(id) {
                let mut st = st.clone();
                let row = matches!(st.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
                let mut changed = false;
                if row && st.justify_content == taffy::style::JustifyContent::NORMAL {
                    st.justify_content = if matches!(align, 1 | 5) {
                        taffy::style::JustifyContent::CENTER
                    } else {
                        taffy::style::JustifyContent::END
                    };
                    changed = true; tree.rule_items.insert(id, (None, Some(st.justify_content)));
                } else if !row && st.align_items == taffy::style::AlignItems::NORMAL {
                    st.align_items = if matches!(align, 1 | 5) {
                        taffy::style::AlignItems::CENTER
                    } else {
                        taffy::style::AlignItems::END
                    };
                    changed = true; tree.rule_items.insert(id, (Some(st.align_items), None));
                }
                let block = crate::collapse::is_block_container_pub(tree, id, &st) || cell_block_container(tree, id, &st);
                if changed {
                    let _ = tree.taffy.set_style(id, st);
                }
                if block {
                    place_narrow_blocks(tree, id, align);
                }
            }
        }
        let kids = tree.taffy.children(id).unwrap_or_default();
        for k in kids {
            walk(tree, k, effective);
        }
    }
    rule_align_undo(tree); rule_items_undo(tree); let root = tree.root_node;
    walk(tree, root, None);
}

/// AETHERCENTERLAYOUT (SR421): the ONE horizontal placement of a block container's in-flow block children that do
/// not stretch (a table, a definite width): `align` -webkit-center (5) centres them and -webkit-right (6) ends them
/// (HTML rendering §15.3.3, Blink's `-webkit-center`); plain center / right / end align inline content only (CSS 2.2
/// §16.2), so such a child sits at the start instead of following the column's centred `align_items`. Only a child
/// with no `align_self` of its own is written (floats, author alignment and table.rs's guard keep theirs), so a second
/// run changes nothing; stretching children (`width: auto` or the 100% placeholder blockwidth takes) are left alone.
fn place_narrow_blocks<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, align: u8) {
    let to = match align {
        5 => taffy::style::AlignSelf::CENTER,
        6 => taffy::style::AlignSelf::END,
        _ => if is_rtl(tree, id) { taffy::style::AlignSelf::END } else { taffy::style::AlignSelf::START },
    };
    for k in tree.taffy.children(id).unwrap_or_default() {
        let Ok(kst) = tree.taffy.style(k).cloned() else { continue };
        if kst.align_self.is_some() || !crate::collapse::in_flow_block_pub(tree, k, &kst) {
            continue;
        }
        let Some(tag) = tree.node_map.get(&k).and_then(|n| n.tag()) else { continue };
        let table = tag == "table";
        if (!table && is_table_part(&tag)) || (!table && ((kst.size.width.is_auto() && !(author_maxwidth(tree, k, &kst) && to != taffy::style::AlignSelf::START)) || (kst.size.width == Dimension::percent(1.0) && !crate::blockwidth::centred_maxwidth(&kst, Some(to))))) {
            if !table && kst.size.width.is_auto() && !is_table_part(&tag) && tree.paint_map.get(&k).and_then(|p| p.float).unwrap_or(0) == 0 && !centres_as_block(tree, k) { let mut n = kst; n.align_self = Some(taffy::style::AlignSelf::STRETCH); tree.rule_align.insert(k, taffy::style::AlignSelf::STRETCH); let _ = tree.taffy.set_style(k, n); } continue; // AETHERCENTERAUTOWIDTH (SR1159)
        }
        let mut n = kst;
        n.align_self = Some(to); tree.rule_align.insert(k, to);
        let _ = tree.taffy.set_style(k, n);
    }
}

/// AETHERCENTERCELL (SR436): a table cell (td / th) whose children the builder laid out as a column is a block
/// container for `place_narrow_blocks` (CSS 2.2 §17.4: a table-cell is a block container; HTML rendering §15.3.3
/// `align=center` is -webkit-center, so a nested table or a definite-width block centres in the cell, and plain
/// text-align leaves it at the start). `collapse::is_block_container` keeps refusing table parts: it is margin
/// collapsing's predicate too, and margins do not collapse through a cell. An author flex / grid cell and an
/// all-inline cell (a row, the inline formatting context) are not. AETHERCENTERCAPTION (SR446): a caption laid out as
/// a column is one too (CSS 2.2 §17.4: a table-caption is a block container; HTML rendering §15.3.3 lists caption
/// among the align= elements), so its narrow blocks follow the same -webkit-center / plain-center rule.
fn cell_block_container<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &Style) -> bool {
    st.display == Display::Flex
        && st.flex_direction == FlexDirection::Column
        && tree.paint_map.get(&id).and_then(|p| p.flex_container) != Some(true)
        && tree.node_map.get(&id).and_then(|n| n.tag()).is_some_and(|t| matches!(t.as_str(), "td" | "th" | "caption"))
}

/// Block-level by the cascade (the author's outer display), else by tag; anonymous boxes are block boxes.
pub fn is_block_level<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    let Some(n) = tree.node_map.get(&id) else { return true };
    let Some(tag) = n.tag() else { return false };
    match tree.paint_map.get(&id).and_then(|p| p.display_kind) {
        Some(k) => k == 1,
        None => !is_inline_node(n) || matches!(tag.as_str(), "td" | "th"),
    }
}

/// The previous (`next` = false) or next sibling box of `id` in the box tree.
fn neighbour_box<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, next: bool) -> Option<taffy::NodeId> {
    let parent = tree.taffy.parent(id)?;
    let kids = tree.taffy.children(parent).ok()?;
    let i = kids.iter().position(|&k| k == id)?;
    if next { kids.get(i + 1).copied() } else { i.checked_sub(1).and_then(|j| kids.get(j).copied()) }
}

/// css-text-3 §4.1.1 phase I across element boundaries: within one inline
/// formatting context, a collapsible space at the start of a run is
/// removed when the content before it already ended in a space (or at the
/// start of the line), and the last run's trailing space hangs (removed).
/// The surviving spaces become the runs' `ws_lead`/`ws_trail` flags, which
/// the line breaker turns into real advances.
fn collapse_inline_whitespace<H: Host>(tree: &mut LayoutTree<H>) {
    struct Ifc {
        prev_space: bool,
        last_text: Option<taffy::NodeId>,
    }
    fn end_ifc<H: Host>(tree: &mut LayoutTree<H>, ifc: &mut Ifc) {
        if let Some(t) = ifc.last_text.take() {
            tree.paint_map.entry(t).or_default().ws_trail = Some(false);
        }
        ifc.prev_space = true;
    }
    fn walk<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, ws: u8, ifc: &mut Ifc) {
        let dom = tree.node_map.get(&id).cloned();
        let mut ws = ws;
        let mut block = dom.is_none(); // anonymous boxes wrap block-level runs
        if let Some(n) = &dom {
            if let Some(tag) = n.tag() {
                ws = tree.paint_map.get(&id).and_then(|p| p.white_space).unwrap_or_else(|| crate::css::white_space_halves(tree.paint_map.get(&id), crate::paint::or_tag(tree.paint_map.get(&id), crate::paint::INHERIT_WHITE_SPACE, ws, |w| default_white_space(&tag, w))));
                block = is_block_level(tree, id);
                if !block && (tag == "br" || inline::is_atomic(tree, id)) {
                    // Atomic inline: content that is not a space.
                    ifc.prev_space = tag == "br";
                    ifc.last_text = None;
                    return;
                }
            } else if n.is_text() {
                let raw = n.text();
                let entry = tree.paint_map.entry(id).or_default();
                if !matches!(ws, 0 | 1 | 4) {
                    entry.ws_lead = Some(false);
                    entry.ws_trail = Some(false);
                    ifc.prev_space = raw.ends_with(' ');
                    ifc.last_text = None;
                    return;
                }
                let starts = raw.starts_with(|c: char| c.is_ascii_whitespace());
                let ends = raw.ends_with(|c: char| c.is_ascii_whitespace());
                if raw.trim().is_empty() {
                    // Next to a block-level box (author `display: block` on
                    // a tag Aether builds as inline) the space is not in any
                    // line at all.
                    let beside_block = [neighbour_box(tree, id, false), neighbour_box(tree, id, true)]
                        .into_iter()
                        .any(|n| n.is_some_and(|n| is_block_level(tree, n)));
                    let entry = tree.paint_map.entry(id).or_default();
                    let lead = !ifc.prev_space && !beside_block;
                    entry.ws_lead = Some(lead);
                    entry.ws_trail = Some(false);
                    if lead {
                        ifc.prev_space = true;
                        ifc.last_text = Some(id);
                    }
                    // A hanging space at the end of the line: handled by
                    // end_ifc clearing `trail`; a lone lead is cleared below.
                    return;
                }
                entry.ws_lead = Some(starts && !ifc.prev_space);
                entry.ws_trail = Some(ends);
                ifc.prev_space = ends;
                ifc.last_text = Some(id);
                return;
            }
        }
        if block {
            end_ifc(tree, ifc);
            let mut inner = Ifc { prev_space: true, last_text: None };
            for k in tree.taffy.children(id).unwrap_or_default() {
                walk(tree, k, ws, &mut inner);
            }
            end_ifc(tree, &mut inner);
            ifc.prev_space = true;
            ifc.last_text = None;
        } else {
            for k in tree.taffy.children(id).unwrap_or_default() {
                walk(tree, k, ws, ifc);
            }
        }
    }
    let root = tree.root_node;
    let mut ifc = Ifc { prev_space: true, last_text: None };
    walk(tree, root, 0, &mut ifc);
}

/// Inline-level or block-level by the cascade (css-display-3 §2): the
/// author's outer display when given, else the tag default.
pub(crate) fn is_inline_level<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    let Some(n) = tree.node_map.get(&id) else { return false }; // anonymous block
    if n.is_text() {
        return true;
    }
    match tree.paint_map.get(&id).and_then(|p| p.display_kind) {
        Some(k) => k != 1,
        None => is_inline_node(n),
    }
}

/// The box tree is built from TAG defaults before the cascade runs; an
/// author `display` that changes a box's outer type (a `label` made
/// `display: block`, an `li` made `inline-block`) changes its parent's
/// formatting context (CSS 2.2 §9.2.1.1). This pass re-derives each
/// affected container: all-inline children flow as a wrapping line row;
/// mixed children make a block column whose inline runs are wrapped in
/// anonymous block boxes. Only containers holding a child whose cascaded
/// type contradicts its tag are touched; anonymous boxes count as block,
/// so a second pass finds nothing to do.
/// AETHERCELLBLOCKIFY (SR447): a td / th is a block container (CSS 2.2 §17.4, the builder's `table_container`), so
/// it is re-derived too; only the table-structure parts keep the skip (their children are laid out by table rules).
fn fix_display_contexts<H: Host>(tree: &mut LayoutTree<H>) {
    let ids: Vec<taffy::NodeId> = tree.node_map.keys().copied().collect();
    for id in ids {
        let Some(n) = tree.node_map.get(&id) else { continue };
        let Some(tag) = n.tag() else { continue };
        if is_table_part(&tag) && !matches!(tag.as_str(), "td" | "th") {
            continue;
        }
        if tree.paint_map.get(&id).and_then(|p| p.flex_container) == Some(true) {
            continue;
        }
        let mut kids = tree.taffy.children(id).unwrap_or_default();
        if kids.is_empty() {
            continue;
        }
        // An anonymous line box the builder made around an inline run that
        // now holds a block-level child is dissolved into this container.
        let block_in = |tree: &LayoutTree<H>, k: taffy::NodeId| {
            tree.node_map.get(&k).is_some_and(|kn| {
                kn.is_element() && tree.paint_map.get(&k).and_then(|p| p.display_kind) == Some(1) && is_inline_node(kn)
            })
        };
        if kids.iter().any(|&k| !tree.node_map.contains_key(&k) && tree.taffy.children(k).unwrap_or_default().iter().any(|&g| block_in(tree, g))) {
            let mut flat = Vec::new();
            for &k in &kids {
                let grand = tree.taffy.children(k).unwrap_or_default();
                if !tree.node_map.contains_key(&k) && grand.iter().any(|&g| block_in(tree, g)) {
                    let _ = tree.taffy.set_children(k, &[]);
                    flat.extend(grand);
                } else {
                    flat.push(k);
                }
            }
            let _ = tree.taffy.set_children(id, &flat);
            kids = flat;
        }
        let contradicts = kids.iter().any(|&k| {
            tree.node_map.get(&k).is_some_and(|kn| {
                kn.is_element() && tree.paint_map.get(&k).and_then(|p| p.display_kind).is_some_and(|d| (d != 1) != is_inline_node(kn))
            })
        });
        if !contradicts {
            continue;
        }
        // The children's own boxes follow their new outer type.
        for &k in &kids {
            let Some(kn) = tree.node_map.get(&k) else { continue };
            if !kn.is_element() {
                continue;
            }
            let Some(d) = tree.paint_map.get(&k).and_then(|p| p.display_kind) else { continue };
            let Ok(st) = tree.taffy.style(k) else { continue };
            let mut st = st.clone();
            if d == 1 && is_inline_node(kn) && st.size.width == Dimension::auto() {
                st.size.width = Dimension::percent(1.0);
                st.flex_shrink = 1.0;
            } else if d != 1 && !is_inline_node(kn) && st.size.width == Dimension::percent(1.0) {
                st.size.width = Dimension::auto();
                st.flex_shrink = 0.0;
            }
            let _ = tree.taffy.set_style(k, st);
        }
        let inline: Vec<bool> = kids.iter().map(|&k| is_inline_level(tree, k)).collect();
        let Ok(st) = tree.taffy.style(id) else { continue };
        let mut st = st.clone();
        if inline.iter().all(|&i| i) {
            st.flex_direction = FlexDirection::Row;
            st.flex_wrap = taffy::style::FlexWrap::Wrap;
            if st.align_items == taffy::style::AlignItems::NORMAL {
                st.align_items = taffy::style::AlignItems::BASELINE;
            }
            let _ = tree.taffy.set_style(id, st);
            continue;
        }
        st.flex_direction = FlexDirection::Column;
        st.flex_wrap = taffy::style::FlexWrap::NoWrap;
        if st.align_items == taffy::style::AlignItems::BASELINE {
            st.align_items = taffy::style::AlignItems::NORMAL;
        }
        let _ = tree.taffy.set_style(id, st);
        // Wrap each run of inline children (two or more, or any text) in
        // an anonymous block box.
        let mut out: Vec<taffy::NodeId> = Vec::new();
        let mut run: Vec<taffy::NodeId> = Vec::new();
        let flush = |run: &mut Vec<taffy::NodeId>, out: &mut Vec<taffy::NodeId>, tree: &mut LayoutTree<H>| {
            // Spaces at the edges of a run sit next to block boxes: they
            // are in no line (§4.1.1) and must not make one.
            let ws_only = |tree: &LayoutTree<H>, k: &taffy::NodeId| {
                tree.node_map.get(k).is_some_and(|n| n.is_text() && n.text().trim().is_empty())
            };
            while run.first().is_some_and(|k| ws_only(tree, k)) {
                let k = run.remove(0);
                let _ = tree.taffy.remove_child(id, k);
            }
            while run.last().is_some_and(|k| ws_only(tree, k)) {
                let k = run.pop().unwrap();
                let _ = tree.taffy.remove_child(id, k);
            }
            let has_text = run.iter().any(|k| tree.node_map.get(k).is_some_and(|n| n.is_text()));
            if run.len() < 2 && !has_text {
                out.append(run);
                return;
            }
            let anon = Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                flex_wrap: taffy::style::FlexWrap::Wrap,
                align_items: taffy::style::AlignItems::BASELINE,
                size: Size { width: Dimension::percent(1.0), height: Dimension::auto() },
                box_sizing: taffy::style::BoxSizing::ContentBox,
                ..base_style()
            };
            // Detach first: a taffy node has one parent.
            for k in run.iter() {
                let _ = tree.taffy.remove_child(id, *k);
            }
            if let Ok(a) = tree.taffy.new_with_children(anon, run) {
                tree.paint_map.insert(a, PaintStyle::default());
                out.push(a);
            } else {
                out.append(run);
            }
            run.clear();
        };
        for (i, &k) in kids.iter().enumerate() {
            if inline[i] {
                run.push(k);
            } else {
                flush(&mut run, &mut out, tree);
                out.push(k);
            }
        }
        flush(&mut run, &mut out, tree);
        let _ = tree.taffy.set_children(id, &out);
    }
}

/// AETHERDEEP (SR10595): the box builder bounds the ELEMENTS on a path ([`crate::Host::MAX_BOX_DEPTH`]); an anonymous box
/// between every two would double the boxes. Any that puts a box deeper than that many and two (the document's box and a
/// text's) is dissolved into its parent, the deepest first: the inline boxes it held stand on lines of their own.
fn drop_deep_anonymous<H: Host>(tree: &mut LayoutTree<H>) {
    let limit = H::MAX_BOX_DEPTH.max(1) + 2;
    let mut order: Vec<(taffy::NodeId, Option<usize>, usize)> = vec![(tree.root_node, None, 1)];
    let (mut at, mut deepest) = (0, 1);
    while let Some(&(id, _, depth)) = order.get(at) {
        deepest = deepest.max(depth);
        order.extend(tree.taffy.children(id).unwrap_or_default().into_iter().map(|k| (k, Some(at), depth + 1)));
        at += 1;
    }
    if deepest <= limit {
        return;
    }
    let anonymous = |tree: &LayoutTree<H>, id: taffy::NodeId| !tree.node_map.contains_key(&id);
    // How deep the elements' own boxes go below each.
    let mut below = vec![0usize; order.len()];
    for i in (0..order.len()).rev() {
        if let (id, Some(up), _) = order[i] {
            below[up] = below[up].max(below[i] + !anonymous(tree, id) as usize);
        }
    }
    let below: NodeMap<usize> = order.iter().zip(below).map(|(&(id, ..), b)| (id, b)).collect();
    let mut todo = vec![(tree.root_node, 1usize)];
    while let Some((id, depth)) = todo.pop() {
        let mut kids: Vec<taffy::NodeId> = tree.taffy.children(id).unwrap_or_default();
        kids.reverse();
        let (mut out, mut dissolved) = (Vec::new(), false);
        while let Some(k) = kids.pop() {
            if anonymous(tree, k) && depth + 1 + below.get(&k).copied().unwrap_or(0) > limit {
                let grand = tree.taffy.children(k).unwrap_or_default();
                let _ = tree.taffy.set_children(k, &[]);
                kids.extend(grand.into_iter().rev());
                dissolved = true;
            } else {
                out.push(k);
            }
        }
        if dissolved {
            let _ = tree.taffy.set_children(id, &out);
        }
        todo.extend(out.into_iter().map(|k| (k, depth + 1)));
    }
}

/// UA margins are `em` of the element's own font size: the builder set
/// them against 16px; once font sizes are resolved, a margin side still
/// holding the built value (no author rule replaced it) is rescaled.
fn rescale_ua_margins<H: Host>(tree: &mut LayoutTree<H>, sizes: &NodeMap<f32>) {
    for (&id, &fs) in sizes {
        if fs < 0.0 {
            // sup/sub: Blink's shift (parent/3 + 1 up, parent/5 + 1 down)
            // as margin on the shifted side, so the line box contains it.
            let parent = -fs;
            let sup = tree.node_map.get(&id).and_then(|n| n.tag().map(|t| t == "sup")).unwrap_or(false);
            if let Ok(st) = tree.taffy.style(id) {
                let mut st = st.clone();
                if sup {
                    st.margin.top = LengthPercentageAuto::length(parent / 3.0 + 1.0);
                } else {
                    st.margin.bottom = LengthPercentageAuto::length(parent / 5.0 + 1.0);
                }
                let _ = tree.taffy.set_style(id, st);
            }
            continue;
        }
        let Some((k, built)) = tree.paint_map.get(&id).and_then(|p| p.ua_vmargin) else { continue };
        let want = k * fs;
        let Ok(st) = tree.taffy.style(id) else { continue };
        let b = LengthPercentageAuto::length(built);
        if (st.margin.top != b && st.margin.bottom != b) || (want - built).abs() < 0.001 {
            continue;
        }
        let mut st = st.clone();
        if st.margin.top == b {
            st.margin.top = LengthPercentageAuto::length(want);
        }
        if st.margin.bottom == b {
            st.margin.bottom = LengthPercentageAuto::length(want);
        }
        let _ = tree.taffy.set_style(id, st);
        if let Some(p) = tree.paint_map.get_mut(&id) {
            p.ua_vmargin = Some((k, want));
        }
    }
}

/// The min-content width of a box's border box (css-sizing-3 §5.1): the
/// widest unbreakable piece of its content — a text run broken at every
/// opportunity, an atomic box's width — plus its own padding and border.
fn min_content_width<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, id: taffy::NodeId, text: &NodeMap<TextRun>, fonts: &F) -> f32 {
    if let Some(run) = text.get(&id) {
        return if is_img_alt(tree, id) { img_alt_measure(run, 0.0, fonts).0 } else { measure_text_run(&TextRun { mode: crate::TextMode { overflow_wrap: if run.mode.overflow_wrap == 1 { 0 } else { run.mode.overflow_wrap }, ..run.mode }, ..run.clone() }, 0.0, fonts).0 }; // AETHERLINEBREAKFACTS (SR1281): break-word (1) adds no min-content opportunity, anywhere (2) does (css-text-3 §5.5)
    }
    let Ok(l) = tree.taffy.layout(id) else { return 0.0 };
    let edges = l.padding.left + l.padding.right + l.border.left + l.border.right;
    let kids = tree.taffy.children(id).unwrap_or_default();
    if kids.is_empty() {
        // A leaf: replaced/control boxes keep their width; empty boxes are 0
        // unless the author sized them.
        return if (tree.paint_map.get(&id).and_then(|p| p.has_width) == Some(true) && !tree.node_map.get(&id).and_then(|n| n.tag()).is_some_and(|t| matches!(t.as_str(), "td" | "th")))
            || tree
                .node_map
                .get(&id)
                .and_then(|n| n.tag().map(|t| matches!(t.as_str(), "img" | "input" | "select" | "button" | "textarea" | "video" | "svg" | "canvas" | "iframe")))
                .unwrap_or(false)
        {
            l.size.width
        } else {
            edges
        };
    }
    let inner = kids
        .iter()
        .map(|&k| {
            let m = tree.taffy.layout(k).map(|l| l.margin.left.max(0.0) + l.margin.right.max(0.0)).unwrap_or(0.0);
            min_content_width(tree, k, text, fonts) + m
        })
        .fold(0.0f32, f32::max);
    if tree.paint_map.get(&id).and_then(|p| p.has_width) == Some(true) && !tree.node_map.get(&id).and_then(|n| n.tag()).is_some_and(|t| matches!(t.as_str(), "td" | "th")) { // AETHERTABLECELLFACTS (SR1294): a cell's own width is a column constraint, not min-content
        return l.size.width.max(inner + edges);
    }
    inner + edges
}

/// The computed font-size of an element (css-fonts-4 §2.5): an em/% value
/// of the parent's size, rem of the root's, an absolute value as given, else
/// the UA default for the tag.
fn computed_font_size<H: Host>(paint: Option<&PaintStyle<H>>, tag: &str, parent: f32, parent_family: u16, own_family: u16, parent_absolute: bool, root_fs: f32) -> f32 {
    match paint.and_then(|p| p.font_size_rel) {
        Some((0, f)) => parent * f,
        Some((1, f)) => root_fs * f,
        _ if paint.is_some_and(|p| p.inherits(crate::paint::INHERIT_FONT_SIZE)) => parent, _ => paint.and_then(|p| p.font_size).unwrap_or_else(|| {
            if parent_absolute {
                default_font_size(tag, parent)
            } else {
                ua_font_size(tag, parent, parent_family, own_family)
            }
        }),
    }
}

/// The root element's computed font-size (16px unless the author sizes
/// `html`; a rem there is of the initial 16px).
pub(crate) fn root_font_size<H: Host>(tree: &LayoutTree<H>) -> f32 {
    let html = tree.node_map.iter().find_map(|(id, n)| n.tag().filter(|t| t == "html").map(|_| *id));
    let Some(p) = html.and_then(|h| tree.paint_map.get(&h)) else { return 16.0 };
    match p.font_size_rel {
        Some((0 | 1, f)) => 16.0 * f,
        _ => p.font_size.unwrap_or(16.0),
    }
}

/// Re-applies the length declarations of every element that has a
/// font-relative one, with the element's own font as the basis. Returns
/// whether anything was re-applied.
fn reresolve_font_relative<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, elems: &NodeMap<TextRun>, root_fs: f32, fonts: &F) -> bool {
    let todo: Vec<(taffy::NodeId, Vec<(String, String)>)> = tree
        .paint_map
        .iter()
        .filter_map(|(id, p)| {
            let list = p.font_rel.as_ref()?;
            list.iter()
                .any(|(prop, v)| css::is_font_relative(v) || (prop == "line-height" && v.trim_end().ends_with('%')))
                .then(|| (*id, list.clone()))
        })
        .collect();
    if todo.is_empty() {
        return false;
    }
    let viewport = ParseCx::new(tree.viewport.0, tree.viewport.1).viewport;
    for (id, decls) in todo {
        let Some(run) = elems.get(&id) else { continue };
        let cx = ParseCx { viewport, font: font_units(fonts, run.sel(), run.font_size, root_fs), container: (None, None), lh: line_units(tree, elems, fonts, run) }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the lh / rlh basis
        refold(tree, id, css::reapply_declarations(&decls, &cx)); // SR1130 / SR1136: the one refold tail, seeded with the paint fields fold_into reads
    }
    true
}

/// Folds the cascaded style of each box onto it (the layout fold and the paint merge), sizes real flex
/// containers' auto-width items by content, and keeps an absolutely positioned box with no inset in flow (its
/// static position). The host's `apply_stylesheets` and [`layout`] both end here.
pub fn apply_specs<H: Host>(tree: &mut LayoutTree<H>, specs: &[(taffy::NodeId, Rc<SpecifiedStyle<H>>)]) {
    crate::flat::undo(tree);
    // AETHERPAINTPERF2 (SR132): on a kept tree, the boxes this fold rewrites and the items `size_flex_items_by_content`
    // reads start from their specified style, as they always did (the block-width placeholders put back).
    if !tree.bw_pending.is_empty() {
        let mut at: BTreeSet<u64> = BTreeSet::new();
        for (id, _) in specs {
            at.insert(u64::from(*id));
            for k in tree.taffy.children(*id).unwrap_or_default() {
                at.insert(u64::from(k));
            }
        }
        undo_blockwidth(tree, Some(&at));
    }
    let mut abs_nodes: BTreeSet<u64> = BTreeSet::new();
    let mut inset_nodes: BTreeSet<u64> = BTreeSet::new();
    for (node_id, spec) in specs {
        let node_id = *node_id;
        if let Ok(node_style_ref) = tree.taffy.style(node_id) {
            let mut node_style = node_style_ref.clone();
            spec.fold_into(&mut node_style); if spec.align_self.is_some() { tree.rule_align.remove(&node_id); } rule_items_drop(tree, node_id, spec, &node_style);
            let _ = tree.taffy.set_style(node_id, node_style);
        }
        match spec.position {
            Some(Position::Absolute) => {
                abs_nodes.insert(u64::from(node_id));
            }
            Some(Position::Relative) => {
                abs_nodes.remove(&u64::from(node_id));
            }
            _ => {}
        }
        if spec.inset_top.is_some() || spec.inset_left.is_some() || spec.inset_right.is_some() || spec.inset_bottom.is_some() {
            inset_nodes.insert(u64::from(node_id));
        }
        let entry = tree.paint_map.entry(node_id).or_default();
        css::merge_paint(entry, &spec.paint);
    }
    system_color_pass(tree); inherit_box_pass(tree, specs, &mut abs_nodes); size_flex_items_by_content(tree, specs); root_pct_height(tree); flex_order_children(tree, specs); // AETHERFLEXORDERRTL (SR1293)
    // AETHERCAPTIONSIDECSS (SR462): a caption whose cascaded, inherited caption-side is bottom goes after the rows.
    caption_side_order(tree);
    // Static-position fallback: `position:absolute` with no inset specified
    // keeps its in-flow (static) position in real CSS. Taffy would pin such
    // a box to the parent origin, smearing it over siblings (the wikipedia
    // header overlap), so leave it in flow instead.
    for raw in abs_nodes.difference(&inset_nodes) {
        let node_id = taffy::NodeId::from(*raw);
        if let Ok(style_ref) = tree.taffy.style(node_id) {
            let mut s = style_ref.clone();
            s.position = Position::Relative;
            let _ = tree.taffy.set_style(node_id, s);
        }
    }
}

/// A flex item's `width: auto` is its content size, not its container's.
/// Aether gives every block the block-flow default `width: 100%`; inside a
/// real flex container that default would make each item claim the whole
/// line (one item per row under wrap). Items whose author CSS sets no
/// width fall back to `auto` here, after the cascade has settled.
fn size_flex_items_by_content<H: Host>(tree: &mut LayoutTree<H>, specs: &[(taffy::NodeId, Rc<SpecifiedStyle<H>>)]) {
    let by_box: NodeMap<&SpecifiedStyle<H>> = specs.iter().map(|(k, v)| (*k, &**v)).collect();
    for (node_id, spec) in specs {
        if spec.flex_container != Some(true) {
            continue;
        }
        let row = tree
            .taffy
            .style(*node_id)
            .is_ok_and(|s| matches!(s.flex_direction, FlexDirection::Row | FlexDirection::RowReverse));
        let kids = tree.taffy.children(*node_id).unwrap_or_default(); grid_replaced_items(tree, *node_id, &kids); // AETHERLAYOUTGRID (SR1264)
        for kid in kids {
            let author_width = by_box.get(&kid).is_some_and(|s| s.width.is_some());
            let Ok(st) = tree.taffy.style(kid) else { continue };
            if author_width || st.size.width != Dimension::percent(1.0) {
                continue;
            }
            let mut st = st.clone();
            // Row: main-axis size from content/basis. Column: stretch
            // (the default align-items) already fills the cross axis.
            if row {
                st.size.width = Dimension::auto();
                let _ = tree.taffy.set_style(kid, st);
            }
        }
    }
}

/// Recomputes layout with real text measurement: resolves each text run's
/// inherited font size, then lets taffy size text leaves by wrapped extent.
/// Called after building the tree and after every cascade application.
///
/// AETHERPAINTPERF2 (SR132): this is the IN-PLACE remeasure (a fresh tree, an animation frame that moved a layout
/// property, `apply_css`): it lays out every box, leaves every style as the passes found it, and counts every
/// laid-out box in [`LayoutTree::relaid`]. A relayout that keeps the previous tree goes through [`retarget`] and
/// [`remeasure_kept`] instead.
pub fn remeasure<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, fonts: &F) {
    // A kept tree carries the block-width placeholders its last remeasure left applied: put them back first, so
    // this pass starts where the in-place passes always started (every specified style restored).
    undo_blockwidth(tree, None);
    tree.relaid = 0;
    let prep = prepass(tree, fonts);
    // Taffy caches leaf measurements; a cascade pass can change resolved
    // font sizes without touching the leaf's style, so stale cached sizes
    // survive set_style dirtying. Invalidate every measured leaf.
    for node_id in prep.text_info.keys().chain(prep.img_info.keys()).chain(prep.media_info.keys()) {
        let _ = tree.taffy.mark_dirty(*node_id);
    }

    tree.measured = measured_of(&prep);
    let _ = passes(tree, prep, fonts, true);
}

/// The text properties one box hands down: its parent's (`inherited`; `text` unused), its own and its tag's over them. Pass 1
/// of [`prepass`] and [`crate::flat::carry`] take the same step.
pub(crate) fn inherit_run<H: Host>(paint: Option<&PaintStyle<H>>, node: Option<&H::Node>, inherited: &TextRun, root_fs: f32) -> TextRun {
    let mut size = inherited.clone(); if let Some(l) = paint.and_then(|p| p.text_align_last) { size.text_align_last = (l != 255).then_some(l); } if let Some(j) = paint.and_then(|p| p.text_justify) { size.text_justify = j; } // AETHERTEXTJUSTIFY (SR1156): text-justify inherits the same way; AETHERTEXTALIGNLAST (SR1062): 255 auto -> None
    if let Some(ta) = paint.and_then(|p| p.text_align) {
        // AETHERCENTERLAYOUT (SR421): the inline formatter sees -webkit-center / -webkit-right as center / right.
        size.text_align = match ta { 5 => 1, 6 => 2, 7 => 4, a => a };
    }
    if let Some(dom_node) = node {
        if let Some(tag) = dom_node.tag() {
            let tag = tag.as_str();
            let own_family = paint.and_then(|p| p.family).unwrap_or_else(|| crate::paint::or_tag(paint, crate::paint::INHERIT_FAMILY, inherited.family, |f| default_family::<H>(tag, f)));
            size.font_size = computed_font_size(paint, tag, inherited.font_size, inherited.family, own_family, inherited.fs_absolute, root_fs);
            match paint.and_then(|p| p.font_size_rel) {
                Some((0, _)) => {}
                Some(_) => size.fs_absolute = true,
                None if paint.and_then(|p| p.font_size).is_some() => size.fs_absolute = true,
                None => {}
            }
            if let Some(lh) = paint.and_then(|p| p.line_height) {
                size.line_height = lh;
            }
            if let Some(nw) = paint.and_then(|p| p.nowrap) {
                size.nowrap = nw;
            }
            size.mode.white_space = paint
                .and_then(|p| p.white_space)
                .unwrap_or_else(|| crate::css::white_space_halves(paint, crate::paint::or_tag(paint, crate::paint::INHERIT_WHITE_SPACE, inherited.mode.white_space, |w| default_white_space(tag, w))));
            if let Some(v) = paint.and_then(|p| p.word_break) {
                size.mode.word_break = v;
            }
            if let Some(v) = paint.and_then(|p| p.overflow_wrap) {
                size.mode.overflow_wrap = v;
            } if let Some(p) = paint { if let Some(v) = p.hyphens { size.mode.hyphens = v; } if let Some(v) = p.tab_size { size.mode.tab_size = Some(v); } if let Some(v) = p.line_break { size.mode.line_break = v; } } // AETHERLINEBREAKFACTS (SR1281): hyphens / tab-size / line-break ride the mode, inherited with `size`
            if let Some(v) = paint.and_then(|p| p.letter_spacing) {
                size.mode.letter_spacing = v;
            }
            if let Some(v) = paint.and_then(|p| p.word_spacing) {
                size.mode.word_spacing = v;
            }
            size.family = paint.and_then(|p| p.family).unwrap_or_else(|| crate::paint::or_tag(paint, crate::paint::INHERIT_FAMILY, inherited.family, |f| default_family::<H>(tag, f)));
            size.weight = paint
                .and_then(|p| p.weight)
                .map(|w| w.resolve(inherited.weight))
                .unwrap_or_else(|| crate::paint::or_tag(paint, crate::paint::INHERIT_WEIGHT, inherited.weight, |w| default_weight(tag, w)));
            size.italic = paint.and_then(|p| p.italic).unwrap_or_else(|| crate::paint::or_tag(paint, crate::paint::INHERIT_ITALIC, inherited.italic, |i| default_italic(tag, i))); size.caps = paint.map_or(inherited.caps, |p| p.caps(inherited.caps));
            if let Some(st) = paint.and_then(|p| p.stretch) {
                size.stretch = st;
            }
            size.mode.rtl = paint.and_then(|p| p.rtl).unwrap_or_else(|| crate::paint::or_tag(paint, crate::paint::INHERIT_DIRECTION, inherited.mode.rtl, |r| default_rtl(dom_node, r))); size.mode.rtl = plaintext_rtl(dom_node, unicode_bidi_tag(tag, paint.and_then(|p| p.unicode_bidi), dom_node), size.mode.rtl);
            if let Some(tt) = paint.and_then(|p| p.text_transform) {
                size.text_transform = tt;
            }
            if let Some(wm) = paint.and_then(|p| p.writing_mode) {
                size.writing_mode = wm;
            }
        }
    }
    size
}

/// AETHERPAINTPERF2 (SR132): what the passes before the first taffy pass hand the taffy passes: the measure inputs
/// (text runs, replaced and media sizes), the resolved element fonts, the rem basis, and the saved specified
/// values the rewrites replaced for the layout run (vertical writing, block widths, collapsed margins).
struct Prep {
    text_info: NodeMap<TextRun>,
    img_info: NodeMap<(f32, f32)>,
    media_info: NodeMap<(f32, f32, f32)>,
    elem_info: NodeMap<TextRun>,
    root_fs: f32,
    writing_saved: Vec<(taffy::NodeId, Style)>,
    widths: blockwidth::Saved,
    collapsed: collapse::Saved,
    pct_nodes: Vec<(taffy::NodeId, [Option<String>; 3])>,
    has_tables: bool,
}

/// The style rewrites before the first taffy pass (formatting contexts, inherited text properties, font-relative
/// re-resolution, UA margins, vertical writing, replaced sizes, block widths, margin collapsing). Reads and writes
/// styles only — no box is laid out here, so a twin tree ([`retarget`]) can run them for a kept one.
fn prepass<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, fonts: &F) -> Prep {
    crate::flat::carry(tree); // AETHERDEEP (SR10595)
    fix_display_contexts(tree);
    drop_deep_anonymous(tree);
    crate::scroll::prepare(tree);
    tree.col_shift.clear();
    tree.multicol.clear();
    tree.col_sets.clear();
    tree.col_frags.clear();
    tree.fixed_at.clear();
    propagate_text_align(tree);
    collapse_inline_whitespace(tree);
    // Pass 1: resolve font size down the box tree for text leaves, and
    // intrinsic sizes for images.
    let mut text_info: NodeMap<TextRun> = NodeMap::new();
    let mut img_info: NodeMap<(f32, f32)> = NodeMap::new();
    // Replaced media boxes: (width, height) with the intrinsic aspect ratio, so a box sized on
    // one axis by CSS derives the other (CSS 2 §10.3.2 / §10.6.2 for replaced elements).
    let mut media_info: NodeMap<(f32, f32, f32)> = NodeMap::new();
    struct Out<'a> {
        text: &'a mut NodeMap<TextRun>,
        imgs: &'a mut NodeMap<(f32, f32)>,
        media: &'a mut NodeMap<(f32, f32, f32)>,
        sizes: &'a mut NodeMap<f32>,
        elems: &'a mut NodeMap<TextRun>,
    }
    fn resolve<H: Host, F: Fonts + ?Sized>(
        node_id: taffy::NodeId,
        inherited: TextRun, // `text` unused here: the inherited text properties
        tree: &LayoutTree<H>,
        out: &mut Out<'_>,
        root_fs: f32,
        fonts: &F,
    ) {
        let size = inherit_run(tree.paint_map.get(&node_id), tree.node_map.get(&node_id), &inherited, root_fs);
        if let Some(dom_node) = tree.node_map.get(&node_id) {
            if let Some(tag) = dom_node.tag() {
                let tag = tag.as_str();
                let paint = tree.paint_map.get(&node_id);
                if paint.is_some_and(|p| p.ua_vmargin.is_some()) {
                    out.sizes.insert(node_id, size.font_size);
                }
                if matches!(tag, "sup" | "sub") {
                    // vertical-align: super/sub grows the line box by the
                    // shift (the painter raises/lowers the glyphs by it);
                    // the parent's size is keyed negative-free by tag below.
                    out.sizes.insert(node_id, -inherited.font_size);
                }
                let attr_px = |name: &str| dom_node.attr(name).and_then(|v| v.trim().parse::<f32>().ok());
                if let Some((iw, ih)) = H::media_intrinsic(dom_node) {
                    // width/height attributes win, the other axis keeps the intrinsic ratio.
                    let ratio = if ih > 0.0 { iw / ih } else { 2.0 };
                    let (w, h) = match (attr_px("width"), attr_px("height")) {
                        (Some(w), Some(h)) => (w, h),
                        (Some(w), None) => (w, w / ratio),
                        (None, Some(h)) => (h * ratio, h),
                        (None, None) => (iw, ih),
                    };
                    out.media.insert(node_id, (w, h, ratio));
                }
                if let Some(wh) = control_intrinsic::<H, F>(dom_node, fonts, (if paint.is_some_and(|p| p.family.is_some() || p.inherits(crate::paint::INHERIT_FAMILY)) { size.family } else { 0 }, size.font_size)) {
                    out.imgs.insert(node_id, wh);
                }
                if tag == "img" || is_image_input(dom_node) { // AETHERIMAGEINPUTFETCH (SR461): an image input sizes as an img
                    // width/height attributes win; else intrinsic dimensions.
                    let intrinsic = H::img_intrinsic(dom_node);
                    let (w, h) = img_aspect_wh(attr_px("width"), attr_px("height"), intrinsic); // AETHERIMGAUTOWIDTHASPECT (SR1234): one attribute given, the other follows the intrinsic ratio
                    if let Some(run) = img_alt_extent::<H>(tree, node_id, &size) { out.text.insert(node_id, run); } else if let (Some(w), Some(h)) = img_icon_box::<H>(tree, node_id, w, h) { // AETHERIMGALT (SR681): a failed img laid out as its inline alt text
                        out.imgs.insert(node_id, (w, h)); img_aspect_media(out.media, node_id, intrinsic.filter(|&(iw, ih)| iw > 0.0 && ih > 0.0).or(attr_px("width").zip(attr_px("height"))), (w, h)); // AETHERIMGAUTOWIDTHASPECT (SR1234): a loaded img rides the replaced-media road; AETHERIMGATTRHINTHEIGHTAUTO (SR1239): before load the attributes give the ratio
                    }
                }
            } else if dom_node.is_text() {
                // Measured exactly as painted: the raw run (line breaking
                // owns whitespace), transformed, same face, same mode.
                let raw = dom_node.text();
                let text = H::transform_text(&raw, inherited.text_transform);
                let p = tree.paint_map.get(&node_id);
                let mut mode = inherited.mode;
                mode.lead = p.and_then(|p| p.ws_lead).unwrap_or(false);
                mode.trail = p.and_then(|p| p.ws_trail).unwrap_or(false);
                out.text.insert(node_id, TextRun { text, mode, ..inherited.clone() });
            }
        }
        if tree.node_map.get(&node_id).is_none_or(|n| !n.is_text()) {
            out.elems.insert(node_id, size.clone());
        }
        if let Ok(children) = tree.taffy.children(node_id) {
            for child in children {
                resolve(child, size.clone(), tree, out, root_fs, fonts);
            }
        }
    }
    // The initial font: Chromium's default standard font, Times New Roman
    // (Liberation Serif) at 16px — an unstyled page is serif.
    let root = TextRun::initial();
    let mut sizes: NodeMap<f32> = NodeMap::new();
    let mut elem_info: NodeMap<TextRun> = NodeMap::new();
    // The rem basis: the root element's computed font-size.
    let root_fs = root_font_size(tree);
    {
        let mut out = Out { text: &mut text_info, imgs: &mut img_info, media: &mut media_info, sizes: &mut sizes, elems: &mut elem_info };
        resolve(tree.root_node, root.clone(), tree, &mut out, root_fs, fonts);
    }
    // css-values-4 §6.1: lengths in em/ex/ch are of the element's own
    // computed font (font-size: of the parent's), rem of the root's. The
    // cascade parsed them at 16px; each element holding any re-applies its
    // length declarations, in cascade order, against its real font.
    if reresolve_font_relative(tree, &elem_info, root_fs, fonts) {
        text_info.clear();
        img_info.clear();
        media_info.clear();
        sizes.clear();
        elem_info.clear();
        let mut out = Out { text: &mut text_info, imgs: &mut img_info, media: &mut media_info, sizes: &mut sizes, elems: &mut elem_info };
        resolve(tree.root_node, root, tree, &mut out, root_fs, fonts);
    }
    for (id, run) in &elem_info {
        if tree.node_map.get(id).is_some_and(|n| n.is_element()) {
            if let Some(p) = tree.paint_map.get_mut(id) {
                p.used_font_size = Some(run.font_size);
            }
        }
    }
    rescale_ua_margins(tree, &sizes);
    // AETHERSTYLE3 (SR103): vertical writing modes' flow (restored after the passes).
    let writing_saved = crate::writing::apply(tree, &elem_info);
    // A replaced media box with an auto width is its own (attribute / intrinsic) width — not
    // stretched across a column container the way an auto-width block is. Height follows when
    // both axes are auto; with only the width specified the measure keeps the aspect ratio.
    for (&id, &(w, h, ratio)) in &media_info {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            let wa = replaced_auto_width::<H>(tree, id, &st); // AETHERIMGAUTOWIDTHASPECT (SR1234): the block builder's 100% placeholder is an auto width too
            let ha = st.size.height == Dimension::auto();
            if img_pin_style::<H>(tree, id, &mut st, (w, h, ratio)) { let _ = tree.taffy.set_style(id, st); } else if wa { let (pw, ph) = media_flex_pin::<H>(tree, id, &st, ha); // AETHERMEDIAFLEXCROSSSTRETCH (SR1248): a flex-stretched canvas / video / iframe leaves its stretched axis to taffy
                st.size.width = if pw { Dimension::length(w) } else { Dimension::auto() };
                if ph {
                    st.size.height = Dimension::length(h);
                }
                let _ = tree.taffy.set_style(id, st);
            }
        }
    }

    // Block formatting context: adjoining vertical margins collapse for
    // this layout run (CSS 2.2 §8.3.1); specified margins return after.
    let widths = blockwidth::apply(tree);
    let collapsed = collapse::apply(tree);
    let pct_nodes: Vec<(taffy::NodeId, [Option<String>; 3])> = tree
        .paint_map
        .iter()
        .filter_map(|(id, p)| p.pct_math.clone().filter(|m| m.iter().any(Option::is_some)).map(|m| (*id, m)))
        .collect();
    let has_tables = !table::tables(tree).is_empty();
    Prep { text_info, img_info, media_info, elem_info, root_fs, writing_saved, widths, collapsed, pct_nodes, has_tables }
}

/// The taffy passes and what feeds back into them (tables, % widths, container units, multicol, the inline
/// formatting contexts), then the restores. `restore_widths` false leaves the block-width placeholders applied and
/// returns them (a kept tree: see [`remeasure_kept`]); true restores them and returns nothing.
fn passes<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, prep: Prep, fonts: &F, restore_widths: bool) -> blockwidth::Saved {
    let Prep { text_info, img_info, media_info, elem_info, root_fs, writing_saved, widths, collapsed, pct_nodes, has_tables } = prep; let alt_ids = img_alt_ids(tree, &text_info);
    let viewport = Size {
        width: AvailableSpace::Definite(tree.viewport.0),
        height: AvailableSpace::Definite(tree.viewport.1),
    };
    let vw_cap = tree.viewport.0;
    // The basis the % math of the second pass parses at (the cascade's: the viewport, the initial font).
    let pct_cx = ParseCx::new(tree.viewport.0, tree.viewport.1);
    let passes = if pct_nodes.is_empty() && !has_tables { 1 } else { 2 };
    let run_pass = |tree: &mut LayoutTree<H>| {
        // AETHERPAINTPERF2 (SR132): the boxes this taffy pass re-lays (its cache misses start at the dirty ones).
        tree.relaid += dirty_count(tree);
        let _ = tree.taffy.compute_layout_with_measure(tree.root_node, viewport, |inputs, node_id, _ctx, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, avail| {
                if let Some(&(w, h, ratio)) = media_info.get(&node_id) {
                    return match (known.width, known.height) {
                        (Some(kw), Some(kh)) => Size { width: kw, height: kh },
                        (Some(kw), None) => Size { width: kw, height: kw / ratio },
                        (None, Some(kh)) => Size { width: kh * ratio, height: kh },
                        (None, None) => Size { width: w, height: h },
                    };
                }
                if let Some(&(w, h)) = img_info.get(&node_id) {
                    return Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) };
                }
                let Some(run) = text_info.get(&node_id) else {
                    return Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(0.0) };
                };
                // Min-content (a flex item's automatic minimum size) is the
                // widest unbreakable word: wrap at every opportunity. Without
                // it a `flex: 1` column of text claimed its whole max-content
                // width as its minimum and overflowed its container.
                let wrap_width = known.width.unwrap_or(match avail.width {
                    AvailableSpace::Definite(w) => w,
                    AvailableSpace::MinContent => 0.0,
                    AvailableSpace::MaxContent => vw_cap,
                });
                let (w, h) = if alt_ids.contains(&node_id) { img_alt_measure(run, wrap_width, fonts) } else if known.width.is_none() && matches!(avail.width, AvailableSpace::MinContent) && run.mode.overflow_wrap == 1 { measure_text_run(&TextRun { mode: crate::TextMode { overflow_wrap: 0, ..run.mode }, ..run.clone() }, wrap_width, fonts) } else { measure_text_run(run, wrap_width, fonts) }; // AETHERLINEBREAKFACTS (SR1281): break-word adds no min-content opportunity, anywhere (2) does (css-text-3 §5.5)
                Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) }
            })
        });
    };
    for pass in 0..passes {
        if pass == 1 && has_tables {
            // Column grid from the first pass's max-content cell widths and
            // each cell's min-content width.
            let min_content = |t: &LayoutTree<H>, id: taffy::NodeId| min_content_width(t, id, &text_info, fonts);
            table::apply(tree, &min_content);
        }
        if pass == 1 {
            // Containing-block widths are known now: resolve the % math.
            for (id, m) in &pct_nodes {
                let Some(parent) = tree.taffy.parent(*id) else { continue };
                let Ok(pl) = tree.taffy.layout(parent) else { continue };
                let cb = pl.size.width - pl.padding.left - pl.padding.right - pl.border.left - pl.border.right;
                let Ok(st) = tree.taffy.style(*id) else { continue };
                let mut st = st.clone();
                for (i, e) in m.iter().enumerate() {
                    let Some(v) = e.as_deref().and_then(|e| css::eval_length(e, Some(cb), &pct_cx)) else { continue };
                    match i {
                        0 => st.size.width = Dimension::length(v),
                        1 => st.min_size.width = LengthPercentageAuto::length(v),
                        _ => st.max_size.width = LengthPercentageAuto::length(v),
                    }
                }
                let _ = tree.taffy.set_style(*id, st);
            }
        }
        run_pass(tree);
    }
    let mut widths = widths; if blockwidth::auto_overflow(tree, &mut widths) { run_pass(tree); } if blockwidth::float_shrink(tree, &mut widths, &|t, id| min_content_width(t, id, &text_info, fonts)) { run_pass(tree); } // Row-spanning cells take the height of the rows they span. AETHERMARGINAUTOOVERFLOW (SR1065): the over-constrained auto margins zeroed first
    if has_tables && table::fix_rowspans(tree) {
        run_pass(tree);
    }
    // AETHERSTYLE3B (SR115): container-relative lengths resolve against the query containers this layout
    // sized (css-contain-3 §6.1), then the tree lays out again.
    if reresolve_container_units(tree, &elem_info, root_fs, fonts) {
        run_pass(tree);
    }
    // AETHERSTYLE3 (SR103): a block multicol container lays its in-flow children out in ONE column of the
    // used column width (css-multicol-1 §3.4); they keep their content height (no shrinking into it). The
    // IFC-root multicol container narrows its own lines in `inline::layout_root`.
    let mut mc_geom: Vec<(taffy::NodeId, u32, f32, f32)> = Vec::new();
    let mut mc_saved: Vec<(taffy::NodeId, LengthPercentageAuto, f32)> = Vec::new();
    {
        let ids: Vec<taffy::NodeId> = tree.paint_map.keys().copied().collect();
        for id in ids {
            if !crate::multicol::is_multicol(tree, id) || inline::is_ifc_root(tree, id) {
                continue;
            }
            let Ok(l) = tree.taffy.layout(id) else { continue };
            let cw = l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right;
            let fs = tree.paint_map.get(&id).and_then(|p| p.used_font_size).unwrap_or(16.0);
            let Some((n, w, gap)) = crate::multicol::used_columns(tree, id, cw, fs) else { continue };
            mc_geom.push((id, n, w, gap));
            // AETHERSTYLE3B (SR115): a `column-span: all` child keeps the container's full width;
            // AETHERSTYLE3C (SR122): so does a wrapper holding one, whose other children narrow instead.
            for k in crate::multicol::narrow_targets(tree, id) {
                let Ok(st) = tree.taffy.style(k) else { continue };
                mc_saved.push((k, st.max_size.width, st.flex_shrink));
                let mut st = st.clone();
                // AETHERRENDER3 (SR126): `max-width` is a content-box bound under content-box sizing, so a
                // decorated box gives up its own horizontal border and padding — its BORDER box is the column.
                let mut cap = w;
                if st.box_sizing == taffy::style::BoxSizing::ContentBox {
                    for side in [st.border.left.into_raw(), st.border.right.into_raw(), st.padding.left.into_raw(), st.padding.right.into_raw()] {
                        if side.tag() == taffy::style::CompactLength::LENGTH_TAG {
                            cap -= side.value();
                        }
                    }
                }
                st.max_size.width = LengthPercentageAuto::length(cap.max(0.0));
                st.flex_shrink = 0.0;
                let _ = tree.taffy.set_style(k, st);
            }
        }
        if !mc_geom.is_empty() {
            run_pass(tree);
        }
    }
    // AETHERFIT (SR189): the viewport is a fixed box's containing block (its insets rewritten for the run).
    let mut fixed_saved: Vec<FixedSaved> = Vec::new();
    if fixed_viewport(tree, &mut fixed_saved) {
        run_pass(tree);
    }
    // Inline formatting contexts (CSS 2.2 §9.4.2): line boxes at the widths
    // the block pass settled; each root's height becomes the sum of its
    // line boxes, and the tree is laid out again until heights are stable
    // (an inline-block's height feeds the line that holds it).
    let mut saved_heights: NodeMap<Dimension> = NodeMap::new();
    let mut saved_min: Vec<(taffy::NodeId, LengthPercentageAuto)> = Vec::new();
    let is_cell = |tree: &LayoutTree<H>, id: taffy::NodeId| {
        tree.node_map.get(&id).and_then(|n| n.tag().map(|t| matches!(t.as_str(), "td" | "th"))).unwrap_or(false)
    };
    let mut saved_widths: NodeMap<Dimension> = NodeMap::new(); let alt_caps = img_alt_cap(tree, &text_info); if !alt_caps.is_empty() { run_pass(tree); } let mut float_saved = blockwidth::Saved::new(); // AETHERFLOATBFC (SR1292): `float_flow`'s writes
    for _ in 0..4 {
        let heights = inline::layout_all(tree, &text_info, &elem_info, fonts);
        let mut changed = false;
        for (id, h) in heights {
            let h = inline::line_clamp_height(tree, id, clear_floats(tree, id, h)); // AETHERTEXTELLIPSISCLAMP (SR1267): a line clamp caps the auto height at line N
            let Ok(st) = tree.taffy.style(id) else { continue };
            // AETHERSTYLE3 (SR103): a vertical IFC root is as wide as its lines' block extent and as tall as
            // its inline size (or its longest line).
            if let Some(ext) = tree.inline.get(&id).filter(|il| il.vertical != 0).map(|il| il.inline_extent) {
                let Ok(l) = tree.taffy.layout(id).cloned() else { continue };
                let ex = l.padding.left + l.padding.right + l.border.left + l.border.right;
                let ey = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
                let bb = st.box_sizing == taffy::style::BoxSizing::BorderBox;
                let mut st2 = st.clone();
                let has_width = tree.paint_map.get(&id).and_then(|p| p.has_width) == Some(true);
                if !has_width {
                    let want = Dimension::length(if bb { h + ex } else { h });
                    if st2.size.width != want {
                        if !saved_widths.contains_key(&id) {
                            saved_widths.insert(id, st.size.width);
                        }
                        st2.size.width = want;
                        if (l.size.width - ex - h).abs() >= 0.01 {
                            changed = true;
                        }
                    }
                }
                let orig_h = saved_heights.get(&id).copied().unwrap_or(st.size.height);
                if block_auto(orig_h) {
                    let want = Dimension::length(if bb { ext + ey } else { ext });
                    if st2.size.height != want {
                        if !saved_heights.contains_key(&id) {
                            saved_heights.insert(id, st.size.height);
                        }
                        st2.size.height = want;
                        if (l.size.height - ey - ext).abs() >= 0.01 {
                            changed = true;
                        }
                    }
                }
                let _ = tree.taffy.set_style(id, st2);
                continue;
            }
            if is_cell(tree, id) {
                // A table cell stretches to its row (§17.5.3): its line boxes
                // set a MINIMUM height; vertical-align places them inside.
                let Ok(l) = tree.taffy.layout(id).cloned() else { continue };
                let edges = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
                let want = if st.box_sizing == taffy::style::BoxSizing::BorderBox { h + edges } else { h };
                let orig = saved_min.iter().find(|(s, _)| *s == id).map(|(_, d)| *d).unwrap_or(st.min_size.height);
                let author = match orig.into_raw().tag() {
                    taffy::style::CompactLength::LENGTH_TAG => orig.into_raw().value(),
                    _ => 0.0,
                };
                let target = LengthPercentageAuto::length(want.max(author));
                if st.min_size.height != target {
                    if !saved_min.iter().any(|(s, _)| *s == id) {
                        saved_min.push((id, st.min_size.height));
                    }
                    let mut st = st.clone();
                    st.min_size.height = target;
                    let _ = tree.taffy.set_style(id, st);
                    if (l.size.height - edges - h).abs() >= 0.01 {
                        changed = true;
                    }
                }
                continue;
            }
            let saved = saved_heights.get(&id).copied();
            let orig = saved.unwrap_or(st.size.height);
            if !block_auto(orig) {
                continue;
            }
            let Ok(l) = tree.taffy.layout(id) else { continue };
            let edges = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
            let want = if st.box_sizing == taffy::style::BoxSizing::BorderBox { h + edges } else { h };
            let content_now = l.size.height - edges;
            if st.size.height == Dimension::length(want) && (content_now - h).abs() < 0.01 {
                continue;
            }
            if saved.is_none() {
                saved_heights.insert(id, st.size.height);
            }
            let mut st = st.clone();
            st.size.height = Dimension::length(want);
            let _ = tree.taffy.set_style(id, st);
            if (content_now - h).abs() >= 0.01 {
                changed = true;
            }
        }
        changed |= float_flow(tree, &collapsed, &mut float_saved); if !changed { // AETHERFLOATBFC (SR1292): block-level floats placed from the settled flow
            break;
        }
        run_pass(tree);
    }
    // AETHERSTYLE3 (SR103): the block multicol containers fragment their settled content into the columns
    // and take the tallest column's height (one more pass places what follows them).
    let valigned = if has_tables { table::valign_cells(tree) } else { Vec::new() }; if !valigned.is_empty() { run_pass(tree); } let mut mc_heights: Vec<(taffy::NodeId, Dimension)> = Vec::new(); // AETHERTABLECELLFACTS (SR1294): cell vertical-align once the rows settle (one more pass only when a cell moved)
    for &(id, n, w, gap) in &mc_geom {
        let cols = crate::multicol::balance_blocks(tree, id, n, w, gap);
        tree.multicol.insert(id, cols);
        let Ok(st) = tree.taffy.style(id) else { continue };
        if st.size.height != Dimension::auto() {
            continue;
        }
        let Ok(l) = tree.taffy.layout(id) else { continue };
        let edges = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
        let want = if st.box_sizing == taffy::style::BoxSizing::BorderBox { cols.height + edges } else { cols.height };
        mc_heights.push((id, st.size.height));
        let mut st = st.clone();
        st.size.height = Dimension::length(want);
        let _ = tree.taffy.set_style(id, st);
    }
    if !mc_geom.is_empty() {
        run_pass(tree);
    }
    // AETHERFIT (SR189): the fixed boxes again against the settled layout, then their viewport origins.
    if fixed_viewport(tree, &mut fixed_saved) {
        run_pass(tree);
    }
    let mut abs_saved = Vec::new(); if abs_static_out(tree, &mut abs_saved) { run_pass(tree); } record_fixed(tree, &fixed_saved); // AETHERFLEXORDERRTL (SR1293): an inset-less abspos / fixed box leaves the flow at its static place
    // AETHERFIT2 (SR191): restored FIRST — a record taken after another pass rewrote a size gives that pass's
    // own restore below the last word on its field.
    for f in fixed_saved {
        if let Ok(st) = tree.taffy.style(f.id) {
            let mut st = st.clone();
            st.inset = f.inset;
            st.size = f.size;
            st.min_size = f.min;
            st.max_size = f.max;
            let _ = tree.taffy.set_style(f.id, st);
        }
    }
    abs_static_restore(tree, abs_saved); img_alt_uncap(tree, alt_caps); for (id, d) in mc_heights {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.size.height = d;
            let _ = tree.taffy.set_style(id, st);
        }
    }
    for (id, mw, shrink) in mc_saved {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.max_size.width = mw;
            st.flex_shrink = shrink;
            let _ = tree.taffy.set_style(id, st);
        }
    }
    table::unvalign_cells(tree, valigned); for (id, d) in saved_min {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.min_size.height = d;
            let _ = tree.taffy.set_style(id, st);
        }
    }
    for (&id, &d) in &saved_heights {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.size.height = d;
            let _ = tree.taffy.set_style(id, st);
        }
    }
    for (&id, &d) in &saved_widths {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.size.width = d;
            let _ = tree.taffy.set_style(id, st);
        }
    }
    float_restore(tree, float_saved); crate::writing::restore(tree, writing_saved); // AETHERFLOATBFC (SR1292): before the writing / collapse / width restores it layered over
    collapse::restore(tree, collapsed);
    if restore_widths {
        blockwidth::restore(tree, widths);
        return Vec::new();
    }
    widths
}

// ---- AETHERPAINTPERF2 (SR132): a relayout that keeps the previous tree ------------------------------------------
//
// Every relayout used to lay out a fresh box tree: taffy's cache starts empty, so every box was laid out again
// (4,004 boxes for a 2,000-row list where one row's text changed). Keeping the taffy tree across relayouts keeps
// that cache, but the passes cannot simply run again over the kept tree: they rewrite the styles they are handed
// (`fix_display_contexts`, `propagate_text_align`, `rescale_ua_margins`, the replaced sizes, the % widths, the
// block widths, margin collapsing, the multicol narrowing, the inline heights) and several rewrites read their own
// earlier output as if it were specified (collapsing margins twice collapses them again).
//
// So the specified style stays the fresh build's, and the passes keep running from it — on a TWIN of the kept tree.
// [`retarget`] builds the twin: a copy of the kept tree's taffy arena (same slot keys) holding the fresh build, each
// fresh box placed on the kept box of the same DOM node (or the anonymous box at the same place under the same
// parent), every other box on a new slot. The host's cascade, generated content and [`apply_specs`] then run on
// the twin, and [`remeasure_kept`] runs the style rewrites ([`prepass`]) there too: the twin is the fresh tree's
// values, box for box, under the kept tree's keys. It then makes the kept tree's taffy hold what the twin holds —
// the same number of new slots (the arena hands out the same keys: both arenas did the same inserts from the same
// state, which is checked), each box's style and children set only where they differ, a leaf whose measure inputs
// moved (its text run, a replaced or media size) dirtied, every dirtied box's ancestors dirtied — and lays the kept
// tree out ([`passes`]). Taffy re-lays the dirty boxes; a clean box answers from its cache, which holds the layout
// of the same style, the same subtree and the same measure inputs. The values the passes see are the fresh tree's,
// so the result is the fresh tree's. The taffy cache was already relied on across the passes of one remeasure.
//
// Two rewrites are not put back at the end of a kept tree's remeasure: the block-width placeholders. A row's style
// at the first taffy pass is its placeholder (`blockwidth::apply` runs before it); restoring it after the last
// pass and applying it again at the next relayout would dirty every block of the page. No reader after layout reads
// those fields, and [`apply_specs`] / the in-place [`remeasure`] put them back before they fold or lay out again.
// Every other rewrite is restored as before, so a box it touches (an auto-height inline formatting root, a box
// whose margins collapse) is re-laid on every relayout, with its ancestors.
//
// What relayouts whole: a tree holding a table (its passes keep cross-box lists keyed by box), a multicol container
// (its narrowing restores in box-key order), or an author outline (painted in box-key order), and any twin whose
// key replay does not match.

/// One measured leaf's measure inputs (what `run_pass`'s measure function reads for it).
#[derive(Clone, Default, PartialEq)]
struct Measured {
    text: Option<TextRun>,
    img: Option<(f32, f32)>,
    media: Option<(f32, f32, f32)>,
}

fn measured_of(prep: &Prep) -> NodeMap<Measured> {
    let mut m: NodeMap<Measured> = NodeMap::new();
    for (id, r) in &prep.text_info {
        m.entry(*id).or_default().text = Some(r.clone());
    }
    for (id, v) in &prep.img_info {
        m.entry(*id).or_default().img = Some(*v);
    }
    for (id, v) in &prep.media_info {
        m.entry(*id).or_default().media = Some(*v);
    }
    m
}

/// Puts back the block-width placeholders a kept-tree remeasure left applied: all of them, or those of the boxes
/// in `only`.
fn undo_blockwidth<H: Host>(tree: &mut LayoutTree<H>, only: Option<&BTreeSet<u64>>) {
    if tree.bw_pending.is_empty() {
        return;
    }
    let pending = core::mem::take(&mut tree.bw_pending);
    let (undo, keep): (blockwidth::Saved, blockwidth::Saved) =
        pending.into_iter().partition(|(id, _)| only.is_none_or(|s| s.contains(&u64::from(*id))));
    tree.bw_pending = keep;
    blockwidth::restore(tree, undo);
}

/// The dirty boxes reachable from the root through dirty boxes: the boxes the next taffy pass re-lays (a clean box
/// is a cache hit, and taffy does not descend into it).
fn dirty_count<H: Host>(tree: &LayoutTree<H>) -> u64 {
    let mut n = 0u64;
    let mut stack = vec![tree.root_node];
    while let Some(id) = stack.pop() {
        if !tree.taffy.dirty(id).unwrap_or(true) {
            continue;
        }
        n += 1;
        stack.extend(tree.taffy.children(id).unwrap_or_default());
    }
    n
}

/// Marks `id` and every box above it dirty. taffy's `mark_dirty` stops climbing at a box whose cache is already
/// empty (a box under `display: none` is never cached), which would leave a cached ancestor over a changed box.
fn dirty_up<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId) {
    let mut cur = Some(id);
    while let Some(c) = cur {
        let _ = tree.taffy.mark_dirty(c);
        cur = tree.taffy.parent(c);
    }
}

/// Every box of a tree — those reachable from the root in preorder, then those only its maps name (boxes the
/// passes detached) — and their keys.
fn boxes_of<H: Host>(tree: &LayoutTree<H>) -> (Vec<taffy::NodeId>, BTreeSet<u64>) {
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node];
    while let Some(id) = stack.pop() {
        if !seen.insert(u64::from(id)) {
            continue;
        }
        out.push(id);
        stack.extend(tree.taffy.children(id).unwrap_or_default().into_iter().rev());
    }
    for id in tree.node_map.keys().chain(tree.paint_map.keys()) {
        if seen.insert(u64::from(*id)) {
            out.push(*id);
        }
    }
    (out, seen)
}

/// AETHERPAINTPERF2 (SR132): the twin of `kept` for the freshly built tree `fresh` (see the section comment): a copy
/// of `kept`'s taffy arena holding `fresh`'s boxes — each on the kept box of the same DOM node by `key` (a node's
/// identity in its document), an anonymous box on the anonymous kept box at the same place under the same parent,
/// the rest on new slots — with `fresh`'s styles, children, DOM nodes and paint styles. `token` marks it as
/// `kept`'s twin for [`remeasure_kept`]. Which kept box a fresh box lands on never changes a value (every box takes
/// `fresh`'s), only which taffy caches survive.
pub fn retarget<H: Host>(fresh: LayoutTree<H>, kept: &LayoutTree<H>, token: u64, key: &dyn Fn(&H::Node) -> u64) -> LayoutTree<H> {
    if !fresh.flat.is_empty() || !kept.flat.is_empty() {
        return fresh; // AETHERDEEP (SR10595): an element past the limit has several boxes, no key pairs them
    }
    let mut by_key: BTreeMap<u64, Vec<taffy::NodeId>> = BTreeMap::new();
    for (id, n) in &kept.node_map {
        by_key.entry(key(n)).or_default().push(*id);
    }
    let mut order: Vec<taffy::NodeId> = Vec::new();
    let mut stack = vec![fresh.root_node];
    while let Some(b) = stack.pop() {
        order.push(b);
        stack.extend(fresh.taffy.children(b).unwrap_or_default().into_iter().rev());
    }
    let mut taken: BTreeSet<u64> = BTreeSet::new();
    let mut pair: NodeMap<taffy::NodeId> = NodeMap::new();
    for &b in &order {
        let cand = match fresh.node_map.get(&b) {
            Some(n) => by_key.get(&key(n)).and_then(|v| v.iter().copied().find(|k| !taken.contains(&u64::from(*k)))),
            None => fresh.taffy.parent(b).and_then(|p| {
                let kp = *pair.get(&p)?;
                let i = fresh.taffy.children(p).ok()?.iter().position(|&k| k == b)?;
                let k = *kept.taffy.children(kp).ok()?.get(i)?;
                (!kept.node_map.contains_key(&k) && kept.paint_map.contains_key(&k) && !taken.contains(&u64::from(k))).then_some(k)
            }),
        };
        if let Some(k) = cand {
            taken.insert(u64::from(k));
            pair.insert(b, k);
        }
    }
    let mut taffy = kept.taffy.clone();
    for &b in &order {
        if pair.contains_key(&b) {
            continue;
        }
        let st = fresh.taffy.style(b).map(|s| s.clone()).unwrap_or_default();
        let Ok(t) = taffy.new_leaf(st) else { return fresh };
        pair.insert(b, t);
    }
    for &b in &order {
        let Some(&t) = pair.get(&b) else { return fresh };
        if let Ok(st) = fresh.taffy.style(b) {
            let _ = taffy.set_style(t, st.clone());
        }
        let kids: Vec<taffy::NodeId> = fresh.taffy.children(b).unwrap_or_default().iter().filter_map(|k| pair.get(k).copied()).collect();
        let _ = taffy.set_children(t, &kids);
    }
    let Some(&root) = pair.get(&fresh.root_node) else { return fresh };
    if let Some(p) = taffy.parent(root) {
        let _ = taffy.remove_child(p, root);
    }
    let mut node_map = NodeMap::new();
    for (b, n) in &fresh.node_map {
        if let Some(t) = pair.get(b) {
            node_map.insert(*t, n.clone());
        }
    }
    let mut paint_map = NodeMap::new();
    for (b, p) in &fresh.paint_map {
        if let Some(t) = pair.get(b) {
            paint_map.insert(*t, p.clone());
        }
    }
    LayoutTree {
        taffy,
        root_node: root,
        node_map,
        paint_map,
        viewport: fresh.viewport,
        dirty: false,
        inline: NodeMap::new(),
        rowspans: Vec::new(),
        scroll: NodeMap::new(),
        col_shift: NodeMap::new(),
        multicol: NodeMap::new(),
        col_sets: NodeMap::new(),
        col_frags: NodeMap::new(),
        fixed_at: NodeMap::new(),
        relaid: 0,
        measure_epoch: 0,
        kept_token: token,
        measured: NodeMap::new(),
        bw_pending: Vec::new(), rule_align: NodeMap::new(), rule_items: NodeMap::new(),
        flat: Vec::new(), flat_was: Vec::new(),
    }
}

/// Whether a twin's layout may run on the kept tree: no table, no multicol container, no author outline (see the
/// section comment).
fn keepable<H: Host>(tree: &LayoutTree<H>) -> bool {
    table::tables(tree).is_empty()
        && !tree.paint_map.iter().any(|(id, p)| crate::paint::outline_of(p).is_some() || crate::multicol::is_multicol(tree, *id))
}

/// Makes `kept`'s taffy tree hold what the twin holds (see the section comment); false, with the twin untouched,
/// when the twin's new slots are not the ones `kept`'s arena hands out.
fn sync<H: Host>(twin: &mut LayoutTree<H>, kept: &mut LayoutTree<H>, prep: &Prep) -> bool {
    let (used, used_set) = boxes_of(twin);
    let (_, known) = boxes_of(kept);
    // The twin is a copy of the kept arena plus its own inserts (retarget's new boxes, generated content, the
    // anonymous boxes of `fix_display_contexts`) and no removal: the kept arena makes as many, and they must be the
    // keys the twin's new boxes hold.
    if frees_hoisted(kept, &used, &known, &used_set) { return false; } let Some(made) = twin.taffy.total_node_count().checked_sub(kept.taffy.total_node_count()) else { return false }; // AETHERINPUTCLICKPATH (SR1295): never free a box a kept box still hoists (tail block)
    let created: BTreeSet<u64> = used_set.iter().copied().filter(|id| !known.contains(id)).collect();
    if created.len() != made {
        return false;
    }
    let mut fresh: BTreeSet<u64> = BTreeSet::new();
    for _ in 0..made {
        match kept.taffy.new_leaf(Style::default()) {
            Ok(id) => {
                fresh.insert(u64::from(id));
            }
            Err(_) => return false,
        }
    }
    if fresh != created {
        return false;
    }
    let mut touched: Vec<taffy::NodeId> = Vec::new();
    for &id in &used {
        let Ok(ts) = twin.taffy.style(id) else { continue };
        if kept.taffy.style(id).map_or(true, |ks| ks != ts) {
            let _ = kept.taffy.set_style(id, ts.clone());
            touched.push(id);
        }
        let tc = twin.taffy.children(id).unwrap_or_default();
        if kept.taffy.children(id).unwrap_or_default() != tc {
            for &c in &tc {
                if let Some(op) = kept.taffy.parent(c).filter(|op| *op != id) {
                    touched.push(op);
                }
            }
            let _ = kept.taffy.set_children(id, &tc);
            touched.push(id);
        }
    }
    let root = twin.root_node;
    if let Some(p) = kept.taffy.parent(root) {
        let _ = kept.taffy.remove_child(p, root);
    }
    let now = measured_of(prep);
    for (id, m) in &now {
        if kept.measured.get(id) != Some(m) {
            touched.push(*id);
        }
    }
    for id in kept.measured.keys() {
        if !now.contains_key(id) && used_set.contains(&u64::from(*id)) {
            touched.push(*id);
        }
    }
    for id in touched {
        if used_set.contains(&u64::from(id)) {
            dirty_up(kept, id);
        }
    }
    for raw in known.difference(&used_set) {
        let _ = kept.taffy.remove(taffy::NodeId::from(*raw));
    }
    kept.root_node = root;
    kept.node_map = core::mem::take(&mut twin.node_map);
    kept.paint_map = core::mem::take(&mut twin.paint_map);
    kept.viewport = twin.viewport;
    kept.dirty = twin.dirty;
    kept.inline = core::mem::take(&mut twin.inline);
    kept.rowspans = core::mem::take(&mut twin.rowspans);
    kept.scroll = core::mem::take(&mut twin.scroll);
    kept.col_shift = core::mem::take(&mut twin.col_shift);
    kept.multicol = core::mem::take(&mut twin.multicol);
    kept.col_sets = core::mem::take(&mut twin.col_sets);
    kept.col_frags = core::mem::take(&mut twin.col_frags);
    kept.fixed_at = core::mem::take(&mut twin.fixed_at);
    kept.measured = now;
    kept.bw_pending = Vec::new(); kept.rule_align = core::mem::take(&mut twin.rule_align); kept.rule_items = core::mem::take(&mut twin.rule_items);
    kept.kept_token = 0;
    true
}

/// AETHERPAINTPERF2 (SR132): [`remeasure`] for a twin [`retarget`] built: the style rewrites run on the twin, the
/// kept tree takes the twin's values and is laid out (its taffy passes re-lay the boxes whose style, children or
/// measure inputs moved). true: `kept` is the laid-out tree (the caller swaps it in); false: the twin was laid out
/// in place, every box (no token, a table, a multicol container, an author outline, a key replay that did not
/// match), and `kept` is to be dropped.
pub fn remeasure_kept<H: Host, F: Fonts + ?Sized>(twin: &mut LayoutTree<H>, kept: &mut LayoutTree<H>, fonts: &F) -> bool {
    twin.relaid = 0;
    let prep = prepass(twin, fonts);
    let token = core::mem::take(&mut twin.kept_token);
    if token == 0 || !keepable(twin) || !sync(twin, kept, &prep) {
        // Whole: `retarget` set every box's style, which emptied its cache.
        for node_id in prep.text_info.keys().chain(prep.img_info.keys()).chain(prep.media_info.keys()) {
            let _ = twin.taffy.mark_dirty(*node_id);
        }
        twin.measured = measured_of(&prep);
        let _ = passes(twin, prep, fonts, true);
        return false;
    }
    kept.relaid = 0;
    kept.bw_pending = passes(kept, prep, fonts, false);
    true
}

/// AETHERPAINTPERF2 (SR132): [`layout`] keeping `kept`, the tree laid out from the same document before: a fresh box
/// tree [`retarget`]ed onto `kept` by `key`, the cascaded styles folded, then [`remeasure_kept`]. Returns the laid-out
/// tree (`kept` itself when it could be kept).
pub fn relayout_kept<H: Host, D: Dom<Node = H::Node>, F: Fonts>(
    dom: &D,
    styles: &impl ComputedStyles<H>,
    fonts: &mut F,
    viewport: (f32, f32),
    mut kept: LayoutTree<H>,
    key: &dyn Fn(&H::Node) -> u64,
) -> LayoutTree<H> {
    let root = dom.root();
    let fresh = build_tree::<H>(&root, viewport.0, viewport.1);
    let mut twin = if kept.viewport == viewport { retarget(fresh, &kept, 1, key) } else { fresh };
    let mut specs: Vec<(taffy::NodeId, Rc<SpecifiedStyle<H>>)> = Vec::new();
    for (tid, n) in &twin.node_map {
        if n.is_element() {
            if let Some(s) = styles.style_of(n) {
                specs.push((*tid, s));
            }
        }
    }
    apply_specs(&mut twin, &specs);
    if twin.kept_token == 0 {
        remeasure(&mut twin, &*fonts);
        return twin;
    }
    if remeasure_kept(&mut twin, &mut kept, &*fonts) {
        kept
    } else {
        twin
    }
}

/// AETHERSTYLE3B (SR115): every element holding a container-relative length re-applies its length
/// declarations (cascade order, `PaintStyle::font_rel`) with the content-box size of its query containers as
/// laid out now: the nearest ancestor whose `container-type` gives a width (`size`, `inline-size`) for
/// cqw / cqi, the nearest that gives a height (`size`) for cqh / cqb; its own font for em / ex / ch. `true`
/// when any element did.
fn reresolve_container_units<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, elems: &NodeMap<TextRun>, root_fs: f32, fonts: &F) -> bool {
    let todo: Vec<(taffy::NodeId, Vec<(String, String)>)> = tree
        .paint_map
        .iter()
        .filter_map(|(id, p)| {
            let list = p.font_rel.as_ref()?;
            list.iter().any(|(_, v)| css::is_container_relative(v)).then(|| (*id, list.clone()))
        })
        .collect();
    if todo.is_empty() {
        return false;
    }
    let viewport = ParseCx::new(tree.viewport.0, tree.viewport.1).viewport;
    for (id, decls) in todo {
        let (mut qw, mut qh) = (None, None);
        let mut cur = tree.taffy.parent(id);
        while let Some(p) = cur {
            let ty = tree.paint_map.get(&p).and_then(|s| s.container_type).unwrap_or(0);
            if ty != 0 {
                if let Ok(l) = tree.taffy.layout(p) {
                    if qw.is_none() {
                        qw = Some((l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right).max(0.0));
                    }
                    if qh.is_none() && ty == 1 {
                        qh = Some((l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom).max(0.0));
                    }
                }
            }
            if qw.is_some() && qh.is_some() {
                break;
            }
            cur = tree.taffy.parent(p);
        }
        let font = match elems.get(&id) {
            Some(run) => font_units(fonts, run.sel(), run.font_size, root_fs),
            None => ParseCx::default().font,
        };
        let cx = ParseCx { viewport, font, container: (qw, qh), lh: elems.get(&id).map_or(ParseCx::default().lh, |r| line_units(tree, elems, fonts, r)) }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the lh / rlh basis
        refold(tree, id, css::reapply_declarations(&decls, &cx)); // SR1136: the one refold tail, seeded with the paint fields fold_into reads
    }
    true
}

/// True for a box the host's generated-content pass made (a detached element standing in the box tree).
pub fn is_generated_box<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    tree.node_map.get(&id).is_some_and(|n| n.is_element() && n.parent().is_none())
}

/// AETHERGEN (SR71): an inline formatting context whose content ends with a clearing box (the
/// `::after { content: ""; clear: both }` clearfix, which the host's `generated` keeps in the line content as
/// an empty inline box) grows to the bottom of the floats that box clears — the height CSS 2.2 §9.5.2
/// clearance gives the clearfix's container.
fn clear_floats<H: Host>(tree: &LayoutTree<H>, root: taffy::NodeId, h: f32) -> f32 {
    let kids = tree.taffy.children(root).unwrap_or_default();
    let Some(clear) = kids
        .last()
        .filter(|k| is_generated_box(tree, **k))
        .and_then(|k| tree.paint_map.get(k).and_then(|p| p.clear)).map(|c| crate::css::clear_side(c, is_rtl(tree, root)))
        .filter(|&c| c != 0)
    else {
        return h;
    };
    let Some(il) = tree.inline.get(&root) else { return h };
    let mut bottom = h;
    for f in &il.frags {
        let inline::Frag::Atomic { node, y, .. } = f else { continue };
        let side = crate::css::float_side(tree.paint_map.get(node).and_then(|p| p.float).unwrap_or(0), is_rtl(tree, tree.taffy.parent(*node).unwrap_or(root)));
        if side == 0 || (clear != 3 && clear != side) {
            continue;
        }
        if let Ok(l) = tree.taffy.layout(*node) {
            bottom = bottom.max(y + l.size.height + l.margin.bottom);
        }
    }
    bottom
}

/// One text run's resolved text properties (inherited down the box tree the
/// same way the host's render::draw_node inherits them).
#[derive(Clone, Default, PartialEq)]
pub(crate) struct TextRun {
    pub(crate) text: String,
    pub(crate) font_size: f32,
    /// Multiplier of font size; 0 = the face's natural line height.
    pub(crate) line_height: f32,
    pub(crate) nowrap: bool,
    pub(crate) mode: TextMode,
    /// font-family list id.
    pub(crate) family: u16,
    /// Computed font-weight (1..=1000).
    pub(crate) weight: u16,
    pub(crate) italic: bool, pub(crate) caps: u8,
    /// font-stretch, percent.
    pub(crate) stretch: u16,
    pub(crate) text_transform: u8,
    /// Inherited text-align: 0 start, 1 center, 2 end.
    pub(crate) text_align: u8, pub(crate) text_align_last: Option<u8>, pub(crate) text_justify: u8, // AETHERTEXTJUSTIFY (SR1156): 0 auto (the default); AETHERTEXTALIGNLAST (SR1062): None = auto
    /// The font-size still derives from the initial `medium` keyword (no
    /// absolute size up the chain): only then does switching to monospace
    /// scale it by 13/16 (Blink's fixed-pitch default).
    pub(crate) fs_absolute: bool,
    /// AETHERSTYLE3 (SR103): the inherited `writing-mode` (`writing` codes).
    pub(crate) writing_mode: u8,
}

impl TextRun {
    /// What the root element inherits.
    pub(crate) fn initial() -> TextRun {
        TextRun { font_size: 16.0, family: crate::STANDARD, weight: 400, stretch: 100, ..Default::default() }
    }
    /// The font selection of the run.
    pub(crate) fn sel(&self) -> FontSel {
        FontSel { family: self.family, weight: self.weight, italic: self.italic, stretch: self.stretch }
    }
    /// The run's measurer: its face stack, size, spacing and direction.
    pub(crate) fn advancer(&self) -> Adv {
        Adv::new(self.sel(), self.font_size, self.mode.letter_spacing)
            .with_word_spacing(self.mode.word_spacing)
            .with_dir(self.mode.rtl).with_small_caps(crate::paint::small_caps_synth(self.caps))
    }
}

/// Measures a text run: (widest line, lines x line height), through the
/// same line breaker the painter uses.
fn measure_text_run<F: Fonts + ?Sized>(run: &TextRun, max_width: f32, fonts: &F) -> (f32, f32) {
    if !fonts.has_face(run.sel()) {
        return (0.0, run.font_size * 1.25); // AETHERHEADERBAND (SR412): 0 wide, as the IFC lays it and the painter draws it; never the available width
    }
    let mut mode = run.mode;
    if run.nowrap && mode.white_space == 0 {
        mode.white_space = 1;
    }
    let adv = run.advancer();
    let lines = fonts.break_lines(&run.text, &mode, &adv, max_width, 0.0, 1, false);
    let widest = lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
    let lh = fonts.line_height(run.sel(), run.font_size, run.line_height);
    // A whitespace-only run that collapsed away is zero-sized.
    if lines.len() == 1 && lines[0].text.is_empty() {
        return (0.0, 0.0);
    }
    (widest, lines.len() as f32 * lh)
}

/// Applies a `style="..."` attribute through the shared declaration parser.
fn apply_inline_style<H: Host>(inline: &str, style: &mut Style, paint: &mut PaintStyle<H>, cx: &ParseCx) {
    let spec: SpecifiedStyle<H> = css::parse_declaration_block(inline, cx);
    spec.fold_into(style);
    css::merge_paint(paint, &spec.paint);
}

// ---- AETHERFIT (SR189): `fit-content` in the block axis, and the viewport as a fixed box's containing block ------

/// css-sizing-3 §3.1: in the block axis `fit-content` behaves as the automatic size (the IFC pass writes the
/// line boxes' height for it as for `auto`).
/// AETHERFIT2 (SR191): so does every other sizing keyword but `stretch` (min-content, max-content, fit-content()).
fn block_auto(d: Dimension) -> bool {
    let raw = d.into_raw();
    d == Dimension::auto() || (raw.is_sizing_keyword() && raw.tag() != taffy::style::CompactLength::STRETCH_TAG)
}

/// The document-space border-box origin of `id` as taffy placed it (the parent chain's `location` sum).
pub fn chain_origin<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> (f32, f32) {
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut cur = Some(id);
    while let Some(n) = cur {
        if let Ok(l) = tree.taffy.layout(n) {
            x += l.location.x;
            y += l.location.y;
        }
        cur = tree.taffy.parent(n);
    }
    (x, y)
}

/// A specified inset resolved against the viewport axis `basis` (None: auto, or a calc() this pass leaves alone).
fn inset_px(v: LengthPercentageAuto, basis: f32) -> Option<f32> {
    let raw = v.into_raw();
    match raw.tag() {
        taffy::style::CompactLength::LENGTH_TAG => Some(raw.value()),
        taffy::style::CompactLength::PERCENT_TAG => Some(raw.value() * basis),
        _ => None,
    }
}

/// A fixed box's specified insets and sizes, kept while [`fixed_viewport`] has them rewritten for the run and
/// restored by [`passes`] (AETHERFIT2 (SR191): the sizes joined the insets — one record per box).
#[derive(Clone, Copy)]
struct FixedSaved {
    id: taffy::NodeId,
    inset: taffy::geometry::Rect<LengthPercentageAuto>,
    size: taffy::geometry::Size<Dimension>,
    min: taffy::geometry::Size<LengthPercentageAuto>,
    max: taffy::geometry::Size<LengthPercentageAuto>,
}

/// The box's specified insets and sizes: the saved ones while this pass has them rewritten.
fn specified<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, saved: &[FixedSaved]) -> Option<FixedSaved> {
    saved.iter().find(|f| f.id == id).copied().or_else(|| {
        tree.taffy.style(id).ok().map(|st| FixedSaved { id, inset: st.inset, size: st.size, min: st.min_size, max: st.max_size })
    })
}

/// AETHERFIT2 (SR191): a fixed box's % size resolved against the VIEWPORT axis `basis` (a %, or a fit-content(%),
/// becomes the same with a length); every other value is left as it is.
fn dim_vp(d: Dimension, basis: f32) -> Dimension {
    use taffy::style::CompactLength as C;
    let raw = d.into_raw();
    match raw.tag() {
        C::PERCENT_TAG => Dimension::length(raw.value() * basis),
        C::FIT_CONTENT_PERCENT_TAG => Dimension::fit_content_px(raw.value() * basis),
        _ => d,
    }
}

/// [`dim_vp`] for a min / max size.
fn lpa_vp(v: LengthPercentageAuto, basis: f32) -> LengthPercentageAuto {
    let raw = v.into_raw();
    if raw.tag() == taffy::style::CompactLength::PERCENT_TAG { LengthPercentageAuto::length(raw.value() * basis) } else { v }
}

/// CSS 2.2 §10.1.3 / css-position-3 §2.1: the containing block of a `position: fixed` box is the viewport. taffy
/// lays every out-of-flow box out against its parent (the box tree's parents are all `Relative`), so for the run
/// each fixed box's definite insets (a length, or a % of the VIEWPORT axis) are rewritten as lengths from its
/// parent's out-of-flow area (taffy's: the padding box, offset by the border, without the scrollbar gutter): taffy's
/// own out-of-flow routine then stretches or fit-contents the box and resolves its auto margins (centring) against
/// the viewport, and its `location` stays parent-relative for every parent-chain sum. AETHERFIT2 (SR191): its %
/// `width` / `height` / `min-*` / `max-*` (and `fit-content(%)`) resolve against the viewport too — rewritten as
/// lengths of the viewport axis in the same step. The original values are kept in `saved` and restored by
/// [`passes`]. True when a style changed (the caller lays out again).
/// AETHERABSCB (SR431): an absolutely positioned box whose nearest positioned ancestor is not its parent (CSS 2.2
/// §10.1.4) takes the same rewrite against that ancestor's padding box, or the initial containing block
/// ([`abs_containing_block`]); one whose parent is its containing block is left to taffy.
fn fixed_viewport<H: Host>(tree: &mut LayoutTree<H>, saved: &mut Vec<FixedSaved>) -> bool {
    let (vw, vh) = tree.viewport;
    let mut ids: Vec<taffy::NodeId> = tree.paint_map.iter().filter(|(_, p)| matches!(p.position_kind, Some(2 | 3))).map(|(id, _)| *id).collect();
    ids.sort_by_key(|id| u64::from(*id));
    let mut changed = false;
    for id in ids {
        let Ok(st) = tree.taffy.style(id) else { continue };
        if st.position != taffy::style::Position::Absolute || st.display == taffy::style::Display::None {
            continue;
        }
        let Some(spec) = specified(tree, id, saved) else { continue };
        let orig = spec.inset;
        let Some(parent) = tree.taffy.parent(id) else { continue };
        // AETHERABSCB (SR431): the containing-block rectangle — the viewport for a fixed box, else the nearest
        // positioned ancestor's padding box (None: the parent is it, taffy's own place stands).
        let fixed = tree.paint_map.get(&id).and_then(|p| p.position_kind) == Some(3); let tcb = if fixed { fixed_transform_cb(tree, parent) } else { None }; // AETHERHITRECTTRANSFORM (SR1266): a transformed ancestor contains a fixed box
        let (cx, cy, cw, ch) = if fixed && tcb.is_none() {
            (0.0, 0.0, vw, vh)
        } else {
            match tcb.unwrap_or_else(|| abs_containing_block(tree, parent)) {
                Some(r) => r,
                None => continue,
            }
        };
        let Ok(pl) = tree.taffy.layout(parent).cloned() else { continue };
        let (px, py) = chain_origin(tree, parent);
        let (ax, ay) = (px + pl.border.left, py + pl.border.top);
        let aw = pl.size.width - pl.border.left - pl.border.right - pl.scrollbar_size.width;
        let ah = pl.size.height - pl.border.top - pl.border.bottom - pl.scrollbar_size.height;
        let side = |v: LengthPercentageAuto, basis: f32, shift: f32| match inset_px(v, basis) {
            Some(p) => LengthPercentageAuto::length(p - shift),
            None => v,
        };
        let want = taffy::geometry::Rect {
            left: side(orig.left, cw, ax - cx),
            right: side(orig.right, cw, (cx + cw) - (ax + aw)),
            top: side(orig.top, ch, ay - cy),
            bottom: side(orig.bottom, ch, (cy + ch) - (ay + ah)),
        };
        let size = taffy::geometry::Size { width: dim_vp(spec.size.width, cw), height: dim_vp(spec.size.height, ch) };
        let min = taffy::geometry::Size { width: lpa_vp(spec.min.width, cw), height: lpa_vp(spec.min.height, ch) };
        let max = taffy::geometry::Size { width: lpa_vp(spec.max.width, cw), height: lpa_vp(spec.max.height, ch) };
        if st.inset == want && st.size == size && st.min_size == min && st.max_size == max {
            continue;
        }
        if !saved.iter().any(|f| f.id == id) {
            saved.push(spec);
        }
        let mut st = st.clone();
        st.inset = want;
        st.size = size;
        st.min_size = min;
        st.max_size = max;
        let _ = tree.taffy.set_style(id, st);
        changed = true;
    }
    changed
}

/// Records [`LayoutTree::fixed_at`] from the settled layout: per axis with a definite specified inset, the fixed
/// box's border-box origin in the viewport (its parent-chain place, which [`fixed_viewport`] made viewport-relative).
fn record_fixed<H: Host>(tree: &mut LayoutTree<H>, saved: &[FixedSaved]) {
    let (vw, vh) = tree.viewport;
    tree.fixed_at.clear();
    let ids: Vec<taffy::NodeId> = tree.paint_map.iter().filter(|(_, p)| p.position_kind == Some(3)).map(|(id, _)| *id).collect();
    for id in ids {
        let Ok(st) = tree.taffy.style(id) else { continue };
        if st.position != taffy::style::Position::Absolute || st.display == taffy::style::Display::None {
            continue;
        }
        let Some(ins) = specified(tree, id, saved).map(|f| f.inset) else { continue }; if tree.taffy.parent(id).is_some_and(|p| fixed_transform_cb(tree, p).is_some()) { continue; } // AETHERHITRECTTRANSFORM (SR1266): it scrolls with its transformed containing block
        let (x, y) = chain_origin(tree, id);
        let fx = (inset_px(ins.left, vw).is_some() || inset_px(ins.right, vw).is_some()).then_some(x);
        let fy = (inset_px(ins.top, vh).is_some() || inset_px(ins.bottom, vh).is_some()).then_some(y);
        if fx.is_some() || fy.is_some() {
            tree.fixed_at.insert(id, (fx, fy));
        }
    }
}

// ---- AETHERABSCB (SR431): the containing block of an absolutely positioned box ---------------------------------

/// CSS 2.2 §10.1.4: the containing block of a `position: absolute` box is the padding box of its nearest ancestor
/// whose `position` is not `static`, else the initial containing block (the viewport rectangle at the canvas
/// origin). Every box's taffy style is `Relative` ([`base_style`]), so the specified kind is read from
/// `PaintStyle::position_kind` (1 relative, 2 absolute, 3 fixed, 4 sticky) up the taffy parent chain from
/// `parent` (anonymous boxes carry none and are skipped). Returns that rectangle in document space, as
/// [`fixed_viewport`] measures its parent's area; None when `parent` itself is positioned (taffy already lays the
/// box against it).
pub fn abs_containing_block<H: Host>(tree: &LayoutTree<H>, parent: taffy::NodeId) -> Option<(f32, f32, f32, f32)> {
    let positioned = |n: taffy::NodeId| matches!(tree.paint_map.get(&n).and_then(|p| p.position_kind), Some(1..=4)) || tree.paint_map.get(&n).is_some_and(|p| p.contain_cb == Some(true)); // AETHERLAYOUTREMAINDERS (SR1299): contain layout / paint is a containing block
    if positioned(parent) {
        return None;
    }
    let mut cur = tree.taffy.parent(parent);
    while let Some(n) = cur {
        if positioned(n) {
            let l = tree.taffy.layout(n).ok()?;
            let (x, y) = chain_origin(tree, n);
            let w = l.size.width - l.border.left - l.border.right - l.scrollbar_size.width;
            let h = l.size.height - l.border.top - l.border.bottom - l.scrollbar_size.height;
            return Some((x + l.border.left, y + l.border.top, w, h));
        }
        cur = tree.taffy.parent(n);
    }
    let (vw, vh) = tree.viewport;
    Some((0.0, 0.0, vw, vh))
}

// ---- AETHERIMGALT (LEDGER SR681): a failed img's alt-text fallback (named tail block) ----------------------------

/// AETHERIMGALT (SR681): where an `<img>`'s image stands, as the host's image store says ([`Host::img_state`]):
/// decoded, still on its way (a lazy image not yet fetched), or never coming (the fetch or decode failed, the URL
/// was refused, no source). Only a FAILED image shows its alt text: Chromium builds the fallback content only once
/// the load errors, so a loading image never flashes alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImgState {
    Loaded,
    Pending,
    Failed,
}

/// AETHERIMGALT (SR681): what a failed `<img>` renders instead of its image (Chromium's HTMLImageFallbackHelper).
/// `InlineAlt`: an inline non-replaced element whose content is the text (its width / height dropped), sized by
/// [`img_alt_extent`] as one text run. `BoxedAlt`: the img keeps its size as a clipped box holding the text; with
/// `frame` it carries the 1px solid silver border and 1px padding and the 16px broken-image icon floats at its
/// top-left (`icon`, the same rule, painted from [`BROKEN_ICON`] by both rings, SR702), without `frame` (a fixed side
/// under 18 px) neither.
#[derive(Clone, Debug, PartialEq)]
pub enum ImgFallback {
    None,
    InlineAlt(String),
    BoxedAlt { text: String, frame: bool, icon: bool },
}

/// AETHERIMGALT (SR681): Chromium's rule for a failed img, pure. `alt` / `title` are the raw attributes (the text
/// is HTMLImageElement::AltText: `alt` when the attribute exists, even empty, else `title`). `w` / `h`: None =
/// `auto`, Some(None) = set but not a fixed px length, Some(Some(px)) = a fixed length (a width / height attribute
/// or CSS). `aspect`: an author `aspect-ratio`. html_image_fallback_helper.cc: TreatImageAsReplaced (both sides
/// set, or an aspect ratio and one side, AND quirks mode or an empty / missing alt; AtomicString::empty() is true
/// for alt="") -> boxed, framed unless ImageSmallerThanAltImage (a fixed side < 18 px = the 16 px icon + 2);
/// otherwise the img is inline text, nothing when that text is empty (ImageRepresentsNothing / the icon alone,
/// src set: [`img_fallback_src`], SR714). So in standards mode a SIZED img with a non-empty alt is inline text, its size dropped (AdjustHostStyle).
pub fn img_fallback(
    alt: Option<&str>,
    title: Option<&str>,
    state: ImgState,
    w: Option<Option<f32>>,
    h: Option<Option<f32>>,
    aspect: bool,
    quirks: bool,
) -> ImgFallback {
    if state != ImgState::Failed {
        return ImgFallback::None;
    }
    let text = alt.or(title).unwrap_or("");
    let dims = (w.is_some() && h.is_some()) || (aspect && (w.is_some() || h.is_some()));
    if dims && (quirks || alt.is_none_or(|a| a.is_empty())) {
        let small = h.flatten().is_some_and(|v| v < 18.0) || w.flatten().is_some_and(|v| v < 18.0);
        return ImgFallback::BoxedAlt { text: text.to_string(), frame: !small, icon: !small };
    }
    if text.is_empty() { ImgFallback::None } else { ImgFallback::InlineAlt(text.to_string()) }
}

/// AETHERIMGALT (SR681): [`img_fallback`] for the box `id` of `tree`: an `<img>` only (an image input keeps SR461's
/// `image_alt_label`), its state from [`Host::img_state`], each side from its width / height attribute else the
/// box's taffy style (CSS), the author aspect ratio, and the document's [`is_quirks`]. The ONE call the img sizing
/// rule (`img_alt_extent`) and the host's img paint both make.
pub fn img_fallback_of<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> ImgFallback {
    let Some(node) = tree.node_map.get(&id) else { return ImgFallback::None };
    if node.tag().as_deref() != Some("img") {
        return ImgFallback::None;
    }
    let state = H::img_state(node);
    if state != ImgState::Failed {
        return ImgFallback::None;
    }
    let style = tree.taffy.style(id).ok();
    let axis = |name: &str, d: Option<Dimension>| -> Option<Option<f32>> {
        match node.attr(name).and_then(|v| v.trim().parse::<f32>().ok()) {
            Some(px) => Some(Some(px)),
            None => d.filter(|d| !d.is_auto()).map(|d| d.into_option()),
        }
    };
    let w = axis("width", style.map(|s| s.size.width));
    let h = axis("height", style.map(|s| s.size.height));
    let aspect = style.is_some_and(|s| s.aspect_ratio.is_some());
    let (alt, title) = (node.attr("alt"), node.attr("title"));
    img_fallback_src(alt.as_deref(), title.as_deref(), node.attr("src").is_some_and(|s| !s.is_empty()), state, w, h, aspect, is_quirks(node))
}

/// AETHERIMGALT (SR681): an InlineAlt img's box: its alt text (text-transformed as a text leaf is) in the element's
/// own run, the img node's measured text run (AETHERIMGALTINLINEWRAP SR707: `run_pass`'s text branch measures it by
/// `measure_text_run` at the width taffy settles, capped at the containing block by `img_alt_cap`, so it wraps); None
/// for every other img (today's sizing).
fn img_alt_extent<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, run: &TextRun) -> Option<TextRun> {
    match img_fallback_of(tree, id) {
        ImgFallback::InlineAlt(alt) => {
            let text = H::transform_text(&alt, run.text_transform);
            Some(TextRun { text, ..run.clone() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod img_alt_kat {
    use super::{img_fallback, ImgFallback, ImgState};

    /// Unsized, failed, non-empty alt: inline text; a loading image: nothing yet.
    #[test]
    fn imgalt_inline_and_pending_kat() {
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Failed, None, None, false, false), ImgFallback::InlineAlt("Logo".into()));
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Pending, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Loaded, Some(Some(200.0)), Some(Some(100.0)), false, true), ImgFallback::None);
    }

    /// Standards mode drops a sized img with a non-empty alt to inline text; quirks mode boxes it.
    #[test]
    fn imgalt_sized_standards_vs_quirks_kat() {
        let (w, h) = (Some(Some(200.0)), Some(Some(100.0)));
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Failed, w, h, false, false), ImgFallback::InlineAlt("Logo".into()));
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Failed, w, h, false, true), ImgFallback::BoxedAlt { text: "Logo".into(), frame: true, icon: true });
        // One side and an aspect ratio count as sized.
        assert_eq!(img_fallback(None, Some("T"), ImgState::Failed, w, None, true, false), ImgFallback::BoxedAlt { text: "T".into(), frame: true, icon: true });
        // One side alone does not.
        assert_eq!(img_fallback(None, Some("T"), ImgState::Failed, w, None, false, false), ImgFallback::InlineAlt("T".into()));
    }

    /// Empty / missing alt: the title (alt missing only) in a box when sized; nothing when unsized and textless;
    /// a fixed side under 18 px drops the frame.
    #[test]
    fn imgalt_empty_alt_and_small_kat() {
        let (w, h) = (Some(Some(200.0)), Some(Some(100.0)));
        assert_eq!(img_fallback(Some(""), Some("T"), ImgState::Failed, w, h, false, false), ImgFallback::BoxedAlt { text: "".into(), frame: true, icon: true });
        assert_eq!(img_fallback(None, Some("T"), ImgState::Failed, w, h, false, false), ImgFallback::BoxedAlt { text: "T".into(), frame: true, icon: true });
        assert_eq!(img_fallback(Some(""), None, ImgState::Failed, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback(None, None, ImgState::Failed, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback(None, None, ImgState::Failed, Some(Some(16.0)), h, false, false), ImgFallback::BoxedAlt { text: "".into(), frame: false, icon: false });
        // A percentage side is set but not fixed: never "small".
        assert_eq!(img_fallback(None, None, ImgState::Failed, Some(None), Some(Some(10.0)), false, false), ImgFallback::BoxedAlt { text: "".into(), frame: false, icon: false });
        assert_eq!(img_fallback(None, None, ImgState::Failed, Some(None), Some(None), false, false), ImgFallback::BoxedAlt { text: "".into(), frame: true, icon: true });
    }
}

// ---- AETHERFILECHOSEN (LEDGER SR682): a file input's status text from its value (named tail block) ----

/// AETHERFILECHOSEN (SR682): the status text a file input shows after its Choose-File button (Chromium's
/// LayoutFileUploadControl / FileInputType status): `"N files"` when `multiple` and `count` > 1 files are chosen, else the
/// chosen file's name (the basename after the last `\` or `/`, so `C:\fakepath\report.pdf` shows `report.pdf`), else
/// `file_label`'s "No file chosen" (an absent or empty value, an empty basename, or `count` 0). The ONE rule
/// `control_intrinsic`'s file arm sizes the box by and both rings paint (render `paint_file_color`, AETHER.ELF
/// `file_color`). Chromium ignores a file input's `value` attribute; with no picker the attribute is the stand-in source,
/// one name (callers pass `count` 1), until a picker or the JS FileList feeds the status (AETHER-FILEPICKER,
/// AETHER-FILECHOSEN-JSFILES owed).
pub fn file_status<'a>(value: Option<&'a str>, multiple: bool, count: usize) -> alloc::borrow::Cow<'a, str> {
    use alloc::borrow::Cow;
    if multiple && count > 1 {
        return Cow::Owned(alloc::format!("{count} files"));
    }
    let name = value.map(|v| v.rsplit(|c: char| c == '\\' || c == '/').next().unwrap_or(v)).unwrap_or("");
    if name.is_empty() || count == 0 {
        Cow::Borrowed(file_label(multiple).1)
    } else {
        Cow::Borrowed(name)
    }
}

// ---- AETHERCAPTIONCSSOM (LEDGER SR686): caption-side's used value, top captions first, the centring mark (named tail block) ----

/// AETHERCAPTIONCSSOM (SR686): a box's used caption-side, true for bottom: the first `PaintStyle::caption_side` specified
/// on the box itself or a box ancestor (align= under style="" under the author cascade; the property inherits), top
/// when none is. The ONE walk `caption_side_order` and the host's `getComputedStyle` read.
pub fn caption_side_used<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    let mut cur = Some(id);
    while let Some(b) = cur {
        if let Some(side) = tree.paint_map.get(&b).and_then(|p| p.caption_side) {
            return side;
        }
        cur = tree.taffy.parent(b);
    }
    false
}

/// AETHERCAPTIONCSSOM (SR686): a table's children as CSS 2.2 §17.4 places its captions: the top captions, the other
/// children (in their order), the bottom captions. The captions keep their DOM order (their rank among the table
/// node's own children), so a re-fold of a tree an earlier fold already reordered (anim's `apply_specs`) puts a caption
/// whose side changed back where Chromium has it.
fn caption_sides_around<H: Host>(tree: &LayoutTree<H>, table: taffy::NodeId, mut caps: Vec<taffy::NodeId>, rest: Vec<taffy::NodeId>) -> Vec<taffy::NodeId> {
    if let Some(t) = tree.node_map.get(&table) {
        let dom = t.children();
        let rank = |c: &taffy::NodeId| tree.node_map.get(c).and_then(|n| dom.iter().position(|d| d.same(n))).unwrap_or(usize::MAX);
        caps.sort_by_key(rank);
    }
    let (bottom, mut out): (Vec<taffy::NodeId>, Vec<taffy::NodeId>) = caps.into_iter().partition(|c| caption_side_used(tree, *c));
    out.extend(rest);
    out.extend(bottom);
    out
}

/// AETHERCAPTIONCSSOM (SR686): undoes the align-self `place_narrow_blocks` wrote on the last run, so the walk that
/// follows re-derives it from the text-align in force now (Chromium recomputes the centring on every style recalc):
/// a box still holding the value the rule wrote goes back to none; one whose align-self moved since (an author value)
/// keeps it. Every mark is dropped; the walk marks again what it writes.
fn rule_align_undo<H: Host>(tree: &mut LayoutTree<H>) {
    if tree.rule_align.is_empty() {
        return;
    }
    let marked: Vec<(taffy::NodeId, taffy::style::AlignSelf)> = tree.rule_align.iter().map(|(k, v)| (*k, *v)).collect();
    tree.rule_align.clear();
    for (k, wrote) in marked {
        let Ok(st) = tree.taffy.style(k) else { continue };
        if st.align_self != Some(wrote) {
            continue;
        }
        let mut st = st.clone();
        st.align_self = None;
        let _ = tree.taffy.set_style(k, st);
    }
}

// ---- AETHERIMAGEINPUTFACE (LEDGER SR701): the column's direction before pass 1 (named tail block) ----------------

/// AETHERIMAGEINPUTFACE (SR701): whether box `id`'s used `direction` is rtl, by the precedence pass 1 resolves `mode.rtl`
/// with (an author / style="" `direction` on `PaintStyle::rtl`, else `default_rtl`'s `dir` attribute, else the parent
/// box's), read before pass 1 runs so `place_narrow_blocks` can keep a narrow block at an rtl column's inline start (the
/// right edge, CSS 2.2 §10.3.3; taffy's START is always the physical left). A `dir` counts as set when `default_rtl`
/// ignores the inherited value; anonymous boxes and text pass through to the parent.
pub fn is_rtl<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    let mut cur = Some(id);
    while let Some(b) = cur {
        if let Some(r) = tree.paint_map.get(&b).and_then(|p| p.rtl) {
            return r;
        }
        if let Some(n) = tree.node_map.get(&b).filter(|_| !tree.paint_map.get(&b).is_some_and(|p| p.inherits(crate::paint::INHERIT_DIRECTION))) { // AETHERCSSWIDEINHERITEDREST (SR831): or_tag's bit as a filter (an explicit `direction: inherit` box's `dir` does not count: walk on to the parent)
            let own = default_rtl(n, false);
            if own == default_rtl(n, true) {
                return own;
            }
        }
        cur = tree.taffy.parent(b);
    }
    false
}

// ---- AETHERIMGBROKENICON (LEDGER SR702): the broken-image icon, one rect list both rings paint (named tail block) ----

/// AETHERIMGBROKENICON (SR702): one opaque rect of [`BROKEN_ICON`] in the icon's own 16x16 space (x, y its top-left,
/// w x h its size, `fill` its colour). Both rings fill these in order (a later rect overdraws an earlier one) through
/// their own rect primitive; neither has a line primitive, so the glyph is rects only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconRect {
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
    pub fill: (u8, u8, u8),
}

const ICON_GREY: (u8, u8, u8) = (0x80, 0x80, 0x80);
const ICON_WHITE: (u8, u8, u8) = (0xff, 0xff, 0xff);

const fn icon_rect(x: u8, y: u8, w: u8, h: u8, fill: (u8, u8, u8)) -> IconRect {
    IconRect { x, y, w, h, fill }
}

/// AETHERIMGBROKENICON (SR702): Chromium's broken-image icon (IDR_BROKENIMAGE) as ONE vector description, drawn by
/// the host's `paint_img_alt` and AETHER.ELF's `image_alt` at the alt container's padding-box corner plus 1 (the
/// content box plus 2, 2) when `ImgFallback::BoxedAlt::icon`: a 12x14 white page (x 1..12, y 1..14) outlined in #808080 with a 4px
/// folded top-right corner, torn across its lower half by a 2-riser staircase with a 1px gap (the lower piece 2px
/// lower), and a #3A8EE6 / #65B35B square as the picture hint. No bitmap, no dependency.
pub const BROKEN_ICON: &[IconRect] = &[
    // white fill: the upper piece, the fold flap, the lower piece
    icon_rect(2, 2, 6, 7, ICON_WHITE),
    icon_rect(8, 6, 4, 1, ICON_WHITE),
    icon_rect(9, 3, 1, 1, ICON_WHITE),
    icon_rect(9, 4, 2, 1, ICON_WHITE),
    icon_rect(2, 12, 10, 2, ICON_WHITE),
    icon_rect(5, 11, 7, 1, ICON_WHITE),
    icon_rect(9, 10, 3, 1, ICON_WHITE),
    // upper piece outline: top, left, the fold (vertical, horizontal, diagonal), right, the tear staircase
    icon_rect(1, 1, 8, 1, ICON_GREY),
    icon_rect(1, 1, 1, 9, ICON_GREY),
    icon_rect(8, 1, 1, 5, ICON_GREY),
    icon_rect(8, 5, 5, 1, ICON_GREY),
    icon_rect(9, 2, 1, 1, ICON_GREY),
    icon_rect(10, 3, 1, 1, ICON_GREY),
    icon_rect(11, 4, 1, 1, ICON_GREY),
    icon_rect(12, 5, 1, 3, ICON_GREY),
    icon_rect(1, 9, 4, 1, ICON_GREY),
    icon_rect(4, 8, 5, 1, ICON_GREY),
    icon_rect(8, 7, 5, 1, ICON_GREY),
    // lower piece outline: the tear staircase, left, bottom, right
    icon_rect(1, 11, 4, 1, ICON_GREY),
    icon_rect(4, 10, 5, 1, ICON_GREY),
    icon_rect(8, 9, 5, 1, ICON_GREY),
    icon_rect(1, 11, 1, 4, ICON_GREY),
    icon_rect(1, 14, 12, 1, ICON_GREY),
    icon_rect(12, 9, 1, 6, ICON_GREY),
    // the picture hint
    icon_rect(3, 3, 2, 2, (0x3a, 0x8e, 0xe6)),
    icon_rect(7, 12, 3, 2, (0x65, 0xb3, 0x5b)),
];

#[cfg(test)]
mod img_broken_icon_kat {
    use super::{img_fallback, ImgFallback, ImgState, BROKEN_ICON};

    /// The icon shows exactly when the frame does (Chromium's ImageSmallerThanAltImage, 16 + 2 px); inline alt has none.
    #[test]
    fn broken_icon_rule_kat() {
        let (w, h) = (Some(Some(200.0)), Some(Some(100.0)));
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Failed, w, h, false, true), ImgFallback::BoxedAlt { text: "Logo".into(), frame: true, icon: true });
        let s = Some(Some(10.0));
        assert_eq!(img_fallback(Some("Logo"), None, ImgState::Failed, s, s, false, true), ImgFallback::BoxedAlt { text: "Logo".into(), frame: false, icon: false });
        assert!(matches!(img_fallback(Some("Logo"), None, ImgState::Failed, None, None, false, false), ImgFallback::InlineAlt(_)));
        // A percentage side is never "small": icon as frame.
        assert_eq!(img_fallback(None, None, ImgState::Failed, Some(None), Some(None), false, false), ImgFallback::BoxedAlt { text: "".into(), frame: true, icon: true });
    }

    /// Every rect is non-empty and inside the 16x16 icon space; the pinned pixel (1, 5) is the page outline grey.
    #[test]
    fn broken_icon_bounds_kat() {
        for r in BROKEN_ICON {
            assert!(r.w > 0 && r.h > 0 && r.x as u32 + r.w as u32 <= 16 && r.y as u32 + r.h as u32 <= 16, "{r:?}");
        }
        let at = |x: u8, y: u8| BROKEN_ICON.iter().rev().find(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|r| r.fill);
        assert_eq!(at(1, 5), Some((128, 128, 128)));
        assert_eq!(at(0, 0), None);
    }
}

// ---- AETHERIMGALTINLINEWRAP (LEDGER SR707): an InlineAlt img's text wraps at its containing block (named tail block) ----

/// AETHERIMGALTINLINEWRAP (SR707): caps every in-flow inline-level InlineAlt img (an ELEMENT key of `text`: `resolve`
/// files text nodes and, through `img_alt_extent`, those imgs only) at its containing block: the content width of its
/// nearest ancestor that is not inline-level, less the img's own horizontal margins (and border / padding under
/// content-box sizing), as `max_size.width` (`img_alt_cap_of` meets an author value). taffy measures an inline item's
/// flex basis at max-content and never shrinks it (`flex_shrink` 0), so without the cap a long alt is one line as wide
/// as the viewport; with it the main size clamps and `run_pass` measures the run at that width, over lines. Returns
/// the saved values for `img_alt_uncap` (the `mc_saved` shape).
fn img_alt_cap<H: Host>(tree: &mut LayoutTree<H>, text: &NodeMap<TextRun>) -> Vec<(taffy::NodeId, LengthPercentageAuto)> {
    let mut saved = Vec::new();
    let alts = img_alt_ids(tree, text);
    for id in alts {
        let placed = tree.paint_map.get(&id).is_some_and(|p| matches!(p.position_kind, Some(2 | 3)) || p.float.is_some_and(|f| f != 0));
        if placed || !is_inline_level(tree, id) {
            continue;
        }
        let mut cb = tree.taffy.parent(id);
        while let Some(p) = cb {
            if !is_inline_level(tree, p) {
                break;
            }
            cb = tree.taffy.parent(p);
        }
        let Some(cb) = cb else { continue };
        let Ok(l) = tree.taffy.layout(cb) else { continue };
        let cw = l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right;
        let Ok(il) = tree.taffy.layout(id) else { continue };
        let Ok(st) = tree.taffy.style(id) else { continue };
        let mut own = il.margin.left + il.margin.right;
        if st.box_sizing == taffy::style::BoxSizing::ContentBox {
            own += il.border.left + il.border.right + il.padding.left + il.padding.right;
        }
        let Some(cap) = img_alt_cap_of(st.max_size.width, (cw - own).max(0.0)) else { continue };
        if cap == st.max_size.width {
            continue;
        }
        saved.push((id, st.max_size.width));
        let mut st = st.clone();
        st.max_size.width = cap;
        let _ = tree.taffy.set_style(id, st);
    }
    saved
}

/// AETHERIMGALTINLINEWRAP (SR707): the cap `img_alt_cap` writes over an author `max-width`: `auto` -> the containing
/// block's width `cw`; a px length -> the smaller of the two; anything else (a percentage, calc) -> None, the author's
/// value kept.
fn img_alt_cap_of(author: LengthPercentageAuto, cw: f32) -> Option<LengthPercentageAuto> {
    let raw = author.into_raw();
    if author == LengthPercentageAuto::auto() {
        Some(LengthPercentageAuto::length(cw))
    } else if raw.tag() == taffy::style::CompactLength::LENGTH_TAG {
        Some(LengthPercentageAuto::length(raw.value().min(cw)))
    } else {
        None
    }
}

/// AETHERIMGALTINLINEWRAP (SR707): puts back the `max-width`s `img_alt_cap` replaced, last saved first.
fn img_alt_uncap<H: Host>(tree: &mut LayoutTree<H>, saved: Vec<(taffy::NodeId, LengthPercentageAuto)>) {
    for (id, mw) in saved.into_iter().rev() {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.max_size.width = mw;
            let _ = tree.taffy.set_style(id, st);
        }
    }
}

#[cfg(test)]
mod img_alt_wrap_kat {
    use super::{img_alt_cap_of, measure_text_run, TextRun};
    use crate::prelude::*;
    use crate::{Adv, FontSel, Fonts};
    use taffy::style::LengthPercentageAuto;

    /// 8 px per char, ascent 12 / descent 4 / no gap: a 16 px line.
    pub(super) struct Mono;
    impl Fonts for Mono {
        fn has_face(&self, _sel: FontSel) -> bool {
            true
        }
        fn measure(&self, run: &str, _adv: &Adv) -> f32 {
            run.chars().count() as f32 * 8.0
        }
        fn line_metrics(&self, _sel: FontSel, _size: f32) -> (f32, f32, f32) {
            (12.0, 4.0, 0.0)
        }
        fn x_height(&self, _sel: FontSel, _size: f32) -> f32 {
            8.0
        }
    }

    fn run(text: &str) -> TextRun {
        TextRun { text: text.to_string(), font_size: 16.0, ..Default::default() }
    }

    /// A 20-word alt measured at a 120 px column is several lines no wider than it; at f32::MAX (and a short alt at
    /// 120 px) it is the one line SR681 sized.
    #[test]
    fn imgalt_wraps_at_the_column_kat() {
        let long = run("one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty");
        let (w, h) = measure_text_run(&long, 120.0, &Mono);
        assert!(w <= 120.0 && w > 0.0, "wrapped width {w}");
        assert!(h > 16.0 * 2.0, "several 16 px lines: {h}");
        let (_, h1) = measure_text_run(&long, f32::MAX, &Mono);
        assert_eq!(h1, 16.0, "unbounded: one line");
        assert_eq!(measure_text_run(&run("Logo"), 120.0, &Mono), (32.0, 16.0), "a short alt is unchanged");
    }

    /// The cap over an author max-width: auto -> the column, a length -> the smaller, a percentage -> kept.
    #[test]
    fn imgalt_cap_of_kat() {
        assert_eq!(img_alt_cap_of(LengthPercentageAuto::auto(), 120.0), Some(LengthPercentageAuto::length(120.0)));
        assert_eq!(img_alt_cap_of(LengthPercentageAuto::length(80.0), 120.0), Some(LengthPercentageAuto::length(80.0)));
        assert_eq!(img_alt_cap_of(LengthPercentageAuto::length(300.0), 120.0), Some(LengthPercentageAuto::length(120.0)));
        assert_eq!(img_alt_cap_of(LengthPercentageAuto::percent(0.5), 120.0), None);
    }
}

// ---- AETHERRTLBLOCKSTART (LEDGER SR711): an rtl column's narrow blocks at its inline start with no / start text-align (named tail block) ----

/// AETHERRTLBLOCKSTART (SR711): an rtl block container whose text-align is none or `start` (code 0) puts its in-flow
/// narrow blocks at its inline start, the RIGHT edge (CSS 2.2 §10.3.3: in rtl margin-left is the over-constrained one;
/// taffy's default START is always the physical left). The filter in `propagate_text_align` admits no such code (and
/// `Option::filter` never sees None), so this runs beside it: `place_narrow_blocks`' `_` arm gives END through `is_rtl`
/// and records the write in `rule_align`, which SR686's `rule_align_undo` clears before the next prepass. The column's
/// `justify_content` / `align_items` are never touched. AETHERTEXTALIGNCODES (SR724): code 4 (`text-align: left`) is
/// admitted (inline content only, so the blocks sit at the inline start); 7 (`align=left`, `-webkit-left`) is not.
fn rtl_start_blocks<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, effective: Option<u8>) {
    if !matches!(effective, None | Some(0) | Some(4) | Some(8)) {
        return;
    }
    let Ok(st) = tree.taffy.style(id).cloned() else { return };
    if (crate::collapse::is_block_container_pub(tree, id, &st) || cell_block_container(tree, id, &st)) && is_rtl(tree, id) {
        place_narrow_blocks(tree, id, 0);
    }
}

// ---- AETHERIMGALTICONONLY (LEDGER SR714): an unsized failed img with no alt and no title is the icon alone (named tail block) ----

/// AETHERIMGALTICONONLY (SR714): [`img_fallback`] with the one input it lacks, whether the `src` attribute is set and
/// non-empty (`src`, Chromium's `!SrcAttribute().empty()`; srcset does not count). html_image_fallback_helper.cc
/// ImageRepresentsNothing: with no alt attribute and no title (AltText null) an img whose src is set represents text,
/// so a failed one that is not treated as replaced shows the 16x16 broken-image icon ALONE (ShowBrokenImageIcon, margin
/// 0, no border or padding on the container): `BoxedAlt { text: "", frame: false, icon: true }`, sized by
/// [`img_icon_box`]. alt="" (src set or not) and alt absent with no src still represent nothing. `img_fallback` returns
/// `None` for a failed img with alt and title both absent only on its not-replaced path, so this refines that one arm.
#[allow(clippy::too_many_arguments)]
pub fn img_fallback_src(
    alt: Option<&str>,
    title: Option<&str>,
    src: bool,
    state: ImgState,
    w: Option<Option<f32>>,
    h: Option<Option<f32>>,
    aspect: bool,
    quirks: bool,
) -> ImgFallback {
    match img_fallback(alt, title, state, w, h, aspect, quirks) {
        ImgFallback::None if state == ImgState::Failed && src && alt.is_none() && title.is_none() => {
            ImgFallback::BoxedAlt { text: String::new(), frame: false, icon: true }
        }
        f => f,
    }
}

/// AETHERIMGALTICONONLY (SR714): the img sizing arm's (width, height) for box `id`: 16 x 16 (the fallback icon's own
/// width / height attributes in Chromium's shadow tree) for the icon-only box [`img_fallback_src`] gives (SR702 sets
/// `icon` with `frame`, so `icon && !frame` is that box alone), else the attribute / intrinsic `w`, `h` unchanged.
fn img_icon_box<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, w: Option<f32>, h: Option<f32>) -> (Option<f32>, Option<f32>) {
    match img_fallback_of(tree, id) {
        ImgFallback::BoxedAlt { text, frame: false, icon: true } if text.is_empty() => (Some(16.0), Some(16.0)),
        _ => (w, h),
    }
}

#[cfg(test)]
mod img_icon_only_kat {
    use super::{img_fallback_src, ImgFallback, ImgState};

    /// No alt, no title, src set, not replaced: the icon alone; alt="" or no src: nothing; sized: SR702's framed icon.
    #[test]
    fn img_icon_only_rule_kat() {
        let icon = ImgFallback::BoxedAlt { text: "".into(), frame: false, icon: true };
        let f = ImgState::Failed;
        assert_eq!(img_fallback_src(None, None, true, f, None, None, false, false), icon);
        // One side alone is still unsized (AdjustHostStyle drops it for an inline host).
        assert_eq!(img_fallback_src(None, None, true, f, Some(Some(100.0)), None, false, false), icon);
        assert_eq!(img_fallback_src(Some(""), None, true, f, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback_src(Some(""), None, false, f, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback_src(None, None, false, f, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback_src(None, None, true, ImgState::Pending, None, None, false, false), ImgFallback::None);
        assert_eq!(img_fallback_src(None, None, true, ImgState::Loaded, None, None, false, false), ImgFallback::None);
        let (w, h) = (Some(Some(200.0)), Some(Some(100.0)));
        assert_eq!(img_fallback_src(None, None, true, f, w, h, false, false), ImgFallback::BoxedAlt { text: "".into(), frame: true, icon: true });
        assert_eq!(img_fallback_src(None, Some("T"), true, f, None, None, false, false), ImgFallback::InlineAlt("T".into()));
        assert_eq!(img_fallback_src(Some("Logo"), None, true, f, None, None, false, false), ImgFallback::InlineAlt("Logo".into()));
    }
}

// ---- AETHERIMGALTINLINEICON (LEDGER SR726): the broken-image icon before inline alt text (named tail block) ----

/// AETHERIMGALTINLINEICON (SR726): how far an InlineAlt img's FIRST line of alt text starts after its inline start:
/// Chromium's HTMLImageFallbackHelper puts the 16x16 broken-image icon (`width=16 height=16`, inline `margin: 0px`,
/// ShowBrokenImageIcon's `float: left` flow-root) before the #alttext span, and the represents-text container carries no
/// border or padding, so the text flows past a 16 px float. Both rings paint [`BROKEN_ICON`] there (SR702's helpers).
pub const INLINE_ICON_ADVANCE: f32 = 16.0;

/// AETHERIMGALTINLINEICON (SR726): `id` is an InlineAlt img: an ELEMENT key of the text map (`resolve` files text
/// nodes and, through `img_alt_extent`, those imgs only; SR707's rule).
fn is_img_alt<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> bool {
    tree.node_map.get(&id).is_some_and(|n| n.is_element())
}

/// AETHERIMGALTINLINEICON (SR726): every InlineAlt img among the keys of `text` ([`is_img_alt`]).
fn img_alt_ids<H: Host>(tree: &LayoutTree<H>, text: &NodeMap<TextRun>) -> Vec<taffy::NodeId> {
    text.keys().copied().filter(|&id| is_img_alt(tree, id)).collect()
}

/// AETHERIMGALTINLINEICON (SR726): an InlineAlt img's (width, height): `measure_text_run` with the icon on the first
/// line, the breaker's own `start_x` (the line already holds [`INLINE_ICON_ADVANCE`] px; `Line.width` excludes it, the
/// next line starts at 0), so the widest line is the first line + the advance or a later line, and the box (icon
/// included) stays inside the width SR707's `img_alt_cap` gives. Every line beside the 16 px float is indented, not only
/// the first ([`icon_indents`], AETHERIMGALTINLINEICONFLOAT SR779: a line under 16 px tall indents line 2 too). A run with no
/// face keeps `measure_text_run`'s rule (SR412); the box is at least [`INLINE_ICON_ADVANCE`] tall (AETHERIMGALTINLINEICONFLOATCLEAR SR795: the float's bottom, below the last line).
fn img_alt_measure<F: Fonts + ?Sized>(run: &TextRun, max_width: f32, fonts: &F) -> (f32, f32) {
    if !fonts.has_face(run.sel()) {
        return measure_text_run(run, max_width, fonts);
    }
    let mut mode = run.mode;
    if run.nowrap && mode.white_space == 0 {
        mode.white_space = 1;
    }
    let n = icon_indents(fonts.line_height(run.sel(), run.font_size, run.line_height)); let lines = fonts.break_lines(&run.text, &mode, &run.advancer(), max_width, INLINE_ICON_ADVANCE, n, false);
    let widest = lines.iter().enumerate().map(|(i, l)| if i < n { l.width + INLINE_ICON_ADVANCE } else { l.width }).fold(0.0f32, f32::max);
    let lh = fonts.line_height(run.sel(), run.font_size, run.line_height);
    (widest, (lines.len().max(1) as f32 * lh).max(INLINE_ICON_ADVANCE)) // AETHERIMGALTINLINEICONFLOATCLEAR (SR795): the 16 px float's bottom
}

#[cfg(test)]
mod img_alt_inline_icon_kat {
    use super::img_alt_wrap_kat::Mono;
    use super::{img_alt_measure, measure_text_run, TextRun, INLINE_ICON_ADVANCE};
    use crate::prelude::*;
    use crate::{Adv, Fonts, TextMode};

    fn run(text: &str) -> TextRun {
        TextRun { text: text.to_string(), font_size: 16.0, ..Default::default() }
    }

    /// The icon's 16 px before the alt: "Hello" (5 x 8 px on SR707's `Mono`) is 40 + 16 wide, one 16 px line; unbounded,
    /// a long alt is its one line + 16; at a 120 px column the first line holds the icon and every line fits; the
    /// min-content width is the first word + 16 or the widest later word.
    #[test]
    fn img_alt_inline_icon_kat() {
        assert_eq!(INLINE_ICON_ADVANCE, 16.0);
        assert_eq!(img_alt_measure(&run("Hello"), f32::MAX, &Mono), (40.0 + 16.0, 16.0), "one line, the icon before it");
        assert_eq!(img_alt_measure(&run("Hello"), 120.0, &Mono), (56.0, 16.0), "a short alt in a column");
        let text = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        let long = run(text);
        let (wm, hm) = img_alt_measure(&long, f32::MAX, &Mono);
        assert_eq!((wm, hm), (measure_text_run(&long, f32::MAX, &Mono).0 + 16.0, 16.0), "unbounded: one line + the icon");
        let (w, h) = img_alt_measure(&long, 120.0, &Mono);
        assert!(w <= 120.0 && w > 16.0, "the box with the icon fits the column: {w}");
        let lines = Mono.break_lines(text, &TextMode::default(), &Adv::new(long.sel(), 16.0, 0.0), 120.0, INLINE_ICON_ADVANCE, 1, false);
        assert!(lines.len() > 2 && lines[0].width + 16.0 <= 120.0, "line 1 shares the column with the icon");
        assert!(lines[1..].iter().all(|l| l.width <= 120.0), "later lines use the whole column");
        assert_eq!(h, lines.len() as f32 * 16.0, "the height is the lines");
        assert!(h >= measure_text_run(&long, 120.0, &Mono).1, "the indent never takes a line away");
        assert_eq!(img_alt_measure(&run("seventeen one"), 0.0, &Mono).0, 72.0 + 16.0, "min-content: the first word + the icon");
        assert_eq!(img_alt_measure(&run("one seventeen"), 0.0, &Mono).0, 72.0, "min-content: a wider later word");
    }
}

// ---- AETHERIMGALTINLINEICONFLOAT (LEDGER SR779): the inline alt's icon is a 16 px float beside every line it spans (named tail block) ----

/// AETHERIMGALTINLINEICONFLOAT (SR779): how many lines of an InlineAlt img's alt text sit beside the broken-image icon
/// and so start [`INLINE_ICON_ADVANCE`] px in: Chromium's HTMLImageFallbackHelper floats the 16x16 icon (`float: left`
/// for ltr, `right` otherwise, margin 0) and a float shortens every line box whose top is above its bottom, so at a
/// `line_height` under 16 px line 2 is indented too: ceil(16 / line_height), at least 1 (1 for a zero, negative or NaN
/// height). The measure (`img_alt_measure`) and both rings' paints (host `draw_text_from`, AETHER.ELF `image_alt_lines`)
/// read this ONE count from their line height; in rtl the icon sits at the box's right edge and the same lines END
/// 16 px early (their x is unchanged).
pub fn icon_indents(line_height: f32) -> usize {
    if line_height > 0.0 {
        ((INLINE_ICON_ADVANCE / line_height).ceil() as usize).max(1)
    } else {
        1
    }
}

#[cfg(test)]
mod img_alt_inline_icon_float_kat {
    use super::img_alt_wrap_kat::Mono;
    use super::{icon_indents, img_alt_measure, TextRun, INLINE_ICON_ADVANCE};
    use crate::prelude::*;
    use crate::{Adv, Fonts, TextMode};

    /// A 16 px Mono run (8 px per char) on a `lh` px line (`line_height` -lh: px).
    fn run(text: &str, lh: f32) -> TextRun {
        TextRun { text: text.to_string(), font_size: 16.0, line_height: -lh, ..Default::default() }
    }

    /// The float's line count, the breaker's `first_n` and the measured box: at a 12 px line two lines start after the
    /// icon (the third uses the whole column), at 16 px one (SR726's rule unchanged).
    #[test]
    fn img_alt_inline_icon_float_kat() {
        assert_eq!(icon_indents(12.0), 2);
        assert_eq!(icon_indents(16.0), 1);
        assert_eq!(icon_indents(20.0), 1);
        assert_eq!(icon_indents(8.0), 2);
        assert_eq!(icon_indents(15.9), 2);
        assert_eq!(icon_indents(0.0), 1);
        let text = "aaaa bbbb cccc dddd eeee";
        let adv = Adv::new(run(text, 12.0).sel(), 16.0, 0.0);
        let two = Mono.break_lines(text, &TextMode::default(), &adv, 80.0, INLINE_ICON_ADVANCE, 2, false);
        let texts: Vec<&str> = two.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["aaaa", "bbbb", "cccc dddd", "eeee"], "lines 1 and 2 beside the icon, line 3 the whole column");
        assert!(two[..2].iter().all(|l| l.width + INLINE_ICON_ADVANCE <= 80.0), "the indented lines fit beside the icon");
        let one = Mono.break_lines(text, &TextMode::default(), &adv, 80.0, INLINE_ICON_ADVANCE, 1, false);
        let texts: Vec<&str> = one.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["aaaa", "bbbb cccc", "dddd eeee"], "first_n 1 is SR726's first-line-only rule");
        assert_eq!(Mono.break_lines(text, &TextMode::default(), &adv, 80.0, INLINE_ICON_ADVANCE, 0, false), one, "first_n 0 holds line 1 as 1 does");
        assert_eq!(img_alt_measure(&run(text, 12.0), 80.0, &Mono), (72.0, 4.0 * 12.0), "12 px lines: widest is line 3, four lines");
        assert_eq!(img_alt_measure(&run(text, 16.0), 80.0, &Mono), (72.0, 3.0 * 16.0), "16 px lines: line 1 only, three lines");
        assert_eq!(img_alt_measure(&run("seventeen one", 12.0), 0.0, &Mono).0, 72.0 + 16.0, "min-content: the first word + the icon");
        assert_eq!(img_alt_measure(&run("one seventeen", 12.0), 0.0, &Mono).0, 72.0 + 16.0, "min-content at 12 px: line 2 is beside the icon too");
        assert_eq!(img_alt_measure(&run("one seventeen", 16.0), 0.0, &Mono).0, 72.0, "min-content at 16 px: line 2 uses the whole column");
    }
}

// ---- AETHERIMGALTINLINEICONFLOATCLEAR (LEDGER SR795): the inline alt's box clears its 16 px icon float (named tail block) ----

#[cfg(test)]
mod img_alt_inline_icon_float_clear_kat {
    use super::img_alt_wrap_kat::Mono;
    use super::{img_alt_measure, TextRun};
    use crate::prelude::*;

    /// A 16 px Mono run (8 px per char) on a `lh` px line (`line_height` -lh: px).
    fn run(text: &str, lh: f32) -> TextRun {
        TextRun { text: text.to_string(), font_size: 16.0, line_height: -lh, ..Default::default() }
    }

    /// AETHERIMGALTINLINEICONFLOATCLEAR (SR795): Chromium's 16x16 icon is a float its container contains, so a one-line
    /// alt on a line under 16 px is a 16 px box (the float's bottom below the last line); 16 px and taller lines keep
    /// lines x line height, and two 12 px lines (24 > 16) are unchanged.
    #[test]
    fn img_alt_inline_icon_float_clear_kat() {
        for lh in [12.0, 14.0, 15.9, 16.0] {
            assert_eq!(img_alt_measure(&run("Hello", lh), 120.0, &Mono), (40.0 + 16.0, 16.0), "one line at {lh} px: the box clears the icon");
        }
        assert_eq!(img_alt_measure(&run("Hello", 20.0), 120.0, &Mono), (56.0, 20.0), "a 20 px line is taller than the icon");
        assert_eq!(img_alt_measure(&run("aaaa bbbb", 12.0), 80.0, &Mono), (48.0, 24.0), "two 12 px lines beside the icon: 24 > 16 unchanged");
        let long = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        assert_eq!(img_alt_measure(&run(long, 12.0), f32::MAX, &Mono).1, 16.0, "unbounded at 12 px: one line, the icon's 16 px");


    }
}

// ---- AETHERCENTERRESTYLEITEMS (LEDGER SR782): the rule's container alignment undone on a restyle (named tail block) ----

/// AETHERCENTERRESTYLEITEMS (SR782): undoes the container alignment `propagate_text_align` wrote on the last run (a
/// row's `justify_content`, a column's `align_items`, each written only over NORMAL), so the walk that follows
/// re-derives it from the text-align in force now: a field still holding the value the rule wrote goes back to NORMAL
/// (the value the rule's guard saw); one that moved since (an author value) keeps it. Every mark is dropped; the walk
/// marks again what it writes. Its own fn beside SR686's `rule_align_undo`, which returns early on an empty
/// `rule_align` (a row cell carries a justify mark and no align-self mark).
fn rule_items_undo<H: Host>(tree: &mut LayoutTree<H>) {
    if tree.rule_items.is_empty() {
        return;
    }
    let marked = core::mem::take(&mut tree.rule_items);
    for (&k, &(ai, jc)) in marked.iter() {
        let Ok(st) = tree.taffy.style(k) else { continue };
        let mut st = st.clone();
        let mut changed = false;
        if ai.is_some_and(|a| st.align_items == a) {
            st.align_items = taffy::style::AlignItems::NORMAL;
            changed = true;
        }
        if jc.is_some_and(|j| st.justify_content == j) {
            st.justify_content = taffy::style::JustifyContent::NORMAL;
            changed = true;
        }
        if changed {
            let _ = tree.taffy.set_style(k, st);
        }
    }
}

/// AETHERCENTERRESTYLEITEMS (SR782): an author fold (`apply_specs`) that rewrote a field the rule marked on box `id`
/// drops that field's mark, so `rule_items_undo` never resets an author value equal to the rule's. align_items is
/// rewritten when the spec makes a flex container (`fold_into` resets it to the author value or NORMAL) or sets
/// align-items on a row box (`fold_into`'s landing condition; on a column block it does not land, so the mark stays);
/// justify-content always lands. `st` is the folded style.
fn rule_items_drop<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, spec: &SpecifiedStyle<H>, st: &Style) {
    let Some(m) = tree.rule_items.get_mut(&id) else { return };
    let row = matches!(st.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
    if spec.flex_container == Some(true) || (spec.align_items.is_some() && row) {
        m.0 = None;
    }
    if spec.justify.is_some() {
        m.1 = None;
    }
    if m.0.is_none() && m.1.is_none() {
        tree.rule_items.remove(&id);
}
}

// ---- AETHERCSSWIDENONINHERITEDINHERIT (LEDGER SR1007): inherit on a non-inherited property takes the parent's resolved value (named tail block) ----

/// AETHERCSSWIDENONINHERITEDINHERIT (SR1007): css-cascade-4 §7.3.2: each box whose cascaded style explicitly inherits a
/// non-inherited family (`SpecifiedStyle::inherits_box`) takes its parent's RESOLVED value: the parent's taffy style
/// and paint after `apply_specs`' fold, its UA tag defaults included. Shallowest boxes first, so a chained inherit
/// reads a parent already resolved; the parent is the nearest ancestor box that is an element (anonymous wrappers
/// are skipped). The values go through [`inherit_box`]'s patch, folded as any spec (`fold_into`, `merge_paint`); an
/// inherited `position` joins `apply_specs`' static-position fallback. `computed_report` reads the result.
fn inherit_box_pass<H: Host>(tree: &mut LayoutTree<H>, specs: &[(taffy::NodeId, Rc<SpecifiedStyle<H>>)], abs_nodes: &mut BTreeSet<u64>) {
    let beside: NodeMap<(usize, taffy::NodeId)> = tree.flat.iter().enumerate().map(|(i, &(k, up))| (k, (i, up))).collect(); // AETHERDEEP (SR10595)
    let mut todo: Vec<((usize, usize), taffy::NodeId, &SpecifiedStyle<H>)> = Vec::new();
    for (id, spec) in specs {
        if spec.inherits_box() == 0 {
            continue;
        }
        if let Some(&(i, _)) = beside.get(id) {
            todo.push(((usize::MAX, i), *id, &**spec));
            continue;
        }
        let mut depth = 0;
        let mut cur = *id;
        while let Some(p) = tree.taffy.parent(cur) {
            depth += 1;
            cur = p;
        }
        todo.push(((depth, 0), *id, &**spec));
    }
    todo.sort_by_key(|t| t.0);
    for (_, id, spec) in todo {
        let mut parent = beside.get(&id).map(|&(_, up)| up).or_else(|| tree.taffy.parent(id));
        while let Some(p) = parent {
            if tree.node_map.get(&p).is_some_and(|n| n.is_element()) {
                break;
            }
            parent = tree.taffy.parent(p);
        }
        let Some(parent) = parent else { continue };
        let (Ok(parent_style), Ok(child_style)) = (tree.taffy.style(parent).cloned(), tree.taffy.style(id).cloned()) else { continue };
        let parent_paint = tree.paint_map.get(&parent).cloned().unwrap_or_default();
        let patch = inherit_box(spec, &parent_style, &parent_paint, is_inline_level(tree, parent), tree.node_map.get(&parent)); // SR1189: the parent's node for the tag roads
        let mut child_style = child_style;
        patch.fold_into(&mut child_style);
        let _ = tree.taffy.set_style(id, child_style);
        css::merge_paint(tree.paint_map.entry(id).or_default(), &patch.paint);
        match patch.position {
            Some(Position::Absolute) => {
                abs_nodes.insert(u64::from(id));
            }
            Some(Position::Relative) => {
                abs_nodes.remove(&u64::from(id));
            }
            _ => {}
        }
    }
}

/// AETHERCSSWIDENONINHERITEDINHERIT (SR1007): the patch that gives `child` its parent's resolved value for each family
/// it explicitly inherits, ONE line per family. Display keeps the child's own flex-direction / -wrap / align-items for
/// `fold_into`; a parent with no border is `border: none`, one with no background colour is transparent.
fn inherit_box<H: Host>(child: &SpecifiedStyle<H>, ps: &Style, pp: &PaintStyle<H>, inline_parent: bool, pn: Option<&H::Node>) -> SpecifiedStyle<H> {
    let bits = child.inherits_box();
    let mut p = SpecifiedStyle::<H>::default();
    let (margin, padding) = ([ps.margin.top, ps.margin.right, ps.margin.bottom, ps.margin.left], [ps.padding.top, ps.padding.right, ps.padding.bottom, ps.padding.left]);
    for i in 0..4 {
        if bits & (1 << i) != 0 { p.margin[i] = Some(margin[i]); }
        if bits & (16 << i) != 0 { p.padding[i] = Some(padding[i]); }
    }
    if bits & css::INHERIT_BOX_DISPLAY != 0 {
        (p.display, p.flex_container, p.flex_direction, p.flex_wrap, p.align_items) = (Some(ps.display), pp.flex_container, child.flex_direction, child.flex_wrap, child.align_items);
        (p.paint.flex_container, p.paint.display_kind, p.paint.list_item) = (pp.flex_container, Some(pp.display_kind.unwrap_or(if inline_parent { 0 } else { 1 })), Some(pp.list_item == Some(true))); p.paint.flow_root = pp.flow_root; // AETHERFLOATBFC (SR1292)
    }
    if bits & css::INHERIT_BOX_WIDTH != 0 { (p.width, p.paint.has_width) = (Some(ps.size.width), pp.has_width); }
    if bits & css::INHERIT_BOX_HEIGHT != 0 { p.height = Some(ps.size.height); }
    if bits & css::INHERIT_BOX_POSITION != 0 { (p.position, p.paint.position_kind) = (Some(ps.position), Some(pp.position_kind.unwrap_or(0))); }
    if bits & css::INHERIT_BOX_BORDER != 0 {
        (p.paint.border, p.paint.border_width, p.paint.border_style, p.paint.border_alpha) = (Some(pp.border.unwrap_or([None; 4])), pp.border_width, pp.border_style, pp.border_alpha);
    }
    if bits & css::INHERIT_BOX_BACKGROUND_COLOR != 0 {
        (p.paint.background, p.paint.bg_alpha) = (pp.background, pp.bg_alpha.or(pp.background.is_none().then_some(0.0)));
    }
    let ptag = pn.and_then(|n| n.tag()).unwrap_or_default(); // SR1189: the parent's own line set / unicode-bidi as render computes it (its declared value, else its tag road)
    if bits & css::INHERIT_BOX_DECO_LINE != 0 {
        (p.paint.underline, p.paint.line_through, p.paint.overline) = (Some(pp.underline.unwrap_or_else(|| pn.is_some_and(|n| ua_underline_style(&ptag, n).is_some()))), Some(pp.line_through.unwrap_or_else(|| default_line_through(&ptag, false))), Some(pp.overline.unwrap_or(false)));
    }
    if bits & css::INHERIT_BOX_UNICODE_BIDI != 0 { p.paint.unicode_bidi = Some(pn.map_or(pp.unicode_bidi.unwrap_or(0), |n| unicode_bidi_tag(&ptag, pp.unicode_bidi, n))); } // SR1160's one table (own value first), composed at the fold
    p
}

// ---- AETHERCSSWIDECOLORCONTROLSDARK (LEDGER SR1031): the ONE table of UA control / canvas colours, a light and a dark row (named tail block) ----

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the UA colours the control painters and the canvas fill read, per colour
/// scheme (css-color-adjust-1 §2.1; Chromium's html.css `-internal-light-dark` pairs): `face` ButtonFace (a push
/// button's UA background, [`BUTTON_FACE`] the light row's), `frame` the 1px control-theme frame, `field` Field (a
/// text field / textarea / select's background: the light road paints none, the canvas white showing through),
/// `ink` ButtonText / FieldText, `canvas` Canvas (the root's canvas fill), `canvastext` CanvasText (the root's ink).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UaColours {
    pub face: (u8, u8, u8),
    pub frame: (u8, u8, u8),
    pub field: (u8, u8, u8),
    pub ink: (u8, u8, u8),
    pub canvas: (u8, u8, u8),
    pub canvastext: (u8, u8, u8),
}

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the light row: the constants the painters read before this arc.
pub const UA_LIGHT: UaColours = UaColours {
    face: (239, 239, 239),
    frame: (118, 118, 118),
    field: (255, 255, 255),
    ink: (0, 0, 0),
    canvas: (255, 255, 255),
    canvastext: (0, 0, 0),
};

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): Chromium's dark row: ButtonFace #6b6b6b, Field #3b3b3b, Canvas #121212,
/// ButtonText / FieldText / CanvasText #fff; the frame #858585 (Chromium's dark text-field border; the dark push-button
/// border is unverified, AETHER-COLOR-SCHEME-BUTTONBORDER owed).
pub const UA_DARK: UaColours = UaColours {
    face: (107, 107, 107),
    frame: (133, 133, 133),
    field: (59, 59, 59),
    ink: (255, 255, 255),
    canvas: (18, 18, 18),
    canvastext: (255, 255, 255),
};

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): an element's resolved `color-scheme` (PaintStyle::color_scheme bits, None or
/// `normal` Some(0) the light default) uses the dark row only when it has dark and not light: `light dark` is light,
/// unless the host prefers dark (css_core `UserPreferences::dark`, [`scheme_dark_for`]; AETHERCOLORSCHEMEMETA SR1047).
pub fn scheme_dark(scheme: Option<u8>) -> bool {
    scheme_dark_for(scheme, css_core::media::user_preferences().dark)
}

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the UA colour row of a resolved scheme ([`scheme_dark`]).
pub fn ua_colours(scheme: Option<u8>) -> &'static UaColours {
    if scheme_dark(scheme) { &UA_DARK } else { &UA_LIGHT }
}

// ---- AETHERCOLORSCHEMEMETA (LEDGER SR1047): `light dark` follows the host's preferred scheme (named tail block) ----

/// AETHERCOLORSCHEMEMETA (SR1047): css-color-adjust-1 §2.1 with the user's preference explicit: a scheme with dark and
/// not light is dark; `light dark` is dark iff the host prefers dark (the `prefers-color-scheme` answer); light alone,
/// `normal` (Some(0)) and None stay light. [`scheme_dark`] passes css_core's recorded preference.
pub fn scheme_dark_for(scheme: Option<u8>, prefers_dark: bool) -> bool {
    scheme.is_some_and(|b| b & 2 != 0 && (b & 1 == 0 || prefers_dark))
}

// ---- AETHERCOLORSCHEMESYSTEMCOLORS (LEDGER SR1046): the system colour keywords resolved against the element's color-scheme (named tail block) ----

/// AETHERCOLORSCHEMESYSTEMCOLORS (SR1046): the ONE system colour table (css-color-4 §6.2): css_core's 19 keywords in
/// css_core's order, each with its DARK value; the light value is css_core's own (`css::parse_color_str`, the parse
/// road). None keeps the light value under dark. The UA rows are READ from [`UA_DARK`]; linktext / visitedtext /
/// activetext / graytext are Chromium's dark values as recalled, not probed, and the seven None words are unverified
/// (AETHER-COLOR-SCHEME-SYSTEM-COLORS-DARKROW owed). ButtonBorder takes the dark control frame.
pub const SYSTEM_COLORS: [(&str, Option<(u8, u8, u8)>); 19] = [
    ("canvas", Some(UA_DARK.canvas)),
    ("canvastext", Some(UA_DARK.canvastext)),
    ("linktext", Some((158, 158, 255))),
    ("visitedtext", Some((208, 173, 240))),
    ("activetext", Some((255, 158, 158))),
    ("buttonface", Some(UA_DARK.face)),
    ("buttontext", Some(UA_DARK.ink)),
    ("buttonborder", Some(UA_DARK.frame)),
    ("field", Some(UA_DARK.field)),
    ("fieldtext", Some(UA_DARK.ink)),
    ("graytext", Some((142, 142, 142))),
    ("threedface", Some(UA_DARK.face)),
    ("highlighttext", None),
    ("selecteditem", None),
    ("selecteditemtext", None),
    ("mark", None),
    ("marktext", None),
    ("accentcolor", None),
    ("accentcolortext", None),
];

/// AETHERCOLORSCHEMESYSTEMCOLORS (SR1046): the RGB of system colour `idx` under a resolved scheme: the table's dark
/// value when [`scheme_dark`] and it has one, else css_core's light value.
pub fn system_color<H: Host>(idx: u8, scheme: Option<u8>) -> Option<(u8, u8, u8)> {
    let (name, dark) = SYSTEM_COLORS.get(idx as usize)?;
    match dark {
        Some(c) if scheme_dark(scheme) => Some(*c),
        _ => css::parse_color_str::<H>(name),
    }
}

/// AETHERCOLORSCHEMESYSTEMCOLORS (SR1046): writes each slot's colour under `scheme` into its field when the field holds
/// a value (an explicit `inherit` cleared it: nothing to write); the border only on the mask's present sides. The
/// slots stay, so a later run under another scheme writes again (idempotent).
pub fn resolve_system_colors<H: Host>(paint: &mut PaintStyle<H>, scheme: Option<u8>) {
    if let (Some(k), true) = (paint.sys_color, paint.color.is_some()) {
        if let Some(c) = system_color::<H>(k, scheme) {
            paint.color = Some(c);
        }
    }
    if let (Some(k), true) = (paint.sys_background, paint.background.is_some()) {
        if let Some(c) = system_color::<H>(k, scheme) {
            paint.background = Some(c);
        }
    }
    if let (Some((k, m)), Some(mut sides)) = (paint.sys_border, paint.border) {
        if let Some(c) = system_color::<H>(k, scheme) {
            for (i, side) in sides.iter_mut().enumerate() {
                if m & (1 << i) != 0 {
                    if let Some((_, sc)) = side {
                        *sc = c;
                    }
                }
            }
            paint.border = Some(sides);
        }
    }
}

/// AETHERCOLORSCHEMESYSTEMCOLORS (SR1046): `apply_specs`' resolution of every paint_map entry holding a system colour
/// slot (inline `style=""` is folded at build time, not as a spec, so the whole map is scanned), BEFORE
/// `inherit_box_pass` so an inherited background / border copies the parent's resolved colour. The scheme is the
/// nearest ancestor-or-self `color_scheme` (render's `inherited.scheme` chain, None at the root: light). Every paint
/// walk, the UA control colours and `computed_report` then read the resolved RGB.
fn system_color_pass<H: Host>(tree: &mut LayoutTree<H>) {
    let ids: Vec<taffy::NodeId> = tree
        .paint_map
        .iter()
        .filter(|(_, p)| p.sys_color.is_some() || p.sys_background.is_some() || p.sys_border.is_some())
        .map(|(id, _)| *id)
        .collect();
    if ids.is_empty() {
        return;
    }
    let up = |tree: &LayoutTree<H>, id: taffy::NodeId| {
        let mut cur = Some(id);
        while let Some(n) = cur {
            if let Some(s) = tree.paint_map.get(&n).and_then(|p| p.color_scheme) {
                return Some(s);
            }
            cur = tree.taffy.parent(n);
        }
        None
    };
    // AETHERDEEP (SR10595): a box laid out beside its DOM parent's takes that one's scheme.
    let mut beside: NodeMap<Option<u8>> = NodeMap::new();
    for &(k, p) in &tree.flat {
        let from = match beside.get(&p) {
            Some(s) => *s,
            None => {
                let s = up(tree, p);
                beside.insert(p, s);
                s
            }
        };
        beside.insert(k, tree.paint_map.get(&k).and_then(|p| p.color_scheme).or(from));
    }
    for id in ids {
        let scheme = beside.get(&id).copied().unwrap_or_else(|| up(tree, id));
        if let Some(p) = tree.paint_map.get_mut(&id) {
            resolve_system_colors(p, scheme);
        }
    }
}

// ---- AETHERTABLEALIGN (LEDGER SR1071): a table's align= is auto margins / float, never text-align (named tail block) ----

/// AETHERTABLEALIGN (SR1071): HTML rendering §15.3.11 and Blink's HTMLTableElement presentation attribute: a `<table>`'s
/// align=center is `margin-left: auto; margin-right: auto` (the BOX centres), align=left / right is `float: left` /
/// `float: right`, any other value (`middle` included) is nothing, and none of them sets text-align (the cells keep
/// their own alignment). Each hint is ONE declaration string through [`apply_inline_style`] (the same parser,
/// `fold_into` and `merge_paint` style="" uses), written before style="" and the author cascade, so CSS beats it.
/// Returns false for every other tag (the text-align road runs as before), true for a table (no text-align).
fn table_align_hint<H: Host>(align: &str, tag: &str, style: &mut Style, paint: &mut PaintStyle<H>, cx: &ParseCx) -> bool {
    if tag != "table" {
        return false;
    }
    let decl = match align.trim().to_ascii_lowercase().as_str() {
        "center" => "margin-left: auto; margin-right: auto",
        "left" => "float: left",
        "right" => "float: right",
        _ => return true,
    };
    apply_inline_style::<H>(decl, style, paint, cx);
    true
}

// ---- AETHERCSSCONTAINERUNITSREAPPLYKIND (LEDGER SR1136): ONE refold tail for both re-resolutions (named tail block) ----

/// AETHERCSSCONTAINERUNITSREAPPLYKIND (SR1136): the tail both re-resolutions (font-relative, container units) share:
/// the re-applied length declarations' FRESH spec folded into taffy and merged into the paint. The fresh spec never
/// carries the non-length paint fields `fold_into` branches on, so it is seeded from the node's paint where None (a
/// re-applied declaration still wins): the position kind (sticky's inset guard, SR1130), and overflow +
/// scrollbar-gutter only where the second fold is idempotent — a both-edges start gutter is added to the re-applied
/// padding-left, so without one the first fold's gutter stays in the node and re-adding it would double it.
/// `merge_paint` copies the seeded values back unchanged (the paint map's own). Container type / contain-size are
/// not seeded: the re-resolution keeps a re-applied min-height on a size container (owed AETHER-CSS-CONTAIN-SIZE-MIN-HEIGHT).
fn refold<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, mut spec: SpecifiedStyle<H>) {
    if let Some(p) = tree.paint_map.get(&id) {
        spec.paint.position_kind = spec.paint.position_kind.or(p.position_kind); spec.paint.flex_container = spec.paint.flex_container.or(p.flex_container); // AETHERLAYOUTGAPBREAKFIXES (SR1277): the container kind the gap gate reads
        if p.scrollbar_gutter != Some(2) || spec.padding[3].is_some() {
            spec.paint.overflow = spec.paint.overflow.or(p.overflow);
            spec.paint.scrollbar_gutter = spec.paint.scrollbar_gutter.or(p.scrollbar_gutter);
        }
    }
    if let Ok(st) = tree.taffy.style(id) { let mut st = st.clone(); spec.fold_into(&mut st); let _ = tree.taffy.set_style(id, st); }
    if let Some(p) = tree.paint_map.get_mut(&id) { css::merge_paint(p, &spec.paint); }
}

// ---- AETHERFONTUNITSONEFN (LEDGER SR1142): ONE font_units for both re-resolutions (named tail block) ----

/// AETHERFONTUNITSONEFN (SR1142): the font tuple `(fs, root_fs, ex, ch)` of `ParseCx::font` for a run of `sel` at
/// `fs`: ex is the face's x-height (fs / 2 when the face reports none), ch the advance of "0"; with no face both are
/// fs / 2. The font-relative and the container-unit re-resolutions both take it; `pub` for the host's cssom report.
pub fn font_units<F: Fonts + ?Sized>(fonts: &F, sel: FontSel, fs: f32, root_fs: f32) -> (f32, f32, f32, f32) {
    if !fonts.has_face(sel) {
        return (fs, root_fs, fs * 0.5, fs * 0.5);
    }
    let ex = fonts.x_height(sel, fs);
    let ch = fonts.measure("0", &Adv::new(sel, fs, 0.0));
    (fs, root_fs, if ex > 0.0 { ex } else { fs * 0.5 }, ch)
}

// ---- AETHERCENTERAUTOWIDTH (LEDGER SR1159): which blocks the centring road centres (named tail block) ----

/// AETHERCENTERAUTOWIDTH (SR1159): whether in-flow block child `k` is one the text-align centring road (`<center>`,
/// `align=center`, `-webkit-center`, and the column's align_items CENTER / END) may move, or whether it fills its line.
/// Blink's -webkit-center moves only a block narrower than its containing block; CSS 2.1 §10.3.3 makes a non-replaced
/// `width: auto` block exactly as wide as the line, so it never moves. True for: a definite width (not auto, not the
/// builder's 100% placeholder), a max-width (clamped narrower; owed AETHER-CENTER-MAXWIDTH), a table (shrink-to-fit,
/// §17.5.2), a replaced or widget element (intrinsic width, §10.3.4), and an author flex / grid container (left as it
/// was: owed AETHER-CENTER-AUTOWIDTH-FLEX-CHILD). `place_narrow_blocks` gives every other auto-width block STRETCH.
pub(crate) fn centres_as_block<H: Host>(tree: &LayoutTree<H>, k: taffy::NodeId) -> bool {
    let Ok(st) = tree.taffy.style(k) else { return true };
    let tag = tree.node_map.get(&k).and_then(|n| n.tag()).unwrap_or_default();
    (!st.size.width.is_auto() && st.size.width != Dimension::percent(1.0))
        || !st.max_size.width.is_auto()
        || centres_intrinsic(tree, k, st, &tag)
}

/// AETHERCENTERAUTOWIDTH (SR1159): the align-self the centring road last wrote on box `id` (its `rule_align` mark),
/// None when the rule holds no mark for it; read by the center_layout tests to see the undo road clear a mark.
pub fn rule_align_mark<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId) -> Option<taffy::style::AlignSelf> {
    tree.rule_align.get(&id).copied()
}

// ---- AETHERBIDIPLAINTEXT (LEDGER SR1160): unicode-bidi: plaintext takes its paragraph direction from the first strong character (named tail block) ----

/// AETHERBIDIPLAINTEXT (SR1160): the `unicode-bidi` code an element takes (`css::unicode_bidi_code`'s codes): its own
/// declared value `own`, else Blink's UA defaults: html.css `bdo { unicode-bidi: isolate-override }` (4), `bdi, output
/// { unicode-bidi: isolate }` (2), and the `dir` presentation attribute on any other element (HTMLElement::
/// CollectStyleForPresentationAttribute: isolate, `dir=auto` on pre / textarea plaintext 5); else normal (0). Not
/// inherited. Moved from render's `unicode_bidi_of` (SR1008) so pass 1 and the painter read ONE road.
pub fn unicode_bidi_tag<N: DomNode>(tag: &str, own: Option<u8>, node: &N) -> u8 {
    if let Some(u) = own {
        return u;
    }
    match tag {
        "bdo" => 4,
        "bdi" | "output" => 2,
        _ => match node.attr("dir").map(|d| d.trim().to_ascii_lowercase()) {
            Some(d) if d == "auto" && matches!(tag, "pre" | "textarea") => 5,
            Some(_) => 2,
            None => 0,
        },
    }
}

/// AETHERBIDIPLAINTEXT (SR1160): the paragraph direction inside an element whose `unicode-bidi` code is `ub`, given its
/// direction `rtl` (css-writing-modes-3 §2.2, UAX #9 P2-P3): under plaintext (5) the first strong character of its
/// content ([`first_strong_rtl`]), else `rtl`; every other code returns `rtl` without scanning. Read where the direction
/// is decided: pass 1's `mode.rtl` (the inline formatter's `align_code` and the measurer) and render's `inherited.rtl`
/// (the painter's shaper), so measure and paint agree. The computed `direction` is not changed. Per BLOCK: the first
/// strong character of the whole content decides every line (AETHER-BIDI-PLAINTEXT-PER-LINE owed).
pub fn plaintext_rtl<N: DomNode>(node: &N, ub: u8, rtl: bool) -> bool {
    if ub != 5 {
        return rtl;
    }
    dir_auto_value_strong(node).unwrap_or_else(|| first_strong_rtl(node, &|tag: &str, c: &N| matches!(tag, "script" | "style") || matches!(unicode_bidi_tag(tag, None, c), 2 | 4 | 5))).unwrap_or(rtl) // AETHERDIRAUTOINPUTVALUE (SR1199): a dir=auto textarea's paragraph reads its value
}

/// AETHERBIDIPLAINTEXT (SR1160): UAX #9 P2 over the DOM: the first character of Bidi_Class L (Some(false)) or R / AL
/// (Some(true)) among `node`'s text descendants in tree order, stopping there; None when there is none. A descendant
/// element for which `skip(tag, el)` holds is skipped whole: [`plaintext_rtl`] passes P2's isolates (bdi, output, bdo, any
/// `dir=`: [`unicode_bidi_tag`] 2 / 4 / 5 with no author value, and script / style), [`dir_auto_rtl`] HTML's auto list
/// (SR1165). Bidi_Class is font_core's UCD table.
pub fn first_strong_rtl<N: DomNode>(node: &N, skip: &dyn Fn(&str, &N) -> bool) -> Option<bool> {
    // The document, not the box tree, so of any depth: a list, not recursion (AETHERDEEP SR10595).
    let mut todo = node.children();
    todo.reverse();
    while let Some(c) = todo.pop() {
        if c.is_text() {
            if let Some(r) = first_strong_text(&c.text()) { return Some(r); } // AETHERDIRAUTOINPUTVALUE (SR1199): the ONE char scanner, shared with a control's value
        } else if c.is_element() {
            let tag = c.tag().unwrap_or_default().to_ascii_lowercase();
            if skip(tag.as_str(), &c) {
                continue;
            }
            let from = todo.len();
            todo.extend(c.children());
            todo[from..].reverse();
        }
    }
    None
}

// ---- AETHERDIRAUTOFIRSTSTRONG (LEDGER SR1165): dir=auto takes its direction from the first strong character (named tail block) ----

/// AETHERDIRAUTOFIRSTSTRONG (SR1165): HTML §3.2.6.4, the directionality of an element in the auto state: the first strong
/// character (Bidi_Class L ltr, R / AL rtl) of its text in tree order, skipping bdi, script, style and textarea
/// descendants and any descendant whose `dir` is in a defined state (ltr / rtl / auto); none found: `parent_rtl`, the
/// parent's direction (ltr at the root). Read through [`default_rtl`]'s `auto` arm, so pass 1, the painter, the computed
/// `direction` column and [`is_rtl`]'s probe pair agree; ONE walk with SR1160's [`first_strong_rtl`]. A textarea scans its
/// default text (its children); the live input / textarea value is not reachable from the node (AETHER-DIR-AUTO-INPUT-VALUE).
pub fn dir_auto_rtl<N: DomNode>(node: &N, parent_rtl: bool) -> bool {
    first_strong_rtl(node, &|tag: &str, c: &N| matches!(tag, "bdi" | "script" | "style" | "textarea") || c.attr("dir").is_some_and(|d| matches!(d.trim().to_ascii_lowercase().as_str(), "ltr" | "rtl" | "auto"))).unwrap_or(parent_rtl)
}

// ---- AETHERRTLFLOATSTART (LEDGER SR1157): a block-level logical float's align-self follows its containing block's direction (named tail block) ----

/// AETHERRTLFLOATSTART (SR1157): the `float` arm writes a logical float's align-self (START for inline-start, END for
/// inline-end) before direction is known, i.e. the ltr resolution; this re-derives it in the prepass walk from the code
/// and the containing block's direction through [`crate::css::float_side`] (a block-level float among block siblings
/// is placed by that align-self: taffy's START is the physical left). Written only when it differs, so in ltr nothing
/// moves, and a restyle back to ltr writes the parse value again. Physical floats (1 / 2) are never touched.
fn float_logical_align<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId) {
    let Some(code) = tree.paint_map.get(&id).and_then(|p| p.float).filter(|f| matches!(f, 3 | 4)) else { return };
    let cb = tree.taffy.parent(id).unwrap_or(id);
    let want = if crate::css::float_side(code, is_rtl(tree, cb)) == 1 { taffy::style::AlignSelf::START } else { taffy::style::AlignSelf::END };
    let Ok(st) = tree.taffy.style(id) else { return };
    if st.align_self == Some(want) {
        return;
    }
    let mut st = st.clone();
    st.align_self = Some(want);
    let _ = tree.taffy.set_style(id, st);
}

// ---- AETHERDIRAUTOINPUTVALUE (LEDGER SR1199): dir=auto on a text control reads its value (named tail block) ----

/// AETHERDIRAUTOINPUTVALUE (SR1199): UAX #9 P2 over one string: Some(false) at the first Bidi_Class L, Some(true) at the
/// first R / AL, None when it holds no strong character. The ONE char scanner: [`first_strong_rtl`]'s text arm and
/// [`dir_auto_value_strong`]'s value both call it (HTML §3.2.6.4: "no character of type L anywhere before it").
pub fn first_strong_text(s: &str) -> Option<bool> {
    use font_core::bidi::BidiClass;
    s.chars().find_map(|ch| match font_core::bidi::bidi_class(ch) {
        BidiClass::L => Some(false),
        BidiClass::R | BidiClass::AL => Some(true),
        _ => None,
    })
}

/// AETHERDIRAUTOINPUTVALUE (SR1199): HTML §3.2.6.4's auto-directionality form-associated elements: a `dir=auto` input in
/// the Hidden, Text, Search, Telephone, URL, Email, Password, Submit Button, Reset Button or Button state (an unknown or
/// missing type is Text) and a `dir=auto` textarea take their direction from their VALUE, not their text content:
/// Some(first strong character of the value) — the caller reads None inside as ltr ([`default_rtl`]: an empty value or
/// one with no strong character is ltr, the parent is not read; the placeholder is not the value) or as the element's
/// direction ([`plaintext_rtl`]). The value is the ring's live one ([`DomNode::control_value`], the dirty value the user or
/// a script set), else the default value (a textarea's text, an input's `value` attribute). None for every other node,
/// which keeps SR1165's text walk; the hook is asked only for these controls.
pub fn dir_auto_value_strong<N: DomNode>(node: &N) -> Option<Option<bool>> {
    let tag = node.tag()?.to_ascii_lowercase();
    if !matches!(tag.as_str(), "input" | "textarea") || !node.attr("dir").is_some_and(|d| d.trim().eq_ignore_ascii_case("auto")) {
        return None;
    }
    let ty = node.attr("type").map(|t| t.trim().to_ascii_lowercase()).unwrap_or_default();
    if tag == "input" && matches!(ty.as_str(), "number" | "range" | "color" | "checkbox" | "radio" | "file" | "image" | "date" | "month" | "week" | "time" | "datetime-local") {
        return None;
    }
    let value = node.control_value().unwrap_or_else(|| if tag == "textarea" { node.text() } else { node.attr("value").unwrap_or_default() });
    Some(first_strong_text(&value))
}

// ---- AETHERLOGICALDIRATTR (LEDGER SR1172): css-logical-1 §2 the inline-axis logical sides resolve against the box's used direction (named tail block) ----

/// AETHERLOGICALDIRATTR (SR1172): the ONE resolver of the logical declarations `css::apply_logical` kept in
/// `PaintStyle::font_rel` (an inline-axis side on an element with no declared direction, parsed as ltr). On a box whose
/// used direction is rtl ([`is_rtl`]: the `dir` attribute, a later `direction`, inheritance) the physical sides the
/// parse wrote go back to the property's initial value, every font_rel declaration of the touched families replays in
/// cascade order through `css::apply_declaration` (the physical arms; the logical ones now map rtl), the spec folds
/// through [`refold`], and font_rel keeps the replay's physical names, so the later font-relative / container-unit
/// replays stay on the rtl side and a second prepass writes nothing. An ltr box returns at once (byte-identical).
fn logical_dir_resolve<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId) {
    let Some(p) = tree.paint_map.get(&id) else { return };
    let Some(list) = p.font_rel.as_ref() else { return };
    let mut fams: Vec<&'static str> = Vec::new();
    for (q, _) in list {
        if let Some(f) = css::logical_inline_family(q).filter(|f| !fams.contains(f)) {
            fams.push(f);
        }
    }
    if fams.is_empty() || p.writing_mode.is_some_and(crate::writing::is_vertical) || !is_rtl(tree, id) {
        return; // AETHER-LOGICAL-VERTICAL owed: a vertical box keeps its own-mode mapping
    }
    let list = list.clone();
    let cx = ParseCx::new(tree.viewport.0, tree.viewport.1);
    let mut spec = SpecifiedStyle::<H>::default();
    if fams.contains(&"border") {
        (spec.paint.border, spec.paint.border_style, spec.paint.border_width) = (p.border, p.border_style, p.border_width);
    }
    if fams.contains(&"inset") {
        spec.paint.inset_px = p.inset_px; // merge_paint copies the side arrays whole: start from the box's own
    }
    for (q, v) in list.iter().filter(|(q, _)| css::logical_inline_family(q).is_some()) {
        let mut probe = SpecifiedStyle::<H>::default();
        probe.paint.rtl = Some(false);
        css::apply_declaration(q, v, &mut probe, &cx);
        for (side, _) in probe.paint.font_rel.unwrap_or_default() {
            css::apply_declaration(&side, if side.ends_with("-width") { "medium" } else { "initial" }, &mut spec, &cx);
        }
    }
    spec.paint.rtl = Some(true);
    let member = |q: &str| fams.iter().any(|f| css::logical_family_member(f, q));
    for (q, v) in list.iter().filter(|(q, _)| member(q)) {
        css::apply_declaration(q, v, &mut spec, &cx);
    }
    spec.paint.rtl = None;
    let replayed = spec.paint.font_rel.take().unwrap_or_default();
    let mut kept: Vec<(String, String)> = list.iter().filter(|(q, _)| !member(q)).cloned().collect();
    kept.extend(replayed);
    refold(tree, id, spec);
    if let Some(p) = tree.paint_map.get_mut(&id) {
        p.font_rel = Some(kept);
    }
}

// ---- AETHERCENTERMAXWIDTHAUTHORAUTO (LEDGER SR1196): an author width: auto + max-width block takes the placeholder road (named tail block) ----

/// AETHERCENTERMAXWIDTHAUTHORAUTO (SR1196): the kinds [`centres_as_block`] names for their own width whatever their
/// `width` / `max-width`: a table (shrink-to-fit, §17.5.2), a replaced or widget element (intrinsic width, §10.3.4), an
/// author flex / grid container (owed AETHER-CENTER-AUTOWIDTH-FLEX-CHILD). Read by [`centres_as_block`] and [`author_maxwidth`].
pub(crate) fn centres_intrinsic<H: Host>(tree: &LayoutTree<H>, k: taffy::NodeId, st: &Style, tag: &str) -> bool {
    tag == "table"
        || matches!(tag, "img" | "video" | "audio" | "canvas" | "iframe" | "embed" | "object" | "svg" | "input" | "select" | "textarea" | "button" | "meter" | "progress")
        || tree.paint_map.get(&k).and_then(|p| p.flex_container) == Some(true)
        || st.display == Display::Grid
}

/// AETHERCENTERMAXWIDTHAUTHORAUTO (SR1196): whether block child `k` (style `kst`) is an AUTHOR `width: auto` box with a
/// max-width that CSS computes exactly as the no-declaration box (both `auto`), which the builder encodes as the 100%
/// placeholder: not a float, an absolutely positioned / fixed box, a table part or a [`centres_intrinsic`] kind.
/// [`place_narrow_blocks`] gives it SR1164's CENTER / END write and `blockwidth::walk` puts it on the placeholder road,
/// so `<center><div style="width: auto; max-width: 300px">` is 300 wide at x 250 in 800 (Chromium), not its text's width.
pub(crate) fn author_maxwidth<H: Host>(tree: &LayoutTree<H>, k: taffy::NodeId, kst: &Style) -> bool {
    let paint = tree.paint_map.get(&k);
    let tag = tree.node_map.get(&k).and_then(|n| n.tag()).unwrap_or_default();
    kst.size.width.is_auto()
        && !kst.max_size.width.is_auto()
        && paint.and_then(|p| p.float).unwrap_or(0) == 0
        && !paint.is_some_and(|p| matches!(p.position_kind, Some(2 | 3)))
        && !is_table_part(&tag)
        && !centres_intrinsic(tree, k, kst, &tag)
}

// ---- AETHERCSSWIDENONINHERITEDINHERIT (LEDGER SR1189): the a / u underline and unicode-bidi tag roads as shared readers (named tail block) ----

/// AETHERCSSWIDENONINHERITEDINHERIT (SR1189): the UA underline by tag (html.css `a:any-link, u`; aether underlines every
/// `a`): ONE reader for aether render's `inherit_element` and the `text-decoration-line: inherit` resolve in
/// [`inherit_box`] (the parent's own line set).
pub fn default_underline(tag: &str) -> bool {
    matches!(tag, "a" | "u" | "ins") // SR1203: html.css `ins, u { text-decoration: underline }`
}

// ---- AETHERUAABBRTITLEDOTTED (LEDGER SR1207): the node-aware UA underline style and the UA vertical-align tag reader (named tail block) ----

/// AETHERUAABBRTITLEDOTTED (SR1207): the UA underline an element takes, by tag AND node: `Some(0)` (solid) for
/// [`default_underline`]'s a / u / ins, `Some(2)` (dotted, [`css::deco_style_code`]'s code) for HTML §15.3.4
/// `abbr[title], acronym[title] { text-decoration: dotted underline }`, else None. The ONE node-aware reader: aether
/// render's `inherit_element` / `deco_ink`, the computed report and [`inherit_box`]'s `text-decoration-line: inherit`.
pub fn ua_underline_style<N: DomNode>(tag: &str, node: &N) -> Option<u8> {
    if default_underline(tag) {
        Some(0)
    } else if matches!(tag, "abbr" | "acronym") && node.has_attr("title") {
        Some(2)
    } else {
        None
    }
}

/// AETHERUAABBRTITLEDOTTED (SR1207): html.css `sub { vertical-align: sub }`, `sup { vertical-align: super }` as
/// [`PaintStyle::vertical_align`]'s (kind, value): the ONE UA table the inline layout's shift (an element with no author
/// value), aether render's legacy shift and the CSSOM computed `vertical-align` read.
pub fn default_vertical_align(tag: &str) -> Option<(u8, f32)> {
    match tag {
        "sup" => Some((2, 0.0)),
        "sub" => Some((1, 0.0)),
        _ => None,
    }
}

// ---- AETHERIMGAUTOWIDTHASPECT (LEDGER SR1234): a loaded img's auto width is its own and one specified side derives the other from the intrinsic ratio (named tail block) ----

/// AETHERIMGAUTOWIDTHASPECT (SR1234): a replaced box's width is auto when its style says `auto` or it is the block builder's
/// `100%` placeholder with no author width (`PaintStyle::has_width`, blockwidth `abs_shrink`'s test): the ONE predicate the
/// media pin and [`img_pin_style`] read, so a block-level replaced box takes its own width (CSS2 §10.3.4), never the container's.
fn replaced_auto_width<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &Style) -> bool {
    st.size.width == Dimension::auto() || (st.size.width == Dimension::percent(1.0) && tree.paint_map.get(&id).and_then(|p| p.has_width) != Some(true))
}

/// AETHERIMGAUTOWIDTHASPECT (SR1234): an img's (width, height) from its attributes: exactly one given and a usable intrinsic size,
/// the other follows the intrinsic ratio (HTML §15.4.3, CSS2 §10.6.2); otherwise each attribute or the intrinsic side, as before.
fn img_aspect_wh(aw: Option<f32>, ah: Option<f32>, intrinsic: Option<(f32, f32)>) -> (Option<f32>, Option<f32>) {
    match (aw, ah, intrinsic.filter(|&(iw, ih)| iw > 0.0 && ih > 0.0)) {
        (Some(w), None, Some((iw, ih))) => (Some(w), Some(w * ih / iw)),
        (None, Some(h), Some((iw, ih))) => (Some(h * iw / ih), Some(h)),
        _ => (aw.or(intrinsic.map(|(w, _)| w)), ah.or(intrinsic.map(|(_, h)| h))),
    }
}

/// AETHERIMGAUTOWIDTHASPECT (SR1234): a loaded img (both intrinsic sides > 0) joins `media_info` as (w, h, intrinsic ratio), so
/// the media measure arm sizes its free axis by the ratio; a broken or pending img keeps the img arm alone.
fn img_aspect_media(media: &mut NodeMap<(f32, f32, f32)>, id: taffy::NodeId, intrinsic: Option<(f32, f32)>, (w, h): (f32, f32)) {
    if let Some((iw, ih)) = intrinsic.filter(|&(iw, ih)| iw > 0.0 && ih > 0.0) {
        media.insert(id, (w, h, iw / ih));
    }
}

/// AETHERIMGAUTOWIDTHASPECT (SR1234): the media pin for an img (or an image input, SR461): the height is pinned only by a
/// `height` attribute (a specified height), so a `max-width`-clamped width keeps the ratio; an auto width is pinned to `w` when
/// the `width` attribute is given or the height is still auto, else (a specified height) it follows `Style::aspect_ratio` unless
/// the author set one. false for every other media box (the media pin applies as before).
fn img_pin_style<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &mut Style, (w, h, ratio): (f32, f32, f32)) -> bool {
    let Some(node) = tree.node_map.get(&id) else { return false };
    if node.tag().as_deref() != Some("img") && !is_image_input(node) {
        return false;
    }
    let attr = |n: &str| node.attr(n).and_then(|v| v.trim().parse::<f32>().ok()).is_some();
    let wa = replaced_auto_width::<H>(tree, id, st); img_auto_ratio(tree, id, st); // AETHERLAYOUTREMAINDERS (SR1299): `aspect-ratio: auto <ratio>` yields to the natural ratio
    if st.size.height == Dimension::auto() && attr("height") && tree.paint_map.get(&id).and_then(|p| p.has_height) != Some(false) { // AETHERIMGATTRHINTHEIGHTAUTO (SR1239): an author `height:auto` overrides the hint
        st.size.height = Dimension::length(h);
    }
    if wa && ((attr("width") && tree.paint_map.get(&id).and_then(|p| p.has_width) != Some(false)) || (st.size.height == Dimension::auto() && replaced_flex_stretched::<H>(tree, id, st).is_none())) { // AETHERIMGATTRHINTHEIGHTAUTO (SR1239): an author `width:auto` overrides the hint; a stretched column-flex item keeps its auto width
        st.size.width = Dimension::length(w);
    } else if wa && st.aspect_ratio.is_none() {
        st.size.width = Dimension::auto();
        st.aspect_ratio = Some(ratio);
    }
    true
}

// ---- AETHERIMGATTRHINTHEIGHTAUTO (LEDGER SR1239): a stretched column-flex img keeps its auto width (named tail block) ----

/// AETHERIMGATTRHINTHEIGHTAUTO (SR1239), generalised by AETHERMEDIAFLEXCROSSSTRETCH (SR1248): the axis on which a real (author)
/// flex container stretches its replaced item `id`: align-self (else the container's align-items) `stretch` or `normal`
/// (css-align-3 §6.1) and neither cross margin auto (css-flexbox-1 §9.4 step 11); Horizontal in a column container, Vertical
/// in a single-line row container with a definite (length) height. [`img_pin_style`] and the media pin ([`media_flex_pin`])
/// then leave that axis auto, so taffy hands the measure the stretched size and the media arm derives the other side from the
/// ratio (§9.8, §9.2 step 3B).
fn replaced_flex_stretched<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &Style) -> Option<taffy::geometry::AbsoluteAxis> {
    let parent = tree.taffy.parent(id)?;
    let ps = tree.taffy.style(parent).ok()?;
    let align = st.align_self.unwrap_or(ps.align_items);
    let col = matches!(ps.flex_direction, FlexDirection::Column | FlexDirection::ColumnReverse);
    let (m0, m1) = if col { (st.margin.left, st.margin.right) } else { (st.margin.top, st.margin.bottom) };
    (tree.paint_map.get(&parent).and_then(|p| p.flex_container) == Some(true) && ps.display != Display::Grid // AETHERLAYOUTGRID (SR1264): a grid parent's items are aligned by taffy's grid
        && (col || (ps.flex_wrap == taffy::style::FlexWrap::NoWrap && ps.size.height.into_raw().tag() == taffy::style::CompactLength::LENGTH_TAG))
        && (align == taffy::style::AlignItems::STRETCH || align == taffy::style::AlignItems::NORMAL)
        && m0 != LengthPercentageAuto::auto()
        && m1 != LengthPercentageAuto::auto())
    .then_some(if col { taffy::geometry::AbsoluteAxis::Horizontal } else { taffy::geometry::AbsoluteAxis::Vertical })
}

// ---- AETHERMEDIAFLEXCROSSSTRETCH (LEDGER SR1248): a flex-stretched canvas / video / iframe leaves its stretched axis to taffy (named tail block) ----

/// AETHERMEDIAFLEXCROSSSTRETCH (SR1248): which sides the media pin fixes, (width, height), for a non-img replaced box with an
/// auto width: `(true, ha)` as before unless [`replaced_flex_stretched`] names an axis for a canvas, video or iframe with no
/// presentational width / height attribute on that axis (a canvas's attributes are its bitmap size, never a hint, HTML
/// §4.12.5): then that axis stays auto; canvas and video leave the other side to the media arm's ratio, an iframe (no natural
/// ratio, css-sizing-4 §5) and an attribute hint on the other side keep it (css-flexbox-1 §9.4 step 11).
fn media_flex_pin<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &Style, ha: bool) -> (bool, bool) {
    let Some(node) = tree.node_map.get(&id) else { return (true, ha) };
    let tag = node.tag();
    let (kind, iframe) = (matches!(tag.as_deref(), Some("canvas" | "video" | "iframe")), tag.as_deref() == Some("iframe"));
    let hint = |n: &str| tag.as_deref() != Some("canvas") && node.attr(n).and_then(|v| v.trim().parse::<f32>().ok()).is_some();
    match replaced_flex_stretched::<H>(tree, id, st) {
        Some(taffy::geometry::AbsoluteAxis::Horizontal) if kind && !hint("width") => (false, ha && (iframe || hint("height"))),
        Some(taffy::geometry::AbsoluteAxis::Vertical) if kind && ha && !hint("height") => (iframe || hint("width"), false),
        _ => (true, ha),
    }
}

// ---- AETHERLAYOUTGRID (LEDGER SR1264): a grid container's replaced items are not stretched by `normal` (named tail block) ----

/// AETHERLAYOUTGRID (SR1264): css-align-3 §6.1: `normal` self-alignment behaves as `start` on a replaced grid item. taffy reads that
/// from `item_is_replaced`, so a grid parent's img / video / canvas / iframe / embed / object / audio / svg children carry it (a flex
/// parent's children are left as they were).
fn grid_replaced_items<H: Host>(tree: &mut LayoutTree<H>, parent: taffy::NodeId, kids: &[taffy::NodeId]) {
    if !tree.taffy.style(parent).is_ok_and(|s| s.display == Display::Grid) {
        return;
    }
    for &k in kids {
        let replaced = tree.node_map.get(&k).and_then(|n| n.tag()).is_some_and(|t| matches!(t.as_str(), "img" | "video" | "canvas" | "iframe" | "embed" | "object" | "audio" | "svg"));
        let Ok(st) = tree.taffy.style(k) else { continue };
        if replaced && !st.item_is_replaced {
            let mut st = st.clone();
            st.item_is_replaced = true;
            let _ = tree.taffy.set_style(k, st);
        }
    }
}

// ---- AETHERHITRECTTRANSFORM (LEDGER SR1266): a transformed ancestor is a fixed box's containing block (named tail block) ----

/// AETHERHITRECTTRANSFORM (SR1266): css-transforms-1 §2 / filter-effects-1 §5: the nearest ancestor (from `parent`) with a
/// `transform`, an individual transform property or a `filter` other than none is the containing block of a
/// `position: fixed` descendant. None = no such ancestor (the viewport stands, [`fixed_viewport`] unchanged); Some(None) =
/// `parent` is it (taffy's own out-of-flow place stands); Some(Some(rect)) = that ancestor's padding box in document
/// space, measured as [`abs_containing_block`] does.
fn fixed_transform_cb<H: Host>(tree: &LayoutTree<H>, parent: taffy::NodeId) -> Option<Option<(f32, f32, f32, f32)>> {
    let mut cur = Some(parent);
    while let Some(n) = cur {
        let tf = |p: &crate::paint::PaintStyle<H>| p.transform.as_ref().is_some_and(|t| !t.is_empty()) || p.tf_translate.is_some() || p.tf_rotate.is_some() || p.tf_scale.is_some() || p.filter.as_ref().is_some_and(|f| f.is_some()) || p.cb_hint(); // AETHERLAYOUTREMAINDERS (SR1299): will-change / contain
        if tree.paint_map.get(&n).is_some_and(tf) {
            if n == parent {
                return Some(None);
            }
            let l = tree.taffy.layout(n).ok()?;
            let (x, y) = chain_origin(tree, n);
            let (w, h) = (l.size.width - l.border.left - l.border.right - l.scrollbar_size.width, l.size.height - l.border.top - l.border.bottom - l.scrollbar_size.height);
            return Some(Some((x + l.border.left, y + l.border.top, w, h)));
        }
        cur = tree.taffy.parent(n);
    }
    None
}

// ---- AETHERFLEXORDERRTL (LEDGER SR1293): out-of-flow static abspos, the root percentage height, `order`, taffy's direction (named tail block) ----

/// AETHERFLEXORDERRTL (SR1293): css-position-3 §3.4 / CSS 2.2 §10.3.7: an absolutely positioned (or fixed) box with every
/// inset auto sits at its static position and is OUT of flow. `apply_specs` keeps it taffy `Relative` so the passes learn
/// that place; here, after the last [`fixed_viewport`], each such box (not under an inline formatting root: owed
/// AETHER-LAYOUT-ABS-STATIC-INLINE) becomes `Absolute`: under a block box its insets are the settled in-flow place (its
/// location less the parent's border and its own margin: taffy's out-of-flow area is the padding box), under a real flex /
/// grid container they stay auto (taffy's alignment-based static position, css-flexbox-1 §4.1). The caller lays out again
/// (the following siblings move up, the parent's auto height excludes it); [`abs_static_restore`] puts the fallback back.
fn abs_static_out<H: Host>(tree: &mut LayoutTree<H>, saved: &mut Vec<(taffy::NodeId, Style)>) -> bool {
    let mut ids: Vec<taffy::NodeId> = tree.paint_map.iter().filter(|(_, p)| matches!(p.position_kind, Some(2 | 3))).map(|(id, _)| *id).collect();
    ids.sort_by_key(|id| u64::from(*id));
    let auto = LengthPercentageAuto::auto();
    for id in ids {
        let Ok(st) = tree.taffy.style(id).cloned() else { continue };
        if st.position != Position::Relative || st.display == Display::None || st.inset.left != auto || st.inset.right != auto || st.inset.top != auto || st.inset.bottom != auto {
            continue;
        }
        let Some(parent) = tree.taffy.parent(id) else { continue };
        if inline::is_ifc_root(tree, parent) { abs_static_inline(tree, id, parent, &st, saved); // AETHERLAYOUTREMAINDERS (SR1299): the line's top at its inline place
            continue;
        }
        let flex = tree.paint_map.get(&parent).and_then(|p| p.flex_container) == Some(true) || tree.taffy.style(parent).is_ok_and(|s| s.display == Display::Grid);
        let mut n = st.clone();
        n.position = Position::Absolute;
        if !flex {
            let (Ok(l), Ok(pl)) = (tree.taffy.layout(id), tree.taffy.layout(parent)) else { continue };
            n.inset.left = LengthPercentageAuto::length(l.location.x - pl.border.left - l.margin.left);
            n.inset.top = LengthPercentageAuto::length(l.location.y - pl.border.top - l.margin.top);
        }
        saved.push((id, st));
        let _ = tree.taffy.set_style(id, n);
    }
    !saved.is_empty()
}

/// AETHERFLEXORDERRTL (SR1293): [`abs_static_out`]'s position and insets put back (the layout it settled stays).
fn abs_static_restore<H: Host>(tree: &mut LayoutTree<H>, saved: Vec<(taffy::NodeId, Style)>) {
    for (id, old) in saved.into_iter().rev() {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.position = old.position;
            st.inset = old.inset;
            let _ = tree.taffy.set_style(id, st);
        }
    }
}

/// AETHERFLEXORDERRTL (SR1293): CSS 2.2 §10.5 / §10.1: the root element's containing block is the initial containing block,
/// the viewport, whose height is definite: the `html` box's percentage height / min-height / max-height resolve against
/// it (the box tree's root is the document box, whose auto height left `html { height: 100% }` indefinite and the whole
/// `html, body { height: 100% }` chain at 0). Rewritten through [`dim_vp`] / [`lpa_vp`] at the fold (a resize builds a new
/// tree); body's and every deeper % then resolve through taffy against a definite parent.
fn root_pct_height<H: Host>(tree: &mut LayoutTree<H>) {
    let vh = tree.viewport.1;
    let Some(html) = tree.node_map.iter().find_map(|(id, n)| n.tag().filter(|t| t == "html").map(|_| *id)) else { return };
    let Ok(st) = tree.taffy.style(html) else { return };
    let (h, mn, mx) = (dim_vp(st.size.height, vh), lpa_vp(st.min_size.height, vh), lpa_vp(st.max_size.height, vh));
    if h != st.size.height || mn != st.min_size.height || mx != st.max_size.height {
        let mut st = st.clone();
        (st.size.height, st.min_size.height, st.max_size.height) = (h, mn, mx);
        let _ = tree.taffy.set_style(html, st);
    }
}

/// AETHERFLEXORDERRTL (SR1293): css-flexbox-1 §5.4 / css-grid-2 §8: a real flex or grid container lays its items out (and
/// paints them: the painter walks this child list) in order-modified document order: the taffy child list stably sorted
/// by (`order`, DOM index). Only a container with a non-zero `order` child is touched; DOM, Tab and selector order are the
/// DOM's own. A box with no DOM node of its own (an anonymous item, a pseudo-element) keeps its place after its predecessor.
fn flex_order_children<H: Host>(tree: &mut LayoutTree<H>, specs: &[(taffy::NodeId, Rc<SpecifiedStyle<H>>)]) {
    let order: NodeMap<i32> = specs.iter().filter_map(|(k, s)| s.order.filter(|&o| o != 0).map(|o| (*k, o))).collect();
    if order.is_empty() {
        return;
    }
    for (id, spec) in specs {
        if spec.flex_container != Some(true) {
            continue;
        }
        let kids = tree.taffy.children(*id).unwrap_or_default();
        if !kids.iter().any(|k| order.contains_key(k)) {
            continue;
        }
        let me = tree.node_map.get(id).cloned();
        let mut last = 0usize;
        let mut keyed: Vec<(i32, usize, usize, taffy::NodeId)> = Vec::new();
        for (i, &k) in kids.iter().enumerate() {
            let own = tree.node_map.get(&k).filter(|n| n.parent().zip(me.as_ref()).is_some_and(|(p, m)| p.same(m)));
            if let Some(n) = own {
                last = n.preceding_siblings().len();
            }
            keyed.push((order.get(&k).copied().unwrap_or(0), last, i, k));
        }
        keyed.sort_by_key(|t| (t.0, t.1, t.2));
        let sorted: Vec<taffy::NodeId> = keyed.into_iter().map(|t| t.3).collect();
        if sorted != kids {
            let _ = tree.taffy.set_children(*id, &sorted);
        }
    }
}

/// AETHERFLEXORDERRTL (SR1293): css-writing-modes-4 §2.1: a real flex or grid container lays out in its used `direction`
/// ([`is_rtl`]) through taffy's own `Style::direction` (taffy 0.15.1: an rtl row's main-start is the right, an rtl grid's
/// columns run right to left, Start vs FlexStart resolved against it). Each container takes its OWN direction, so an ltr
/// island inside rtl stays ltr and nothing is mirrored twice; the block approximation keeps its own rtl hooks.
fn flex_dir_rtl<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId) {
    let Ok(st) = tree.taffy.style(id) else { return };
    if tree.paint_map.get(&id).and_then(|p| p.flex_container) != Some(true) && st.display != Display::Grid {
        return;
    }
    let d = if is_rtl(tree, id) { taffy::style::Direction::Rtl } else { taffy::style::Direction::Ltr };
    if st.direction != d {
        let mut st = st.clone();
        st.direction = d;
        let _ = tree.taffy.set_style(id, st);
    }
}

// ---- AETHERFLOATBFC (LEDGER SR1292): block-level floats placed by the one float fit, clearance, BFC boxes beside them (named tail block) ----

/// AETHERFLOATBFC (SR1292): CSS 2.2 §9.5 for the block flow. Each block container holding floats
/// `blockwidth::float_out` took out of flow is walked in tree order with the inline road's own fit
/// (`inline::float_fit` / `float_edges`) and the floats before each child:
/// - a float goes to the first place at or below the flow position (the bottom of the previous in-flow block's MARGIN
///   box: its specified bottom margin, which collapse handed to the next block, does not collapse with a float) where
///   its margin box fits, written as its insets (left / top, or right / top for a right float);
/// - an in-flow block with `clear` gets the margin-top that puts its border top at the cleared floats' bottom (§9.5.2),
///   and so does a clearing inline box among the blocks (the generated clearfix aether's `generated` keeps inline);
/// - an in-flow block that establishes a BFC (`inline::is_bfc_root`) is narrowed beside the floats at its top (its
///   margins become at least the float edges) or, when it has an author width whose border box does not fit the gap,
///   moved below by the same fit loop (an auto-width one is always narrowed: its min-content is not checked);
/// - a container that is itself a BFC root (not a table cell) grows (min-height) to its floats' bottom (§10.6.7).
/// Writes join `saved` (first touch) and [`float_restore`] puts them back. Returns whether a style changed, so the IFC
/// loop lays out again. Every placement reads only boxes BEFORE it in tree order, and `inline::outer_floats` only floats
/// before a root's branch: no write feeds back into what decided it.
fn float_flow<H: Host>(tree: &mut LayoutTree<H>, collapsed: &collapse::Saved, saved: &mut blockwidth::Saved) -> bool {
    use taffy::style::{Display, Position};
    if !tree.paint_map.values().any(|p| p.float.is_some_and(|f| f != 0)) {
        return false;
    }
    let len = LengthPercentageAuto::length;
    let mut changed = false;
    let mut stack = vec![tree.root_node];
    while let Some(id) = stack.pop() {
        let kids = tree.taffy.children(id).unwrap_or_default();
        stack.extend(kids.iter().copied());
        if !kids.iter().any(|k| blockwidth::is_block_float(tree, *k)) {
            continue;
        }
        let pl = *tree.taffy.unrounded_layout(id);
        let (ox, oy) = (pl.border.left + pl.padding.left, pl.border.top + pl.padding.top);
        let cw = pl.size.width - ox - pl.padding.right - pl.border.right;
        let rtl = is_rtl(tree, id);
        let mut floats: Vec<inline::Float> = Vec::new();
        let mut writes: Vec<(taffy::NodeId, Style, Style)> = Vec::new();
        let mut y = 0.0f32;
        for k in kids {
            let (Ok(kst), kl) = (tree.taffy.style(k).cloned(), *tree.taffy.unrounded_layout(k)) else { continue };
            let base = saved.iter().find(|(s, _)| *s == k).map(|(_, st)| st.clone()).unwrap_or_else(|| kst.clone());
            let mut n = kst.clone();
            if blockwidth::is_block_float(tree, k) {
                let (w, h) = (kl.size.width + kl.margin.left + kl.margin.right, kl.size.height + kl.margin.top + kl.margin.bottom);
                let side = css::float_side(tree.paint_map.get(&k).and_then(|p| p.float).unwrap_or(0), rtl);
                let (fx, fy) = inline::float_fit(&floats, w, side, y, cw);
                floats.push(inline::Float { side, x: fx, y: fy, w, h });
                n.inset.top = len(pl.padding.top + fy);
                if side == 1 { n.inset.left = len(pl.padding.left + fx) } else { n.inset.right = len(pl.padding.right + cw - fx - w) }
            } else if kst.display != Display::None && kst.position != Position::Absolute && (collapse::in_flow_block_pub(tree, k, &kst) || tree.paint_map.get(&k).and_then(|p| p.clear).is_some_and(|c| c != 0)) {
                let mt0 = collapse::px(base.margin.top);
                let natural = kl.location.y - oy - mt0.map_or(0.0, |m| kl.margin.top - m);
                let mut top = natural;
                let clear = css::clear_side(tree.paint_map.get(&k).and_then(|p| p.clear).unwrap_or(0), rtl);
                if clear != 0 {
                    top = floats.iter().filter(|f| clear == 3 || f.side == clear).map(|f| f.y + f.h).fold(top, f32::max);
                }
                let (mut ml, mut mr) = (base.margin.left, base.margin.right);
                if inline::is_bfc_root(tree, k) && !floats.is_empty() {
                    let need = if tree.paint_map.get(&k).and_then(|p| p.has_width) == Some(true) { kl.size.width } else { 0.0 };
                    top = inline::float_fit(&floats, need, 1, top, cw).1;
                    let (l, r) = inline::float_edges(&floats, top, cw);
                    let (ml0, mr0) = (collapse::px(base.margin.left).unwrap_or(0.0), collapse::px(base.margin.right).unwrap_or(0.0));
                    if l > ml0 { ml = len(l) }
                    if cw - r > mr0 { mr = len(cw - r) }
                }
                (n.margin.left, n.margin.right) = (ml, mr);
                if let Some(m) = mt0 { n.margin.top = len(m + top - natural) }
                let mb = collapsed.iter().find(|(s, ..)| *s == k).and_then(|(_, _, b)| collapse::px(*b)).unwrap_or(kl.margin.bottom);
                y = top + kl.size.height + mb;
            } else {
                continue;
            }
            writes.push((k, kst, n));
        }
        let st = tree.taffy.style(id).cloned();
        let td = tree.node_map.get(&id).and_then(|n| n.tag()).is_some_and(|t| matches!(t.as_str(), "td" | "th"));
        if let (Ok(cst), true, false) = (st, inline::is_bfc_root(tree, id), td) {
            let base = saved.iter().find(|(s, _)| *s == id).map(|(_, st)| st.clone()).unwrap_or_else(|| cst.clone());
            let fb = floats.iter().map(|f| f.y + f.h).fold(0.0f32, f32::max);
            if let (true, Some(m0)) = (base.size.height.is_auto() && fb > 0.0, collapse::px(base.min_size.height)) {
                let ev = pl.padding.top + pl.padding.bottom + pl.border.top + pl.border.bottom;
                let mut n = cst.clone();
                n.min_size.height = len(m0.max(if cst.box_sizing == taffy::style::BoxSizing::BorderBox { fb + ev } else { fb }));
                writes.push((id, cst, n));
            }
        }
        for (k, old, n) in writes {
            if n == old {
                continue;
            }
            if !saved.iter().any(|(s, _)| *s == k) {
                saved.push((k, old));
            }
            let _ = tree.taffy.set_style(k, n);
            changed = true;
        }
    }
    changed
}

/// AETHERFLOATBFC (SR1292): puts back the margins, insets and min-height [`float_flow`] wrote (latest first).
fn float_restore<H: Host>(tree: &mut LayoutTree<H>, saved: blockwidth::Saved) {
    for (id, old) in saved.into_iter().rev() {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            (st.margin, st.inset, st.min_size.height) = (old.margin, old.inset, old.min_size.height);
            let _ = tree.taffy.set_style(id, st);
        }
    }
}

/// AETHERFLOATBFC (SR1292): HTML rendering §15.3 (Blink's HTMLBRElement presentation attribute): `<br clear=left | right |
/// all | both>` is `clear: left | right | both | both`, ONE declaration through [`apply_inline_style`] before style=""
/// and the cascade (the [`table_align_hint`] road), read by `inline::br_clear`.
fn br_clear_hint<H: Host>(node: &H::Node, tag: &str, style: &mut Style, paint: &mut PaintStyle<H>, cx: &ParseCx) {
    let decl = match node.attr("clear").filter(|_| tag == "br").map(|c| c.trim().to_ascii_lowercase()).as_deref() {
        Some("left") => "clear: left",
        Some("right") => "clear: right",
        Some("all" | "both") => "clear: both",
        _ => return,
    };
    apply_inline_style::<H>(decl, style, paint, cx);
}

// ---- AETHERLAYOUTREMAINDERS (LEDGER SR1299): the inline static position, `aspect-ratio: auto <ratio>` on an img (named tail block) ----

/// AETHERLAYOUTREMAINDERS (SR1299): css-position-3 §3.4: an inset-less absolute / fixed box `id` among the inline content of
/// IFC root `parent` takes no line space and sits at its static position: its inline place (taffy's row x, as
/// [`abs_static_out`]'s block case) and the TOP of the line box holding it (`InlineLayout::lines`, root content-box space;
/// taffy's own y set the empty box on the baseline, 8px low). Goes `Absolute` with those insets (padding-box relative) on
/// [`abs_static_out`]'s saved list, which [`abs_static_restore`] puts back.
fn abs_static_inline<H: Host>(tree: &mut LayoutTree<H>, id: taffy::NodeId, parent: taffy::NodeId, st: &Style, saved: &mut Vec<(taffy::NodeId, Style)>) {
    let (Ok(l), Ok(pl)) = (tree.taffy.layout(id).copied(), tree.taffy.layout(parent).copied()) else { return };
    let cy = l.location.y - pl.border.top - pl.padding.top;
    let Some(top) = tree.inline.get(&parent).and_then(|il| il.lines.iter().rev().find(|ln| ln.0 <= cy + 0.01).or(il.lines.first()).map(|ln| ln.0)) else { return };
    let mut n = st.clone();
    n.position = Position::Absolute;
    n.inset.left = LengthPercentageAuto::length(l.location.x - pl.border.left - l.margin.left);
    n.inset.top = LengthPercentageAuto::length(pl.padding.top + top);
    saved.push((id, st.clone()));
    let _ = tree.taffy.set_style(id, n);
}

/// AETHERLAYOUTREMAINDERS (SR1299): css-sizing-4 §5.1: `aspect-ratio: auto <ratio>` on a replaced element uses its natural ratio
/// once it has one: a loaded img (it reaches [`img_pin_style`] through `media_info`) drops the author ratio; before load the
/// given ratio stands (the fold's `Style::aspect_ratio`).
fn img_auto_ratio<H: Host>(tree: &LayoutTree<H>, id: taffy::NodeId, st: &mut Style) {
    if tree.paint_map.get(&id).and_then(|p| p.aspect_auto) == Some(true) {
        st.aspect_ratio = None;
    }
}

// ---- AETHERTEXTINDENTFIRSTLINE (LEDGER SR1282): the lh / rlh basis (named tail block) ----

/// AETHERTEXTINDENTFIRSTLINE (SR1282): css-values-4 §6.1.1 `lh` / `rlh`: (the element's, the root element's) used line
/// height, through the ONE fn the line box uses (`Fonts::line_height`; `line-height: normal` is the font's normal line
/// height). Fills `ParseCx::lh` on the font-relative replay. The root is the `html` element's run, else the element's own.
pub(crate) fn line_units<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, elems: &NodeMap<TextRun>, fonts: &F, run: &TextRun) -> (f32, f32) {
    let lh = |r: &TextRun| fonts.line_height(r.sel(), r.font_size, r.line_height);
    let html = tree.node_map.iter().find_map(|(id, n)| n.tag().filter(|t| t == "html").map(|_| *id));
    (lh(run), html.and_then(|h| elems.get(&h)).map_or(lh(run), lh))
}

// ---- AETHERSELECTCONTROLSTATES (LEDGER SR1280): a select's intrinsic width (its widest option) and rows (size / multiple) (named tail block) ----

/// AETHERSELECTCONTROLSTATES (SR1280): the advance of a select's widest option label (whitespace collapsed, the control face at
/// `CONTROL_FONT_PX` as the select arm measured its selected label): browsers size a select to its longest option.
fn select_widest_label<H: Host, F: Fonts + ?Sized>(node: &H::Node, fonts: &F) -> f32 {
    node.descendants()
        .into_iter()
        .filter(|d| d.tag().as_deref() == Some("option"))
        .map(|o| text_advance(fonts, &o.text().split_whitespace().collect::<Vec<_>>().join(" "), 0, CONTROL_FONT_PX))
        .fold(0.0, f32::max)
}

/// AETHERSELECTCONTROLSTATES (SR1280): the rows a select shows (HTML §4.10.7 display size): its `size` when positive, else 4 for
/// a `multiple` list box, else 1 (the drop-down).
fn select_rows<H: Host>(node: &H::Node) -> f32 {
    match node.attr("size").and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| *n > 0) {
        Some(n) => n as f32,
        None if node.has_attr("multiple") => 4.0,
        None => 1.0,
    }
}

// ---- AETHERINPUTCLICKPATH (LEDGER SR1295): a kept tree never frees a box its recorded out-of-flow lists still name (named tail block) ----
/// AETHERINPUTCLICKPATH (SR1295): whether [`sync`] would free a box (in `known`, not in `used_set`) that a box it keeps still
/// lists among its `hoisted_children` — the absolutely positioned boxes taffy recorded, at the last layout, as laid out
/// by that containing block. Taffy rewrites that list only when it lays the containing block out as a container
/// (`compute_oof_layout`); a containing block left with no children is laid out as a leaf and keeps the old list, and its
/// rounding walks it (removing the pressed absolutely positioned element inside its own mousedown handler freed it:
/// "invalid SlotMap key used"). Such a relayout is laid out whole on the twin instead, where the box is a live orphan.
fn frees_hoisted<H: Host>(kept: &LayoutTree<H>, used: &[taffy::NodeId], known: &BTreeSet<u64>, used_set: &BTreeSet<u64>) -> bool {
    let freed = |k: &taffy::NodeId| known.contains(&u64::from(*k)) && !used_set.contains(&u64::from(*k));
    used.iter().filter(|id| known.contains(&u64::from(**id))).any(|id| kept.taffy.hoisted_children(*id).is_ok_and(|h| h.iter().any(freed)))
}
