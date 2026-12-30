//! The inline formatting context (CSS 2.2 §9.4.2, css-inline-3 §2-4).
//!
//! A block container whose in-flow children are all inline-level lays its
//! content out in LINE BOXES. This module builds them from the box tree the
//! builder made (taffy holds the boxes; their flex geometry is ignored for
//! inline content):
//!
//! - text runs break across item boundaries: a run continues on the line the
//!   previous item ended on (`Fonts::break_lines` from the current x), so text after a
//!   wrapped run carries on from that run's last line;
//! - non-atomic inline boxes (`span`, `a`, `b`, ...) are split into one
//!   FRAGMENT per line they touch; with `box-decoration-break: slice` (the
//!   initial value) the inline-start margin/border/padding belong to the first
//!   fragment and the inline-end ones to the last (css-break-3 §5.4);
//! - atomic inlines (inline-blocks, replaced elements, form controls) are
//!   placed whole, with a soft wrap opportunity before and after each one
//!   (css-text-3 §5.1);
//! - each line box is as tall as the boxes on it require (§10.8): every inline
//!   box (and the root's strut) contributes `line-height` split by half-leading
//!   around its baseline, shifted by its `vertical-align` (§10.8.1); atomic
//!   inlines contribute their margin box around their baseline;
//! - lines with no content (only collapsible spaces, nothing with inline
//!   padding/border/margin) are zero-height and not counted (§9.4.2);
//! - `text-align` places each line's content within the line box (§16.2);
//! - floats among the inline content are placed at the line edge and shorten
//!   the line boxes beside them (§9.5).
//!
//! The result is a list of fragments in paint order, in the root's
//! content-box coordinates; `render` paints them in place of the root's
//! children, and `remeasure` feeds the root's height back to taffy.

use crate::prelude::*;
use crate::tree::{Control, LayoutTree, TextRun};
use crate::{DomNode, Fonts, Host, NodeMap};
use taffy::NodeId;

/// One painted piece of inline content, in the IFC root's content-box space.
#[derive(Clone, Debug)]
pub enum Frag {
    /// One line's fragment of a non-atomic inline box: its border box.
    /// `first`/`last` say whether the inline-start/-end edges are on it.
    Box { node: NodeId, x: f32, y: f32, w: f32, h: f32, first: bool, last: bool },
    /// Text drawn from (x, baseline).
    Text { node: NodeId, text: String, x: f32, baseline: f32, width: f32 },
    /// An atomic inline or a float: where its border box's top-left goes.
    Atomic { node: NodeId, x: f32, y: f32 },
}

#[derive(Clone, Debug, Default)]
pub struct InlineLayout {
    pub frags: Vec<Frag>,
    /// Content height: the line boxes (plus floats when the root is a BFC).
    pub height: f32,
    /// Baselines (content-box y) of the first and last line boxes.
    pub first_baseline: Option<f32>,
    pub last_baseline: Option<f32>,
    /// Line boxes: (top, height, baseline) — for tests and debugging.
    pub lines: Vec<(f32, f32, f32)>,
    /// AETHERSTYLE3 (SR103): the root is a multicol container — its lines were laid out at the column width
    /// and fragmented into these columns (`multicol::balance_ifc`).
    pub columns: Option<crate::multicol::Columns>,
    /// AETHERSTYLE3 (SR103): the root's writing mode when vertical (`writing` codes; 0 = horizontal): the
    /// fragments are in the horizontal staging space and paint through `writing::to_physical`.
    pub vertical: u8,
    /// A vertical root's used inline size: what it fills, or its longest line.
    pub inline_extent: f32,
    /// AETHERSTYLE3B (SR115): a vertical root's upright glyph cells in staging space (`writing::upright`).
    pub upright: Vec<crate::writing::UprightCell>,
    /// AETHERSTYLE3C (SR122): its `text-combine-upright: all` runs — each one cell 1em long (also listed in
    /// `upright`, so the painters translate it) and the horizontal scale its glyphs draw at to fit it.
    pub combined: Vec<crate::writing::CombinedCell>,
    /// AETHERBIDIPLAINTEXTPERLINESHAPE (SR1205): under `unicode-bidi: plaintext`, each line's paragraph direction (index = `lines`, rtl = true) from [`plaintext_align`]; EMPTY for any other root (the block's direction).
    pub line_rtl: Vec<bool>,
}

enum Item {
    Open(NodeId),
    Close(NodeId),
    Text(NodeId),
    Atomic(NodeId),
    Float(NodeId, u8),
    Break(NodeId), // AETHERFLOATBFC (SR1292): the <br>, for its clearance
}

fn tag<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> Option<String> {
    tree.node_map.get(&id).and_then(|n| n.tag().map(|t| t.to_ascii_lowercase()))
}

/// Atomic inline-level: placed whole (inline-block, replaced, control, cell).
pub fn is_atomic<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    let Some(n) = tree.node_map.get(&id) else { return true }; // anonymous box
    if n.is_text() {
        return false;
    }
    if tree.paint_map.get(&id).and_then(|p| p.display_kind) == Some(2) {
        return true;
    }
    if tree.paint_map.get(&id).and_then(|p| p.flex_container) == Some(true) {
        return true;
    }
    matches!(
        tag(tree, id).as_deref(),
        Some(
            "img" | "input" | "button" | "select" | "textarea" | "video" | "audio" | "svg" | "canvas"
                | "iframe" | "object" | "embed" | "td" | "th" | "meter" | "progress"
        )
    )
}

/// `is_atomic` for the painter.
pub fn is_atomic_pub<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    is_atomic(tree, id)
}

fn display_none<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    tree.taffy.style(id).map(|s| s.display == taffy::style::Display::None).unwrap_or(false)
}

fn out_of_flow<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    matches!(tree.paint_map.get(&id).and_then(|p| p.position_kind), Some(2 | 3))
}

/// True when `id` lays its children out as an inline formatting context:
/// it has children, all in-flow ones are inline-level, and it is a block
/// container (not a table row/section, flex container or control).
pub fn is_ifc_root<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    let kids = tree.taffy.children(id).unwrap_or_default();
    if kids.is_empty() {
        return false;
    }
    if let Some(t) = tag(tree, id) {
        if matches!(
            t.as_str(),
            "table" | "thead" | "tbody" | "tfoot" | "tr" | "colgroup" | "button" | "select" | "textarea"
                | "input" | "video" | "audio" | "img" | "svg" | "html"
        ) {
            return false;
        }
    }
    if tree.paint_map.get(&id).and_then(|p| p.flex_container) == Some(true) {
        return false;
    }
    let mut any = false;
    for k in kids {
        if display_none(tree, k) || out_of_flow(tree, k) {
            continue;
        }
        let float = tree.paint_map.get(&k).and_then(|p| p.float).is_some_and(|f| f != 0);
        if !float && !crate::tree::is_inline_level(tree, k) {
            return false;
        }
        if tree.node_map.get(&k).is_none() {
            return false; // an anonymous block among the children
        }
        any = true;
    }
    any
}

fn collect<H: Host>(tree: &LayoutTree<H>, id: NodeId, out: &mut Vec<Item>) {
    for k in tree.taffy.children(id).unwrap_or_default() {
        if display_none(tree, k) || out_of_flow(tree, k) {
            continue;
        }
        let Some(n) = tree.node_map.get(&k) else {
            out.push(Item::Atomic(k));
            continue;
        };
        if n.is_text() {
            out.push(Item::Text(k));
            continue;
        }
        if let Some(f) = tree.paint_map.get(&k).and_then(|p| p.float).filter(|&f| f != 0) {
            out.push(Item::Float(k, crate::css::float_side(f, crate::tree::is_rtl(tree, id))));
            continue;
        }
        if tag(tree, k).as_deref() == Some("br") {
            out.push(Item::Break(k));
            continue;
        }
        if is_atomic(tree, k) {
            out.push(Item::Atomic(k));
            continue;
        }
        out.push(Item::Open(k));
        collect(tree, k, out);
        out.push(Item::Close(k));
    }
}

/// Font metrics of a run: (ascent, descent, line-height, x-height, half-leading
/// baseline offset from the top of the inline box), Chromium-rounded.
#[derive(Clone, Copy, Debug)]
struct Metrics {
    a: f32,
    d: f32,
    lh: f32,
    xh: f32,
    off: f32,
}

fn metrics<F: Fonts + ?Sized>(fonts: &F, run: &TextRun) -> Metrics {
    match fonts.has_face(run.sel()) {
        true => {
            let sel = run.sel();
            let (a, d, _) = fonts.line_metrics(sel, run.font_size);
            let lh = fonts.line_height(sel, run.font_size, run.line_height);
            let xh = fonts.x_height(sel, run.font_size);
            Metrics { a, d, lh, xh, off: fonts.baseline_offset(sel, run.font_size, run.line_height) }
        }
        false => {
            let lh = if run.line_height > 0.0 {
                run.font_size * run.line_height
            } else if run.line_height < 0.0 {
                crate::paint::line_height_length_px(run.line_height)
            } else {
                run.font_size * 1.15
            };
            Metrics { a: run.font_size * 0.8, d: run.font_size * 0.2, lh, xh: run.font_size * 0.5, off: run.font_size * 0.8 }
        }
    }
}

/// The text mode a run breaks with (`nowrap` folded into white-space).
/// A text fragment's line-box contribution (CSS 2.2 §10.8.1 with Blink's `line-height: normal` rule,
/// `NGInlineBoxState::AccumulateUsedFonts`): under `normal`, every face the fragment's glyphs were shaped with
/// contributes its own ascent and descent, each with half its line gap, and the box takes the union — so a
/// CJK or Hebrew fallback face makes the line as tall as Chromium makes it.
fn text_metrics<F: Fonts + ?Sized>(fonts: &F, run: &TextRun, text: &str) -> Metrics {
    let m = metrics(fonts, run);
    if run.line_height != 0.0 || text.trim().is_empty() {
        return m;
    }
    if !fonts.has_face(run.sel()) {
        return m;
    }
    let others = fonts.fallback_metrics(text, &run.advancer());
    let (_, _, g0) = fonts.line_metrics(run.sel(), run.font_size);
    let mut up = m.a + (g0 / 2.0).floor();
    let mut down = m.d + (g0 - (g0 / 2.0).floor());
    for &(a, d, gap) in &others {
        up = up.max(a + (gap / 2.0).floor());
        down = down.max(d + (gap - (gap / 2.0).floor()));
    }
    if others.is_empty() {
        return m;
    }
    Metrics { lh: up + down, off: up, ..m }
}

fn mode_of(run: &TextRun) -> crate::TextMode {
    let mut m = run.mode;
    if run.nowrap && m.white_space == 0 {
        m.white_space = 1;
    }
    m
}

enum Piece {
    Open { node: NodeId, x: f32 },
    Close { node: NodeId, x: f32 },
    Text { node: NodeId, parent: NodeId, text: String, x: f32, w: f32 },
    Atomic { node: NodeId, parent: NodeId, x: f32 },
}

pub(crate) struct Float {
    pub(crate) side: u8,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

/// Inputs the IFC needs about boxes that are not text.
pub(crate) struct Ctx<'a, F: Fonts + ?Sized> {
    pub text: &'a NodeMap<TextRun>,
    pub elems: &'a NodeMap<TextRun>,
    /// Last-line baselines of atomic inline-blocks laid out already (from
    /// their border-box top).
    pub baselines: &'a NodeMap<f32>,
    pub fonts: &'a F,
    /// Whether any box floats: [`outer_floats`] looks at every box before each line's ancestors (AETHERDEEP, SR10595).
    pub floats: bool,
    /// Whether any box has `box-decoration-break: clone` ([`clone_edge`] adds up every open box, for every box).
    pub clones: bool,
}

