//! AETHERDEEP (LEDGER SR10595): what lies past [`crate::Host::MAX_BOX_DEPTH`]. The box builder lays such an element beside
//! its DOM parent's box, not in it ([`LayoutTree`]'s `flat`: each such box and its DOM parent's box, parents first), and so
//! what the parser placed beside its element ([`DomNode::left`]). Every walk inherits down the BOX tree, so [`carry`]
//! writes onto the box what its DOM parent would have handed it, and keeps what is not rendered under that parent not
//! rendered. [`undo`] takes it back before a restyle folds.
//!
//! The rule: at the limit a page may lose its layout, and even content; it never shows what it hid. An effect of the
//! parent's on what is in it that this box cannot keep ([`conceals`]) takes the box away.

use crate::prelude::*;
use crate::tree::{inherit_run, root_font_size, ua_colours, ua_underline_style, LayoutTree, TextRun};
use crate::{paint, DomNode, FontWeight, Host, NodeMap, PaintStyle, TransformOp};
use taffy::prelude::*;

macro_rules! carried {
    (plain: $($f:ident: $t:ty),*; resolved: $($r:ident: $u:ty),*) => {
        /// The paint fields [`carry`] writes.
        #[derive(Clone)]
        struct Fields<H: Host> { $($f: $t,)* $($r: $u,)* text_shadows: Option<Vec<H::Shadow>> }
        impl<H: Host> Fields<H> {
            fn of(p: &PaintStyle<H>) -> Self {
                Fields { $($f: p.$f.clone(),)* $($r: p.$r.clone(),)* text_shadows: p.text_shadows.clone() }
            }
            /// Each field only inheritance decides, from the DOM parent's where unset.
            fn or(&mut self, up: &Self) {
                $( if self.$f.is_none() { self.$f = up.$f.clone(); } )*
                if self.text_shadows.is_none() { self.text_shadows = up.text_shadows.clone(); }
            }
            fn put(self, p: &mut PaintStyle<H>) {
                $( p.$f = self.$f; )*
                $( p.$r = self.$r; )*
                p.text_shadows = self.text_shadows;
            }
            /// Puts `self` back over `wrote`; a field somebody wrote since stays (an animation's frame).
            fn put_back(self, wrote: &Self, p: &mut PaintStyle<H>) {
                $( if p.$f == wrote.$f { p.$f = self.$f; } )*
                $( if p.$r == wrote.$r { p.$r = self.$r; } )*
                p.text_shadows = self.text_shadows;
            }
        }
    };
}

type Rgb = (u8, u8, u8);

carried! {
    plain: line_height: Option<f32>, nowrap: Option<bool>, text_transform: Option<u8>, text_hidden: Option<bool>,
        text_indent: Option<(f32, bool, bool)>, list_inside: Option<bool>, list_image: Option<Option<String>>, text_align: Option<u8>,
        text_align_last: Option<u8>, text_justify: Option<u8>, word_break: Option<u8>, overflow_wrap: Option<u8>, hyphens: Option<u8>,
        tab_size: Option<f32>, line_break: Option<u8>, letter_spacing: Option<f32>, word_spacing: Option<f32>, stretch: Option<u16>,
        synth_weight: Option<bool>, synth_style: Option<bool>, synth_small_caps: Option<bool>, small_caps: Option<paint::Caps>,
        writing_mode: Option<u8>, text_orientation: Option<u8>, text_combine: Option<bool>, caption_side: Option<bool>,
        color_scheme: Option<u8>, caret_color: Option<Option<(u8, u8, u8, u8)>>, accent_color: Option<Option<Rgb>>,
        underline_offset: Option<Option<f32>>, underline_position: Option<u8>, cursor_urls: Option<Vec<(String, f32, f32)>>,
        decoration_color: Option<Option<Rgb>>, deco_alpha: Option<f32>, decoration_style: Option<u8>,
        decoration_thickness: Option<Option<f32>>;
    resolved: color: Option<Rgb>, color_alpha: Option<f32>, font_size: Option<f32>, font_size_rel: Option<(u8, f32)>,
        weight: Option<FontWeight>, italic: Option<bool>, family: Option<u16>, white_space: Option<u8>, rtl: Option<bool>,
        list_style: Option<u8>, hidden: Option<bool>, opacity: Option<f32>, underline: Option<bool>, line_through: Option<bool>,
        overline: Option<bool>
}

