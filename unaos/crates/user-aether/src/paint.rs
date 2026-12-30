// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERMETAL (SR66) M2, LAYOUTCORE (SR76): painting the `layout_core::LayoutTree` — the box tree and line boxes
// the host engine's layout produces — into a back buffer the size of the window, then onto the compositor
// surface. The host's `render/` reads the same tree; this is the subset this window draws, in CSS2 Appendix E
// order per box: background (border box), borders (solid), the list marker, then either the box's line boxes
// (an inline formatting context: inline boxes' backgrounds, text runs at their baselines, underlines, atomic
// inlines placed where the line put them) or its children. Inherited paint (colour, size, weight, italic,
// family, underline) walks down the box tree with the UA defaults the host painter uses (`layout_core`'s
// `default_*`, the link blue). The canvas takes the root's background, or the body's (CSS2 §14.2). The page is
// translated up by the scroll offset and clipped to the window; boxes wholly below it are skipped.
//
// AETHERMETAL M3 (SR96): the interaction's paint. A text fragment carrying a [`Mark`] (the selection, a find
// match, the current find match — keyed by its IFC root and fragment index, built by `ui`) gets its marked bytes'
// line-box band filled first (the caret x of each end measured exactly as the hit test measures it), the glyphs
// on top, and a selection's glyphs again in white (Chromium's highlight, the host's `selection::HIGHLIGHT`
// over white). Over the page: the focused link's outline and the status line (the hovered href, the find bar, a
// flash). No pointer: the compositor's sprite is the one pointer (AETHERPTR, rmbp-ledger B543).
//
// UNAKEYS (rmbp-ledger B552): no colour is spelled here — the page's initial colours are `theme::PAGE_*` and every
// colour over the page (the marks, the status line) is a field of the live `theme::cur()` (Principia's appearance).
//
// AETHER-ELFCAPTION (LEDGER SR434): a push-button `<input>` (type submit / reset / button) paints its caption — the
// host forms paint's push arm (handlers/aether render/mod.rs, AETHERSUBMITCAPTION SR410) on this ring, through the
// SAME `layout_core::button_label` `control_intrinsic` sized the box by: in the element's own font, centred on both
// axes in the content box, clipped to the padding box ([`caption`]).

use alloc::vec::Vec;

use crate::style::{ImgHost, Tree};
use crate::txt::Fonts;
use layout_core::taffy::{self, NodeId};
use layout_core::{DomNode, FontSel, NodeMap};

pub struct Canvas {
    pub px: Vec<u32>,
    pub w: i32,
    pub h: i32,
    /// AETHERELFPANELSCROLL (SR9729): the clip (x0, y0, x1, y1 exclusive) `fill` / `blend` / `image_blit` honour; the
    /// canvas outside `paint`, narrowed to a clipping box's padding box while its content paints ([`clip_to`]).
    pub clip: (i32, i32, i32, i32),
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { px: alloc::vec![0; (w * h) as usize], w, h, clip: (0, 0, w, h) }
    }

    pub fn fill(&mut self, x0: i32, y0: i32, w: i32, h: i32, c: u32) {
        let (xs, ys) = (x0.max(self.clip.0), y0.max(self.clip.1));
        let (xe, ye) = ((x0 + w).min(self.clip.2), (y0 + h).min(self.clip.3));
        for y in ys..ye {
            let row = (y * self.w) as usize;
            for x in xs..xe {
                self.px[row + x as usize] = c;
            }
        }
    }

    pub(crate) fn blend(&mut self, x: i32, y: i32, ink: u32, a: u8) {
        if x >= self.clip.0 && y >= self.clip.1 && x < self.clip.2 && y < self.clip.3 {
            let i = (y * self.w + x) as usize;
            self.px[i] = font_core::ui::blend(self.px[i], ink, a);
        }
    }

    /// How many pixels differ from `bg` — the witness's `painted=`.
    pub fn count_not(&self, bg: u32) -> usize {
        self.px.iter().filter(|&&p| p != bg).count()
    }
}

fn fl(v: f32) -> i32 {
    font_core::fmath::floor(v) as i32
}

fn rgb(c: (u8, u8, u8)) -> u32 {
    ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32
}

/// The inherited paint of a box (text nodes carry their parent's).
#[derive(Clone, Copy)]
pub struct Ink {
    pub color: u32,
    pub size: f32,
    pub sel: FontSel,
    underline: bool,
    /// list-style-type code (css-lists-3; 1 disc, 2 circle, 3 square, 4 decimal …), inherited.
    list: u8, lh: f32, tt: u8, // AETHERIMGALTELF (SR695): inherited line-height multiplier (0 = normal) and text-transform, the host Inherited's pair the alt text paints with
}

/// Inherited paint for every box, root down (also the hit test's font for a text box's caret).
pub fn inks(tree: &Tree) -> NodeMap<Ink> {
    fn walk(tree: &Tree, id: NodeId, inh: Ink, out: &mut NodeMap<Ink>) {
        let mut me = inh;
        if let Some(n) = tree.node_map.get(&id) {
            if let Some(tag) = n.tag() {
                let tag = tag.as_str();
                let p = tree.paint_map.get(&id);
                me.color = p
                    .and_then(|p| p.color)
                    .map(rgb)
                    .unwrap_or(if tag == "a" && n.has_attr("href") { crate::theme::PAGE_LINK } else { inh.color });
                if let Some(fs) = p.and_then(|p| p.used_font_size) {
                    me.size = fs;
                }
                me.sel.weight = p
                    .and_then(|p| p.weight)
                    .map(|w| w.resolve(inh.sel.weight))
                    .unwrap_or_else(|| layout_core::default_weight(tag, inh.sel.weight));
                me.sel.italic = p.and_then(|p| p.italic).unwrap_or_else(|| layout_core::default_italic(tag, inh.sel.italic));
                me.sel.family = p.and_then(|p| p.family).unwrap_or_else(|| layout_core::default_family::<ImgHost>(tag, inh.sel.family));
                me.underline = p.and_then(|p| p.underline).unwrap_or(inh.underline || matches!(tag, "u" | "ins") || (tag == "a" && n.has_attr("href"))); if let Some(v) = p.and_then(|p| p.line_height) { me.lh = v; } if let Some(v) = p.and_then(|p| p.text_transform) { me.tt = v; } // AETHERIMGALTELF (SR695): layout_core's inheritance of the pair (the node's value, else the parent's)
                match tag {
                    "ul" => me.list = 1,
                    "ol" => me.list = 4,
                    _ => {}
                }
                if let Some(ls) = p.and_then(|p| p.list_style) {
                    me.list = ls;
                }
            }
        }
        out.insert(id, me);
        for k in tree.taffy.children(id).unwrap_or_default() {
            walk(tree, k, me, out);
        }
    }
    let mut out = NodeMap::new();
    let root = Ink { color: crate::theme::PAGE_INK, size: 16.0, sel: FontSel::default(), underline: false, list: 1, lh: 0.0, tt: 0 };
    walk(tree, tree.root_node, root, &mut out);
    out
}