impl<F: Fonts + ?Sized> Ctx<'_, F> {
    fn clone_edge<H: Host>(&self, tree: &LayoutTree<H>, boxes: &[NodeId], end: bool) -> f32 {
        if self.clones { clone_edge(tree, boxes, end) } else { 0.0 }
    }
}

fn run_of<'a, F: Fonts + ?Sized>(ctx: &'a Ctx<F>, id: NodeId, fallback: &'a TextRun) -> &'a TextRun {
    ctx.elems.get(&id).or_else(|| ctx.text.get(&id)).unwrap_or(fallback)
}

/// Margin-box geometry of an atomic box from its taffy layout:
/// (margin-box width, margin-box height, baseline from the margin-box top).
fn atomic_box<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, id: NodeId, fallback: &TextRun) -> (f32, f32, f32) {
    let Ok(l) = tree.taffy.layout(id) else { return (0.0, 0.0, 0.0) };
    let w = l.size.width + l.margin.left + l.margin.right;
    let h = l.size.height + l.margin.top + l.margin.bottom;
    let t = tag(tree, id);
    let clip = tree.paint_map.get(&id).and_then(|p| p.clip).unwrap_or(false);
    let base = if let Some(&b) = ctx.baselines.get(&id).filter(|_| !clip) {
        l.margin.top + b
    } else if matches!(t.as_deref(), Some("input" | "select" | "button" | "textarea")) {
        let kind = tree.node_map.get(&id).and_then(crate::tree::control_kind);
        if matches!(kind, Some(Control::Checkbox | Control::Radio)) {
            // Blink: a checkbox/radio's baseline is its border-box bottom (its bottom margin hangs
            // below the baseline) — measured against Chromium's 1x pixels (EYES 05-form/26-controls).
            l.margin.top + l.size.height
        } else {
            let run = run_of(ctx, id, fallback);
            let m = metrics(ctx.fonts, run);
            let content_h = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom;
            let lh = m.a + m.d + if ctx.fonts.has_face(run.sel()) { ctx.fonts.line_metrics(run.sel(), run.font_size).2 } else { 0.0 };
            l.margin.top + l.border.top + l.padding.top + ((content_h - lh) / 2.0).floor().max(0.0) + m.a
        }
    } else {
        img_alt_baseline(tree, ctx, id, fallback).unwrap_or(h) // replaced elements and boxes without line boxes: bottom margin edge
    };
    (w, h, base)
}