/// A box [`carry`] wrote on: its display before, when that went; its paint before, and as written.
pub(crate) struct Was<H: Host>(NodeId, Option<Display>, Fields<H>, Fields<H>);

/// What a DOM parent hands the boxes laid out beside it.
struct Up<H: Host> {
    run: TextRun,
    paint: Fields<H>,
    gone: bool,
}

/// Puts back what the last [`carry`] wrote.
pub(crate) fn undo<H: Host>(tree: &mut LayoutTree<H>) {
    for Was(id, display, own, wrote) in core::mem::take(&mut tree.flat_was) {
        if let (Some(d), Ok(st)) = (display, tree.taffy.style(id)) {
            // Still the `none` that `carry` put there: a restyle since has its own say.
            if st.display == Display::None {
                let mut st = st.clone();
                st.display = d;
                let _ = tree.taffy.set_style(id, st);
            }
        }
        if let Some(p) = tree.paint_map.get_mut(&id) {
            own.put_back(&wrote, p);
        }
    }
}

pub(crate) fn carry<H: Host>(tree: &mut LayoutTree<H>) {
    undo(tree);
    if tree.flat.is_empty() {
        return;
    }
    let root_fs = root_font_size(tree);
    // How many boxes still inherit from each parent: its `Up` is dropped after the last.
    let mut due: NodeMap<usize> = NodeMap::new();
    for (_, up) in &tree.flat {
        *due.entry(*up).or_default() += 1;
    }
    let mut ups: NodeMap<Up<H>> = NodeMap::new();
    let mut runs: NodeMap<TextRun> = NodeMap::new();
    for (id, up) in tree.flat.clone() {
        if !ups.contains_key(&up) {
            // The element at the limit: its own box is where it belongs, so what it inherits comes down the box tree.
            let above = run_at(tree, tree.taffy.parent(up), root_fs, &mut runs);
            let u = hands_down(tree, up, &above, false, root_fs);
            ups.insert(up, u);
        }
        let Some(from) = ups.get(&up) else { continue };
        let own = tree.paint_map.get(&id).cloned().unwrap_or_default();
        let was = Fields::of(&own);
        let mut p = was.clone();
        p.or(&from.paint);
        let gone = from.gone;
        let run = inherit_run(Some(&own), tree.node_map.get(&id), &from.run, root_fs);
        let tag = tree.node_map.get(&id).and_then(|n| n.tag()).unwrap_or_default();
        if p.color.is_none() && (own.inherits(paint::INHERIT_COLOR) || ua_ink(tree.node_map.get(&id), &tag, None).is_none()) {
            (p.color, p.color_alpha) = (from.paint.color, from.paint.color_alpha);
        }
        if p.list_style.is_none() && (own.inherits(paint::INHERIT_LIST_STYLE) || ua_list(&tag).is_none()) {
            p.list_style = from.paint.list_style;
        }
        // An ancestor's line is drawn through its descendants whatever theirs says.
        for (mine, theirs) in [(&mut p.underline, from.paint.underline), (&mut p.line_through, from.paint.line_through), (&mut p.overline, from.paint.overline)] {
            if theirs == Some(true) {
                *mine = theirs;
            }
        }
        (p.font_size, p.font_size_rel) = (Some(run.font_size), None);
        p.weight = Some(FontWeight::Abs(run.weight));
        (p.italic, p.family, p.white_space, p.rtl) = (Some(run.italic), Some(run.family), Some(run.mode.white_space), Some(run.mode.rtl));
        if p.hidden.is_none() {
            p.hidden = from.paint.hidden;
        }
        // `visibility: visible` shows again what a hidden ancestor hides. `hidden` is also what an `opacity` says, so an
        // element with one of its own, or under one of 0, stays hidden.
        if from.paint.hidden == Some(true) && (own.opacity.is_some() || from.paint.opacity.is_some_and(|o| o <= 0.0)) {
            p.hidden = Some(true);
        }
        if let Some(o) = from.paint.opacity.filter(|&o| o < 1.0) {
            p.opacity = Some(o * p.opacity.unwrap_or(1.0));
        }
        let mut display = None;
        if gone {
            if let Ok(st) = tree.taffy.style(id) {
                let mut st = st.clone();
                display = Some(st.display);
                st.display = Display::None;
                let _ = tree.taffy.set_style(id, st);
            }
        }
        p.clone().put(tree.paint_map.entry(id).or_default());
        tree.flat_was.push(Was(id, display, was, p));
        if due.contains_key(&id) {
            let mut u = hands_down(tree, id, &run, gone, root_fs);
            u.run = run; // resolved above from the box's own declarations
            ups.insert(id, u);
        }
        if let Some(n) = due.get_mut(&up) {
            *n -= 1;
            if *n == 0 {
                ups.remove(&up);
            }
        }
    }
}