/// The canvas colour: the root element's background, else the body's, else white (CSS2 §14.2).
pub fn canvas_bg(tree: &Tree) -> u32 {
    let bg_of = |want: &str| {
        tree.node_map.iter().find_map(|(id, n)| {
            if n.tag().as_deref() != Some(want) {
                return None;
            }
            let p = tree.paint_map.get(id)?;
            p.background.filter(|_| p.bg_alpha.unwrap_or(1.0) >= 0.5).map(rgb)
        })
    };
    bg_of("html").or_else(|| bg_of("body")).unwrap_or(crate::theme::PAGE_BG)
}

struct Cx<'a> {
    tree: &'a Tree,
    inks: &'a NodeMap<Ink>,
    fonts: &'a Fonts,
    marks: &'a NodeMap<Vec<Mark>>,
    scroll: f32, cull: bool, // AETHERELFFIXEDSTICKY (SR9728): the page scroll `placed` holds against; cull below the fold only with no fixed box
}

/// What a mark paints: the selection, a find match, the current find match.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Select,
    Find,
    FindCur,
}

/// Bytes `[s, e)` of fragment `frag` of an IFC are marked.
#[derive(Clone, Copy)]
pub struct Mark {
    pub frag: usize,
    pub s: usize,
    pub e: usize,
    pub kind: MarkKind,
}

/// Paint the page with its top at `-scroll`; `bg` is the canvas colour, `inks` the tree's inherited paint,
/// `marks` the selection and find highlights by IFC root.
pub fn paint(cv: &mut Canvas, tree: &Tree, scroll: f32, bg: u32, fonts: &Fonts, inks: &NodeMap<Ink>, marks: &NodeMap<Vec<Mark>>) {
    cv.fill(0, 0, cv.w, cv.h, bg);
    let cx = Cx { tree, inks, fonts, marks, scroll, cull: tree.fixed_at.is_empty() };
    let root = tree.root_node;
    let (x, y) = tree.taffy.layout(root).map(|l| (l.location.x, l.location.y)).unwrap_or((0.0, 0.0));
    cv.clip = (0, 0, cv.w, cv.h); // AETHERELFPANELSCROLL (SR9729)
    paint_kid(cv, &cx, root, x, y - scroll);
}

fn text(cv: &mut Canvas, cx: &Cx, ink: &Ink, x: f32, baseline: f32, s: &str, w: f32) {
    // AETHER-SPACING-PAINT (owed, read in the code, not run): `draw` places glyphs with no letter- or word-spacing while
    // a fragment's layout width `w` includes it, so the underline on an unjustified spaced line runs past the glyph ink.
    let base = font_core::fmath::round(baseline);
    cx.fonts.0.borrow_mut().draw(x, base, s, ink.sel, ink.size, ink.color, &mut |gx, gy, a| cv.blend(gx, gy, ink.color, a));
    if ink.underline {
        let uy = base as i32 + 1 + (ink.size / 14.0) as i32;
        let th = if ink.size >= 20.0 { 2 } else { 1 };
        cv.fill(fl(x), uy, fl(x + w) - fl(x), th, ink.color);
    }
}

/// The list marker text for item `k` (1-based) in list-style `code`.
fn marker(code: u8, k: usize) -> Option<alloc::string::String> {
    use alloc::string::ToString;
    Some(match code {
        0 => return None,
        2 => "\u{25E6}".to_string(),
        3 => "\u{25AA}".to_string(),
        4..=10 => {
            let mut s = k.to_string();
            s.push('.');
            s
        }
        _ => "\u{2022}".to_string(),
    })
}

/// The first line's baseline of `id` from its border-box top, through first children.
fn first_baseline(tree: &Tree, id: NodeId) -> Option<f32> {
    let l = tree.taffy.layout(id).ok()?;
    if let Some(il) = tree.inline.get(&id) {
        return il.first_baseline.map(|b| b + l.border.top + l.padding.top);
    }
    let k = *tree.taffy.children(id).ok()?.first()?;
    let kl = tree.taffy.layout(k).ok()?;
    first_baseline(tree, k).map(|b| b + kl.location.y)
}

/// AETHERRENDER3 (SR126): paint box `id` with its border box's top-left at (`x`, `y`) on the canvas, through its
/// `filter` (Filter Effects 1 §5) when it has one: the box is drawn as a GROUP — the canvas is snapshotted, the box
/// and its subtree paint ([`paint_box_plain`]), the pixels they changed become a straight-alpha layer padded by the
/// list's reach, the layer runs through the shared raster path (`layout_core::effects::filter_rgba_refs`: svg_core's
/// CSS filter functions, and a `url(#id)` through the page's `<filter>` serialized from the arena's `attrs`), and the
/// result composites source-over onto the snapshot — the host's `render::filter_group` shape. A filter the canvas
/// cannot afford (the snapshot or the layer not allocatable) leaves the box unfiltered.
fn paint_box(cv: &mut Canvas, cx: &Cx, id: NodeId, x: f32, y: f32) {
    let tree = cx.tree; let (x, y) = placed(tree, id, x, y, cx.scroll); // AETHERELFFIXEDSTICKY (SR9728)
    let filter = tree
        .paint_map
        .get(&id)
        .filter(|p| !p.hidden.unwrap_or(false))
        .and_then(|p| p.filter.as_ref())
        .and_then(|f| f.as_deref());
    let (Some(value), Ok(l)) = (filter, tree.taffy.layout(id)) else {
        paint_box_plain(cv, cx, id, x, y);
        return;
    };
    let (w, h) = (l.size.width, l.size.height);
    if (cx.cull && y > cv.h as f32) || tree.taffy.style(id).is_ok_and(|s| s.display == taffy::style::Display::None) {
        return;
    }
    let mut snap: Vec<u32> = Vec::new();
    if snap.try_reserve_exact(cv.px.len()).is_err() {
        paint_box_plain(cv, cx, id, x, y);
        return;
    }
    snap.extend_from_slice(&cv.px);
    paint_box_plain(cv, cx, id, x, y);
    let ink = cx.inks.get(&id).map(|i| (i.color, i.size)).unwrap_or((crate::theme::PAGE_INK, 16.0));
    let fcx = layout_core::effects::FilterCx {
        scale: 1.0,
        font_size: tree.paint_map.get(&id).and_then(|p| p.used_font_size).unwrap_or(ink.1),
        viewport: (cv.w as f32, cv.h as f32),
        color: ((ink.0 >> 16) as u8, (ink.0 >> 8) as u8, ink.0 as u8),
    };
    let resolve = |rid: &str| tree.node_map.get(&id).and_then(|n| layout_core::effects::resolve_filter(n, rid));
    filter_group(cv, &snap, value, &fcx, (x, y, w, h), &resolve);
}

