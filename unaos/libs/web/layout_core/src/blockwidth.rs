//! Block-level widths (CSS 2.2 §10.3.3) over Aether's column boxes.
//!
//! In normal flow a block box with `width: auto` fills its containing
//! block: `margin-left + border + padding + width + margin-right` equals
//! the container's content width. Aether's builder gives every block the
//! placeholder `width: 100%`, which taffy reads as "the whole container,
//! THEN add margins/padding/border" — every padded or margined block
//! overflowed its parent on the right. This pass turns the placeholder
//! back into `auto` + `align-self: stretch` (the flex expression of
//! §10.3.3) for the layout run, and restores it after.
//!
//! `margin: auto` horizontally (centering) needs a used width to centre:
//! with a `max-width` the placeholder stays (100% clamped by max-width,
//! the auto margins split the rest — §10.3.3's over-constrained case);
//! without one, CSS resolves both auto margins to 0 and the box fills.
//! A definite width wider than the container is over-constrained: [`auto_overflow`] (SR1065) zeroes its auto margins.
//!
//! ABSSHRINK (LEDGER SR420): an absolutely positioned / fixed box with no author width gets the same
//! placeholder-to-`auto` turn ([`abs_shrink`]), so taffy's own abspos auto size answers CSS 2.2 §10.3.7.
use crate::prelude::*;
use crate::tree::LayoutTree;
use crate::Host;
use taffy::prelude::*;
use taffy::style::{AlignSelf, LengthPercentageAuto, Position};

pub(crate) type Saved = Vec<(NodeId, Style)>;

fn walk<H: Host>(tree: &mut LayoutTree<H>, id: NodeId, saved: &mut Saved) {
    let Ok(st) = tree.taffy.style(id).cloned() else { return };
    let kids = tree.taffy.children(id).unwrap_or_default();
    let block = crate::collapse::is_block_container_pub(tree, id, &st);
    for &k in &kids { abs_shrink(tree, k, block, saved); float_out(tree, id, k, block, saved); } // ABSSHRINK (SR420); AETHERFLOATBFC (SR1292): a block-level float leaves the flow
    if block {
        for &k in &kids {
            let Ok(kst) = tree.taffy.style(k).cloned() else { continue }; let kst = author_maxwidth_road(tree, k, kst, saved);
            if !crate::collapse::in_flow_block_pub(tree, k, &kst)
                || kst.position == Position::Absolute || author_full_width(tree, k, &kst)
                || (kst.size.width != Dimension::percent(1.0) && !author_auto_fill(tree, k, &kst))
            {
                continue;
            }
            let auto_l = kst.margin.left == LengthPercentageAuto::auto();
            let auto_r = kst.margin.right == LengthPercentageAuto::auto();
            if (auto_l || auto_r || centred_maxwidth(&kst, crate::tree::rule_align_mark(tree, k))) && (!kst.max_size.width.is_auto() || shrink_table(tree, k)) {
                continue; // centred under a max-width: keep the clamped 100%
            }
            let mut n = kst.clone();
            n.size.width = Dimension::auto();
            if auto_l {
                n.margin.left = LengthPercentageAuto::length(0.0);
            }
            if auto_r {
                n.margin.right = LengthPercentageAuto::length(0.0);
            }
            if n.align_self.is_none() {
                n.align_self = Some(AlignSelf::STRETCH);
            }
            saved.push((k, kst));
            let _ = tree.taffy.set_style(k, n);
        }
    }
    for k in kids {
        walk(tree, k, saved);
    }
}

pub(crate) fn apply<H: Host>(tree: &mut LayoutTree<H>) -> Saved {
    let mut saved = Saved::new();
    let root = tree.root_node;
    walk(tree, root, &mut saved);
    saved
}

/// Restores width/margins/align-self only: the collapse pass, which runs
/// after this one, restores its own vertical margins first.
pub(crate) fn restore<H: Host>(tree: &mut LayoutTree<H>, saved: Saved) {
    for (id, old) in saved.into_iter().rev() {
        if let Ok(st) = tree.taffy.style(id) {
            let mut st = st.clone();
            st.size.width = old.size.width;
            st.margin.left = old.margin.left;
            st.margin.right = old.margin.right;
            st.align_self = old.align_self; st.position = old.position; st.inset = old.inset; // AETHERFLOATBFC (SR1292): `float_out` / `tree::float_flow`'s float placement
            let _ = tree.taffy.set_style(id, st);
        }
    }
}