/// Lays out one IFC root at its current taffy width.
pub(crate) fn layout_root<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, root: NodeId) -> InlineLayout {
    let default_run = TextRun { font_size: 16.0, ..Default::default() };
    let root_run = run_of(ctx, root, &default_run).clone();
    // The UNROUNDED width the box was sized with: a shrink-to-fit box is
    // exactly its content's max-content width, and the rounded one can be a
    // fraction narrower (which would wrap its last word).
    let rl = tree.taffy.unrounded_layout(root);
    let avail_w = (rl.size.width - rl.padding.left - rl.padding.right - rl.border.left - rl.border.right + 0.01).max(0.0);
    // AETHERSTYLE3 (SR103): a multicol IFC root breaks its lines at the used column width.
    let mc = if crate::multicol::is_multicol(tree, root) {
        crate::multicol::used_columns(tree, root, avail_w - 0.01, root_run.font_size)
    } else {
        None
    };
    let avail_w = mc.map(|(_, w, _)| w + 0.01).unwrap_or(avail_w);
    // AETHERSTYLE3 (SR103): a vertical root's lines run along its inline (physical vertical) size.
    let vmode = root_run.writing_mode;
    let (v_avail, v_fill) = if crate::writing::is_vertical(vmode) {
        crate::writing::inline_avail(tree, ctx.elems, root)
    } else {
        (0.0, false)
    };
    let avail_w = if crate::writing::is_vertical(vmode) { v_avail + 0.01 } else { avail_w };
    let mut items = Vec::new();
    collect(tree, root, &mut items);

    // Baseline shift (down = +) of each inline box relative to the root's
    // baseline, and its own metrics.
    let mut shift: NodeMap<f32> = NodeMap::new();
    shift.insert(root, 0.0);
    let root_m = metrics(ctx.fonts, &root_run);
    let mut parent_of: NodeMap<NodeId> = NodeMap::new();

    let mut out = InlineLayout::default();
    let mut floats: Vec<Float> = if ctx.floats { outer_floats(tree, root) } else { Vec::new() }; // AETHERFLOATBFC (SR1292): the floats of the block flows around this root
    let mut pending_floats: Vec<(NodeId, u8)> = Vec::new();
    let mut y = 0.0f32;
    let mut stack: Vec<NodeId> = Vec::new(); // open inline boxes
    let mut pieces: Vec<Piece> = Vec::new();
    let mut line_open: Vec<NodeId> = Vec::new(); // boxes open when the line began
    let mut cur_x = 0.0f32;
    let mut has_content = false;
    let mut forced = false;
    // css-text-3 §6.1: start/end resolve against the paragraph direction → 0 left, 1 center, 2 right.
    let mut align = align_code(root_run.text_align, root_run.mode.rtl); let mut last_align = last_line_align(align, root_run.text_align_last, root_run.mode.rtl); let plaintext = tree.node_map.get(&root).is_some_and(|n| crate::unicode_bidi_tag(&tag(tree, root).unwrap_or_default(), tree.paint_map.get(&root).and_then(|p| p.unicode_bidi), n) == 5); let mut para_rtl = root_run.mode.rtl; if plaintext { (align, last_align, para_rtl) = plaintext_align(tree, ctx, &root_run, &items, 0, 0); } // AETHERBIDIPLAINTEXTPERLINESHAPE (SR1205): its direction per line; AETHERBIDIPLAINTEXTPERLINE (SR1183): a plaintext root's first paragraph; AETHERTEXTALIGNLAST (SR1062): the map moved to align_code; the last / forced-break line's code

    // AETHERDEEP (SR10595): the first line's shift and the others', once: each is read from the inherited text-indent, a
    // walk to the page's root, and `edges` is asked at every item.
    let line_shift = [first_line_shift(tree, ctx, root, avail_w, 0.0), first_line_shift(tree, ctx, root, avail_w, 1.0)];
    let edges = |floats: &[Float], y: f32| -> (f32, f32) { let (l, r) = float_edges(floats, y, avail_w); shifted_edges(line_shift[(y > 0.0) as usize], root_run.mode.rtl, l, r) }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the first formatted line's text-indent / inside marker (floats keep the float edge: `float_fit` does not pass here); AETHERFLOATBFC (SR1292): the one fit, shared with the block flow

    let place_float = |floats: &mut Vec<Float>, out: &mut InlineLayout, id: NodeId, side: u8, y: f32| {
        let (w, h, _) = atomic_box(tree, ctx, id, &default_run);
        let (x, fy) = float_fit(floats, w, side, y, avail_w); // AETHERFLOATBFC (SR1292): the fit loop lifted to `float_fit`
        floats.push(Float { side, x, y: fy, w, h });
        let m = tree.taffy.layout(id).map(|l| (l.margin.left, l.margin.top)).unwrap_or((0.0, 0.0));
        out.frags.push(Frag::Atomic { node: id, x: x + m.0, y: fy + m.1 });
    };

    // Ends the current line: vertical alignment, fragments, advance y.
    #[allow(clippy::too_many_arguments)]
    fn finish_line<H: Host, F: Fonts + ?Sized>(
        tree: &LayoutTree<H>,
        ctx: &Ctx<F>,
        root: NodeId,
        root_m: Metrics,
        default_run: &TextRun,
        shift: &NodeMap<f32>,
        pieces: &mut Vec<Piece>,
        line_open: &[NodeId],
        stack: &[NodeId],
        cur_x: f32,
        has_content: bool,
        forced: bool,
        left: f32,
        right: f32,
        align: u8,
        y: &mut f32,
        out: &mut InlineLayout,
    ) {
        let pcs = core::mem::take(pieces);
        if !has_content && !forced {
            return;
        }
        // Boxes on this line: continued ones, then those opened on it.
        let mut boxes: Vec<NodeId> = line_open.to_vec();
        for p in &pcs {
            if let Piece::Open { node, .. } = p {
                boxes.push(*node);
            }
        }
        // §10.8: the strut and every inline box contribute line-height
        // around their (shifted) baseline.
        let mut top = -root_m.off;
        let mut bottom = root_m.lh - root_m.off;
        let mut tb_atomics: Vec<(f32, f32, u8)> = Vec::new();
        for &b in &boxes {
            let m = metrics(ctx.fonts, run_of(ctx, b, default_run));
            let s = shift.get(&b).copied().unwrap_or(0.0);
            top = top.min(s - m.off);
            bottom = bottom.max(s + m.lh - m.off);
        }
        for p in &pcs {
            match p {
                Piece::Text { node, parent, text, .. } => {
                    let m = text_metrics(ctx.fonts, run_of(ctx, *node, default_run), text);
                    let s = shift.get(parent).copied().unwrap_or(0.0);
                    top = top.min(s - m.off);
                    bottom = bottom.max(s + m.lh - m.off);
                }
                Piece::Atomic { node, parent, .. } => {
                    let (_, h, base) = atomic_box(tree, ctx, *node, default_run);
                    let va = tree.paint_map.get(node).and_then(|p| p.vertical_align).unwrap_or((0, 0.0));
                    if matches!(va.0, 6 | 7) {
                        tb_atomics.push((h, base, va.0));
                        continue;
                    }
                    let s = shift.get(parent).copied().unwrap_or(0.0) + atomic_shift(ctx, *parent, default_run, va, h, base, img_alt_metrics(tree, ctx, *node, default_run));
                    top = top.min(s - base);
                    bottom = bottom.max(s + h - base);
                }
                _ => {}
            }
        }
        for &(h, _, _) in &tb_atomics {
            if bottom - top < h {
                bottom = top + h;
            }
        }
        let line_h = bottom - top;
        let baseline = *y - top;
        // Line content width without hanging trailing spaces (css-text-3
        // §4.1.3: a collapsible space at the end of a line is removed).
        let mut pcs = pcs;
        let mut content_w = cur_x;
        for p in pcs.iter_mut().rev() {
            match p {
                Piece::Text { node, text, w, .. } => {
                    let trimmed_len = text.trim_end_matches(' ').len();
                    if trimmed_len != text.len() && !matches!(run_of(ctx, *node, default_run).mode.white_space, 2 | 3 | 5) {
                        let adv_w = trailing_space_width(ctx, *node, default_run, text.len() - trimmed_len);
                        *w = (*w - adv_w).max(0.0);
                        text.truncate(trimmed_len);
                        content_w = (content_w - adv_w).max(0.0);
                    }
                    break;
                }
                Piece::Close { .. } => continue,
                _ => break,
            }
        }
        let free = (right - left - content_w).max(0.0); let (free, content_w) = justify_line(ctx, default_run, &mut pcs, align, forced, free, content_w, run_of(ctx, root, default_run).text_justify);
        let dx = left + match align {
            1 => free / 2.0,
            2 | 4 | 6 => free,
            _ => 0.0,
        };
        // Box fragment extents: from the box's open on this line (or the line
        // start) to its close (or the line's content end).
        // A box closes once.
        let closes: BTreeMap<u64, f32> = pcs.iter().filter_map(|p| if let Piece::Close { node, x } = p { Some((u64::from(*node), *x)) } else { None }).collect();
        let box_frag = |node: NodeId, x0: f32, first: bool| -> Frag {
            let mut x1 = content_w + ctx.clone_edge(tree, stack.iter().position(|o| *o == node).map_or(&[][..], |i| &stack[i..]), true); // AETHERRANGERECTSCARETPOINT (SR1284): a cloned box ends with its own end edge on every line
            let last = if let Some(x) = closes.get(&u64::from(node)) {
                x1 = *x;
                true
            } else {
                false
            };
            let m = metrics(ctx.fonts, run_of(ctx, node, default_run));
            let s = shift.get(&node).copied().unwrap_or(0.0);
            let (pt, pb, bt, bb) = tree
                .taffy
                .layout(node)
                .map(|l| (l.padding.top, l.padding.bottom, l.border.top, l.border.bottom))
                .unwrap_or_default();
            let top_y = baseline + s - m.a - pt - bt;
            // Fragments start on whole pixels, as text does (see Text below).
            let (bx0, bx1) = ((dx + x0).round(), (dx + x1).round());
            Frag::Box { node, x: bx0, y: top_y, w: (bx1 - bx0).max(0.0), h: m.a + m.d + pt + pb + bt + bb, first: first || deco_clone(tree, node), last: last || deco_clone(tree, node) }
        };
        for &b in line_open {
            out.frags.push(box_frag(b, ctx.clone_edge(tree, &line_open[..line_open.iter().position(|o| *o == b).unwrap_or(0)], false), false)); // AETHERRANGERECTSCARETPOINT (SR1284): inside the cloned start edges of the boxes around it
        }
        let _ = stack;
        for p in &pcs {
            match p {
                Piece::Open { node, x } => out.frags.push(box_frag(*node, *x, true)),
                Piece::Close { .. } => {}
                Piece::Text { node, parent, text, x, w } => {
                    let s = shift.get(parent).copied().unwrap_or(0.0);
                    // Each fragment starts on a whole pixel (glyphs inside it
                    // keep their fractional advances), which is where the
                    // flex approximation put each run and matches Chromium's
                    // text-run origins on the corpus best.
                    out.frags.push(Frag::Text { node: *node, text: text.clone(), x: (dx + x).round(), baseline: baseline + s, width: *w });
                }
                Piece::Atomic { node, parent, x } => {
                    let (_, h, base) = atomic_box(tree, ctx, *node, default_run);
                    let va = tree.paint_map.get(node).and_then(|p| p.vertical_align).unwrap_or((0, 0.0));
                    let mtop = match va.0 {
                        6 => *y,
                        7 => *y + line_h - h,
                        _ => {
                            let s = shift.get(parent).copied().unwrap_or(0.0)
                                + atomic_shift(ctx, *parent, default_run, va, h, base, img_alt_metrics(tree, ctx, *node, default_run));
                            baseline + s - base
                        }
                    };
                    let (ml, mt) = tree.taffy.layout(*node).map(|l| (l.margin.left, l.margin.top)).unwrap_or((0.0, 0.0));
                    out.frags.push(Frag::Atomic { node: *node, x: (dx + x + ml).round(), y: mtop + mt });
                }
            }
        }
        let _ = root;
        if out.first_baseline.is_none() {
            out.first_baseline = Some(baseline);
        }
        out.last_baseline = Some(baseline);
        out.lines.push((*y, line_h, baseline));
        *y += line_h;
    }

    // Ends the line in progress and opens the next one (the wrap every item kind makes).
    macro_rules! break_line {
        () => {{
            let (left, right) = edges(&floats, y);
            finish_line(
                tree, ctx, root, root_m, &default_run, &shift, &mut pieces, &line_open, &stack, cur_x, has_content,
                forced, left, right, align, &mut y, &mut out,
            );
            for (f, side) in pending_floats.drain(..) {
                place_float(&mut floats, &mut out, f, side, y);
            }
            line_open = stack.clone();
            cur_x = ctx.clone_edge(tree, &stack, false); // AETHERRANGERECTSCARETPOINT (SR1284): a cloned box starts every line with its start edge
            has_content = false;
            forced = false;
            let _ = (has_content, forced); // a caller may overwrite them at once
        }};
    }

    let mut idx = 0;
    while idx < items.len() {
        let (left, right) = edges(&floats, y);
        let line_w = right - left;
        match &items[idx] {
            Item::Open(id) => {
                let parent = *stack.last().unwrap_or(&root);
                parent_of.insert(*id, parent);
                let pm = metrics(ctx.fonts, run_of(ctx, parent, &default_run));
                let prun = run_of(ctx, parent, &default_run).clone();
                let m = metrics(ctx.fonts, run_of(ctx, *id, &default_run));
                let va = tree.paint_map.get(id).and_then(|p| p.vertical_align).or_else(|| tag(tree, *id).as_deref().and_then(crate::tree::default_vertical_align)); // SR1207: the ONE UA table
                let ps = shift.get(&parent).copied().unwrap_or(0.0);
                let s = match va.map(|v| v.0).unwrap_or(0) {
                    // Blink: sub lowers by parent-size/5 + 1, super raises by parent-size/3 + 1.
                    1 => prun.font_size / 5.0 + 1.0,
                    2 => -(prun.font_size / 3.0 + 1.0),
                    3 => -pm.xh / 2.0 - ((-m.off) + (m.lh - m.off)) / 2.0,
                    4 => -pm.a + m.off,
                    5 => pm.d - (m.lh - m.off),
                    8 => -va.unwrap().1,
                    9 => -va.unwrap().1 * m.lh,
                    _ => 0.0,
                };
                shift.insert(*id, ps + s);
                let (ml, bl, pl) = tree.taffy.layout(*id).map(|l| (l.margin.left, l.border.left, l.padding.left)).unwrap_or_default();
                cur_x += ml;
                pieces.push(Piece::Open { node: *id, x: cur_x });
                cur_x += bl + pl;
                if bl + pl + ml > 0.0 {
                    has_content = true;
                }
                stack.push(*id);
            }
            Item::Close(id) => {
                let (mr, br, pr) = tree.taffy.layout(*id).map(|l| (l.margin.right, l.border.right, l.padding.right)).unwrap_or_default();
                cur_x += br + pr;
                pieces.push(Piece::Close { node: *id, x: cur_x });
                cur_x += mr;
                if br + pr + mr > 0.0 {
                    has_content = true;
                }
                stack.pop();
            }
            Item::Text(id) => {
                let parent = *stack.last().unwrap_or(&root);
                let Some(run) = ctx.text.get(id) else {
                    idx += 1;
                    continue;
                };
                let mode = crate::TextMode { break_before: break_before(tree, &pieces, &run.text), ..mode_of(run) }; // AETHERLINEBREAKFACTS (SR1281): the line so far ends at a soft wrap opportunity
                if !ctx.fonts.has_face(run.sel()) {
                    idx += 1;
                    continue;
                }
                let adv = run.advancer();
                // AETHERSTYLE3C (SR122): in `vertical-rl` / `vertical-lr`, a `text-combine-upright: all` run is
                // one upright cell 1em long (css-writing-modes-4 §9.1), and under `text-orientation: upright` a
                // glyph that is not natively upright takes a 1em vertical advance (§5.1: the vertical metrics),
                // centred in its cell; words wrap at spaces, a word longer than the line between glyphs.
                if matches!(vmode, crate::writing::VERTICAL_RL | crate::writing::VERTICAL_LR) {
                    let em = run.font_size;
                    if inherited(tree, *id, |p| p.text_combine) == Some(true) {
                        let t = run.text.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !t.is_empty() {
                            if has_content && cur_x + em > line_w + 0.01 {
                                break_line!();
                            }
                            pieces.push(Piece::Text { node: *id, parent, text: t, x: cur_x, w: em });
                            cur_x += em;
                            has_content = true;
                        }
                        idx += 1;
                        continue;
                    }
                    if inherited(tree, *id, |p| p.text_orientation) == Some(1) {
                        let chars: Vec<char> = run.text.chars().collect();
                        let mut i = 0;
                        while i < chars.len() {
                            if chars[i].is_whitespace() {
                                if has_content || cur_x > 0.0 {
                                    let sw = ctx.fonts.measure(" ", &adv);
                                    pieces.push(Piece::Text { node: *id, parent, text: String::from(" "), x: cur_x, w: sw });
                                    cur_x += sw;
                                }
                                i += 1;
                                continue;
                            }
                            let mut j = i;
                            while j < chars.len() && !chars[j].is_whitespace() {
                                j += 1;
                            }
                            let cells: Vec<(char, f32, f32)> = chars[i..j]
                                .iter()
                                .map(|&c| {
                                    let mut b = [0u8; 4];
                                    let nat = ctx.fonts.measure(c.encode_utf8(&mut b), &adv);
                                    (c, if crate::writing::is_upright_char(c) { nat } else { em }, nat)
                                })
                                .collect();
                            let word: f32 = cells.iter().map(|c| c.1).sum();
                            if has_content && cur_x + word > line_w + 0.01 {
                                break_line!();
                            }
                            for (c, a, nat) in cells {
                                if has_content && cur_x + a > line_w + 0.01 {
                                    break_line!();
                                }
                                let off = ((a - nat) / 2.0).max(0.0);
                                pieces.push(Piece::Text { node: *id, parent, text: c.to_string(), x: cur_x + off, w: a - off });
                                cur_x += a;
                                has_content = true;
                            }
                            i = j;
                        }
                        idx += 1;
                        continue;
                    }
                }
                let k = if y <= 0.0 { line_shift[0] - line_shift[1] } else { 0.0 }; let (lines, nl_end) = break_marked(ctx.fonts, &run.text, &mode, &adv, line_w + k - ctx.clone_edge(tree, &stack, true) - ctx.clone_edge(tree, &stack, false), cur_x + k - ctx.clone_edge(tree, &stack, false), has_content); let (lines, nl_end) = match (lines.len() > 1 && lines[0].text.is_empty()).then(|| carry_open(tree, &mut pieces, &mut cur_x)).flatten() { Some(ids) => { break_line!(); reopen(tree, &ids, &mut pieces, &mut line_open, &mut cur_x, &mut has_content); let line_w = { let (l, r) = edges(&floats, y); r - l }; break_marked(ctx.fonts, &run.text, &crate::TextMode { break_before: false, ..mode }, &adv, line_w, cur_x, has_content) } None => (lines, nl_end) }; // AETHERLINEBREAKFACTS (SR1281): an inline box whose first content wraps starts on the next line; AETHERTEXTALIGNLASTPRE (SR1161): each line's preserved-newline mark
                let preserved = matches!(mode.white_space, 2 | 3 | 5);
                for (i, l) in lines.into_iter().enumerate() {
                    if i > 0 {
                        let (left, right) = edges(&floats, y);
                        finish_line(
                            tree, ctx, root, root_m, &default_run, &shift, &mut pieces, &line_open, &stack, cur_x,
                            has_content, forced || nl_end[i - 1], left, right, if nl_end[i - 1] { last_align } else { align }, &mut y, &mut out, // AETHERTEXTALIGNLASTPRE (SR1161): a newline line is a <br> line
                        ); if plaintext && nl_end[i - 1] { out.line_rtl.resize(out.lines.len(), para_rtl); (align, last_align, para_rtl) = plaintext_align(tree, ctx, &root_run, &items, idx, nl_end[..i].iter().filter(|&&m| m).count()); } // AETHERBIDIPLAINTEXTPERLINE (SR1183): the next paragraph's direction
                        for (f, side) in pending_floats.drain(..) {
                            place_float(&mut floats, &mut out, f, side, y);
                        }
                        line_open = stack.clone();
                        cur_x = ctx.clone_edge(tree, &stack, false); // AETHERRANGERECTSCARETPOINT (SR1284): a cloned box starts every line with its start edge
                        has_content = false;
                        forced = false;
                    }
                    let mut text = l.text;
                    let mut w = l.width;
                    if !has_content && !preserved && cur_x <= ctx.clone_edge(tree, &stack, false) {
                        // A collapsible space at the start of a line is removed.
                        let t = text.trim_start_matches(' ');
                        if t.len() != text.len() {
                            w -= ctx.fonts.measure(&text[..text.len() - t.len()], &adv);
                            text = t.to_string();
                        }
                    }
                    if !text.is_empty() {
                        if preserved || !text.trim().is_empty() {
                            has_content = true;
                        }
                        pieces.push(Piece::Text { node: *id, parent, text, x: cur_x, w });
                        cur_x += w;
                    }
                }
            }
            Item::Atomic(id) => {
                let parent = *stack.last().unwrap_or(&root);
                let (w, _, _) = atomic_box(tree, ctx, *id, &default_run);
                let prun = run_of(ctx, parent, &default_run);
                let wraps = !matches!(mode_of(prun).white_space, 1 | 2);
                if has_content && wraps && cur_x + w > line_w + 0.01 {
                    finish_line(
                        tree, ctx, root, root_m, &default_run, &shift, &mut pieces, &line_open, &stack, cur_x,
                        has_content, forced, left, right, align, &mut y, &mut out,
                    );
                    for (f, side) in pending_floats.drain(..) {
                        place_float(&mut floats, &mut out, f, side, y);
                    }
                    line_open = stack.clone();
                    cur_x = ctx.clone_edge(tree, &stack, false); // AETHERRANGERECTSCARETPOINT (SR1284): a cloned box starts every line with its start edge
                    has_content = false;
                    forced = false;
                    continue; // re-place on the new line (edges may differ)
                }
                pieces.push(Piece::Atomic { node: *id, parent, x: cur_x });
                cur_x += w;
                has_content = true;
            }
            Item::Float(id, side) => {
                let (w, _, _) = atomic_box(tree, ctx, *id, &default_run);
                if cur_x + w <= line_w + 0.01 || !has_content {
                    // Fits beside the current line: placed at its top; the
                    // line's content moves over (pieces are line-relative).
                    place_float(&mut floats, &mut out, *id, *side, y);
                } else {
                    pending_floats.push((*id, *side));
                }
            }
            Item::Break(br) => {
                let (left, right) = edges(&floats, y);
                finish_line(
                    tree, ctx, root, root_m, &default_run, &shift, &mut pieces, &line_open, &stack, cur_x,
                    true, true, left, right, last_align, &mut y, &mut out,
                ); if plaintext { out.line_rtl.resize(out.lines.len(), para_rtl); (align, last_align, para_rtl) = plaintext_align(tree, ctx, &root_run, &items, idx + 1, 0); } // AETHERBIDIPLAINTEXTPERLINE (SR1183): the paragraph after a <br>
                for (f, side) in pending_floats.drain(..) {
                    place_float(&mut floats, &mut out, f, side, y);
                }
                line_open = stack.clone(); y = br_clear(tree, *br, &floats, y, crate::tree::is_rtl(tree, root)); // AETHERFLOATBFC (SR1292): a clearing <br> moves the next line below the floats
                cur_x = ctx.clone_edge(tree, &stack, false); // AETHERRANGERECTSCARETPOINT (SR1284): a cloned box starts every line with its start edge
                has_content = false;
                forced = false;
            }
        }
        idx += 1;
    }
    let (left, right) = edges(&floats, y);
    finish_line(
        tree, ctx, root, root_m, &default_run, &shift, &mut pieces, &line_open, &stack, cur_x, has_content, forced,
        left, right, last_align, &mut y, &mut out,
    ); if plaintext { out.line_rtl.resize(out.lines.len(), para_rtl); } // AETHERBIDIPLAINTEXTPERLINESHAPE (SR1205): the last paragraph's lines
    for (f, side) in pending_floats.drain(..) {
        place_float(&mut floats, &mut out, f, side, y);
    }
    out.height = y;
    if establishes_bfc(tree, root) {
        let fb = floats.iter().map(|f| f.y + f.h).fold(0.0f32, f32::max);
        out.height = out.height.max(fb);
    }
    if let Some((n, w, gap)) = mc {
        out.columns = Some(crate::multicol::balance_ifc(tree, root, &mut out, n, w, gap));
    }
    if crate::writing::is_vertical(vmode) {
        out.vertical = vmode;
        let longest = out
            .frags
            .iter()
            .map(|f| match f {
                Frag::Text { x, width, .. } => x + width,
                Frag::Box { x, w, .. } => x + w,
                Frag::Atomic { node, x, .. } => x + tree.taffy.layout(*node).map(|l| l.size.width).unwrap_or(0.0),
            })
            .fold(0.0f32, f32::max);
        out.inline_extent = if v_fill { v_avail } else { longest.ceil() };
        let (cells, combined) = upright_cells(tree, ctx, &out, &default_run);
        out.upright = cells;
        out.combined = combined;
    }
    out
}