/// AETHERRENDER3 (SR126): the `filter` group of [`paint_box`] — `snap` is the canvas before the box painted, `rect`
/// the box's border box (x, y, w, h, canvas px), the referenced `<filter>`'s bounding box.
fn filter_group(cv: &mut Canvas, snap: &[u32], value: &str, fcx: &layout_core::effects::FilterCx, rect: (f32, f32, f32, f32), resolve: &dyn Fn(&str) -> Option<alloc::string::String>) {
    let (cw, ch) = (cv.w as i64, cv.h as i64);
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, -1i64, -1i64);
    for y in 0..ch {
        let row = (y * cw) as usize;
        for x in 0..cw {
            if cv.px[row + x as usize] != snap[row + x as usize] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 || y1 < y0 {
        return; // the group drew nothing
    }
    let m = layout_core::effects::filter_margin_box(value, fcx, rect.2, rect.3) as i64;
    let (rx0, ry0) = ((x0 - m).max(0), (y0 - m).max(0));
    let (rx1, ry1) = ((x1 + 1 + m).min(cw), (y1 + 1 + m).min(ch));
    let (lw, lh) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize);
    if lw == 0 || lh == 0 {
        return;
    }
    let mut layer: Vec<u8> = Vec::new();
    if layer.try_reserve_exact(lw * lh * 4).is_err() {
        return; // unaffordable: the box stays as painted, unfiltered
    }
    layer.resize(lw * lh * 4, 0);
    for y in 0..lh {
        let row = ((ry0 as usize + y) * cw as usize) + rx0 as usize;
        for x in 0..lw {
            let (c, b) = (cv.px[row + x], snap[row + x]);
            if c != b {
                let o = (y * lw + x) * 4;
                layer[o..o + 4].copy_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
            }
        }
    }
    let bbox = (rect.0 - rx0 as f32, rect.1 - ry0 as f32, rect.2, rect.3);
    if !layout_core::effects::filter_rgba_refs(&mut layer, lw, lh, value, fcx, bbox, resolve) {
        return;
    }
    // the changed pixels return to the backdrop, then the filtered layer composites over it
    for y in y0..=y1 {
        let row = (y * cw) as usize;
        cv.px[row + x0 as usize..=row + x1 as usize].copy_from_slice(&snap[row + x0 as usize..=row + x1 as usize]);
    }
    for y in 0..lh {
        let row = ((ry0 as usize + y) * cw as usize) + rx0 as usize;
        for x in 0..lw {
            let o = (y * lw + x) * 4;
            let b = snap[row + x];
            let (r, g, bl) = layout_core::effects::over(((b >> 16) as u8, (b >> 8) as u8, b as u8), [layer[o], layer[o + 1], layer[o + 2], layer[o + 3]]);
            cv.px[row + x] = ((r as u32) << 16) | ((g as u32) << 8) | bl as u32;
        }
    }
}

/// Paint box `id` (unfiltered) with its border box's top-left at (`x`, `y`) on the canvas.
fn paint_box_plain(cv: &mut Canvas, cx: &Cx, id: NodeId, x: f32, y: f32) {
    let tree = cx.tree;
    let Ok(l) = tree.taffy.layout(id) else { return };
    if tree.taffy.style(id).is_ok_and(|s| s.display == taffy::style::Display::None) {
        return;
    }
    let vh = cv.h as f32;
    if cx.cull && y > vh { // AETHERELFFIXEDSTICKY (SR9728)
        return;
    }
    let p = tree.paint_map.get(&id);
    let hidden = p.and_then(|p| p.hidden).unwrap_or(false);
    let ink = cx.inks.get(&id).copied().unwrap_or(Ink { color: crate::theme::PAGE_INK, size: 16.0, sel: FontSel::default(), underline: false, list: 1, lh: 0.0, tt: 0 });
    let node = tree.node_map.get(&id);
    let (w, h) = (l.size.width, l.size.height);
    if !hidden && y + h >= 0.0 {
        let bgc = p.and_then(|p| p.background).filter(|_| p.and_then(|p| p.bg_alpha).unwrap_or(1.0) >= 0.5).filter(|c| !(*c == layout_core::BUTTON_FACE && node.is_some_and(|n| layout_core::is_image_input(n)))); // AETHERIMAGEINPUTELF (SR683): html.css gives an image input no background, so the UA face is not filled
        if !rounded_deco(cv, p, bgc, x, y, w, h) { // KERNELRADIUSTWIN (SR9679): a rounded box is painted by layout_core's box painter (the host's); a square one keeps this rectangle road
        if let Some(c) = bgc {
            cv.fill(fl(x), fl(y), fl(x + w) - fl(x), fl(y + h) - fl(y), rgb(c));
        }
        let sides = p.and_then(|p| p.border).unwrap_or([None; 4]);
        let col = |i: usize| sides[i].map(|(_, c)| rgb(c)).unwrap_or(ink.color);
        let (xi, yi, wi, hi) = (fl(x), fl(y), fl(x + w) - fl(x), fl(y + h) - fl(y));
        let (bt, br, bb, bl) = (l.border.top, l.border.right, l.border.bottom, l.border.left);
        if bt > 0.0 && sides[0].is_some() {
            cv.fill(xi, yi, wi, bt as i32, col(0));
        }
        if bb > 0.0 && sides[2].is_some() {
            cv.fill(xi, yi + hi - bb as i32, wi, bb as i32, col(2));
        }
        if bl > 0.0 && sides[3].is_some() {
            cv.fill(xi, yi, bl as i32, hi, col(3));
        }
        if br > 0.0 && sides[1].is_some() {
            cv.fill(xi + wi - br as i32, yi, br as i32, hi, col(1));
        }
        }
        // The list marker, outside the content box at the first line's baseline.
        let is_item = p.and_then(|p| p.list_item) == Some(true) || node.and_then(|n| n.tag()).as_deref() == Some("li");
        if is_item {
            let k = tree
                .taffy
                .parent(id)
                .and_then(|pa| tree.taffy.children(pa).ok())
                .map(|sib| {
                    sib.iter()
                        .take_while(|&&s| s != id)
                        .filter(|&&s| tree.node_map.get(&s).and_then(|n| n.tag()).as_deref() == Some("li"))
                        .count()
                        + 1
                })
                .unwrap_or(1);
            if let (Some(m), Some(fb)) = (marker(ink.list, k), first_baseline(tree, id)) {
                let base = y + fb;
                if base > -40.0 && base < vh + 40.0 {
                    let mw = cx.fonts.0.borrow_mut().measure(&m, ink.sel, ink.size);
                    let mx = x + l.border.left + l.padding.left - ink.size * 0.5 - mw;
                    text(cv, cx, &ink, mx, base, &m, mw);
                }
            }
        }
    }
    // Content origin. AETHERELFPANELSCROLL (SR9729): a scroll container's content moves by its offset (hit.rs `walk`'s
    // shift) and a clipping box's content clips to its padding box.
    let (shx, shy) = clip_to(cv, tree, id, x, y);
    let (ox, oy) = (x + shx + l.border.left + l.padding.left, y + shy + l.border.top + l.padding.top);
    if let Some(il) = tree.inline.get(&id) {
        let marks = cx.marks.get(&id);
        for (fi, f) in il.frags.iter().enumerate() {
            match f {
                layout_core::inline::Frag::Box { node, x: fx, y: fy, w: fw, h: fh, .. } => {
                    let bp = tree.paint_map.get(node);
                    if let Some(c) = bp.and_then(|p| p.background).filter(|_| bp.and_then(|p| p.bg_alpha).unwrap_or(1.0) >= 0.5) {
                        let (bx, by) = (ox + fx, oy + fy);
                        cv.fill(fl(bx), fl(by), fl(bx + fw) - fl(bx), fl(by + fh) - fl(by), rgb(c));
                    }
                }
                layout_core::inline::Frag::Text { node, text: s, x: fx, baseline, width } => {
                    let base = oy + baseline;
                    if hidden || base < -40.0 || base > vh + 40.0 {
                        continue;
                    }
                    let tink = cx.inks.get(node).copied().unwrap_or(ink);
                    let span = justify_span(il, fi, *node, *fx, *baseline, *width);
                    // AETHER-JUSTIFY-SPACING (owed): a mark's end edge below is `caret` + `span - width`; `caret` measures no
                    // letter- or word-spacing and `width` does, so on a justified spaced line it stops short of the next piece.
                    let mut white: Option<(f32, &str)> = None;
                    for m in marks.into_iter().flatten().filter(|m| m.frag == fi && m.e > m.s && m.e <= s.len()) {
                        let caret = |b: usize| if b == 0 { 0.0 } else { cx.fonts.0.borrow_mut().measure(&s[..b], tink.sel, tink.size) };
                        let x1 = if m.e == s.len() { ox + fx + caret(m.e) + (span - *width) } else { ox + fx + caret(m.e) };
                        let (x0, x1) = (ox + fx + caret(m.s), x1);
                        let (top, lh) = layout_core::hit::line_of(il, *baseline).map(|(_, t, h)| (t, h)).unwrap_or((baseline - tink.size, tink.size * 1.25));
                        let th = crate::theme::cur();
                        let c = match m.kind {
                            MarkKind::Select => th.sel_bg,
                            MarkKind::Find => th.find_bg,
                            MarkKind::FindCur => th.find_cur_bg,
                        };
                        cv.fill(fl(x0), fl(oy + top), (fl(x1) - fl(x0)).max(1), fl(oy + top + lh) - fl(oy + top), c);
                        if m.kind == MarkKind::Select {
                            white = Some((x0, &s[m.s..m.e]));
                        }
                    }
                    text(cv, cx, &tink, ox + fx, base, s, span);
                    if let Some((x0, part)) = white {
                        let wink = Ink { color: crate::theme::cur().sel_ink, underline: false, ..tink };
                        text(cv, cx, &wink, x0, base, part, 0.0);
                    }
                }
                layout_core::inline::Frag::Atomic { node, x: fx, y: fy } => {
                    paint_kid(cv, cx, *node, ox + fx, oy + fy);
                }
            }
        }
        return;
    }
    // A text box outside any inline formatting context (a control's label): one line from its top.
    if let Some(n) = node.filter(|n| n.is_text()) {
        if !hidden {
            let (a, _, _) = cx.fonts.0.borrow().line_metrics(ink.sel, ink.size);
            let s: alloc::string::String = n.text().split_whitespace().collect::<Vec<_>>().join(" ");
            let tw = cx.fonts.0.borrow_mut().measure(&s, ink.sel, ink.size);
            text(cv, cx, &ink, x, y + a, &s, tw);
        }
        return;
    }
    if !hidden && y + h >= 0.0 { caption(cv, cx, id, &ink, x, y); } // AETHER-ELFCAPTION (SR434)
    for k in tree.taffy.children(id).unwrap_or_default() {
        let Ok(kl) = tree.taffy.layout(k) else { continue };
        paint_kid(cv, cx, k, x + shx + kl.location.x, y + shy + kl.location.y);
    }
}