/// ABSSHRINK (LEDGER SR420): CSS 2.2 §10.3.7 / css-position-3 §5.1. An absolutely positioned or fixed box whose
/// width is the builder's `100%` placeholder (no author `width`, `PaintStyle::has_width`) is handed to taffy as
/// `auto` for the run: taffy's abspos auto size (`layout_oof_box`) then stretches it only between two non-auto
/// insets and otherwise measures it shrink-to-fit against the stretch-fit size — the placeholder made it the
/// whole containing block (a `right: 8px` box at `x = -8`). The static-position fallback (`apply_specs` keeps a
/// box with no inset in flow, taffy `Relative`) under a block container takes `auto` + `align-self: start`: a
/// column item that does not stretch is taffy's own fit-content cross size. The original style joins the same
/// [`Saved`], so [`restore`] and the kept-tree undo put the placeholder back.
fn abs_shrink<H: Host>(tree: &mut LayoutTree<H>, k: NodeId, block: bool, saved: &mut Saved) {
    let Some(p) = tree.paint_map.get(&k) else { return };
    if !matches!(p.position_kind, Some(2 | 3)) || p.has_width == Some(true) {
        return;
    }
    let Ok(kst) = tree.taffy.style(k).cloned() else { return };
    if kst.size.width != Dimension::percent(1.0) {
        return;
    }
    let absolute = kst.position == Position::Absolute;
    if !absolute && !block {
        return;
    }
    let mut n = kst.clone();
    n.size.width = Dimension::auto();
    if !absolute && n.align_self.is_none() {
        n.align_self = Some(AlignSelf::START);
    }
    saved.push((k, kst));
    let _ = tree.taffy.set_style(k, n);
}

// ---- AETHERMARGINAUTOOVERFLOW (LEDGER SR1065): an over-constrained auto margin is 0, the box overflows to the end side (named tail block) ----

/// AETHERMARGINAUTOOVERFLOW (SR1065): CSS 2.2 §10.3.3: "if 'width' is not 'auto' and 'border-left-width' +
/// 'padding-left' + 'width' + 'padding-right' + 'border-right-width' (plus any of 'margin-left' or 'margin-right'
/// that are not 'auto') is larger than the width of the containing block, then any 'auto' values for 'margin-left'
/// or 'margin-right' are, for the following rules, treated as zero". Aether's blocks are taffy flex columns, and
/// taffy 0.15's `resolve_cross_axis_auto_margins` hands an auto cross margin the NEGATIVE free space: a 600px
/// `margin: 0 auto` box in a 400px column sat at x = -100 (`margin-left: auto` alone at -200). The containing
/// block's width is a layout output, so this runs after the first taffy pass(es) (`passes`, then one more
/// `run_pass` when it returns true): each in-flow block kid of a block container with an auto horizontal margin
/// whose outer width (its non-auto margins resolved by taffy) exceeds the container's content width gets every auto
/// horizontal margin as 0. ltr: the box sits at its margin-left; rtl: `place_narrow_blocks`' align-self END, which
/// taffy ignores while a margin is auto, now places it at its margin-right from the right edge (it overflows to the
/// left). The original style joins the same [`Saved`], so [`restore`] and the kept-tree undo put the auto margins
/// back. A table keeps its own road (AETHER-MARGIN-AUTO-OVERFLOW-TABLE owed).
pub(crate) fn auto_overflow<H: Host>(tree: &mut LayoutTree<H>, saved: &mut Saved) -> bool {
    use crate::DomNode;
    let mut changed = false;
    let mut stack = vec![tree.root_node];
    while let Some(id) = stack.pop() {
        let kids = tree.taffy.children(id).unwrap_or_default();
        stack.extend(kids.iter().copied());
        let Ok(st) = tree.taffy.style(id).cloned() else { continue };
        if !crate::collapse::is_block_container_pub(tree, id, &st) {
            continue;
        }
        let Ok(pl) = tree.taffy.layout(id).copied() else { continue };
        let cb = pl.size.width - pl.padding.left - pl.padding.right - pl.border.left - pl.border.right;
        for k in kids {
            let Ok(kst) = tree.taffy.style(k).cloned() else { continue };
            let auto_l = kst.margin.left == LengthPercentageAuto::auto();
            let auto_r = kst.margin.right == LengthPercentageAuto::auto();
            if !(auto_l || auto_r) && centred_maxwidth(&kst, crate::tree::rule_align_mark(tree, k)) {
                if tree.taffy.layout(k).is_ok_and(|kl| kl.size.width + kl.margin.left + kl.margin.right > cb + 0.01) { let mut n = kst.clone(); n.size.width = Dimension::auto(); n.align_self = Some(AlignSelf::STRETCH); saved.push((k, kst)); let _ = tree.taffy.set_style(k, n); changed = true; }
                continue; } // AETHERCENTERMAXWIDTH (SR1164): an overflowing centred max-width placeholder goes back to blockwidth's STRETCH road
            if !(auto_l || auto_r)
                || kst.position == Position::Absolute
                || !crate::collapse::in_flow_block_pub(tree, k, &kst)
                || tree.node_map.get(&k).and_then(|n| n.tag()).is_some_and(|t| t == "table")
            {
                continue;
            }
            let Ok(kl) = tree.taffy.layout(k).copied() else { continue };
            let fixed = (if auto_l { 0.0 } else { kl.margin.left }) + (if auto_r { 0.0 } else { kl.margin.right });
            if cb - kl.size.width - fixed >= -0.01 {
                continue;
            }
            let mut n = kst.clone();
            if auto_l {
                n.margin.left = LengthPercentageAuto::length(0.0);
            }
            if auto_r {
                n.margin.right = LengthPercentageAuto::length(0.0);
            }
            saved.push((k, kst));
            let _ = tree.taffy.set_style(k, n);
            changed = true;
        }
    }
    changed
}

