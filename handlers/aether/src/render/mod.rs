use crate::fonts::lines::Advancer;
use crate::fonts::{Face as Font, FontSel};
use crate::layout::LayoutTree;
use taffy::prelude::*;

/// Inherited paint state carried down the box tree.
#[derive(Clone, Copy)]
struct Inherited {
    color: (u8, u8, u8), color_alpha: f32,
    font_size: f32,
    /// Computed font-weight.
    weight: u16,
    italic: bool,
    /// font-stretch, percent.
    stretch: u16,
    /// AETHERFONTSYNTHESISPROPERTY (SR750): the inherited font-synthesis mask (`PaintStyle::no_synth`).
    no_synth: u8, caps: u8,
    word_spacing: f32,
    /// direction: rtl
    rtl: bool, bidi_ovr: u8,
    /// The box whose `text-shadow` is in effect (inherited; `PaintStyle::text_shadows` holds the layers).
    text_shadow: Option<NodeId>,
    line_height: f32, // multiplier of font size
    underline: bool, deco_color: Option<(u8, u8, u8)>, deco_alpha: f32, deco_style: u8, deco_thick: Option<f32>, ul_offset: Option<f32>, ul_pos: u8, deco_outer: DecoOuter,
    nowrap: bool,
    white_space: u8,
    word_break: u8,
    overflow_wrap: u8,
    letter_spacing: f32, caret_color: Option<(u8, u8, u8, u8)>, accent_color: Option<(u8, u8, u8)>, // SR1268: accent-color (None = auto)
    line_through: bool, overline: bool,
    /// vertical-align super/sub: paint-time baseline shift in px.
    shift_y: f32,
    /// list-style-type in effect (layout::PaintStyle::list_style codes).
    list_style: u8, list_image: Option<NodeId>, // AETHERLISTSTYLECONTENTIMAGE (SR1258): the box whose `PaintStyle::list_image` is in effect
    family: u16, // fonts::family_list id
    /// The image-replacement idiom: this subtree's text is off-box, but
    /// its boxes and backgrounds still paint.
    text_hidden: bool,
    text_transform: u8, // 0 = none, 1 = uppercase, 2 = lowercase, 3 = capitalize
    /// Content box (screen space: x, y, w, h) of an enclosing button-like
    /// control. A `<button>`'s label is an ordinary text child, so the box it
    /// must be centred in is only known from the ancestor.
    center_box: Option<(f32, f32, f32, f32)>,
    /// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the resolved `color-scheme` (PaintStyle::color_scheme, inherited); read through `layout_core::ua_colours`.
    scheme: Option<u8>,
}

use crate::layout::default_font_size;

impl Inherited {
    fn sel(&self) -> FontSel {
        FontSel { family: self.family, weight: self.weight, italic: self.italic, stretch: self.stretch, no_synth: self.no_synth }
    }
    /// The measurer/shaper of this text: face stack, size, spacing, direction.
    fn advancer(&self) -> Advancer {
        Advancer::new(self.sel(), self.font_size, self.letter_spacing).with_word_spacing(self.word_spacing).with_dir(self.rtl).with_small_caps(layout_core::paint::small_caps_synth(self.caps)).with_bidi_override(self.bidi_ovr)
    }
    fn shadows<'a>(&self, layout: &'a LayoutTree) -> &'a [effects::Shadow] {
        self.text_shadow
            .and_then(|n| layout.paint_map.get(&n))
            .and_then(|p| p.text_shadows.as_deref())
            .unwrap_or(&[])
    }
}

/// The sans-serif selection UI chrome text (media controls) is drawn in.
fn ui_sel() -> FontSel {
    FontSel::new(crate::fonts::SANS, 400, false)
}

/// Screen-space clip rect (x0, y0, x1, y1), already scroll-adjusted.
type Clip = (f32, f32, f32, f32);

/// One text fragment the last frame painted (AETHERSELECT, SR69): the paint-order record a pointer is
/// hit-tested against. Geometry is in viewport px at the frame's scroll offset (`scroll`).
#[derive(Clone, Debug)]
pub struct TextBox {
    /// The inline formatting context root and the fragment's index in its `frags`.
    pub ifc: NodeId,
    pub frag: usize,
    /// The text node's box.
    pub node: NodeId,
    /// Pen origin x and advance width of the fragment.
    pub x: f32,
    pub w: f32,
    /// The line box the fragment sits on.
    pub top: f32,
    pub bottom: f32,
    pub adv: Advancer,
    pub scroll: (i32, i32),
    pub dom: usize, // AETHERRANGERECTSCARETPOINT (SR1284): the DOM Text node (usize::MAX: none): js/cssom.rs pairs the painted box with the script-side layout's fragment
}

thread_local! {
    static TEXT_BOXES: std::cell::RefCell<Vec<TextBox>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The text fragments the last full frame painted, in paint order (topmost last).
pub fn text_boxes() -> Vec<TextBox> {
    index_install(); TEXT_BOXES.with(|t| t.borrow().clone()) // AETHERPAINTINDEXPERENGINE (SR1231): this engine's index
}

// ---- AETHERPAINTPERF (SR130): the paint index ----------------------------------------------------------
//
// A frame used to walk and paint every box of the tree, clipping each pixel to the damage rects: a page of
// 2,000 rows shaped and clipped 2,000 rows for a one-box damage. Now a frame walks twice. The INDEX walk runs the
// paint's own control flow with no pixels — every box at the place the paint puts it (placed_origin, the
// multicol shift, scroll offsets, atomic inlines, stacking-context layers) — and records each `draw_node`
// call's SUBTREE INK: the screen rect every pixel its paint (its own and its nested calls') can touch, or
// unbounded when the shape is not bounded here (transforms, filters, clip-paths, backdrop filters,
// text shadows, vertical writing, column fragments, multicol rules, scrollbars, form controls and media,
// author ::marker text). It records the text boxes too. The PAINT
// walk then skips a `draw_node` call whose subtree ink meets no damage rect: such a box writes no pixel of the
// damage, every pixel it would write is outside it, and every painter clips to the damage — the skip moves no
// pixel. The ink is a flat map of (box -> rect) in paint order of recording, rebuilt every frame, so it is never
// stale; `subtree_ink` hands the last frame's to the engine (the damage of an animation frame).

/// Screen-space rect (x0, y0, x1, y1) a paint can touch.
pub(crate) type Ink = (f32, f32, f32, f32);
const INK_NONE: Ink = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
const INK_ALL: Ink = (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY);

fn ink_union(a: Ink, b: Ink) -> Ink {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Whether `r` meets any damage rect.
fn ink_meets(r: Ink, damage_rects: &[(u32, u32, u32, u32)]) -> bool {
    damage_rects.iter().any(|&(dx, dy, dw, dh)| {
        r.2 > dx as f32 && r.0 < (dx + dw) as f32 && r.3 > dy as f32 && r.1 < (dy + dh) as f32
    })
}

#[derive(Default)]
struct PaintIndex {
    /// The walk in progress: 0 the classic walk (paints every box it reaches and records the text boxes), 1 the
    /// index walk (no pixels: subtree ink and text boxes), 2 the indexed paint walk.
    mode: u8,
    /// The ink of the `draw_node` calls open on the index walk (innermost last).
    stack: Vec<Ink>,
    /// Each box's subtree ink, from the last index walk.
    ink: std::collections::HashMap<NodeId, Ink>,
    /// The scroll offset that walk painted at.
    scroll: (i32, i32),
    painted: u64,
    skipped: u64,
    /// AETHERPAINTPERF2 (SR132): the `draw_node` calls the index walk has opened (preorder count), the calls open now
    /// (innermost last) with whether each one's OWN ink is unbounded, and the on-screen boxes it placed.
    seq: u32,
    open: Vec<(NodeId, bool)>,
    snap: FrameSnap,
}

/// AETHERPAINTPERF2 (SR132): one box of an indexed frame whose subtree ink meets the viewport, as the walk placed it.
#[derive(Clone, Copy, Debug)]
struct BoxSnap {
    /// Its `draw_node` call's place in the walk (preorder), and the call that encloses it.
    seq: u32,
    enclosing: Option<NodeId>,
    /// Its subtree ink, and whether its own ink is unbounded (a transform, filter or clip-path group, a shadow, a
    /// control, media, scrollbars, …).
    ink: Ink,
    own_unbounded: bool,
    /// The origin the walk handed its call, and its layout box.
    abs: (f32, f32),
    layout: Option<taffy::Layout>,
}

/// AETHERPAINTPERF2 (SR132): what an indexed frame placed on screen — the engine keeps the last one, so the frame
/// after a relayout can damage only the boxes that moved or changed ([`relayout_damage`]).
#[derive(Default)]
pub(crate) struct FrameSnap {
    boxes: std::collections::HashMap<NodeId, BoxSnap>,
    scroll: (i32, i32),
    size: (u32, u32),
    /// AETHERTOP (SR146): the top-layer generation (js/toplayer.rs) the frame painted — a changed one paints whole.
    top_gen: u64,
}

thread_local! {
    /// AETHERTOP (SR146): the boxes of the top layer's elements this frame (the document's own walk skips them;
    /// [`paint_top_layer`] paints each after its `::backdrop`), and the one the top-layer pass is painting now.
    static TOP_IDS: std::cell::RefCell<Vec<NodeId>> = const { std::cell::RefCell::new(Vec::new()) };
    static TOP_PASS: std::cell::Cell<Option<NodeId>> = const { std::cell::Cell::new(None) };
}

/// AETHERTOP (SR146) / AETHERFIT (SR189): the box a top-layer element (DOM node `dom`) is painted — and hit-tested —
/// as: its first box.
pub(crate) fn top_layer_box(layout: &LayoutTree, dom: html_core::NodeId) -> Option<NodeId> {
    let mut ids: Vec<NodeId> = layout.node_map.iter().filter(|(_, n)| n.is_element() && n.id() == dom).map(|(t, _)| *t).collect();
    ids.sort_by_key(|t| u64::from(*t));
    ids.first().copied()
}

/// Is `id` a top-layer box the walk must leave to the top-layer pass (HTML "top layer": an element in it is
/// painted there, not where its parent would paint it)?
fn hoisted_to_top_layer(id: NodeId) -> bool {
    TOP_PASS.with(|t| t.get()) != Some(id) && TOP_IDS.with(|t| t.borrow().contains(&id))
}

/// AETHERPAINTPERF2 (SR132): the last frame's on-screen boxes with the paint inputs of each, read off the tree it
/// painted before a relayout replaces it ([`before_relayout`]).
pub(crate) struct Before {
    snap: FrameSnap,
    /// Each box's paint inputs as text (None: never taken as unchanged — images, canvases, media, frames, controls).
    inputs: std::collections::HashMap<NodeId, Option<String>>,
    canvas: Option<(u8, u8, u8)>,
    outlines: bool,
}

thread_local! {
    static INDEX: std::cell::RefCell<PaintIndex> = std::cell::RefCell::new(PaintIndex::default());
}

fn walk_mode() -> u8 {
    INDEX.with(|x| x.borrow().mode)
}

/// Adds `r` to the ink of the innermost open `draw_node` call (index walk only).
fn ink_add(r: Ink) {
    INDEX.with(|x| {
        let mut x = x.borrow_mut();
        if let Some(top) = x.stack.last_mut() {
            *top = ink_union(*top, r);
        }
        // AETHERPAINTPERF2 (SR132): the innermost open call's own ink is unbounded.
        if !ink_bounded(r) {
            if let Some(o) = x.open.last_mut() {
                o.1 = true;
            }
        }
    });
}

/// Whether `r` is a finite rect (an unbounded ink is infinite on a side).
fn ink_bounded(r: Ink) -> bool {
    r.0 != f32::NEG_INFINITY && r.1 != f32::NEG_INFINITY && r.2 != f32::INFINITY && r.3 != f32::INFINITY
}

/// AETHERPAINTPERF2 (SR132): a box's paint inputs besides its place and layout box, as text: its DOM node (and a
/// text node's data), its paint style (inherited values follow the ancestors', which are compared too), its line
/// boxes, its scroll offset and multicol shift. None for what is never taken as unchanged: replaced content whose
/// pixels arrive later (images, background images, canvases, SVG, frames, media) and form controls.
fn box_inputs(layout: &LayoutTree, id: NodeId) -> Option<String> {
    let n = layout.node_map.get(&id);
    let tag = n.and_then(|n| n.as_element().map(|e| e.name.local.as_ref().to_string()));
    if tag.as_deref().is_some_and(|t| {
        matches!(t, "img" | "picture" | "canvas" | "svg" | "iframe" | "object" | "embed" | "video" | "audio" | "input" | "textarea" | "select" | "button")
    }) {
        return None;
    }
    let p = layout.paint_map.get(&id);
    if p.is_some_and(|p| p.has_bg_url() || p.mask_image.is_some() || p.list_image.is_some()) {
        return None;
    }
    let text = n.filter(|n| layout_core::DomNode::is_text(*n)).map(layout_core::DomNode::text);
    Some(format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        n.map(|n| n.id()),
        text,
        p,
        layout.inline.get(&id),
        layout.scroll.get(&id),
        layout.col_shift.get(&id)
    ))
}

/// Whether any box has an author outline (painted after the walk, in box-key order).
fn any_outline(layout: &LayoutTree) -> bool {
    layout.paint_map.values().any(|p| layout_core::paint::outline_of(p).is_some())
}

/// AETHERPAINTPERF2 (SR132): the engine took the last indexed frame's boxes (`take_snapshot`).
pub(crate) fn take_snapshot() -> FrameSnap {
    index_install(); INDEX.with(|x| std::mem::take(&mut x.borrow_mut().snap)) // AETHERPAINTINDEXPERENGINE (SR1231): this engine's index
}

/// AETHERPAINTPERF2 (SR132): reads the paint inputs of the boxes `snap` (the last frame of `layout`) placed on
/// screen, before a relayout replaces or rewrites `layout`.
pub(crate) fn before_relayout(layout: &LayoutTree, snap: FrameSnap) -> Before {
    let inputs = snap.boxes.keys().map(|id| (*id, box_inputs(layout, *id))).collect();
    Before { snap, inputs, canvas: canvas_background(layout), outlines: any_outline(layout) }
}

/// AETHERPAINTPERF2 (SR132): the damage of the first frame after a relayout — the union of the old and new subtree
/// ink of every box whose place in the walk, origin, layout box or paint inputs differ between the frame `before`
/// read and an index walk of `layout` now (a box that left the screen: its old ink; one that came onto it: its new
/// ink). Box keys are stable across a kept relayout (`layout_core::retarget`), so an unchanged box compares equal.
/// A box that changed paints only inside its subtree ink, and every painter clips to the damage, so the frame is the
/// frame a viewport damage paints. None (the viewport) when the viewport, the scroll offset or the canvas background
/// moved, an author outline exists, or a changed box sits in a call whose own ink is unbounded (a transform or filter
/// group draws it elsewhere). The index walk leaves this layout's index and text boxes behind.
pub(crate) fn relayout_damage(
    layout: &LayoutTree,
    surface: &mut [u8],
    width: u32,
    height: u32,
    scroll_x: f64,
    scroll_y: f64,
    before: &Before,
) -> Option<Vec<(u32, u32, u32, u32)>> {
    if before.snap.size != (width, height) || before.snap.scroll != (scroll_x as i32, scroll_y as i32) || before.snap.boxes.is_empty() {
        return None;
    }
    if before.outlines || any_outline(layout) || canvas_background(layout) != before.canvas {
        return None;
    }
    // AETHERTOP (SR146): a top-layer change (a modal dialog's backdrop covers the viewport) paints the frame whole.
    if before.snap.top_gen != crate::js::toplayer::generation() {
        return None;
    }
    frame_walk(layout, surface, width, height, scroll_x, scroll_y, &[(0, 0, width, height)], true);
    INDEX.with(|x| {
        let x = x.borrow();
        let now = &x.snap;
        if now.size != (width, height) {
            return None;
        }
        // A call whose own ink is unbounded, or that sits in one: its pixels are not where its ink says.
        let grouped = |snap: &FrameSnap, id: NodeId| -> bool {
            let mut cur = Some(id);
            let mut hops = 0;
            while let Some(c) = cur {
                let Some(b) = snap.boxes.get(&c) else { return false };
                if b.own_unbounded {
                    return true;
                }
                cur = b.enclosing;
                hops += 1;
                if hops > 4096 {
                    return true;
                }
            }
            false
        };
        let mut rects: Vec<Ink> = Vec::new();
        for (id, old) in &before.snap.boxes {
            match now.boxes.get(id) {
                None => {
                    if grouped(&before.snap, *id) {
                        return None;
                    }
                    rects.push(old.ink);
                }
                Some(new) => {
                    let placed = old.seq == new.seq && old.enclosing == new.enclosing && old.abs == new.abs && old.layout == new.layout;
                    let same = placed && before.inputs.get(id).and_then(|t| t.as_ref()).is_some_and(|t| box_inputs(layout, *id).as_ref() == Some(t));
                    if !same {
                        if grouped(&before.snap, *id) || grouped(now, *id) {
                            return None;
                        }
                        rects.push(old.ink);
                        rects.push(new.ink);
                    }
                }
            }
        }
        for (id, new) in &now.boxes {
            if !before.snap.boxes.contains_key(id) {
                if grouped(now, *id) {
                    return None;
                }
                rects.push(new.ink);
            }
        }
        // Screen pixels, clamped to the viewport; many rects become their union.
        let (w, h) = (width as f32, height as f32);
        let mut out: Vec<(u32, u32, u32, u32)> = Vec::new();
        let mut all = INK_NONE;
        for r in rects {
            let (x0, y0, x1, y1) = (r.0.max(0.0).floor(), r.1.max(0.0).floor(), r.2.min(w).ceil(), r.3.min(h).ceil());
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            all = ink_union(all, (x0, y0, x1, y1));
            out.push((x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32));
        }
        if out.len() > 64 {
            out = vec![(all.0 as u32, all.1 as u32, (all.2 - all.0) as u32, (all.3 - all.1) as u32)];
        }
        Some(out)
    })
}

/// The union of the last frame's subtree ink of `nodes` (boxes it did not paint add nothing), and the scroll
/// offset that frame painted at; the rect is None when one of them is unbounded.
pub(crate) fn subtree_ink(nodes: &[NodeId]) -> (Option<Ink>, (i32, i32)) {
    index_install(); INDEX.with(|x| { // AETHERPAINTINDEXPERENGINE (SR1231): this engine's index
        let x = x.borrow();
        let mut acc = INK_NONE;
        for n in nodes {
            if let Some(r) = x.ink.get(n) {
                if r.0 == f32::NEG_INFINITY || r.2 == f32::INFINITY || r.1 == f32::NEG_INFINITY || r.3 == f32::INFINITY {
                    return (None, x.scroll);
                }
                acc = ink_union(acc, *r);
            }
        }
        (Some(acc), x.scroll)
    })
}

/// An element box's own ink (index walk): its border box, an outside list marker's reach left of it, or
/// unbounded for the painters whose extent is not bounded here.
#[allow(clippy::too_many_arguments)]
fn ink_element(
    layout: &LayoutTree, node_id: NodeId, tag: &str, spec: &crate::layout::PaintStyle, lb: &taffy::Layout, box_sx: f32, box_sy: f32,
    inherited: &Inherited,
) {
    let bars = layout_core::scroll::scrollbars(layout, node_id);
    let unbounded = layout.col_frags.get(&node_id).is_some_and(|f| !f.is_empty())
        || layout.multicol.contains_key(&node_id)
        || bars.v.is_some()
        || bars.h.is_some()
        || matches!(tag, "input" | "textarea" | "select" | "button" | "video" | "audio")
        || spec.marker.as_ref().is_some_and(|m| m.text.is_some());
    if unbounded {
        ink_add(INK_ALL);
        return;
    }
    let (bw, bh) = (lb.size.width.max(0.0), lb.size.height.max(0.0));
    let mut r = (box_sx - 2.0, box_sy - 2.0, box_sx + bw + 2.0, box_sy + bh + 2.0);
    // An outside marker ends at the content edge on the first line: a bullet one em before it, a counter
    // its text's width before it (40 em covers any ordinal the counter styles print).
    if spec.list_item.unwrap_or(tag == "li") && !inherited.text_hidden {
        let fs = spec.marker.as_ref().map_or(inherited.font_size, |m| m.size(inherited.font_size).max(inherited.font_size));
        r.0 -= 40.0 * fs + 4.0;
        r.1 -= 4.0 * fs; // the marker's glyphs about the first baseline (an empty item's sits below its top)
        r.3 += 4.0 * fs;
    }
    for s in spec.shadows.iter().flatten().filter(|s| !s.inset) { r = ink_union(r, effects::shadow_extent(s, box_sx, box_sy, bw, bh)); }
    ink_add(r);
}

mod boxpaint;
// AETHERPAINTPERF (SR130): rasterized glyph runs kept across frames.
mod glyphcache;
// AETHERA11Y (SR119): the keyboard focus ring, painted last from the accessibility theme.
pub mod focusring;
pub(crate) mod effects;
// AETHERMEDIA2 (SR134): the caption box and the blocked-autoplay play affordance over a <video>.
mod media_overlay;

fn in_clip(x: u32, y: u32, clip: Clip) -> bool {
    let (x0, y0, x1, y1) = clip;
    (x as f32) >= x0 && (x as f32) < x1 && (y as f32) >= y0 && (y as f32) < y1
}

fn in_damage(x: u32, y: u32, damage_rects: &[(u32, u32, u32, u32)]) -> bool {
    damage_rects
        .iter()
        .any(|&(dx, dy, dw, dh)| x >= dx && x < dx + dw && y >= dy && y < dy + dh)
}

fn put_px(surface: &mut [u8], width: u32, x: u32, y: u32, (r, g, b): (u8, u8, u8)) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 < surface.len() {
        surface[idx] = b;
        surface[idx + 1] = g;
        surface[idx + 2] = r;
        surface[idx + 3] = 255;
    }
}

fn blend_px(surface: &mut [u8], width: u32, x: u32, y: u32, (r, g, b): (u8, u8, u8), alpha: u8) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 < surface.len() {
        let a = alpha as u32;
        let inv = 255 - a;
        surface[idx] = ((b as u32 * a + surface[idx] as u32 * inv) / 255) as u8;
        surface[idx + 1] = ((g as u32 * a + surface[idx + 1] as u32 * inv) / 255) as u8;
        surface[idx + 2] = ((r as u32 * a + surface[idx + 2] as u32 * inv) / 255) as u8;
        surface[idx + 3] = 255;
    }
}

/// The inherited paint state at the root of the box tree (the UA's initial values).
fn root_inherited() -> Inherited {
    Inherited {
        color: (0, 0, 0), color_alpha: 1.0,
        font_size: 16.0,
        weight: 400,
        italic: false,
        stretch: 100,
        no_synth: 0, caps: 0,
        word_spacing: 0.0,
        rtl: false, bidi_ovr: 0,
        text_shadow: None,
        line_height: 0.0, // natural
        underline: false, deco_color: None, deco_alpha: 1.0, deco_style: 0, deco_thick: None, ul_offset: None, ul_pos: 0, deco_outer: DecoOuter::default(),
        nowrap: false,
        white_space: 0,
        word_break: 0,
        overflow_wrap: 0,
        letter_spacing: 0.0, caret_color: None, accent_color: None,
        line_through: false, overline: false,
        shift_y: 0.0,
        list_style: 1, list_image: None,
        family: crate::fonts::STANDARD, // the default standard font (Times New Roman)
        text_hidden: false,
        text_transform: 0,
        center_box: None,
        scheme: None,
    }
}

/// The Advancer a form control's value is painted with: the inherited font state along the box
/// tree's path from the root to `id` (the engine hit-tests a click into a field's text on it).
pub fn control_advancer(layout: &LayoutTree, id: NodeId) -> Option<Advancer> {
    Some(inherited_at(layout, id).advancer()) // AETHEROUTLINECURRENTCOLORUA (SR1131): the walk is `inherited_at` (file tail)
}

/// The focused text control's editing state, as the engine hands it to paint (AETHERINPUT, SR68): the
/// control, its caret and selection anchor (byte offsets into its value, on grapheme boundaries), and
/// whether the blinking caret is in its visible phase.
#[derive(Clone, Debug)]
pub struct FocusPaint {
    pub node: crate::dom::NodeRef,
    pub caret: usize, pub upstream: bool, // AETHERTEXTAREAWRAPAFFINITY (SR1213): the caret's soft-wrap affinity (forms::edit::EditState::upstream)
    pub anchor: usize,
    pub caret_visible: bool,
}

/// A focused field's selection highlight: Chromium's default active selection colour, translucent so the
/// glyphs over it keep their own colour.
const SELECTION_BG: (u8, u8, u8) = (0x33, 0x90, 0xFF);
const SELECTION_ALPHA: u8 = 102;

thread_local! {
    static FOCUS: std::cell::RefCell<Option<FocusPaint>> = const { std::cell::RefCell::new(None) };
}

/// Sets (or clears) the focused text control the next frames paint a caret and selection in.
pub fn set_focus(f: Option<FocusPaint>) {
    FOCUS.with(|c| *c.borrow_mut() = f);
}

fn focus_of(node: &crate::dom::NodeRef) -> Option<FocusPaint> {
    FOCUS.with(|c| {
        let c = c.borrow();
        let f = c.as_ref()?;
        // AETHER-FRAME-LIVE-VALUE (SR1740): in a nested document the painter walks a copy of the focused control.
        (&f.node == node || crate::frames::original(node.arena().as_ptr(), node.id().0) == Some(f.node.id().0)).then(|| f.clone())
    })
}

/// Fills the screen rect [x0, x1) x [y0, y1) with `color` at `alpha`, inside the damage and the clip.
#[allow(clippy::too_many_arguments)]
fn fill_rect(
    x0: f32, y0: f32, x1: f32, y1: f32, color: (u8, u8, u8), alpha: u8,
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let (xa, ya) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
    let (xb, yb) = ((x1.max(0.0) as u32).min(width), (y1.max(0.0) as u32).min(height));
    for y in ya..yb {
        for x in xa..xb {
            if in_damage(x, y, damage_rects) && in_clip(x, y, clip) {
                if alpha == 255 {
                    put_px(surface, width, x, y, color);
                } else {
                    blend_px(surface, width, x, y, color, alpha);
                }
            }
        }
    }
}

/// Draws `text` shaped (font_core: bidi, fallback, kerning, ligatures) with its pen at
/// (`origin_x`, `baseline_y`), glyphs at quarter-pixel x phases through Skia's A8 pre-blend for `color`
/// (fonts::raster). Returns the advance drawn.
#[allow(clippy::too_many_arguments)]
fn draw_shaped(
    text: &str, adv: &Advancer, origin_x: f32, baseline_y: f32, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) -> f32 {
    // AETHERPAINTPERF (SR130): the same run at the same pen (exact bits), size, spacing, direction, colour and font
    // set draws the same coverage: replay the pixels the rasterizer emitted, through the same clip, in order.
    if adv.small_caps != 0 { return small_caps_shaped(text, adv, origin_x, baseline_y, color, surface, width, height, damage_rects, clip); } let key = crate::perf::scoped().then(|| glyphcache::key(text, adv, origin_x, baseline_y, color));
    if let Some(run) = key.as_ref().and_then(glyphcache::get) {
        crate::perf::add_glyph(true);
        for &(px, py, a) in &run.px {
            plot_glyph_px(surface, width, height, damage_rects, clip, color, px, py, a);
        }
        return run.advance;
    }
    let record = key.is_some();
    let mut emitted: Vec<(i32, i32, u8)> = Vec::new();
    let lut = crate::fonts::raster::preblend(color);
    let placed = adv.place(text);
    let mut end = 0.0f32;
    for (g, x, dy) in &placed {
        end = end.max(*x - g.dx * adv.size + g.adv * adv.size);
        crate::fonts::raster::draw_glyph(g.face, g.gid, adv.size, origin_x + x, baseline_y + dy, &lut, &mut |px, py, a| {
            if record {
                emitted.push((px, py, a));
            }
            plot_glyph_px(surface, width, height, damage_rects, clip, color, px, py, a);
        });
    }
    let advance = adv.str(text).max(end);
    if let Some(k) = key {
        crate::perf::add_glyph(false);
        glyphcache::put(k, glyphcache::Run { px: emitted, advance });
    }
    advance
}

/// One rasterized glyph pixel of coverage `a` (already through the ink's pre-blend), clipped to the surface,
/// the damage and the clip.
#[allow(clippy::too_many_arguments)]
fn plot_glyph_px(
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip, color: (u8, u8, u8),
    px: i32, py: i32, a: u8,
) {
    let a = ink_alpha_scale(a); if px < 0 || py < 0 || a == 0 {
        return;
    }
    let (px, py) = (px as u32, py as u32);
    if px < width && py < height && in_damage(px, py, damage_rects) && in_clip(px, py, clip) {
        blend_px(surface, width, px, py, color, a);
    }
}

/// css-text-decor-3 §4: each shadow layer is the text's glyph coverage offset by (dx, dy), blurred by a
/// Gaussian of σ = blur/2 (Blink's `BlurRadiusToStdDev`), painted in the shadow colour beneath the text,
/// the first layer topmost.
#[allow(clippy::too_many_arguments)]
fn draw_text_shadows(
    text: &str, adv: &Advancer, origin_x: f32, baseline_y: f32, shadows: &[effects::Shadow],
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    if adv.small_caps != 0 { return small_caps_shadows(text, adv, origin_x, baseline_y, shadows, surface, width, height, damage_rects, clip); } if shadows.is_empty() {
        return;
    }
    let placed = adv.place(text);
    for sh in shadows.iter().rev() {
        let sigma = (sh.blur / 2.0).max(0.0);
        // the coverage mask of the run, in a box around its ink
        let (x0, y0, mw, mh) = text_shadow_mask(adv.str(text), adv.size, origin_x, baseline_y, sh);
        if mw <= 0 || mh <= 0 || mw as i64 * mh as i64 > 1 << 24 {
            continue;
        }
        let mut mask = vec![0f32; (mw * mh) as usize];
        let ident: [u8; 256] = std::array::from_fn(|i| i as u8);
        for (g, x, dy) in &placed {
            crate::fonts::raster::draw_glyph(g.face, g.gid, adv.size, origin_x + sh.dx + x, baseline_y + sh.dy + dy, &ident, &mut |px, py, a| {
                let (mx, my) = (px - x0, py - y0);
                if mx >= 0 && my >= 0 && mx < mw && my < mh {
                    let m = &mut mask[(my * mw + mx) as usize];
                    *m = (*m + a as f32 / 255.0).min(1.0);
                }
            });
        }
        if sigma > 0.0 {
            effects::gaussian_blur(&mut mask, mw as usize, mh as usize, sigma);
        }
        let c = sh.color.0;
        for my in 0..mh {
            for mx in 0..mw {
                let a = mask[(my * mw + mx) as usize] * sh.color.1;
                if a <= 0.0 {
                    continue;
                }
                let (px, py) = (x0 + mx, y0 + my);
                if px < 0 || py < 0 {
                    continue;
                }
                let (px, py) = (px as u32, py as u32);
                if px < width && py < height && in_damage(px, py, damage_rects) && in_clip(px, py, clip) {
                    blend_px(surface, width, px, py, c, (a * 255.0).round().min(255.0) as u8);
                }
            }
        }
    }
}

/// Text decoration lines of one painted span from `x0` to `x1` at `baseline` (css-text-decor-3 §2, the
/// face's `post` metrics as Blink uses them: fonts::decoration_metrics).
#[allow(clippy::too_many_arguments)]
fn draw_decorations(
    face: &Font, size: f32, deco: Deco, x0: f32, x1: f32, baseline: f32, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    draw_deco_outer(face, size, &deco.outer, x0, x1, baseline, color, surface, width, height, damage_rects, clip); if !(deco.underline || deco.line_through || deco.overline) || x1 <= x0 { // SR1210: the ancestors' entries first, this run's own on top
        return;
    }
    let m = crate::fonts::decoration_metrics(face, size); let color = deco.color.unwrap_or(color); let t = deco.thickness.unwrap_or(m.thickness); let k = deco_line_alpha(&deco);
    let mut hline = |xa0: f32, xb0: f32, top: f32, thick: f32| {
        let yi = top.round() as i32;
        for dy in 0..thick.round().max(1.0) as i32 {
            let yy = yi + dy;
            if yy < 0 || yy as u32 >= height {
                continue;
            }
            let xa = xa0.max(0.0).round() as u32;
            let xb = (xb0.max(0.0).round() as u32).min(width);
            for x in xa..xb {
                if in_damage(x, yy as u32, damage_rects) && in_clip(x, yy as u32, clip) {
                    deco_px(surface, width, x, yy as u32, color, k);
                }
            }
        }
    };
    if deco.underline {
        for (a, b, y, h) in deco_rects(deco.style, x0, x1, underline_top(face, size, &deco, baseline, &m, t), t) { hline(a, b, y, h); }
    }
    if deco.line_through {
        for (a, b, y, h) in deco_rects(deco.style, x0, x1, baseline - deco.thickness.map_or(m.line_through_offset, |t| -(-(m.overline_offset / 3.0) - t / 2.0 + 0.5).floor()), t) { hline(a, b, y, h); }
    } if deco.overline { for (a, b, y, h) in deco_rects(deco.style, x0, x1, baseline - m.overline_offset - t, t) { hline(a, b, y, h); } }
}

/// How one background (or mask) layer maps onto a box: the painted image
/// rectangle in box-local coordinates plus the repeat mode.
#[derive(Clone, Copy)]
struct BgGeometry {
    off_x: f32,
    off_y: f32,
    w: f32,
    h: f32,
    repeat: u8, // 0 repeat, 1 no-repeat, 2 repeat-x, 3 repeat-y
}

impl BgGeometry {
    /// Maps a box-local pixel to image-space UV, honouring the repeat mode.
    /// None = this pixel is outside every tile of the layer.
    fn sample(&self, lx: f32, ly: f32, iw: u32, ih: u32) -> Option<(u32, u32)> {
        let (rx, ry) = (matches!(self.repeat, 0 | 2), matches!(self.repeat, 0 | 3));
        let mut u = lx - self.off_x;
        let mut v = ly - self.off_y;
        if rx {
            u = u.rem_euclid(self.w);
        } else if u < 0.0 || u >= self.w {
            return None;
        }
        if ry {
            v = v.rem_euclid(self.h);
        } else if v < 0.0 || v >= self.h {
            return None;
        }
        Some((
            ((u / self.w * iw as f32) as u32).min(iw.saturating_sub(1)),
            ((v / self.h * ih as f32) as u32).min(ih.saturating_sub(1)),
        ))
    }
}

/// Resolves one length/percentage component against a reference length.
/// Returns None for `auto` and unparsed values.
fn bg_length(token: &str, reference: f32) -> Option<f32> {
    let t = token.trim();
    // calc()/min()/max()/clamp() — component CSS states icon metrics this way.
    if t.contains('(') {
        return crate::css::eval_length(t, Some(reference));
    }
    if let Some(p) = t.strip_suffix('%') {
        return p.parse::<f32>().ok().map(|p| p / 100.0 * reference);
    }
    for unit in ["px", "pt", "rem", "em"] {
        if let Some(n) = t.strip_suffix(unit) {
            let n: f32 = n.trim().parse().ok()?;
            return Some(match unit {
                "px" => n,
                "pt" => n * 4.0 / 3.0,
                _ => n * default_font_size("", 16.0),
            });
        }
    }
    t.parse::<f32>().ok().filter(|n| *n == 0.0)
}

/// Splits a background-/mask- component list on whitespace that sits outside
/// any parentheses, so `max(calc(1rem + 4px), 10px)` stays one token.
fn split_components(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => {
                if i > start {
                    out.push(&value[start..i]);
                }
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    if start < value.len() {
        out.push(&value[start..]);
    }
    out
}

/// Resolves background-size / background-position / background-repeat into
/// the painted rectangle. `size`/`position` are the declared strings (None
/// = CSS initial: `auto` and `0% 0%`).
fn resolve_bg_geometry(
    size: Option<&str>,
    position: Option<&str>,
    repeat: Option<u8>,
    box_w: f32,
    box_h: f32,
    img_w: f32,
    img_h: f32,
) -> BgGeometry {
    // --- background-size ---
    let (mut w, mut h) = (img_w, img_h);
    match size.map(str::trim) {
        Some("cover") | Some("contain") => {
            let s = if size == Some("cover") {
                (box_w / img_w).max(box_h / img_h)
            } else {
                (box_w / img_w).min(box_h / img_h)
            };
            w = img_w * s;
            h = img_h * s;
        }
        Some(v) if !v.is_empty() && v != "auto" => {
            let mut it = split_components(v).into_iter();
            let a = it.next().unwrap_or("auto");
            let b = it.next();
            let rw = bg_length(a, box_w);
            let rh = b.and_then(|b| bg_length(b, box_h));
            match (rw, rh) {
                // One value (or an explicit `auto` partner): the other axis
                // keeps the intrinsic aspect ratio.
                (Some(rw), None) => {
                    w = rw;
                    h = img_h * (rw / img_w);
                }
                (None, Some(rh)) => {
                    h = rh;
                    w = img_w * (rh / img_h);
                }
                (Some(rw), Some(rh)) => {
                    w = rw;
                    h = rh;
                }
                (None, None) => {}
            }
        }
        _ => {}
    }
    let (w, h) = (w.max(0.01), h.max(0.01));

    // --- background-position ---
    let mut off_x = 0.0;
    let mut off_y = 0.0;
    if let Some(pos) = position {
        let tokens: Vec<&str> = split_components(pos);
        // Keyword tokens name their own axis; anything else fills
        // horizontal-then-vertical in source order.
        let mut horiz: Option<&str> = None;
        let mut vert: Option<&str> = None;
        for t in &tokens {
            match *t {
                "left" | "right" => horiz = Some(t),
                "top" | "bottom" => vert = Some(t),
                "center" => {
                    if horiz.is_none() && vert.is_some() {
                        horiz = Some("center");
                    } else if horiz.is_none() {
                        horiz = Some("center");
                    } else if vert.is_none() {
                        vert = Some("center");
                    }
                }
                other => {
                    if horiz.is_none() {
                        horiz = Some(other);
                    } else if vert.is_none() {
                        vert = Some(other);
                    }
                }
            }
        }
        // A lone horizontal keyword/value centres nothing vertically: the
        // vertical component defaults to `center` per the CSS grammar only
        // when a keyword was used; a bare length defaults to 0 for the
        // second component in the one-value form -> `center` per spec.
        let resolve = |tok: Option<&str>, free: f32, span: f32| -> f32 {
            match tok {
                None | Some("left") | Some("top") => 0.0,
                Some("right") | Some("bottom") => free,
                Some("center") => free / 2.0,
                Some(t) => {
                    if t.ends_with('%') {
                        bg_length(t, free).unwrap_or(0.0)
                    } else {
                        bg_length(t, span).unwrap_or(0.0)
                    }
                }
            }
        };
        off_x = resolve(horiz, box_w - w, box_w);
        off_y = resolve(
            if tokens.len() == 1 && vert.is_none() { Some("center") } else { vert },
            box_h - h,
            box_h,
        );
    }

    BgGeometry { off_x, off_y, w, h, repeat: repeat.unwrap_or(0) }
}

/// Test hook: the resolved background/mask rectangle as
/// `(off_x, off_y, w, h)`. Keeps `BgGeometry` private to the renderer.
#[cfg(test)]
pub(crate) fn test_bg_geometry(
    size: Option<&str>,
    position: Option<&str>,
    repeat: Option<u8>,
    box_w: f32,
    box_h: f32,
    img_w: f32,
    img_h: f32,
) -> (f32, f32, f32, f32) {
    let g = resolve_bg_geometry(size, position, repeat, box_w, box_h, img_w, img_h);
    (g.off_x, g.off_y, g.w, g.h)
}

/// Transforms text based on text-transform property: 0 = none, 1 = uppercase, 2 = lowercase, 3 = capitalize.
pub(crate) fn transform_text(text: &str, transform: u8) -> String {
    match transform {
        1 => text.to_uppercase(),
        2 => text.to_lowercase(),
        3 => {
            // capitalize: uppercase first letter of each word
            text.split_whitespace()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        _ => text.to_string(),
    }
}

/// Draws `text` starting at (origin_x, origin_y), wrapping at `max_width`
/// (white-space: normal, no decoration beyond `underline`).
#[allow(clippy::too_many_arguments)]
fn draw_text(
    text: &str,
    origin_x: f32,
    origin_y: f32,
    max_width: f32,
    adv: &Advancer,
    line_height_mult: f32,
    color: (u8, u8, u8),
    underline: bool,
    surface: &mut [u8],
    width: u32,
    height: u32,
    damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    let deco = Deco { underline, line_through: false, overline: false, color: None, alpha: 1.0, style: 0, thickness: None, ul_offset: None, ul_pos: 0, outer: DecoOuter::default() };
    draw_lines(
        text, origin_x, origin_y, max_width, adv, line_height_mult, color,
        &crate::fonts::lines::TextMode::default(), deco, &[], surface, width, height, damage_rects, clip,
    );
}

/// The inherited paint state of an element's subtree: font, colour,
/// decorations, white-space, list style, super/sub shift (CSS 2.2 §6.2,
/// with the html.css UA defaults by tag).
fn inherit_element(inherited: &mut Inherited, tag: &str, spec: &crate::layout::PaintStyle, dom_node: &crate::dom::NodeRef, node: NodeId) { // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the inherited fields a display: contents parent hands its promoted children are css::contents_fold's list (keep in step)
    if spec.text_shadows.is_some() {
        inherited.text_shadow = Some(node);
    }
    let parent_font_size = inherited.font_size; let parent_deco = deco_now(inherited); // SR1210: the parent's decoration chain, read before the line writes below
    let own_family = spec
        .family
        .unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_FAMILY, inherited.family, |f| crate::layout::default_family(tag, f)));
    inherited.font_size = spec.used_font_size.or(spec.font_size).unwrap_or_else(|| {
        layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_FONT_SIZE, inherited.font_size, |fs| crate::layout::ua_font_size(tag, fs, inherited.family, own_family))
    });
    inherited.weight = spec
        .weight
        .map(|w| w.resolve(inherited.weight))
        .unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_WEIGHT, inherited.weight, |w| crate::layout::default_weight(tag, w)));
    inherited.italic =
        spec.italic.unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_ITALIC, inherited.italic, |i| crate::layout::default_italic(tag, i)));
    if let Some(st) = spec.stretch {
        inherited.stretch = st;
    }
    inherited.no_synth = spec.no_synth(inherited.no_synth); inherited.caps = spec.caps(inherited.caps);
    if let Some(ws) = spec.word_spacing {
        inherited.word_spacing = ws;
    }
    inherited.rtl = spec.rtl.unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_DIRECTION, inherited.rtl, |r| crate::layout::default_rtl(dom_node, r))); inherited.bidi_ovr = bidi_override_of(inherited.bidi_ovr, inherited.rtl, unicode_bidi_of(tag, spec, dom_node)); inherited.rtl = layout_core::plaintext_rtl(dom_node, unicode_bidi_of(tag, spec, dom_node), inherited.rtl);
    inherited.family = spec
        .family
        .unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_FAMILY, inherited.family, |f| crate::layout::default_family(tag, f)));
    if let Some(lh) = spec.line_height {
        inherited.line_height = lh;
    }
    if let Some(tt) = spec.text_transform {
        inherited.text_transform = tt;
    }

    if deco_chain_restarts(tag, spec) { // SR1058 fold (trunk red since SR1053): css-text-decor-3 §2.1: an ancestor's decoration is not propagated into an atomic inline (a control); it resets here, and only the control's own rule decorates its text // SR1212: + atomic inlines, floats, abspos / fixed (deco_chain_restarts)
        inherited.underline = false; inherited.line_through = false; inherited.overline = false; inherited.deco_color = None;
    }
    if layout_core::ua_underline_style(tag, dom_node).is_some() && spec.underline != Some(false) { // SR1189: the a / u table is layout_core's shared reader (SR1207: abbr / acronym [title] by node)
        inherited.underline = true;
    }
    if let Some(u) = spec.underline.filter(|&u| u) {
        inherited.underline = u;
    }
    if let Some(nw) = spec.nowrap {
        inherited.nowrap = nw;
    }
    inherited.white_space = spec
        .white_space
        .unwrap_or_else(|| layout_core::css::white_space_halves(Some(spec), layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_WHITE_SPACE, inherited.white_space, |w| crate::layout::default_white_space(tag, w))));
    if let Some(v) = spec.word_break { inherited.word_break = v; }
    if let Some(v) = spec.overflow_wrap { inherited.overflow_wrap = v; }
    if let Some(v) = spec.letter_spacing { inherited.letter_spacing = v; } caret_inherit(inherited, spec); if let Some(c) = spec.accent_color { inherited.accent_color = c; } // SR1268: accent-color rides Inherited
    inherited.line_through = spec
        .line_through
        .unwrap_or_else(|| crate::layout::default_line_through(tag, false)) || inherited.line_through; inherited.overline = spec.overline.unwrap_or(false) || inherited.overline;
    // html.css list styles: ul disc (circle one level down,
    // square deeper), ol decimal; inherited into the items.
    inherited.list_style = list_style_of(tag, inherited.list_style, spec, dom_node); if spec.list_image.is_some() { inherited.list_image = Some(node); } // AETHERLISTSTYLECONTENTIMAGE (SR1258)
    // Blink: super raises by parent-size/3 + 1, sub lowers by
    // parent-size/5 + 1.
    match layout_core::default_vertical_align(tag).map(|v| v.0) { // SR1207: the ONE UA vertical-align table
        Some(2) => inherited.shift_y -= parent_font_size / 3.0 + 1.0,
        Some(1) => inherited.shift_y += parent_font_size / 5.0 + 1.0,
        _ => {}
    }
    if spec.text_hidden == Some(true) {
        inherited.text_hidden = true;
    }
    inherited.scheme = scheme_of(spec, inherited.scheme); inherited.color = spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_COLOR, inherited.color, |c| {
        ua_color(tag, c, inherited.scheme)
        // AETHEROUTLINECURRENTCOLORUA (SR1131): the a / control (SR1001 ButtonText) / html UA table is `ua_color` (file tail),
        // read by computed_report too
    })); inherited.color_alpha = color_alpha_of(spec, tag, inherited.color_alpha); deco_ink(inherited, parent_deco, tag, layout_core::ua_underline_style(tag, dom_node), spec); // AETHERCSSTEXTDECORATIONPROPAGATEINK (SR1053): after the colour write, so currentcolor is this element's ink
}

/// Draws one line's worth of text with its baseline at `baseline_y` — an
/// inline formatting context's text fragment (layout::inline): shadows,
/// then the shaped glyphs, then decorations spanning the fragment.
#[allow(clippy::too_many_arguments)]
fn draw_glyph_run(
    text: &str,
    origin_x: f32,
    baseline_y: f32,
    adv: &Advancer,
    color: (u8, u8, u8),
    deco: Deco,
    shadows: &[effects::Shadow],
    surface: &mut [u8],
    width: u32,
    height: u32,
    damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    draw_text_shadows(text, adv, origin_x, baseline_y, shadows, surface, width, height, damage_rects, clip);
    let w = draw_shaped(text, adv, origin_x, baseline_y, color, surface, width, height, damage_rects, clip);
    if let Some(face) = crate::fonts::face(&adv.sel) {
        // The fragment's spaces are inside its inline box (the line's hanging
        // spaces were already removed by layout), so the decoration spans them.
        draw_decorations(face, adv.size, deco, origin_x, origin_x + w, baseline_y, color, surface, width, height, damage_rects, clip);
    }
}

/// Positioned (relative/absolute/fixed/sticky) with an integer z-index,
/// fixed/sticky, a flex item with an integer z-index, or opacity < 1:
/// the box forms a stacking context (CSS 2.2 §9.9.1, css-position-3 §8,
/// css-flexbox-1 §4.3, css-color-4 §15).
pub(crate) fn is_stacking_context(layout: &LayoutTree, id: NodeId) -> bool {
    let Some(p) = layout.paint_map.get(&id) else { return false };
    let kind = p.position_kind.unwrap_or(0);
    let z = p.z_index.flatten();
    if matches!(kind, 3 | 4) || (kind != 0 && z.is_some()) {
        return true;
    }
    if p.opacity.is_some_and(|o| o < 1.0) || p.isolate == Some(true) || p.stacking_hint() { // SR1299: will-change / contain / mix-blend-mode; SR1268: css-compositing-1 §3.4 isolation: isolate
        return true;
    }
    // css-transforms-1 §3 / css-masking-1 §5: a transform or a clip-path other than none.
    if p.transform.as_ref().is_some_and(|t| !t.is_empty())
        || p.tf_translate.is_some()
        || p.tf_rotate.is_some()
        || p.tf_scale.is_some()
        || p.clip_path.as_ref().is_some_and(|c| c.is_some())
        // Filter Effects 1 §5 / 2 §3: a filter or backdrop-filter other than none (AETHERSTYLE3 SR103).
        || p.filter.as_ref().is_some_and(|f| f.is_some())
        || p.backdrop_filter.as_ref().is_some_and(|f| f.is_some())
    {
        return true;
    }
    z.is_some()
        && layout
            .taffy
            .parent(id)
            .and_then(|par| layout.paint_map.get(&par))
            .and_then(|pp| pp.flex_container)
            == Some(true)
}

/// Painted as a layer of its stacking context rather than in normal flow.
fn is_layered(layout: &LayoutTree, id: NodeId) -> bool {
    layout.paint_map.get(&id).and_then(|p| p.position_kind).is_some_and(|k| k != 0)
        || is_stacking_context(layout, id)
}

/// The layer's z: its integer z-index, else 0 (auto paints at 0).
fn z_of(layout: &LayoutTree, id: NodeId) -> i32 {
    layout.paint_map.get(&id).and_then(|p| p.z_index).flatten().unwrap_or(0)
}

/// The vertical offset of a table cell's content (CSS 2.2 §17.5.4): middle
/// (the UA default) centres the line boxes in the content box, bottom puts
/// them at its end, top/baseline leave them at the top.
fn cell_valign_offset(layout: &LayoutTree, id: NodeId, content_h: f32) -> f32 {
    let is_cell = layout
        .node_map
        .get(&id)
        .and_then(|n| n.as_element().map(|e| matches!(e.name.local.as_ref(), "td" | "th")))
        .unwrap_or(false);
    if !is_cell {
        return 0.0;
    }
    let Ok(l) = layout.taffy.layout(id) else { return 0.0 };
    let inner = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom;
    let free = (inner - content_h).max(0.0);
    match layout.paint_map.get(&id).and_then(|p| p.vertical_align).map(|v| v.0) {
        Some(0 | 6) => 0.0,
        Some(7) => free,
        _ => (free / 2.0).floor(),
    }
}

/// Text decoration lines of one run.
#[derive(Clone, Copy, Default)]
struct Deco {
    underline: bool,
    line_through: bool, overline: bool, color: Option<(u8, u8, u8)>, alpha: f32, style: u8, thickness: Option<f32>, ul_offset: Option<f32>, ul_pos: u8, outer: DecoOuter,
}

/// Draws a run on the lines fonts::lines breaks it into — the same breaker
/// the measurer used, so the run fills exactly its measured box.
#[allow(clippy::too_many_arguments)]
fn draw_lines(
    text: &str,
    origin_x: f32,
    origin_y: f32,
    max_width: f32,
    adv: &Advancer,
    line_height_mult: f32,
    color: (u8, u8, u8),
    mode: &crate::fonts::lines::TextMode,
    deco: Deco,
    shadows: &[effects::Shadow],
    surface: &mut [u8],
    width: u32,
    height: u32,
    damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    let Some(font) = crate::fonts::face(&adv.sel) else { return };
    let size = adv.size;
    let ascent = crate::fonts::baseline_offset(font, size, line_height_mult);
    let line_height = crate::fonts::line_height(font, size, line_height_mult);
    let lines = crate::fonts::lines::break_lines(adv, text, mode, max_width);
    for (i, line) in lines.iter().enumerate() {
        let baseline_y = origin_y + i as f32 * line_height + ascent;
        draw_text_shadows(&line.text, adv, origin_x, baseline_y, shadows, surface, width, height, damage_rects, clip);
        draw_shaped(&line.text, adv, origin_x, baseline_y, color, surface, width, height, damage_rects, clip);
        // Decorations span the line's ink extent (leading/trailing
        // collapsible spaces excluded).
        let lead = &line.text[..line.text.len() - line.text.trim_start_matches(' ').len()];
        let trail = &line.text[line.text.trim_end_matches(' ').len()..];
        let (lead_w, trail_w) = (adv.str(lead), adv.str(trail));
        let (x0, x1) = (origin_x + lead_w, origin_x + (line.width - trail_w).max(lead_w));
        draw_decorations(font, size, deco, x0, x1, baseline_y, color, surface, width, height, damage_rects, clip);
    }
}

/// The ordinal of a list item: its `value`, else the list's `start` (1)
/// plus the number of preceding items (`reversed` counts down).
fn list_ordinal(li: &crate::dom::NodeRef) -> i64 {
    let attr_num = |n: &crate::dom::NodeRef, a: &str| {
        n.as_element().and_then(|e| e.attributes.borrow().get(a).and_then(|v| v.trim().parse::<i64>().ok()))
    };
    if let Some(v) = attr_num(li, "value") {
        return v;
    }
    let is_li = |n: &crate::dom::NodeRef| n.as_element().is_some_and(|e| e.name.local.as_ref() == "li");
    let before = li.preceding_siblings().filter(|n| is_li(n)).count() as i64;
    let parent = li.parent();
    let reversed = parent.as_ref().and_then(|p| p.as_element().map(|e| e.attributes.borrow().get("reversed").is_some())).unwrap_or(false);
    if reversed {
        let total = parent.as_ref().map(|p| p.children().filter(|n| is_li(n)).count() as i64).unwrap_or(1);
        parent.as_ref().and_then(|p| attr_num(p, "start")).unwrap_or(total) - before
    } else {
        parent.as_ref().and_then(|p| attr_num(p, "start")).unwrap_or(1) + before
    }
}

fn roman(mut n: i64) -> String {
    if n <= 0 || n >= 4000 {
        return n.to_string();
    }
    let table = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (v, r) in table {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn alpha(n: i64) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let mut n = n;
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
    }
    s.iter().rev().collect()
}

/// The marker text of a counter style (css-counter-styles-3 §6-7 for the
/// predefined styles): "3. ", "c. ", "iv. ", "03. ".
pub(crate) fn marker_text(style: u8, n: i64) -> String {
    format!("{}. ", counter_text(style.max(4), n))
}

/// A counter's representation in a predefined counter style (css-counter-styles-3 §6-7), for
/// `counter()`/`counters()` (AETHERGEN, SR71): the `list_style` codes; disc/circle/square are the
/// UA's bullet characters, `none` is empty, a value outside an alphabetic/additive style's range
/// falls back to decimal.
pub(crate) fn counter_text(style: u8, n: i64) -> String {
    match style {
        0 => String::new(),
        1 => "\u{2022}".into(),
        2 => "\u{25E6}".into(),
        3 => "\u{25AA}".into(),
        5 => alpha(n),
        6 => alpha(n).to_uppercase(),
        7 => roman(n),
        8 => roman(n).to_uppercase(),
        9 if (0..10).contains(&n) => format!("0{n}"),
        9 if (-9..0).contains(&n) => format!("-0{}", -n),
        10 if n > 0 => {
            const GREEK: [char; 24] = ['α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ', 'τ', 'υ', 'φ', 'χ', 'ψ', 'ω'];
            let mut n = n;
            let mut s = Vec::new();
            while n > 0 {
                n -= 1;
                s.push(GREEK[(n % 24) as usize]);
                n /= 24;
            }
            s.iter().rev().collect()
        }
        _ => n.to_string(),
    }
}

/// Paints an outside list marker. Bullets are Blink's shapes — a disc,
/// circle or square of about a third of the em, centred ~0.27em above the
/// baseline, its left edge one em before the content edge; counters are
/// the marker text in the item's font, ending at the content edge.
#[allow(clippy::too_many_arguments)]
fn paint_marker(
    li: &crate::dom::NodeRef, style: u8, content_x: f32, baseline: f32, adv: &Advancer,
    color: (u8, u8, u8), surface: &mut [u8], width: u32, height: u32,
    damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let fs = adv.size;
    if (1..=3).contains(&style) {
        let d = (fs * 0.31).round().max(3.0);
        let x = (content_x - fs).round();
        let cy = baseline - (fs * 0.27).round();
        let y = (cy - d / 2.0).round();
        let mut blend_at = |px: u32, py: u32, c: (u8, u8, u8), a: f32| {
            if !in_damage(px, py, damage_rects) || !in_clip(px, py, clip) {
                return;
            }
            if a >= 0.999 {
                put_px(surface, width, px, py, c);
            } else if a > 0.0 {
                blend_px(surface, width, px, py, c, (a * 255.0).round() as u8);
            }
        };
        match style {
            1 => boxpaint::paint(x, y, d, d, [d / 2.0; 4], [None; 4], Some(color), width, height, &mut blend_at),
            2 => boxpaint::paint(x, y, d, d, [d / 2.0; 4], [Some((1.0, color, 0, 1.0)); 4], None, width, height, &mut blend_at),
            _ => boxpaint::paint(x, y, d, d, [0.0; 4], [None; 4], Some(color), width, height, &mut blend_at),
        }
        return;
    }
    let text = marker_text(style, list_ordinal(li));
    let w = adv.str(&text);
    draw_shaped(&text, adv, content_x - w, baseline, color, surface, width, height, damage_rects, clip);
}

/// A checkbox or radio at Chromium's control-theme look: 13x13, a 1px
/// #767676 frame (radius 2, or a circle) on white; checked, a #0075ff fill
/// with a white tick, or a #0075ff ring around a #0075ff dot.
#[allow(clippy::too_many_arguments)]
fn paint_checkable(
    x: f32, y: f32, w: f32, h: f32, radio: bool, checked: bool, accent: Option<(u8, u8, u8)>,
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let mut blend_at = |px: u32, py: u32, c: (u8, u8, u8), a: f32| {
        if !in_damage(px, py, damage_rects) || !in_clip(px, py, clip) {
            return;
        }
        if a >= 0.999 {
            put_px(surface, width, px, py, c);
        } else if a > 0.0 {
            blend_px(surface, width, px, py, c, (a * 255.0).round() as u8);
        }
    };
    let blue = accent.unwrap_or((0, 117, 255)); // SR1268: accent-color, else Chromium's #0075ff
    let grey = (118, 118, 118);
    let r = if radio { [w.min(h) / 2.0; 4] } else { [2.0; 4] };
    let frame = |c| [Some((1.0, c, 0u8, 1.0)); 4];
    if radio {
        if checked {
            boxpaint::paint(x, y, w, h, r, frame(blue), Some((255, 255, 255)), width, height, &mut blend_at);
            let d = w.min(h) * 0.55;
            boxpaint::paint(x + (w - d) / 2.0, y + (h - d) / 2.0, d, d, [d / 2.0; 4], [None; 4], Some(blue), width, height, &mut blend_at);
        } else {
            boxpaint::paint(x, y, w, h, r, frame(grey), Some((255, 255, 255)), width, height, &mut blend_at);
        }
        return;
    }
    if !checked {
        boxpaint::paint(x, y, w, h, r, frame(grey), Some((255, 255, 255)), width, height, &mut blend_at);
        return;
    }
    boxpaint::paint(x, y, w, h, r, [None; 4], Some(blue), width, height, &mut blend_at);
    // The tick: (3, 6.7) -> (5.4, 9.4) -> (10.3, 3) in the 13px box (fitted to Chromium's 1x pixels).
    let seg = |p: (f32, f32), q: (f32, f32), blend: &mut dyn FnMut(u32, u32, (u8, u8, u8), f32)| {
        let (x0, y0, x1, y1) = (x + p.0 * w / 13.0, y + p.1 * h / 13.0, x + q.0 * w / 13.0, y + q.1 * h / 13.0);
        let (minx, maxx) = (x0.min(x1).floor() - 1.0, x0.max(x1).ceil() + 1.0);
        let (miny, maxy) = (y0.min(y1).floor() - 1.0, y0.max(y1).ceil() + 1.0);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = dx * dx + dy * dy;
        let mut yy = miny;
        while yy <= maxy {
            let mut xx = minx;
            while xx <= maxx {
                let (cx, cy) = (xx + 0.5, yy + 0.5);
                let t = (((cx - x0) * dx + (cy - y0) * dy) / len2).clamp(0.0, 1.0);
                let (ex, ey) = (cx - (x0 + t * dx), cy - (y0 + t * dy));
                let d = (ex * ex + ey * ey).sqrt();
                let a = (1.25 - d).clamp(0.0, 1.0);
                if a > 0.0 && xx >= 0.0 && yy >= 0.0 {
                    blend(xx as u32, yy as u32, (255, 255, 255), a);
                }
                xx += 1.0;
            }
            yy += 1.0;
        }
    };
    seg((3.0, 6.7), (5.4, 9.4), &mut blend_at);
    seg((5.4, 9.4), (10.3, 3.0), &mut blend_at);
}

/// Single-line advance width of `text`, measured EXACTLY the way `draw_text`
/// lays it out (whitespace collapsed, shaped). Centering a control label
/// with any other measurement drifts.
fn measure_text_width(text: &str, adv: &Advancer) -> f32 {
    adv.str(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// (ascent, descent) in pixels at `font_size` — descent is positive-down, so
/// the inked extent of one line is `ascent + descent`.
fn text_extents(font: &Font, font_size: f32) -> (f32, f32) {
    let metrics = font.metrics();
    let scale = font_size / metrics.units_per_em as f32;
    (metrics.ascent * scale, -metrics.descent * scale)
}

/// `draw_text` origin_y that puts the FIRST line's inked extent centred on
/// `center_y`. `draw_text` adds the ascent to reach the baseline, so the
/// origin sits half an inked line above the centre.
fn centered_line_origin_y(font: &Font, font_size: f32, center_y: f32) -> f32 {
    let (ascent, descent) = text_extents(font, font_size);
    center_y - (ascent + descent) / 2.0
}

// ---- AETHERFILECOLORPAINT (SR456): a file input's button and status, a color input's swatch ----------------------

/// AETHERFILECOLORPAINT (SR456): paints an `<input type=file>` or `<input type=color>` whose border box is at
/// (`bx`, `by`) sized `bw` x `bh` with its taffy `bord` / `pad` edges, and says whether it did (any other element:
/// false, nothing touched). File (Chromium LayoutFileUploadControl, the strings layout_core's `file_label`): the
/// button first, the input's own UA edges standing for the button's as `control_intrinsic` sized them, its caption
/// centred by the push caption's ONE rule `caption_box` over that button sub-box; then the status text 4 px
/// (kAfterButtonSpacing) after the button's border box on the same line top; both in the element's font and
/// `color`, clipped to the input's padding box. Color: the value (`forms::control_value`, the dirty value js
/// sanitized, else the attribute) through the cascade's own `parse_color_str`, black when it does not parse (the
/// sanitization default #000000), filled in Chromium's swatch: layout_core `COLOR_SWATCH`'s inset from the border
/// box, a 1 px frame in its colour round the fill.
/// AETHERFILEFACE (SR463): the file input itself paints no ButtonFace and no frame; the button sub-box gets both first.
#[allow(clippy::too_many_arguments)]
fn paint_file_color(
    dom_node: &crate::dom::NodeRef, tag: &str, bx: f32, by: f32, bw: f32, bh: f32,
    bord: taffy::Rect<f32>, pad: taffy::Rect<f32>, inherited: &Inherited, font: Option<&'static Font>, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) -> bool {
    if tag != "input" {
        return false;
    }
    match crate::forms::input_type(dom_node).as_str() {
        "file" => {
            let (button, _) = layout_core::file_label(dom_node.as_element().is_some_and(|e| e.attributes.borrow().get("multiple").is_some()));
            let Some(font) = crate::fonts::face(&inherited.sel()).or(font) else { return true };
            let adv = inherited.advancer();
            let (ascent, descent) = text_extents(font, inherited.font_size);
            let button_w = measure_text_width(button, &adv);
            // AETHERFILEUAEDGES (SR459): the input has no UA edges (layout_core `ua_control`), so the button sub-box sits at
            // the input's content origin and takes the button's OWN edges, `push_button_edges`, as `control_intrinsic` sizes it.
            let (bb, bp) = layout_core::push_button_edges();
            let (cx0, cy0) = (bx + bord.left + pad.left, by + bord.top + pad.top);
            let ch = (bh - bord.top - pad.top - bord.bottom - pad.bottom).max(0.0);
            let btn_bw = button_w + bp.left + bb.left + bp.right + bb.right;
            let btn = layout_core::caption_box(cx0, cy0, btn_bw, ch, bb, bp, button_w, ascent, descent);
            let whole = layout_core::caption_box(bx, by, bw, bh, bord, pad, 0.0, ascent, descent);
            let c = whole.clip;
            let clip = (clip.0.max(c.0), clip.1.max(c.1), clip.2.min(c.2), clip.3.min(c.3));
            // AETHERFILEFACE (SR463): the button's face and frame on its sub-box, the push path's pixels (its 1px #767676
            // control frame, square, over ButtonFace) as the swatch's fill_rect pair draws a framed fill; the input paints none.
            let (fx0, fy0, fx1, fy1) = (cx0, cy0, cx0 + btn_bw, cy0 + ch);
            if fx1 > fx0 && fy1 > fy0 {
                fill_rect(fx0, fy0, fx1, fy1, layout_core::ua_colours(inherited.scheme).frame, 255, surface, width, height, damage_rects, clip);
                fill_rect(fx0 + 1.0, fy0 + 1.0, fx1 - 1.0, fy1 - 1.0, layout_core::ua_colours(inherited.scheme).face, 255, surface, width, height, damage_rects, clip);
            }
            draw_text(button, btn.x, btn.top, f32::MAX, &adv, 0.0, color, false, surface, width, height, damage_rects, clip);
            draw_text(&file_status_fit(dom_node, &adv, bx + bw - bord.right - pad.right - (cx0 + btn_bw + 4.0)), cx0 + btn_bw + 4.0, btn.top, f32::MAX, &adv, 0.0, color, false, surface, width, height, damage_rects, clip);
            true
        }
        "color" => {
            let value = crate::forms::control_value(dom_node);
            let fill = crate::css::parse_color_str(&value).unwrap_or((0, 0, 0));
            let (ix, iy, frame) = layout_core::COLOR_SWATCH;
            let (x0, y0, x1, y1) = (bx + ix, by + iy, bx + bw - ix, by + bh - iy);
            if x1 > x0 && y1 > y0 {
                fill_rect(x0, y0, x1, y1, frame, 255, surface, width, height, damage_rects, clip);
                fill_rect(x0 + 1.0, y0 + 1.0, x1 - 1.0, y1 - 1.0, fill, 255, surface, width, height, damage_rects, clip);
            }
            true
        }
        _ => false,
    }
}

/// UNAOS_LAYOUTDUMP=<max-depth>: writes the computed box tree (tag, id/class,
/// rect, display, paint gates) to stderr. Diagnostic only — off by default.
pub fn dump_layout(layout: &LayoutTree) {
    let Ok(max_depth) = std::env::var("UNAOS_LAYOUTDUMP") else { return };
    let max_depth: usize = max_depth.trim().parse().unwrap_or(6);
    fn walk(layout: &LayoutTree, id: NodeId, x: f32, y: f32, depth: usize, max_depth: usize) {
        let Ok(b) = layout.taffy.layout(id) else { return };
        let (cx, cy) = (x + b.location.x, y + b.location.y);
        if depth <= max_depth {
            let st = layout.taffy.style(id);
            let disp = st.map(|s| format!("{:?}", s.display)).unwrap_or_default();
            let p = layout.paint_map.get(&id);
            let mut desc = String::new();
            if let Some(n) = layout.node_map.get(&id) {
                if let Some(el) = n.as_element() {
                    desc.push_str(el.name.local.as_ref());
                    let a = el.attributes.borrow();
                    if let Some(i) = a.get("id") {
                        desc.push_str(&format!("#{}", i));
                    }
                    if let Some(c) = a.get("class") {
                        desc.push_str(&format!(".{}", &c[..c.len().min(60)]));
                    }
                } else if n.as_text().is_some() {
                    let t = n.text_contents();
                    let t = t.trim();
                    desc = format!("\"{}\"", &t[..t.len().min(40)]);
                }
            }
            eprintln!(
                "{:indent$}{} @({:.0},{:.0}) {:.0}x{:.0} {} hid={:?} clip={:?}",
                "", desc, cx, cy, b.size.width, b.size.height, disp,
                p.and_then(|p| p.hidden), p.and_then(|p| p.clip),
                indent = depth * 2,
            );
            if let Some(il) = layout.inline.get(&id) {
                for (t, h, b) in &il.lines {
                    eprintln!("{:indent$}| line y={t:.2} h={h:.2} baseline={b:.2}", "", indent = depth * 2 + 2);
                }
                for f in &il.frags {
                    eprintln!("{:indent$}| {f:?}", "", indent = depth * 2 + 2);
                }
            }
        }
        if depth >= max_depth {
            return;
        }
        if let Ok(kids) = layout.taffy.children(id) {
            for k in kids {
                walk(layout, k, cx, cy, depth + 1, max_depth);
            }
        }
    }
    walk(layout, layout.root_node, 0.0, 0.0, 0, max_depth);
}

/// The colour that fills the whole canvas: `html`'s background-color, or,
/// when the root has none, `body`'s. None = no author background (white).
pub fn canvas_background(layout: &LayoutTree) -> Option<(u8, u8, u8)> {
    let find = |tag: &str| -> Option<NodeId> {
        // html and body sit within the top three levels of the box tree.
        let mut level = vec![layout.root_node];
        for _ in 0..4 {
            let mut next = Vec::new();
            for id in level {
                let is_tag = layout
                    .node_map
                    .get(&id)
                    .and_then(|n| n.as_element().map(|e| e.name.local.as_ref() == tag))
                    .unwrap_or(false);
                if is_tag {
                    return Some(id);
                }
                next.extend(layout.taffy.children(id).unwrap_or_default());
            }
            level = next;
        }
        None
    };
    let bg = |id: Option<NodeId>| {
        let p = id.and_then(|i| layout.paint_map.get(&i))?;
        let c = layout_core::paint::bg_ink(p.background?, p.currentcolor, focusring::current_color(layout, id?));
        let a = p.bg_alpha.unwrap_or(1.0);
        if a <= 0.0 {
            return None;
        }
        // Over the white the UA canvas starts as.
        let mix = |v: u8| (v as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        Some((mix(c.0), mix(c.1), mix(c.2)))
    };
    bg(find("html")).or_else(|| bg(find("body"))).or_else(|| ua_canvas(layout, find("html")))
}

/// Paint a `<video>`/`<audio>` box (AETHERVIDEO, LEDGER SR39): the picture (poster or the
/// frame on glass) placed by `object-fit`/`object-position` inside the content box and clipped
/// to it, bilinear-sampled at pixel centres (exact at 1:1); Stria's error text when the stream
/// failed; and, with `controls`, a play/pause + progress + time strip along the bottom.
#[allow(clippy::too_many_arguments)]
fn paint_media(
    media: &crate::media::Paint,
    spec: &crate::layout::PaintStyle,
    content: (f32, f32, f32, f32),
    font: &Option<&'static Font>,
    surface: &mut [u8],
    width: u32,
    height: u32,
    damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    let (cx, cy, cw, ch) = content;
    if cw <= 0.0 || ch <= 0.0 {
        return;
    }
    // The content box, in clamped screen pixels, intersected with the clip.
    let span = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let x0 = x0.max(cx).max(clip.0).max(0.0);
        let y0 = y0.max(cy).max(clip.1).max(0.0);
        let x1 = x1.min(cx + cw).min(clip.2).min(width as f32);
        let y1 = y1.min(cy + ch).min(clip.3).min(height as f32);
        (x0.round() as u32, y0.round() as u32, (x1.round().max(0.0)) as u32, (y1.round().max(0.0)) as u32)
    };

    if let Some(err) = &media.error {
        let (x0, y0, x1, y1) = span(cx, cy, cx + cw, cy + ch);
        for y in y0..y1 {
            for x in x0..x1 {
                if in_damage(x, y, damage_rects) {
                    put_px(surface, width, x, y, (32, 32, 32));
                }
            }
        }
        if let Some(font) = font {
            let fs = 13.0;
            draw_text(
                err, cx + 8.0, centered_line_origin_y(font, fs, cy + ch.min(40.0) / 2.0), (cw - 16.0).max(1.0),
                &Advancer::new(ui_sel(), fs, 0.0), 1.2, (255, 255, 255), false, surface, width, height, damage_rects,
                (cx.max(clip.0), cy.max(clip.1), (cx + cw).min(clip.2), (cy + ch).min(clip.3)),
            );
        }
    } else if let Some(pic) = &media.picture {
        let (sw, sh) = (pic.width() as f32, pic.height() as f32);
        let fit = spec.object_fit.unwrap_or(1);
        let pos = spec.object_position.as_deref().map(crate::media::parse_object_position).unwrap_or((0.5, 0.5));
        let (rx, ry, rw, rh) = crate::media::object_fit_rect(fit, pos, cw, ch, sw, sh);
        let (dx, dy) = (cx + rx, cy + ry);
        let (x0, y0, x1, y1) = span(dx, dy, dx + rw, dy + rh);
        let (sx_scale, sy_scale) = (sw / rw, sh / rh);
        let (iw, ih) = (pic.width() as i32, pic.height() as i32);
        let raw = pic.as_raw();
        let at = |u: i32, v: i32| {
            let o = ((v.clamp(0, ih - 1) * iw + u.clamp(0, iw - 1)) * 4) as usize;
            [raw[o] as f32, raw[o + 1] as f32, raw[o + 2] as f32, raw[o + 3] as f32]
        };
        for y in y0..y1 {
            let fv = (y as f32 + 0.5 - dy) * sy_scale - 0.5;
            let v0 = fv.floor();
            let ty = fv - v0;
            for x in x0..x1 {
                if !in_damage(x, y, damage_rects) {
                    continue;
                }
                let fu = (x as f32 + 0.5 - dx) * sx_scale - 0.5;
                let u0 = fu.floor();
                let tx = fu - u0;
                let (u0, v0i) = (u0 as i32, v0 as i32);
                let (p00, p10, p01, p11) = (at(u0, v0i), at(u0 + 1, v0i), at(u0, v0i + 1), at(u0 + 1, v0i + 1));
                let mut c = [0u8; 4];
                for k in 0..4 {
                    let top = p00[k] + (p10[k] - p00[k]) * tx;
                    let bot = p01[k] + (p11[k] - p01[k]) * tx;
                    c[k] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
                }
                if c[3] == 255 {
                    put_px(surface, width, x, y, (c[0], c[1], c[2]));
                } else if c[3] > 0 {
                    blend_px(surface, width, x, y, (c[0], c[1], c[2]), c[3]);
                }
            }
        }
    }

    media_overlay::paint(media, content, font, surface, width, height, damage_rects, clip); // AETHERMEDIA2 (SR134)
    if media.controls && media.kind == crate::media::Kind::Audio {
        paint_audio_controls(media, content, font, surface, width, height, damage_rects, clip);
    } else if media.controls {
        // The strip: 32px, translucent black.
        let sh = if media.kind == crate::media::Kind::Audio { ch } else { ch.min(32.0) };
        let top = cy + ch - sh;
        let (x0, y0, x1, y1) = span(cx, top, cx + cw, cy + ch);
        for y in y0..y1 {
            for x in x0..x1 {
                if in_damage(x, y, damage_rects) {
                    blend_px(surface, width, x, y, (0, 0, 0), 160);
                }
            }
        }
        let mid = top + sh / 2.0;
        let white = (255, 255, 255);
        let fill = |surface: &mut [u8], fx0: f32, fy0: f32, fx1: f32, fy1: f32, test: &dyn Fn(f32, f32) -> bool, color: (u8, u8, u8)| {
            let (x0, y0, x1, y1) = span(fx0, fy0, fx1, fy1);
            for y in y0..y1 {
                for x in x0..x1 {
                    if in_damage(x, y, damage_rects) && test(x as f32 + 0.5, y as f32 + 0.5) {
                        put_px(surface, width, x, y, color);
                    }
                }
            }
        };
        let bx = cx + 10.0;
        if media.playing {
            // Pause: two bars.
            fill(surface, bx, mid - 7.0, bx + 4.0, mid + 7.0, &|_, _| true, white);
            fill(surface, bx + 8.0, mid - 7.0, bx + 12.0, mid + 7.0, &|_, _| true, white);
        } else {
            // Play: a right-pointing triangle.
            fill(surface, bx, mid - 7.0, bx + 12.0, mid + 7.0, &|x, y| (y - mid).abs() <= 7.0 * (1.0 - (x - bx) / 12.0), white);
        }
        // Time text and progress track.
        let label = format!(
            "{} / {}",
            crate::media::clock_text(media.pts_ns),
            crate::media::clock_text(media.duration_ns as i64)
        );
        let mut track_x0 = bx + 22.0;
        if let Some(font) = font {
            let fs = 12.0;
            let tw = measure_text_width(&label, &Advancer::new(ui_sel(), fs, 0.0));
            if cw > tw + 80.0 {
                draw_text(
                    &label, track_x0, centered_line_origin_y(font, fs, mid), tw + 2.0, &Advancer::new(ui_sel(), fs, 0.0), 1.2,
                    white, false, surface, width, height, damage_rects, clip,
                );
                track_x0 += tw + 10.0;
            }
        }
        let track_x1 = cx + cw - 10.0;
        if track_x1 > track_x0 + 4.0 {
            fill(surface, track_x0, mid - 2.0, track_x1, mid + 2.0, &|_, _| true, (110, 110, 110));
            if media.duration_ns > 0 {
                let f = (media.pts_ns.max(0) as f32 / media.duration_ns as f32).clamp(0.0, 1.0);
                fill(surface, track_x0, mid - 2.0, track_x0 + (track_x1 - track_x0) * f, mid + 2.0, &|_, _| true, white);
            }
        }
    }
}

/// `<audio controls>` as Chromium draws its default audio control (AUDIOTRACK, LEDGER SR45),
/// geometry measured from Chromium's own rendering of a 300×54 control: a pill of
/// rgb(241,243,244) with fully rounded ends; a play triangle (pause bars while playing) — the
/// Material icons at 20 px, at x+16; the `m:ss / m:ss` time at x+47, 13 px; the timeline
/// x+129 … right−91, 4 px tall with round caps, played part rgb(11,11,11), the rest
/// rgb(88,89,89); the speaker (Material `volume_up`, 24 px) at right−69; the overflow dots
/// (`more_vert`, 20 px) at right−37.5. Shapes are coverage-antialiased (4×4 samples per
/// pixel). Stria's meter frames move the time while it plays.
#[allow(clippy::too_many_arguments)]
fn paint_audio_controls(
    media: &crate::media::Paint,
    content: (f32, f32, f32, f32),
    font: &Option<&'static Font>,
    surface: &mut [u8],
    width: u32,
    height: u32,
    damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    let (cx, cy, cw, ch) = content;
    let lim = (cx.max(clip.0).max(0.0), cy.max(clip.1).max(0.0), (cx + cw).min(clip.2).min(width as f32), (cy + ch).min(clip.3).min(height as f32));
    // Fill `inside` over the rectangle with 4×4-sample coverage.
    let cover = |surface: &mut [u8], r: (f32, f32, f32, f32), inside: &dyn Fn(f32, f32) -> bool, color: (u8, u8, u8)| {
        let x0 = r.0.max(lim.0).floor().max(0.0) as u32;
        let y0 = r.1.max(lim.1).floor().max(0.0) as u32;
        let x1 = r.2.min(lim.2).ceil().max(0.0) as u32;
        let y1 = r.3.min(lim.3).ceil().max(0.0) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                if !in_damage(x, y, damage_rects) {
                    continue;
                }
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                            n += 1;
                        }
                    }
                }
                match n {
                    0 => {}
                    16 => put_px(surface, width, x, y, color),
                    _ => blend_px(surface, width, x, y, color, (n * 255 / 16) as u8),
                }
            }
        }
    };
    let mid = cy + ch / 2.0;
    let right = cx + cw;
    // the pill
    let rad = (ch / 2.0).min(cw / 2.0);
    let pill = |x: f32, y: f32| {
        let qx = if x < cx + rad { cx + rad - x } else if x > right - rad { x - (right - rad) } else { 0.0 };
        let qy = ((y - mid).abs() - (ch / 2.0 - rad)).max(0.0);
        qx * qx + qy * qy <= rad * rad && y >= cy && y <= cy + ch
    };
    cover(surface, (cx, cy, right, cy + ch), &pill, (241, 243, 244));
    let black = (0, 0, 0);
    // play / pause: Material play_arrow / pause at 20 px (scale 5/6), origin (x+16⅓, mid−10)
    let (ox, oy, k) = (cx + 16.0 + 1.0 / 3.0, mid - 10.0, 20.0 / 24.0);
    if media.playing {
        let bars = move |x: f32, y: f32| {
            let (u, v) = ((x - ox) / k, (y - oy) / k);
            (5.0..=19.0).contains(&v) && ((6.0..=10.0).contains(&u) || (14.0..=18.0).contains(&u))
        };
        cover(surface, (ox, oy, ox + 20.0, oy + 20.0), &bars, black);
    } else {
        let tri = move |x: f32, y: f32| {
            let (u, v) = ((x - ox) / k, (y - oy) / k);
            u >= 8.0 && u <= 19.0 && (v - 12.0).abs() <= 7.0 * (19.0 - u) / 11.0
        };
        cover(surface, (ox, oy, ox + 20.0, oy + 20.0), &tri, black);
    }
    // the time
    let label = format!("{} / {}", crate::media::clock_text(media.pts_ns), crate::media::clock_text(media.duration_ns as i64));
    if let Some(font) = font {
        let fs = 13.0;
        let tw = measure_text_width(&label, &Advancer::new(ui_sel(), fs, 0.0));
        draw_text(&label, cx + 47.0, centered_line_origin_y(font, fs, mid), tw + 2.0, &Advancer::new(ui_sel(), fs, 0.0), 1.2, (31, 31, 31), false, surface, width, height, damage_rects, lim);
    }
    // the timeline
    let (t0, t1) = (cx + 129.0, right - 91.0);
    if t1 > t0 + 4.0 {
        let cap = move |x: f32, y: f32| {
            let dx = if x < t0 + 2.0 { t0 + 2.0 - x } else if x > t1 - 2.0 { x - (t1 - 2.0) } else { 0.0 };
            dx * dx + (y - mid) * (y - mid) <= 4.0 && x >= t0 && x <= t1
        };
        let f = if media.duration_ns > 0 { (media.pts_ns.max(0) as f32 / media.duration_ns as f32).clamp(0.0, 1.0) } else { 0.0 };
        let split = t0 + (t1 - t0) * f;
        cover(surface, (t0, mid - 2.0, t1, mid + 2.0), &move |x, y| cap(x, y) && x >= split, (88, 89, 89));
        if f > 0.0 {
            cover(surface, (t0, mid - 2.0, split, mid + 2.0), &move |x, y| cap(x, y) && x < split, (11, 11, 11));
        }
    }
    // the speaker: Material volume_up at 24 px, origin (right−69, mid−12)
    let (sx, sy) = (right - 69.0, mid - 12.0);
    if sx > t1 {
        let body = move |x: f32, y: f32| {
            let (u, v) = (x - sx, y - sy);
            let rect = (3.0..=7.0).contains(&u) && (9.0..=15.0).contains(&v);
            let cone = (7.0..=12.0).contains(&u) && (v - 12.0).abs() <= 3.0 + (u - 7.0);
            rect || cone
        };
        cover(surface, (sx, sy, sx + 24.0, sy + 24.0), &body, black);
        let waves = move |x: f32, y: f32| {
            let (u, v) = (x - sx, y - sy);
            let r = ((u - 12.0) * (u - 12.0) + (v - 12.0) * (v - 12.0)).sqrt();
            u >= 14.0 && (r <= 4.5 || (7.0..=9.0).contains(&r))
        };
        cover(surface, (sx, sy, sx + 24.0, sy + 24.0), &waves, black);
    }
    // the overflow menu: Material more_vert at 20 px, dots r 5/3 at (10, 5|10|15)
    let (mx, my) = (right - 37.5, mid - 10.5);
    if mx > t1 {
        let dots = move |x: f32, y: f32| {
            let (u, v) = (x - mx - 10.0, y - my);
            [5.0f32, 10.0, 15.0].iter().any(|c| u * u + (v - c) * (v - c) <= (5.0f32 / 3.0) * (5.0 / 3.0))
        };
        cover(surface, (mx, my, mx + 20.0, my + 20.0), &dots, black);
    }
}

/// AETHERSTYLE3 (SR103): the overlay scrollbar colours (Chromium's light-theme track and thumb).
const SCROLL_TRACK: (u8, u8, u8) = (241, 241, 241);
const SCROLL_THUMB: (u8, u8, u8) = (193, 193, 193);

/// The bounding box (x0, y0, x1, y1 inclusive) of the pixels `surface` changed against `snap`; None = none.
fn changed_bounds(surface: &[u8], snap: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            if surface[i..i + 3] != snap[i..i + 3] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 <= x1 && y0 <= y1).then_some((x0, y0, x1, y1))
}

/// AETHERSTYLE3 (SR103): a `filter` group. The pixels the subtree changed against `snap` are the group (a
/// straight-alpha layer, opaque where drawn), padded by the list's spread, run through svg_core's CSS filter
/// hook (`layout_core::effects::filter_rgba`) and composited source-over onto the snapshot, clipped to `clip`.
///
/// AETHERSTYLE3B (SR115): a `url(#id)` entry runs the page's SVG `<filter>` `resolve` serializes, with `rect`
/// (the element's border box, screen px) as its bounding box (`layout_core::effects::filter_rgba_refs`).
#[allow(clippy::too_many_arguments)]
fn filter_group(
    surface: &mut [u8],
    snap: &[u8],
    width: u32,
    height: u32,
    value: &str,
    cx: &layout_core::effects::FilterCx,
    clip: Clip,
    rect: Clip,
    resolve: &dyn Fn(&str) -> Option<String>,
) {
    let Some((x0, y0, x1, y1)) = changed_bounds(surface, snap, width, height) else { return };
    let m = layout_core::effects::filter_margin_box(value, cx, rect.2 - rect.0, rect.3 - rect.1) as i64;
    let rx0 = (x0 as i64 - m).max(0).max(clip.0.floor() as i64) as u32;
    let ry0 = (y0 as i64 - m).max(0).max(clip.1.floor() as i64) as u32;
    let rx1 = ((x1 as i64 + 1 + m).min(width as i64).min(clip.2.ceil() as i64)).max(rx0 as i64) as u32;
    let ry1 = ((y1 as i64 + 1 + m).min(height as i64).min(clip.3.ceil() as i64)).max(ry0 as i64) as u32;
    let (lw, lh) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize);
    if lw == 0 || lh == 0 {
        return;
    }
    let mut layer = vec![0u8; lw * lh * 4];
    for y in 0..lh {
        for x in 0..lw {
            let i = (((ry0 as usize + y) * width as usize) + rx0 as usize + x) * 4;
            if surface[i..i + 3] != snap[i..i + 3] {
                let o = (y * lw + x) * 4;
                layer[o..o + 4].copy_from_slice(&[surface[i + 2], surface[i + 1], surface[i], 255]);
            }
        }
    }
    let bbox = (rect.0 - rx0 as f32, rect.1 - ry0 as f32, rect.2 - rect.0, rect.3 - rect.1);
    if !layout_core::effects::filter_rgba_refs(&mut layer, lw, lh, value, cx, bbox, resolve) {
        return;
    }
    // the whole surface returns to the backdrop, then the filtered layer composites over it
    for y in y0..=y1 {
        let a = ((y * width + x0) * 4) as usize;
        let b = ((y * width + x1) * 4 + 4) as usize;
        surface[a..b].copy_from_slice(&snap[a..b]);
    }
    for y in 0..lh {
        for x in 0..lw {
            let i = (((ry0 as usize + y) * width as usize) + rx0 as usize + x) * 4;
            let o = (y * lw + x) * 4;
            let src = [layer[o], layer[o + 1], layer[o + 2], layer[o + 3]];
            let (r, g, b) = layout_core::effects::over((snap[i + 2], snap[i + 1], snap[i]), src);
            surface[i] = b;
            surface[i + 1] = g;
            surface[i + 2] = r;
            surface[i + 3] = 255;
        }
    }
}

/// AETHERSTYLE3 (SR103): `backdrop-filter` (Filter Effects 2 §3) — the backdrop under the box's border box
/// (`rect`, screen px) is filtered before the box paints: the region padded by the list's spread is read
/// opaque, filtered, and written back inside the border box (and `clip`) only.
#[allow(clippy::too_many_arguments)]
fn backdrop_group(
    surface: &mut [u8],
    width: u32,
    height: u32,
    rect: Clip,
    value: &str,
    cx: &layout_core::effects::FilterCx,
    clip: Clip,
    resolve: &dyn Fn(&str) -> Option<String>,
) {
    let m = layout_core::effects::filter_margin_box(value, cx, rect.2 - rect.0, rect.3 - rect.1);
    let rx0 = (rect.0 - m).floor().max(0.0) as u32;
    let ry0 = (rect.1 - m).floor().max(0.0) as u32;
    let rx1 = ((rect.2 + m).ceil().max(0.0) as u32).min(width);
    let ry1 = ((rect.3 + m).ceil().max(0.0) as u32).min(height);
    if rx1 <= rx0 || ry1 <= ry0 {
        return;
    }
    let (lw, lh) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize);
    let mut layer = vec![0u8; lw * lh * 4];
    for y in 0..lh {
        for x in 0..lw {
            let i = (((ry0 as usize + y) * width as usize) + rx0 as usize + x) * 4;
            let o = (y * lw + x) * 4;
            layer[o..o + 4].copy_from_slice(&[surface[i + 2], surface[i + 1], surface[i], 255]);
        }
    }
    let bbox = (rect.0 - rx0 as f32, rect.1 - ry0 as f32, rect.2 - rect.0, rect.3 - rect.1);
    if !layout_core::effects::filter_rgba_refs(&mut layer, lw, lh, value, cx, bbox, resolve) {
        return;
    }
    let bx0 = rect.0.max(clip.0).max(0.0).floor() as u32;
    let by0 = rect.1.max(clip.1).max(0.0).floor() as u32;
    let bx1 = (rect.2.min(clip.2).max(0.0).ceil() as u32).min(width);
    let by1 = (rect.3.min(clip.3).max(0.0).ceil() as u32).min(height);
    for y in by0.max(ry0)..by1.min(ry1) {
        for x in bx0.max(rx0)..bx1.min(rx1) {
            let i = ((y * width + x) * 4) as usize;
            let o = (((y - ry0) as usize) * lw + (x - rx0) as usize) * 4;
            let src = [layer[o], layer[o + 1], layer[o + 2], layer[o + 3]];
            let (r, g, b) = layout_core::effects::over((surface[i + 2], surface[i + 1], surface[i]), src);
            surface[i] = b;
            surface[i + 1] = g;
            surface[i + 2] = r;
        }
    }
}

/// Where a box's border box sits in page coordinates: its laid-out place (`abs` + its location), except
/// `position: fixed` — the containing block is the viewport (CSS 2.2 §10.1): insets resolve against it
/// and the box ignores scrolling — and `position: sticky` (css-position-3 §3.4, AETHERSTYLE2 SR95): the
/// box keeps its normal-flow place until scrolling would carry it past an inset edge of the scrollport
/// (the viewport; Aether has no inner scrollers), then holds at that edge, never leaving its containing
/// block (the parent's content box).
#[allow(clippy::too_many_arguments)]
pub(crate) fn placed_origin(
    layout: &LayoutTree,
    node_id: NodeId,
    abs_x: f32,
    abs_y: f32,
    layout_box: &taffy::Layout,
    width: u32,
    height: u32,
    sx: i32,
    sy: i32,
) -> (f32, f32) {
    let mut current_x = abs_x + layout_box.location.x;
    let mut current_y = abs_y + layout_box.location.y;
    let paint = layout.paint_map.get(&node_id);
    let (w, h) = (layout_box.size.width, layout_box.size.height);
    match paint.and_then(|p| p.position_kind) {
        Some(3) => {
            // AETHERFIT (SR189): layout_core laid the box out against the viewport (its margins, `fit-content`
            // and auto-margin centring included) and recorded its viewport origin per axis with an inset.
            if let Some(&(fx, fy)) = layout.fixed_at.get(&node_id) {
                if let Some(x) = fx {
                    current_x = sx as f32 + x;
                }
                if let Some(y) = fy {
                    current_y = sy as f32 + y;
                }
            }
        }
        Some(4) => {
            let Some(ins) = paint.and_then(|p| p.inset_px) else { return (current_x, current_y) };
            let (nx, ny, (pl, pt, pr, pb, cb_l, cb_t, cb_r, cb_b)) = (current_x, current_y, sticky_scrollport(layout, node_id, abs_x, abs_y, width, height, sx, sy));
            if let Some(t) = ins[0] {
                let target = pt + t;
                if ny < target {
                    current_y = target.min(cb_b - h).max(ny);
                }
            } else if let Some(b) = ins[2] {
                let target = pb - b - h;
                if ny > target {
                    current_y = target.max(cb_t).min(ny);
                }
            }
            if let Some(l) = ins[3] {
                let target = pl + l;
                if nx < target {
                    current_x = target.min(cb_r - w).max(nx);
                }
            } else if let Some(r) = ins[1] {
                let target = pr - r - w;
                if nx > target {
                    current_x = target.max(cb_l).min(nx);
                }
            }
        }
        _ => {}
    }
    (current_x, current_y)
}

/// AETHERRENDER3 (SR126): the `text-combine-upright` cell (`InlineLayout::combined`, layout_core inline.rs
/// `upright_cells`) of the text fragment at staging x `x` on the line of `baseline`, when its glyphs must shrink to
/// fit it (scale below 1).
fn combined_cell(il: &layout_core::inline::InlineLayout, x: f32, baseline: f32) -> Option<layout_core::writing::CombinedCell> {
    let (_, top, _) = layout_core::hit::line_of(il, baseline)?;
    il.combined.iter().copied().find(|c| (c.cell.x - x).abs() < 0.01 && (c.cell.top - top).abs() < 0.01 && c.scale < 1.0)
}

/// AETHERRENDER3 (SR126): compresses a combined run drawn at its natural width into its cell (css-writing-modes-4
/// §9.1: the glyphs are compressed to fit 1em). `pre` is the staging buffer before the run drew; on the rows
/// `y0` .. `y1` (the line box), the run's natural span `[cell.x, cell.x + cell.w / scale)` (plus 2px of glyph
/// overhang each side) goes back to `pre`, then each column of the cell takes the box-filtered average of the drawn
/// columns it covers under the horizontal scale about the cell's start — a column only where the run changed one
/// of them, so the backdrop outside the glyphs is left as it was.
fn compress_combined(surface: &mut [u8], pre: &[u8], width: u32, height: u32, c: layout_core::writing::CombinedCell, y0: f32, y1: f32) {
    if c.scale <= 0.0 || c.scale >= 1.0 {
        return;
    }
    let x0 = c.cell.x;
    let natural = c.cell.w / c.scale;
    let (sx0, sx1) = ((x0.floor() as i64 - 2).max(0), ((x0 + natural).ceil() as i64 + 2).min(width as i64));
    let (dx0, dx1) = (x0.floor() as i64, ((x0 + c.cell.w).ceil() as i64).min(width as i64));
    if sx1 <= sx0 || dx1 <= dx0 {
        return;
    }
    let (ys, ye) = (y0.max(0.0) as u32, (y1.max(0.0) as u32).min(height));
    for y in ys..ye {
        let at = |x: i64| ((y as i64 * width as i64 + x) * 4) as usize;
        let drawn: Vec<[u8; 4]> = (sx0..sx1).map(|x| {
            let i = at(x);
            [surface[i], surface[i + 1], surface[i + 2], surface[i + 3]]
        }).collect();
        for x in sx0..sx1 {
            let i = at(x);
            surface[i..i + 4].copy_from_slice(&pre[i..i + 4]);
        }
        for dx in dx0..dx1 {
            let a = x0 + (dx as f32 - x0) / c.scale;
            let b = x0 + (dx as f32 + 1.0 - x0) / c.scale;
            let (mut acc, mut wsum, mut ink) = ([0.0f32; 3], 0.0f32, false);
            for s in (a.floor() as i64).max(sx0)..(b.ceil() as i64).min(sx1) {
                let wgt = (b.min(s as f32 + 1.0) - a.max(s as f32)).max(0.0);
                let d = drawn[(s - sx0) as usize];
                let i = at(s);
                ink |= d[..3] != pre[i..i + 3];
                for k in 0..3 {
                    acc[k] += d[k] as f32 * wgt;
                }
                wsum += wgt;
            }
            if ink && wsum > 0.0 && dx >= 0 {
                let i = at(dx);
                for k in 0..3 {
                    surface[i + k] = (acc[k] / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// AETHERRENDER3 (SR126): the caret of a vertical editing host — when the selection is collapsed in a Text node of
/// `il` that sits inside an element whose `contenteditable` is not "false", the text fragment holding the caret and
/// the caret's byte offset in it (the DOM offset mapped through `layout_core::hit::align`, as the selection painter
/// maps a range).
fn editable_caret(layout: &LayoutTree, il: &layout_core::inline::InlineLayout) -> Option<(usize, usize)> {
    use crate::layout::inline::Frag;
    let sel = crate::selection::get().filter(|s| s.is_collapsed())?;
    let p = sel.focus;
    let mut tid = None;
    let mut idxs = Vec::new();
    for (i, f) in il.frags.iter().enumerate() {
        if let Frag::Text { node, .. } = f {
            if layout.node_map.get(node).is_some_and(|n| n.id().0 == p.node) {
                tid = Some(*node);
                idxs.push(i);
            }
        }
    }
    let tid = tid?;
    let dn = layout.node_map.get(&tid)?;
    let editable = dn.ancestors().any(|a| {
        a.as_element().is_some_and(|el| el.attributes.borrow().get("contenteditable").is_some_and(|v| !v.trim().eq_ignore_ascii_case("false")))
    });
    if !editable {
        return None;
    }
    let texts: Vec<&str> = idxs
        .iter()
        .map(|&i| match &il.frags[i] {
            Frag::Text { text, .. } => text.as_str(),
            _ => "",
        })
        .collect();
    let maps = layout_core::hit::align(&dn.text_contents(), &texts, layout_core::hit::collapses_at(layout, tid));
    for (k, &fi) in idxs.iter().enumerate() {
        let m = maps.get(k)?;
        let (Some(&first), Some(&last)) = (m.first(), m.last()) else { continue };
        if p.offset < first || p.offset > last {
            continue;
        }
        let c = m.iter().position(|&o| o >= p.offset).unwrap_or(m.len() - 1);
        let b = texts[k].char_indices().nth(c).map(|(b, _)| b).unwrap_or(texts[k].len());
        return Some((fi, b));
    }
    None
}

/// AETHERRENDER3 (SR126): one column fragment's decoration pass (css-break-3 §5.4 `box-decoration-break`) for a box
/// whose border box sits at screen (`box_sx`, `box_sy`), `bh` tall, painting under `clip`: (origin x, origin y,
/// height, clip). `slice` paints the whole box moved by the fragment's shift and clipped to the piece's band
/// (`f.top` .. `f.top + f.height` of the box), so its block-start border, padding and shadow show on the first piece
/// only and the block-end ones on the last, the background positioned against the whole box; the band is open
/// above the first piece and below the last (an outer shadow past the box's own block edges still shows) and open
/// sideways (the box's inline edges are on every piece). `clone` paints a box of its own, `f.height` tall at the
/// piece's place, with every edge, its own shadow, its background positioned against the piece.
fn frag_pass(f: &layout_core::multicol::BoxFragment, box_sx: f32, box_sy: f32, bh: f32, clip: Clip) -> (f32, f32, f32, Clip) {
    let (px, py) = (box_sx + f.shift.0, box_sy + f.shift.1);
    if f.cloned {
        return (px, py + f.top, f.height, clip);
    }
    let top = if f.edges.0 { clip.1 } else { clip.1.max(py + f.top) };
    let bottom = if f.edges.1 { clip.3 } else { clip.3.min(py + f.top + f.height) };
    (px, py, bh, (clip.0, top, clip.2, bottom))
}

pub fn render_frame(
    layout: &LayoutTree,
    surface: &mut [u8],
    width: u32,
    height: u32,
    scroll_x: f64,
    scroll_y: f64,
    damage_rects: &[(u32, u32, u32, u32)],
) {
    frame_walk(layout, surface, width, height, scroll_x, scroll_y, damage_rects, false);
}

/// The frame's walks. `index_only` (AETHERPAINTPERF2, SR132): the index walk alone — no pixel written — for
/// [`relayout_damage`].
#[allow(clippy::too_many_arguments)]
fn frame_walk(
    layout: &LayoutTree,
    surface: &mut [u8],
    width: u32,
    height: u32,
    scroll_x: f64,
    scroll_y: f64,
    damage_rects: &[(u32, u32, u32, u32)],
    index_only: bool,
) {
    if damage_rects.is_empty() {
        return;
    }
    if !index_only {
        dump_layout(layout);
    }
    index_install(); TEXT_BOXES.with(|t| t.borrow_mut().clear()); // AETHERPAINTINDEXPERENGINE (SR1231): this engine's index

    // Clear damaged regions to the CANVAS background: the root element's
    // background, else body's (CSS Backgrounds §2.11.2 — the root/body
    // background propagates to the whole canvas, not just their boxes).
    let canvas = canvas_background(layout).unwrap_or((255, 255, 255));
    for &(dx, dy, dw, dh) in damage_rects.iter().filter(|_| !index_only) {
        let ex = (dx + dw).min(width);
        let ey = (dy + dh).min(height);
        for y in dy..ey {
            for x in dx..ex {
                put_px(surface, width, x, y, canvas);
            }
        }
    }

    let font = crate::fonts::face(&FontSel::new(crate::fonts::SANS, 400, false));
    let font_bold = crate::fonts::face(&FontSel::new(crate::fonts::SANS, 700, false));

    let sy = scroll_y as i32;
    let sx = scroll_x as i32;

    /// AETHERPAINTPERF (SR130): one box of the walk — on the index walk, its subtree ink is the union of what
    /// its body adds and what its nested calls record; on the indexed paint walk it is skipped when that ink meets
    /// no damage rect (its text boxes were recorded by the index walk).
    #[allow(clippy::too_many_arguments)]
    fn draw_node(
        node_id: NodeId,
        abs_x: f32,
        abs_y: f32,
        inherited: Inherited,
        layout: &LayoutTree,
        font: &Option<&'static Font>,
        font_bold: &Option<&'static Font>,
        surface: &mut [u8],
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        damage_rects: &[(u32, u32, u32, u32)],
        clip: Clip,
    ) {
        match walk_mode() {
            1 => {
                // AETHERPAINTPERF2 (SR132): the call's place in the walk and the call enclosing it.
                let (seq, enclosing) = INDEX.with(|x| {
                    let mut x = x.borrow_mut();
                    x.stack.push(INK_NONE);
                    x.seq += 1;
                    let enclosing = x.open.last().map(|o| o.0);
                    x.open.push((node_id, false));
                    (x.seq, enclosing)
                });
                draw_node_body(
                    node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                    damage_rects, clip,
                );
                INDEX.with(|x| {
                    let mut x = x.borrow_mut();
                    let r = x.stack.pop().unwrap_or(INK_NONE);
                    let own_unbounded = x.open.pop().is_some_and(|o| o.1);
                    x.ink.insert(node_id, r);
                    if let Some(top) = x.stack.last_mut() {
                        *top = ink_union(*top, r);
                    }
                    // AETHERPAINTPERF2 (SR132): an on-screen box goes into the frame's snapshot.
                    if ink_meets(r, &[(0, 0, width, height)]) {
                        let lb = layout.taffy.layout(node_id).ok().copied();
                        x.snap.boxes.insert(node_id, BoxSnap { seq, enclosing, ink: r, own_unbounded, abs: (abs_x, abs_y), layout: lb });
                    }
                });
            }
            2 => {
                let hit = INDEX.with(|x| x.borrow().ink.get(&node_id).is_none_or(|r| ink_meets(*r, damage_rects)));
                if !hit {
                    INDEX.with(|x| x.borrow_mut().skipped += 1);
                    return;
                }
                INDEX.with(|x| x.borrow_mut().painted += 1);
                draw_node_body(
                    node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                    damage_rects, clip,
                );
            }
            _ => {
                INDEX.with(|x| x.borrow_mut().painted += 1);
                draw_node_body(
                    node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                    damage_rects, clip,
                );
            }
        }
    }

    /// css-color-4 / css-masking: `opacity` < 1 paints the subtree as a
    /// GROUP and composites it once. Painting the group straight onto the
    /// backdrop and then mixing with a snapshot of the backdrop by the
    /// opacity is exact: per pixel, `b(1-a) + a(g·ga + b(1-ga))` =
    /// `b(1 - a·ga) + a·ga·g`, which is source-over of the group at a·ga.
    /// AETHERSTYLE2 (SR95): a transformed or clip-pathed box paints as a GROUP, the opacity group's
    /// shape: the subtree (its opacity included) is drawn onto the surface, the changed pixels are the
    /// group, the surface goes back to its snapshot, then the clip-path shape (box-local, so it moves
    /// with the box) drops the group pixels outside it and the transform maps the rest to their place —
    /// every destination pixel of the transformed bounds samples the group through the inverse matrix
    /// (nearest). The group is drawn where the untransformed box sits, so what the surface edge or an
    /// ancestor clip cut off there is not in the group.
    #[allow(clippy::too_many_arguments)]
    fn draw_node_body(
        node_id: NodeId,
        abs_x: f32,
        abs_y: f32,
        inherited: Inherited,
        layout: &LayoutTree,
        font: &Option<&'static Font>,
        font_bold: &Option<&'static Font>,
        surface: &mut [u8],
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        damage_rects: &[(u32, u32, u32, u32)],
        clip: Clip,
    ) {
        let paint = layout.paint_map.get(&node_id);
        let lb = layout.taffy.layout(node_id).ok().copied();
        let shape = paint.and_then(|p| p.clip_path.clone()).flatten();
        let tf = match (paint, lb) {
            (Some(p), Some(lb)) => p.transform_matrix(lb.size.width, lb.size.height),
            _ => None,
        };
        // AETHERSTYLE3 (SR103): filter / backdrop-filter, resolved against the element's font and colour.
        let hidden = paint.and_then(|p| p.hidden).unwrap_or(false);
        let filter = paint.and_then(|p| p.filter.clone()).flatten().filter(|_| !hidden);
        let backdrop = paint.and_then(|p| p.backdrop_filter.clone()).flatten().filter(|_| !hidden);
        let fcx = layout_core::effects::FilterCx {
            scale: 1.0,
            font_size: paint.and_then(|p| p.used_font_size).unwrap_or(inherited.font_size),
            viewport: (width as f32, height as f32),
            color: paint.and_then(|p| p.color).unwrap_or(inherited.color),
        };
        // AETHERSTYLE3B (SR115): `url(#id)` entries resolve against this element's document.
        let resolve = |id: &str| -> Option<String> {
            let n = layout.node_map.get(&node_id)?;
            layout_core::effects::resolve_filter(n, id)
        };
        if let (Some(bf), Some(lb)) = (&backdrop, lb) {
            if walk_mode() == 1 {
                ink_add(INK_ALL); // AETHERPAINTPERF: a backdrop filter reads and writes around the box
            } else {
            let (ox, oy) = placed_origin(layout, node_id, abs_x, abs_y, &lb, width, height, sx, sy);
            let (bx, by) = (ox - sx as f32, oy - sy as f32);
            backdrop_group(surface, width, height, (bx, by, bx + lb.size.width, by + lb.size.height), bf, &fcx, clip, &resolve);
            }
        }
        let (Some(lb), true) = (lb, tf.is_some() || shape.is_some() || filter.is_some()) else {
            draw_node_op(
                node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                damage_rects, clip,
            );
            return;
        };
        if walk_mode() == 1 {
            // AETHERPAINTPERF: a transformed, filtered or clip-pathed group lands where its matrix sends it.
            let fx = filter_ink_open(tf.is_none() && shape.is_none(), filter.as_deref(), &fcx); // AETHERPAINTINDEXFILTEREXTENT (SR1158)
            draw_node_op(
                node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                damage_rects, clip,
            );
            filter_ink_close(fx, filter.as_deref(), &fcx); return;
        }
        let (w, h) = (lb.size.width, lb.size.height);
        let (ox, oy) = placed_origin(layout, node_id, abs_x, abs_y, &lb, width, height, sx, sy);
        let (bx, by) = (ox - sx as f32, oy - sy as f32);
        let snap = surface.to_vec();
        draw_node_op(
            node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
            damage_rects, clip,
        );
        // Filter Effects 1 §5: the filter applies first, then clipping, then the transform.
        if let Some(f) = &filter {
            filter_group(surface, &snap, width, height, f, &fcx, clip, (bx, by, bx + w, by + h), &resolve);
        }
        let Some((x0, y0, x1, y1)) = changed_bounds(surface, &snap, width, height) else {
            return; // the group drew nothing
        };
        if let Some(shape) = &shape {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if !shape.contains(x as f32 + 0.5 - bx, y as f32 + 0.5 - by, w, h) {
                        let i = ((y * width + x) * 4) as usize;
                        surface[i..i + 4].copy_from_slice(&snap[i..i + 4]);
                    }
                }
            }
        }
        let Some(m) = tf else { return };
        use layout_core::paint::{mat_apply, mat_invert, mat_mul};
        let group = surface.to_vec();
        surface.copy_from_slice(&snap);
        // the box-local matrix in screen space: T(b) · m · T(-b)
        let screen = mat_mul(mat_mul([1.0, 0.0, 0.0, 1.0, bx, by], m), [1.0, 0.0, 0.0, 1.0, -bx, -by]);
        let Some(inv) = mat_invert(screen) else { return }; // singular (scale(0)): nothing paints
        let (fx0, fy0, fx1, fy1) = (x0 as f32, y0 as f32, (x1 + 1) as f32, (y1 + 1) as f32);
        let mut dmin = (f32::MAX, f32::MAX);
        let mut dmax = (f32::MIN, f32::MIN);
        for (cx, cy) in [(fx0, fy0), (fx1, fy0), (fx0, fy1), (fx1, fy1)] {
            let (dx, dy) = mat_apply(screen, cx, cy);
            dmin = (dmin.0.min(dx), dmin.1.min(dy));
            dmax = (dmax.0.max(dx), dmax.1.max(dy));
        }
        let ax = dmin.0.max(clip.0).max(0.0).floor() as u32;
        let ay = dmin.1.max(clip.1).max(0.0).floor() as u32;
        let ex = (dmax.0.min(clip.2).max(0.0).ceil() as u32).min(width);
        let ey = (dmax.1.min(clip.3).max(0.0).ceil() as u32).min(height);
        for y in ay..ey {
            for x in ax..ex {
                let (sxp, syp) = mat_apply(inv, x as f32 + 0.5, y as f32 + 0.5);
                if sxp < fx0 || syp < fy0 || sxp >= fx1 || syp >= fy1 {
                    continue;
                }
                let si = ((syp as u32 * width + sxp as u32) * 4) as usize;
                if group[si..si + 3] != snap[si..si + 3] {
                    let di = ((y * width + x) * 4) as usize;
                    surface[di..di + 3].copy_from_slice(&group[si..si + 3]);
                }
            }
        }
    }

    /// `opacity` < 1 as a composited group (see `render_frame`'s note above), else the box as is.
    #[allow(clippy::too_many_arguments)]
    fn draw_node_op(
        node_id: NodeId,
        abs_x: f32,
        abs_y: f32,
        inherited: Inherited,
        layout: &LayoutTree,
        font: &Option<&'static Font>,
        font_bold: &Option<&'static Font>,
        surface: &mut [u8],
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        damage_rects: &[(u32, u32, u32, u32)],
        clip: Clip,
    ) {
        let op = layout.paint_map.get(&node_id).and_then(|p| p.opacity).unwrap_or(1.0);
        if op > 0.0 && op < 1.0 && walk_mode() != 1 {
            let snap = surface.to_vec();
            draw_node_inner(
                node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                damage_rects, clip,
            );
            let a = (op * 256.0).round() as u32;
            for (o, b) in surface.chunks_exact_mut(4).zip(snap.chunks_exact(4)) {
                if o[..3] != b[..3] {
                    for i in 0..3 {
                        o[i] = ((b[i] as u32 * (256 - a) + o[i] as u32 * a) >> 8) as u8;
                    }
                }
            }
        } else {
            draw_node_inner(
                node_id, abs_x, abs_y, inherited, layout, font, font_bold, surface, width, height, sx, sy,
                damage_rects, clip,
            );
        }
    }

    /// One layer of a stacking context (CSS 2.2 Appendix E): a positioned or
    /// stacking-context-forming descendant, hoisted out of normal-flow
    /// painting with what `draw_node` needs to paint it later.
    #[derive(Clone, Copy)]
    struct Layer {
        z: i32,
        order: usize,
        node: NodeId,
        abs_x: f32,
        abs_y: f32,
        inh: Inherited,
        clip: Clip,
    }

    /// Collects the layers of the stacking context rooted at `node` (whose
    /// border box sits at `cur`): every positioned / z-indexed descendant
    /// reached through normal-flow boxes and through positioned z-index:auto
    /// boxes (whose positioned descendants belong to THIS context, §9.9.1),
    /// but not inside a nested stacking context (it paints its own).
    #[allow(clippy::too_many_arguments)]
    fn collect_layers(
        layout: &LayoutTree,
        node: NodeId,
        cur: (f32, f32),
        inh: Inherited,
        clip: Clip,
        sx: i32,
        sy: i32,
        out: &mut Vec<Layer>,
    ) {
        let Ok(lb) = layout.taffy.layout(node) else { return };
        // The children with the parent origin draw_node expects for each.
        let mut kids: Vec<(NodeId, f32, f32, Inherited)> = Vec::new();
        // AETHERSTYLE3 (SR103): a scroll container's content moves by its offset.
        let (shx, shy) = layout_core::scroll::content_shift(layout, node);
        let cur = (cur.0 + shx, cur.1 + shy);
        if let Some(il) = layout.inline.get(&node) {
            let cx = cur.0 + lb.border.left + lb.padding.left;
            let cy = cur.1 + lb.border.top + lb.padding.top;
            for f in &il.frags {
                if let crate::layout::inline::Frag::Atomic { node: a, x, y } = f {
                    let loc = layout.taffy.layout(*a).map(|l| l.location).unwrap_or(taffy::Point { x: 0.0, y: 0.0 });
                    kids.push((*a, cx + x - loc.x, cy + y - loc.y, inline_inherited(layout, node, *a, inh)));
                }
            }
            for c in layout.taffy.children(node).unwrap_or_default() {
                if matches!(layout.paint_map.get(&c).and_then(|p| p.position_kind), Some(2 | 3)) {
                    kids.push((c, cur.0, cur.1, inh));
                }
            }
        } else {
            for c in layout.taffy.children(node).unwrap_or_default() {
                let (mx, my) = layout_core::col_shift(layout, c);
                kids.push((c, cur.0 + mx, cur.1 + my, inh));
            }
        }
        for (c, ax, ay, ci) in kids {
            let p = layout.paint_map.get(&c);
            if p.and_then(|p| p.hidden).unwrap_or(false)
                || layout.taffy.style(c).map(|s| s.display == taffy::style::Display::None).unwrap_or(false)
            {
                continue;
            }
            let Ok(cl) = layout.taffy.layout(c) else { continue };
            let ccur = (ax + cl.location.x, ay + cl.location.y);
            let mut cinh = ci;
            if let Some(n) = layout.node_map.get(&c) {
                if let Some(el) = n.as_element() {
                    let spec = p.cloned().unwrap_or_default();
                    inherit_element(&mut cinh, el.name.local.as_ref(), &spec, n, c);
                }
            }
            let cclip = if p.and_then(|p| p.clip).unwrap_or(false) {
                let (bx0, by0) = (ccur.0 - sx as f32, ccur.1 - sy as f32);
                (clip.0.max(bx0), clip.1.max(by0), clip.2.min(bx0 + cl.size.width), clip.3.min(by0 + cl.size.height))
            } else {
                clip
            };
            if is_layered(layout, c) {
                out.push(Layer { z: z_of(layout, c), order: out.len(), node: c, abs_x: ax, abs_y: ay, inh: ci, clip });
                if is_stacking_context(layout, c) {
                    continue;
                }
            }
            collect_layers(layout, c, ccur, cinh, cclip, sx, sy, out);
        }
    }

    /// The inherited state at `child` (an atomic inline of the IFC rooted at
    /// `root`), applying the inline boxes between them.
    fn inline_inherited(layout: &LayoutTree, root: NodeId, child: NodeId, root_inh: Inherited) -> Inherited {
        let mut path = Vec::new();
        let mut n = layout.taffy.parent(child);
        while let Some(p) = n {
            if p == root {
                break;
            }
            path.push(p);
            n = layout.taffy.parent(p);
        }
        let mut inh = root_inh;
        for p in path.into_iter().rev() {
            if let Some(dn) = layout.node_map.get(&p) {
                if let Some(el) = dn.as_element() {
                    let spec = layout.paint_map.get(&p).cloned().unwrap_or_default();
                    inherit_element(&mut inh, el.name.local.as_ref(), &spec, dn, p);
                }
            }
        }
        inh.shift_y = 0.0;
        inh
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_node_inner(
        node_id: NodeId,
        abs_x: f32,
        abs_y: f32,
        inherited: Inherited,
        layout: &LayoutTree,
        font: &Option<&'static Font>,
        font_bold: &Option<&'static Font>,
        surface: &mut [u8],
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        damage_rects: &[(u32, u32, u32, u32)],
        clip: Clip,
    ) {
        // display:none subtrees exist in the tree with zero-size boxes;
        // they must not paint (their text would smear at the parent origin).
        if layout
            .taffy
            .style(node_id)
            .map(|s| s.display == taffy::style::Display::None)
            .unwrap_or(false)
        {
            return;
        }
        // AETHERTOP (SR146): a top-layer element paints in the top-layer pass, not where its parent would.
        if hoisted_to_top_layer(node_id) {
            return;
        }
        // visibility:hidden / opacity:0 keep their space but paint nothing;
        // approximation: the whole subtree skips (no visibility:visible
        // re-reveal inside a hidden ancestor).
        if layout
            .paint_map
            .get(&node_id)
            .and_then(|p| p.hidden)
            .unwrap_or(false)
        {
            return;
        }
        let Ok(layout_box) = layout.taffy.layout(node_id) else { return };
        let (current_x, current_y) = placed_origin(layout, node_id, abs_x, abs_y, layout_box, width, height, sx, sy);

        let mut inherited = inherited;

        if let Some(dom_node) = layout.node_map.get(&node_id) {
            let mut spec = layout.paint_map.get(&node_id).cloned().unwrap_or_default();

            if let Some(el) = dom_node.as_element() {
                let tag = el.name.local.as_ref();
                inherit_element(&mut inherited, tag, &spec, dom_node, node_id); ua_scheme_spec(&mut spec, dom_node, inherited.scheme);
                // AETHERPAINTPERF (SR130): the index walk records the box's own ink and paints nothing.
                'paint: {
                if walk_mode() == 1 {
                    ink_element(layout, node_id, tag, &spec, layout_box, current_x - sx as f32, current_y - sy as f32, &inherited);
                    break 'paint;
                }

                let bw = layout_box.size.width.max(0.0);
                let bh = layout_box.size.height.max(0.0);
                // Box-local origin in screen space (may be negative when
                // scrolled past; the painted span is clamped, the local
                // coordinate is not — that is what keeps a positioned
                // background aligned while scrolling).
                let box_sx = current_x - sx as f32;
                let box_sy = current_y - sy as f32;
                // AETHERRENDER3 (SR126): a box layout_core split across columns (`LayoutTree::col_frags`, css-break-3 §5.4)
                // paints its shadows, backgrounds and borders once per fragment ([`frag_pass`]); any other box is one pass at
                // its own place. The span each background loop fills is the CLAMPED screen span of the pass's box.
                let deco_passes: Vec<(f32, f32, f32, Clip)> = match layout.col_frags.get(&node_id).filter(|f| !f.is_empty()) {
                    Some(frags) => frags.iter().map(|f| frag_pass(f, box_sx, box_sy, bh, clip)).collect(),
                    None => vec![(box_sx, box_sy, bh, clip)],
                };

                // mask-image is an alpha stencil over this box's background
                // paint: the fill only lands where the mask is opaque. A
                // declared-but-unresolvable mask suppresses the fill —
                // painting the raw box would show a solid blob where the
                // page means an icon glyph.
                let mask = spec.mask_image.as_ref().map(|url| {
                    css_image_res(url).map(|(img, res)| {
                        let g = resolve_bg_geometry(
                            spec.mask_size.as_deref(),
                            spec.mask_position.as_deref(),
                            spec.mask_repeat,
                            bw,
                            bh,
                            img.width() as f32 / res,
                            img.height() as f32 / res,
                        );
                        (img, g)
                    })
                });
                let mask_alpha = |x: u32, y: u32, ox: f32, oy: f32| -> u8 {
                    match &mask {
                        None => 255,
                        Some(None) => 0,
                        Some(Some((img, g))) => {
                            let (lx, ly) = (x as f32 - ox, y as f32 - oy);
                            match g.sample(lx, ly, img.width(), img.height()) {
                                Some((u, v)) => img.get_pixel(u, v)[3],
                                None => 0,
                            }
                        }
                    }
                };
                if matches!(mask, Some(None)) {
                    crate::ledger::record_css("mask-image-unresolved");
                }

                // Rounded corners or a patterned border: the shape painter
                // (render/boxpaint.rs) owns the background and the border.
                let fancy = spec.radius.is_some_and(|r| r.iter().any(|&v| v != 0.0))
                    || spec.border_style.is_some_and(|s| s.iter().any(|&v| v != 0)) || spec.border.is_some_and(|b| sides_differ(&spec, layout_core::paint::border_ink(b, spec.currentcolor, inherited.color), inherited.color_alpha));
                // AETHERRENDER3 (SR126): shadows and backgrounds per column fragment (one pass for an unfragmented box).
                for &(box_sx, box_sy, bh, clip) in &deco_passes {
                    let x_start = (box_sx.max(0.0)) as u32;
                    let y_start = (box_sy.max(0.0)) as u32;
                    let end_x = ((box_sx + bw).max(0.0) as u32).min(width);
                    let end_y = ((box_sy + bh).max(0.0) as u32).min(height);
                    let mut blend_at = |x: u32, y: u32, c: (u8, u8, u8), a: f32| {
                        if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                            return;
                        }
                        if a >= 0.999 {
                            put_px(surface, width, x, y, c);
                        } else if a > 0.0 {
                            blend_px(surface, width, x, y, c, (a * 255.0).round() as u8);
                        }
                    };
                    // Outer box shadows paint under the box, outside it.
                    if let Some(sh) = spec.shadows.as_ref().filter(|s| !s.is_empty()) {
                        let radii = boxpaint::used_radii_xy((spec.radius.unwrap_or([0.0; 4]), spec.radius_v).into(), bw, bh);
                        effects::paint_shadows(sh, box_sx, box_sy, bw, bh, (radii.0, radii.1), width, height, &boxpaint::sdf_xy, &mut blend_at);
                    }
                    // css-color-4: a translucent background composites source-over.
                    let bga = layout_core::css::bg_alpha_ink(&spec, inherited.color_alpha).clamp(0.0, 1.0);
                    let background = spec.background.map(|c| layout_core::paint::bg_ink(c, spec.currentcolor, inherited.color)).filter(|_| bga > 0.0);
                    if fancy && mask.is_none() && background.is_some() {
                        let mut blend_a = |x: u32, y: u32, c: (u8, u8, u8), a: f32| blend_at(x, y, c, a * bga);
                        boxpaint::paint(
                            box_sx, box_sy, bw, bh, (spec.radius.unwrap_or([0.0; 4]), spec.radius_v),
                            [None; 4], background, width, height, &mut blend_a,
                        );
                    } else if let Some(bg) = background {
                        let ba = (bga * 255.0).round() as u32;
                        for y in y_start..end_y {
                            for x in x_start..end_x {
                                if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                    continue;
                                }
                                match mask_alpha(x, y, box_sx, box_sy) as u32 * ba / 255 {
                                    0 => {}
                                    255 => put_px(surface, width, x, y, bg),
                                    a => blend_px(surface, width, x, y, bg, a as u8),
                                }
                            }
                        }
                    }

                    for layer in spec.bg_layers_bottom_up() { if let Some(g) = layer.gradient() {
                        let boxpaint::Radii(radii, radii_v) = boxpaint::used_radii_xy((spec.radius.unwrap_or([0.0; 4]), spec.radius_v).into(), bw, bh);
                        let (gx, gy) = (box_sx, box_sy);
                        let cover = move |fx: f32, fy: f32| (0.5 - boxpaint::sdf_xy(fx, fy, gx, gy, gx + bw, gy + bh, radii, radii_v)).clamp(0.0, 1.0);
                        let mut blend_g = |x: u32, y: u32, c: (u8, u8, u8), a: f32| {
                            if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                return;
                            }
                            if a >= 0.999 {
                                put_px(surface, width, x, y, c);
                            } else if a > 0.0 {
                                blend_px(surface, width, x, y, c, (a * 255.0).round() as u8);
                            }
                        };
                        paint_gradient_layer(g, (layer.size, layer.position, layer.repeat), box_sx, box_sy, bw, bh, width, height, &cover, &mut blend_g);
                    }
                    // background-image paints over the color, under content,
                    // honouring background-size / -position / -repeat (the
                    // sprite-sheet idiom is exactly a positioned no-repeat
                    // layer of an intrinsically-sized sheet).
                    if let Some((img, res)) = layer.url().and_then(css_image_res) {
                        let g = resolve_bg_geometry(
                            layer.size,
                            layer.position,
                            layer.repeat,
                            bw,
                            bh,
                            img.width() as f32 / res,
                            img.height() as f32 / res,
                        );
                        for y in y_start..end_y {
                            for x in x_start..end_x {
                                if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                    continue;
                                }
                                let Some((u, v)) =
                                    g.sample(x as f32 - box_sx, y as f32 - box_sy, img.width(), img.height())
                                else {
                                    continue;
                                };
                                let [r, gr, b, a] = img.get_pixel(u, v);
                                let a = (a as u32 * mask_alpha(x, y, box_sx, box_sy) as u32 / 255) as u8;
                                if a > 0 {
                                    blend_px(surface, width, x, y, (r, gr, b), a);
                                }
                            }
                        }
                    } }

                    // Inset box shadows (§7.1.3): over the background, under the
                    // border and content, inside the padding box.
                    if let Some(sh) = spec.shadows.as_ref().filter(|s| s.iter().any(|s| s.inset)) {
                        let (bl, bt) = (layout_box.border.left, layout_box.border.top);
                        let (br, bb) = (layout_box.border.right, layout_box.border.bottom);
                        let boxpaint::Radii(outer, outer_v) = boxpaint::used_radii_xy((spec.radius.unwrap_or([0.0; 4]), spec.radius_v).into(), bw, bh);
                        let inner = [
                            (outer[0] - bl.max(bt)).max(0.0),
                            (outer[1] - br.max(bt)).max(0.0),
                            (outer[2] - br.max(bb)).max(0.0),
                            (outer[3] - bl.max(bb)).max(0.0),
                        ];
                        let mut blend_i = |x: u32, y: u32, c: (u8, u8, u8), a: f32| {
                            if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                return;
                            }
                            if a >= 0.999 {
                                put_px(surface, width, x, y, c);
                            } else if a > 0.0 {
                                blend_px(surface, width, x, y, c, (a * 255.0).round() as u8);
                            }
                        };
                        effects::paint_inset_shadows(
                            sh, box_sx + bl, box_sy + bt, (bw - bl - br).max(0.0), (bh - bt - bb).max(0.0), boxpaint::inner_xy(outer, outer_v, inner, [bt, br, bb, bl]),
                            width, height, &boxpaint::sdf_xy, &mut blend_i,
                        );
                    }
                }

                // AETHERIMAGEINPUTFETCH (SR461): an image input's bitmap is an img's (layout_core's ONE `is_image_input`): the same
                // source, store and blit; `image_painted` keeps its value text off the bitmap. The SR455 frame / corner sites read it too.
                let image_input = layout_core::is_image_input(dom_node);
                let mut image_painted = false;
                if tag == "img" || image_input {
                    let src = crate::images::img_source(dom_node, crate::images::SELECTION_VIEWPORT); // AETHERMEDIA SR107: <picture>
                    if let Some(img) = src.as_deref().and_then(crate::images::get) {
                        image_painted = true; if !paint_img_object_fit(spec.object_fit, spec.object_position.as_deref(), &img, layout_box, box_sx, box_sy, surface, width, height, damage_rects, clip) {
                        // The painted SPAN clamps to the viewport; the box
                        // ORIGIN must not. Clamping the origin re-anchors a
                        // scrolled-off image to the viewport edge, so it
                        // stops moving with the page — and an incremental
                        // scroll (shift-and-repaint-the-strip) then leaves a
                        // train of copies down the viewport.
                        let bw = layout_box.size.width.max(1.0);
                        let bh = layout_box.size.height.max(1.0);
                        let x_start = box_sx.max(0.0) as u32;
                        let y_start = box_sy.max(0.0) as u32;
                        let end_x = ((box_sx + bw).max(0.0) as u32).min(width);
                        let end_y = ((box_sy + bh).max(0.0) as u32).min(height);
                        for y in y_start..end_y {
                            for x in x_start..end_x {
                                if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                    continue;
                                }
                                // Nearest-neighbor sample into the layout box.
                                let u = ((x as f32 - box_sx) / bw * img.width() as f32).max(0.0) as u32;
                                let v = ((y as f32 - box_sy) / bh * img.height() as f32).max(0.0) as u32;
                                let [r, g, b, a] = img.get_pixel(u.min(img.width() - 1), v.min(img.height() - 1));
                                if a > 0 {
                                    blend_px(surface, width, x, y, (r, g, b), a);
                                }
                            }
                        }
                    } } else if tag == "img" { paint_img_alt(layout, node_id, box_sx, box_sy, layout_box, &inherited, surface, width, height, damage_rects, clip); } // AETHERIMGALT (SR681): a failed img paints its alt text
                }

                if tag == "canvas" {
                    // AETHERCANVAS (SR85): the 2D context's bitmap is the element's replaced content, scaled
                    // into the content box (nearest neighbour, like <img>), straight alpha over the backdrop.
                    if let Some((cw, ch, rgba)) = crate::canvas::element_bitmap(dom_node) {
                        let (pad, bord) = (layout_box.padding, layout_box.border);
                        let cx = box_sx + pad.left + bord.left;
                        let cy = box_sy + pad.top + bord.top;
                        let cbw = (bw - pad.left - bord.left - pad.right - bord.right).max(1.0);
                        let cbh = (bh - pad.top - bord.top - pad.bottom - bord.bottom).max(1.0);
                        let x_start = cx.max(0.0) as u32;
                        let y_start = cy.max(0.0) as u32;
                        let end_x = ((cx + cbw).max(0.0) as u32).min(width);
                        let end_y = ((cy + cbh).max(0.0) as u32).min(height);
                        for y in y_start..end_y {
                            for x in x_start..end_x {
                                if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                    continue;
                                }
                                let u = (((x as f32 + 0.5 - cx) / cbw * cw as f32).max(0.0) as usize).min(cw - 1);
                                let v = (((y as f32 + 0.5 - cy) / cbh * ch as f32).max(0.0) as usize).min(ch - 1);
                                let i = (v * cw + u) * 4;
                                let a = rgba[i + 3];
                                if a > 0 {
                                    blend_px(surface, width, x, y, (rgba[i], rgba[i + 1], rgba[i + 2]), a);
                                }
                            }
                        }
                    }
                }

                if tag == "svg" { paint_svg_inline(dom_node, &inherited, layout_box, box_sx, box_sy, surface, width, height, damage_rects, clip); } // AETHERSVGINLINEPAINT (SR1287): the subtree rasterized through images::decode_svg at the content box

                if tag == "video" || tag == "audio" {
                    if let Some(media) = crate::media::paint_for(dom_node) {
                        let (pad, bord) = (layout_box.padding, layout_box.border);
                        let content = (
                            box_sx + pad.left + bord.left,
                            box_sy + pad.top + bord.top,
                            (bw - pad.left - bord.left - pad.right - bord.right).max(0.0),
                            (bh - pad.top - bord.top - pad.bottom - bord.bottom).max(0.0),
                        );
                        paint_media(&media, &spec, content, font, surface, width, height, damage_rects, clip);
                    }
                }

                // AETHERFRAMES (SR83): an `<iframe>` is a replaced box whose content is its nested
                // document's painted surface (`frames::child_surface`, painted by the engine before this
                // frame), composed 1:1 into the content box from its top-left, clipped to it.
                if tag == "iframe" {
                    if let Some(cs) = crate::frames::child_surface(dom_node) {
                        let (pad, bord) = (layout_box.padding, layout_box.border);
                        let cx = box_sx + pad.left + bord.left;
                        let cy = box_sy + pad.top + bord.top;
                        let cw = (bw - pad.left - bord.left - pad.right - bord.right).max(0.0).min(cs.width as f32);
                        let ch = (bh - pad.top - bord.top - pad.bottom - bord.bottom).max(0.0).min(cs.height as f32);
                        let x0 = cx.max(0.0) as u32;
                        let y0 = cy.max(0.0) as u32;
                        let x1 = ((cx + cw).max(0.0) as u32).min(width);
                        let y1 = ((cy + ch).max(0.0) as u32).min(height);
                        for y in y0..y1 {
                            for x in x0..x1 {
                                if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                    continue;
                                }
                                let u = (x as f32 - cx).max(0.0) as u32;
                                let v = (y as f32 - cy).max(0.0) as u32;
                                if u >= cs.width || v >= cs.height {
                                    continue;
                                }
                                let i = ((v * cs.width + u) * 4) as usize;
                                if let Some(p) = cs.pixels.get(i..i + 4) {
                                    put_px(surface, width, x, y, (p[2], p[1], p[0]));
                                }
                            }
                        }
                    }
                }

                // Form controls get a UA border and their value text.
                let is_control = matches!(tag, "input" | "textarea" | "select" | "button");
                let kind = crate::layout::control_kind(dom_node);
                let checkable = matches!(kind, Some(crate::layout::Control::Checkbox | crate::layout::Control::Radio));
                // AETHERIMAGEINPUTBOX (SR455): an image input has no UA edges (layout_core `ua_control`) and Chromium
                // paints it no control frame: layout_core's ONE image predicate (`image_input`, bound at the img arm), as the box was sized.
                // AETHERFILEFACE (SR463): a file input has no UA edges and Chromium frames only its Choose-File button, which
                // `paint_file_color` draws (the same dispatch): no 1px control frame and no corner keep on the input box.
                let file_input = tag == "input" && crate::forms::input_type(dom_node) == "file";
                // Chromium's control theme paints a 1px #767676 frame at the
                // outer edge of the (2px) UA border; checkboxes and radios
                // are drawn whole below.
                let mut border = spec.border.filter(|_| !collapse_owned(layout, node_id)).map(|b| layout_core::paint::border_ink(b, spec.currentcolor, inherited.color)).or(if is_control && !checkable && !image_input && !file_input {
                    Some(layout_core::paint::pending_frame(spec.border_pending, inherited.color, layout_core::ua_colours(inherited.scheme).frame)) // SR1058 fold: SR1031's scheme frame is the default side
                } else {
                    None
                });
                // Apply border-*-width overrides if present
                if let Some(sides) = &mut border {
                    if let Some(widths) = &spec.border_width {
                        for (i, width) in widths.iter().enumerate() {
                            if let Some(w) = width {
                                if let Some((_, c)) = sides[i] {
                                    sides[i] = Some((*w, c));
                                }
                            }
                        }
                    }
                }
                // Content box in screen space — the label/value area, inside
                // the UA border and any author padding.
                let (pad, bord) = (layout_box.padding, layout_box.border);
                let inset_l = pad.left + bord.left;
                let inset_r = pad.right + bord.right;
                let content_x = box_sx + inset_l;
                let content_y = box_sy + pad.top + bord.top;
                let content_w = (bw - inset_l - inset_r).max(0.0);
                let content_h = (bh - pad.top - bord.top - pad.bottom - bord.bottom).max(0.0);
                // A push button's label centres on both axes; a text field's
                // value stays left-aligned but rides the vertical middle,
                // which is what makes native fields look "in" their box.
                let is_push_button = tag == "button"
                    || (tag == "input"
                        && el
                            .attributes
                            .borrow()
                            .get("type")
                            // AETHERPUSHTRIM (SR440): layout_core's ONE push predicate (trimmed, as the box was sized).
                            .is_some_and(|t| layout_core::is_push_type(t)));
                if is_push_button {
                    inherited.center_box = Some((content_x, content_y, content_w, content_h));
                }

                if checkable {
                    // Checkedness, not the attribute: a click (or script) toggles the dirty
                    // checkedness and the `checked` attribute stays the default (HTML §4.10.5.1.15).
                    let checked = crate::forms::checkedness(dom_node);
                    let radio = kind == Some(crate::layout::Control::Radio);
                    paint_checkable(box_sx, box_sy, bw, bh, radio, checked, inherited.accent_color, surface, width, height, damage_rects, clip);
                }
                if kind == Some(crate::layout::Control::Select) {
                    // The drop-down arrow: Chromium's menulist chevron, pixel for pixel (its ink
                    // coverage as rendered at 1x), its last column 4px inside the right border and
                    // its middle row on the box's middle row.
                    const ARROW: [[u8; 10]; 7] = [
                        [255, 141, 231, 255, 255, 255, 255, 231, 143, 255],
                        [150, 0, 36, 230, 255, 255, 230, 36, 0, 154],
                        [231, 32, 0, 36, 231, 231, 36, 0, 36, 231],
                        [255, 227, 35, 0, 33, 33, 0, 35, 230, 255],
                        [255, 255, 226, 33, 0, 0, 35, 227, 255, 255],
                        [255, 255, 255, 227, 28, 32, 227, 255, 255, 255],
                        [255, 255, 255, 255, 222, 226, 255, 255, 255, 255],
                    ];
                    let right = (box_sx + bw).round() - 1.0;
                    let x0 = right - 13.0;
                    let y0 = (box_sy.round() + ((bh.round() - 1.0) / 2.0).floor()) - 3.0;
                    let ink = spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&spec), layout_core::paint::INHERIT_COLOR, inherited.color, |_| (0, 0, 0)));
                    for (r, row) in ARROW.iter().enumerate() {
                        for (c, &v) in row.iter().enumerate() {
                            let (x, y) = (x0 + c as f32, y0 + r as f32);
                            if v == 255 || x < 0.0 || y < 0.0 || x as u32 >= width || y as u32 >= height {
                                continue;
                            }
                            let (xu, yu) = (x as u32, y as u32);
                            if in_damage(xu, yu, damage_rects) && in_clip(xu, yu, clip) {
                                blend_px(surface, width, xu, yu, ink, 255 - v);
                            }
                        }
                    }
                }
                if tag == "textarea" {
                    // The value (the dirty value the user typed, else the element's text), pre-wrap,
                    // from the content box's top-left, in the monospace control font.
                    let text = crate::forms::control_value(dom_node);
                    let mode = crate::fonts::lines::TextMode { white_space: 3, ..Default::default() };
                    let adv = inherited.advancer();
                    let color = spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&spec), layout_core::paint::INHERIT_COLOR, inherited.color, |_| (0, 0, 0)));
                    let focus = focus_of(dom_node);
                    let lh = crate::fonts::face(&adv.sel).map(|f| crate::fonts::line_height(f, adv.size, 0.0)).unwrap_or(adv.size * 1.2);
                    let max_w = content_w.max(1.0);
                    if let Some(f) = focus.as_ref().filter(|f| f.caret != f.anchor) {
                        // The selection: one band per visual line it covers.
                        let (a, b) = (f.caret.min(f.anchor), f.caret.max(f.anchor));
                        let (la, xa) = textarea_row_caret(&text, a, &adv, max_w, &mode, content_w, true); // AETHERTEXTAREAWRAPCLICK (SR1209)
                        let (lb, xb) = textarea_row_caret(&text, b, &adv, max_w, &mode, content_w, true); // AETHERTEXTAREAWRAPCLICK (SR1209)
                        if adv.dir == font_core::bidi::Direction::Rtl { textarea_rtl_sel(&text, a, b, &adv, max_w, &mode, content_x, content_y, content_w, lh, surface, width, height, damage_rects, clip); } else { for l in la..=lb { // AETHERRTLTEXTAREAALIGN (SR1206): an rtl textarea's rows select by SR1202's field_sel_spans
                            let x0 = if l == la { xa } else { 0.0 };
                            let x1 = if l == lb { xb } else { content_w };
                            let y0 = content_y + l as f32 * lh;
                            fill_rect(content_x + x0, y0, content_x + x1, y0 + lh, SELECTION_BG, SELECTION_ALPHA, surface, width, height, damage_rects, clip);
                        } }
                    }
                    if adv.dir == font_core::bidi::Direction::Rtl { draw_textarea_rtl(&text, content_x, content_y, content_w, max_w, &adv, lh, color, &mode, surface, width, height, damage_rects, clip) } else { draw_lines( // AETHERRTLTEXTAREAALIGN (SR1206): each rtl row at its own run start
                        &text, content_x, content_y, max_w, &adv,
                        0.0, color, &mode, Deco::default(), &[],
                        surface, width, height, damage_rects, clip,
                    ); }
                    if let Some(f) = focus.filter(|f| f.caret_visible) {
                        let (l, x) = textarea_row_caret(&text, f.caret, &adv, max_w, &mode, content_w, f.upstream); // AETHERRTLTEXTAREAALIGN (SR1206); AETHERTEXTAREAWRAPCLICK (SR1209): ltr reads the same rows; AETHERTEXTAREAWRAPAFFINITY (SR1213): at the caret's affinity
                        let cx = (content_x + x).floor().min(content_x + content_w - 1.0);
                        let cy = content_y + l as f32 * lh;
                        if let Some((c, a)) = caret_ink(&inherited, color) { fill_rect(cx, cy, cx + 1.0, cy + lh, c, a, surface, width, height, damage_rects, clip); }
                    }
                }
                // AETHERFILECOLORPAINT (SR456): a file input's Choose-File button and status, a color input's swatch; never its value as text.
                let file_color = paint_file_color(dom_node, tag, box_sx, box_sy, bw, bh, bord, pad, &inherited, *font, spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&spec), layout_core::paint::INHERIT_COLOR, inherited.color, |_| (0, 0, 0))), surface, width, height, damage_rects, clip);
                if is_control && tag != "button" && !checkable && tag != "textarea" && !file_color && !(image_input && image_painted) { // AETHERIMAGEINPUTFETCH (SR461): a painted image input shows no text
                    let face = crate::fonts::face(&inherited.sel());
                    if let Some(font) = face.or(*font) {
                        let adv = inherited.advancer();
                        // A value script (or the user) set is the control's value (the dirty value
                        // flag, HTML §4.10.5.4); the attribute is only its default.
                        let dirty = crate::js::control_value(dom_node);
                        let select_label = (tag == "select")
                            .then(|| crate::layout::select_selected_option(dom_node).map(|(_, l)| l))
                            .flatten();
                        // AETHERSUBMITCAPTION (SR410): a push button paints its label (forms::button_label: the
                        // value attribute, else "Submit" / "Reset"); it has no dirty value and no placeholder.
                        // AETHERIMAGEINPUTFETCH (SR461): an image input with no image paints layout_core's `image_alt_label`, the AltText its box was sized by.
                        let push_label = if image_input {
                            let a = el.attributes.borrow();
                            Some(layout_core::image_alt_label(a.get("alt"), a.get("value")).into_owned())
                        } else {
                            is_push_button.then(|| crate::forms::button_label(dom_node))
                        };
                        let attrs = el.attributes.borrow();
                        // A <select> paints the SELECTED OPTION'S TEXT, not
                        // its submit value: layout publishes the visible label
                        // as data-aether-label, so "English" shows where the
                        // value attribute would only say "en".
                        let shown = if let Some(l) = push_label.as_deref() {
                            Some(l).filter(|v| !v.is_empty())
                        } else {
                            select_label
                                .as_deref()
                                .filter(|v| !v.is_empty())
                                .or_else(|| dirty.as_deref())
                                .or_else(|| attrs.get("value"))
                                .filter(|v| !v.is_empty())
                        };
                        let is_placeholder = shown.is_none(); let adv = if is_placeholder { placeholder_adv(dom_node, adv) } else { adv }; // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the ::placeholder font
                        let password = attrs.get("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("password"));
                        let mut value = shown.or_else(|| attrs.get("placeholder").filter(|_| !is_push_button)).unwrap_or("").to_string();
                        if password && !is_placeholder {
                            value = "\u{2022}".repeat(value.chars().count());
                        }
                        drop(attrs);
                        // Field text is black (FieldText), a placeholder
                        // #757575 (html.css ::placeholder darkGray).
                        let (value_color, ph_alpha) = if is_placeholder { placeholder_ink(dom_node) } else { (spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&spec), layout_core::paint::INHERIT_COLOR, inherited.color, |_| (0, 0, 0))), 1.0) }; // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the ::placeholder ink (UA darkGray without a rule)
                        let fs = inherited.font_size;
                        let is_field = kind == Some(crate::layout::Control::Field);
                        let focus = if is_field { focus_of(dom_node) } else { None };
                        if !value.is_empty() || focus.is_some() {
                            let text_w = measure_text_width(&value, &adv);
                            // <input>/<select> are single-line by definition —
                            // their value rides the vertical middle however
                            // tall the author makes the box, which is what
                            // native fields do. A <textarea> is a multi-line
                            // edit surface: its text starts at the top.
                            let single_line = tag != "textarea" && content_h > 0.0;
                            let lh = crate::fonts::line_height(font, fs, 0.0);
                            // AETHERSUBMITCAPTION (SR410): a push button's caption is ALWAYS centred (Chromium centres
                            // an overflowing label) and clipped to its padding box (html.css `input { overflow: clip }`).
                            // AETHERCAPTIONCORE (SR438): the caption's x, line top and padding-box clip are ONE layout_core
                            // rule, `caption_box`, the one AETHER.ELF's paint.rs `caption` draws by (raw extents here).
                            let caption = (is_push_button || image_input).then(|| { // AETHERIMAGEINPUTFETCH (SR461): the alt label centres as a caption
                                let (ascent, descent) = text_extents(font, fs);
                                layout_core::caption_box(box_sx, box_sy, bw, bh, bord, pad, text_w, ascent, descent)
                            });
                            let (tx, ty, max_w) = if let Some(c) = caption {
                                (
                                    c.x,
                                    c.top,
                                    if text_w <= content_w { content_w.max(1.0) } else { f32::MAX }, // one line, never wrapped
                                )
                            } else {
                                // The value's line box is centred in the
                                // content box (a single-line field).
                                let ty = if single_line {
                                    content_y + ((content_h - lh) / 2.0).floor()
                                } else {
                                    content_y
                                };
                                let left = if tag == "select" { content_x + 4.0 } else if is_field { field_run_left(inherited.rtl, text_w, content_x, content_w) } else { content_x }; // AETHERDIRAUTOINPUTVALUE (SR1199): an rtl field's value / placeholder starts at the right edge
                                (left, ty, f32::MAX)
                            };
                            if is_field {
                                // A text field's value keeps its spaces (white-space: pre, as the
                                // inner editor's): the caret measures on exactly this run. A password
                                // paints one bullet per character, so its caret counts characters.
                                let real = if is_placeholder { String::new() } else { crate::forms::control_value(dom_node) };
                                let x_at = |i: usize| -> f32 {
                                    let i = i.min(real.len());
                                    field_x(&adv, &real, password, i, tx)
                                };
                                if let Some(f) = focus.as_ref().filter(|f| f.caret != f.anchor && !is_placeholder) {
                                    let (a, b) = (f.caret.min(f.anchor), f.caret.max(f.anchor));
                                    for (x0, x1) in field_sel_spans(&adv, &real, password, a, b, tx) { fill_rect(x0, ty, x1, ty + lh, SELECTION_BG, SELECTION_ALPHA, surface, width, height, damage_rects, clip); }
                                }
                                if !value.is_empty() {
                                    let mode = crate::fonts::lines::TextMode { white_space: 2, ..Default::default() };
                                    with_ink_alpha(ph_alpha, || draw_lines( // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the ::placeholder alpha (the typed value 1.0)
                                        &value, tx, ty, f32::MAX, &adv, 0.0, value_color, &mode, Deco::default(), &[],
                                        surface, width, height, damage_rects, clip,
                                    ));
                                }
                                if let Some(f) = focus.filter(|f| f.caret_visible) {
                                    let caret = if is_placeholder { 0 } else { f.caret };
                                    let cx = x_at(caret).floor().min(content_x + content_w - 1.0).max(content_x);
                                    let color = spec.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&spec), layout_core::paint::INHERIT_COLOR, inherited.color, |_| (0, 0, 0)));
                                    if let Some((c, a)) = caret_ink(&inherited, color) { fill_rect(cx, ty, cx + 1.0, ty + lh, c, a, surface, width, height, damage_rects, clip); }
                                }
                            } else {
                                // AETHERCAPTIONCORE (SR438): the running clip meets caption_box's padding box.
                                let caption_clip = if let Some(c) = caption {
                                    (clip.0.max(c.clip.0), clip.1.max(c.clip.1), clip.2.min(c.clip.2), clip.3.min(c.clip.3))
                                } else {
                                    clip
                                };
                                draw_text(
                                    &value,
                                    tx,
                                    ty,
                                    max_w,
                                    &adv,
                                    0.0,
                                    value_color,
                                    false,
                                    surface,
                                    width,
                                    height,
                                    damage_rects,
                                    caption_clip,
                                );
                            }
                        }
                    }
                }

                // A focused text field shows Chromium's focus ring (`:focus-visible` always matches a
                // text field): 2px #101010 over the border box's outer edge.
                let focused_field = is_control && focus_of(dom_node).is_some(); let undropped = border; let mut border_a = border.as_mut().map_or(1.0, |b| layout_core::css::border_visible(&spec, b, inherited.color_alpha)); // SR1112: alpha-0 sides dropped, the stroke alpha of the rest
                if focused_field {
                    border = Some([Some((2.0, (16, 16, 16))); 4]); border_a = 1.0;
                }
                // Chromium's control frame (fields, selects, textareas) is a rounded rect whose four
                // corner pixels stay unpainted: keep what is under them.
                let ua_frame = is_control && !checkable && !is_push_button && !image_input && !file_input && spec.border.is_none() && !focused_field;
                let corners: Vec<(u32, u32, [u8; 4])> = if ua_frame {
                    let (x0, y0) = (box_sx.round(), box_sy.round());
                    let (x1, y1) = ((box_sx + bw).round() - 1.0, (box_sy + bh).round() - 1.0);
                    [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                        .into_iter()
                        .filter(|&(x, y)| x >= 0.0 && y >= 0.0 && (x as u32) < width && (y as u32) < height)
                        .map(|(x, y)| {
                            let i = ((y as u32 * width + x as u32) * 4) as usize;
                            (x as u32, y as u32, [surface[i], surface[i + 1], surface[i + 2], surface[i + 3]])
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                // AETHERRENDER3 (SR126): the borders per column fragment (one pass for an unfragmented box).
                for &(box_sx, box_sy, bh, clip) in &deco_passes {
                    if let (true, Some(sides)) = (fancy, border) {
                        let styles = spec.border_style.unwrap_or([0; 4]);
                        let mut bs: [boxpaint::Side; 4] = [None; 4];
                        for i in 0..4 {
                            bs[i] = (if focused_field { sides } else { undropped.unwrap_or(sides) })[i].filter(|(w, _)| *w > 0.0).map(|(w, c)| (w, c, styles[i], if focused_field { 1.0 } else { layout_core::css::border_side_alpha_ink(&spec, i, inherited.color_alpha) }));
                        }
                        let mut blend_at = |x: u32, y: u32, c: (u8, u8, u8), a: f32| {
                            if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                                return;
                            }
                            if a >= 0.999 {
                                put_px(surface, width, x, y, c);
                            } else if a > 0.0 {
                                blend_px(surface, width, x, y, c, (a * 255.0).round() as u8);
                            }
                        };
                        boxpaint::paint(
                            box_sx, box_sy, bw, bh, (spec.radius.unwrap_or([0.0; 4]), spec.radius_v),
                            bs, None, width, height, &mut blend_at, // SR1151: each side's alpha is in boxpaint's coverage (alpha 0: its diagonal half, unpainted)
                        );
                    } else if let Some(sides) = border {
                        // Same rule as the background/image spans: x_start..end_x
                        // is the CLAMPED screen span of the unclamped box origin
                        // (box_sx/box_sy). Re-deriving the end from a clamped
                        // start pins a scrolled-off box's borders to the viewport
                        // edge and repeats them on every scroll strip.
                        // [top, right, bottom, left], each side its own stroke.
                        // Sides are expressed in unclamped screen floats and the
                        // stroke clips them into the viewport, so a box whose
                        // bottom edge lies below the fold does not stamp its
                        // bottom border across the last visible row.
                        let (bx0, by0) = (box_sx, box_sy);
                        let (bx1, by1) = (box_sx + bw, box_sy + bh);
                        let bda = (border_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                        let mut stroke = |x0: f32, y0: f32, x1: f32, y1: f32, color: (u8, u8, u8)| {
                            let x0 = x0.max(0.0) as u32;
                            let y0 = y0.max(0.0) as u32;
                            let x1 = (x1.max(0.0) as u32).min(width);
                            let y1 = (y1.max(0.0) as u32).min(height);
                            for y in y0..y1 {
                                for x in x0..x1 {
                                    if in_damage(x, y, damage_rects) && in_clip(x, y, clip) {
                                        if bda == 255 {
                                            put_px(surface, width, x, y, color);
                                        } else if bda > 0 {
                                            blend_px(surface, width, x, y, color, bda);
                                        }
                                    }
                                }
                            }
                        };
                        // A zero-width side draws NOTHING. `border-width: 0`
                        // with a style and colour still set is the single most
                        // common declaration on the web (every Tailwind/reset
                        // preflight opens with it); rounding it up to a hairline
                        // outlines every box on the page.
                        let px = |w: f32| if w > 0.0 { w.max(1.0) } else { 0.0 }; let (lw, rw) = (sides[3].map_or(0.0, |(w, _)| px(w)), sides[1].map_or(0.0, |(w, _)| px(w)));
                        if let Some((w, c)) = sides[0].filter(|(w, _)| *w > 0.0) {
                            stroke(bx0 + lw, by0, bx1 - rw, by0 + px(w), c);
                        }
                        if let Some((w, c)) = sides[2].filter(|(w, _)| *w > 0.0) {
                            stroke(bx0 + lw, by1 - px(w), bx1 - rw, by1, c);
                        }
                        if let Some((w, c)) = sides[3].filter(|(w, _)| *w > 0.0) {
                            stroke(bx0, by0, bx0 + px(w), by1, c);
                        }
                        if let Some((w, c)) = sides[1].filter(|(w, _)| *w > 0.0) {
                            stroke(bx1 - px(w), by0, bx1, by1, c);
                        }
                    }
                }
                for (x, y, p) in corners {
                    if in_damage(x, y, damage_rects) && in_clip(x, y, clip) {
                        let i = ((y * width + x) * 4) as usize;
                        surface[i..i + 4].copy_from_slice(&p);
                    }
                }
                if tag == "textarea" && ua_frame {
                    // The resize grip: two #666 diagonals in the bottom-right corner of the padding box.
                    let (ix, iy) = ((box_sx + bw).round() - 2.0, (box_sy + bh).round() - 2.0);
                    let mut dot = |x: f32, y: f32| {
                        if x >= 0.0 && y >= 0.0 && (x as u32) < width && (y as u32) < height {
                            let (xu, yu) = (x as u32, y as u32);
                            if in_damage(xu, yu, damage_rects) && in_clip(xu, yu, clip) {
                                put_px(surface, width, xu, yu, (102, 102, 102));
                            }
                        }
                    };
                    for k in 0..7 {
                        dot(ix - 1.0 - k as f32, iy - 7.0 + k as f32);
                    }
                    for k in 0..3 {
                        dot(ix - 1.0 - k as f32, iy - 3.0 + k as f32);
                    }
                }
                // css-lists-3 §3.1: an outside ::marker for a list item,
                // its first line's baseline, ending at the content edge.
                let is_item = spec.list_item.unwrap_or(tag == "li");
                // AETHERGEN (SR71): an author-styled ::marker — `content` text replaces the
                // list-style marker (even under `list-style-type: none`), `content: none` removes
                // it, and its colour and font apply to it.
                if let Some(mk) = spec.marker.as_deref().filter(|_| is_item && !inherited.text_hidden) {
                    let mut sel = inherited.sel();
                    if let Some(w) = mk.weight { sel.weight = w.resolve(inherited.weight); }
                    if let Some(i) = mk.italic { sel.italic = i; }
                    if let Some(f) = mk.family { sel.family = f; }
                    let fs = mk.size(inherited.font_size);
                    let color = mk.color.unwrap_or(inherited.color);
                    let draw = !mk.none && (mk.text.is_some() || inherited.list_style != 0 || inherited.list_image.is_some());
                    if let (true, Some(item_face)) = (draw, crate::fonts::face(&inherited.sel())) {
                        let base = match layout.inline.get(&node_id).and_then(|l| l.first_baseline) {
                            Some(b) => content_y + b,
                            None => content_y + crate::fonts::baseline_offset(item_face, inherited.font_size, inherited.line_height),
                        };
                        let adv = Advancer::new(sel, fs, 0.0).with_dir(inherited.rtl);
                        match &mk.text {
                            Some(t) => {
                                let w = adv.str(t);
                                draw_shaped(t, &adv, content_x - w, base.round(), color, surface, width, height, damage_rects, clip);
                            }
                            None => list_image_marker(layout, inherited.list_image,
                                dom_node, inherited.list_style, content_x + marker_inside_dx(layout, node_id, &adv), base.round(), &adv, // AETHERTEXTINDENTFIRSTLINE (SR1282): an inside bullet
                                color, surface, width, height, damage_rects, clip,
                            ),
                        }
                    }
                } else if is_item && (inherited.list_style != 0 || inherited.list_image.is_some()) && !inherited.text_hidden {
                    if let Some(f) = crate::fonts::face(&inherited.sel()) {
                        let fs = inherited.font_size;
                        let base = match layout.inline.get(&node_id).and_then(|l| l.first_baseline) {
                            Some(b) => content_y + b,
                            None => content_y + crate::fonts::baseline_offset(f, fs, inherited.line_height),
                        };
                        // ::marker text is unaffected by the item's letter/word spacing
                        let adv = Advancer::new(inherited.sel(), fs, 0.0).with_dir(inherited.rtl);
                        list_image_marker(layout, inherited.list_image,
                            dom_node, inherited.list_style, content_x + marker_inside_dx(layout, node_id, &adv), base.round(), &adv, // AETHERTEXTINDENTFIRSTLINE (SR1282): an inside bullet
                            inherited.color, surface, width, height, damage_rects, clip,
                        );
                    }
                }
                }
            } else if dom_node.as_text().is_some() && !inherited.text_hidden {
                // The same face the measurer wrapped this run with
                // (fonts::face): family x weight x style. The preloaded sans
                // pair is only the fallback when no face loads at all.
                let face = crate::fonts::face(&inherited.sel());
                let font = face.or(if inherited.weight >= 600 { *font_bold } else { *font });
                if let Some(font) = font {
                    let text = dom_node.text_contents();
                    if !text.trim().is_empty() || inherited.white_space >= 2 || layout.paint_map.get(&node_id).and_then(|p| p.ws_lead) == Some(true) {
                        let text = transform_text(&text, inherited.text_transform);
                        let spec_t = layout.paint_map.get(&node_id);
                        let mut mode = crate::fonts::lines::TextMode {
                            white_space: inherited.white_space,
                            word_break: inherited.word_break,
                            overflow_wrap: inherited.overflow_wrap,
                            letter_spacing: inherited.letter_spacing,
                            word_spacing: inherited.word_spacing,
                            rtl: inherited.rtl,
                            lead: spec_t.and_then(|p| p.ws_lead).unwrap_or(false),
                            trail: spec_t.and_then(|p| p.ws_trail).unwrap_or(false), ..Default::default() // AETHERLINEBREAKFACTS (SR1281): the non-IFC fallback keeps today's mode for the new fields
                        };
                        let adv = inherited.advancer();
                        if inherited.nowrap && mode.white_space == 0 {
                            mode.white_space = 1;
                        }
                        // A <button>'s label is an ordinary text child, so it
                        // is centred here against the ancestor control's
                        // content box — but only when the measured run fits on
                        // one line inside it, so a button wrapping rich or
                        // overflowing content keeps normal flow painting.
                        let centered = inherited.center_box.and_then(|(cx, cy, cw, ch)| {
                            let tw = crate::fonts::lines::break_lines(&adv, &text, &mode, f32::MAX)[0].width;
                            (tw <= cw && cw > 0.0).then(|| {
                                (
                                    cx + (cw - tw) / 2.0,
                                    centered_line_origin_y(font, inherited.font_size, cy + ch / 2.0),
                                    cw.max(1.0),
                                )
                            })
                        });
                        // Break at the UNROUNDED box width the measurer saw
                        // (the rounded one can be a fraction narrower).
                        let wrap_w = layout
                            .taffy
                            .unrounded_layout(node_id)
                            .size
                            .width
                            .max(layout_box.size.width)
                            + 0.01;
                        let (tx, ty, max_w) = centered.unwrap_or((
                            current_x - sx as f32,
                            current_y - sy as f32 + inherited.shift_y,
                            if inherited.nowrap { f32::MAX } else { wrap_w.max(1.0) },
                        ));
                        if walk_mode() == 1 { ink_add(text_lines_ink(&text, tx, ty, max_w, &adv, inherited.line_height, &mode, inherited.shadows(layout))); } else { draw_lines(
                            &text,
                            tx,
                            ty,
                            max_w,
                            &adv,
                            inherited.line_height,
                            inherited.color,
                            &mode,
                            deco_now(&inherited), // SR1210: the one builder (ancestors' entries included)
                            inherited.shadows(layout),
                            surface,
                            width,
                            height,
                            damage_rects,
                            clip,
                        ); }
                    }
                }
            }
        }

        // overflow != visible: children clip to this box's screen rect.
        let ifc = layout.inline.get(&node_id);
        let child_clip = if layout
            .paint_map
            .get(&node_id)
            .and_then(|p| p.clip)
            .unwrap_or(false)
        {
            let bx0 = current_x - sx as f32;
            let by0 = current_y - sy as f32;
            (
                clip.0.max(bx0),
                clip.1.max(by0),
                clip.2.min(bx0 + layout_box.size.width.max(0.0)),
                clip.3.min(by0 + layout_box.size.height.max(0.0)),
            )
        } else {
            clip
        };
        // overflow clipping to a ROUNDED box (css-backgrounds-3 §5.3): the
        // children paint against the rectangular clip, then every pixel of
        // the box outside its rounded padding box returns to the backdrop
        // (mixed by coverage at the curve) — exact for the corners.
        let round_clip = layout
            .paint_map
            .get(&node_id)
            .filter(|p| walk_mode() != 1 && p.clip.unwrap_or(false) && p.radius.is_some_and(|r| r.iter().any(|&v| v != 0.0)))
            .map(|p| {
                let (bw, bh) = (layout_box.size.width, layout_box.size.height);
                let boxpaint::Radii(outer, outer_v) = boxpaint::used_radii_xy((p.radius.unwrap_or([0.0; 4]), p.radius_v).into(), bw, bh);
                let b = layout_box.border;
                let inner = [
                    (outer[0] - b.left.max(b.top)).max(0.0),
                    (outer[1] - b.right.max(b.top)).max(0.0),
                    (outer[2] - b.right.max(b.bottom)).max(0.0),
                    (outer[3] - b.left.max(b.bottom)).max(0.0),
                ];
                let (x0, y0) = (current_x - sx as f32 + b.left, current_y - sy as f32 + b.top);
                ((x0, y0, x0 + bw - b.left - b.right, y0 + bh - b.top - b.bottom), boxpaint::inner_xy(outer, outer_v, inner, [b.top, b.right, b.bottom, b.left]), surface.to_vec())
            });
        let finish_round_clip = |surface: &mut [u8]| {
            if let Some(((x0, y0, x1, y1), r, snap)) = &round_clip {
                let (ax, ay) = (x0.floor().max(0.0) as u32, y0.floor().max(0.0) as u32);
                let (bx, by) = ((x1.ceil().max(0.0) as u32).min(width), (y1.ceil().max(0.0) as u32).min(height));
                for y in ay..by {
                    for x in ax..bx {
                        let cov = (0.5 - boxpaint::sdf_xy(x as f32 + 0.5, y as f32 + 0.5, *x0, *y0, *x1, *y1, r.0, r.1)).clamp(0.0, 1.0);
                        if cov >= 1.0 {
                            continue;
                        }
                        let i = ((y * width + x) * 4) as usize;
                        for k in 0..3 {
                            surface[i + k] = (snap[i + k] as f32 * (1.0 - cov) + surface[i + k] as f32 * cov).round() as u8;
                        }
                    }
                }
            }
        };
        // A stacking context (Appendix E): its layers, collected through the
        // boxes it paints in normal flow; negative z-index under that flow.
        let mut layers: Vec<Layer> = Vec::new();
        if node_id == layout.root_node || is_stacking_context(layout, node_id) {
            collect_layers(layout, node_id, (current_x, current_y), inherited, child_clip, sx, sy, &mut layers);
            layers.sort_by_key(|l| (l.z, l.order));
        }
        let paint_layers = |layers: &[Layer], surface: &mut [u8]| {
            for l in layers {
                draw_node(
                    l.node, l.abs_x, l.abs_y, l.inh, layout, font, font_bold, surface, width, height, sx, sy,
                    damage_rects, l.clip,
                );
            }
        };
        let split = layers.iter().position(|l| l.z >= 0).unwrap_or(layers.len());
        paint_layers(&layers[..split], surface);
        if child_clip.2 <= child_clip.0 || child_clip.3 <= child_clip.1 {
            paint_layers(&layers[split..], surface);
            finish_round_clip(surface);
            return; // fully clipped out — nothing below can paint
        }
        if let Some(ifc) = ifc {
            // An inline formatting context: its line-box fragments, in tree
            // order (CSS 2.2 Appendix E step 7: each inline box's background
            // and borders, then its text; atomic inlines as whole boxes).
            // AETHERSTYLE3 (SR103): a scroll container's lines move by its offset.
            let (shx, shy) = layout_core::scroll::content_shift(layout, node_id);
            let content_x = current_x + shx + layout_box.border.left + layout_box.padding.left;
            // A table cell's vertical-align places its lines in the cell
            // (§17.5.4; html.css: middle).
            let valign_off = cell_valign_offset(layout, node_id, ifc.height);
            let content_y = current_y + shy + layout_box.border.top + layout_box.padding.top + valign_off;
            // Text baselines snap to whole pixels from the EXACT (unrounded)
            // position, as Skia rounds a glyph run's fractional origin; the
            // box tree's rounded block positions can be up to half a pixel
            // off it. (Box decorations stay on the rounded geometry.)
            let exact_content_y = {
                // The rounding error along the box's ancestor chain.
                let mut err = 0.0f32;
                let mut n = node_id;
                loop {
                    err += layout.taffy.unrounded_layout(n).location.y
                        - layout.taffy.layout(n).map(|l| l.location.y).unwrap_or(0.0);
                    match layout.taffy.parent(n) {
                        Some(p) => n = p,
                        None => break,
                    }
                }
                let u = layout.taffy.unrounded_layout(node_id);
                content_y + err + (u.border.top + u.padding.top) - (layout_box.border.top + layout_box.padding.top)
            };
            // The inherited state of every inline box in the context.
            let mut inh: std::collections::HashMap<NodeId, Inherited> = std::collections::HashMap::new();
            let mut skip: std::collections::HashSet<NodeId> = std::collections::HashSet::new();
            fn walk_inh(
                layout: &LayoutTree,
                id: NodeId,
                parent: Inherited,
                hidden: bool,
                inh: &mut std::collections::HashMap<NodeId, Inherited>,
                skip: &mut std::collections::HashSet<NodeId>,
            ) {
                for k in layout.taffy.children(id).unwrap_or_default() {
                    let mut i = parent;
                    let spec = layout.paint_map.get(&k).cloned().unwrap_or_default();
                    let hid = hidden || spec.hidden.unwrap_or(false);
                    if hid {
                        skip.insert(k);
                    }
                    let mut recurse = false;
                    if let Some(n) = layout.node_map.get(&k) {
                        if let Some(el) = n.as_element() {
                            let tag = el.name.local.as_ref();
                            // Atomic boxes compute their own state in draw_node.
                            inh.insert(k, parent);
                            if !crate::layout::inline::is_atomic_pub(layout, k) {
                                inherit_element(&mut i, tag, &spec, n, k);
                                i.shift_y = 0.0;
                                inh.insert(k, i);
                                recurse = true;
                            }
                        } else {
                            inh.insert(k, parent);
                        }
                    } else {
                        inh.insert(k, parent);
                    }
                    if recurse {
                        walk_inh(layout, k, i, hid, inh, skip);
                    }
                }
            }
            let mut root_inh = inherited;
            root_inh.shift_y = 0.0;
            walk_inh(layout, node_id, root_inh, false, &mut inh, &mut skip);
            // AETHERSELECT: the selected part of each text fragment (empty without a selection).
            let sel_plan = crate::selection::plan_ifc(layout, node_id);
            // AETHERDEBT SR93: every find-in-page match, highlighted behind its text.
            let mark_plan = crate::selection::plan_marks(layout, node_id);
            // AETHERSTYLE3 (SR103): a vertical writing mode's fragments are laid out in a horizontal staging
            // space (inline along x, lines along y). They paint into an offscreen buffer pre-filled with the
            // backdrop each staging pixel lands on, then every pixel the text changed goes to its place in the
            // content box through `writing::to_physical` (vertical-rl / sideways-rl turn the lines clockwise,
            // vertical-lr keeps that glyph turn with the lines left to right, sideways-lr turns them
            // counter-clockwise).
            let vmode = ifc.vertical;
            if vmode != 0 && walk_mode() == 1 {
                ink_add(INK_ALL); // AETHERPAINTPERF: vertical lines land through the staging map
            }
            let (vbw, vbh) = if vmode != 0 {
                ((ifc.inline_extent.ceil().max(1.0)) as u32, (ifc.height.ceil().max(1.0)) as u32)
            } else {
                (0, 0)
            };
            let vorigin = ((content_x - sx as f32).floor() as i32, (content_y - sy as f32).floor() as i32);
            let vline = |y: i32| {
                ifc.lines.iter().find(|(t, h, _)| y as f32 >= t.floor() && (y as f32) < (t + h).floor()).map(|(t, h, _)| {
                    (t.floor() as i32, ((t + h).floor() - t.floor()) as i32)
                })
            };
            // AETHERSTYLE3B (SR115): an upright glyph's cell (CJK under `mixed`, every glyph under `upright`) is
            // translated into its place in the column instead of turned with the line.
            let vmap = |x: i32, y: i32| {
                let (px, py) = layout_core::writing::to_physical_upright(vmode, x, y, vbh as i32, &ifc.upright)
                    .unwrap_or_else(|| layout_core::writing::to_physical(vmode, x, y, vbh as i32, vbw as i32, &vline));
                (vorigin.0 + px, vorigin.1 + py)
            };
            let mut vbuf: Vec<u8> = Vec::new();
            if vmode != 0 {
                vbuf = vec![255; (vbw * vbh * 4) as usize];
                for y in 0..vbh as i32 {
                    for x in 0..vbw as i32 {
                        let (dx, dy) = vmap(x, y);
                        if dx >= 0 && dy >= 0 && (dx as u32) < width && (dy as u32) < height {
                            let si = ((dy as u32 * width + dx as u32) * 4) as usize;
                            let di = ((y as u32 * vbw + x as u32) * 4) as usize;
                            vbuf[di..di + 4].copy_from_slice(&surface[si..si + 4]);
                        }
                    }
                }
            }
            let vinit = vbuf.clone();
            // AETHERRENDER3 (SR126): a collapsed selection in an editing host of this vertical IFC — the text box
            // holding it (fragment, byte) and, once that box is drawn, its physical caret rect and colour.
            let vcaret_at = editable_caret(layout, ifc); // AETHERCONTENTEDITABLEBLOB (SR1271): a horizontal editing host's caret too (was vertical only)
            let mut vcaret: Option<((f32, f32, f32, f32), (u8, u8, u8))> = None;
            {
            let vdamage = [(0u32, 0u32, vbw, vbh)];
            #[allow(clippy::type_complexity)]
            let (surface, width, height, damage_rects, child_clip, content_x, content_y, exact_content_y): (
                &mut [u8],
                u32,
                u32,
                &[(u32, u32, u32, u32)],
                Clip,
                f32,
                f32,
                f32,
            ) = if vmode != 0 {
                (&mut vbuf[..], vbw, vbh, &vdamage[..], (0.0, 0.0, vbw as f32, vbh as f32), sx as f32, sy as f32, sy as f32)
            } else {
                (&mut *surface, width, height, damage_rects, child_clip, content_x, content_y, exact_content_y)
            };
            for (fi, frag) in ifc.frags.iter().enumerate() {
                match frag {
                    crate::layout::inline::Frag::Box { node, x, y, w, h, first, last } => {
                        if skip.contains(node) {
                            continue;
                        }
                        let Some(spec) = layout.paint_map.get(node) else { continue };
                        let fx = content_x + x - sx as f32;
                        let fy = content_y + y - sy as f32;
                        if walk_mode() == 1 {
                            ink_add((fx - 2.0, fy - 2.0, fx + *w + 2.0, fy + *h + 2.0));
                            continue;
                        }
                        let mut sides: [boxpaint::Side; 4] = [None; 4];
                        if let Some(b) = spec.border.map(|b| layout_core::paint::border_ink(b, spec.currentcolor, inh.get(node).map_or((0, 0, 0), |i| i.color))) {
                            let styles = spec.border_style.unwrap_or([0; 4]);
                            for i in 0..4 {
                                let mut side = b[i];
                                if let (Some(ws), Some((_, c))) = (spec.border_width.as_ref(), side) {
                                    if let Some(w) = ws[i] {
                                        side = Some((w, c));
                                    }
                                }
                                sides[i] = side.filter(|(w, _)| *w > 0.0).map(|(w, c)| (w, c, styles[i], layout_core::css::border_side_alpha_ink(spec, i, inh.get(node).map_or(1.0, |i| i.color_alpha))));
                            }
                        }
                        // box-decoration-break: slice — the inline-start edge
                        // only on the first fragment, the end on the last.
                        if !*first {
                            sides[3] = None;
                        }
                        if !*last {
                            sides[1] = None;
                        }
                        let mut radius = spec.radius.unwrap_or([0.0; 4]);
                        if !*first {
                            radius[0] = 0.0;
                            radius[3] = 0.0;
                        }
                        if !*last {
                            radius[1] = 0.0;
                            radius[2] = 0.0;
                        }
                        let rounded = radius.iter().any(|&r| r != 0.0)
                            || sides.iter().any(|s| s.is_some_and(|s| s.2 != 0)) || sides_differ(spec, sides.map(|s| s.map(|(w, c, _, _)| (w, c))), inh.get(node).map_or(1.0, |i| i.color_alpha));
                        let bga = layout_core::css::bg_alpha_ink(spec, inh.get(node).map_or(1.0, |i| i.color_alpha));
                        let all = sides; let bda = layout_core::css::border_visible(spec, &mut sides, inh.get(node).map_or(1.0, |i| i.color_alpha));
                        let bg_rgb = spec.background.map(|c| layout_core::paint::bg_ink(c, spec.currentcolor, inh.get(node).map_or((0, 0, 0), |i| i.color)));
                        let mut blend_at = |x: u32, y: u32, c: (u8, u8, u8), a: f32| {
                            // `a` is the final alpha: the callers pass the background's bga or the frame's bda.
                            if !in_damage(x, y, damage_rects) || !in_clip(x, y, child_clip) {
                                return;
                            }
                            if a >= 0.999 {
                                put_px(surface, width, x, y, c);
                            } else if a > 0.0 {
                                blend_px(surface, width, x, y, c, (a * 255.0).round() as u8);
                            }
                        };
                        if rounded {
                            boxpaint::paint(fx, fy, *w, *h, radius, [None; 4], bg_rgb, width, height, &mut |x: u32, y: u32, c: (u8, u8, u8), a: f32| blend_at(x, y, c, a * bga)); boxpaint::paint(fx, fy, *w, *h, radius, all, None, width, height, &mut blend_at);
                        } else {
                            // Pixel-snapped rectangles, as Blink snaps box decorations.
                            let (x0, y0) = (fx.round(), fy.round());
                            let (x1, y1) = ((fx + w).round(), (fy + h).round()); let (lw, rw) = (sides[3].map_or(0.0, |s| s.0.round().max(1.0)), sides[1].map_or(0.0, |s| s.0.round().max(1.0)));
                            let mut fill = |ax: f32, ay: f32, bx: f32, by: f32, c: (u8, u8, u8), a: f32| {
                                let (ax, ay) = (ax.max(0.0) as u32, ay.max(0.0) as u32);
                                let (bx, by) = ((bx.max(0.0) as u32).min(width), (by.max(0.0) as u32).min(height));
                                for yy in ay..by {
                                    for xx in ax..bx {
                                        blend_at(xx, yy, c, a);
                                    }
                                }
                            };
                            if let Some(bg) = bg_rgb {
                                fill(x0, y0, x1, y1, bg, bga);
                            }
                            if let Some((bw, c, _, _)) = sides[0] {
                                fill(x0 + lw, y0, x1 - rw, y0 + bw.round().max(1.0), c, bda);
                            }
                            if let Some((bw, c, _, _)) = sides[2] {
                                fill(x0 + lw, y1 - bw.round().max(1.0), x1 - rw, y1, c, bda);
                            }
                            if let Some((bw, c, _, _)) = sides[3] {
                                fill(x0, y0, x0 + bw.round().max(1.0), y1, c, bda);
                            }
                            if let Some((bw, c, _, _)) = sides[1] {
                                fill(x1 - bw.round().max(1.0), y0, x1, y1, c, bda);
                            }
                        }
                    }
                    crate::layout::inline::Frag::Text { node, text, x, baseline, .. } => {
                        if skip.contains(node) {
                            continue;
                        }
                        let Some(i) = inh.get(node).copied().map(|i| first_line_recolour(i, layout, node_id, ifc, *baseline, inherited.color)) else { continue }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the ::first-line colour
                        if i.text_hidden {
                            continue;
                        }
                        let adv = plaintext_line_adv(i.advancer(), ifc, *baseline, i.rtl, inherited.rtl); let cut_own: String; let text: &String = match text_overflow_cut(layout, node_id, ifc, fi, &adv, inherited.rtl) { None => text, Some(None) => continue, Some(Some(s)) => { cut_own = s; &cut_own } }; // AETHERTEXTELLIPSISCLAMP (SR1267): the ellipsis / clamp cut; AETHERBIDIPLAINTEXTPERLINESHAPE (SR1205): the line's paragraph direction orders its glyphs
                        let ox = content_x + x - sx as f32;
                        let by = (exact_content_y + baseline).round() - sy as f32;
                        // The line box the fragment sits on (selection highlights span it, as Blink's do).
                        let (ltop, lbot) = match crate::selection::line_of(ifc, *baseline) {
                            Some((_, t, h)) => ((exact_content_y + t).round() - sy as f32, (exact_content_y + t + h).round() - sy as f32),
                            None => (by - i.font_size, by + i.font_size * 0.25),
                        };
                        let fw = match frag {
                            crate::layout::inline::Frag::Text { width: w, .. } => *w,
                            _ => 0.0,
                        };
                        // AETHERSTYLE3B (SR115): a vertical IFC's box is recorded in its staging space anchored at
                        // the content box's physical origin — the space `layout_core::hit` maps a pointer into.
                        let (rx, ry) = if vmode != 0 { (vorigin.0 as f32, vorigin.1 as f32) } else { (0.0, 0.0) };
                        // AETHERPAINTPERF (SR130): the index walk records the text boxes (the indexed paint walk skips
                        // boxes, so it records none), and the fragment's ink: its advance and line box, glyph overhang
                        // (3 em up, 2 em down, 2 em across) and the spacing a selected line break adds.
                        if walk_mode() != 2 {
                            TEXT_BOXES.with(|t| {
                                t.borrow_mut().push(TextBox { ifc: node_id, frag: fi, node: *node, x: ox + rx, w: fw, top: ltop + ry, bottom: lbot + ry, adv, scroll: (sx, sy), dom: layout.node_map.get(node).map_or(usize::MAX, |n| n.id().0) })
                            });
                        }
                        if walk_mode() == 1 {
                            let fs = i.font_size;
                            let m = 2.0 * fs + 4.0 + i.letter_spacing.abs() + i.word_spacing.abs();
                            let run = (ox - m, ltop.min(by - 3.0 * fs) - 4.0, ox + fw + m, lbot.max(by + 2.0 * fs) + 4.0); if i.shadows(layout).is_empty() {
                                // 3 em above the baseline, 2 em below it, 2 em and the spacing either side.
                                ink_add(run);
                            } else {
                                ink_add(text_shadows_ink(run, text, &adv, ox, by, i.shadows(layout)));
                            }
                            continue;
                        }
                        let deco = deco_now(&i); // SR1210: the one builder (ancestors' entries included)
                        // AETHERRENDER3 (SR126): the caret of an editable vertical field — `layout_core::hit::caret_rect` maps the
                        // caret offset of this text box to the physical bar (a horizontal bar across the column), painted on the
                        // page once the staging buffer is composited.
                        if let Some((_, cb)) = vcaret_at.filter(|&(cf, _)| cf == fi) {
                            let tb = layout_core::hit::TextBox { ifc: node_id, frag: fi, node: *node, x: ox + rx, w: fw, top: ltop + ry, bottom: lbot + ry };
                            vcaret = Some((layout_core::hit::caret_rect(ifc, &tb, crate::selection::caret_x(&adv, text, cb)), i.color));
                        }
                        // AETHERRENDER3 (SR126): a `text-combine-upright` run is drawn at its natural width, then compressed into its
                        // 1em cell by `cell.scale` about the cell's start ([`compress_combined`]).
                        let combined = if vmode != 0 { combined_cell(ifc, *x, *baseline) } else { None };
                        let pre_combine = combined.map(|_| surface.to_vec());
                        if let Some(marks) = mark_plan.get(&fi) {
                            for &(m0, m1) in marks {
                                let (hx0, hx1) = (
                                    (ox + crate::selection::caret_x(&adv, text, m0)).round(),
                                    (ox + crate::selection::caret_x(&adv, text, m1)).round(),
                                );
                                let (ax, ay) = (hx0.max(child_clip.0).max(0.0) as u32, ltop.max(child_clip.1).max(0.0) as u32);
                                let (bx, by1) = ((hx1.min(child_clip.2).max(0.0) as u32).min(width), (lbot.min(child_clip.3).max(0.0) as u32).min(height));
                                for yy in ay..by1 {
                                    for xx in ax..bx {
                                        if in_damage(xx, yy, damage_rects) {
                                            blend_px(surface, width, xx, yy, crate::selection::FIND_MARK, 255);
                                        }
                                    }
                                }
                            }
                        }
                        match sel_plan.get(&fi) {
                            None => {
                                with_ink_alpha(i.color_alpha, || draw_glyph_run(text, ox, by, &adv, i.color, deco, i.shadows(layout), surface, width, height, damage_rects, child_clip));
                            }
                            Some(fs) => {
                                // Inverse video: the highlight behind the glyphs (pixel-snapped, the line
                                // box tall, a space wider when the line break is selected), the selected
                                // glyphs in the highlight text colour, the rest as they were.
                                let (hl, hla, hlt) = selection_ink(layout, *node, i.color); let (x0, mut x1) = crate::selection::frag_span(&adv, text, fs.start, fs.end); // AETHERRANGERECTSCARETPOINT (SR1284): the one span Range rects read; AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the ::selection colours
                                if fs.newline {
                                    x1 += adv.char(' ');
                                }
                                let (hx0, hx1) = ((ox + x0).round(), (ox + x1).round());
                                let (hy0, hy1) = (ltop, lbot);
                                let (ax, ay) = (hx0.max(child_clip.0).max(0.0) as u32, hy0.max(child_clip.1).max(0.0) as u32);
                                let (bx, by1) = ((hx1.min(child_clip.2).max(0.0) as u32).min(width), (hy1.min(child_clip.3).max(0.0) as u32).min(height));
                                for yy in ay..by1 {
                                    for xx in ax..bx {
                                        if in_damage(xx, yy, damage_rects) {
                                            blend_px(surface, width, xx, yy, hl, hla); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269)
                                        }
                                    }
                                }
                                let left = (child_clip.0, child_clip.1, child_clip.2.min(hx0), child_clip.3);
                                let mid = (child_clip.0.max(hx0), child_clip.1, child_clip.2.min(hx1), child_clip.3);
                                let right = (child_clip.0.max(hx1), child_clip.1, child_clip.2, child_clip.3);
                                for (c, color, shadows) in [
                                    (left, i.color, i.shadows(layout)),
                                    (right, i.color, i.shadows(layout)),
                                    (mid, hlt, &[][..]), // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269)
                                ] {
                                    if c.2 > c.0 {
                                        with_ink_alpha(if c == mid { 1.0 } else { i.color_alpha }, || draw_glyph_run(text, ox, by, &adv, color, deco, shadows, surface, width, height, damage_rects, c));
                                    }
                                }
                            }
                        }
                        if let (Some(c), Some(pre)) = (combined, pre_combine.as_deref()) {
                            compress_combined(surface, pre, width, height, c, ltop, lbot);
                        }
                    }
                    crate::layout::inline::Frag::Atomic { node, x, y } => {
                        if skip.contains(node) || is_layered(layout, *node) {
                            continue;
                        }
                        let i = inh.get(node).copied().unwrap_or(inherited);
                        let loc = layout.taffy.layout(*node).map(|l| l.location).unwrap_or(taffy::Point { x: 0.0, y: 0.0 });
                        draw_node(
                            *node, content_x + x - loc.x, content_y + y - loc.y, i, layout, font, font_bold, surface,
                            width, height, sx, sy, damage_rects, child_clip,
                        );
                    }
                }
            }
            }
            if vmode == 0 { if let Some(((cx, cy, cw, ch), color)) = vcaret { let (x0, y0) = (cx.floor(), cy.floor()); fill_rect(x0, y0, x0 + cw.round().max(1.0), y0 + ch.round().max(1.0), color, 255, surface, width, height, damage_rects, child_clip); } } if vmode != 0 { // AETHERCONTENTEDITABLEBLOB (SR1271): a horizontal caret paints on the page over its glyphs (a vertical one after the staging composite below)
                for y in 0..vbh as i32 {
                    for x in 0..vbw as i32 {
                        let di = ((y as u32 * vbw + x as u32) * 4) as usize;
                        if vbuf[di..di + 3] == vinit[di..di + 3] {
                            continue;
                        }
                        let (px, py) = vmap(x, y);
                        if px < 0 || py < 0 || px as u32 >= width || py as u32 >= height {
                            continue;
                        }
                        let (pxu, pyu) = (px as u32, py as u32);
                        if !in_damage(pxu, pyu, damage_rects) || !in_clip(pxu, pyu, child_clip) {
                            continue;
                        }
                        let si = ((pyu * width + pxu) * 4) as usize;
                        surface[si..si + 4].copy_from_slice(&vbuf[di..di + 4]);
                    }
                }
                if let Some(((cx, cy, cw, ch), color)) = vcaret {
                    let (x0, y0) = (cx.floor(), cy.floor());
                    fill_rect(x0, y0, x0 + cw.round().max(1.0), y0 + ch.round().max(1.0), color, 255, surface, width, height, damage_rects, child_clip);
                }
            }
        }
        if ifc.is_none() {
            // Normal flow (Appendix E steps 3-5), tree order; positioned and
            // stacking-context boxes were hoisted into their context's layers.
            // AETHERSTYLE3 (SR103): a scroll container's children move by its offset, a multicol
            // container's by the column they were balanced into.
            let (shx, shy) = layout_core::scroll::content_shift(layout, node_id);
            for child in floats_last(layout, layout.taffy.children(node_id).unwrap_or_default()) { // AETHERFLOATBFC (SR1292): Appendix E step 5 after step 4
                if is_layered(layout, child) {
                    continue;
                }
                let (mx, my) = layout_core::col_shift(layout, child);
                draw_node(
                    child, current_x + shx + mx, current_y + shy + my, inherited, layout, font, font_bold, surface,
                    width, height, sx, sy, damage_rects, child_clip,
                );
            }
        }
        // Steps 6-7: z-index auto/0 positioned boxes in tree order, then
        // positive z-index ascending.
        paint_collapsed_borders(layout, node_id, current_x - sx as f32, current_y - sy as f32, surface, width, height, damage_rects, clip); paint_layers(&layers[split..], surface);
        finish_round_clip(surface);
        // AETHERSTYLE3 (SR103): css-multicol-1 §4.2 — a column rule midway in each gap between columns that
        // hold content, as tall as the column boxes (painted solid whatever its style).
        if let Some(cols) = layout.multicol.get(&node_id).filter(|_| walk_mode() != 1) {
            if let Some((rw, rc, _)) = cols.rule {
                let (shx, shy) = layout_core::scroll::content_shift(layout, node_id);
                let cx0 = current_x - sx as f32 + shx + layout_box.border.left + layout_box.padding.left;
                let cy0 = current_y - sy as f32 + shy + layout_box.border.top + layout_box.padding.top;
                // AETHERSTYLE3B (SR115): a container split by `column-span: all` rules each column set.
                let one = [layout_core::multicol::ColumnSet { top: 0.0, height: cols.height, filled: cols.filled }];
                let sets = layout.col_sets.get(&node_id).map(|v| v.as_slice()).unwrap_or(&one);
                for set in sets {
                    for k in 1..set.filled {
                        let mid = cx0 + k as f32 * (cols.width + cols.gap) - cols.gap / 2.0;
                        let x0 = (mid - rw / 2.0).round();
                        let y0 = cy0 + set.top;
                        fill_rect(x0, y0, x0 + rw.max(1.0).round(), y0 + set.height, rc, 255, surface, width, height, damage_rects, child_clip);
                    }
                }
            }
        }
        // AETHERSTYLE3 (SR103): a scroll container's overlay scrollbars, over its content.
        let bars = layout_core::scroll::scrollbars(layout, node_id);
        let (bx0, by0) = (current_x - sx as f32, current_y - sy as f32);
        for bar in [bars.v, bars.h].into_iter().flatten().filter(|_| walk_mode() != 1) {
            let (tx, ty, tw, th) = bar.track;
            fill_rect(bx0 + tx, by0 + ty, bx0 + tx + tw, by0 + ty + th, SCROLL_TRACK, 255, surface, width, height, damage_rects, clip);
            let (mx, my, mw, mh) = bar.thumb;
            fill_rect(bx0 + mx, by0 + my, bx0 + mx + mw, by0 + my + mh, SCROLL_THUMB, 255, surface, width, height, damage_rects, clip);
        }
    }

    let root_inherited = root_inherited();
    // AETHERPAINTPERF (SR130): the index walk, then the paint walk that skips what meets no damage rect (one
    // classic walk when the scopes are off).
    let indexed = crate::perf::scoped() || index_only;
    INDEX.with(|x| {
        let mut x = x.borrow_mut();
        x.ink.clear();
        x.stack.clear();
        x.scroll = (sx, sy);
        x.painted = 0;
        x.skipped = 0;
        x.mode = if indexed { 1 } else { 0 };
        // AETHERPAINTPERF2 (SR132): the index walk records the frame's on-screen boxes afresh.
        x.seq = 0;
        x.open.clear();
        x.snap = FrameSnap {
            boxes: std::collections::HashMap::new(),
            scroll: (sx, sy),
            size: if indexed { (width, height) } else { (0, 0) },
            top_gen: crate::js::toplayer::generation(),
        };
    });
    // AETHERTOP (SR146): the top layer's boxes (one per element, its first box), in top-layer order, with each
    // element's `::backdrop` colour from the cascade (`css::top_layer_paint`).
    let top: Vec<(NodeId, Option<((u8, u8, u8), f32)>)> = crate::css::top_layer_paint(layout) // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): the painted tree's document's list
        .into_iter()
        .filter_map(|(dom, backdrop)| top_layer_box(layout, dom).map(|t| (t, backdrop)))
        .collect();
    TOP_IDS.with(|t| *t.borrow_mut() = top.iter().map(|(t, _)| *t).collect());

    /// AETHERTOP (SR146): the top layer painted after the document (HTML §15.5.x "the top layer", CSS Position 4
    /// §top-layer): each element in order, as a stacking context of its own, after its `::backdrop` — a box the
    /// size of the viewport, blended at the backdrop's colour and alpha over everything painted so far. The element
    /// is painted from its parent's border-box origin with the paint state inherited along its ancestor chain
    /// (its UA rule makes it a fixed box, so `placed_origin` places it against the viewport).
    #[allow(clippy::too_many_arguments)]
    fn paint_top_layer(
        top: &[(NodeId, Option<((u8, u8, u8), f32)>)],
        root_inherited: Inherited,
        layout: &LayoutTree,
        font: &Option<&'static Font>,
        font_bold: &Option<&'static Font>,
        surface: &mut [u8],
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        damage_rects: &[(u32, u32, u32, u32)],
    ) {
        for (tid, backdrop) in top {
            if let Some((rgb, a)) = backdrop {
                if walk_mode() != 1 {
                    let alpha = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                    for (i, &(dx, dy, dw, dh)) in damage_rects.iter().enumerate() { // AETHERTEXTCHANGEFOCUSSYNC (SR1261): each pixel blends ONCE per frame — overlapping damage rects double-tinted the overlap
                        for y in dy..(dy + dh).min(height) { let covered: Vec<(u32, u32)> = damage_rects[..i].iter().filter(|r| y >= r.1 && y < r.1 + r.3).map(|r| (r.0, r.0 + r.2)).collect(); // the row spans earlier rects already blended (none for the first rect: no allocation)
                            for x in dx..(dx + dw).min(width) {
                                if !covered.iter().any(|&(a, b)| x >= a && x < b) { blend_px(surface, width, x, y, *rgb, alpha); }
                            }
                        }
                    }
                }
            }
            let mut chain = Vec::new();
            let mut cur = layout.taffy.parent(*tid);
            while let Some(p) = cur {
                chain.push(p);
                cur = layout.taffy.parent(p);
            }
            let mut inh = root_inherited;
            let (mut ax, mut ay) = (0.0f32, 0.0f32);
            for p in chain.iter().rev() {
                if let Ok(l) = layout.taffy.layout(*p) {
                    ax += l.location.x;
                    ay += l.location.y;
                }
                if let Some(dn) = layout.node_map.get(p) {
                    if let Some(el) = dn.as_element() {
                        let spec = layout.paint_map.get(p).cloned().unwrap_or_default();
                        inherit_element(&mut inh, el.name.local.as_ref(), &spec, dn, *p);
                    }
                }
            }
            TOP_PASS.with(|t| t.set(Some(*tid)));
            draw_node(
                *tid, ax, ay, inh, layout, font, font_bold, surface, width, height, sx, sy, damage_rects,
                (0.0, 0.0, width as f32, height as f32),
            );
            TOP_PASS.with(|t| t.set(None));
        }
    }

    if indexed {
        draw_node(
            layout.root_node, 0.0, 0.0, root_inherited, layout, &font, &font_bold, surface, width, height, sx, sy,
            damage_rects, (0.0, 0.0, width as f32, height as f32),
        );
        paint_top_layer(&top, root_inherited, layout, &font, &font_bold, surface, width, height, sx, sy, damage_rects);
        INDEX.with(|x| x.borrow_mut().mode = if index_only { 0 } else { 2 });
        if index_only {
            return;
        }
    }
    draw_node(
        layout.root_node,
        0.0,
        0.0,
        root_inherited,
        layout,
        &font,
        &font_bold,
        surface,
        width,
        height,
        sx,
        sy,
        damage_rects,
        (0.0, 0.0, width as f32, height as f32),
    );
    paint_top_layer(&top, root_inherited, layout, &font, &font_bold, surface, width, height, sx, sy, damage_rects);
    let (painted, skipped) = INDEX.with(|x| {
        let mut x = x.borrow_mut();
        x.mode = 0;
        (x.painted, x.skipped)
    });
    crate::perf::add_painted(painted, skipped);
    // AETHERA11Y (SR119): `:focus-visible` from the keyboard — the ring over everything.
    focusring::paint(layout, surface, width, height, sx, sy, damage_rects);
}

// =================================================================================================
// AETHERMACGPU-ENGINEDAMAGE (LEDGER SR341): the frame's damage on the PRESENTED (device) frame.
// =================================================================================================

/// A damage rect `(x, y, w, h)`.
pub type DamageRect = (u32, u32, u32, u32);

/// What the last presented frame was painted at: the truncated scroll `render_frame` used. The caller (aether-shell's
/// tab, beside its `tetra::SurfaceDamage`) keeps one per surface and hands it to every [`present_damage`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PresentMark {
    scroll: (i32, i32),
}

/// The device-pixel rects of `damages` (the list `AetherEngine::render_frame` returned, CSS px of the viewport) on the
/// frame `present_rgba` makes: the whole device viewport when the viewport scrolled since `mark` (the surface was shifted
/// by `copy_within` and only the exposed band was damaged: every presented pixel moved), when there is no layout (the
/// surface was filled whole), or when `damages` is empty or covers the viewport; else [`device_rects`]. Updates `mark`.
pub fn present_damage(engine: &crate::AetherEngine, damages: &[DamageRect], mark: &mut PresentMark) -> Vec<DamageRect> {
    let scroll = (engine.scroll_x as i32, engine.scroll_y as i32);
    let moved = std::mem::replace(&mut mark.scroll, scroll) != scroll;
    let css = (engine.width, engine.height);
    let device = engine.device_size();
    let covers = damages.iter().any(|&(x, y, w, h)| x == 0 && y == 0 && w >= css.0 && h >= css.1);
    if moved || engine.layout_tree.is_none() || damages.is_empty() || covers {
        return vec![(0, 0, device.0, device.1)];
    }
    device_rects(damages, css, device)
}

/// CSS-surface rects on a `device` frame resampled from the `css` one (`AetherEngine::present_rgba`'s bilinear: a
/// device pixel reads a 2x2 CSS footprint): each rect grown one CSS px on every side, scaled outward (floor / ceil) and
/// clipped to the device; the identity (clipped) when the sizes match. Pure.
pub fn device_rects(rects: &[DamageRect], css: (u32, u32), device: (u32, u32)) -> Vec<DamageRect> {
    let clip = |x0: u32, y0: u32, x1: u32, y1: u32| {
        let (x1, y1) = (x1.min(device.0), y1.min(device.1));
        (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
    };
    if css == device || css.0 == 0 || css.1 == 0 {
        return rects.iter().filter_map(|&(x, y, w, h)| clip(x, y, x.saturating_add(w), y.saturating_add(h))).collect();
    }
    let (sx, sy) = (device.0 as f64 / css.0 as f64, device.1 as f64 / css.1 as f64);
    rects
        .iter()
        .filter_map(|&(x, y, w, h)| {
            let x0 = ((x as f64 - 1.0) * sx).floor().max(0.0) as u32;
            let y0 = ((y as f64 - 1.0) * sy).floor().max(0.0) as u32;
            let x1 = ((x as f64 + w as f64 + 1.0) * sx).ceil().min(device.0 as f64) as u32;
            let y1 = ((y as f64 + h as f64 + 1.0) * sy).ceil().min(device.1 as f64) as u32;
            clip(x0, y0, x1, y1)
        })
        .collect()
}

#[cfg(test)]
mod device_damage_tests {
    use super::{PresentMark, device_rects, present_damage};
    use crate::AetherEngine;

    fn engine(html: &str, device: (u32, u32), zoom: u32) -> AetherEngine {
        let mut e = AetherEngine::new();
        e.set_device_size(device.0, device.1);
        e.set_zoom_pct(zoom);
        e.load_html_styled("file:///page/index.html", html, &[], true);
        let _ = e.render_frame();
        e
    }

    /// Every device pixel `present_rgba` changes when a CSS rect changes lies inside `device_rects` of it.
    fn assert_bilinear_covered(css: (u32, u32), device: (u32, u32), rect: super::DamageRect) {
        let got = device_rects(&[rect], css, device);
        assert_eq!(got.len(), 1);
        let (gx, gy, gw, gh) = got[0];
        let (rx, ry) = (css.0 as f64 / device.0 as f64, css.1 as f64 / device.1 as f64);
        let reads = |d: u32, r: f64, n: u32, lo: u32, len: u32| {
            let f = ((d as f64 + 0.5) * r - 0.5).clamp(0.0, (n - 1) as f64);
            let (a, b) = (f.floor() as u32, (f.floor() as u32 + 1).min(n - 1));
            (lo..lo + len).contains(&a) || (lo..lo + len).contains(&b)
        };
        for y in 0..device.1 {
            for x in 0..device.0 {
                if reads(x, rx, css.0, rect.0, rect.2) && reads(y, ry, css.1, rect.1, rect.3) {
                    assert!(x >= gx && x < gx + gw && y >= gy && y < gy + gh, "device ({x},{y}) outside {:?}", got[0]);
                }
            }
        }
    }

    /// The same sizes map to themselves (clipped to the device).
    #[test]
    fn device_rects_identity_kat() {
        assert_eq!(device_rects(&[(10, 20, 30, 40), (90, 90, 50, 50), (200, 0, 1, 1)], (100, 100), (100, 100)), vec![(10, 20, 30, 40), (90, 90, 10, 10)]);
    }

    /// A style change on ONE element at zoom 150 and at zoom 200 (the page's devicePixelRatio 2: the faces' only scale)
    /// presents as ONE device rect that holds the element's device box and is smaller than the viewport; the CSS->device
    /// numbers are exact; and every device pixel the bilinear resample reads from the rect lies inside it.
    #[test]
    fn damage_device_style_zoom_kat() {
        assert_eq!(device_rects(&[(10, 20, 30, 40)], (400, 300), (600, 450)), vec![(13, 28, 49, 64)]);
        assert_eq!(device_rects(&[(10, 20, 30, 40)], (400, 300), (800, 600)), vec![(18, 38, 64, 84)]);
        assert_bilinear_covered((400, 300), (600, 450), (10, 20, 30, 40));
        assert_bilinear_covered((400, 300), (800, 600), (0, 0, 7, 3));
        assert_bilinear_covered((400, 300), (200, 150), (33, 17, 9, 5));
        let html = r#"<html><body style="margin:0"><div id="a" style="margin:40px;width:60px;height:30px;background:#00f"></div>
            <div style="height:2000px"></div></body></html>"#;
        for (zoom, device) in [(150u32, (600u32, 450u32)), (200, (800, 600))] {
            let mut e = engine(html, device, zoom);
            assert_eq!((e.width, e.height), (400, 300), "zoom {zoom}: the CSS viewport");
            let mut mark = PresentMark::default();
            let a = e.document.as_ref().and_then(|d| crate::dom::a11y::by_id(d, "a")).expect("#a");
            e.damage_node(&a); // the element's box, as a restyle of it damages
            let damages = e.render_frame();
            let got = present_damage(&e, &damages, &mut mark);
            assert_eq!(got.len(), 1, "zoom {zoom}: one rect, got {got:?}");
            let (x, y, w, h) = got[0];
            let z = zoom as f64 / 100.0;
            let (bx0, by0, bx1, by1) = ((40.0 * z) as u32, (40.0 * z) as u32, (100.0 * z) as u32, (70.0 * z) as u32);
            assert!(x <= bx0 && y <= by0 && x + w >= bx1 && y + h >= by1, "zoom {zoom}: {got:?} holds the box");
            assert!((w as u64) * (h as u64) * 4 < device.0 as u64 * device.1 as u64, "zoom {zoom}: {got:?} is small");
        }
    }

    /// A viewport scroll shifts the surface and damages only the exposed band; on the presented frame it is the whole
    /// viewport. The next unscrolled frame is rects again.
    #[test]
    fn damage_device_scroll_kat() {
        let html = r#"<html><body style="margin:0"><div style="height:3000px;background:linear-gradient(red,blue)"></div></body></html>"#;
        let mut e = engine(html, (300, 200), 100);
        let mut mark = PresentMark::default();
        let damages = vec![(0, 0, e.width, e.height)];
        assert_eq!(present_damage(&e, &damages, &mut mark), vec![(0, 0, 300, 200)]);
        e.handle_event(crate::api::events::Event::Scroll(0.0, 40.0));
        let damages = e.render_frame();
        assert_eq!(damages, vec![(0, 160, 300, 40)], "the engine damages the exposed band");
        assert_eq!(present_damage(&e, &damages, &mut mark), vec![(0, 0, 300, 200)], "the presented frame moved whole");
        e.damage_rects.push((5, 6, 7, 8));
        let damages = e.render_frame();
        assert_eq!(present_damage(&e, &damages, &mut mark), vec![(5, 6, 7, 8)], "no scroll since: the rects");
    }

    /// A playing <video>'s next frame damages its box alone: the presented frame uploads only that rect.
    #[test]
    fn damage_device_video_kat() {
        use bandy::SMessage;
        let url = "file:///page/clip.webm";
        let mut e = engine(r#"<html><body style="margin:0"><p>text</p><video src="clip.webm" width="160" height="120"></video></body></html>"#, (640, 480), 100);
        e.on_media_message(&SMessage::MediaOpened {
            url: url.into(),
            duration_ns: 1_000_000_000,
            width: 160,
            height: 120,
            video: "vp8".into(),
            audio: String::new(),
            real_video: true,
            audio_clock: false, info: String::new(),
        });
        let frame = |n: i64| SMessage::MediaFrame { url: url.into(), pts_ns: n * 40_000_000, width: 160, height: 120, rgba: vec![n as u8; 160 * 120 * 4], levels: vec![] };
        e.on_media_message(&frame(0));
        let _ = e.render_frame();
        let mut mark = PresentMark::default();
        let _ = present_damage(&e, &[(0, 0, e.width, e.height)], &mut mark);
        assert!(e.on_media_message(&frame(1)), "a frame repaints");
        let damages = e.render_frame();
        let el = &e.media_elements()[0];
        let (x, y, w, h) = e.box_of(&el.node).expect("video box");
        let video = (x.floor() as u32, y.floor() as u32, w.ceil() as u32, h.ceil() as u32);
        assert_eq!(present_damage(&e, &damages, &mut mark), vec![video], "the overlay rect alone");
    }
}

// =================================================================================================
// AETHERMACGPU-SCROLL (LEDGER SR351): a viewport scroll presented as a copy of the kept frame plus the exposed band.
// =================================================================================================

/// [`present_damage`] with the viewport scroll as a copy-rect: `(rects, Some((0, dy)))` when the presented frame is the
/// kept one moved `dy` device rows (pixel `(x, y)` to `(x, y + dy)`, quartzite `damage::scroll`) plus `rects` (the damaged
/// CSS rects on the device, the exposed band among them): only the truncated `scroll_y` moved since `mark` (by `k`, less
/// than the viewport), a layout and no PDF, a list that is neither empty nor covering, and a device height that is the CSS
/// one times a power of two (zoom 100 / 200 / 400 when the sizes divide), where `present_rgba`'s bilinear is exact under
/// the shift (`fy(d + k z) = fy(d) + k` in f64; the clamped edge rows that move inward lie inside the band's one-CSS-px
/// growth). Every other case is `(present_damage(..), None)`. Updates `mark`.
pub fn present_scroll(engine: &crate::AetherEngine, damages: &[DamageRect], mark: &mut PresentMark) -> (Vec<DamageRect>, Option<(i32, i32)>) {
    let scroll = (engine.scroll_x as i32, engine.scroll_y as i32);
    let k = scroll.1 - mark.scroll.1;
    let css = (engine.width, engine.height);
    let device = engine.device_size();
    let covers = damages.iter().any(|&(x, y, w, h)| x == 0 && y == 0 && w >= css.0 && h >= css.1);
    let z = (css.1 > 0 && device.1 % css.1 == 0).then(|| device.1 / css.1).filter(|z| z.is_power_of_two());
    let pair = scroll.0 == mark.scroll.0 && k != 0 && k.unsigned_abs() < css.1;
    match z {
        Some(z) if pair && engine.layout_tree.is_some() && engine.pdf.is_none() && !damages.is_empty() && !covers => {
            mark.scroll = scroll;
            (device_rects(damages, css, device), Some((0, -k * z as i32)))
        }
        _ => (present_damage(engine, damages, mark), None),
    }
}

/// PDF1's file builder, for the PDF case of `presentrects_style_rect_kat`.
#[cfg(test)]
#[path = "../../../../unaos/libs/web/pdf_core/tests/common/mod.rs"]
#[allow(dead_code)]
mod presentrects_builder;

#[cfg(test)]
mod presentrects_tests {
    use super::presentrects_builder as builder;
    use super::{PresentMark, device_rects, present_damage, present_scroll};
    use crate::AetherEngine;

    fn engine(html: &str, device: (u32, u32), zoom: u32) -> AetherEngine {
        let mut e = AetherEngine::new();
        e.set_device_size(device.0, device.1);
        e.set_zoom_pct(zoom);
        e.load_html_styled("file:///page/index.html", html, &[], true);
        let _ = e.render_frame();
        e
    }

    fn fnv(bytes: impl Iterator<Item = u8>) -> u64 {
        bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
    }

    fn inside(rects: &[super::DamageRect], x: u32, y: u32) -> bool {
        rects.iter().any(|&(rx, ry, rw, rh)| x >= rx && x < rx + rw && y >= ry && y < ry + rh)
    }

    /// A one-element style change at zoom 100, 150 and 200 converts only its rect: written into a poisoned frame, every
    /// pixel outside the rect keeps the poison (the fnv of the rest is unchanged) and every pixel inside equals the whole
    /// `present_rgba`; written into the frame presented before, the result IS the whole new frame. A PDF refuses.
    #[test]
    fn presentrects_style_rect_kat() {
        let html = r#"<html><body style="margin:0"><div id="a" style="margin:40px;width:60px;height:30px;background:#00f"></div>
            <div style="height:2000px"></div></body></html>"#;
        for (zoom, device) in [(100u32, (400u32, 300u32)), (150, (600, 450)), (200, (800, 600))] {
            let mut e = engine(html, device, zoom);
            let mut mark = PresentMark::default();
            let _ = present_damage(&e, &[(0, 0, e.width, e.height)], &mut mark);
            let (_, _, before) = e.present_rgba();
            e.js_engine.as_mut().expect("js").eval_string("document.getElementById('a').style.background = '#f00'").expect("restyle");
            e.tick();
            let _ = e.render_frame();
            // The element's box (what `damage_node` damages for a restyle of it), over the repainted surface.
            let a = e.document.as_ref().and_then(|d| crate::dom::a11y::by_id(d, "a")).expect("#a");
            let (x, y, w, h) = e.box_of(&a).expect("#a box");
            let boxed = (x.floor() as u32, y.floor() as u32, w.ceil() as u32 + 1, h.ceil() as u32 + 1);
            let rects = present_damage(&e, &[boxed], &mut mark);
            let area: u64 = rects.iter().map(|r| r.2 as u64 * r.3 as u64).sum();
            assert!(area * 4 < device.0 as u64 * device.1 as u64, "zoom {zoom}: small rects, got {rects:?}");
            let (w, h, after) = e.present_rgba();
            assert_eq!((w, h), device);
            assert_ne!(before, after, "zoom {zoom}: the restyle changed the frame");
            let mut poisoned = vec![0x5Au8; after.len()];
            assert!(e.present_rects(&mut poisoned, &rects));
            let outside = |f: &[u8]| {
                fnv((0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| !inside(&rects, x, y)).flat_map(|(x, y)| {
                    let o = ((y * w + x) * 4) as usize;
                    f[o..o + 4].to_vec()
                }))
            };
            assert_eq!(outside(&poisoned), outside(&vec![0x5Au8; after.len()]), "zoom {zoom}: the rest untouched");
            for y in 0..h {
                for x in (0..w).filter(|&x| inside(&rects, x, y)) {
                    let o = ((y * w + x) * 4) as usize;
                    assert_eq!(poisoned[o..o + 4], after[o..o + 4], "zoom {zoom}: ({x},{y}) as the whole frame");
                }
            }
            let mut kept = before.clone();
            assert!(e.present_rects(&mut kept, &rects));
            assert_eq!(kept, after, "zoom {zoom}: the kept frame plus the rects is the new frame");
            assert!(!e.present_rects(&mut vec![0u8; 16], &rects), "a frame of another size refuses");
        }
        let mut b = builder::PdfBuilder::new(1);
        b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>")
            .obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 100] >>")
            .obj(3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
            .stream(4, "", b"1 0 0 rg 0 0 200 100 re f");
        let mut e = AetherEngine::new();
        e.set_device_size(300, 200);
        e.load_pdf("https://example.com/a.pdf", b.classic(), true);
        assert!(e.pdf.is_some(), "the PDF opened");
        let mut frame = vec![7u8; 300 * 200 * 4];
        assert!(!e.present_rects(&mut frame, &[(0, 0, 10, 10)]), "a PDF refuses");
        assert!(frame.iter().all(|&b| b == 7), "untouched");
    }

    /// A viewport scroll at zoom 100 and 200 presents as the copy pair `(0, -k z)` plus the exposed band on the device;
    /// at zoom 150 (no exact shift) and after a zoom change it is the whole frame; an unscrolled frame after is rects.
    #[test]
    fn presentrects_scroll_pair_kat() {
        let html = r#"<html><body style="margin:0"><div style="height:3000px;background:linear-gradient(red,blue)"></div></body></html>"#;
        for (zoom, device, dy, band) in [(100u32, (300u32, 200u32), -40, (0, 160, 300, 40)), (200, (600, 400), -80, (0, 318, 600, 82))] {
            let mut e = engine(html, device, zoom);
            assert_eq!((e.width, e.height), (300, 200));
            let mut mark = PresentMark::default();
            assert_eq!(present_scroll(&e, &[(0, 0, 300, 200)], &mut mark), (vec![(0, 0, device.0, device.1)], None));
            e.handle_event(crate::api::events::Event::Scroll(0.0, 40.0));
            let damages = e.render_frame();
            assert_eq!(damages, vec![(0, 160, 300, 40)], "zoom {zoom}: the engine damages the exposed band");
            assert_eq!(device_rects(&damages, (300, 200), device), vec![band]);
            assert_eq!(present_scroll(&e, &damages, &mut mark), (vec![band], Some((0, dy))), "zoom {zoom}: the pair");
            e.damage_rects.push((5, 6, 7, 8));
            let damages = e.render_frame();
            let (rects, scroll) = present_scroll(&e, &damages, &mut mark);
            assert_eq!((rects, scroll), (device_rects(&[(5, 6, 7, 8)], (300, 200), device), None), "zoom {zoom}: no scroll since");
            e.handle_event(crate::api::events::Event::Scroll(0.0, -25.0));
            let damages = e.render_frame();
            assert_eq!(present_scroll(&e, &damages, &mut mark).1, Some((0, 25 * (zoom as i32 / 100))), "zoom {zoom}: up");
        }
        let mut e = engine(html, (450, 300), 150);
        let mut mark = PresentMark::default();
        let _ = present_scroll(&e, &[(0, 0, e.width, e.height)], &mut mark);
        e.handle_event(crate::api::events::Event::Scroll(0.0, 40.0));
        let damages = e.render_frame();
        assert_eq!(present_scroll(&e, &damages, &mut mark), (vec![(0, 0, 450, 300)], None), "zoom 150: whole");
        let mut e = engine(html, (600, 400), 100);
        let mut mark = PresentMark::default();
        let _ = present_scroll(&e, &[(0, 0, e.width, e.height)], &mut mark);
        e.set_zoom_pct(200);
        let damages = e.render_frame();
        assert_eq!(present_scroll(&e, &damages, &mut mark), (vec![(0, 0, 600, 400)], None), "a zoom change: whole");
    }
}

// ---- AETHERIMGALT (LEDGER SR681): a failed img's alt text (named tail block) ------------------------------------

/// AETHERIMGALT (SR681): paints what layout_core's `img_fallback_of` says a failed `<img>` renders, in the element's
/// font, line height and colour, over its content box (cx, cy, cw, ch). InlineAlt: the alt text as the one line
/// `img_alt_extent` measured the box by. BoxedAlt (Chromium's alttext-container: overflow hidden, border-box):
/// with `frame` the 1px solid silver (#c0c0c0) border on the box's edges, its 1px padding, and the text after the
/// 16px broken-image icon's slot (the icon floats left at the padding box's corner; with `icon` its pixels are
/// layout_core's `BROKEN_ICON`, `paint_broken_icon` SR702), so at (cx + 2 + 16, cy + 2); without `frame` the text at (cx, cy). The text clips to the
/// container's padding box met with the running clip. One line, never wrapped (AETHER-IMG-ALT-INLINE-WRAP owed).
#[allow(clippy::too_many_arguments)]
fn paint_img_alt(
    layout: &LayoutTree, node_id: NodeId, box_sx: f32, box_sy: f32, layout_box: &taffy::Layout, inherited: &Inherited,
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let (bord, pad) = (layout_box.border, layout_box.padding);
    let cx = box_sx + bord.left + pad.left;
    let cy = box_sy + bord.top + pad.top;
    let cw = (layout_box.size.width - bord.left - pad.left - bord.right - pad.right).max(0.0);
    let ch = (layout_box.size.height - bord.top - pad.top - bord.bottom - pad.bottom).max(0.0);
    let (text, tx, ty, inset) = match layout_core::img_fallback_of(layout, node_id) {
        layout_core::ImgFallback::None => return,
        layout_core::ImgFallback::InlineAlt(t) => return paint_img_alt_lines(layout, node_id, &t, cx, cy, cw, ch, layout_box, inherited, surface, width, height, damage_rects, clip),
        layout_core::ImgFallback::BoxedAlt { text, frame, icon } => {
            if frame && cw >= 2.0 && ch >= 2.0 {
                let silver = (192, 192, 192);
                fill_rect(cx, cy, cx + cw, cy + 1.0, silver, 255, surface, width, height, damage_rects, clip);
                fill_rect(cx, cy + ch - 1.0, cx + cw, cy + ch, silver, 255, surface, width, height, damage_rects, clip);
                fill_rect(cx, cy + 1.0, cx + 1.0, cy + ch - 1.0, silver, 255, surface, width, height, damage_rects, clip);
                fill_rect(cx + cw - 1.0, cy + 1.0, cx + cw, cy + ch - 1.0, silver, 255, surface, width, height, damage_rects, clip);
            }
            if icon && !inherited.text_hidden { let o = if frame { 0.0 } else { 2.0 }; paint_broken_icon(cx - o, cy - o, cw + 2.0 * o, ch + 2.0 * o, surface, width, height, damage_rects, clip); } // AETHERIMGBROKENICON (SR702): the icon in its slot
            if frame { (text, cx + 2.0 + 16.0, cy + 2.0, 1.0) } else { (text, cx, cy, 0.0) }
        }
    };
    if text.is_empty() || inherited.text_hidden {
        return;
    }
    let text = transform_text(&text, inherited.text_transform);
    let clip = (clip.0.max(cx + inset), clip.1.max(cy + inset), clip.2.min(cx + cw - inset), clip.3.min(cy + ch - inset));
    draw_text(&text, tx, ty, f32::MAX, &inherited.advancer(), inherited.line_height, inherited.color, false, surface, width, height, damage_rects, clip);
}

// ---- AETHERFILECHOSEN (LEDGER SR682): a file input's status from its value, ellipsized to the box (named tail block) ----

/// AETHERFILECHOSEN (SR682): the status text `paint_file_color` draws after a file input's button: layout_core's ONE
/// rule `file_status` over the element's FileList set by script (AETHERFILECHOSENJSFILES SR706: `js::controls::file_names`,
/// one name or `N files` by the list's length, Blink's FileStatusText) else its `multiple` and `value` attributes (one
/// name: Chromium ignores the attribute, the stand-in until a picker feeds it, AETHER-FILEPICKER owed), fitted to
/// `avail` px (the input's content right edge less the status origin) by the render's existing ellipsis,
/// `pdf::thumbs::ellipsize` (whole when it fits, else cut with a trailing `…`).
fn file_status_fit(dom_node: &crate::dom::NodeRef, adv: &Advancer, avail: f32) -> String {
    let (multiple, value) = dom_node
        .as_element()
        .map(|e| {
            let a = e.attributes.borrow();
            (a.get("multiple").is_some(), a.get("value").map(str::to_string))
        })
        .unwrap_or((false, None));
    let names = crate::js::controls::file_names(dom_node); let status = if names.is_empty() { layout_core::file_status(value.as_deref(), multiple, 1) } else { layout_core::file_status(Some(&names[0]), multiple || names.len() > 1, names.len()) };
    crate::pdf::thumbs::ellipsize(adv, &status, avail.max(0.0) as f64).into_owned()
}

// ---- AETHERIMGBROKENICON (LEDGER SR702): the broken-image icon in a boxed alt's slot (named tail block) ----

/// AETHERIMGBROKENICON (SR702): Chromium's broken-image icon for `paint_img_alt`'s BoxedAlt with `icon`: layout_core's
/// ONE description `BROKEN_ICON`, each rect through `fill_rect` (opaque, in order), at the content box (cx, cy, cw, ch)
/// plus 2, 2 (the padding box's corner plus the 1px padding), clipped as the alt text is: the container's padding box
/// (the content box inset 1, overflow hidden) met with the running clip.
#[allow(clippy::too_many_arguments)]
fn paint_broken_icon(
    cx: f32, cy: f32, cw: f32, ch: f32, surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)],
    clip: Clip,
) {
    let clip = (clip.0.max(cx + 1.0), clip.1.max(cy + 1.0), clip.2.min(cx + cw - 1.0), clip.3.min(cy + ch - 1.0));
    let (ox, oy) = (cx + 2.0, cy + 2.0);
    for r in layout_core::BROKEN_ICON {
        let (x0, y0) = (ox + r.x as f32, oy + r.y as f32);
        fill_rect(x0, y0, x0 + r.w as f32, y0 + r.h as f32, r.fill, 255, surface, width, height, damage_rects, clip);
    }
}

// ---- AETHERIMGALTINLINEWRAP (LEDGER SR707): an InlineAlt img's alt text wrapped at its box width (named tail block) ----

/// AETHERIMGALTINLINEWRAP (SR707): `paint_img_alt`'s InlineAlt arm: the alt text, text-transformed, in the element's
/// font, line height and colour, from the content box's origin (cx, cy), broken by `draw_text` (`draw_lines`: the
/// text-leaf painter's `break_lines`) at the width layout_core's `run_pass` measured the img's run into: the UNROUNDED
/// content width + 0.01, the flow text leaf's rule (f32::MAX under `nowrap`, as `measure_text_run`'s white-space 1),
/// so the lines are the ones the box was sized by (`img_alt_cap`: the containing block's width); clipped to the content
/// box met with the running clip.
#[allow(clippy::too_many_arguments)]
fn paint_img_alt_lines(
    layout: &LayoutTree, node_id: NodeId, text: &str, cx: f32, cy: f32, cw: f32, ch: f32, layout_box: &taffy::Layout,
    inherited: &Inherited, surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    if text.is_empty() || inherited.text_hidden {
        return;
    }
    let text = transform_text(text, inherited.text_transform);
    let (bord, pad) = (layout_box.border, layout_box.padding);
    let edges = bord.left + pad.left + bord.right + pad.right;
    let wrap_w = (layout.taffy.unrounded_layout(node_id).size.width.max(layout_box.size.width) - edges).max(0.0) + 0.01;
    let max_w = if inherited.nowrap { f32::MAX } else { wrap_w.max(1.0) }; paint_broken_icon((if layout_core::is_rtl(layout, node_id) { cx + cw - layout_core::INLINE_ICON_ADVANCE } else { cx }) - 2.0, cy - 2.0, 20.0, 20.0, surface, width, height, damage_rects, clip);
    let clip = (clip.0.max(cx), clip.1.max(cy), clip.2.min(cx + cw), clip.3.min(cy + ch));
    draw_text_from(&text, cx, cy, max_w, layout_core::INLINE_ICON_ADVANCE, layout_core::is_rtl(layout, node_id), &inherited.advancer(), inherited.line_height, inherited.color, surface, width, height, damage_rects, clip);
}

// ---- AETHERIMGALTINLINEICON (LEDGER SR726): an InlineAlt img's text after the broken-image icon (named tail block) ----

/// AETHERIMGALTINLINEICON (SR726): `draw_text` with the breaker's `start_x`: `text` broken by `fonts::lines::break_lines_from`
/// at `max_width` as if its first line already held `start_x` px (layout_core's `img_alt_measure` sized the InlineAlt box
/// with the same start, `INLINE_ICON_ADVANCE`, the icon `paint_img_alt_lines` draws at the box's origin), the first line
/// drawn at (x + start_x, y) and line i at (x, y + i x the line height), each through `draw_text` as `draw_lines` draws
/// its lines. AETHERIMGALTINLINEICONFLOAT (SR779): the first `layout_core::icon_indents(line height)` lines all break
/// beside the icon (the measure's count); `rtl` (the icon floats right) keeps their x and only shortens them.
#[allow(clippy::too_many_arguments)]
fn draw_text_from(
    text: &str, x: f32, y: f32, max_width: f32, start_x: f32, rtl: bool, adv: &Advancer, line_height_mult: f32, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let Some(font) = crate::fonts::face(&adv.sel) else { return };
    let line_height = crate::fonts::line_height(font, adv.size, line_height_mult);
    let n = layout_core::icon_indents(line_height); let lines = crate::fonts::lines::break_lines_from(adv, text, &crate::fonts::lines::TextMode::default(), max_width, start_x, n, false);
    for (i, line) in lines.iter().enumerate() {
        let lx = if i < n && !rtl { x + start_x } else { x };
        draw_text(&line.text, lx, y + i as f32 * line_height, f32::MAX, adv, line_height_mult, color, false, surface, width, height, damage_rects, clip);
    }
}

// ---- AETHERFONTVARIANTSMALLCAPS (LEDGER SR800): the painters draw a small-caps run as the pieces it is measured in (named tail block) ----

/// AETHERFONTVARIANTSMALLCAPS (SR800): `draw_shaped` of a small-caps run: each of `Advancer::small_caps_pieces` (a
/// lowercase segment uppercased at `SMALL_CAPS_SCALE` of the size, the rest at full size) drawn left to right, the pen
/// advanced by the piece's own `str` — the widths `Advancer::str` gave layout. Returns the advance drawn.
#[allow(clippy::too_many_arguments)]
fn small_caps_shaped(
    text: &str, adv: &Advancer, origin_x: f32, baseline_y: f32, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) -> f32 {
    let mut pen = 0.0f32;
    for (t, a) in adv.small_caps_pieces(text) {
        pen += draw_shaped(&t, &a, origin_x + pen, baseline_y, color, surface, width, height, damage_rects, clip);
    }
    pen
}

/// AETHERFONTVARIANTSMALLCAPS (SR800): `draw_text_shadows` of a small-caps run, piece by piece at the pens
/// [`small_caps_shaped`] draws them at.
#[allow(clippy::too_many_arguments)]
fn small_caps_shadows(
    text: &str, adv: &Advancer, origin_x: f32, baseline_y: f32, shadows: &[effects::Shadow],
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let mut pen = 0.0f32;
    for (t, a) in adv.small_caps_pieces(text) {
        draw_text_shadows(&t, &a, origin_x + pen, baseline_y, shadows, surface, width, height, damage_rects, clip);
        pen += a.str(&t);
    }
}

// ---- AETHERCSSOMINHERITEDRESTREPORT (LEDGER SR842): the list-style tag road, one fn for render and the report (named tail block) ----

/// AETHERCSSOMINHERITEDRESTREPORT (SR842): the list-style-type code an element takes (html.css: `ul` disc, circle one level
/// down, square deeper; `ol` decimal; SR831: an explicit inherit skips the tag road), then its own declared value; lifted
/// verbatim from `inherit_element` so `css::computed_report` reads the value the painter draws.
pub(crate) fn list_style_of(tag: &str, inherited: u8, spec: &crate::layout::PaintStyle, dom_node: &crate::dom::NodeRef) -> u8 {
    let mut list_style = inherited;
    match layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_LIST_STYLE, "", |_| tag) {
        "ul" | "menu" | "dir" => {
            let depth = dom_node
                .ancestors()
                .filter(|a| a.as_element().is_some_and(|e| matches!(e.name.local.as_ref(), "ul" | "ol" | "menu" | "dir")))
                .count();
            list_style = [1, 2, 3][depth.min(2)];
        }
        "ol" => list_style = 4,
        _ => {}
    }
    if let Some(ls) = spec.list_style {
        list_style = ls;
    }
    list_style
}

// ---- AETHERCSSCONTROLUACOLOR (LEDGER SR1001): the form controls' UA colour is black, not the parent's (named tail block) ----

/// AETHERCSSCONTROLUACOLOR (SR1001): the tags whose UA colour is ButtonText / FieldText (black in the light scheme), not
/// inherited from the parent: Chromium's html.css `input, textarea, select, button`. The tag default of
/// `inherit_element`'s and `css::computed_report`'s colour roads; `color: inherit` / `unset` (the INHERIT_COLOR bit)
/// still take the parent.
pub(crate) fn control_tag(tag: &str) -> bool {
    matches!(tag, "button" | "input" | "select" | "textarea")
}

// ---- AETHERCSSTEXTDECORATIONCOLOR (LEDGER SR1018): the decoration colour rides the Inherited underline road (named tail block) ----

/// AETHERCSSTEXTDECORATIONCOLOR (SR1018): the decoration colour beside the inherited underline / line-through flags. An
/// element that decorates on its own (the a / u tag, or a specified `text-decoration` line) paints its decoration in its
/// own currentcolor, so the inherited colour resets to None (the run's text ink); then its `text-decoration-color` writes
/// (`Some(None)` = currentcolor = None). A descendant that sets neither keeps its ancestor's colour, so the ancestor's
/// decoration paints through the descendant's text in the ancestor's `text-decoration-color`.
/// AETHERCSSTEXTDECORATIONPROPAGATEINK (SR1053): css-text-decor-3 §2.1 / §2.3: currentcolor resolves HERE, at the
/// decorating box, to its own `color` (inherit_element calls this after its colour write), so a descendant's text keeps
/// the decorating box's ink; None now means only "no decorating ancestor" (draw_decorations' run-ink fallback).
/// AETHERDECOPERLINEINK (SR1210): css-text-decor-3 §2.1: decorations PROPAGATE, each box's lines with its own colour,
/// style and thickness. A box decorates when it has a line of its own (the UA underline unless an author `none`, an
/// author line, the UA strike of s / del / strike); it appends `parent` (the chain before `inherit_element`'s line
/// writes) to `deco_outer` and keeps ONLY its own bits as the current entry, so `<s>` under a red underline strikes in
/// its own ink and a nested underline stacks. A box with no line of its own (`text-decoration: none`, a bare
/// `text-decoration-color` / -style / -thickness) changes no entry. A control starts an empty chain (SR1058's reset).
fn deco_ink(inherited: &mut Inherited, parent: Deco, tag: &str, ua: Option<u8>, spec: &crate::layout::PaintStyle) {
    let parent = if deco_chain_restarts(tag, spec) { Deco::default() } else { parent }; inherited.deco_outer = parent.outer;
    let (ou, ol, oo) = ((ua.is_some() && spec.underline != Some(false)) || spec.underline == Some(true), spec.line_through.unwrap_or_else(|| crate::layout::default_line_through(tag, false)), spec.overline == Some(true));
    let own = ou || ol || oo; if own {
        deco_outer_push(&mut inherited.deco_outer, parent); inherited.underline = ou; inherited.line_through = ol; inherited.overline = oo;
        inherited.deco_color = None; inherited.deco_alpha = 1.0; inherited.deco_style = ua.unwrap_or(0); inherited.deco_thick = None; // SR1116: ul_offset is inherited (css-text-decor-4 §2.6): kept at a decorating box
    }
    if let Some(o) = spec.underline_offset { inherited.ul_offset = o; } if let Some(p) = spec.underline_position { inherited.ul_pos = p; } if own {
        if let Some(s) = spec.decoration_style { inherited.deco_style = s; } if let Some(t) = spec.decoration_thickness { inherited.deco_thick = t; } if let Some(c) = spec.decoration_color {
            inherited.deco_color = c; inherited.deco_alpha = spec.deco_alpha.unwrap_or(1.0);
        }
    }
    if own && inherited.deco_color.is_none() { inherited.deco_color = Some(inherited.color); inherited.deco_alpha = inherited.color_alpha; }
}

// ---- AETHERCSSOMUNICODEBIDI (LEDGER SR1008): the unicode-bidi tag road and the paint-time override (named tail block) ----

/// AETHERCSSOMUNICODEBIDI (SR1008): the `unicode-bidi` code an element takes (`layout_core::css::unicode_bidi_code`'s codes):
/// its own declared value, else Blink's UA defaults: html.css `bdo { unicode-bidi: isolate-override }` (4), `bdi, output
/// { unicode-bidi: isolate }` (2), and the `dir` presentation attribute on any other element (HTMLElement::
/// CollectStyleForPresentationAttribute: isolate, `dir=auto` on pre / textarea plaintext 5); else normal (0). Not
/// inherited. ONE fn for the painter (`inherit_element`) and `css::computed_report`. AETHERBIDIPLAINTEXT (SR1160): the road
/// moved to `layout_core::unicode_bidi_tag` so layout pass 1 reads it too.
pub(crate) fn unicode_bidi_of(tag: &str, spec: &crate::layout::PaintStyle, dom_node: &crate::dom::NodeRef) -> u8 {
    layout_core::unicode_bidi_tag(tag, spec.unicode_bidi, dom_node)
}

/// AETHERCSSOMUNICODEBIDI (SR1008): the override in effect inside an element (0 none, 1 LRO, 2 RLO; the shaper's
/// `Advancer::with_bidi_override`): bidi-override / isolate-override (3 / 4) override in the element's own direction;
/// embed / isolate / plaintext (1 / 2 / 5) open a new embedding whose override status is neutral (UAX #9 X2-X5); normal
/// (0) keeps the parent's.
fn bidi_override_of(parent: u8, rtl: bool, ub: u8) -> u8 {
    match ub {
        3 | 4 => if rtl { 2 } else { 1 },
        1 | 2 | 5 => 0,
        _ => parent,
    }
}

// ---- AETHERCSSWIDECOLORCONTROLSDARK (LEDGER SR1031): the UA control colours and the canvas under color-scheme: dark (named tail block) ----

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): a control's UA colours under its resolved `color-scheme` when that is dark
/// (`layout_core::scheme_dark`), written into the paint walk's `spec` once so every later read (the background road,
/// the label / value / caret / chevron ink) takes them: a push button whose background is still the UA face
/// (`BUTTON_FACE`, the test AETHER.ELF's paint.rs makes; not a currentColor carrier) takes the dark face; a text field /
/// textarea / select with no background takes the dark Field; a control with no `color` and no explicit inherit takes
/// the dark ButtonText / FieldText. An author background or colour is a Some that is not the UA face: it wins. The
/// light scheme writes nothing (the light road unchanged).
fn ua_scheme_spec(spec: &mut crate::layout::PaintStyle, dom_node: &crate::dom::NodeRef, scheme: Option<u8>) {
    if !layout_core::scheme_dark(scheme) {
        return;
    }
    let Some(kind) = crate::layout::control_kind(dom_node) else { return };
    let ua = layout_core::ua_colours(scheme);
    match kind {
        crate::layout::Control::Button => {
            if spec.background == Some(layout_core::BUTTON_FACE) && spec.currentcolor & layout_core::paint::CC_BG == 0 {
                spec.background = Some(ua.face);
            }
        }
        crate::layout::Control::Field | crate::layout::Control::Textarea | crate::layout::Control::Select => {
            if spec.background.is_none() {
                spec.background = Some(ua.field);
            }
        }
        _ => {}
    }
    if spec.color.is_none() && !spec.inherits(layout_core::paint::INHERIT_COLOR) {
        spec.color = Some(ua.ink);
    }
}

/// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the canvas when neither the root nor body paints a background: the dark
/// Canvas (#121212) when the ROOT element's `color-scheme` is dark (css-color-adjust-1 §2.1), else None (the caller's
/// light white stands). `html` is `canvas_background`'s own `find("html")`.
fn ua_canvas(layout: &LayoutTree, html: Option<NodeId>) -> Option<(u8, u8, u8)> {
    let scheme = html.and_then(|i| layout.paint_map.get(&i)).and_then(|p| p.color_scheme);
    layout_core::scheme_dark(scheme).then(|| layout_core::ua_colours(scheme).canvas)
}

// ---- AETHERCSSTEXTDECORATIONSTYLETHICKNESS (LEDGER SR1038): the decoration line's style as rects for draw_decorations (named tail block) ----

/// AETHERCSSTEXTDECORATIONSTYLETHICKNESS (SR1038): the rects `(x0, x1, top, height)` one decoration line of `style`
/// (`PaintStyle::decoration_style`) and thickness `t` paints from `x0` to `x1` with its solid row at `top`; the one
/// dispatch `draw_decorations` fills through its `hline`. Geometry RECALLED from Chromium, not measured
/// (AETHER-CSS-TEXT-DECORATION-GEOMETRY-MEASURE owed): double = two lines of t a gap t apart; dotted = t on, t off;
/// dashed = 3t on 2t off below 3px, 2t on t off from 3px (StrokeData's dash ratios as recalled); wavy = [`wavy_path`].
fn deco_rects(style: u8, x0: f32, x1: f32, top: f32, t: f32) -> Vec<(f32, f32, f32, f32)> {
    let u = t.round().max(1.0);
    match style {
        1 => vec![(x0, x1, top, t), (x0, x1, top + 2.0 * u, t)],
        2 => dashes(x0, x1, u, u).into_iter().map(|(a, b)| (a, b, top, t)).collect(),
        3 if u < 3.0 => dashes(x0, x1, 3.0 * u, 2.0 * u).into_iter().map(|(a, b)| (a, b, top, t)).collect(),
        3 => dashes(x0, x1, 2.0 * u, u).into_iter().map(|(a, b)| (a, b, top, t)).collect(),
        4 => wavy_path(x0, x1, top, t),
        _ => vec![(x0, x1, top, t)],
    }
}

/// AETHERCSSTEXTDECORATIONSTYLETHICKNESS (SR1038): the `on`-long spans from `x0` every `on + off` up to `x1` (the last
/// span clipped at `x1`); dotted and dashed decoration lines.
fn dashes(x0: f32, x1: f32, on: f32, off: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let (on, period) = (on.max(1.0), (on + off).max(2.0));
    let mut a = x0;
    while a < x1 {
        out.push((a, (a + on).min(x1)));
        a += period;
    }
    out
}

/// AETHERCSSTEXTDECORATIONSTYLETHICKNESS (SR1038): a wavy decoration line as 1-px-wide rects: a sine about the solid
/// row's centre (`y + t / 2`) of half-amplitude t and wavelength 4t (t clamped to 1px; RECALLED, not measured), each
/// column spanning from the previous column's sample to its own plus the stroke `t`, so a steep slope stays joined.
/// No new raster primitive: `draw_decorations` fills the rects through its `hline`.
fn wavy_path(x0: f32, x1: f32, y: f32, t: f32) -> Vec<(f32, f32, f32, f32)> {
    let w = t.max(1.0);
    let (amp, period, centre) = (w, 4.0 * w, y + t / 2.0);
    let at = |x: f32| centre + amp * (core::f32::consts::TAU * (x - x0) / period).sin();
    let mut out = Vec::new();
    let mut prev = at(x0);
    let mut x = x0.floor();
    while x < x1 {
        let cur = at(x + 0.5);
        let (lo, hi) = (prev.min(cur), prev.max(cur));
        out.push((x.max(x0), (x + 1.0).min(x1), lo - t / 2.0, hi - lo + t));
        prev = cur;
        x += 1.0;
    }
    out
}

// ---- AETHERCSSTEXTUNDERLINEOFFSET (LEDGER SR1045): the underline's top from text-underline-position / -offset (named tail block) ----

/// AETHERCSSTEXTUNDERLINEOFFSET (SR1045): the top row of the underline `draw_decorations` paints for `deco` at
/// `baseline`, used thickness `t`. The base is `text-underline-position`: `under` (2) sits below the face's descent
/// (`fonts::line_metrics`, whole px) by `t`, clear of g / j / p / y; auto and from-font (the face's post table is not
/// consulted, as `fonts::decoration_metrics` documents: AETHER-CSS-TEXT-UNDERLINE-POSITION-FROM-FONT owed) are the auto
/// gap `m.underline_offset`. A set `text-underline-offset` replaces the auto gap and counts from the baseline (SR1290, measured in Chromium 158; was recalled:
/// AETHER-CSS-TEXT-UNDERLINE-GEOMETRY-MEASURE owed); auto adds nothing.
fn underline_top(face: &Font, size: f32, deco: &Deco, baseline: f32, m: &crate::fonts::DecoMetrics, t: f32) -> f32 {
    let base = if deco.ul_pos == 2 { baseline + crate::fonts::line_metrics(face, size).1 + t } else if deco.ul_offset.is_some() { baseline } else { baseline + deco.thickness.map_or(m.underline_offset, |t| (t / 2.0).ceil().max(1.0)) }; // SR1290: Chromium 158: a set offset is from the baseline; an explicit thickness sets the auto gap
    base + deco.ul_offset.unwrap_or(0.0)
}

// ---- AETHERCSSCARETCOLOR (LEDGER SR1040): caret-color rides the Inherited road to the text control's caret (named tail block) ----

/// AETHERCSSCARETCOLOR (SR1040): `caret-color` is inherited with no tag road: an element's own `caret_color` writes the
/// inherited one (`Some(None)` = auto = None, the control's ink at paint); unspecified (or `inherit`, whose bit cleared
/// the field) keeps the parent's.
fn caret_inherit(inherited: &mut Inherited, spec: &crate::layout::PaintStyle) {
    if let Some(c) = spec.caret_color {
        inherited.caret_color = c;
    }
}

/// AETHERCSSCARETCOLOR (SR1040): the focused text control's caret colour and alpha: `auto` (None) paints the control's
/// text ink `ink` opaque; a colour paints with its alpha; `transparent` (alpha 0) paints no caret (None).
fn caret_ink(inherited: &Inherited, ink: (u8, u8, u8)) -> Option<((u8, u8, u8), u8)> {
    match inherited.caret_color {
        None => Some((ink, 255)),
        Some((_, _, _, 0)) => None,
        Some((r, g, b, a)) => Some(((r, g, b), a)),
    }
}

// ---- AETHERCSSCOLORALPHAZEROONEROAD (LEDGER SR1126): the text colour's alpha rides Inherited to the glyph pixel road (named tail block) ----

thread_local! {
    /// AETHERCSSCOLORALPHAZEROONEROAD (SR1126): the element text ink's alpha (255 opaque), scoped by [`with_ink_alpha`]
    /// around the two element-text draws (a scoped thread-local on the FOCUS / TOP_PASS precedent, in place of a
    /// parameter threaded through `draw_shaped`'s five callers); every other `draw_shaped` caller paints opaque.
    static INK_ALPHA: std::cell::Cell<u8> = const { std::cell::Cell::new(255) };
}

/// AETHERCSSCOLORALPHAZEROONEROAD (SR1126): runs `f` with the text ink at `alpha` (0..=1), then restores the previous.
fn with_ink_alpha<R>(alpha: f32, f: impl FnOnce() -> R) -> R {
    let k = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let prev = INK_ALPHA.with(|c| c.replace(k));
    let r = f();
    INK_ALPHA.with(|c| c.set(prev));
    r
}

/// AETHERCSSCOLORALPHAZEROONEROAD (SR1126): one glyph coverage `a` (already through the ink's pre-blend) times the
/// scoped ink alpha: the ONE multiply at the glyph pixel road (text shadows paint from their own mask, untouched, as
/// Chromium: `color: transparent` text keeps its shadow).
fn ink_alpha_scale(a: u8) -> u8 {
    let k = INK_ALPHA.with(|c| c.get());
    if k == 255 {
        return a;
    }
    ((a as u16 * k as u16 + 127) / 255) as u8
}

/// AETHERCSSCOLORALPHAZEROONEROAD (SR1126): the inherited text colour's alpha, the ONE rule both walkers (this file's
/// `inherit_element` and `css::computed_report`) call: an element's own `color` brings its alpha (css-color-4 §4: the
/// pair moves together, so `color: red` under a half-alpha parent is opaque); no own colour inherits the parent's
/// (`inherit` / `unset` / `currentcolor` cleared the pair), except the a / control / html tag roads, which are opaque.
pub(crate) fn color_alpha_of(spec: &crate::layout::PaintStyle, tag: &str, parent: f32) -> f32 {
    if spec.color.is_some() {
        return spec.color_alpha.unwrap_or(1.0);
    }
    layout_core::paint::or_tag(Some(spec), layout_core::paint::INHERIT_COLOR, parent, |a| if tag == "a" || control_tag(tag) || tag == "html" { 1.0 } else { a })
}

// ---- AETHERCSSBORDERCORNERDIAGONAL (LEDGER SR1147): two-colour frames take the shape painter's diagonal corners (named tail block) ----

/// AETHERCSSBORDERCORNERDIAGONAL (SR1147): true when two ADJACENT painted sides differ in (colour, alpha), so the corner
/// between them must split on the diagonal (css-backgrounds-3 §4) and the frame goes to boxpaint; a one-colour frame keeps
/// the plain rects. A side absent or of width 0 (after the `border-width` override) is not compared; every invisible
/// (alpha 0) side compares equal to every other; width differences alone never trigger (their join is invisible).
fn sides_differ(spec: &crate::layout::PaintStyle, sides: [Option<(f32, (u8, u8, u8))>; 4], ink_alpha: f32) -> bool {
    let key = |i: usize| {
        let (w, c) = sides[i]?;
        let w = spec.border_width.and_then(|ws| ws[i]).unwrap_or(w);
        let a = layout_core::css::border_side_alpha_ink(spec, i, ink_alpha);
        (w > 0.0).then_some(if a > 0.0 { Some((c, a)) } else { None })
    };
    (0..4).any(|i| matches!((key(i), key((i + 1) % 4)), (Some(p), Some(q)) if p != q))
}

// ---- AETHERCSSTEXTDECORATIONCOLORALPHA (LEDGER SR1148): the decoration line composites at its colour's alpha (named tail block) ----

/// AETHERCSSTEXTDECORATIONCOLORALPHA (SR1148): the line's alpha (0..=255): a resolved decoration colour brings its own
/// (`Deco::alpha`: a declared colour's, or the decorating box's ink alpha frozen by `deco_ink`; never multiplied by the run's
/// ink, so a propagated line keeps the decorating box's alpha); the run-ink fallback (no colour) is the run's ink alpha.
fn deco_line_alpha(deco: &Deco) -> u8 {
    if deco.color.is_some() {
        return (deco.alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    INK_ALPHA.with(|c| c.get())
}

/// AETHERCSSTEXTDECORATIONCOLORALPHA (SR1148): one decoration pixel at alpha `k`: opaque through [`put_px`] (byte-identical
/// to before), nothing at 0, else [`blend_px`].
fn deco_px(surface: &mut [u8], width: u32, x: u32, y: u32, color: (u8, u8, u8), k: u8) {
    match k {
        255 => put_px(surface, width, x, y, color),
        0 => {}
        _ => blend_px(surface, width, x, y, color, k),
    }
}

// ---- AETHERPAINTINDEXTEXTSHADOW (LEDGER SR1150): a text shadow's ink is its mask rect, the one the painter allocates (named tail block) ----

/// AETHERPAINTINDEXTEXTSHADOW (SR1150): the coverage mask rect (x0, y0, w, h) of one text-shadow layer of a run `lw`
/// wide at `size` — the box `draw_text_shadows` allocates around the run's ink, grown by the blur's reach and shifted
/// by the offset. The painter writes no pixel outside it, so it is also the layer's painted extent.
fn text_shadow_mask(lw: f32, size: f32, origin_x: f32, baseline_y: f32, sh: &effects::Shadow) -> (i32, i32, i32, i32) {
    let sigma = (sh.blur / 2.0).max(0.0);
    let pad = (sigma * 3.0).ceil() as i32 + 1;
    let x0 = (origin_x + sh.dx).floor() as i32 - pad - 2;
    let y0 = (baseline_y + sh.dy - size * 1.5).floor() as i32 - pad;
    let mw = (lw + size).ceil() as i32 + 2 * pad + 4;
    let mh = (size * 2.5).ceil() as i32 + 2 * pad;
    (x0, y0, mw, mh)
}

/// AETHERPAINTINDEXTEXTSHADOW (SR1150): the screen rect one shadow layer of `text` can touch, through the same dispatch
/// as `draw_text_shadows`: a small-caps run piece by piece at the pens [`small_caps_shadows`] paints them at.
fn text_shadow_extent(text: &str, adv: &Advancer, origin_x: f32, baseline_y: f32, sh: &effects::Shadow) -> Ink {
    if adv.small_caps != 0 {
        let (mut pen, mut r) = (0.0f32, INK_NONE);
        for (t, a) in adv.small_caps_pieces(text) {
            r = ink_union(r, text_shadow_extent(&t, &a, origin_x + pen, baseline_y, sh));
            pen += a.str(&t);
        }
        return r;
    }
    let (x0, y0, mw, mh) = text_shadow_mask(adv.str(text), adv.size, origin_x, baseline_y, sh);
    (x0 as f32, y0 as f32, (x0 + mw) as f32, (y0 + mh) as f32)
}

/// AETHERPAINTINDEXTEXTSHADOW (SR1150): a text fragment's ink with its shadows: its own rect `run` and every layer's
/// extent (the index walk's term in place of the unbounded ink).
fn text_shadows_ink(run: Ink, text: &str, adv: &Advancer, ox: f32, by: f32, shadows: &[effects::Shadow]) -> Ink {
    shadows.iter().fold(run, |r, sh| ink_union(r, text_shadow_extent(text, adv, ox, by, sh)))
}

// ---- AETHERPAINTINDEXNONIFCTEXT (LEDGER SR1153): a text run outside an IFC is bounded by the lines draw_lines breaks it into (named tail block) ----

/// AETHERPAINTINDEXNONIFCTEXT (SR1153): the ink of a text run outside an inline formatting context — `draw_lines`'s
/// sibling: the same face, ascent and line height and the SAME `break_lines(adv, text, mode, max_width)` call, with the
/// inputs the paint twin builds for `draw_lines` (the index walk runs the twin, which only computes until the draw).
/// Each line's rect takes the IFC road's slack (its line box, 3 em above the baseline, 2 em below, 2 em and the
/// spacing either side: glyph overhang and decorations), unioned with SR1150's shadow extents for that line.
#[allow(clippy::too_many_arguments)]
fn text_lines_ink(
    text: &str,
    origin_x: f32,
    origin_y: f32,
    max_width: f32,
    adv: &Advancer,
    line_height_mult: f32,
    mode: &crate::fonts::lines::TextMode,
    shadows: &[effects::Shadow],
) -> Ink {
    let Some(font) = crate::fonts::face(&adv.sel) else { return INK_NONE };
    let size = adv.size;
    let ascent = crate::fonts::baseline_offset(font, size, line_height_mult);
    let line_height = crate::fonts::line_height(font, size, line_height_mult);
    let m = 2.0 * size + 4.0 + mode.letter_spacing.abs() + mode.word_spacing.abs();
    crate::fonts::lines::break_lines(adv, text, mode, max_width).iter().enumerate().fold(INK_NONE, |r, (i, line)| {
        let top = origin_y + i as f32 * line_height;
        let by = top + ascent;
        let run = (origin_x - m, top.min(by - 3.0 * size) - 4.0, origin_x + line.width + m, (top + line_height).max(by + 2.0 * size) + 4.0);
        ink_union(r, text_shadows_ink(run, &line.text, adv, origin_x, by, shadows))
    })
}

// ---- AETHERSTICKYNESTEDSCROLLER (LEDGER SR1152): a sticky box holds against its nearest scrollport (named tail block) ----

/// AETHERSTICKYNESTEDSCROLLER (SR1152) / AETHERSCROLLSTATESTUCKNESTED (SR1155): the scrollport a `position: sticky`
/// box holds against (left, top, right, bottom) and its containing block (left, top, right, bottom), in
/// `placed_origin`'s own space. The rule (which ancestor, which box, the containing block and its extension to the
/// scroller's scrollable overflow) is layout_core's ONE `scroll::sticky_scrollport`, in document space; this is the
/// adapter. The walk's space is document space plus `d = abs - content_shift(P) - box_origin(P)` (`abs` carries an
/// outer sticky box's hold, `box_origin` does not; with no outer hold d is 0), so the containing block and an inner
/// scroller's port move by `d`, while the viewport port (`(sx, sy, sx + vw, sy + vh)`) is absolute and does not.
#[allow(clippy::too_many_arguments)]
fn sticky_scrollport(
    layout: &LayoutTree,
    node_id: NodeId,
    abs_x: f32,
    abs_y: f32,
    width: u32,
    height: u32,
    sx: i32,
    sy: i32,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    use layout_core::scroll::{box_origin, content_shift, sticky_scroller};
    let vs = (sx as f32, sy as f32);
    let d = match layout.taffy.parent(node_id).and_then(|p| Some((box_origin(layout, p, vs)?, content_shift(layout, p)))) {
        Some(((bx, by), (shx, shy))) => (abs_x - shx - bx, abs_y - shy - by),
        None => (0.0, 0.0),
    };
    let held = sticky_scroller(layout, node_id).map_or((0.0, 0.0), |s| layout_core::scroll::sticky_shift(layout, s, vs, (width as f32, height as f32))); // AETHERSTICKYOUTERHOLD (SR1167): an inner scroller's port moves by the scroller's OWN painted shift, not the parent's outer hold
    let (pl, pt, pr, pb, cl, ct, cr, cb) = layout_core::scroll::sticky_scrollport(layout, node_id, vs, (width as f32, height as f32));
    (pl + held.0, pt + held.1, pr + held.0, pb + held.1, cl + d.0, ct + d.1, cr + d.0, cb + d.1)
}

// ---- AETHEROUTLINECURRENTCOLORUA (LEDGER SR1131): one UA colour table and the render's inherited state at a box (named tail block) ----

/// AETHEROUTLINECURRENTCOLORUA (SR1131): the UA tag colour an element without a declared or inherited `color` takes (html.css):
/// a link's (0, 0, 238), a control's ButtonText / FieldText (AETHERCSSCONTROLUACOLOR SR1001), html's CanvasText, both from
/// the resolved scheme's UA row (SR1031); anything else keeps `inherited`. Read by `inherit_element` and computed_report.
pub(crate) fn ua_color(tag: &str, inherited: (u8, u8, u8), scheme: Option<u8>) -> (u8, u8, u8) {
    match tag {
        "a" => (0, 0, 238), // UA default link blue
        _ if control_tag(tag) => layout_core::ua_colours(scheme).ink,
        "html" => layout_core::ua_colours(scheme).canvastext,
        _ => inherited,
    }
}

/// AETHEROUTLINECURRENTCOLORUA (SR1131): the inherited state the painter carries at `id`: `root_inherited` and
/// `inherit_element` along the box tree's path from the root (lifted from `control_advancer`). Its `color` is an outline's
/// and a canvas background's currentcolor (focusring `current_color`).
fn inherited_at(layout: &LayoutTree, id: NodeId) -> Inherited {
    let mut path = vec![id];
    let mut n = layout.taffy.parent(id);
    while let Some(p) = n {
        path.push(p);
        n = layout.taffy.parent(p);
    }
    let mut inh = root_inherited();
    for p in path.into_iter().rev() {
        if let Some(dn) = layout.node_map.get(&p) {
            if let Some(el) = dn.as_element() {
                let spec = layout.paint_map.get(&p).cloned().unwrap_or_default();
                inherit_element(&mut inh, el.name.local.as_ref(), &spec, dn, p);
            }
        }
    }
    inh
}

// ---- AETHERUACOLORONETABLESCHEME (LEDGER SR1138): ONE color-scheme inherit rule for the render and computed_report (named tail block) ----

/// AETHERUACOLORONETABLESCHEME (SR1138): an element's resolved `color-scheme` bits: its own `PaintStyle::color_scheme`
/// (`normal` is Some(0), the light reset), else the parent's (`inherit` clears the field through INHERIT_COLOR_SCHEME,
/// so it takes this road too); None at the root is light. Lifted from `inherit_element`; computed_report calls it on its
/// walk before the colour, so the color column reads `ua_color` at the same scheme the render paints with.
pub(crate) fn scheme_of(spec: &crate::layout::PaintStyle, parent: Option<u8>) -> Option<u8> {
    spec.color_scheme.or(parent)
}

// ---- AETHERPAINTINDEXFILTEREXTENT (LEDGER SR1158): a filter group's finite ink (named tail block) ----

/// The index walk opens a group (`draw_node_body`'s group road): a plain filter (no transform, no clip-path) whose
/// list has a computable reach (`layout_core::effects::filter_extent`) adds no ink now — its subtree ink is grown at
/// [`filter_ink_close`] — and marks the call's own ink unbounded, so `relayout_damage` keeps the viewport for a box
/// that changed inside the group (the group re-filters it: its pixels spread by the reach). Anything else adds the
/// unbounded ink as before. True for the bounded road.
fn filter_ink_open(plain: bool, filter: Option<&str>, cx: &layout_core::effects::FilterCx) -> bool {
    let bounded = plain && filter.is_some_and(|f| layout_core::effects::filter_extent(f, cx, 0.0, 0.0, 0.0, 0.0).is_some());
    if !bounded {
        ink_add(INK_ALL);
        return false;
    }
    INDEX.with(|x| {
        if let Some(o) = x.borrow_mut().open.last_mut() {
            o.1 = true;
        };
    });
    true
}

/// The group's subtree is walked: on the bounded road its subtree ink (the open call's, own and descendants') becomes
/// that ink through the filter list; an empty ink stays empty (a group that draws nothing paints nothing).
fn filter_ink_close(bounded: bool, filter: Option<&str>, cx: &layout_core::effects::FilterCx) {
    let Some(f) = filter.filter(|_| bounded) else { return };
    INDEX.with(|x| {
        let mut x = x.borrow_mut();
        if let Some(top) = x.stack.last_mut() {
            if top.0 < top.2 && top.1 < top.3 {
                *top = layout_core::effects::filter_extent(f, cx, top.0, top.1, top.2, top.3).unwrap_or(INK_ALL);
            }
        }
    });
}

// ---- AETHERSCROLLDAMAGEUNSTUCKEXACT (LEDGER SR1162): a sticky holder damages only what the scroll blit got wrong (named tail block) ----

/// AETHERSCROLLDAMAGEUNSTUCKEXACT (SR1162): the damage a blitted scroll from `old_sy` to `new_sy` owes the sticky holder
/// `id`, whose last-frame subtree ink the blit moved to `ghost`. The index recorded the walk origin the painter handed
/// the box (`BoxSnap::abs`); `placed_origin` (the painter's own fn, its sticky arm and `sticky_scrollport` included)
/// places the box from it at both scrolls. The blit moved the box with the flow, so its new screen place is the ghost
/// moved by the change of its placed origin: none (unstuck at both: zero hold, or held at the same page place) owes no
/// damage; else the ghost and the ghost moved by it, one hull when they meet. None — the caller keeps SR1139's hull —
/// when `snap` is not the frame at (`sx`, `old_sy`) and this size (a horizontal scroll included), the box was not on
/// it, or a fixed / sticky ancestor moves its walk origin with the scroll (owed AETHER-STICKY-OUTER-HOLD).
#[allow(clippy::too_many_arguments)]
pub(crate) fn sticky_blit_damage(
    layout: &LayoutTree,
    snap: &FrameSnap,
    id: NodeId,
    ghost: Ink,
    width: u32,
    height: u32,
    sx: i32,
    old_sy: i32,
    new_sy: i32,
) -> Option<Vec<Ink>> {
    if snap.scroll != (sx, old_sy) || snap.size != (width, height) {
        return None;
    }
    let b = snap.boxes.get(&id)?;
    let lb = b.layout.as_ref()?;
    let mut up = layout.taffy.parent(id);
    while let Some(a) = up {
        if matches!(layout.paint_map.get(&a).and_then(|p| p.position_kind), Some(3 | 4)) {
            return None;
        }
        up = layout.taffy.parent(a);
    }
    let old = placed_origin(layout, id, b.abs.0, b.abs.1, lb, width, height, sx, old_sy);
    let new = placed_origin(layout, id, b.abs.0, b.abs.1, lb, width, height, sx, new_sy);
    let (dx, dy) = (new.0 - old.0, new.1 - old.1);
    if dx == 0.0 && dy == 0.0 {
        return Some(Vec::new());
    }
    let moved = (ghost.0 + dx, ghost.1 + dy, ghost.2 + dx, ghost.3 + dy);
    if moved.0 < ghost.2 && ghost.0 < moved.2 && moved.1 < ghost.3 && ghost.1 < moved.3 {
        Some(vec![ink_union(ghost, moved)])
    } else {
        Some(vec![ghost, moved])
    }
}

// ---- AETHERRTLFIELDCARET (LEDGER SR1202): ONE x-mapping for a single-line field's caret / selection / click (named tail block) ----

/// AETHERRTLFIELDCARET (SR1202): the run a single-line field paints for its value `real`: one bullet per character for a
/// password (the caret, the selection and the click map over the bullets, never over the real text), else the value.
fn field_run(real: &str, password: bool) -> String {
    if password { "\u{2022}".repeat(real.chars().count()) } else { real.to_string() }
}

/// AETHERRTLFIELDCARET (SR1202): the byte of [`field_run`] that real byte `i` (clamped) maps to.
fn field_run_byte(real: &str, password: bool, i: usize) -> usize {
    let i = i.min(real.len());
    if password { real[..i].chars().count() * '\u{2022}'.len_utf8() } else { i }
}

/// AETHERRTLFIELDCARET (SR1202): where a single-line field's run starts, SR1199's rule lifted: an rtl field whose run
/// (`run_w` wide) fits starts at the content box's right edge, every other run at its left (there is no field scroll).
pub(crate) fn field_run_left(rtl: bool, run_w: f32, content_x: f32, content_w: f32) -> f32 {
    if rtl && run_w <= content_w { content_x + content_w - run_w } else { content_x }
}

/// AETHERRTLFIELDCARET (SR1202): the x of the caret before byte `i` of a single-line field's value `real`, its run painted
/// with the pen at `tx`. Ltr: `tx` plus the logical prefix's width, exactly as before. Rtl: from the painter's own
/// placement (`Advancer::place`, visual order) and the run's resolved bidi levels: the LEADING edge of the cluster holding
/// the first character at or after `i` (an rtl character's right edge, an ltr one's left edge); at the end, the trailing
/// edge of the last character. At a bidi run boundary the downstream character's edge wins (affinity owed).
pub(crate) fn field_x(adv: &Advancer, real: &str, password: bool, i: usize, tx: f32) -> f32 {
    let i = i.min(real.len());
    if adv.dir != font_core::bidi::Direction::Rtl {
        let prefix = if password { "\u{2022}".repeat(real[..i].chars().count()) } else { real[..i].to_string() };
        return tx + adv.str(&prefix);
    }
    let run = field_run(real, password);
    tx + field_rtl_edge(adv, &run, field_run_byte(real, password, i))
}

/// AETHERRTLFIELDCARET (SR1202): each cluster of `run` as placed by the painter: (cluster byte, left pen x, right pen x),
/// in visual order of its first glyph.
fn field_clusters(adv: &Advancer, run: &str) -> Vec<(usize, f32, f32)> {
    let mut out: Vec<(usize, f32, f32)> = Vec::new();
    for (g, x, _) in adv.place(run) {
        let pen = x - g.dx * adv.size;
        let hi = pen + g.adv * adv.size;
        if let Some(c) = out.iter_mut().find(|c| c.0 == g.cluster) {
            c.1 = c.1.min(pen);
            c.2 = c.2.max(hi);
        } else {
            out.push((g.cluster, pen, hi));
        }
    }
    out
}

/// AETHERRTLFIELDCARET (SR1202): the bidi level of the character holding byte `b` of `run` in an rtl field: font_core's
/// UAX #9 resolution at paragraph level 1 (after L1, the analysis the shaper reorders by); `unicode-bidi: bidi-override`
/// forces every character to the override's direction (LRO even, RLO odd), as `shape_override` does.
fn field_level(adv: &Advancer, run: &str, b: usize) -> u8 {
    match adv.ovr {
        1 => return 2,
        2 => return 1,
        _ => {}
    }
    let info = font_core::bidi::BidiInfo::new(run, font_core::bidi::Direction::Rtl);
    let lv = info.line_levels(0, info.chars.len());
    let k = info.offsets.partition_point(|&o| o <= b).saturating_sub(1);
    lv.get(k).copied().unwrap_or(1)
}

/// AETHERRTLFIELDCARET (SR1202): the caret x before run byte `j` relative to the run's pen (see [`field_x`]).
fn field_rtl_edge(adv: &Advancer, run: &str, j: usize) -> f32 {
    let cl = field_clusters(adv, run);
    if j < run.len() {
        if let Some(&(c, lo, hi)) = cl.iter().filter(|c| c.0 >= j).min_by_key(|c| c.0) {
            return if field_level(adv, run, c) % 2 == 1 { hi } else { lo };
        }
    }
    match cl.iter().max_by_key(|c| c.0) {
        Some(&(c, lo, hi)) => {
            if field_level(adv, run, c) % 2 == 1 { lo } else { hi }
        }
        None => 0.0,
    }
}

/// AETHERRTLFIELDCARET (SR1202): the selection [a, b) of a single-line field as screen x spans. Ltr: the one span between
/// the two carets, exactly as before. Rtl: the visual spans of the glyphs whose cluster lies in the selection, glyphs
/// adjacent in visual order merged (one span per visual run; `fill_rect` tiles them with no double blend).
pub(crate) fn field_sel_spans(adv: &Advancer, real: &str, password: bool, a: usize, b: usize, tx: f32) -> Vec<(f32, f32)> {
    if adv.dir != font_core::bidi::Direction::Rtl {
        return vec![(field_x(adv, real, password, a, tx), field_x(adv, real, password, b, tx))];
    }
    let run = field_run(real, password);
    let (ja, jb) = (field_run_byte(real, password, a), field_run_byte(real, password, b));
    let mut spans: Vec<(f32, f32)> = Vec::new();
    let mut prev = false;
    for (g, x, _) in adv.place(&run) {
        let sel = g.cluster >= ja && g.cluster < jb;
        if sel {
            let pen = x - g.dx * adv.size;
            let hi = pen + g.adv * adv.size;
            match spans.last_mut() {
                Some(s) if prev => {
                    s.0 = s.0.min(pen);
                    s.1 = s.1.max(hi);
                }
                _ => spans.push((pen, hi)),
            }
        }
        prev = sel;
    }
    spans.into_iter().map(|(l, h)| (tx + l, tx + h)).collect()
}

/// AETHERRTLFIELDCARET (SR1202): the inverse of [`field_x`]: the grapheme boundary of `real` (or its end) whose caret x is
/// nearest `x`, the first on a tie (the rule `caret_from_point` always had).
pub(crate) fn field_caret_at(adv: &Advancer, real: &str, password: bool, x: f32, tx: f32) -> usize {
    let mut best = (f32::INFINITY, real.len());
    let bounds = font_core::grapheme::clusters(real).into_iter().map(|(a, _)| a).chain(std::iter::once(real.len()));
    for b in bounds {
        let d = (field_x(adv, real, password, b, tx) - x).abs();
        if d < best.0 {
            best = (d, b);
        }
    }
    best.1
}

/// AETHERRTLFIELDCARET (SR1202): the caret byte of single-line field `node` nearest `lx` (px from its content box's left):
/// the run start rebuilt from the same taffy box and rule the painter uses, then [`field_caret_at`]. None when the node has
/// no box.
pub fn field_caret_from_point(layout: &LayoutTree, node: &crate::dom::NodeRef, adv: &Advancer, value: &str, password: bool, lx: f32) -> Option<usize> {
    let id = layout.node_map.iter().find(|(_, n)| *n == node).map(|(id, _)| *id)?;
    let l = layout.taffy.layout(id).ok()?;
    let content_w = (l.size.width.max(0.0) - (l.padding.left + l.border.left) - (l.padding.right + l.border.right)).max(0.0);
    let run_w = measure_text_width(&field_run(value, password), adv);
    let tx = field_run_left(adv.dir == font_core::bidi::Direction::Rtl, run_w, 0.0, content_w);
    Some(field_caret_at(adv, value, password, lx, tx))
}

// ---- AETHERBIDIPLAINTEXTPERLINESHAPE (LEDGER SR1205): a plaintext paragraph's glyph runs are ordered by its own direction (named tail block) ----

/// AETHERBIDIPLAINTEXTPERLINESHAPE (SR1205): UAX #9 P2/P3 per paragraph under `unicode-bidi: plaintext` (css-writing-modes-3
/// §2.4.2): the text frag at `baseline` in `ifc` is shaped (bidi-ordered) with its line's paragraph direction, which
/// layout_core stamps in `InlineLayout::line_rtl` from SR1183's `plaintext_align`, instead of the block's. Only a frag whose
/// node shares the IFC root's direction (`own_rtl == root_rtl`) takes it: a span with its own `dir` / `direction` keeps it
/// (AETHER-BIDI-PLAINTEXT-AUTHOR-ISOLATE owed). Any other IFC has no `line_rtl`: `adv` unchanged. Widths are layout's
/// (its measurer is untouched); caret x, hit and highlights follow through the TextBox that records this advancer.
fn plaintext_line_adv(adv: Advancer, ifc: &layout_core::inline::InlineLayout, baseline: f32, own_rtl: bool, root_rtl: bool) -> Advancer {
    match crate::selection::line_of(ifc, baseline).and_then(|(li, _, _)| ifc.line_rtl.get(li)) {
        Some(&rtl) if own_rtl == root_rtl => adv.with_dir(rtl),
        _ => adv,
    }
}

// ---- AETHERDECOPERLINEINK (LEDGER SR1210): each decorating box's own line entry, ancestors' entries stacked (named tail block) ----

/// AETHERDECOPERLINEINK (SR1210): how many ANCESTOR decoration entries a run carries inline beside its own (`Deco`'s fields):
/// four decorating boxes in one chain; a fifth box's parent entry is not kept (AETHER-DECO-CHAIN-DEPTH owed). Fixed and
/// `Copy`, so a frag's `Deco` costs no heap.
const DECO_OUTER_CAP: usize = 3;

/// AETHERDECOPERLINEINK (SR1210): one decorating box's lines as css-text-decor-3 §2.1 propagates them: its own bits, its
/// used colour (currentcolor resolved at THAT box by `deco_ink`), alpha, style, thickness and underline placement.
#[derive(Clone, Copy, Default)]
struct DecoLine {
    underline: bool, line_through: bool, overline: bool, color: Option<(u8, u8, u8)>, alpha: f32, style: u8, thickness: Option<f32>, ul_offset: Option<f32>, ul_pos: u8,
}

/// AETHERDECOPERLINEINK (SR1210): the ancestors' entries a run's text draws under its innermost box's own (`Deco`'s
/// fields), outermost first; `n` of `e` are live.
#[derive(Clone, Copy, Default)]
struct DecoOuter {
    n: u8,
    e: [DecoLine; DECO_OUTER_CAP],
}

impl Deco {
    /// AETHERDECOPERLINEINK (SR1210): this run's innermost entry, without its ancestors.
    fn line(&self) -> DecoLine {
        DecoLine { underline: self.underline, line_through: self.line_through, overline: self.overline, color: self.color, alpha: self.alpha, style: self.style, thickness: self.thickness, ul_offset: self.ul_offset, ul_pos: self.ul_pos }
    }
}

impl DecoLine {
    /// AETHERDECOPERLINEINK (SR1210): the entry as a `Deco` with no ancestors (what `draw_decorations` paints).
    fn deco(&self) -> Deco {
        Deco { underline: self.underline, line_through: self.line_through, overline: self.overline, color: self.color, alpha: self.alpha, style: self.style, thickness: self.thickness, ul_offset: self.ul_offset, ul_pos: self.ul_pos, outer: DecoOuter::default() }
    }
}

/// AETHERDECOPERLINEINK (SR1210): a decorating box appends its parent's innermost entry (`parent`, read before
/// `inherit_element`'s writes) to the chain its descendants draw; a parent with no line adds nothing; a full chain keeps
/// its outer entries.
fn deco_outer_push(outer: &mut DecoOuter, parent: Deco) {
    if (parent.underline || parent.line_through || parent.overline) && (outer.n as usize) < DECO_OUTER_CAP {
        outer.e[outer.n as usize] = parent.line();
        outer.n += 1;
    }
}

/// AETHERDECOPERLINEINK (SR1210): the `Deco` a run under `i` paints: the innermost decorating box's entry from the
/// inherited fields and the ancestors' entries (the one builder both text paint sites use).
fn deco_now(i: &Inherited) -> Deco {
    Deco { underline: i.underline, line_through: i.line_through, overline: i.overline, color: i.deco_color, alpha: i.deco_alpha, style: i.deco_style, thickness: i.deco_thick, ul_offset: i.ul_offset, ul_pos: i.ul_pos, outer: i.deco_outer }
}

/// AETHERDECOPERLINEINK (SR1210): the ancestors' lines of one painted span, outermost first, each through the one
/// painter `draw_decorations` with its own colour, style, thickness and placement (the entries carry no ancestors, so
/// this is one level deep); `draw_decorations` then paints the run's own entry over them.
#[allow(clippy::too_many_arguments)]
fn draw_deco_outer(
    face: &Font, size: f32, outer: &DecoOuter, x0: f32, x1: f32, baseline: f32, color: (u8, u8, u8),
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    for l in &outer.e[..outer.n as usize] {
        draw_decorations(face, size, l.deco(), x0, x1, baseline, color, surface, width, height, damage_rects, clip);
    }
}

// ---- AETHERRTLTEXTAREAALIGN (LEDGER SR1206): an rtl textarea's rows take SR1202's field mapping at each row's own run start (named tail block) ----

/// AETHERRTLTEXTAREAALIGN (SR1206): one visual row of a textarea's value: the value byte its '\n' paragraph starts at, the
/// row's start inside that paragraph's tab-expanded text, and the row as `fonts::lines::break_lines` breaks and paints it.
struct TaRow {
    para: usize,
    off: usize,
    line: crate::fonts::lines::Line,
}

/// AETHERRTLTEXTAREAALIGN (SR1206): the textarea's visual rows, the ONE breaker an rtl textarea's paint, caret, selection
/// and click all read: per '\n' paragraph `break_lines` (pre-wrap), an empty paragraph one empty row (as `textarea_caret`
/// counts it).
fn textarea_rows(text: &str, adv: &Advancer, max_w: f32, mode: &crate::fonts::lines::TextMode) -> Vec<TaRow> {
    let mut out = Vec::new();
    let mut para = 0;
    for p in text.split('\n') {
        let ls = if p.is_empty() { Vec::new() } else { crate::fonts::lines::break_lines(adv, p, mode, max_w) };
        if ls.is_empty() {
            out.push(TaRow { para, off: 0, line: crate::fonts::lines::Line { text: String::new(), width: 0.0 } });
        }
        let mut off = 0;
        for line in ls {
            let n = line.text.len();
            out.push(TaRow { para, off, line });
            off += n;
        }
        para += p.len() + 1;
    }
    out
}

/// AETHERRTLTEXTAREAALIGN (SR1206): the byte length of paragraph prefix `src` as `break_lines` expands it (a tab to the
/// next 8-column stop in spaces, '\r' dropped): a value byte's offset in its paragraph's rows.
pub(crate) fn textarea_expanded_len(src: &str) -> usize {
    let (mut col, mut n) = (0usize, 0usize);
    for c in src.chars() {
        if c == '\t' {
            let k = 8 - col % 8;
            col += k;
            n += k;
        } else if c != '\r' {
            col += 1;
            n += c.len_utf8();
        }
    }
    n
}

/// AETHERRTLTEXTAREAALIGN (SR1206): the inverse of [`textarea_expanded_len`]: the first char boundary of paragraph `para`
/// whose expanded offset reaches `exp` (the paragraph's end past it).
pub(crate) fn textarea_src_byte(para: &str, exp: usize) -> usize {
    para.char_indices().map(|(b, _)| b).chain(std::iter::once(para.len())).find(|&b| textarea_expanded_len(&para[..b]) >= exp).unwrap_or(para.len())
}

/// AETHERRTLTEXTAREAALIGN (SR1206): (row index, row-local byte) of value byte `idx`: the row of idx's paragraph holding it;
/// a byte on a soft-wrap boundary stays at the END of the row before (`textarea_caret`'s rule). AETHERTEXTAREAWRAPAFFINITY (SR1213):
/// that is the `up` (upstream) reading; downstream (`!up`) a boundary byte is the next row's start.
fn textarea_row_of(rows: &[TaRow], text: &str, idx: usize, up: bool) -> (usize, usize) {
    let idx = idx.min(text.len());
    let para = text[..idx].rfind('\n').map(|p| p + 1).unwrap_or(0);
    let exp = textarea_expanded_len(&text[para..idx]);
    let Some(first) = rows.iter().position(|r| r.para == para) else { return (rows.len().saturating_sub(1), 0) };
    let mut k = first;
    while rows.get(k + 1).is_some_and(|r| r.para == para && (r.off < exp || (!up && r.off == exp))) {
        k += 1;
    }
    (k, exp.saturating_sub(rows[k].off).min(rows[k].line.text.len()))
}

/// AETHERRTLTEXTAREAALIGN (SR1206): THE per-row run start of an rtl textarea (px from the content box's left): SR1202's
/// `field_run_left` over the row's painted width (`break_lines`' width, spaces kept; a trailing pre-wrap space at a soft
/// wrap counts, no hang).
fn textarea_row_left(line: &crate::fonts::lines::Line, content_w: f32) -> f32 {
    field_run_left(true, line.width, 0.0, content_w)
}

/// AETHERRTLTEXTAREAALIGN (SR1206): paints an rtl textarea's value: each row through the unchanged `draw_lines` at its own
/// run start, row `r` at `content_y + r * lh`.
#[allow(clippy::too_many_arguments)]
fn draw_textarea_rtl(
    text: &str, content_x: f32, content_y: f32, content_w: f32, max_w: f32, adv: &Advancer, lh: f32, color: (u8, u8, u8),
    mode: &crate::fonts::lines::TextMode, surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    for (r, row) in textarea_rows(text, adv, max_w, mode).iter().enumerate() {
        let x = content_x + textarea_row_left(&row.line, content_w);
        draw_lines(&row.line.text, x, content_y + r as f32 * lh, f32::MAX, adv, 0.0, color, mode, Deco::default(), &[], surface, width, height, damage_rects, clip);
    }
}

/// AETHERRTLTEXTAREAALIGN (SR1206): an rtl textarea's caret before byte `idx`: (row, x from the content box's left), the
/// row's SR1202 `field_x` at that row's run start. AETHERTEXTAREAWRAPCLICK (SR1209): ltr too, its run start 0.
fn textarea_row_caret(text: &str, idx: usize, adv: &Advancer, max_w: f32, mode: &crate::fonts::lines::TextMode, content_w: f32, up: bool) -> (usize, f32) {
    let rows = textarea_rows(text, adv, max_w, mode);
    let (k, j) = textarea_row_of(&rows, text, idx, up);
    match rows.get(k) {
        Some(r) => (k, field_x(adv, &r.line.text, false, j, if adv.dir == font_core::bidi::Direction::Rtl { textarea_row_left(&r.line, content_w) } else { 0.0 })),
        None => (0, 0.0),
    }
}

/// AETHERRTLTEXTAREAALIGN (SR1206): an rtl textarea's selection [a, b): per row it covers, SR1202's `field_sel_spans` on the
/// row's part at its run start; a row the selection runs past also fills its line-end band (content left to the row's
/// start), the rtl image of the ltr band to the content's right edge.
#[allow(clippy::too_many_arguments)]
fn textarea_rtl_sel(
    text: &str, a: usize, b: usize, adv: &Advancer, max_w: f32, mode: &crate::fonts::lines::TextMode, content_x: f32, content_y: f32,
    content_w: f32, lh: f32, surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let rows = textarea_rows(text, adv, max_w, mode);
    let ((la, ja), (lb, jb)) = (textarea_row_of(&rows, text, a, true), textarea_row_of(&rows, text, b, true));
    for (l, r) in rows.iter().enumerate().take(lb + 1).skip(la) {
        let (ra, rb) = (if l == la { ja } else { 0 }, if l == lb { jb } else { r.line.text.len() });
        let left = content_x + textarea_row_left(&r.line, content_w);
        let y0 = content_y + l as f32 * lh;
        for (x0, x1) in field_sel_spans(adv, &r.line.text, false, ra, rb, left) {
            fill_rect(x0, y0, x1, y0 + lh, SELECTION_BG, SELECTION_ALPHA, surface, width, height, damage_rects, clip);
        }
        if l < lb {
            fill_rect(content_x, y0, left, y0 + lh, SELECTION_BG, SELECTION_ALPHA, surface, width, height, damage_rects, clip);
        }
    }
}

/// AETHERRTLTEXTAREAALIGN (SR1206): the caret byte of an rtl textarea `node` nearest `lx` (px from its content box's left) on
/// VISUAL row `row` (clamped to the last): the same rows and run start the painter uses, then SR1202's `field_caret_at`,
/// mapped back to a value byte. AETHERTEXTAREAWRAPCLICK (SR1209): an ltr textarea the same, its run start 0. None with no box.
pub fn textarea_caret_from_point(layout: &LayoutTree, node: &crate::dom::NodeRef, adv: &Advancer, value: &str, lx: f32, row: usize) -> Option<usize> {
    let content_w = textarea_content_w(layout, node)?;
    let mode = crate::fonts::lines::TextMode { white_space: 3, ..Default::default() };
    let rows = textarea_rows(value, adv, content_w.max(1.0), &mode);
    let r = rows.get(row).or(rows.last())?;
    let j = field_caret_at(adv, &r.line.text, false, lx, if adv.dir == font_core::bidi::Direction::Rtl { textarea_row_left(&r.line, content_w) } else { 0.0 });
    let para = &value[r.para..crate::forms::edit::line_end(value, r.para)];
    Some(r.para + textarea_src_byte(para, r.off + j))
}

// ---- AETHERTEXTAREAWRAPCLICK (LEDGER SR1209): an ltr textarea's click, caret, selection and Up / Down read SR1206's visual rows (named tail block) ----

/// AETHERTEXTAREAWRAPCLICK (SR1209): textarea `node`'s content-box width from its taffy box (border box minus padding and
/// border), the width its rows break at. None with no box.
fn textarea_content_w(layout: &LayoutTree, node: &crate::dom::NodeRef) -> Option<f32> {
    let id = layout.node_map.iter().find(|(_, n)| *n == node).map(|(id, _)| *id)?;
    let l = layout.taffy.layout(id).ok()?;
    Some((l.size.width.max(0.0) - (l.padding.left + l.border.left) - (l.padding.right + l.border.right)).max(0.0))
}

/// AETHERTEXTAREAWRAPCLICK (SR1209): ArrowUp / ArrowDown in textarea `node` (either direction): the caret byte on the VISUAL
/// row above / below `caret`'s (SR1206's `textarea_rows` / `textarea_row_of`) nearest the caret's own x (`textarea_row_caret`),
/// through `textarea_caret_from_point`; above the first row 0, below the last row the value's end. A byte landing on a
/// soft-wrap boundary takes the affinity of the row it landed on (AETHERTEXTAREAWRAPAFFINITY, SR1213: was a step one boundary
/// on); x is the goal x `goal` when kept. (byte, upstream, goal x); None with no box.
#[allow(clippy::too_many_arguments)]
pub fn textarea_caret_vertical(layout: &LayoutTree, node: &crate::dom::NodeRef, adv: &Advancer, value: &str, caret: usize, down: bool, up: bool, goal: Option<f32>) -> Option<(usize, bool, Option<f32>)> {
    let content_w = textarea_content_w(layout, node)?;
    let mode = crate::fonts::lines::TextMode { white_space: 3, ..Default::default() };
    let rows = textarea_rows(value, adv, content_w.max(1.0), &mode);
    let (k, x) = textarea_row_caret(value, caret, adv, content_w.max(1.0), &mode, content_w, up);
    let x = goal.unwrap_or(x);
    if !down && k == 0 {
        return Some((0, false, Some(x)));
    }
    if down && k + 1 >= rows.len() {
        return Some((value.len(), false, Some(x)));
    }
    let t = if down { k + 1 } else { k - 1 };
    let at = textarea_caret_from_point(layout, node, adv, value, x, t)?;
    Some((at, textarea_row_of(&rows, value, at, false).0 > t, Some(x)))
}

// ---- AETHERTEXTAREAWRAPAFFINITY (LEDGER SR1213): a wrapped textarea's caret carries affinity and a goal x; Home / End by visual row (named tail block) ----

/// AETHERTEXTAREAWRAPAFFINITY (SR1213): a textarea's visual caret key `k` (Up / Down / Home / End; Ctrl+Home / End stay
/// forms::edit's) from `caret` at affinity `up`: Up / Down through [`textarea_caret_vertical`] (goal x kept); Home / End to
/// the caret row's start (downstream) / end (upstream), goal cleared. (byte, upstream, goal x); None with no box.
#[allow(clippy::too_many_arguments)]
pub fn textarea_caret_key(layout: &LayoutTree, node: &crate::dom::NodeRef, adv: &Advancer, value: &str, caret: usize, up: bool, goal: Option<f32>, k: crate::forms::edit::Key) -> Option<(usize, bool, Option<f32>)> {
    use crate::forms::edit::Key;
    if matches!(k, Key::Up | Key::Down) {
        return textarea_caret_vertical(layout, node, adv, value, caret, k == Key::Down, up, goal);
    }
    let content_w = textarea_content_w(layout, node)?;
    let rows = textarea_rows(value, adv, content_w.max(1.0), &crate::fonts::lines::TextMode { white_space: 3, ..Default::default() });
    let r = rows.get(textarea_row_of(&rows, value, caret, up).0)?;
    let end = k == Key::End;
    let para = &value[r.para..crate::forms::edit::line_end(value, r.para)];
    Some((r.para + textarea_src_byte(para, r.off + if end { r.line.text.len() } else { 0 }), end, None))
}

/// AETHERTEXTAREAWRAPAFFINITY (SR1213): the affinity a click on visual row `row` (clamped to the last) that placed byte `at`
/// gives it: upstream iff `at` read downstream lies on a LATER row (a click past a wrapped row's end); false with no box.
pub fn textarea_upstream_at(layout: &LayoutTree, node: &crate::dom::NodeRef, adv: &Advancer, value: &str, at: usize, row: usize) -> bool {
    let Some(content_w) = textarea_content_w(layout, node) else { return false };
    let rows = textarea_rows(value, adv, content_w.max(1.0), &crate::fonts::lines::TextMode { white_space: 3, ..Default::default() });
    textarea_row_of(&rows, value, at, false).0 > row.min(rows.len().saturating_sub(1))
}

// ---- AETHERDECOPROPAGATIONATOMIC (LEDGER SR1212): the decoration chain restarts at atomic inlines, floats and abspos (named tail block) ----

/// AETHERDECOPROPAGATIONATOMIC (SR1212): css-text-decor-3 §2.1: decorations are NOT propagated to floating or absolutely
/// positioned descendants, nor to the contents of atomic inline-level descendants (inline-block, inline-flex / grid /
/// table; a control). At such a box the painter's chain restarts empty (SR1058's control reset, both halves:
/// `inherit_element`'s flags and `deco_ink`'s ancestors' entries); the box's OWN text-decoration still decorates its
/// content. Reads only the facts `PaintStyle` carries (the same ones `layout_core`'s `establishes_bfc` reads); a
/// relative / sticky box and a block-level child still receive the line.
fn deco_chain_restarts(tag: &str, spec: &crate::layout::PaintStyle) -> bool {
    control_tag(tag) || spec.display_kind == Some(2) || spec.float.is_some_and(|f| f != 0) || matches!(spec.position_kind, Some(2 | 3))
}

// ---- AETHERPAINTINDEXPERENGINE (LEDGER SR1231): the paint index and text boxes follow the engine installed in js::PAGE (named tail block) ----

/// AETHERPAINTINDEXPERENGINE (SR1231): a document's paint index and text boxes while another document's are resident,
/// keyed by `layout::doc_key`, with a Weak on its arena (the allocation stays, so the key names no other document while
/// the entry lives; a dead arena's entry is swept at the next switch).
type ParkedIndex = (usize, std::rc::Weak<std::cell::RefCell<html_core::Document>>, PaintIndex, Vec<TextBox>);

thread_local! {
    static INDEX_DOCS: std::cell::RefCell<Vec<ParkedIndex>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whose state INDEX / TEXT_BOXES hold now (key 0: no document's yet).
    static INDEX_RESIDENT: std::cell::RefCell<(usize, std::rc::Weak<std::cell::RefCell<html_core::Document>>)> = std::cell::RefCell::new((0, std::rc::Weak::new()));
}

/// AETHERPAINTINDEXPERENGINE (SR1231): makes INDEX / TEXT_BOXES the state of the document js::PAGE holds (the engine
/// `js::scope` installed, SR1204). Only on a change of document: the resident state is parked under its key, dead
/// documents' entries go, and the installed document's comes back (empty when it has none). A single engine never
/// swaps (its key is constant after its load). No document in js::PAGE (a bare tree painted headless) or PAGE borrowed:
/// a no-op, the resident state is used as it is. Called only where no INDEX / TEXT_BOXES borrow is held.
fn index_install() {
    let Some(doc) = crate::js::PAGE.with(|p| p.try_borrow().ok().and_then(|p| p.doc.clone())) else { return };
    let Some(k) = crate::layout::doc_key(&doc) else { return };
    let (cur, cur_w) = INDEX_RESIDENT.with(|r| r.borrow().clone());
    if k == cur {
        return;
    }
    INDEX_RESIDENT.with(|r| *r.borrow_mut() = (k, std::rc::Rc::downgrade(doc.arena())));
    if cur == 0 {
        return; // no document's state yet: it becomes this document's
    }
    INDEX_DOCS.with(|d| {
        let mut d = d.borrow_mut();
        d.push((cur, cur_w, INDEX.with(|x| std::mem::take(&mut *x.borrow_mut())), TEXT_BOXES.with(|t| std::mem::take(&mut *t.borrow_mut()))));
        d.retain(|e| e.1.strong_count() > 0);
        let back = d.iter().position(|e| e.0 == k).map(|i| d.swap_remove(i));
        let (ix, tb) = back.map(|e| (e.2, e.3)).unwrap_or_default();
        INDEX.with(|x| *x.borrow_mut() = ix);
        TEXT_BOXES.with(|t| *t.borrow_mut() = tb);
    });
}

/// AETHERPAINTINDEXPERENGINE (SR1231): the keys of the parked documents (the sweep tests' reader).
#[cfg(test)]
pub(crate) fn paint_index_docs() -> Vec<usize> {
    INDEX_DOCS.with(|d| d.borrow().iter().map(|e| e.0).collect())
}

// ---- AETHERIMGOBJECTFITGRADIENTGEOM (LEDGER SR1265): img object-fit through media::object_fit_rect; gradient layers sized / positioned / tiled by resolve_bg_geometry (named tail block) ----

/// AETHERIMGOBJECTFITGRADIENTGEOM (SR1265): CSS Images 3 §5.5 for `<img>` (`<picture>`, an image input): a non-fill
/// `object-fit` paints the image at its concrete object size (`media::object_fit_rect`, the media painter's one fit
/// computation) placed by `object-position` (`resolve_bg_geometry`'s position half: keywords, %, lengths) in the CONTENT
/// box and clipped to it. False for `fill` / unset: the caller keeps today's stretched border-box blit.
#[allow(clippy::too_many_arguments)]
fn paint_img_object_fit(
    fit: Option<u8>, position: Option<&str>, img: &crate::images::Raster, layout_box: &taffy::Layout, box_sx: f32, box_sy: f32,
    surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) -> bool {
    let Some(fit) = fit.filter(|&f| f != 0) else { return false };
    let (pad, bord) = (layout_box.padding, layout_box.border);
    let (cx, cy) = (box_sx + pad.left + bord.left, box_sy + pad.top + bord.top);
    let cw = (layout_box.size.width - pad.left - bord.left - pad.right - bord.right).max(1.0);
    let ch = (layout_box.size.height - pad.top - bord.top - pad.bottom - bord.bottom).max(1.0);
    let (iw, ih) = (img.width(), img.height());
    let (_, _, ow, oh) = crate::media::object_fit_rect(fit, (0.0, 0.0), cw, ch, iw as f32, ih as f32);
    let g = resolve_bg_geometry(None, Some(position.unwrap_or("50% 50%")), Some(1), cw, ch, ow, oh);
    let (x0, y0) = (cx.max(0.0) as u32, cy.max(0.0) as u32);
    let (x1, y1) = (((cx + cw).max(0.0) as u32).min(width), ((cy + ch).max(0.0) as u32).min(height));
    for y in y0..y1 {
        for x in x0..x1 {
            if !in_damage(x, y, damage_rects) || !in_clip(x, y, clip) {
                continue;
            }
            let Some((u, v)) = g.sample(x as f32 - cx, y as f32 - cy, iw, ih) else { continue };
            let [r, gr, b, a] = img.get_pixel(u, v);
            if a > 0 {
                blend_px(surface, width, x, y, (r, gr, b), a);
            }
        }
    }
    true
}

/// SR1265: CSS Images 3 §5.2 default sizing of an image with no natural size or ratio (a gradient): an `auto` or missing
/// `background-size` component is the positioning area's dimension, so `50%` reads `50% 100%` (resolve_bg_geometry's
/// one-value branch would keep the area's ratio). None for unset / `auto` / `cover` / `contain` (each is the area).
fn gradient_layer_size(size: Option<&str>) -> Option<String> {
    let s = size.map(str::trim).filter(|s| !s.is_empty() && !matches!(*s, "auto" | "cover" | "contain"))?;
    let c = split_components(s);
    let fix = |t: Option<&&str>| match t {
        Some(t) if *t != "auto" => t.to_string(),
        _ => "100%".to_string(),
    };
    Some(format!("{} {}", fix(c.first()), fix(c.get(1))))
}

#[cfg(test)]
thread_local! { static GRADIENT_RASTERS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) }; }
/// SR1265 test hook: the `effects::paint_gradient` calls the gradient layers made since the last reset.
#[cfg(test)]
pub(crate) fn gradient_layer_rasters(reset: bool) -> usize {
    GRADIENT_RASTERS.with(|c| { let n = c.get(); if reset { c.set(0) } n })
}
#[cfg(test)]
fn count_gradient_raster() { GRADIENT_RASTERS.with(|c| c.set(c.get() + 1)); }
#[cfg(not(test))]
fn count_gradient_raster() {}

/// SR1265: css-backgrounds-3 §3 for a gradient layer: sized by `background-size` against the area (`gradient_layer_size`),
/// positioned and tiled by `background-position` / `-repeat` through the url layers' `resolve_bg_geometry`; `cover` (the
/// box's rounded coverage) clips every tile to the box. A layer that is the whole box is today's one call (the default,
/// byte-identical); up to 16 visible tiles are one `paint_gradient` each (coverage limited to the tile, so a pixel belongs to
/// ONE tile); more rasterise ONE tile into a local buffer (no cache across frames) and blit it per pixel.
#[allow(clippy::too_many_arguments)]
fn paint_gradient_layer(
    g: &effects::Gradient, (size, position, repeat): (Option<&str>, Option<&str>, Option<u8>), box_sx: f32, box_sy: f32,
    bw: f32, bh: f32, width: u32, height: u32, cover: &dyn Fn(f32, f32) -> f32, blend: &mut dyn FnMut(u32, u32, (u8, u8, u8), f32),
) {
    let sized = gradient_layer_size(size);
    let geo = resolve_bg_geometry(sized.as_deref().or(size), position, repeat, bw, bh, bw, bh);
    if geo.off_x == 0.0 && geo.off_y == 0.0 && geo.w == bw && geo.h == bh {
        count_gradient_raster();
        return effects::paint_gradient(g, box_sx, box_sy, bw, bh, width, height, cover, blend);
    }
    if geo.w <= 0.01 || geo.h <= 0.01 {
        return; // §3.9: a zero-size layer is not drawn
    }
    let (rx, ry) = (matches!(geo.repeat, 0 | 2), matches!(geo.repeat, 0 | 3));
    let (vx0, vx1) = (box_sx.max(0.0) - box_sx, (box_sx + bw).min(width as f32) - box_sx);
    let (vy0, vy1) = (box_sy.max(0.0) - box_sy, (box_sy + bh).min(height as f32) - box_sy);
    if vx1 <= vx0 || vy1 <= vy0 {
        return;
    }
    let span = |rep: bool, off: f32, t: f32, v0: f32, v1: f32| if rep { (((v0 - off) / t).floor() as i64, ((v1 - off) / t).ceil() as i64) } else { (0, 1) };
    let ((ix0, ix1), (iy0, iy1)) = (span(rx, geo.off_x, geo.w, vx0, vx1), span(ry, geo.off_y, geo.h, vy0, vy1));
    let (tw, th) = (geo.w.ceil().max(1.0) as u32, geo.h.ceil().max(1.0) as u32);
    if (ix1 - ix0) * (iy1 - iy0) <= 16 || tw as u64 * th as u64 > 4_000_000 {
        for iy in iy0..iy1 {
            for ix in ix0..ix1 {
                let (tx, ty) = (box_sx + geo.off_x + ix as f32 * geo.w, box_sy + geo.off_y + iy as f32 * geo.h);
                let cov = |fx: f32, fy: f32| if fx >= tx && fx < tx + geo.w && fy >= ty && fy < ty + geo.h { cover(fx, fy) } else { 0.0 };
                count_gradient_raster();
                effects::paint_gradient(g, tx, ty, geo.w, geo.h, width, height, &cov, blend);
            }
        }
        return;
    }
    let mut tile = vec![((0u8, 0u8, 0u8), 0.0f32); (tw * th) as usize];
    count_gradient_raster();
    effects::paint_gradient(g, 0.0, 0.0, geo.w, geo.h, tw, th, &|_, _| 1.0, &mut |x, y, c, a| tile[(y * tw + x) as usize] = (c, a));
    let (sx0, sx1) = ((box_sx + vx0) as u32, ((box_sx + vx1).ceil().max(0.0) as u32).min(width));
    let (sy0, sy1) = ((box_sy + vy0) as u32, ((box_sy + vy1).ceil().max(0.0) as u32).min(height));
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cov = cover(fx, fy);
            let (mut u, mut v) = (fx - box_sx - geo.off_x, fy - box_sy - geo.off_y);
            if cov <= 0.0 || (!rx && (u < 0.0 || u >= geo.w)) || (!ry && (v < 0.0 || v >= geo.h)) {
                continue;
            }
            if rx { u = u.rem_euclid(geo.w); }
            if ry { v = v.rem_euclid(geo.h); }
            let (c, a) = tile[((v as u32).min(th - 1) * tw + (u as u32).min(tw - 1)) as usize];
            blend(x, y, c, a * cov);
        }
    }
}

// ---- AETHERCSSIMAGELATEFETCH (LEDGER SR1257): a background / mask image the painter misses is asked once of the lazy image road (named tail block) ----

thread_local! {
    /// AETHERCSSIMAGELATEFETCH (SR1257): true while a nested frame's snapshot paints (it never fetches; SR1249's `css_net_off` shape).
    static CSS_IMAGE_ASK_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// AETHERCSSIMAGELATEFETCH (SR1257): the painter's lookup for a computed `background-image` layer or `mask-image`: the store
/// (`images::get`), and on a miss the url is asked ONCE of the one lazy image road (`images::request_lazy`: CSP, the
/// per-(thread, url) in-flight set, the off-thread fetch); its settle relayouts in tick and the next paint shows it.
pub(crate) fn css_image(url: &str) -> Option<std::rc::Rc<crate::images::Raster>> {
    let img = crate::images::get(url);
    if img.is_none() && !CSS_IMAGE_ASK_OFF.with(|o| o.get()) {
        let abs = crate::images::resolve(&crate::images::page_base(), url);
        if css_image_should_ask(&abs, cfg!(test)) {
            crate::images::request_lazy(&abs);
        }
    }
    img
}

/// AETHERCSSIMAGELATEFETCH (SR1257): the ask decision for a missed absolute url: http(s), not in flight (SR1220), not settled
/// failed (SR1228). `loopback_only` (true under cfg(test) alone) admits only a loopback host, so no test contacts the network.
pub(crate) fn css_image_should_ask(abs: &str, loopback_only: bool) -> bool {
    (abs.starts_with("http://") || abs.starts_with("https://"))
        && (!loopback_only || abs.starts_with("http://127.0.0.1:") || abs.starts_with("http://localhost:"))
        && !crate::images::pending(abs)
        && !crate::images::failed(abs)
}

/// AETHERCSSIMAGELATEFETCH (SR1257): runs `f` (a nested frame's paint) with the ask held.
pub(crate) fn css_image_ask_off<R>(f: impl FnOnce() -> R) -> R {
    let was = CSS_IMAGE_ASK_OFF.with(|o| o.replace(true));
    let r = f();
    CSS_IMAGE_ASK_OFF.with(|o| o.set(was));
    r
}

// ---- AETHERLISTSTYLECONTENTIMAGE (LEDGER SR1258): the marker paints its list-style-image in the marker slot (named tail block) ----

/// AETHERLISTSTYLECONTENTIMAGE (SR1258): the gap between an outside image marker and the item's content (Blink's kCMarkerPaddingPx).
const LIST_IMAGE_GAP: f32 = 7.0;

/// AETHERLISTSTYLECONTENTIMAGE (SR1258): css-lists-3 §3.2: the outside marker of a list item whose `list-style-image` (on the
/// box `from`, inherited as `Inherited::list_image`) is available paints that image at its intrinsic size in `paint_marker`'s
/// slot (its right edge LIST_IMAGE_GAP before the content edge, its bottom on the first baseline). A missing one is asked once
/// through SR1257's `css_image`; while it loads, after it failed, or under `none`, the `list-style-type` marker paints.
#[allow(clippy::too_many_arguments)]
fn list_image_marker(
    layout: &LayoutTree, from: Option<NodeId>, li: &crate::dom::NodeRef, style: u8, content_x: f32, baseline: f32, adv: &Advancer,
    color: (u8, u8, u8), surface: &mut [u8], width: u32, height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let url = from.and_then(|n| layout.paint_map.get(&n)).and_then(|p| p.list_image.clone()).flatten();
    let Some(img) = url.as_deref().and_then(css_image) else {
        if style != 0 {
            paint_marker(li, style, content_x, baseline, adv, color, surface, width, height, damage_rects, clip);
        }
        return;
    };
    let x0 = (content_x - LIST_IMAGE_GAP - img.width() as f32).round();
    let y0 = (baseline - img.height() as f32).round();
    for (u, v, px) in img.enumerate_pixels() {
        let (x, y) = (x0 + u as f32, y0 + v as f32);
        if x < 0.0 || y < 0.0 || x >= width as f32 || y >= height as f32 {
            continue;
        }
        let (x, y, [r, g, b, a]) = (x as u32, y as u32, px);
        if a > 0 && in_damage(x, y, damage_rects) && in_clip(x, y, clip) {
            blend_px(surface, width, x, y, (r, g, b), a);
        }
    }
}

// ---- AETHERCSSIMAGESETCURSOR (LEDGER SR1259): an image-set layer picks one option for the engine's device pixel ratio (named tail block) ----

/// AETHERCSSIMAGESETCURSOR (SR1259): `css_image` with its resolution: a plain url is (its image, 1); a canonical image-set
/// string (layout_core `paint::image_set_options`) picks ONE option by srcset's rule (`images::select_candidate_density`, the
/// engine's `device_pixel_ratio`) among those whose `type()` is absent or decodable (`images::can_decode_type`), and only
/// that url goes to `css_image` (store, then the one lazy ask). The painter divides the natural size by the resolution
/// (css-images-4 §2.4: a 200px `2x` tile is 100 CSS px).
pub(crate) fn css_image_res(url: &str) -> Option<(std::rc::Rc<crate::images::Raster>, f32)> {
    let Some(opts) = layout_core::paint::image_set_options(url) else {
        return css_image(url).map(|i| (i, 1.0));
    };
    let set: Vec<crate::images::Candidate> = opts
        .into_iter()
        .filter(|o| o.1.is_none_or(crate::images::can_decode_type))
        .map(|(d, _, u)| crate::images::Candidate { url: u.to_string(), width: None, density: Some(d) })
        .collect();
    let (u, d) = crate::images::select_candidate_density(&set, 1.0, crate::js::window::device_pixel_ratio() as f32)?;
    css_image(&u).map(|i| (i, d))
}

// ---- AETHERSVGINLINEPAINT (LEDGER SR1287): an inline <svg> serialized from a styled copy of its subtree, rasterized by images::decode_svg at its content box, blitted by paint_img_object_fit (named tail block) ----

/// AETHERSVGINLINEPAINT (SR1287): the inherited SVG presentation properties the root takes from its nearest HTML ancestor that
/// declares each, and every element from its own cascade (with [`SVG_OWN`]), when the page's sheets set any (`svg_page_css`).
const SVG_INHERITED: [&str; 10] = [
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "stroke-dashoffset",
];
/// SR1287: the non-inherited (or not SVG-only) presentation properties read from an element's own cascade.
const SVG_OWN: [&str; 13] = [
    "opacity", "display", "visibility", "stop-color", "stop-opacity", "transform", "color", "clip-rule", "font-size", "font-family", "font-weight", "font-style", "text-anchor",
];

thread_local! {
    /// SR1287: (svg node, DOM version, CSSOM edits, page, colour, font, box size) -> the raster, so an unchanged icon's repaint
    /// is one lookup (no serialization); cleared at 512 entries.
    static SVG_MEMO: std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<crate::images::Raster>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}
#[cfg(test)]
thread_local! { static SVG_SERIALIZED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// SR1287 test hook: the inline svg serializations since the last reset.
#[cfg(test)]
pub(crate) fn svg_inline_serializations(reset: bool) -> usize {
    SVG_SERIALIZED.with(|c| { let n = c.get(); if reset { c.set(0) } n })
}
#[cfg(test)]
fn count_svg_serialization() { SVG_SERIALIZED.with(|c| c.set(c.get() + 1)); }
#[cfg(not(test))]
fn count_svg_serialization() {}

/// AETHERSVGINLINEPAINT (SR1287): an inline `<svg>`'s replaced content: its subtree serialized ([`svg_inline_markup`]) at the
/// content box rounded to surface pixels (the engine's surface is CSS px: 1:1), rasterized and cached by
/// `images::svg_inline_raster`, and blitted by [`paint_img_object_fit`] (`contain`: a box-size raster lands 1:1, a capped one
/// scales). Memoized per [`SVG_MEMO`] key. Inner shapes have no boxes: a click inside targets the svg (owed AETHER-SVG-HIT-TEST).
#[allow(clippy::too_many_arguments)]
fn paint_svg_inline(
    node: &crate::dom::NodeRef, inh: &Inherited, layout_box: &taffy::Layout, box_sx: f32, box_sy: f32, surface: &mut [u8], width: u32,
    height: u32, damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    let (pad, bord) = (layout_box.padding, layout_box.border);
    let cw = (layout_box.size.width - pad.left - pad.right - bord.left - bord.right).round();
    let ch = (layout_box.size.height - pad.top - pad.bottom - bord.top - bord.bottom).round();
    if cw < 1.0 || ch < 1.0 {
        return;
    }
    let (w, h) = (cw as u32, ch as u32); svg_note_paint(node, inh); // AETHERSVGDOMGEOMETRY (SR1297): the font the geometry tree's <text> takes
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        let arena = std::rc::Rc::as_ptr(node.arena()) as usize;
        (arena, node.id().0, crate::js::cssom::svg_css_key(), crate::images::page_base(), inh.color, inh.family, inh.font_size.to_bits(), inh.weight, inh.italic, w, h, svg_live_key(node, true)).hash(&mut hs); // AETHERSVGDOMGEOMETRY (SR1297): animated values and the hover chain inside
        hs.finish()
    };
    let img = match SVG_MEMO.with(|m| m.borrow().get(&key).cloned()) {
        Some(img) => img,
        None => {
            count_svg_serialization();
            let img = crate::images::svg_inline_raster(&svg_inline_markup(node, inh, w, h), w, h);
            SVG_MEMO.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() >= 512 {
                    m.clear();
                }
                m.insert(key, img.clone());
            });
            img
        }
    };
    paint_img_object_fit(Some(1), None, &img, layout_box, box_sx, box_sy, surface, width, height, damage_rects, clip);
}

/// AETHERSVGINLINEPAINT (SR1287): the svg markup resvg reads: a copy of the subtree in a scratch document ([`svg_copy_styled`],
/// the page DOM untouched), its root sized `w` x `h` px with `color` = the computed colour (currentColor), the element's font,
/// the inherited presentation properties of its HTML ancestors, `xmlns` / `xmlns:xlink`; every cross-svg `<use href="#id">`
/// target (a sprite's `<symbol>`) copied into a leading `<defs>` (16 at most); serialized by html_core's `outer_html`.
fn svg_inline_markup(node: &crate::dom::NodeRef, inh: &Inherited, w: u32, h: u32) -> String {
    use html_core::Namespace;
    let style_sets = |a: &crate::dom::NodeRef| {
        let Some(e) = a.as_element() else { return false };
        let v = e.attributes.borrow().get("style").map(str::to_ascii_lowercase);
        v.is_some_and(|v| crate::js::cssom::svg_sheet_sets(&v))
    };
    let css = crate::js::cssom::svg_page_css() || node.ancestors().any(|a| style_sets(&a)); // an ancestor's style attribute (`fill` on a button) reads too
    let mut scratch = html_core::Document::new();
    let root = svg_copy_styled(&mut scratch, node, css, true); svg_geom_ids(&mut scratch, root); // AETHERSVGDOMGEOMETRY (SR1297): usvg names every node
    let mut style = format!("font-size:{}px;font-family:{};font-weight:{};font-style:{}", inh.font_size, svg_font_family(inh.family), inh.weight, if inh.italic { "italic" } else { "normal" });
    if css {
        for p in SVG_INHERITED {
            if let Some(v) = node.ancestors().find_map(|a| crate::js::cssom::svg_cascaded(&a, p).filter(|v| !matches!(v.as_str(), "inherit" | "unset"))) {
                style.push_str(&format!(";{p}:{v}"));
            }
        }
    }
    let own = scratch.element(root).and_then(|e| e.attr("style")).unwrap_or("").to_string();
    let (r, g, b) = inh.color;
    let attrs = [
        (Namespace::None, "style", svg_style(&format!("{style};{own}"))),
        (Namespace::None, "width", w.to_string()),
        (Namespace::None, "height", h.to_string()),
        (Namespace::None, "color", format!("rgb({r},{g},{b})")),
        (Namespace::Xmlns, "xmlns", "http://www.w3.org/2000/svg".to_string()),
        (Namespace::Xmlns, "xlink", "http://www.w3.org/1999/xlink".to_string()),
    ];
    for (ns, local, v) in attrs {
        svg_set_attr(&mut scratch, root, ns, local, &v);
    }
    let (mut defs, mut tried) = (None, Vec::<String>::new());
    for _ in 0..16 {
        let want = scratch.descendants(root).find_map(|n| {
            let e = scratch.element(n).filter(|e| e.local == "use")?;
            let id = e.attrs.iter().find(|a| a.local == "href" && matches!(a.ns, Namespace::None | Namespace::XLink))?.value.strip_prefix('#')?.to_string();
            (!tried.contains(&id) && scratch.query_first(root, |d, m| d.element_id(m) == Some(id.as_str())).is_none()).then_some(id)
        });
        let Some(id) = want else { break };
        let target = node.with_doc(|d, _| d.query_first(html_core::Document::ROOT, |d, m| d.element_id(m) == Some(id.as_str())));
        tried.push(id);
        let Some(target) = target else { continue };
        let copy = svg_copy_styled(&mut scratch, &node.node_at(target), css, false);
        let d = *defs.get_or_insert_with(|| {
            let d = scratch.create_element(Namespace::Svg, "defs", Vec::new());
            let first = scratch.first_child(root);
            scratch.insert_before(root, d, first);
            d
        });
        scratch.append(d, copy);
    }
    html_core::serialize::outer_html(&scratch, root, Default::default()).replace("&nbsp;", "&#160;")
}

/// AETHERSVGINLINEPAINT (SR1287): `orig`'s subtree copied into `scratch` (`dom::import_tree`, pre-order, so the copies zip with
/// the originals); with `css`, each element's style becomes its own style + its cascaded presentation declarations (page rules
/// win over attributes, as in CSS). For the svg `root` its own width / height / min / max declarations are dropped (the box
/// already holds them).
fn svg_copy_styled(scratch: &mut html_core::Document, orig: &crate::dom::NodeRef, css: bool, root: bool) -> html_core::NodeId {
    let ids: Vec<html_core::NodeId> = orig.with_doc(|d, id| std::iter::once(id).chain(d.descendants(id)).collect());
    let decls: Vec<String> = ids
        .iter()
        .map(|&i| {
            let n = orig.node_at(i);
            let props = if css { SVG_INHERITED.iter().chain(SVG_OWN.iter()).collect::<Vec<_>>() } else { Vec::new() };
            props.into_iter().filter_map(|p| crate::js::cssom::svg_cascaded(&n, p).map(|v| format!("{p}:{v}"))).collect::<Vec<_>>().join(";") + &svg_anim_decls(&n) // AETHERSVGDOMGEOMETRY (SR1297): the animated opacity / transform
        })
        .collect();
    let copy = orig.with_doc(|d, id| crate::dom::import_tree(scratch, d, id, false));
    let copies: Vec<html_core::NodeId> = std::iter::once(copy).chain(scratch.descendants(copy)).collect();
    for (k, (&c, s)) in copies.iter().zip(decls.iter()).enumerate() {
        let Some(old) = scratch.element(c).map(|e| e.attr("style").unwrap_or("").to_string()) else { continue };
        let old = if root && k == 0 {
            old.split(';').filter(|d| !matches!(d.split(':').next().unwrap_or("").trim().to_ascii_lowercase().as_str(), "width" | "height" | "min-width" | "max-width" | "min-height" | "max-height")).collect::<Vec<_>>().join(";")
        } else {
            old
        };
        if !s.is_empty() || (root && k == 0) {
            svg_set_attr(scratch, c, html_core::Namespace::None, "style", &svg_style(&format!("{old};{s}")));
        }
    }
    copy
}

/// SR1287: a style attribute with its empty declarations dropped: resvg's tokenizer (simplecss) stops at the first `;` that
/// opens no declaration, so `;fill:red` or `a:b;;fill:red` would lose everything after it.
fn svg_style(s: &str) -> String {
    s.split(';').map(str::trim).filter(|d| !d.is_empty()).collect::<Vec<_>>().join(";")
}

/// SR1287: sets (or adds) attribute `ns`:`local` on element `id` of the scratch document.
fn svg_set_attr(d: &mut html_core::Document, id: html_core::NodeId, ns: html_core::Namespace, local: &str, value: &str) {
    let Some(e) = d.element_mut(id) else { return };
    match e.attrs.iter_mut().find(|a| a.ns == ns && a.local == local) {
        Some(a) => a.value = value.to_string(),
        None => e.attrs.push(html_core::Attribute { prefix: None, ns, local: local.to_string(), value: value.to_string() }),
    }
}

/// SR1287: the element's font-family list for resvg: each named family as the installed family text_host resolves it to, the
/// generics as keywords (resvg's database maps them: `images::svg_fontdb`).
fn svg_font_family(id: u16) -> String {
    let host = crate::fonts::db::db();
    let list: Vec<crate::fonts::Family> = crate::fonts::family_list(id)
        .into_iter()
        .map(|f| match f {
            crate::fonts::Family::Named(n) => crate::fonts::Family::Named(host.resolve_family(&n).unwrap_or(n)),
            g => g,
        })
        .collect();
    crate::fonts::serialize_family_list(&list)
}

// ---- AETHERFLOATBFC (LEDGER SR1292): a block flow paints its floats after its in-flow blocks (named tail block) ----

/// AETHERFLOATBFC (SR1292): CSS 2.2 Appendix E: in a block flow the in-flow blocks' backgrounds (step 4) come before the
/// floats (step 5), so a float beside a paragraph or card with a background is not painted over. `kids` in tree order,
/// the block-level floats (`layout_core`'s out-of-flow floats: a float that is not a positioned box) moved last, each
/// group keeping its order. Lines never cross a float (they are shortened beside it), so a float painted after a later
/// block's text covers nothing that block draws.
fn floats_last(layout: &LayoutTree, mut kids: Vec<NodeId>) -> Vec<NodeId> {
    kids.sort_by_key(|k| layout.paint_map.get(k).is_some_and(|p| p.float.is_some_and(|f| f != 0) && !p.position_kind.is_some_and(|q| q != 0)));
    kids
}

// ---- AETHERSVGDOMGEOMETRY (LEDGER SR1297): the geometry script and the pointer read from an inline svg — usvg's tree of the painter's own markup keyed back to DOM nodes, the hit walk, animated values in the raster (named tail block) ----

thread_local! {
    /// AETHERSVGDOMGEOMETRY (SR1297): outer svg (arena, node) -> the `Inherited` it was last painted with (the font a `<text>`
    /// bbox takes); 512 at most.
    static SVG_INH: std::cell::RefCell<std::collections::HashMap<(usize, usize), Inherited>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// SR1297: [`svg_geom`]'s key -> the parsed tree and its id -> DOM node map; cleared at 64 entries.
    #[cfg(feature = "svg")]
    static SVG_GEOM: std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<SvgGeom>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}
#[cfg(test)]
thread_local! { static SVG_GEOM_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// SR1297 test hook: the geometry trees parsed since the last reset.
#[cfg(test)]
pub(crate) fn svg_geom_parses(reset: bool) -> usize {
    SVG_GEOM_PARSES.with(|c| { let n = c.get(); if reset { c.set(0) } n })
}
#[cfg(test)]
fn count_svg_geom_parse() { SVG_GEOM_PARSES.with(|c| c.set(c.get() + 1)); }
#[cfg(not(test))]
fn count_svg_geom_parse() {}

/// AETHERSVGDOMGEOMETRY (SR1297): notes the `Inherited` outer svg `node` was painted with.
fn svg_note_paint(node: &crate::dom::NodeRef, inh: &Inherited) {
    SVG_INH.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= 512 {
            m.clear();
        }
        m.insert((std::rc::Rc::as_ptr(node.arena()) as usize, node.id().0), *inh);
    });
}

/// AETHERSVGDOMGEOMETRY (SR1297): every id-less element of the scratch copy at `root` gets `id="aether-svg-<k>"` (k = its
/// pre-order index, the zip [`svg_copy_styled`] keeps with the originals), so usvg names each node; only the scratch copy
/// carries these ids, never the page DOM.
fn svg_geom_ids(scratch: &mut html_core::Document, root: html_core::NodeId) {
    let all: Vec<html_core::NodeId> = std::iter::once(root).chain(scratch.descendants(root)).collect();
    for (k, c) in all.into_iter().enumerate() {
        if scratch.element(c).is_some_and(|e| e.attr("id").is_none_or(str::is_empty)) {
            svg_set_attr(scratch, c, html_core::Namespace::None, "id", &format!("aether-svg-{k}"));
        }
    }
}

/// AETHERSVGDOMGEOMETRY (SR1297): the outermost `<svg>` of an SVG-namespace element (itself when it is one); None outside svg.
pub(crate) fn svg_outer(el: &crate::dom::NodeRef) -> Option<crate::dom::NodeRef> {
    let svgns = |n: &crate::dom::NodeRef| n.with_doc(|d, id| d.element(id).is_some_and(|e| e.ns == html_core::Namespace::Svg));
    std::iter::once(el.clone()).chain(el.ancestors()).take_while(svgns).filter(|n| n.local_name().as_deref() == Some("svg")).last()
}

/// AETHERSVGDOMGEOMETRY (SR1297): what moves an svg's raster and geometry besides the DOM and the sheets: the animated
/// values of its descendants ([`svg_anim_decls`]) when a CSS animation runs inside it, and the hovered descendants (a
/// `:hover` rule; cssom's cascade cache is dropped when they change, `svg_hover_sync`) when `hover` (the painter's key; the
/// geometry's leaves hover out). 0 for a static, unhovered svg.
fn svg_live_key(svg: &crate::dom::NodeRef, hover: bool) -> u64 {
    use css_core::matching::Element;
    use std::hash::{Hash, Hasher};
    let keys = crate::css::anim::with_timeline(|t| t.keys());
    let (anim, hovered): (bool, Vec<usize>) = svg.with_doc(|d, root| {
        let desc: Vec<html_core::NodeId> = d.descendants(root).collect();
        let hovered = std::iter::once(root).chain(desc.iter().copied()).filter(|&i| hover && d.element(i).is_some() && crate::dom::El::new(d, i).state(css_core::selectors::ElementState::Hover)).map(|i| i.0).collect();
        (keys.iter().any(|k| desc.contains(k)), hovered)
    });
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    hovered.hash(&mut hs);
    if hover {
        crate::js::cssom::svg_hover_sync(svg.id().0, hs.finish());
    }
    if anim {
        svg.descendants().for_each(|n| svg_anim_decls(&n).hash(&mut hs));
    }
    if hovered.is_empty() && !anim { 0 } else { hs.finish() }
}

/// AETHERSVGDOMGEOMETRY (SR1297): `n`'s live values for its copy's style: `;opacity:<v>` while an animation runs it and
/// `;transform:matrix(a b c d e f)` (`cssom::svg_anim_matrix`: the running value, else the CSS `transform`, about its
/// `transform-origin` in the svg viewport); empty for the outer svg (its box paints its own transform) and for the rest.
fn svg_anim_decls(n: &crate::dom::NodeRef) -> String {
    if !crate::js::cssom::svg_in_page(n) || svg_outer(n).is_none_or(|o| o.id() == n.id()) {
        return String::new();
    }
    let mut s = crate::css::anim::applied_value(n.id(), "opacity").map(|v| format!(";opacity:{v}")).unwrap_or_default();
    if let Some(m) = crate::js::cssom::svg_anim_matrix(n.id().0) {
        s.push_str(&format!(";transform:matrix({} {} {} {} {} {});transform-origin:0 0", m[0], m[1], m[2], m[3], m[4], m[5])); // the origin is in the matrix: usvg must not apply a copied `transform-origin` again
    }
    s
}

/// SR1297: an outer svg's parsed geometry: usvg's tree of [`svg_inline_markup`] and every element's key (its own id, else
/// the synthetic id [`svg_geom_ids`] gave its copy) -> the DOM node.
#[cfg(feature = "svg")]
struct SvgGeom {
    tree: resvg::usvg::Tree,
    ids: std::collections::HashMap<String, crate::dom::NodeRef>,
}

/// AETHERSVGDOMGEOMETRY (SR1297): outer svg `svg`'s geometry: its markup as the painter serializes it (the content box from
/// cssom's layout, the last paint's font else the root's) parsed by `images::svg_tree`, cached in [`SVG_GEOM`] under (node,
/// `svg_css_key` (DOM version, CSSOM edits), [`svg_live_key`], font, box size): an unchanged svg is parsed once however
/// often the pointer asks.
#[cfg(feature = "svg")]
fn svg_geom(svg: &crate::dom::NodeRef) -> Option<std::rc::Rc<SvgGeom>> {
    use std::hash::{Hash, Hasher};
    let (_, _, cw, ch) = crate::js::cssom::svg_content_box(svg.id().0)?;
    let (w, h) = (cw.round().max(1.0) as u32, ch.round().max(1.0) as u32);
    let arena = std::rc::Rc::as_ptr(svg.arena()) as usize;
    let inh = SVG_INH.with(|m| m.borrow().get(&(arena, svg.id().0)).copied()).unwrap_or_else(root_inherited);
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (arena, svg.id().0, crate::js::cssom::svg_css_key(), svg_live_key(svg, false), inh.family, inh.font_size.to_bits(), w, h).hash(&mut hs);
    let key = hs.finish();
    if let Some(g) = SVG_GEOM.with(|m| m.borrow().get(&key).cloned()) {
        return Some(g);
    }
    count_svg_geom_parse();
    let tree = crate::images::svg_tree(&svg_inline_markup(svg, &inh, w, h))?;
    let ids = svg
        .inclusive_descendants()
        .enumerate()
        .filter_map(|(k, n)| {
            let id = n.as_element()?.attributes.borrow().get("id").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("aether-svg-{k}"));
            Some((id, n))
        })
        .collect();
    let g = std::rc::Rc::new(SvgGeom { tree, ids });
    SVG_GEOM.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= 64 {
            m.clear();
        }
        m.insert(key, g.clone());
    });
    Some(g)
}

/// SR1297: `el`'s node in `g`'s tree (None for one usvg dropped: a zero-size shape, `display: none`, defs content).
#[cfg(feature = "svg")]
fn svg_find<'a>(g: &'a SvgGeom, el: &crate::dom::NodeRef) -> Option<&'a resvg::usvg::Node> {
    g.tree.node_by_id(g.ids.iter().find(|(_, n)| n.id() == el.id())?.0)
}

/// SR1297: the outer svg's viewBox transform as usvg applied it (its `ViewBox` is private): read off a top-level `g` / `use`
/// group (abs x own⁻¹) or a top-level untransformed node (abs), else the one id-less root group usvg wraps a viewBox in.
#[cfg(feature = "svg")]
fn svg_root_ts(g: &SvgGeom, svg: &crate::dom::NodeRef) -> resvg::usvg::Transform {
    use resvg::usvg::Node;
    let attr = |n: &crate::dom::NodeRef, a: &str| n.as_element().is_some_and(|e| e.attributes.borrow().get(a).is_some());
    svg.children()
        .filter(|c| c.is_element())
        .find_map(|c| match svg_find(g, &c)? {
            Node::Group(gr) => gr.transform().invert().map(|i| gr.abs_transform().pre_concat(i)),
            n => (!attr(&c, "transform")).then(|| n.abs_transform()),
        })
        .or_else(|| match g.tree.root().children() {
            [Node::Group(gr)] if gr.id().is_empty() && attr(svg, "viewBox") => Some(gr.transform()),
            _ => None,
        })
        .unwrap_or_default()
}

/// AETHERSVGDOMGEOMETRY (SR1297): element `el`'s geometry from its outer svg's tree, for `js::svg_dom`: `bbox` (getBBox:
/// user space, fill geometry), `abox` (the fill box in svg content-box px), `ctm` (a..f to the content box; the outer svg:
/// its viewBox transform), `path` (the flattened outline in user space, a NaN pair opening each subpath), `fill` / `stroke`
/// (1 when user-space point (`x`, `y`) is inside). None for a node usvg dropped.
#[cfg(feature = "svg")]
pub(crate) fn svg_geometry(el: &crate::dom::NodeRef, op: &str, x: f32, y: f32) -> Option<Vec<f64>> {
    use resvg::usvg::Node;
    let svg = svg_outer(el)?;
    let g = svg_geom(&svg)?;
    let m = |t: resvg::usvg::Transform| [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].into_iter().map(f64::from).collect::<Vec<_>>();
    let r = |r: resvg::usvg::Rect| vec![r.x() as f64, r.y() as f64, r.width() as f64, r.height() as f64];
    if el.id() == svg.id() {
        return (op == "ctm").then(|| m(svg_root_ts(&g, &svg)));
    }
    let n = svg_find(&g, el)?;
    let path = if let Node::Path(p) = n { Some(p) } else { None };
    Some(match op {
        "bbox" => r(n.bounding_box()),
        "abox" => r(n.abs_bounding_box()),
        "ctm" => m(n.abs_transform()),
        "path" => svg_flatten(path?.data()).iter().flat_map(|s| [f32::NAN, f32::NAN].into_iter().chain(s.iter().flat_map(|p| [p.0, p.1]))).map(f64::from).collect(),
        "fill" => vec![svg_path_hit(path?, (x, y), true, None) as u8 as f64],
        "stroke" => vec![svg_path_hit(path?, (x, y), false, Some(path?.stroke().map_or(0.5, |s| s.width().get() / 2.0))) as u8 as f64],
        _ => return None,
    })
}
#[cfg(not(feature = "svg"))]
pub(crate) fn svg_geometry(_el: &crate::dom::NodeRef, _op: &str, _x: f32, _y: f32) -> Option<Vec<f64>> {
    None
}

/// AETHERSVGDOMGEOMETRY (SR1297): the DOM element under content-box point (`x`, `y`) of outer svg `svg`: its tree walked in
/// reverse paint order; a visible path is hit by its fill (when filled) or its stroke band, text and images by their box; a
/// hit inside a `use` instance targets the `use`; a target `ok` refuses (`pointer-events: none`) lets the walk go on.
#[cfg(feature = "svg")]
pub(crate) fn svg_hit(svg: &crate::dom::NodeRef, x: f32, y: f32, ok: &dyn Fn(&crate::dom::NodeRef) -> bool) -> Option<crate::dom::NodeRef> {
    let g = svg_geom(svg)?;
    svg_hit_group(&g, g.tree.root(), (x, y), None, ok)
}
#[cfg(not(feature = "svg"))]
pub(crate) fn svg_hit(_svg: &crate::dom::NodeRef, _x: f32, _y: f32, _ok: &dyn Fn(&crate::dom::NodeRef) -> bool) -> Option<crate::dom::NodeRef> {
    None
}

/// SR1297: [`svg_hit`] over group `grp`'s children, `owner` the `use` element whose instance this is.
#[cfg(feature = "svg")]
fn svg_hit_group<'a>(g: &'a SvgGeom, grp: &'a resvg::usvg::Group, pt: (f32, f32), owner: Option<&'a crate::dom::NodeRef>, ok: &dyn Fn(&crate::dom::NodeRef) -> bool) -> Option<crate::dom::NodeRef> {
    use resvg::usvg::Node;
    for n in grp.children().iter().rev() {
        let el = g.ids.get(n.id());
        let b = n.abs_bounding_box();
        let hit = match n {
            Node::Group(c) => {
                match svg_hit_group(g, c, pt, owner.or(el.filter(|e| e.local_name().as_deref() == Some("use"))), ok) {
                    Some(t) => return Some(t),
                    None => continue,
                }
            }
            Node::Path(p) => p.is_visible() && p.abs_transform().invert().is_some_and(|i| {
                let mut q = resvg::usvg::tiny_skia_path::Point::from_xy(pt.0, pt.1);
                i.map_point(&mut q);
                svg_path_hit(p, (q.x, q.y), p.fill().is_some(), p.stroke().map(|s| s.width().get() / 2.0))
            }),
            Node::Image(i) => i.is_visible() && pt.0 >= b.left() && pt.0 < b.right() && pt.1 >= b.top() && pt.1 < b.bottom(),
            Node::Text(_) => pt.0 >= b.left() && pt.0 < b.right() && pt.1 >= b.top() && pt.1 < b.bottom(),
        };
        if let Some(t) = owner.or(el).filter(|t| hit && ok(*t)) {
            return Some(t.clone());
        }
    }
    None
}

/// SR1297: whether path-space point (`x`, `y`) is inside `p`'s fill (its fill rule over the flattened outline) when `fill`, or
/// within `stroke` (half the width) of its outline.
#[cfg(feature = "svg")]
fn svg_path_hit(p: &resvg::usvg::Path, (x, y): (f32, f32), fill: bool, stroke: Option<f32>) -> bool {
    let segs = svg_flatten(p.data());
    if fill {
        let mut w = 0i32;
        for s in &segs {
            for (i, &a) in s.iter().enumerate() {
                let b = s[(i + 1) % s.len()];
                if (a.1 <= y) != (b.1 <= y) && a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) > x {
                    w += if b.1 > a.1 { 1 } else { -1 };
                }
            }
        }
        let even = p.fill().is_some_and(|f| f.rule() == resvg::usvg::FillRule::EvenOdd);
        if if even { w % 2 != 0 } else { w != 0 } {
            return true;
        }
    }
    let dist = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx * dx + dy * dy;
        let t = if l > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
        (a.0 + t * dx - x).hypot(a.1 + t * dy - y)
    };
    stroke.is_some_and(|hw| segs.iter().any(|s| s.windows(2).any(|q| dist(q[0], q[1]) <= hw)))
}

/// SR1297: `p` as polylines, one per subpath (a close returns to its start); curves at 32 segments each.
#[cfg(feature = "svg")]
fn svg_flatten(p: &resvg::usvg::tiny_skia_path::Path) -> Vec<Vec<(f32, f32)>> {
    use resvg::usvg::tiny_skia_path::PathSegment as S;
    let (mut out, mut cur, mut start): (Vec<Vec<(f32, f32)>>, Vec<(f32, f32)>, (f32, f32)) = (Vec::new(), Vec::new(), (0.0, 0.0));
    let ts = (1..=32).map(|i| i as f32 / 32.0);
    for s in p.segments() {
        let l = cur.last().copied().unwrap_or(start);
        match s {
            S::MoveTo(q) => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                start = (q.x, q.y);
                cur = vec![start];
            }
            S::LineTo(q) => cur.push((q.x, q.y)),
            S::QuadTo(c, q) => cur.extend(ts.clone().map(|t| {
                let u = 1.0 - t;
                (u * u * l.0 + 2.0 * u * t * c.x + t * t * q.x, u * u * l.1 + 2.0 * u * t * c.y + t * t * q.y)
            })),
            S::CubicTo(a, b, q) => cur.extend(ts.clone().map(|t| {
                let u = 1.0 - t;
                (u * u * u * l.0 + 3.0 * u * u * t * a.x + 3.0 * u * t * t * b.x + t * t * t * q.x, u * u * u * l.1 + 3.0 * u * u * t * a.y + 3.0 * u * t * t * b.y + t * t * t * q.y)
            })),
            S::Close => cur.push(start),
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

// ---- AETHERTEXTELLIPSISCLAMP (LEDGER SR1267): text-overflow ellipsis and line-clamp at text paint (named tail block) ----

/// AETHERTEXTELLIPSISCLAMP (SR1267): the IFC root `root`'s cut of text fragment `fi` (`layout_core::inline::text_cut`
/// over the finished line boxes): None = paint as laid out (every box without `text-overflow: ellipsis` or a line
/// clamp answers at the first test, nothing measured), Some(None) = not painted, Some(Some(s)) = paint `s` (the kept
/// prefix and the ellipsis, in the fragment's own font and colour). The ellipsis applies only when the inline axis
/// does not overflow visibly; it is U+2026 unless every face of the fragment's stack lacks it (every glyph of the
/// shaper's fallback is .notdef), then "...". An RTL root is not cut (AETHER-TEXT-OVERFLOW-RTL owed). The cut is paint
/// only: the fragments, the scroll extent and the DOM text stay as laid out.
fn text_overflow_cut(layout: &LayoutTree, root: NodeId, ifc: &layout_core::inline::InlineLayout, fi: usize, adv: &Advancer, rtl: bool) -> Option<Option<String>> {
    let p = layout.paint_map.get(&root).filter(|p| p.text_overflow == Some(1) || p.line_clamp.is_some_and(|n| n & !layout_core::css::CLAMP_WEBKIT_BOX != 0))?;
    let ellipsis = p.text_overflow == Some(1) && p.overflow.is_some_and(|o| o[0] != layout_core::scroll::VISIBLE);
    let clamp = layout_core::inline::clamp_of(p);
    if rtl || (!ellipsis && clamp.is_none()) {
        return None;
    }
    let l = layout.taffy.layout(root).ok()?;
    let cw = l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right;
    let ell = if adv.shape("\u{2026}").glyphs.iter().all(|g| g.gid == 0) { "..." } else { "\u{2026}" };
    match layout_core::inline::text_cut(ifc, fi, cw, ellipsis, clamp, adv.str(ell), &|s| adv.str(s))? {
        layout_core::inline::TextCut::Hide => Some(None),
        layout_core::inline::TextCut::Cut(n) => match ifc.frags.get(fi) {
            Some(layout_core::inline::Frag::Text { text, .. }) => Some(Some(format!("{}{ell}", &text[..n]))),
            _ => None,
        },
    }
}

// ---- AETHERPSEUDOPLACEHOLDERSELECTION (LEDGER SR1269): the ::placeholder and ::selection inks (named tail block) ----

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): a field's placeholder ink: its `::placeholder` colour (else html.css darkGray
/// #757575) and alpha (`color` alpha x `opacity`).
fn placeholder_ink(n: &crate::dom::NodeRef) -> ((u8, u8, u8), f32) {
    let s = crate::css::placeholder_style(n);
    let c = s.as_ref().and_then(|s| s.paint.color).unwrap_or((117, 117, 117));
    (c, s.as_ref().map_or(1.0, |s| s.paint.color_alpha.unwrap_or(1.0) * s.paint.opacity.unwrap_or(1.0)))
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the placeholder's font: `::placeholder` font-style, font-weight and an absolute
/// font-size over the field's (the line box stays the field's).
fn placeholder_adv(n: &crate::dom::NodeRef, mut adv: Advancer) -> Advancer {
    if let Some(s) = crate::css::placeholder_style(n) {
        if let Some(i) = s.paint.italic { adv.sel.italic = i; }
        if let Some(w) = s.paint.weight { adv.sel.weight = w.resolve(adv.sel.weight); }
        if let Some(px) = s.paint.font_size.filter(|_| s.paint.font_size_rel.is_none()) { adv.size = px; }
    }
    adv
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the selection's (background, alpha, text colour) for text box `tid`: its
/// `::selection` (`css::selection_style`, inherited) background (opaque unless its alpha says) and colour (else the
/// text's own `own`); with no rule the selection.rs defaults.
fn selection_ink(layout: &LayoutTree, tid: NodeId, own: (u8, u8, u8)) -> ((u8, u8, u8), u8, (u8, u8, u8)) {
    use crate::selection::{HIGHLIGHT, HIGHLIGHT_ALPHA, HIGHLIGHT_TEXT};
    match layout.node_map.get(&tid).and_then(crate::css::selection_style) {
        None => (HIGHLIGHT, HIGHLIGHT_ALPHA, HIGHLIGHT_TEXT),
        Some(s) => {
            let (bg, a) = s.paint.background.map_or((HIGHLIGHT, HIGHLIGHT_ALPHA), |b| (b, (s.paint.bg_alpha.unwrap_or(1.0) * 255.0).round() as u8));
            (bg, a, s.paint.color.unwrap_or(own))
        }
    }
}

// ---- AETHERTABLECOLLAPSEBORDERS (LEDGER SR1274): the collapsed grid lines, painted once per segment centred on the line (named tail block) ----

/// AETHERTABLECOLLAPSEBORDERS (SR1274): whether `id` is a collapsed table or one of its cells, whose borders are the
/// table's grid lines ([`paint_collapsed_borders`]) and are not stroked by the box. Cost on a page without tables: one
/// tag test per painted element (the ancestor walk runs for td / th only, at most 3 parents: tr, row group, table).
fn collapse_owned(layout: &LayoutTree, id: NodeId) -> bool {
    let grid = |n: NodeId| layout.paint_map.get(&n).is_some_and(|p| p.collapse_grid.is_some());
    match layout.node_map.get(&id).and_then(|n| n.as_element().map(|e| e.name.local.as_ref().to_string())).as_deref() {
        Some("table") => grid(id),
        Some("td" | "th") => {
            let mut n = layout.taffy.parent(id);
            for _ in 0..3 {
                let Some(p) = n else { return false };
                if layout.paint_map.contains_key(&p) && layout.node_map.get(&p).and_then(|d| d.as_element().map(|e| e.name.local.as_ref() == "table")) == Some(true) {
                    return grid(p);
                }
                n = layout.taffy.parent(p);
            }
            false
        }
        _ => false,
    }
}

/// AETHERTABLECOLLAPSEBORDERS (SR1274): a collapsed table's grid lines (CSS 2.2 §17.6.2 and Appendix E: after the cell
/// backgrounds), each segment ONCE, centred on its line in its winner's width, colour and alpha: `table::CollapseGrid`
/// holds the winners; the lines sit at the rows' unrounded offsets (taffy rounds the .5 half-border edges of the boxes)
/// plus the grid's column offsets; a segment reaches half the widest crossing segment past each joint, and the
/// segments paint in ascending `collapse_rank` so the winning line owns a corner. Dashed / dotted lines through
/// [`dashes`]; double and the 3D styles paint solid (owed AETHER-TABLE-COLLAPSE-STYLES). (`tx`, `ty`): the table's
/// border-box origin on screen.
#[allow(clippy::too_many_arguments)]
fn paint_collapsed_borders(
    layout: &LayoutTree, table: NodeId, tx: f32, ty: f32, surface: &mut [u8], width: u32, height: u32,
    damage_rects: &[(u32, u32, u32, u32)], clip: Clip,
) {
    use layout_core::table::{collapse_rank, CollapseEdge};
    let Some(g) = layout.paint_map.get(&table).and_then(|p| p.collapse_grid.clone()) else { return };
    if walk_mode() == 1 || g.rows.is_empty() {
        return;
    }
    let (n, nr) = (g.ncols, g.rows.len());
    // Each row's (x, top, bottom) on screen.
    let rowbox: Vec<(f32, f32, f32)> = g
        .rows
        .iter()
        .map(|&r| {
            let (mut x, mut y, mut p) = (tx, ty, Some(r));
            while let Some(b) = p.filter(|&b| b != table) {
                let l = layout.taffy.unrounded_layout(b);
                x += l.location.x;
                y += l.location.y;
                p = layout.taffy.parent(b);
            }
            (x, y, y + layout.taffy.unrounded_layout(r).size.height)
        })
        .collect();
    let line_y = |r: usize| if r < nr { rowbox[r].1 } else { rowbox[nr - 1].2 };
    let row_x = |r: usize| rowbox[r.min(nr - 1)].0;
    let wv = |r: usize, k: usize| if r < nr { g.v[r * (n + 1) + k].map_or(0.0, |e| e.w) } else { 0.0 };
    let wh = |r: usize, c: usize| if c < n { g.h[r * n + c].map_or(0.0, |e| e.w) } else { 0.0 };
    let mut segs: Vec<(CollapseEdge, f32, f32, f32, f32)> = Vec::new();
    for r in 0..nr {
        for k in 0..=n {
            let Some(e) = g.v[r * (n + 1) + k] else { continue };
            let x = row_x(r) + g.cols[k];
            let joint = |r: usize| wh(r, k).max(if k > 0 { wh(r, k - 1) } else { 0.0 }) / 2.0;
            segs.push((e, x - e.w / 2.0, line_y(r) - joint(r), x + e.w / 2.0, line_y(r + 1) + joint(r + 1)));
        }
    }
    for r in 0..=nr {
        for c in 0..n {
            let Some(e) = g.h[r * n + c] else { continue };
            let (y, xr) = (line_y(r), row_x(if r < nr { r } else { r - 1 }));
            let joint = |k: usize| wv(r, k).max(if r > 0 { wv(r - 1, k) } else { 0.0 }) / 2.0;
            segs.push((e, xr + g.cols[c] - joint(c), y - e.w / 2.0, xr + g.cols[c + 1] + joint(c + 1), y + e.w / 2.0));
        }
    }
    segs.sort_by(|a, b| collapse_rank(&a.0).partial_cmp(&collapse_rank(&b.0)).unwrap_or(std::cmp::Ordering::Equal));
    let mut inks: std::collections::HashMap<NodeId, Inherited> = std::collections::HashMap::new();
    for (e, x0, y0, x1, y1) in segs {
        let Some(spec) = layout.paint_map.get(&e.owner) else { continue };
        let Some(sides) = spec.border else { continue };
        let inh = *inks.entry(e.owner).or_insert_with(|| inherited_at(layout, e.owner));
        let side = e.side as usize;
        let Some((_, color)) = layout_core::paint::border_ink(sides, spec.currentcolor, inh.color)[side] else { continue };
        let alpha = (layout_core::css::border_side_alpha_ink(spec, side, inh.color_alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
        let (x0, y0) = (x0.round(), y0.round());
        let (x1, y1) = (x1.round().max(x0 + 1.0), y1.round().max(y0 + 1.0));
        let horizontal = side == 0 || side == 2;
        let (a, b) = if horizontal { (x0, x1) } else { (y0, y1) };
        let spans = match e.style {
            1 => dashes(a, b, 3.0 * e.w, 3.0 * e.w),
            2 => dashes(a, b, e.w, e.w),
            _ => vec![(a, b)],
        };
        for (s0, s1) in spans {
            let (s0, s1) = (s0.round(), s1.round());
            if horizontal {
                fill_rect(s0, y0, s1, y1, color, alpha, surface, width, height, damage_rects, clip);
            } else {
                fill_rect(x0, s0, x1, s1, color, alpha, surface, width, height, damage_rects, clip);
            }
        }
    }
}

// ---- AETHERTEXTINDENTFIRSTLINE (LEDGER SR1282): the inside bullet's place and the ::first-line colour (named tail block) ----

/// AETHERTEXTINDENTFIRSTLINE (SR1282): how far right of its outside place an inside bullet is drawn (css-lists-3 §3.1).
/// `paint_marker` puts a bullet one em left of `content_x`; an inside one starts at the content edge, where layout
/// (`layout_core::inline::marker_inside`) left its advance before the text. 0 for an outside, text or image marker.
fn marker_inside_dx(layout: &LayoutTree, node: taffy::NodeId, adv: &Advancer) -> f32 {
    if layout_core::inline::marker_inside(layout, node) { adv.size } else { 0.0 }
}

/// AETHERTEXTINDENTFIRSTLINE (SR1282): css-pseudo-4 §2.2 `::first-line { color }` (layout/generated.rs
/// `first_line_paint`): a text fragment of IFC root `root` on its first line box takes the first-line colour when its
/// own colour is the root's (inherited through the line; a span with its own colour keeps it). Re-wrap moves the line,
/// so the recolour follows the layout.
fn first_line_recolour(mut i: Inherited, layout: &LayoutTree, root: taffy::NodeId, ifc: &layout_core::inline::InlineLayout, baseline: f32, root_color: (u8, u8, u8)) -> Inherited {
    let Some(c) = layout.paint_map.get(&root).and_then(|p| p.first_line_color) else { return i };
    if i.color == root_color && ifc.lines.first().is_some_and(|&(t, h, _)| baseline >= t && baseline < t + h) {
        i.color = c;
    }
    i
}