// ---- AETHERMETAL M3 (SR96): over the page ---------------------------------------------------------------

/// The status line's height (px) at the window's foot: AETHERSCALE (SR190) grows it with the chrome face's line.
pub fn status_h() -> i32 { crate::chrome::metrics().status_h }

/// A 1 px outline (the focused link's text boxes).
pub fn outline(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, c: u32) {
    cv.fill(x, y, w, 1, c);
    cv.fill(x, y + h - 1, w, 1, c);
    cv.fill(x, y, 1, h, c);
    cv.fill(x + w - 1, y, 1, h, c);
}

/// The status line: `s` in the small face on the theme's status band at the window's foot (the hovered href, the
/// find bar, a flash); `accent` turns it to the alert band (the find bar with no match).
/// An `address` (and what it is relative to) follows `s`, shown by [`crate::elide::address`].
pub fn status(cv: &mut Canvas, fonts: &Fonts, s: &str, address: Option<(&str, Option<&str>)>, accent: bool) {
    let th = crate::theme::cur();
    let (y, sh) = (cv.h - status_h(), status_h());
    cv.fill(0, y, cv.w, sh, if accent { th.status_alert } else { th.status_bg });
    cv.fill(0, y, cv.w, 1, th.status_rule);
    let sel = FontSel::default();
    let ink = th.status_ink;
    let mut t = fonts.ui();
    let (a, _, _) = t.line_metrics(sel, crate::chrome::font());
    // FONTSIZE (SR10610): a link may be megabytes long.
    let w = (cv.w - 8) as f32;
    let mut width = |s: &str| t.measure(s, sel, crate::chrome::font());
    let s = match address {
        None => crate::elide::middle(s, w, &mut width),
        Some((a, base)) => {
            let room = w - width(s);
            (alloc::string::String::from(s) + &fonts.3.show(a, base, room, &mut width)).into()
        }
    };
    t.draw(4.0, (y + 2) as f32 + a, &s, sel, crate::chrome::font(), ink, &mut |gx, gy, cov| cv.blend(gx, gy, ink, cov));
}

// ---- AETHER-ELFCAPTION (SR434): a push button's caption ------------------------------------------------------