/// The nearest specified value of an inherited paint field, from `id` up the box tree.
fn inherited<H: Host, T>(tree: &LayoutTree<H>, id: NodeId, f: impl Fn(&crate::PaintStyle<H>) -> Option<T>) -> Option<T> {
    let mut cur = Some(id);
    while let Some(c) = cur {
        if let Some(v) = tree.paint_map.get(&c).and_then(&f) {
            return Some(v);
        }
        cur = tree.taffy.parent(c);
    }
    None
}

/// AETHERSTYLE3B (SR115): the upright glyphs of a vertical IFC (`writing::upright` under each text's inherited
/// `text-orientation`): each one's staging cell, from the measured advance of the text before and through it.
/// AETHERSTYLE3C (SR122): a glyph forced upright that is not natively upright is its own fragment, centred in a
/// 1em cell; a `text-combine-upright: all` fragment is one 1em cell (also returned as a [`CombinedCell`] with
/// the scale that fits its glyphs into it).
///
/// [`CombinedCell`]: crate::writing::CombinedCell
fn upright_cells<H: Host, F: Fonts + ?Sized>(
    tree: &LayoutTree<H>,
    ctx: &Ctx<F>,
    il: &InlineLayout,
    fallback: &TextRun,
) -> (Vec<crate::writing::UprightCell>, Vec<crate::writing::CombinedCell>) {
    let mut cells = Vec::new();
    let mut combined = Vec::new();
    if !matches!(il.vertical, crate::writing::VERTICAL_RL | crate::writing::VERTICAL_LR) {
        return (cells, combined);
    }
    for f in &il.frags {
        let Frag::Text { node, text, x, baseline, width } = f else { continue };
        // text-orientation is inherited: the nearest box that sets it
        let orient = inherited(tree, *node, |p| p.text_orientation).unwrap_or(0);
        let combine = inherited(tree, *node, |p| p.text_combine) == Some(true);
        if !combine && !text.chars().any(|c| crate::writing::upright(c, orient)) {
            continue;
        }
        let Some((_, top, h)) = crate::hit::line_of(il, *baseline) else { continue };
        let run = run_of(ctx, *node, fallback);
        let adv = run.advancer();
        if combine {
            let natural = ctx.fonts.measure(text, &adv);
            let cell = crate::writing::UprightCell { x: *x, w: *width, top, h };
            cells.push(cell);
            combined.push(crate::writing::CombinedCell { cell, scale: if natural > *width { *width / natural } else { 1.0 } });
            continue;
        }
        let single = text.chars().count() == 1;
        let mut pen = 0.0f32;
        for (i, c) in text.char_indices() {
            let end = ctx.fonts.measure(&text[..i + c.len_utf8()], &adv);
            if crate::writing::upright(c, orient) {
                if orient == 1 && single && !crate::writing::is_upright_char(c) {
                    let em = run.font_size;
                    let off = ((em - end).max(0.0)) / 2.0;
                    cells.push(crate::writing::UprightCell { x: x - off, w: em, top, h });
                } else {
                    cells.push(crate::writing::UprightCell { x: x + pen, w: (end - pen).max(0.0), top, h });
                }
            }
            pen = end;
        }
    }
    (cells, combined)
}

fn trailing_space_width<F: Fonts + ?Sized>(ctx: &Ctx<F>, node: NodeId, fallback: &TextRun, n: usize) -> f32 {
    let run = run_of(ctx, node, fallback);
    if !ctx.fonts.has_face(run.sel()) {
        return run.font_size * 0.25 * n as f32;
    }
    ctx.fonts.measure(" ", &run.advancer()) * n as f32
}

/// vertical-align shift (down = +) of an atomic box of margin height `h`
/// whose baseline is `base` below its margin top, inside `parent`.
fn atomic_shift<F: Fonts + ?Sized>(ctx: &Ctx<F>, parent: NodeId, fallback: &TextRun, va: (u8, f32), h: f32, base: f32, alt: Option<(f32, f32)>) -> f32 {
    let (h, base) = alt.unwrap_or((h, base)); // AETHERIMGALTVALIGN (SR748): an InlineAlt img aligns by its alt run's line box, as a span does
    let prun = run_of(ctx, parent, fallback);
    let pm = metrics(ctx.fonts, prun);
    match va.0 {
        1 => prun.font_size / 5.0 + 1.0,
        2 => -(prun.font_size / 3.0 + 1.0),
        // middle: the box's vertical midpoint at the parent baseline plus
        // half the parent's x-height.
        3 => -pm.xh / 2.0 - (h / 2.0 - base),
        4 => -pm.a + base,
        5 => pm.d - (h - base),
        8 => -va.1,
        9 => -va.1 * pm.lh,
        _ => 0.0,
    }
}

/// Block formatting context roots contain their floats (§10.6.7).
fn establishes_bfc<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    is_bfc_root(tree, id) // AETHERFLOATBFC (SR1292): the one predicate; the body's containment stays this road's own
        || matches!(tag(tree, id).as_deref(), Some("body"))
}

/// Every IFC root in the tree, children before parents (an inline-block's
/// own lines decide its baseline in the line that holds it).
pub fn roots_post_order<H: Host>(tree: &LayoutTree<H>) -> Vec<NodeId> {
    fn walk<H: Host>(tree: &LayoutTree<H>, id: NodeId, out: &mut Vec<NodeId>) {
        for k in tree.taffy.children(id).unwrap_or_default() {
            walk(tree, k, out);
        }
        if is_ifc_root(tree, id) {
            out.push(id);
        }
    }
    let mut out = Vec::new();
    walk(tree, tree.root_node, &mut out);
    out
}

/// Lays out every IFC; returns (root, content height) and stores the
/// layouts on the tree.
pub(crate) fn layout_all<H: Host, F: Fonts + ?Sized>(tree: &mut LayoutTree<H>, text: &NodeMap<TextRun>, elems: &NodeMap<TextRun>, fonts: &F) -> Vec<(NodeId, f32)> {
    let roots = roots_post_order(tree);
    let mut baselines: NodeMap<f32> = NodeMap::new();
    let mut layouts: NodeMap<InlineLayout> = NodeMap::new();
    let mut heights = Vec::new();
    let floats = tree.paint_map.values().any(|p| p.float.is_some_and(|f| f != 0));
    let clones = tree.paint_map.values().any(|p| p.deco_clone == Some(true));
    let is_root: BTreeSet<u64> = roots.iter().map(|&r| u64::from(r)).collect();
    for &r in &roots {
        let ctx = Ctx { text, elems, baselines: &baselines, fonts, floats, clones };
        let il = layout_root(tree, &ctx, r);
        if let (Some(b), Ok(l)) = (il.last_baseline, tree.taffy.layout(r)) {
            let b = b + l.border.top + l.padding.top;
            baselines.insert(r, b);
            // An inline-block whose lines sit inside a block child: its
            // baseline is that last line's, measured from its own top.
            let mut a = r;
            while let Some(p) = tree.taffy.parent(a) {
                if tree.paint_map.get(&p).and_then(|q| q.display_kind) == Some(2) || is_atomic(tree, p) {
                    if !baselines.contains_key(&p) {
                        let mut off = b;
                        let mut c = r;
                        while c != p {
                            off += tree.taffy.layout(c).map(|l| l.location.y).unwrap_or(0.0);
                            c = tree.taffy.parent(c).unwrap_or(p);
                        }
                        baselines.insert(p, off);
                    }
                    break;
                }
                if is_root.contains(&u64::from(p)) {
                    break;
                }
                a = p;
            }
        }
        heights.push((r, il.height));
        layouts.insert(r, il);
    }
    for (r, il) in &layouts {
        if let Some(c) = il.columns {
            tree.multicol.insert(*r, c);
        }
    }
    tree.inline = layouts;
    heights
}