/// The inherited text properties at box `id`, down the box tree from the root.
fn run_at<H: Host>(tree: &LayoutTree<H>, id: Option<NodeId>, root_fs: f32, runs: &mut NodeMap<TextRun>) -> TextRun {
    let mut path = Vec::new();
    let mut cur = id;
    let mut run = loop {
        let Some(n) = cur else { break TextRun::initial() };
        if let Some(r) = runs.get(&n) {
            break r.clone();
        }
        path.push(n);
        cur = tree.taffy.parent(n);
    };
    for n in path.into_iter().rev() {
        run = inherit_run(tree.paint_map.get(&n), tree.node_map.get(&n), &run, root_fs);
        runs.insert(n, run.clone());
    }
    run
}

/// What box `id` hands down; `above` is what it inherits itself.
fn hands_down<H: Host>(tree: &LayoutTree<H>, id: NodeId, above: &TextRun, gone: bool, root_fs: f32) -> Up<H> {
    let node = tree.node_map.get(&id);
    let own = tree.paint_map.get(&id).cloned().unwrap_or_default();
    let tag = node.and_then(|n| n.tag()).unwrap_or_default();
    let run = inherit_run(Some(&own), node, above, root_fs);
    let gone = gone || conceals(tree, id, &own);
    let mut p = Fields::of(&own);
    if p.color.is_none() && !own.inherits(paint::INHERIT_COLOR) {
        p.color = ua_ink(node, &tag, p.color_scheme);
    }
    if p.list_style.is_none() && !own.inherits(paint::INHERIT_LIST_STYLE) {
        p.list_style = ua_list(&tag);
    }
    if p.underline.is_none() && node.is_some_and(|n| ua_underline_style(&tag, n).is_some()) {
        p.underline = Some(true);
    }
    if p.line_through.is_none() && crate::default_line_through(&tag, false) {
        p.line_through = Some(true);
    }
    Up { run, paint: p, gone }
}

/// The UA colour of an element that declares none (html.css: a link's blue, a control's ink).
fn ua_ink<N: DomNode>(node: Option<&N>, tag: &str, scheme: Option<u8>) -> Option<(u8, u8, u8)> {
    match tag {
        "a" if node.is_some_and(|n| n.has_attr("href")) => Some((0, 0, 238)),
        "button" | "input" | "select" | "textarea" => Some(ua_colours(scheme).ink),
        _ => None,
    }
}