/// AETHER-ELFCAPTION (SR434): the caption of a push-button `<input>` (type submit / reset / button, trimmed and ASCII
/// case-insensitive as `layout_core::button_label` reads it) with its border box's top-left at (`x`, `y`) — the host
/// forms paint's push arm (render/mod.rs, AETHERSUBMITCAPTION SR410) on this ring. The label is
/// `layout_core::button_label` (the rule `control_intrinsic` sized the box by; an empty label paints nothing), measured
/// and drawn in the element's own font (`ink`: its used size, family and weight, through txt.rs's shaper), centred
/// on both axes in the content box (an overflowing label stays centred: one line, never wrapped; the inked line,
/// ascent + descent, centred as the host's `centered_line_origin_y` does) and clipped to the padding box (html.css
/// `input { overflow: clip }`). Its ink is the element's own `color`, else the page ink (the host's FieldText black).
fn caption(cv: &mut Canvas, cx: &Cx, id: NodeId, ink: &Ink, x: f32, y: f32) {
    let tree = cx.tree;
    let (Some(n), Ok(l)) = (tree.node_map.get(&id), tree.taffy.layout(id)) else { return };
    if n.tag().as_deref() != Some("input") { if crate::style::img_like(n) && !image_blit(cv, cx, id, x, y) { image_alt(cv, cx, id, ink, x, y); } // AETHERIMGELF (SR685): an img's bitmap through the image input's blit; AETHERIMGALTELF (SR695): else layout_core's alt fallback
        return;
    }
    let ty = n.attr("type").unwrap_or_default();
    let image = layout_core::is_image_input(n); if image && image_blit(cv, cx, id, x, y) { return; } // AETHERIMAGEINPUTELF (SR683): the bitmap, else the AltText below
    if !layout_core::is_push_type(&ty) && !image { // AETHERIMAGEINPUTELF (SR683)
        return file_color(cv, cx, id, ink, x, y, &ty); // AETHERFILECOLORPAINT (SR456)
    }
    let value = n.attr("value"); let alt = if image { n.attr("alt") } else { None }; // AETHERIMAGEINPUTELF (SR683)
    let label = if image { layout_core::image_alt_label(alt.as_deref(), value.as_deref()) } else { layout_core::button_label(&ty, value.as_deref()) }; // AETHERIMAGEINPUTELF (SR683): the AltText control_intrinsic sized the box by
    if label.is_empty() {
        return;
    }
    let color = tree.paint_map.get(&id).and_then(|p| p.color).map(rgb).unwrap_or(crate::theme::PAGE_INK);
    // AETHERCAPTIONCORE (SR438): the geometry is layout_core's `caption_box`, the host push arm's rule (its
    // content box, centred line, padding-box clip in f32 as the host's `in_clip`); the baseline adds the
    // half-leading lead from `Fonts::baseline_offset` (read before the borrow_mut below) and rounds as the host.
    // AETHERCAPTIONEXTENTS (SR453): the line centres on txt.rs `extents` (raw, unrounded), as the host's `text_extents`.
    let lead = layout_core::Fonts::baseline_offset(cx.fonts, ink.sel, ink.size, 0.0);
    let mut t = cx.fonts.0.borrow_mut();
    let tw = t.measure(&label, ink.sel, ink.size);
    let (a, d) = t.extents(ink.sel, ink.size);
    let c = layout_core::caption_box(x, y, l.size.width, l.size.height, l.border, l.padding, tw, a, d);
    let base = c.baseline(lead);
    let (px0, py0, px1, py1) = c.clip;
    t.draw(c.x, base, &label, ink.sel, ink.size, color, &mut |gx, gy, cov| {
        let (fx, fy) = (gx as f32, gy as f32);
        if fx >= px0 && fx < px1 && fy >= py0 && fy < py1 {
            cv.blend(gx, gy, color, cov);
        }
    });
}

// ---- AETHERFILECOLORPAINT (SR456): a file input's button and status, a color input's swatch ----------------------

/// AETHERFILECOLORPAINT (SR456): the host render's `paint_file_color` on this ring, for the `<input>` `id` whose
/// border box's top-left is (`x`, `y`) and whose raw type is `ty` (any type but file / color paints nothing). File: the
/// strings from layout_core's `file_label`; the button sub-box (the input's own UA edges round the button caption's
/// width, as `control_intrinsic` sized it) centres the caption through the push caption's ONE rule `caption_box`, and
/// the status text follows 4 px after the button's border box on the same line top; both in the element's font and
/// colour, clipped to the input's padding box, the baseline as `caption` takes it. Color: the `value` attribute (no
/// dirty value on this ring) through layout_core's `parse_color_str`, black when it does not parse, filled in the
/// swatch layout_core's `COLOR_SWATCH` places, with its 1 px frame.
fn file_color(cv: &mut Canvas, cx: &Cx, id: NodeId, ink: &Ink, x: f32, y: f32, ty: &str) {
    let tree = cx.tree;
    let (Some(n), Ok(l)) = (tree.node_map.get(&id), tree.taffy.layout(id)) else { return };
    let ty = ty.trim();
    if ty.eq_ignore_ascii_case("file") {
        let (button, status) = (layout_core::file_label(n.attr("multiple").is_some()).0, layout_core::file_status(n.attr("value").as_deref(), n.attr("multiple").is_some(), 1).into_owned());
        let color = tree.paint_map.get(&id).and_then(|p| p.color).map(rgb).unwrap_or(crate::theme::PAGE_INK);
        let lead = layout_core::Fonts::baseline_offset(cx.fonts, ink.sel, ink.size, 0.0);
        let mut t = cx.fonts.0.borrow_mut();
        let bw = t.measure(button, ink.sel, ink.size);
        let (a, d) = t.extents(ink.sel, ink.size);
        // AETHERFILEUAEDGES (SR459): as the host ring: the button sub-box at the input's content origin (the input has no UA
        // edges), sized and centred by the button's OWN edges, layout_core's `push_button_edges`.
        let (bb, bp) = layout_core::push_button_edges();
        let (ox, oy) = (x + l.border.left + l.padding.left, y + l.border.top + l.padding.top);
        let oh = (l.size.height - l.border.top - l.padding.top - l.border.bottom - l.padding.bottom).max(0.0);
        let btn_bw = bw + bp.left + bb.left + bp.right + bb.right;
        let btn = layout_core::caption_box(ox, oy, btn_bw, oh, bb, bp, bw, a, d);
        let whole = layout_core::caption_box(x, y, l.size.width, l.size.height, l.border, l.padding, 0.0, a, d);
        let base = btn.baseline(lead);
        let (px0, py0, px1, py1) = whole.clip;
        // AETHERFILEFACE (SR463): ButtonFace on the button sub-box only (the input paints none), this ring's push rule: no UA frame.
        cv.fill(fl(ox), fl(oy), fl(ox + btn_bw) - fl(ox), fl(oy + oh) - fl(oy), rgb(layout_core::BUTTON_FACE));
        for (sx, s) in [(btn.x, button), (ox + btn_bw + 4.0, status.as_str())] {
            t.draw(sx, base, s, ink.sel, ink.size, color, &mut |gx, gy, cov| {
                let (fx, fy) = (gx as f32, gy as f32);
                if fx >= px0 && fx < px1 && fy >= py0 && fy < py1 {
                    cv.blend(gx, gy, color, cov);
                }
            });
        }
    } else if ty.eq_ignore_ascii_case("color") {
        let fill = n.attr("value").and_then(|v| layout_core::css::parse_color_str::<ImgHost>(&v)).unwrap_or((0, 0, 0));
        let (ix, iy, frame) = layout_core::COLOR_SWATCH;
        let (x0, y0) = (fl(x + ix), fl(y + iy));
        let (x1, y1) = (fl(x + l.size.width - ix), fl(y + l.size.height - iy));
        if x1 > x0 && y1 > y0 {
            cv.fill(x0, y0, x1 - x0, y1 - y0, rgb(frame));
            cv.fill(x0 + 1, y0 + 1, x1 - x0 - 2, y1 - y0 - 2, rgb(fill));
        }
    }
}

// ---- AETHERIMAGEINPUTELF (LEDGER SR683): an image input's bitmap (named tail block) ----