// ---- AETHERIMGALTBASELINE (LEDGER SR730): an InlineAlt img's baseline is its first alt line's (named tail block) ----

/// AETHERIMGALTBASELINE (SR730): the baseline an InlineAlt img (SR681 / SR707 / SR726) gives the line, from its margin-box
/// top: Chromium lays the alt as ordinary text inside a non-replaced inline, so the box sits on its FIRST line's text
/// baseline, not on its bottom margin edge (the replaced-element rule `atomic_box` keeps for BoxedAlt, the icon-only box
/// and real images: None here). Both painters draw the first alt line from the content-box top at
/// `Fonts::baseline_offset` (host `paint_img_alt_lines` / `draw_text_from`, the ELF's `image_alt_lines`), which
/// [`metrics`]' `off` is, in the img's own run ([`run_of`]: the alt run is the element's run with the alt text).
fn img_alt_baseline<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, id: NodeId, fallback: &TextRun) -> Option<f32> {
    let (_, off) = img_alt_metrics(tree, ctx, id, fallback)?;
    let l = tree.taffy.layout(id).ok()?;
    Some(l.margin.top + l.border.top + l.padding.top + off)
}

// ---- AETHERIMGALTVALIGN (LEDGER SR748): an InlineAlt img's alignment box is its alt run's line box (named tail block) ----

/// AETHERIMGALTVALIGN (SR748): the ONE source of an InlineAlt img's alt metrics: (line height, baseline below the line
/// top) of its first alt line in the img's own run ([`metrics`]' `lh` and `off`), None for every other atomic. Chromium
/// lays the alt inside a non-replaced inline box, whose `vertical-align` arms (blink `InlineLayoutStateStack::
/// ApplyBaselineShift`: middle, text-top, text-bottom) read the box's own font metrics plus leading, never a replaced
/// box's height, so [`atomic_shift`] rebinds its (h, base) to these; [`img_alt_baseline`] reads `off` from here too.
fn img_alt_metrics<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, id: NodeId, fallback: &TextRun) -> Option<(f32, f32)> {
    if !matches!(crate::tree::img_fallback_of(tree, id), crate::tree::ImgFallback::InlineAlt(_)) {
        return None;
    }
    let m = metrics(ctx.fonts, run_of(ctx, id, fallback));
    Some((m.lh, m.off))
}

// ---- AETHERFONTVARIANTSMALLCAPS (LEDGER SR800): the case segments a small-caps run is shaped in (named tail block) ----

/// AETHERFONTVARIANTSMALLCAPS (SR800): the size a synthesized small capital is shaped at, as a fraction of the run's font
/// size (Chromium's `kSmallCapsFontSizeMultiplier = 0.7f`, recalled).
pub const SMALL_CAPS_SCALE: f32 = 0.7;

/// AETHERFONTVARIANTSMALLCAPS (SR800): `text` split as Chromium's SmallCapsIterator splits it (recalled: on
/// `UCHAR_CHANGES_WHEN_UPPERCASED`): maximal byte ranges of characters whose uppercase mapping differs from the
/// character (`true`: shaped uppercased at [`SMALL_CAPS_SCALE`]) and of the rest (`false`: shaped as is, full size).
/// The uppercased text of a small segment can be longer (`ß` is `SS`). AETHERFONTVARIANTCAPSALL (SR806): `all`
/// (all-small-caps / all-petite-caps) puts the uppercase letters in the small segments too; non-letters stay full.
pub fn small_caps_segments(text: &str, all: bool) -> Vec<(core::ops::Range<usize>, bool)> {
    let mut out: Vec<(core::ops::Range<usize>, bool)> = Vec::new();
    for (i, c) in text.char_indices() {
        let mut up = c.to_uppercase();
        let small = !(up.next() == Some(c) && up.next().is_none()) || (all && c.is_uppercase());
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some((r, s)) if *s == small => r.end = end,
            _ => out.push((i..end, small)),
        }
    }
    out
}

/// AETHERFONTVARIANTSMALLCAPS (SR800): the computed `font-variant-caps` of box `id` (a `paint::Caps`, SR806): the nearest
/// specified `PaintStyle::small_caps` up the box tree, else normal. Aether's CSSOM reads it (the `font` shorthand's
/// prefix sets it and is not expanded there).
pub fn small_caps_used<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> crate::paint::Caps {
    inherited(tree, id, |p| p.small_caps).unwrap_or(crate::paint::Caps::Normal)
}

#[cfg(test)]
mod small_caps_tests {
    use super::*;

    #[test]
    fn small_caps_segments_kat() {
        assert_eq!(small_caps_segments("Hello World", false), vec![(0..1, false), (1..5, true), (5..7, false), (7..11, true)]);
        assert_eq!(small_caps_segments("ABC 123", false), vec![(0..7, false)]);
        assert_eq!(small_caps_segments("", false), vec![]);
        let s = "\u{df}";
        assert_eq!(small_caps_segments(s, false), vec![(0..2, true)]);
        assert_eq!(s.to_uppercase(), "SS", "the small segment grows when uppercased");
    }

    #[test]
    fn font_variant_caps_parse_kat() {
        use crate::css::parse_font_variant_caps as p;
        use crate::paint::Caps;
        assert_eq!(p("font-variant-caps", "small-caps"), Some(Caps::SmallCaps));
        assert_eq!(p("font-variant-caps", "normal"), Some(Caps::Normal));
        assert_eq!(p("font-variant-caps", "initial"), Some(Caps::Normal));
        assert_eq!(p("font-variant-caps", "all-small-caps"), Some(Caps::AllSmallCaps));
        assert_eq!(p("font-variant-caps", "inherit"), None);
        assert_eq!(p("font-variant-caps", "bogus"), None);
        assert_eq!(p("font-variant", "small-caps"), Some(Caps::SmallCaps));
        assert_eq!(p("font-variant", "common-ligatures small-caps"), Some(Caps::SmallCaps));
        assert_eq!(p("font-variant", "normal"), Some(Caps::Normal));
        assert_eq!(p("font-variant", "none"), Some(Caps::Normal));
        assert_eq!(p("font-variant", "oldstyle-nums"), Some(Caps::Normal), "the shorthand resets its caps longhand");
        assert_eq!(p("font-variant", "petite-caps"), Some(Caps::PetiteCaps));
    }
}

// ---- AETHERFONTVARIANTCAPSALL (LEDGER SR806): the seven caps keywords, the derived mask and the all-* split (named tail block) ----

#[cfg(test)]
mod caps_all_tests {
    use super::*;
    use crate::paint::{small_caps_synth, Caps, CAPS_ALL, CAPS_NO_SYNTH, CAPS_SMALL};

    /// AETHERFONTVARIANTCAPSALL (SR806): css-fonts-4 §6.6's seven longhand keywords, `font-variant`'s caps half.
    #[test]
    fn caps_parse_seven_kat() {
        use crate::css::parse_font_variant_caps as p;
        let all = [
            ("normal", Caps::Normal), ("small-caps", Caps::SmallCaps), ("all-small-caps", Caps::AllSmallCaps),
            ("petite-caps", Caps::PetiteCaps), ("all-petite-caps", Caps::AllPetiteCaps), ("unicase", Caps::Unicase),
            ("titling-caps", Caps::TitlingCaps),
        ];
        for (k, c) in all {
            assert_eq!(p("font-variant-caps", k), Some(c), "{k}");
            assert_eq!(p("font-variant-caps", &k.to_ascii_uppercase()), Some(c), "{k} is ASCII case-insensitive");
            assert_eq!(Caps::of(c.word()), Some(c), "{k}: word round-trips");
        }
        assert_eq!(p("font-variant", "all-small-caps"), Some(Caps::AllSmallCaps));
        assert_eq!(p("font-variant", "common-ligatures petite-caps"), Some(Caps::PetiteCaps));
        assert_eq!(p("font-variant", "normal"), Some(Caps::Normal));
        assert_eq!(p("font-variant-caps", "bogus"), None);
        assert_eq!(p("font-variant-caps", "inherit"), None);
    }

    /// AETHERFONTVARIANTCAPSALL (SR806): the mask derived from the stored value: petite as its small twin, the all-*
    /// pair with `CAPS_ALL`, unicase / titling-caps nothing; `font-synthesis-small-caps: none` turns all four off (a
    /// child's `normal` under an all-small-caps parent: the engine test `font_variant_caps_unicase_titling_plain`).
    #[test]
    fn caps_mask_kat() {
        assert_eq!(Caps::SmallCaps.mask(), CAPS_SMALL);
        assert_eq!(Caps::PetiteCaps.mask(), CAPS_SMALL);
        assert_eq!(Caps::AllSmallCaps.mask(), CAPS_SMALL | CAPS_ALL);
        assert_eq!(Caps::AllPetiteCaps.mask(), CAPS_SMALL | CAPS_ALL);
        for c in [Caps::Normal, Caps::Unicase, Caps::TitlingCaps] {
            assert_eq!(c.mask(), 0, "{c:?}");
        }
        for c in [Caps::SmallCaps, Caps::PetiteCaps, Caps::AllSmallCaps, Caps::AllPetiteCaps] {
            assert_eq!(small_caps_synth(c.mask()), c.mask(), "{c:?} synthesizes");
            assert_eq!(small_caps_synth(c.mask() | CAPS_NO_SYNTH), 0, "{c:?} under synthesis none");
        }
    }

    /// AETHERFONTVARIANTCAPSALL (SR806): `all` joins the uppercase letters to the small segments; a space or a digit
    /// stays full size, so it splits them (TRUE of the rule: Chromium's split on the lowercased text, recalled).
    #[test]
    fn small_caps_segments_all_kat() {
        assert_eq!(small_caps_segments("Hello", true), vec![(0..5, true)]);
        assert_eq!(small_caps_segments("Hello World", true), vec![(0..5, true), (5..6, false), (6..11, true)]);
        assert_eq!(small_caps_segments("ABC 123", true), vec![(0..3, true), (3..7, false)]);
        assert_eq!(small_caps_segments("Hello", false), vec![(0..1, false), (1..5, true)]);
    }
}

// ---- AETHERTEXTALIGNJUSTIFY (LEDGER SR1057): css-text-3 §7.1 text-align: justify stretches a line's word gaps (named tail block) ----