// ---- AETHERTABLEALIGN (LEDGER SR1071): a shrink-to-fit table keeps its auto margins (named tail block) ----

/// AETHERTABLEALIGN (SR1071): a table has a used width of its own (`table::apply` fixes it in the second pass, after
/// this pass ran), so its auto horizontal margins are kept like the max-width case: taffy's auto margins then centre
/// it (`<table align=center>`, an author `margin: 0 auto`), either direction, ahead of the table's align-self.
fn shrink_table<H: Host>(tree: &LayoutTree<H>, k: NodeId) -> bool {
    use crate::DomNode;
    tree.node_map.get(&k).and_then(|n| n.tag()).is_some_and(|t| t == "table")
}

// ---- AETHERCENTERMAXWIDTH (LEDGER SR1164): a max-width placeholder under a centring column is placed like a narrow block (named tail block) ----

/// AETHERCENTERMAXWIDTH (SR1164): whether block child style `kst` is the builder's 100% placeholder with a max-width
/// under a column whose centring road (`tree::place_narrow_blocks`, its `rule_align` record) aligns it CENTER / END
/// (`<center>`, `align=center`, -webkit-center / -webkit-right, an rtl column's inline start). Blink places such a box
/// like a definite narrower block (`<center><div style="max-width: 300px">` at x 250 in 800): `place_narrow_blocks`
/// writes the align-self and its mark, [`walk`] keeps the clamped 100% (the margin-auto + max-width road), and
/// [`auto_overflow`] puts the box back on `width: auto` + STRETCH when its edges would overflow the container.
pub(crate) fn centred_maxwidth(kst: &Style, to: Option<AlignSelf>) -> bool {
    kst.size.width == Dimension::percent(1.0)
        && !kst.max_size.width.is_auto()
        && matches!(to, Some(AlignSelf::CENTER | AlignSelf::END))
}

// ---- AETHERCENTERAUTOWIDTHAUTOMARGIN (LEDGER SR1184): an author width: auto block's auto margins are 0 (named tail block) ----

/// AETHERCENTERAUTOWIDTHAUTOMARGIN (SR1184): CSS 2.1 §10.3.3 "If 'width' is set to 'auto', any other 'auto' values
/// become '0'": whether block child `k` (style `kst`) is an author `width: auto` box with an auto horizontal margin
/// that fills its line. [`walk`] then puts it on the placeholder road (auto margins 0, STRETCH, the same [`Saved`] so
/// [`restore`] and the kept-tree undo give the author's margins back); taffy's cross-axis auto margins had shrunk it to
/// its content. Not for a float, an absolutely positioned / fixed box (its static-position fallback is taffy
/// `Relative`), a table part, or what `tree::centres_as_block` names (a max-width, a table, a replaced or widget
/// element, an author flex / grid container: owed AETHER-CENTER-MAXWIDTH-AUTHOR-AUTO / AETHER-CENTER-AUTOWIDTH-FLEX-CHILD).
fn author_auto_fill<H: Host>(tree: &LayoutTree<H>, k: NodeId, kst: &Style) -> bool {
    use crate::DomNode;
    let paint = tree.paint_map.get(&k);
    kst.size.width.is_auto()
        && (kst.margin.left == LengthPercentageAuto::auto() || kst.margin.right == LengthPercentageAuto::auto())
        && paint.and_then(|p| p.float).unwrap_or(0) == 0
        && !paint.is_some_and(|p| matches!(p.position_kind, Some(2 | 3)))
        && !tree.node_map.get(&k).and_then(|n| n.tag()).is_some_and(|t| crate::tree::is_table_part(&t))
        && !crate::tree::centres_as_block(tree, k)
}

// ---- AETHERCENTERMAXWIDTHAUTHORAUTO (LEDGER SR1196): an author width: auto + max-width block takes the placeholder road (named tail block) ----