/// AETHERIMAGEINPUTELF (SR683): the host render's img blit for an image input (AETHERIMAGEINPUTFETCH SR461) on this ring:
/// the decoded bitmap `style::with_image` holds for box `id`'s node (parts.rs fetched it), drawn into the
/// content box (the border box: ua_control gives an image input no UA edges) whose border box's top-left is (`x`, `y`),
/// nearest-sampled to the box layout_core's img rule sized (object-fit is not read: the initial `fill`), clipped to the
/// canvas; straight alpha 255 is stored, 0 < a < 255 blends over what is there. True when a bitmap was drawn, so
/// `caption` paints no text over it (SR461's `image_painted`); false leaves the AltText caption.
fn image_blit(cv: &mut Canvas, cx: &Cx, id: NodeId, x: f32, y: f32) -> bool {
    let tree = cx.tree;
    let (Some(n), Ok(l)) = (tree.node_map.get(&id), tree.taffy.layout(id)) else { return false };
    let (ox, oy) = (x + l.border.left + l.padding.left, y + l.border.top + l.padding.top);
    let ow = l.size.width - l.border.left - l.padding.left - l.border.right - l.padding.right;
    let oh = l.size.height - l.border.top - l.padding.top - l.border.bottom - l.padding.bottom;
    let drawn = crate::style::with_image(n, |p| {
        let img = &p.img;
        let (x0, y0, x1, y1) = (fl(ox), fl(oy), fl(ox + ow), fl(oy + oh));
        let (dw, dh) = ((x1 - x0) as i64, (y1 - y0) as i64);
        if dw <= 0 || dh <= 0 {
            return;
        }
        let (iw, ih) = (img.width as i64, img.height as i64);
        for dy in y0.max(cv.clip.1)..y1.min(cv.clip.3) { // AETHERELFPANELSCROLL (SR9729): the clip, not only the canvas
            let sy = (((dy - y0) as i64 * ih) / dh).min(ih - 1);
            for dx in x0.max(cv.clip.0)..x1.min(cv.clip.2) {
                let sx = (((dx - x0) as i64 * iw) / dw).min(iw - 1);
                let o = ((sy * iw + sx) * 4) as usize;
                let (r, g, b, a) = (img.rgba[o], img.rgba[o + 1], img.rgba[o + 2], img.rgba[o + 3]);
                let c = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
                if a == 255 {
                    cv.px[(dy * cv.w + dx) as usize] = c;
                } else if a > 0 {
                    cv.blend(dx, dy, c, a);
                }
            }
        }
    });
    drawn.is_some()
}

// ---- AETHERIMGALTELF (LEDGER SR695): a failed img's alt text, the host's paint_img_alt (named tail block) ----

/// AETHERIMGALTELF (SR695): the alt fallback's frame colour, 1px solid silver. layout_core exports no constant; the source
/// is the host's `paint_img_alt` (handlers/aether render/mod.rs, AETHERIMGALT SR681) literal (AETHER-IMG-ALT-FRAME-CONST owed).
const ALT_FRAME: (u8, u8, u8) = (192, 192, 192);

/// AETHERIMGALTELF (SR695): the host render's `paint_img_alt` on this ring, for the `<img>` box `id` whose border box's
/// top-left is (`x`, `y`) and whose bitmap `image_blit` did not draw: what layout_core's ONE rule `img_fallback_of` says
/// (its state from `ImgHost::img_state`), over the content box (cx, cy, cw, ch). InlineAlt: the alt as the one line
/// `img_alt_extent` sized the box by, at (cx, cy). BoxedAlt with `frame`: the 1px silver border on the content box's edges
/// (when it is at least 2 x 2), the text after the 16px icon's slot (`broken_icon` SR702) at (cx + 2 + 16, cy + 2), clipped 1px in;
/// without `frame` the text at (cx, cy). The text is text-transformed (`ink.tt`) and drawn in the element's font and
/// inherited colour, its baseline the half-leading rule `Fonts::baseline_offset` under the inherited line height (`ink.lh`)
/// as the host's `draw_lines`, clipped to the (inset) content box; one line, never wrapped (AETHER-IMG-ALT-INLINE-WRAP owed).
fn image_alt(cv: &mut Canvas, cx: &Cx, id: NodeId, ink: &Ink, x: f32, y: f32) {
    let Ok(l) = cx.tree.taffy.layout(id) else { return };
    let (bx, by) = (x + l.border.left + l.padding.left, y + l.border.top + l.padding.top);
    let bw = (l.size.width - l.border.left - l.padding.left - l.border.right - l.padding.right).max(0.0);
    let bh = (l.size.height - l.border.top - l.padding.top - l.border.bottom - l.padding.bottom).max(0.0);
    let (alt, tx, ty, inset) = match layout_core::img_fallback_of(cx.tree, id) {
        layout_core::ImgFallback::None => return,
        layout_core::ImgFallback::InlineAlt(t) => return image_alt_lines(cv, cx, id, ink, &t, bx, by, bw, bh),
        layout_core::ImgFallback::BoxedAlt { text, frame, icon } => {
            if frame && bw >= 2.0 && bh >= 2.0 {
                let c = rgb(ALT_FRAME);
                let (x0, y0, x1, y1) = (fl(bx), fl(by), fl(bx + bw), fl(by + bh));
                cv.fill(x0, y0, x1 - x0, 1, c);
                cv.fill(x0, y1 - 1, x1 - x0, 1, c);
                cv.fill(x0, y0 + 1, 1, y1 - y0 - 2, c);
                cv.fill(x1 - 1, y0 + 1, 1, y1 - y0 - 2, c);
            }
            if icon { let o = if frame { 0.0 } else { 2.0 }; broken_icon(cv, bx - o, by - o, bw + 2.0 * o, bh + 2.0 * o); } // AETHERIMGBROKENICON (SR702): the icon in its slot
            if frame { (text, bx + 2.0 + 16.0, by + 2.0, 1.0) } else { (text, bx, by, 0.0) }
        }
    };
    if alt.is_empty() {
        return;
    }
    let text = <ImgHost as layout_core::Host>::transform_text(&alt, ink.tt);
    let (px0, py0, px1, py1) = (bx + inset, by + inset, bx + bw - inset, by + bh - inset);
    let lead = layout_core::Fonts::baseline_offset(cx.fonts, ink.sel, ink.size, ink.lh);
    let base = font_core::fmath::round(ty + lead);
    let color = ink.color;
    cx.fonts.0.borrow_mut().draw(tx, base, &text, ink.sel, ink.size, color, &mut |gx, gy, cov| {
        let (fx, fy) = (gx as f32, gy as f32);
        if fx >= px0 && fx < px1 && fy >= py0 && fy < py1 {
            cv.blend(gx, gy, color, cov);
        }
    });
}

// ---- AETHERIMGBROKENICON (LEDGER SR702): the broken-image icon in a boxed alt's slot, the host's paint_broken_icon (named tail block) ----

/// AETHERIMGBROKENICON (SR702): `image_alt`'s BoxedAlt with `icon`: layout_core's ONE description `BROKEN_ICON`, each
/// rect through `Canvas::fill` (opaque, in order) at the content box (bx, by, bw, bh) plus 2, 2, each rect cut to the
/// container's padding box (the content box inset 1) as the host's `paint_broken_icon` clips it.
fn broken_icon(cv: &mut Canvas, bx: f32, by: f32, bw: f32, bh: f32) {
    let (cx0, cy0, cx1, cy1) = (fl(bx) + 1, fl(by) + 1, fl(bx + bw) - 1, fl(by + bh) - 1);
    let (ox, oy) = (fl(bx) + 2, fl(by) + 2);
    for r in layout_core::BROKEN_ICON {
        let (x0, y0) = ((ox + r.x as i32).max(cx0), (oy + r.y as i32).max(cy0));
        let (x1, y1) = ((ox + r.x as i32 + r.w as i32).min(cx1), (oy + r.y as i32 + r.h as i32).min(cy1));
        if x1 > x0 && y1 > y0 {
            cv.fill(x0, y0, x1 - x0, y1 - y0, rgb(r.fill));
        }
    }
}