/// AETHERTEXTALIGNJUSTIFY (SR1057): css-text-3 §7.1 — under `text-align: justify` (local align 3 ltr / 4 rtl) a line
/// that did not end at a forced break is stretched to the line box: its free space is divided over its word gaps
/// (U+0020). A `Piece::Text` holds a whole line chunk of one text node, so each one is first split into word pieces
/// (the space stays on the preceding word, so a node's frags still concatenate to its text; x from the run's own
/// advancer); every piece after the k-th gap moves by k * free / N. A line with no gap is left as start. Returns the
/// free space left for `dx` and the stretched content width. The paragraph's last line comes in as start through
/// [`justify_last`].
#[allow(clippy::too_many_arguments)] fn justify_line<F: Fonts + ?Sized>(
    ctx: &Ctx<F>,
    default_run: &TextRun,
    pcs: &mut Vec<Piece>,
    align: u8,
    forced: bool,
    free: f32,
    content_w: f32, justify: u8, // AETHERTEXTJUSTIFY (SR1156): css-text-3 §7.4 text-justify (0 auto, 1 none, 2 inter-word, 3 inter-character)
) -> (f32, f32) {
    if !matches!(align, 3..=6) || (forced && align < 5) || free <= 0.0 || justify == 1 { // AETHERTEXTJUSTIFY (SR1156): none leaves the line start-aligned
        return (free, content_w);
    }
    let mut split: Vec<Piece> = Vec::with_capacity(pcs.len());
    for p in pcs.drain(..) {
        let Piece::Text { node, parent, text, x, w } = p else {
            split.push(p);
            continue;
        };
        let adv = run_of(ctx, node, default_run).advancer();
        let mut start = 0;
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b' ' {
                while i < b.len() && b[i] == b' ' {
                    i += 1;
                }
                if i < b.len() {
                    let px = if start == 0 { 0.0 } else { ctx.fonts.measure(&text[..start], &adv) };
                    split.push(Piece::Text { node, parent, text: text[start..i].to_string(), x: x + px, w: ctx.fonts.measure(&text[start..i], &adv) });
                    start = i;
                }
            } else {
                i += 1;
            }
        }
        if start == 0 {
            split.push(Piece::Text { node, parent, text, x, w });
        } else {
            let px = ctx.fonts.measure(&text[..start], &adv);
            split.push(Piece::Text { node, parent, text: text[start..].to_string(), x: x + px, w: (w - px).max(0.0) });
        }
    }
    let mut split = justify_clusters(ctx, default_run, split, justify); let last = split.iter().rposition(|p| match p { // AETHERTEXTJUSTIFY (SR1156): inter-character splits the word pieces at grapheme clusters
        Piece::Text { text, .. } => !text.trim_end_matches(' ').is_empty(),
        Piece::Atomic { .. } => true,
        _ => false,
    });
    let is_gap = |i: usize, p: &Piece| (if justify == 3 { matches!(p, Piece::Atomic { .. }) || matches!(p, Piece::Text { text, .. } if !text.is_empty()) } else { matches!(p, Piece::Text { text, .. } if text.ends_with(' ')) }) && last.is_some_and(|l| i < l); // AETHERTEXTJUSTIFY (SR1156): inter-character: every unit before the last
    let n = split.iter().enumerate().filter(|(i, p)| is_gap(*i, p)).count();
    if n == 0 {
        *pcs = split;
        return (free, content_w);
    }
    let per = free / n as f32;
    let mut acc = 0.0f32;
    for i in 0..split.len() {
        let gap = is_gap(i, &split[i]);
        match &mut split[i] {
            Piece::Open { x, .. } | Piece::Close { x, .. } | Piece::Text { x, .. } | Piece::Atomic { x, .. } => *x += acc,
        }
        if gap {
            acc += per;
        }
    }
    *pcs = split;
    (0.0, content_w + free)
}

/// AETHERTEXTALIGNJUSTIFY (SR1057): the paragraph's last line is not justified (text-align-last auto): justify ltr
/// (3) places it at the left, justify rtl (4) at the right; every other code is unchanged.
fn justify_last(align: u8) -> u8 {
    match align {
        3 => 0,
        4 => 2,
        a => a,
    }
}

// ---- AETHERTEXTALIGNLAST (LEDGER SR1062): css-text-3 §7.2 text-align-last places the last line and every forced-break line (named tail block) ----

/// AETHERTEXTALIGNLAST (SR1062): a `text-align` code (or a `text-align-last` code: the same table) to the local line
/// alignment against the paragraph direction (css-text-3 §6.1): 0 left, 1 center, 2 right, 3 justify ltr, 4 justify rtl
/// (moved verbatim from the head of `layout`).
fn align_code(code: u8, rtl: bool) -> u8 {
    match (code, rtl) {
        (1, _) => 1, (8, rtl) => 3 + rtl as u8, // AETHERTEXTALIGNJUSTIFY (SR1057): 3 justify ltr, 4 justify rtl
        (2, _) | (0, true) | (3, false) => 2,
        _ => 0,
    }
}

/// AETHERTEXTALIGNLAST (SR1062): css-text-3 §7.2 — the alignment of the paragraph's last line and of every line that
/// ends at a forced break. `auto` (None) keeps SR1057's rule ([`justify_last`]: justify places it at the start, every
/// other code unchanged); `justify` is 5 ltr / 6 rtl, which [`justify_line`] stretches even on a forced line; any other
/// code goes through [`align_code`], whatever `text-align` is.
fn last_line_align(align: u8, last: Option<u8>, rtl: bool) -> u8 {
    match last {
        None => justify_last(align),
        Some(8) => 5 + rtl as u8,
        Some(c) => align_code(c, rtl),
    }
}

// ---- AETHERTEXTJUSTIFY (LEDGER SR1156): css-text-3 §7.4 text-justify inter-character splits the word pieces at grapheme clusters (named tail block) ----

/// AETHERTEXTJUSTIFY (SR1156): under `text-justify: inter-character` (3) every `Piece::Text` [`justify_line`] made (one
/// word, its trailing space kept) is split into one piece per grapheme cluster (`font_core::grapheme::clusters`, UAX #29:
/// a combining cluster is never split), x from the run's own measurer over the piece's prefix (one incremental measure
/// per cluster), the last cluster taking the rest of the piece's width; [`justify_line`] then spreads its free space over
/// every unit gap. A piece holding a cursive-joining character (Arabic, Syriac, N'Ko, Mongolian) stays one unit
/// (css-text-3 §7.4: cursive scripts take no inter-character gaps). The `Fonts` seam exposes no shaped clusters, so a
/// ligature spanning two clusters is drawn as two pieces (AETHER-TEXT-JUSTIFY-LIGATURE owed). Any other code: unchanged.
fn justify_clusters<F: Fonts + ?Sized>(ctx: &Ctx<F>, default_run: &TextRun, split: Vec<Piece>, justify: u8) -> Vec<Piece> {
    if justify != 3 {
        return split;
    }
    let cursive = |c: char| matches!(c as u32, 0x0600..=0x06FF | 0x0700..=0x074F | 0x0750..=0x077F | 0x07C0..=0x07FF | 0x08A0..=0x08FF | 0x1800..=0x18AF);
    let mut out: Vec<Piece> = Vec::with_capacity(split.len());
    for p in split {
        let Piece::Text { node, parent, text, x, w } = p else {
            out.push(p);
            continue;
        };
        let cl = font_core::grapheme::clusters(&text);
        if cl.len() < 2 || text.chars().any(cursive) {
            out.push(Piece::Text { node, parent, text, x, w });
            continue;
        }
        let adv = run_of(ctx, node, default_run).advancer();
        let mut px = 0.0f32;
        for (k, &(a, b)) in cl.iter().enumerate() {
            let next = if k + 1 == cl.len() { w } else { ctx.fonts.measure(&text[..b], &adv) };
            out.push(Piece::Text { node, parent, text: text[a..b].to_string(), x: x + px, w: (next - px).max(0.0) });
            px = next;
        }
    }
    out
}

// ---- AETHERTEXTALIGNLASTPRE (LEDGER SR1161): css-text-3 §7.2 a preserved newline is a forced break (named tail block) ----

/// AETHERTEXTALIGNLASTPRE (SR1161): [`Fonts::break_lines`] over one text run, with each returned line's forced-break
/// mark: true when the line ends at a preserved U+000A (white-space pre / pre-wrap / pre-line / break-spaces, the modes
/// [`crate::lines::forced_breaks`] splits), so the line finish treats it as a `<br>` line ([`justify_line`] leaves it,
/// [`last_line_align`] places it) and a wrapped line of those modes as a wrapped line. The breaker splits those modes
/// into paragraphs at '\n' and opens a new line per paragraph, so breaking each paragraph alone (the first at
/// `start_x` / `prior` with `lead`, the last with `trail`, the rest at 0 with neither) returns the same lines (the
/// `break_marked_equals_one_call` KAT); the last line of every paragraph but the last is marked. Any other mode is the
/// one call, unmarked.
fn break_marked<F: Fonts + ?Sized>(fonts: &F, text: &str, mode: &crate::TextMode, adv: &crate::Adv, max_w: f32, start_x: f32, prior: bool) -> (Vec<crate::Line>, Vec<bool>) {
    if !crate::lines::forced_breaks(mode) {
        let lines = fonts.break_lines(text, mode, adv, max_w, start_x, 1, prior);
        let n = lines.len();
        return (lines, vec![false; n]);
    }
    let paras: Vec<&str> = text.split('\n').collect();
    let last = paras.len() - 1;
    let (mut lines, mut marks): (Vec<crate::Line>, Vec<bool>) = (Vec::new(), Vec::new());
    for (pi, para) in paras.into_iter().enumerate() {
        let m = crate::TextMode { lead: mode.lead && pi == 0, trail: mode.trail && pi == last, ..*mode };
        let (sx, pr) = if pi == 0 { (start_x, prior) } else { (0.0, false) };
        let ls = fonts.break_lines(para, &m, adv, max_w, sx, 1, pr);
        let n = ls.len();
        marks.extend((0..n).map(|k| pi < last && k + 1 == n));
        lines.extend(ls);
    }
    (lines, marks)
}

#[cfg(test)]
mod break_marked_kat {
    use super::break_marked;
    use crate::prelude::*;
    use crate::{Adv, FontSel, Fonts, TextMode};

    /// 5 px per char (the tests' fixed advance at 10px), ascent 8 / descent 2.
    struct Mono;
    impl Fonts for Mono {
        fn has_face(&self, _sel: FontSel) -> bool {
            true
        }
        fn measure(&self, run: &str, _adv: &Adv) -> f32 {
            run.chars().count() as f32 * 5.0
        }
        fn line_metrics(&self, _sel: FontSel, _size: f32) -> (f32, f32, f32) {
            (8.0, 2.0, 0.0)
        }
        fn x_height(&self, _sel: FontSel, _size: f32) -> f32 {
            5.0
        }
    }