/// AETHERCENTERMAXWIDTHAUTHORAUTO (SR1196): an author `width: auto` block with a max-width (`tree::author_maxwidth`) that
/// is centred (an auto horizontal margin, or the CENTER / END mark `tree::place_narrow_blocks` wrote) is the builder's
/// 100% placeholder for the run: [`walk`] then keeps the clamped 100% (taffy's auto margins or SR1164's align-self place
/// it, `min(container, max-width)` wide) and [`auto_overflow`] reverts an overflowing one. The original style joins the
/// same [`Saved`], so [`restore`] and the kept-tree undo give the author's `auto` back. Before SR1196 the column's
/// align_items / taffy's auto margins shrank it to its text. A start-aligned one keeps today's road (no write).
fn author_maxwidth_road<H: Host>(tree: &mut LayoutTree<H>, k: NodeId, kst: Style, saved: &mut Saved) -> Style {
    let centred = kst.margin.left == LengthPercentageAuto::auto()
        || kst.margin.right == LengthPercentageAuto::auto()
        || matches!(crate::tree::rule_align_mark(tree, k), Some(AlignSelf::CENTER | AlignSelf::END));
    if !centred || kst.position == Position::Absolute || !crate::tree::author_maxwidth(tree, k, &kst) || !crate::collapse::in_flow_block_pub(tree, k, &kst) {
        return kst;
    }
    let mut n = kst.clone();
    n.size.width = Dimension::percent(1.0);
    saved.push((k, kst));
    let _ = tree.taffy.set_style(k, n.clone());
    n
}

// ---- AETHERFLEXORDERRTL (LEDGER SR1293): an author `width: 100%` is a declared width, not the builder's placeholder (named tail block) ----

/// AETHERFLEXORDERRTL (SR1293): CSS 2.2 §10.3.3: an AUTHOR `width: 100%` (`PaintStyle::has_width`, ABSSHRINK's flag) is the
/// content width: under `box-sizing: content-box` the padding and border add to it and the box overflows its container
/// (Chromium 158: 220 for 10px side padding in 200), under `border-box` it is 200. [`walk`] leaves it to taffy; only the
/// builder's own placeholder takes the auto + stretch road. Tables and table parts keep theirs (table.rs owns their widths).
fn author_full_width<H: Host>(tree: &LayoutTree<H>, k: NodeId, kst: &Style) -> bool {
    use crate::DomNode;
    kst.size.width == Dimension::percent(1.0)
        && tree.paint_map.get(&k).and_then(|p| p.has_width) == Some(true)
        && !tree.node_map.get(&k).and_then(|n| n.tag()).is_some_and(|t| t == "table" || crate::tree::is_table_part(&t))
}

// ---- AETHERFLOATBFC (LEDGER SR1292): a block-level float is out of flow for the run (named tail block) ----

/// AETHERFLOATBFC (SR1292): CSS 2.2 §9.5: a float is taken out of normal flow, so the block after it starts at its
/// top. A float child `k` of a block container `parent` that is NOT an inline formatting context root (that road places
/// its own floats, `inline::layout_root`) becomes taffy `Absolute` for the run: every layout_core box is `Relative`
/// (`tree::base_style`), so its containing block is `parent`, and `tree::float_flow` writes its insets from the float
/// fit after each pass. The original style joins the same [`Saved`]: [`restore`] and the kept-tree undo put it back.
/// A positioned float (relative / sticky, or absolute / fixed, where `float` computes to none) keeps its road.
fn float_out<H: Host>(tree: &mut LayoutTree<H>, parent: NodeId, k: NodeId, block: bool, saved: &mut Saved) {
    let Some(p) = tree.paint_map.get(&k) else { return };
    if !block || !p.float.is_some_and(|f| f != 0) || p.position_kind.is_some_and(|q| q != 0) || crate::inline::is_ifc_root(tree, parent) {
        return;
    }
    let Ok(kst) = tree.taffy.style(k).cloned() else { return };
    if kst.display == Display::None || kst.position == Position::Absolute {
        return;
    }
    let mut n = kst.clone();
    n.position = Position::Absolute;
    saved.push((k, kst));
    let _ = tree.taffy.set_style(k, n);
}

/// AETHERFLOATBFC (SR1292): `k` is a block-level float [`float_out`] took out of flow for this run (a float, taffy
/// `Absolute`, not a positioned box). `tree::float_flow` places these, `inline::outer_floats` shortens lines beside them.
pub(crate) fn is_block_float<H: Host>(tree: &LayoutTree<H>, k: NodeId) -> bool {
    tree.paint_map.get(&k).is_some_and(|p| p.float.is_some_and(|f| f != 0) && !p.position_kind.is_some_and(|q| q != 0))
        && tree.taffy.style(k).is_ok_and(|s| s.position == Position::Absolute && s.display != Display::None)
}