// ---- AETHERIMGALTINLINEWRAP (LEDGER SR707): an InlineAlt img's alt text wrapped at its box width (named tail block) ----

/// AETHERIMGALTINLINEWRAP (SR707): `image_alt`'s InlineAlt arm, the host's `paint_img_alt_lines` on this ring: the alt
/// text (text-transformed, `ink.tt`) from the content box's origin (`bx`, `by`), broken by layout_core's
/// `Fonts::break_lines` (the breaker `measure_text_run` sized the box with) at the box's UNROUNDED content width + 0.01,
/// each line drawn as SR695 draws its one line: `fonts.draw` at the half-leading baseline (`Fonts::baseline_offset` under
/// `ink.lh`) plus the line's index times `Fonts::line_height`, clipped to the content box (`bw` x `bh`).
#[allow(clippy::too_many_arguments)]
fn image_alt_lines(cv: &mut Canvas, cx: &Cx, id: NodeId, ink: &Ink, alt: &str, bx: f32, by: f32, bw: f32, bh: f32) {
    if alt.is_empty() {
        return;
    }
    let Ok(l) = cx.tree.taffy.layout(id) else { return };
    let text = <ImgHost as layout_core::Host>::transform_text(alt, ink.tt); let rtl = layout_core::is_rtl(cx.tree, id); broken_icon(cv, (if rtl { bx + bw - layout_core::INLINE_ICON_ADVANCE } else { bx }) - 2.0, by - 2.0, 20.0, 20.0);
    let edges = l.border.left + l.padding.left + l.border.right + l.padding.right;
    let wrap = (cx.tree.taffy.unrounded_layout(id).size.width.max(l.size.width) - edges).max(0.0) + 0.01;
    let adv = layout_core::Adv::new(ink.sel, ink.size, 0.0);
    let n = layout_core::icon_indents(layout_core::Fonts::line_height(cx.fonts, ink.sel, ink.size, ink.lh)); let lines = layout_core::Fonts::break_lines(cx.fonts, &text, &layout_core::TextMode::default(), &adv, wrap.max(1.0), layout_core::INLINE_ICON_ADVANCE, n, false);
    let lead = layout_core::Fonts::baseline_offset(cx.fonts, ink.sel, ink.size, ink.lh);
    let lh = layout_core::Fonts::line_height(cx.fonts, ink.sel, ink.size, ink.lh);
    let (px0, py0, px1, py1) = (bx, by, bx + bw, by + bh);
    let color = ink.color;
    for (i, line) in lines.iter().enumerate() {
        let base = font_core::fmath::round(by + i as f32 * lh + lead);
        cx.fonts.0.borrow_mut().draw(bx + if i < n && !rtl { layout_core::INLINE_ICON_ADVANCE } else { 0.0 }, base, &line.text, ink.sel, ink.size, color, &mut |gx, gy, cov| {
            let (fx, fy) = (gx as f32, gy as f32);
            if fx >= px0 && fx < px1 && fy >= py0 && fy < py1 {
                cv.blend(gx, gy, color, cov);
            }
        });
    }
}

// ---- AETHERELFPANELSCROLL (LEDGER SR9729): a scroll container's content shifted by its offset and clipped to its padding box (named tail block) ----

/// AETHERELFPANELSCROLL (SR9729): paint child box `id` at (`x`, `y`) and give the caller back its clip, so a child's
/// narrowing ([`clip_to`]) never reaches its siblings, its parent, or the overlay painted after the page.
fn paint_kid(cv: &mut Canvas, cx: &Cx, id: NodeId, x: f32, y: f32) {
    let saved = cv.clip;
    paint_box(cv, cx, id, x, y);
    cv.clip = saved;
}

/// AETHERELFPANELSCROLL (SR9729): at box `id`'s content origin (its border box's top-left at `x`, `y`): when the box clips
/// (`PaintStyle::clip`, overflow != visible, the flag the host painter clips children by) the canvas clip narrows to its
/// padding box (`layout_core::scroll::client_rect`, unshifted); returns the shared `layout_core::scroll::content_shift`
/// (minus the offset `scroll::set_offset` stored, zero for a box that is not a scroll container).
fn clip_to(cv: &mut Canvas, tree: &Tree, id: NodeId, x: f32, y: f32) -> (f32, f32) {
    if tree.paint_map.get(&id).and_then(|p| p.clip).unwrap_or(false) {
        let (px, py, pw, ph) = layout_core::scroll::client_rect(tree, id);
        let (x0, y0, x1, y1) = (fl(x + px), fl(y + py), fl(x + px + pw), fl(y + py + ph));
        cv.clip = (cv.clip.0.max(x0), cv.clip.1.max(y0), cv.clip.2.min(x1), cv.clip.3.min(y1));
    }
    layout_core::scroll::content_shift(tree, id)
}

// ---- AETHERELFFIXEDSTICKY (LEDGER SR9728): position fixed and sticky boxes placed (named tail block) ----

/// AETHERELFFIXEDSTICKY (SR9728): the canvas origin of box `id` whose parent-chain origin is (`x`, `y`) at page scroll
/// `scroll`. `position: fixed` with a `LayoutTree::fixed_at` record: that viewport origin per pinned axis (the canvas is
/// the viewport, so the box ignores the scroll; the record `layout_core::scroll::box_origin` re-bases on). `position:
/// sticky`: plus its OWN hold, layout_core's one rule `scroll::sticky_hold` against its nearest scrollport (the ancestors'
/// holds are already in (`x`, `y`) through the recursion). l3-join (SR9870): since SR9729 a panel scrolls on this ring
/// (`wheel_panels` -> `scroll::scroll_by` -> `set_offset`), so that port is `scroll::sticky_scroller`'s panel when there
/// is one, else the page; `sticky_hold` reads the panel's offset through `box_origin` / `content_shift`, the same shift
/// `paint_box_plain` already added to (`x`, `y`) through `clip_to`. Every other box is where it was.
fn placed(tree: &Tree, id: NodeId, x: f32, y: f32, scroll: f32) -> (f32, f32) {
    match tree.paint_map.get(&id).and_then(|p| p.position_kind) {
        Some(3) => tree.fixed_at.get(&id).map_or((x, y), |&(fx, fy)| (fx.unwrap_or(x), fy.unwrap_or(y))),
        Some(4) => {
            let (hx, hy) = layout_core::scroll::sticky_hold(tree, id, (0.0, scroll), tree.viewport);
            (x + hx, y + hy)
        }
        _ => (x, y),
    }
}

/// AETHERELFFIXEDSTICKY (SR9728): how far [`paint`] moves box `id` from its flow place (the place
/// `layout_core::hit::text_boxes` records) at page scroll `scroll`, in document space: layout_core's painted origin
/// (`box_origin_painted`: every sticky hold, the fixed re-base at the scroll) minus its origin at scroll 0. A hit or an
/// outline over a text box subtracts / adds this for the box's IFC root so it lands where the box is painted.
pub fn held_shift(tree: &Tree, id: NodeId, scroll: f32) -> (f32, f32) {
    let (Some((px, py)), Some((fx, fy))) = (layout_core::scroll::box_origin_painted(tree, id, (0.0, scroll), tree.viewport), layout_core::scroll::box_origin(tree, id, (0.0, 0.0))) else {
        return (0.0, 0.0);
    };
    (px - fx, py - fy)
}