    /// AETHERTEXTALIGNLASTPRE (SR1161, the seat's MEASURE condition 1): over a corpus (leading / trailing / doubled
    /// '\n', leading spaces, a tab, a long unbreakable word, a hyphen) in every white-space mode, with lead / trail /
    /// start_x / prior on and off, break_marked's lines are the one break_lines call's lines exactly (text and width);
    /// a forced-break mode marks exactly one line per '\n' (each paragraph's last), every other mode none.
    #[test]
    fn break_marked_equals_one_call() {
        let corpus = [
            "aa bb\ncc dd ee ff gg hh ii jj kk ll mm nn oo pp qq rr",
            "\naa bb",
            "aa bb\n",
            "aa\n\nbb cc",
            "\n\n",
            "",
            "   lead spaces\n  and more   spaces here",
            "tab\tstop\nx",
            "unbreakablewordthatislongerthantheline aa\nbb unbreakablewordthatislongerthantheline",
            "well-known short-lived\n words  ",
        ];
        let adv = Adv::new(FontSel::default(), 10.0, 0.0);
        for ws in 0..6u8 {
            for ow in [0u8, 1] {
                for (lead, trail) in [(false, false), (true, false), (false, true), (true, true)] {
                    for (sx, prior) in [(0.0f32, false), (30.0, true), (30.0, false)] {
                        for t in corpus {
                            let mode = TextMode { white_space: ws, overflow_wrap: ow, lead, trail, ..Default::default() };
                            let one = Mono.break_lines(t, &mode, &adv, 60.0, sx, 1, prior);
                            let (got, marks) = break_marked(&Mono, t, &mode, &adv, 60.0, sx, prior);
                            assert_eq!(got, one, "ws {ws} ow {ow} lead {lead} trail {trail} sx {sx} prior {prior}: {t:?}");
                            assert_eq!(marks.len(), got.len(), "one mark per line: {t:?}");
                            let want = if matches!(ws, 2..=5) { t.matches('\n').count() } else { 0 };
                            assert_eq!(marks.iter().filter(|m| **m).count(), want, "ws {ws}: one mark per newline: {t:?}");
                            assert!(!marks.last().copied().unwrap_or(false), "the run's last line is never marked: {t:?}");
                        }
                    }
                }
            }
        }
        let mode = TextMode { white_space: 3, ..Default::default() };
        let (l, m) = break_marked(&Mono, "aa bb\ncc dd ee ff gg hh", &mode, &adv, 60.0, 0.0, false);
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["aa bb", "cc dd ee ff ", "gg hh"]);
        assert_eq!(m, vec![true, false, false], "only the newline line is marked; the wrapped one is not");
    }
}

// ---- AETHERBIDIPLAINTEXTPERLINE (LEDGER SR1183): unicode-bidi: plaintext aligns each paragraph by its own first strong character (named tail block) ----

/// AETHERBIDIPLAINTEXTPERLINE (SR1183): css-writing-modes-3 §2.4.1 / UAX #9 P1-P3 under `unicode-bidi: plaintext`: the
/// paragraph that starts at `items[from]` (in a text item, after its first `skip_nl` newlines) takes its own direction
/// from its first character of Bidi_Class L (ltr) or R / AL (rtl) (font_core's UCD table), scanning the IFC's own items
/// up to the paragraph's end: a preserved newline ([`crate::lines::forced_breaks`], SR1161's paragraph split) or a
/// `<br>`. Inline boxes the UA tag road makes isolates ([`crate::unicode_bidi_tag`] 2 / 4 / 5 with no author value) are
/// skipped as SR1160's `first_strong_rtl` skips them; atomics and floats are neutral. No strong character: the block's
/// own resolution (`root_run.mode.rtl`, SR1160; AETHER-BIDI-PLAINTEXT-NEUTRAL-PARA owed). Returns the line finish's
/// (`text-align`, last / forced line) codes for that direction, and the direction itself, which the IFC stamps on the
/// paragraph's lines (`InlineLayout::line_rtl`, AETHERBIDIPLAINTEXTPERLINESHAPE SR1205) for the painter's glyph order.
fn plaintext_align<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, root_run: &TextRun, items: &[Item], from: usize, skip_nl: usize) -> (u8, u8, bool) {
    use font_core::bidi::BidiClass;
    let mut found = None;
    let mut iso = 0usize;
    'scan: for (k, it) in items.iter().enumerate().skip(from) {
        match it {
            Item::Break(_) => break,
            Item::Open(id) if iso > 0 || tree.node_map.get(id).is_some_and(|n| matches!(crate::unicode_bidi_tag(&tag(tree, *id).unwrap_or_default(), None, n), 2 | 4 | 5)) => iso += 1,
            Item::Close(_) if iso > 0 => iso -= 1,
            Item::Text(id) => {
                let Some(run) = ctx.text.get(id) else { continue };
                let nl = crate::lines::forced_breaks(&mode_of(run));
                let text = if k == from { run.text.splitn(skip_nl + 1, '\n').nth(skip_nl).unwrap_or("") } else { run.text.as_str() };
                for ch in text.chars() {
                    if nl && ch == '\n' {
                        break 'scan;
                    }
                    if iso > 0 {
                        continue;
                    }
                    match font_core::bidi::bidi_class(ch) {
                        BidiClass::L => found = Some(false),
                        BidiClass::R | BidiClass::AL => found = Some(true),
                        _ => continue,
                    }
                    break 'scan;
                }
            }
            _ => {}
        }
    }
    let rtl = found.unwrap_or(root_run.mode.rtl);
    let align = align_code(root_run.text_align, rtl);
    (align, last_line_align(align, root_run.text_align_last, rtl), rtl)
}

// ---- AETHERFLOATBFC (LEDGER SR1292): the one float fit, the BFC predicate and the floats around an IFC (named tail block) ----

/// AETHERFLOATBFC (SR1292): the line edges (left, right) at `y` in an `avail` wide content box that the floats leave
/// free (CSS 2.2 §9.5: a float shortens every line box beside it). The inline road's `edges` and the block flow's
/// `tree::float_flow` both read it.
pub(crate) fn float_edges(floats: &[Float], y: f32, avail: f32) -> (f32, f32) {
    let mut l = 0.0f32;
    let mut r = avail;
    for f in floats {
        if y >= f.y && y < f.y + f.h {
            if f.side == 1 {
                l = l.max(f.x + f.w);
            } else {
                r = r.min(f.x);
            }
        }
    }
    (l, r.max(l))
}

/// AETHERFLOATBFC (SR1292): where a `w` wide margin box on `side` (1 left, else right) goes at or below `y`: (x, y),
/// moving down past floats until it fits (§9.5.1 rule 8 approximation). The inline road's `place_float` and the block
/// flow's `tree::float_flow` (floats, and a BFC box's drop below) both call it.
pub(crate) fn float_fit(floats: &[Float], w: f32, side: u8, y: f32, avail: f32) -> (f32, f32) {
    let mut fy = y;
    loop {
        let (l, r) = float_edges(floats, fy, avail);
        if r - l >= w || floats.iter().all(|f| fy >= f.y + f.h) {
            return (if side == 1 { l } else { r - w }, fy);
        }
        fy = floats.iter().filter(|f| f.y + f.h > fy).map(|f| f.y + f.h).fold(f32::MAX, f32::min);
    }
}

/// AETHERFLOATBFC (SR1292): `id` establishes a block formatting context (CSS 2.2 §9.4.1, css-display-3 §2.3): an
/// inline-block, overflow other than visible, a float, an absolutely positioned / fixed box, `display: flow-root`, a
/// flex / grid container or item, a table cell. It contains its floats (§10.6.7), keeps its children's margins apart
/// (collapse.rs) and is placed beside a float rather than under it (`tree::float_flow`).
pub(crate) fn is_bfc_root<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    let p = tree.paint_map.get(&id);
    p.and_then(|p| p.display_kind) == Some(2)
        || p.and_then(|p| p.clip).unwrap_or(false)
        || p.and_then(|p| p.float).is_some_and(|f| f != 0)
        || matches!(p.and_then(|p| p.position_kind), Some(2 | 3))
        || p.and_then(|p| p.flow_root) == Some(true)
        || p.and_then(|p| p.flex_container) == Some(true)
        || tree.taffy.parent(id).and_then(|q| tree.paint_map.get(&q)).and_then(|q| q.flex_container) == Some(true)
        || matches!(tag(tree, id).as_deref(), Some("td" | "th"))
}

/// AETHERFLOATBFC (SR1292): the block-level floats (`blockwidth::is_block_float`) of the block flows `root` sits in, up
/// to its nearest BFC root, in `root`'s content-box space: a plain block's lines are shortened by a float beside it, at
/// any depth of plain blocks (§9.5). Only floats BEFORE the root's branch in tree order count: a later float is placed
/// from this root's height, so seeing it would let the two feed each other. A BFC root sees none (it is narrowed).
fn outer_floats<H: Host>(tree: &LayoutTree<H>, root: NodeId) -> Vec<Float> {
    let mut out = Vec::new();
    if establishes_bfc(tree, root) {
        return out;
    }
    let rl = *tree.taffy.unrounded_layout(root);
    let (mut ox, mut oy) = (rl.border.left + rl.padding.left, rl.border.top + rl.padding.top);
    let mut cur = root;
    while let Some(p) = tree.taffy.parent(cur) {
        let cl = *tree.taffy.unrounded_layout(cur);
        (ox, oy) = (ox + cl.location.x, oy + cl.location.y);
        let mut rtl = None; // AETHERDEEP (SR10595): `is_rtl` walks to the root: only for a float, or a line costs its depth squared
        for k in tree.taffy.children(p).unwrap_or_default().into_iter().take_while(|k| *k != cur) {
            let kl = *tree.taffy.unrounded_layout(k);
            if !crate::blockwidth::is_block_float(tree, k) {
                continue;
            }
            let side = crate::css::float_side(tree.paint_map.get(&k).and_then(|q| q.float).unwrap_or(0), *rtl.get_or_insert_with(|| crate::tree::is_rtl(tree, p)));
            out.push(Float { side, x: kl.location.x - kl.margin.left - ox, y: kl.location.y - kl.margin.top - oy, w: kl.size.width + kl.margin.left + kl.margin.right, h: kl.size.height + kl.margin.top + kl.margin.bottom });
        }
        if is_bfc_root(tree, p) {
            break;
        }
        cur = p;
    }
    out
}

/// AETHERFLOATBFC (SR1292): CSS 2.2 §9.5.2 on a `<br>` (`clear` from CSS or the HTML `clear` attribute, `tree::br_clear_hint`):
/// the line after it starts below the floats it clears, those of this root and of the block flows around it.
fn br_clear<H: Host>(tree: &LayoutTree<H>, br: NodeId, floats: &[Float], y: f32, rtl: bool) -> f32 {
    let c = crate::css::clear_side(tree.paint_map.get(&br).and_then(|p| p.clear).unwrap_or(0), rtl);
    if c == 0 {
        return y;
    }
    floats.iter().filter(|f| c == 3 || f.side == c).map(|f| f.y + f.h).fold(y, f32::max)
}

// ---- AETHERTEXTELLIPSISCLAMP (LEDGER SR1267): the text-overflow / line-clamp cutter over the finished line boxes, and the clamped auto height (named tail block) ----

/// AETHERTEXTELLIPSISCLAMP (SR1267): a box's line clamp count (`PaintStyle::line_clamp` without the `-webkit-box`
/// bit), None for `none` / unset.
pub fn clamp_of<H: Host>(p: &crate::PaintStyle<H>) -> Option<u32> {
    p.line_clamp.map(|n| n & !crate::css::CLAMP_WEBKIT_BOX).filter(|&n| n > 0)
}

/// AETHERTEXTELLIPSISCLAMP (SR1267): what the painter does with one text fragment instead of drawing it as laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextCut {
    /// Not painted: it sits on a line the clamp dropped, or after the ellipsis on its line.
    Hide,
    /// Paint `text[..n]`, then the ellipsis.
    Cut(usize),
}

fn cut_line_of(il: &InlineLayout, baseline: f32) -> Option<usize> {
    il.lines.iter().position(|&(t, h, _)| baseline >= t - 0.01 && baseline <= t + h + 0.01)
}

/// A char boundary the cut may take: not before a combining mark, a ZWJ or a variation selector (so a base and its
/// marks stay together: the grapheme approximation).
fn cut_boundary(text: &str, b: usize) -> bool {
    text[b..].chars().next().is_none_or(|c| !matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}' | '\u{FE20}'..='\u{FE2F}' | '\u{200D}'))
}