fn ua_list(tag: &str) -> Option<u8> {
    match tag {
        "ul" | "menu" | "dir" => Some(1),
        "ol" => Some(4),
        _ => None,
    }
}

/// Whether what is in box `id` is not drawn beside it: the box is not rendered, or moves, clips or filters its content in a
/// way that may be how the page hides it (a drawer 300 px off the edge, a slide clipped away, a blur) and that a box beside
/// it does not get. What only nudges, and what a person could scroll to, is let through.
fn conceals<H: Host>(tree: &LayoutTree<H>, id: NodeId, p: &PaintStyle<H>) -> bool {
    use taffy::style::CompactLength;
    const NUDGE: f32 = 4.0;
    // Margins move columns and gutters on ordinary pages.
    const GUTTER: f32 = 32.0;
    const FAR: f32 = 500.0;
    let Ok(st) = tree.taffy.style(id) else { return true };
    // Pixels, or a fraction; a `calc()` of both says neither and is taken for one that hides.
    let px_pct = |raw: CompactLength| match raw.tag() {
        CompactLength::LENGTH_TAG => (Some(raw.value()), None),
        CompactLength::PERCENT_TAG => (None, Some(raw.value())),
        CompactLength::AUTO_TAG => (None, None),
        _ => (None, Some(-1.0)),
    };
    if st.display == Display::None
        || matches!(p.clip_path, Some(Some(_)))
        || matches!(p.filter, Some(Some(_)))
        || p.mask_image.as_deref().is_some_and(|m| m != "none")
        || p.line_clamp.is_some_and(|n| n & !crate::css::CLAMP_WEBKIT_BOX != 0)
        || p.z_index.flatten().is_some_and(|z| z < 0)
    {
        return true;
    }
    if p.clip == Some(true) {
        let axes = p.overflow.unwrap_or([crate::scroll::HIDDEN; 2]);
        let sizes = [
            (axes[0], st.size.width.into_raw()),
            (axes[1], st.size.height.into_raw()),
            (axes[0], st.max_size.width.into_raw()),
            (axes[1], st.max_size.height.into_raw()),
        ];
        for (axis, size) in sizes {
            let scrolls = matches!(axis, crate::scroll::SCROLL | crate::scroll::AUTO);
            match px_pct(size) {
                (Some(px), _) if !scrolls || px <= 1.0 => return true,
                (_, Some(part)) if (!scrolls && part < 1.0) || part <= 0.0 => return true,
                _ => {}
            }
        }
        if st.aspect_ratio.is_some() {
            return true;
        }
    }
    // A sticky box's insets are where it stops, not where it is.
    if p.position_kind.is_some_and(|k| k != 0 && k != 4) {
        let moved = |v: LengthPercentageAuto| match px_pct(v.into_raw()) {
            (Some(px), _) => px.abs() > NUDGE,
            (_, Some(part)) => part != 0.0,
            _ => false,
        };
        if [st.inset.left, st.inset.right, st.inset.top, st.inset.bottom].into_iter().any(moved) {
            return true;
        }
    }
    let margin = |v: LengthPercentageAuto| match px_pct(v.into_raw()) {
        (Some(px), _) => px < -GUTTER || px >= FAR,
        (_, Some(part)) => part < 0.0 || part >= 1.0,
        _ => false,
    };
    if [st.margin.left, st.margin.right, st.margin.top, st.margin.bottom].into_iter().any(margin) {
        return true;
    }
    p.transform.iter().flatten().chain([&p.tf_translate, &p.tf_rotate, &p.tf_scale].into_iter().flatten()).any(|t| match t {
        TransformOp::Translate(x, y) => [x, y].into_iter().any(|l| l[0].abs() > NUDGE || l[1] != 0.0),
        // Moved, or scaled to under half its size each way.
        TransformOp::Matrix(m) => (m[0] * m[3] - m[1] * m[2]).abs() < 0.25 || m[4].abs() > NUDGE || m[5].abs() > NUDGE,
    })
}