/// AETHERELFFIXEDSTICKY (SR9728): the tree has a box [`placed`] can move (a recorded fixed box or a sticky one).
pub fn has_holders(tree: &Tree) -> bool {
    !tree.fixed_at.is_empty() || tree.paint_map.values().any(|p| p.position_kind == Some(4))
}

// ---- KERNELRADIUSTWIN (LEDGER SR9679): rounded boxes through layout_core's box painter (named tail block) ----

/// The background and borders of a box with any nonzero corner radius, painted by `layout_core::boxpaint::paint` —
/// the host renderer's painter, fed the SAME `PaintStyle` values the host passes (render/mod.rs's background and
/// border calls): `(radius, radius_v)`, so circular and elliptical corners (SR1195) both reach this ring. The host's
/// order: the background with no sides, then the sides with no background; the sides from `PaintStyle.border` (width
/// above 0) and `border_style`, alpha 1 (this ring reads no colour alpha). `bg` is the caller's filtered background.
/// The blend is the host's: alpha >= 0.999 writes the pixel, above 0 it blends at round(alpha * 255). Returns false
/// (nothing painted) for a box with square corners, which keeps the rectangle road.
fn rounded_deco(cv: &mut Canvas, p: Option<&layout_core::PaintStyle<crate::style::ImgHost>>, bg: Option<(u8, u8, u8)>, x: f32, y: f32, w: f32, h: f32) -> bool {
    let Some(p) = p else { return false };
    let r = p.radius.unwrap_or([0.0; 4]);
    if r.iter().chain(p.radius_v.iter().flatten()).all(|v| *v == 0.0) {
        return false;
    }
    let (cw, ch) = (cv.w.max(0) as u32, cv.h.max(0) as u32);
    let mut put = |px: u32, py: u32, c: (u8, u8, u8), a: f32| {
        let (px, py) = (px as i32, py as i32);
        if a >= 0.999 {
            // l3-join (SR9870): the direct write honours SR9729's clip as `Canvas::blend` does, so a rounded box inside a
            // scrolled panel stays inside the panel's padding box (the clip is always inside the canvas).
            if px >= cv.clip.0 && py >= cv.clip.1 && px < cv.clip.2 && py < cv.clip.3 {
                cv.px[(py * cv.w + px) as usize] = rgb(c);
            }
        } else if a > 0.0 {
            cv.blend(px, py, rgb(c), layout_core::fmath::round(a * 255.0) as u8);
        }
    };
    if bg.is_some() {
        layout_core::boxpaint::paint(x, y, w, h, (r, p.radius_v), [None; 4], bg, cw, ch, &mut put);
    }
    if let Some(sides) = p.border {
        let styles = p.border_style.unwrap_or([0; 4]);
        let mut bs: [layout_core::boxpaint::Side; 4] = [None; 4];
        for i in 0..4 {
            bs[i] = sides[i].filter(|(sw, _)| *sw > 0.0).map(|(sw, c)| (sw, c, styles[i], 1.0));
        }
        layout_core::boxpaint::paint(x, y, w, h, (r, p.radius_v), bs, None, cw, ch, &mut put);
    }
    true
}

/// The gate's measurement (x86-aether.spec `:: AETHER: radius`): `tree` painted on a white `cv` from its top, then row
/// 0's first non-white x, column 0's first non-white y (-1 when none) and the non-white count; with the first box's
/// cascaded `(radius, radius_v)` that carries a vertical radius.
pub fn radius_probe(cv: &mut Canvas, tree: &Tree, fonts: &Fonts, inks: &NodeMap<Ink>) -> (i64, i64, i64, Option<([f32; 4], [f32; 4])>) {
    let white = rgb((255, 255, 255));
    paint(cv, tree, 0.0, white, fonts, inks, &NodeMap::new());
    let row0 = (0..cv.w).find(|&x| cv.px[x as usize] != white).map_or(-1, |x| x as i64);
    let col0 = (0..cv.h).find(|&y| cv.px[(y * cv.w) as usize] != white).map_or(-1, |y| y as i64);
    let radii = tree.paint_map.iter().find_map(|(_, p)| Some((p.radius?, p.radius_v?)));
    (row0, col0, cv.count_not(white) as i64, radii)
}

// ---- AETHERJUSTIFYDECO (LEDGER SR10083): a justified fragment's decoration and marks span its stretched gap (named tail block) ----

/// AETHERJUSTIFYDECO (SR10083): the width text fragment `fi` of `il` (`node`, at `x` on `baseline`, natural `width`)
/// occupies up to the next fragment on its line. layout_core's `justify_line` splits one node's line chunk into word
/// (or, inter-character, cluster) pieces and moves every piece after a gap by the gap's share, so the stretch lands
/// between this fragment's natural end and the next piece of the SAME node on the SAME line: Chromium adds it to the
/// space's (or the character's) advance, and its underline and selection / find rect paint over it. Here the
/// underline is drawn to `span`, so it reaches the next piece; a mark ending at the fragment's end is drawn to the
/// painter's caret plus `span - width`, and the caret measures no letter- or word-spacing while `width` includes it,
/// so under letter- or word-spacing that mark stops short of the next piece by the spacing it leaves out
/// (AETHER-JUSTIFY-SPACING owed, read in the code, not run). Any other
/// neighbour (another node: its Open's margin-left sits in that gap too, inline.rs; a new line; a box or an atomic)
/// leaves the natural width (AETHER-JUSTIFY-DECO-XNODE owed: the cross-node stretch needs layout_core to carry it).
/// A vertical-rl / vertical-lr IFC also leaves the natural width: its `text-orientation: upright` cells are separate
/// same-node fragments whose centring offset sits in the same gap on an unjustified line, so a vertical line paints as
/// before; a JUSTIFIED vertical line therefore keeps its holes at every stretched gap (AETHER-JUSTIFY-VERTICAL owed,
/// read in the code, not run). A mark ending at the fragment's end adds only `span - width` (0.0 when nothing is
/// stretched) to the painter's own caret, so an unjustified line under letter- or word-spacing keeps its highlight on
/// the glyphs.
fn justify_span(il: &layout_core::inline::InlineLayout, fi: usize, node: NodeId, x: f32, baseline: f32, width: f32) -> f32 {
    // AETHER-JUSTIFY-VERTICAL (owed): a justified vertical-rl / vertical-lr line keeps its holes; this returns its natural width.
    if matches!(il.vertical, layout_core::writing::VERTICAL_RL | layout_core::writing::VERTICAL_LR) { return width; }
    match il.frags.get(fi + 1) {
        Some(layout_core::inline::Frag::Text { node: n, x: nx, baseline: nb, .. }) if *n == node && (*nb - baseline).abs() < 0.01 && *nx > x + width => *nx - x,
        _ => width,
    }
}