/// AETHERTEXTELLIPSISCLAMP (SR1267): css-overflow-3 §5 `text-overflow: ellipsis` and css-overflow-4 line-clamp, decided
/// at paint over the FINISHED line boxes (no relayout; the fragments, so the scroll extent and the DOM text, stay as
/// laid out). `cw` = the root's content width, `ellipsis` = text-overflow is ellipsis and the inline axis does not
/// overflow visibly, `clamp` = the line count, `ell_w` = the ellipsis advance, `measure` = the fragment's advancer.
/// A line takes the ellipsis when its text ends past `cw` (ellipsis on) or it is line N of a clamp that dropped
/// lines; the ellipsis follows the leftmost text fragment crossing `cw - ell_w` (else, on a fitting clamp line, the
/// line's last one), cut at the longest boundary that fits; the fragments after it on the line are hidden. None =
/// paint as laid out.
pub fn text_cut(il: &InlineLayout, fi: usize, cw: f32, ellipsis: bool, clamp: Option<u32>, ell_w: f32, measure: &dyn Fn(&str) -> f32) -> Option<TextCut> {
    let Some(Frag::Text { text, x, baseline, .. }) = il.frags.get(fi) else { return None };
    let li = cut_line_of(il, *baseline)?;
    let clamped = clamp.map(|n| n as usize).filter(|&n| il.lines.len() > n);
    if clamped.is_some_and(|n| li >= n) {
        return Some(TextCut::Hide);
    }
    let forced = clamped == Some(li + 1);
    if !forced && !ellipsis {
        return None;
    }
    let texts: Vec<(usize, f32, f32)> = il.frags.iter().enumerate().filter_map(|(i, f)| match f {
        Frag::Text { x, width, baseline, .. } if cut_line_of(il, *baseline) == Some(li) => Some((i, *x, x + width)),
        _ => None,
    }).collect();
    let end = texts.iter().fold(f32::MIN, |m, t| m.max(t.2));
    if !forced && end <= cw + 0.5 {
        return None;
    }
    let limit = cw - ell_w;
    let target = texts.iter().filter(|t| t.2 > limit + 0.01).min_by(|a, b| a.1.total_cmp(&b.1)).or_else(|| texts.iter().max_by(|a, b| a.2.total_cmp(&b.2)))?;
    if fi != target.0 {
        return (*x >= target.1).then_some(TextCut::Hide);
    }
    if x + measure(text) <= limit + 0.01 {
        return Some(TextCut::Cut(text.len()));
    }
    let bounds: Vec<usize> = text.char_indices().map(|(b, _)| b).filter(|&b| b > 0 && cut_boundary(text, b)).collect();
    let fits = bounds.partition_point(|&b| x + measure(&text[..b]) <= limit + 0.01);
    Some(TextCut::Cut(if fits == 0 { 0 } else { bounds[fits - 1] }))
}

/// AETHERTEXTELLIPSISCLAMP (SR1267): an IFC root's auto content height under a line clamp: the bottom of line N when
/// the root has more than N line boxes, else `h` (called on `tree.rs` `passes`' IFC height, which it saves and
/// restores). A real flex container is never an IFC root, so it ignores the clamp.
pub(crate) fn line_clamp_height<H: Host>(tree: &LayoutTree<H>, id: NodeId, h: f32) -> f32 {
    let Some(n) = tree.paint_map.get(&id).and_then(clamp_of).map(|n| n as usize) else { return h };
    match tree.inline.get(&id).filter(|il| il.lines.len() > n).map(|il| il.lines[n - 1]) {
        Some((t, lh, _)) => (t + lh).min(h),
        None => h,
    }
}

// ---- AETHERLINEBREAKFACTS (LEDGER SR1281): break opportunities across inline element boundaries (named tail block) ----

/// AETHERLINEBREAKFACTS (SR1281): css-text-3 §5.1 / UAX #14 — a break opportunity does not depend on inline element
/// boundaries. True when the line so far (`pieces`) ends at a soft wrap opportunity before `text`, the next run: the
/// nearest text piece ends in a space or U+200B, or UAX #14 (`font_core::linebreak`, the oracle `soft_pieces` asks)
/// allows a break between its last two characters and the run's first two ("well-" + "known", "中" + "文"; never
/// "ab" + "cd"); an empty `<wbr>` between them is one too. An atomic inline answers false (today's: atomics carry their
/// own opportunity in the formatter's Atomic arm). The breaker's `glued` reads it (fonts/lines.rs, layout_core lines.rs).
fn break_before<H: Host>(tree: &LayoutTree<H>, pieces: &[Piece], text: &str) -> bool {
    for p in pieces.iter().rev() {
        match p {
            Piece::Text { text: prev, .. } => {
                if prev.ends_with([' ', '\u{200b}']) {
                    return true;
                }
                let head: Vec<char> = text.trim_start().chars().take(2).collect();
                let tail: Vec<char> = prev.chars().rev().take(2).collect();
                if head.is_empty() || tail.is_empty() {
                    return false;
                }
                let joined: String = tail.iter().rev().chain(head.iter()).collect();
                return font_core::linebreak::breaks(&joined).get(tail.len()).is_some_and(|b| *b == font_core::linebreak::Break::Allowed);
            }
            Piece::Open { node, .. } | Piece::Close { node, .. } if tag(tree, *node).as_deref() == Some("wbr") => return true,
            Piece::Atomic { .. } => return false,
            _ => {}
        }
    }
    false
}

/// AETHERLINEBREAKFACTS (SR1281): an inline box whose first content wraps starts on the line that content lands on
/// (no empty fragment on the line before). When the run's first line came back empty, the trailing Open pieces of the
/// line in progress (nested Opens together, in order; none when anything follows them, a lead space included, or when
/// nothing precedes them) leave it: `cur_x` rewinds to the first one's margin edge so the finished line ends before
/// it. Returns their nodes, or None (nothing to carry: the formatter goes on as today).
fn carry_open<H: Host>(tree: &LayoutTree<H>, pieces: &mut Vec<Piece>, cur_x: &mut f32) -> Option<Vec<NodeId>> {
    let k = pieces.iter().rposition(|p| !matches!(p, Piece::Open { .. }))? + 1;
    if k == pieces.len() {
        return None;
    }
    let mut ids: Vec<NodeId> = Vec::new();
    for p in pieces.split_off(k) {
        if let Piece::Open { node, x } = p {
            if ids.is_empty() {
                *cur_x = x - tree.taffy.layout(node).map(|l| l.margin.left).unwrap_or(0.0);
            }
            ids.push(node);
        }
    }
    Some(ids)
}

/// AETHERLINEBREAKFACTS (SR1281): re-opens the carried boxes at the start of the new line as the Open arm does (margin,
/// the piece, border and padding: counted once, in the new line's fit) and drops them from the boxes the line continues.
fn reopen<H: Host>(tree: &LayoutTree<H>, ids: &[NodeId], pieces: &mut Vec<Piece>, line_open: &mut Vec<NodeId>, cur_x: &mut f32, has_content: &mut bool) {
    line_open.retain(|n| !ids.contains(n));
    for &id in ids {
        let (ml, bl, pl) = tree.taffy.layout(id).map(|l| (l.margin.left, l.border.left, l.padding.left)).unwrap_or_default();
        *cur_x += ml;
        pieces.push(Piece::Open { node: id, x: *cur_x });
        *cur_x += bl + pl;
        if bl + pl + ml > 0.0 {
            *has_content = true;
        }
    }
}

// ---- AETHERTEXTINDENTFIRSTLINE (LEDGER SR1282): the first formatted line's start edge: text-indent and an inside marker (named tail block) ----

/// AETHERTEXTINDENTFIRSTLINE (SR1282): how far the start edge of the line at top `y` moves: css-text-3 §7.1 `text-indent`
/// (inherited, so each IFC root reads its own; a percentage of the root's content width `avail_w`; negative allowed;
/// `hanging` indents every line but the first) plus, on the first line, css-lists-3 §3.1 an inside bullet's advance
/// ("• " in the item's font, Chromium's inside marker text). The first formatted line is the one at top 0: `layout_root`
/// advances `y` only when it finishes a line with content or a forced break, so leading collapsed whitespace, an empty
/// inline or a float beside the line leave the next content line first.
pub(crate) fn first_line_shift<H: Host, F: Fonts + ?Sized>(tree: &LayoutTree<H>, ctx: &Ctx<F>, root: NodeId, avail_w: f32, y: f32) -> f32 {
    let first = y <= 0.0;
    let mut d = match inherited(tree, root, |p| p.text_indent) {
        Some((v, pct, hanging)) if first != hanging => if pct { v * (avail_w - 0.01).max(0.0) / 100.0 } else { v },
        _ => 0.0,
    };
    if first && marker_inside(tree, root) {
        let dflt = TextRun { font_size: 16.0, ..Default::default() };
        let run = run_of(ctx, root, &dflt);
        if ctx.fonts.has_face(run.sel()) {
            d += ctx.fonts.measure("\u{2022} ", &run.advancer());
        }
    }
    d
}

/// AETHERTEXTINDENTFIRSTLINE (SR1282): `layout_root`'s `edges` (the float-shortened start `l` and end `r` of the line at
/// top `y`) with [`first_line_shift`] taken off the start side: the left in LTR, the right in RTL. The breaker sees the
/// shorter (or, negative, longer) line through `line_w`, and `finish_line` places the line from the moved edge.
pub(crate) fn shifted_edges(d: f32, rtl: bool, l: f32, r: f32) -> (f32, f32) {
    if rtl { (l, (r - d).max(l)) } else { (l + d, r.max(l + d)) }
}

/// AETHERTEXTINDENTFIRSTLINE (SR1282): `id` is a list item whose marker is an INSIDE bullet (css-lists-3 §3.1
/// `list-style-position: inside`, inherited): no list-style-image, and the inherited list-style-type (else the nearest
/// list's UA default: `ol` decimal, else disc) is disc, circle or square. Text and image markers stay outside (owed
/// AETHER-LIST-STYLE-POSITION-TEXT-IMAGE). Read by [`first_line_shift`] and by aether's marker painter.
pub fn marker_inside<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    let item = tree.paint_map.get(&id).and_then(|p| p.list_item).unwrap_or_else(|| tag(tree, id).as_deref() == Some("li"));
    if !item || inherited(tree, id, |p| p.list_inside) != Some(true) || inherited(tree, id, |p| p.list_image.clone()).flatten().is_some() {
        return false;
    }
    let ua = || {
        let mut c = tree.taffy.parent(id);
        while let Some(p) = c {
            match tag(tree, p).as_deref() {
                Some("ol") => return 4,
                Some("ul" | "menu" | "dir") => return 1,
                _ => c = tree.taffy.parent(p),
            }
        }
        1
    };
    (1..=3).contains(&inherited(tree, id, |p| p.list_style).unwrap_or_else(ua))
}

// ---- AETHERRANGERECTSCARETPOINT (LEDGER SR1284): css-break-3 §5.4 box-decoration-break: clone on inline boxes (named tail block) ----

/// AETHERRANGERECTSCARETPOINT (SR1284): whether inline box `id` has `box-decoration-break: clone` (every line fragment
/// paints and reserves its own start and end edges; the painter reads them through `Frag::Box { first, last }`).
fn deco_clone<H: Host>(tree: &LayoutTree<H>, id: NodeId) -> bool {
    tree.paint_map.get(&id).and_then(|p| p.deco_clone) == Some(true)
}

/// The start (`end` false: border-left + padding-left) or end edges summed over the cloned boxes in `boxes`; 0 for slice.
fn clone_edge<H: Host>(tree: &LayoutTree<H>, boxes: &[NodeId], end: bool) -> f32 {
    boxes
        .iter()
        .filter(|b| deco_clone(tree, **b))
        .filter_map(|b| tree.taffy.layout(*b).ok())
        .map(|l| if end { l.border.right + l.padding.right } else { l.border.left + l.padding.left })
        .sum()
}
