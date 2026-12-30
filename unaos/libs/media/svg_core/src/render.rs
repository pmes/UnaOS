//! The renderer: walks the document (SVG 2 §3 "Rendering Model"), computing styles as it descends, and paints
//! each graphics element in document order onto a premultiplied canvas. Group effects (`opacity`, `clip-path`,
//! `mask`) render into an offscreen layer that is clipped/masked and composited with source-over (§3.6).
//! `<use>` instantiates its target with the `use` element as the style parent (§5.6); `<symbol>` and nested
//! `<svg>` establish viewports (§8.2) with `overflow` clipping; `<switch>` picks its first passing child.

use crate::budget::{Budget, Kept, Meter, cost};
use crate::fmath::{ceil, sqrt};
use crate::geom::{self, Path, Rect, Transform, parse_par, parse_path_in, parse_transform, parse_view_box, view_box_transform};
use crate::paint::{Shader, Spread, Stop, premul};
use crate::raster::{Coverage, FillRule, Mask, Pixmap, fill_coverage_in, fill_polys_in};
use crate::stroke::{StrokeStyle, normalize_dashes, stroke_polys_in};
use crate::style::{self, Axis, Length, Paint, Props, Style, get, parse_func_iri, parse_length, resolve};
use crate::xml::{Document, Kind};
use crate::{Options, text};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

const MAX_DEPTH: usize = 48;
/// The longest `href` chain a gradient or pattern is read through.
const MAX_CHAIN: usize = 64;
const TEXT_AAA: bool = true;
/// Measured against Chromium: bilinear beats Mitchell (1/3, 1/3) and Catmull-Rom on the image corpus, so
/// the cubic path stays off.
const IMAGE_CUBIC: Option<(f32, f32)> = None;
const TEXT_GAMMA: bool = false;

/// Skia's A8 glyph-mask pre-blend for dark text as Chromium on Linux configures it (contrast 0.2, gamma 1.2;
/// measured by FONTCORE SR48 against Chromium).
fn text_gamma(v: u8) -> u8 {
    if v == 0 || v == 255 {
        return v;
    }
    let a = v as f64 / 255.0;
    let c = (a + 0.2 * a * (1.0 - a)).min(1.0);
    let o = 1.0 - crate::fmath::powf(1.0 - c, 1.0 / 1.2);
    (o * 255.0 + 0.5) as u8
}

/// Coordinate context: the user→device transform and the nearest viewport's size (for percentages).
#[derive(Clone, Debug)]
pub struct Ctx {
    pub ts: Transform,
    pub vw: f64,
    pub vh: f64,
    pub style: Style,
    /// Context element paints for `context-fill` / `context-stroke` (markers, use).
    pub ctx_fill: Option<Box<Paint>>,
    pub ctx_stroke: Option<Box<Paint>>,
    /// The context element itself: its bbox, coordinate system and style, which paint servers referenced
    /// through context-fill/context-stroke resolve against (SVG 2 §13.3).
    pub ctx_elem: Option<Box<CtxElem>>,
}

impl Ctx {
    /// This context with another transform and style, on the heap: the walk's frames hold a pointer.
    #[inline(never)]
    pub(crate) fn boxed(&self, ts: Transform, style: Style) -> Box<Ctx> {
        Box::new(Ctx { ts, vw: self.vw, vh: self.vh, style, ctx_fill: self.ctx_fill.clone(), ctx_stroke: self.ctx_stroke.clone(), ctx_elem: self.ctx_elem.clone() })
    }

    /// A context that takes nothing from an element around it (the content of a pattern, a clip, a mask).
    #[inline(never)]
    pub(crate) fn bare(ts: Transform, vw: f64, vh: f64, style: Style) -> Box<Ctx> {
        Box::new(Ctx { ts, vw, vh, style, ctx_fill: None, ctx_stroke: None, ctx_elem: None })
    }
}

#[derive(Clone, Debug)]
pub struct CtxElem {
    pub bbox: Option<Rect>,
    pub ts: Transform,
    pub vw: f64,
    pub vh: f64,
    pub style: Style,
}

pub struct Renderer<'a> {
    pub doc: &'a Document,
    pub props: &'a [Props],
    pub opts: &'a Options<'a>,
    pub w: usize,
    pub h: usize,
    pub(crate) depth: usize,
    /// Elements currently being instantiated (use targets, patterns, clip paths, masks, markers): cycle guard.
    active: Vec<usize>,
    /// Elements whose filter is being evaluated: one rendered again inside its own filter (feImage) renders
    /// unfiltered there (Chromium breaks the cycle at the inner reference).
    pub filtering: Vec<usize>,
    /// Root element font size and line height (for `rem`/`rlh`), and the initial containing block in CSS px
    /// (for viewport units).
    pub root_font: f64,
    pub root_lh: f64,
    pub icb: (f64, f64),
    /// What this render may still cost; shared by every renderer made for a part of it.
    pub m: Rc<Meter>,
}

pub enum ClipResult {
    Mask(Kept<Mask>),
    /// The reference is invalid: render as if `clip-path`/`mask` were not specified.
    Ignore,
    /// Nothing is rendered (e.g. an objectBoundingBox clip on an element with an empty bbox).
    Nothing,
}

fn num_attr(n: &crate::xml::Node, a: &str) -> Option<Length> {
    n.attr(a).and_then(parse_length)
}

/// `true` when the conditional processing attributes (SVG 2 §5.8) pass.
fn conditions_pass(n: &crate::xml::Node, langs: &[&str]) -> bool {
    if let Some(e) = n.attr("requiredExtensions") {
        // No extensions are supported; an empty string is false too (SVG 2).
        let _ = e;
        return false;
    }
    if let Some(f) = n.attr("requiredFeatures") {
        // SVG 2 dropped requiredFeatures; browsers treat it as always true except an empty value.
        if f.trim().is_empty() {
            return false;
        }
    }
    if let Some(l) = n.attr("systemLanguage") {
        let ok = l.split(',').map(|s| s.trim()).any(|tag| {
            !tag.is_empty()
                && langs.iter().any(|ul| {
                    let p = tag.split('-').next().unwrap_or(tag);
                    ul.eq_ignore_ascii_case(tag) || ul.split('-').next().unwrap_or(ul).eq_ignore_ascii_case(p)
                })
        });
        if !ok {
            return false;
        }
    }
    true
}

/// CSS transform functions → the SVG transform grammar (units stripped, angles in degrees).
fn parse_css_transform(s: &str) -> Option<Transform> {
    let mut out = alloc::string::String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || c == b'.' || ((c == b'-' || c == b'+') && i + 1 < b.len() && (b[i + 1].is_ascii_digit() || b[i + 1] == b'.')) {
            let mut j = i;
            let v = geom::number(b, &mut j)?;
            let mut k = j;
            while k < b.len() && b[k].is_ascii_alphabetic() {
                k += 1;
            }
            let unit = &s[j..k];
            let v = match unit {
                "" | "px" | "deg" => v,
                "rad" => v * 180.0 / core::f64::consts::PI,
                "grad" => v * 0.9,
                "turn" => v * 360.0,
                _ => return None,
            };
            // Five bytes (`9e307`) are three hundred digits written out: past this it is no transform (SR10653).
            if out.len() > 1 << 14 {
                return None;
            }
            out.push_str(&alloc::format!("{v}"));
            i = k;
        } else {
            out.push(c as char);
            i += 1;
        }
    }
    let out = out.replace("translateX(", "translate(").replace("scaleX(", "scale(");
    parse_transform(&out)
}

impl<'a> Renderer<'a> {
    pub fn new(doc: &'a Document, props: &'a [Props], opts: &'a Options<'a>, w: usize, h: usize) -> Self {
        Self::with_meter(doc, props, opts, w, h, Meter::new(Budget::unstated()))
    }

    /// [`Renderer::new`] within a budget.
    pub fn with_meter(doc: &'a Document, props: &'a [Props], opts: &'a Options<'a>, w: usize, h: usize, m: Rc<Meter>) -> Self {
        Renderer { doc, props, opts, w, h, depth: 0, active: Vec::new(), filtering: Vec::new(), root_font: 16.0, root_lh: 16.0 * 1.2, icb: (w as f64, h as f64), m }
    }

    /// The computed style of `node` under `parent`, paid for: every visit of an element passes here, however it was
    /// reached (its place in the tree, a `use`, a pattern, a mask, a bounding box), so this is what counts them. Past the
    /// budget the element is `display: none`.
    #[inline(never)]
    pub fn style_of(&self, parent: &Style, node: usize) -> Style {
        let n = &self.doc.nodes[node];
        let text = n.attrs.iter().map(|a| a.value.len() + 5).sum::<usize>() + self.props[node].iter().map(|p| p.1.len() + 5).sum::<usize>();
        // A level holds some six copies of its style.
        let copies = parent.heap().saturating_mul(6);
        if !self.m.level() || !self.m.spend(cost::ELEMENT + (text as u64).saturating_mul(cost::TEXT) + copies as u64 / 4) || !self.m.room(copies) {
            return Style { display_none: true, ..Style::default() };
        }
        Style::compute(parent, &self.props[node])
    }

    /// Coverage of a user-space path under `ts`.
    #[inline(never)]
    fn cover(&self, p: &Path, ts: &Transform, rule: FillRule, aa: bool) -> Option<Coverage> {
        fill_coverage_in(&p.transform_in(ts, &self.m)?, rule, self.w, self.h, aa, &self.m)
    }

    /// Coverage of an axis-aligned user-space rectangle: what the viewports, markers and masks clip to.
    pub(crate) fn cover_rect(&self, x: f64, y: f64, w: f64, h: f64, ts: &Transform) -> Option<Coverage> {
        let mut r = Path::new();
        r.move_to(x, y);
        r.line_to(x + w, y);
        r.line_to(x + w, y + h);
        r.line_to(x, y + h);
        r.close();
        self.cover(&r, ts, FillRule::NonZero, true)
    }

    /// A layer of the canvas's size, its clearing and its compositing paid for.
    pub(crate) fn group(&self) -> Option<Kept<Pixmap>> {
        if !self.m.spend_n(self.w * self.h, cost::COMPOSITE) {
            return None;
        }
        self.m.layer(self.w, self.h)
    }

    /// Elements being instantiated (the cycle guard), for resources rendered out of place (feImage).
    pub fn active_push(&mut self, n: usize) {
        self.active.push(n);
    }
    pub fn active_pop(&mut self) {
        self.active.pop();
    }
    pub fn is_active(&self, n: usize) -> bool {
        self.active.contains(&n)
    }

    /// A renderer for an offscreen raster of another size (one level deeper).
    pub fn sub(&self, w: usize, h: usize) -> Renderer<'a> {
        Renderer { doc: self.doc, props: self.props, opts: self.opts, w, h, depth: self.depth + 1, active: self.active.clone(), filtering: self.filtering.clone(), root_font: self.root_font, root_lh: self.root_lh, icb: self.icb, m: self.m.clone() }
    }

    /// The computed style of `node` as its document ancestors give it (for resources rendered out of place).
    #[inline(never)]
    pub fn doc_style(&self, node: usize) -> Style {
        let mut chain = Vec::new();
        let mut n = Some(node);
        while let Some(i) = n {
            if matches!(self.doc.nodes[i].kind, Kind::Element { .. }) {
                chain.push(i);
            }
            n = self.doc.nodes[i].parent;
        }
        let mut s = self.opts.root_style();
        for &i in chain.iter().rev() {
            s = self.style_of(&s, i);
        }
        s
    }

    #[inline(never)]
    fn doc_font_size(&self, node: usize) -> f64 {
        self.doc_style(node).font_size
    }

    /// A resource (paint server, clip path, mask) inside a `display: none` subtree, or under an element whose
    /// conditional attributes fail, has no rendering object in a browser: references to it are invalid.
    /// Element children of `n`. The walk over all its children is paid for before it starts, whatever they are (SR10662:
    /// a `<g>` of 60,000 foreign elements, used 7,000 times, was looked through for minutes); no work left, no children.
    pub(crate) fn kids(&self, n: usize) -> impl Iterator<Item = usize> + 'a {
        let paid = self.m.spend_n(self.doc.nodes[n].children.len(), cost::CHILD);
        self.doc.elements(n).take(if paid { usize::MAX } else { 0 })
    }

    /// The conditional attributes of `n` hold, each byte of them paid for.
    fn passes(&self, n: &crate::xml::Node) -> bool {
        let text = n.attr("systemLanguage").map_or(0, |v| v.len()) + n.attr("requiredFeatures").map_or(0, |v| v.len());
        self.m.spend_n(n.attrs.len(), 12) && self.m.spend_n(text, cost::TEXT * (1 + self.opts.languages.len() as u64)) && conditions_pass(n, &self.opts.languages)
    }

    pub fn resource_hidden(&self, node: usize) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            let nd = &self.doc.nodes[i];
            if !self.m.spend_n(self.props[i].len() + nd.attrs.len() + 1, 10) {
                return true;
            }
            if matches!(nd.kind, Kind::Element { .. }) {
                if get(&self.props[i], "display").map(|v| v.trim() == "none").unwrap_or(false) {
                    return true;
                }
                // Conditional attributes on the resource itself are ignored; on an ancestor they hide it.
                if i != node && !self.passes(nd) {
                    return true;
                }
            }
            n = nd.parent;
        }
        false
    }

    pub fn len(&self, l: Length, axis: Axis, ctx: &Ctx, st: &Style) -> f64 {
        use style::Unit;
        match l.unit {
            Unit::Ex | Unit::Ch | Unit::Ic | Unit::Lh => {
                let m = self.font_metrics(st);
                let k = match l.unit {
                    Unit::Ex => m.0,
                    Unit::Ch => m.1,
                    Unit::Ic => m.2,
                    _ => m.3,
                };
                l.v * k * st.font_size
            }
            Unit::Rem => l.v * self.root_font,
            Unit::Rlh => l.v * self.root_lh,
            Unit::Vw => l.v * self.icb.0 / 100.0,
            Unit::Vh => l.v * self.icb.1 / 100.0,
            Unit::Vmin => l.v * self.icb.0.min(self.icb.1) / 100.0,
            Unit::Vmax => l.v * self.icb.0.max(self.icb.1) / 100.0,
            _ => resolve(l, axis, ctx.vw, ctx.vh, st.font_size),
        }
    }

    /// (ex, ch, ic, normal line height) of the style's primary font, in ems (CSS Values 4 §6.1).
    pub fn font_metrics(&self, st: &Style) -> (f64, f64, f64, f64) {
        let fallback = (0.5, 0.5, 1.0, 1.2);
        let Some(fs) = self.opts.fonts else { return fallback };
        let Some(i) = fs.select(&st.font_family, st.font_weight, st.italic) else { return fallback };
        let Some(f) = fs.faces[i].font() else { return fallback };
        let u = f.units_per_em as f64;
        let ex = f.os2.and_then(|o| o.x_height).filter(|&v| v > 0).map(|v| v as f64 / u).unwrap_or(0.5);
        let adv = |c: char| {
            let g = f.glyph_index(c);
            if g == 0 { None } else { Some(f.advance(g) as f64 / u) }
        };
        let (a, d, g) = f.line_metrics();
        (ex, adv('0').unwrap_or(0.5), adv('\u{6C34}').unwrap_or(1.0), (a as f64 - d as f64 + g as f64) / u)
    }

    fn attr_len(&self, node: usize, a: &str, axis: Axis, ctx: &Ctx, st: &Style, def: f64) -> f64 {
        let n = &self.doc.nodes[node];
        let v = get(&self.props[node], a).and_then(parse_length).or_else(|| num_attr(n, a));
        v.map(|l| self.len(l, axis, ctx, st)).unwrap_or(def)
    }

    /// The `transform` presentation attribute, or the CSS `transform` property when a style sets it (CSS
    /// Transforms 1: lengths in px, angles in deg/rad/grad/turn; `transform-origin` defaults to 0 0 in SVG).
    #[inline(never)]
    pub fn element_transform(&self, node: usize) -> Transform {
        let css = get(&self.props[node], "transform");
        // Read here, and before the element itself is paid for.
        let text = css.or(self.doc.nodes[node].attr("transform")).map_or(0, |t| t.len());
        if !self.m.spend_n(text, cost::TEXT) || !self.m.room(text) {
            return Transform::IDENTITY;
        }
        let t = if let Some(css) = css {
            if css.trim() == "none" {
                return Transform::IDENTITY;
            }
            parse_css_transform(css).filter(|t| t.is_finite()).unwrap_or(Transform::IDENTITY)
        } else {
            self.doc.nodes[node].attr("transform").and_then(parse_transform).filter(|t| t.is_finite()).unwrap_or(Transform::IDENTITY)
        };
        // SVG 2 / CSS Transforms: `transform-origin` (percentages against the initial containing block).
        if let Some(o) = get(&self.props[node], "transform-origin") {
            let comp = |v: &str, horiz: bool| -> f64 {
                let base = if horiz { self.icb.0 } else { self.icb.1 };
                match v {
                    "left" | "top" => 0.0,
                    "center" => base / 2.0,
                    "right" | "bottom" => base,
                    _ => parse_length(v).map(|l| resolve(l, Axis::X, base, base, 16.0)).unwrap_or(0.0),
                }
            };
            let toks: Vec<&str> = o.split_whitespace().take(3).collect();
            let vertical = |w: &str| w == "top" || w == "bottom";
            let (xs, ys) = match toks.len() {
                0 => return t,
                1 if vertical(toks[0]) => ("center", toks[0]),
                1 => (toks[0], "center"),
                _ if vertical(toks[0]) || toks[1] == "left" || toks[1] == "right" => (toks[1], toks[0]),
                _ => (toks[0], toks[1]),
            };
            let (ox, oy) = (comp(xs, true), comp(ys, false));
            if ox != 0.0 || oy != 0.0 {
                return Transform::translate(ox, oy).mul(&t).mul(&Transform::translate(-ox, -oy));
            }
        }
        t
    }

    // ------------------------------------------------------------------ geometry

    /// The geometry of a basic shape or path in user space (SVG 2 §10), `None` when it does not render.
    #[inline(never)]
    pub fn shape_path(&self, node: usize, ctx: &Ctx, st: &Style) -> Option<Path> {
        let n = &self.doc.nodes[node];
        let mut p = Path::new();
        match n.name() {
            "path" => {
                let d = get(&self.props[node], "d").map(|v| v.trim_start_matches("path(").trim_end_matches(')').trim_matches('"').trim_matches('\''));
                p = parse_path_in(d.or(n.attr("d")).unwrap_or(""), &self.m);
            }
            "rect" => {
                let x = self.attr_len(node, "x", Axis::X, ctx, st, 0.0);
                let y = self.attr_len(node, "y", Axis::Y, ctx, st, 0.0);
                let w = self.attr_len(node, "width", Axis::X, ctx, st, 0.0);
                let h = self.attr_len(node, "height", Axis::Y, ctx, st, 0.0);
                if !(w > 0.0 && h > 0.0) {
                    return None;
                }
                let rxa = self.rx_ry(node, "rx", Axis::X, ctx, st);
                let rya = self.rx_ry(node, "ry", Axis::Y, ctx, st);
                // SVG 2 §10.2: auto radii take the other one; clamp to half the size.
                let (mut rx, mut ry) = match (rxa, rya) {
                    (None, None) => (0.0, 0.0),
                    (Some(a), None) => (a, a),
                    (None, Some(b)) => (b, b),
                    (Some(a), Some(b)) => (a, b),
                };
                rx = rx.min(w / 2.0);
                ry = ry.min(h / 2.0);
                if rx > 0.0 && ry > 0.0 {
                    let k = 0.552_284_749_830_793_4;
                    let (kx, ky) = (rx * k, ry * k);
                    p.move_to(x + rx, y);
                    p.line_to(x + w - rx, y);
                    p.cubic_to((x + w - rx + kx, y), (x + w, y + ry - ky), (x + w, y + ry));
                    p.line_to(x + w, y + h - ry);
                    p.cubic_to((x + w, y + h - ry + ky), (x + w - rx + kx, y + h), (x + w - rx, y + h));
                    p.line_to(x + rx, y + h);
                    p.cubic_to((x + rx - kx, y + h), (x, y + h - ry + ky), (x, y + h - ry));
                    p.line_to(x, y + ry);
                    p.cubic_to((x, y + ry - ky), (x + rx - kx, y), (x + rx, y));
                    p.close();
                } else {
                    p.move_to(x, y);
                    p.line_to(x + w, y);
                    p.line_to(x + w, y + h);
                    p.line_to(x, y + h);
                    p.close();
                }
            }
            "circle" | "ellipse" => {
                let cx = self.attr_len(node, "cx", Axis::X, ctx, st, 0.0);
                let cy = self.attr_len(node, "cy", Axis::Y, ctx, st, 0.0);
                let (rx, ry) = if n.name() == "circle" {
                    let r = self.attr_len(node, "r", Axis::Diag, ctx, st, 0.0);
                    (r, r)
                } else {
                    let a = self.rx_ry(node, "rx", Axis::X, ctx, st);
                    let b = self.rx_ry(node, "ry", Axis::Y, ctx, st);
                    match (a, b) {
                        (Some(a), Some(b)) => (a, b),
                        (Some(a), None) => (a, a),
                        (None, Some(b)) => (b, b),
                        (None, None) => (0.0, 0.0),
                    }
                };
                if !(rx > 0.0 && ry > 0.0) {
                    return None;
                }
                let k = 0.552_284_749_830_793_4;
                let (kx, ky) = (rx * k, ry * k);
                p.move_to(cx + rx, cy);
                p.cubic_to((cx + rx, cy + ky), (cx + kx, cy + ry), (cx, cy + ry));
                p.cubic_to((cx - kx, cy + ry), (cx - rx, cy + ky), (cx - rx, cy));
                p.cubic_to((cx - rx, cy - ky), (cx - kx, cy - ry), (cx, cy - ry));
                p.cubic_to((cx + kx, cy - ry), (cx + rx, cy - ky), (cx + rx, cy));
                p.close();
            }
            "line" => {
                let x1 = self.attr_len(node, "x1", Axis::X, ctx, st, 0.0);
                let y1 = self.attr_len(node, "y1", Axis::Y, ctx, st, 0.0);
                let x2 = self.attr_len(node, "x2", Axis::X, ctx, st, 0.0);
                let y2 = self.attr_len(node, "y2", Axis::Y, ctx, st, 0.0);
                p.move_to(x1, y1);
                p.line_to(x2, y2);
            }
            "polyline" | "polygon" => {
                // Points: render up to the error; an odd count drops the last coordinate.
                let s = n.attr("points").unwrap_or("").as_bytes();
                let mut i = 0;
                let mut v = Vec::new();
                if !self.m.spend_n(s.len(), cost::TEXT) {
                    return None;
                }
                loop {
                    while i < s.len() && (s[i].is_ascii_whitespace() || s[i] == b',') {
                        i += 1;
                    }
                    if i >= s.len() {
                        break;
                    }
                    match geom::number(s, &mut i) {
                        Some(x) if self.m.grow(&mut v, 1) => v.push(x),
                        _ => break,
                    }
                }
                if v.len() < 4 {
                    return None;
                }
                if !self.m.grow(&mut p.segs, v.len() / 2 + 1) {
                    return None;
                }
                p.move_to(v[0], v[1]);
                let mut k = 2;
                while k + 1 < v.len() {
                    p.line_to(v[k], v[k + 1]);
                    k += 2;
                }
                if n.name() == "polygon" {
                    p.close();
                }
            }
            _ => return None,
        }
        if p.segs.len() < 2 {
            return None;
        }
        Some(p)
    }

    fn rx_ry(&self, node: usize, a: &str, axis: Axis, ctx: &Ctx, st: &Style) -> Option<f64> {
        let n = &self.doc.nodes[node];
        let v = get(&self.props[node], a).or(n.attr(a))?;
        if v.trim() == "auto" {
            return None;
        }
        let l = parse_length(v)?;
        let r = self.len(l, axis, ctx, st);
        if r < 0.0 { None } else { Some(r) }
    }

    /// The object bounding box of an element in the coordinate system `t` maps its user space to.
    pub fn bbox(&mut self, node: usize, ctx: &Ctx, t: &Transform) -> Option<Rect> {
        let doc = self.doc;
        let n = &doc.nodes[node];
        if self.depth > MAX_DEPTH || self.m.spent() || !n.is_svg_element() {
            return None;
        }
        match n.name() {
            "g" | "a" | "switch" | "svg" => {
                let c = self.restyle(node, ctx)?;
                self.bbox_children(node, &c, t)
            }
            "use" => self.bbox_use(node, ctx, t),
            _ => self.bbox_leaf(node, ctx, t),
        }
    }

    /// `ctx` with the element's style; `None` when it is not displayed.
    #[inline(never)]
    fn restyle(&self, node: usize, ctx: &Ctx) -> Option<Box<Ctx>> {
        let st = self.style_of(&ctx.style, node);
        if st.display_none { None } else { Some(ctx.boxed(ctx.ts, st)) }
    }

    fn bbox_children(&mut self, node: usize, c: &Ctx, t: &Transform) -> Option<Rect> {
        let mut acc: Option<Rect> = None;
        for k in self.kids(node) {
            let kt = t.mul(&self.element_transform(k));
            if let Some(b) = self.bbox(k, c, &kt) {
                acc = Some(acc.map(|a| a.union(&b)).unwrap_or(b));
            }
        }
        acc
    }

    #[inline(never)]
    fn bbox_use(&mut self, node: usize, ctx: &Ctx, t: &Transform) -> Option<Rect> {
        let doc = self.doc;
        let c = self.restyle(node, ctx)?;
        let target = doc.nodes[node].href().and_then(|h| h.strip_prefix('#')).and_then(|id| doc.by_id(id))?;
        if self.active.contains(&target) {
            return None;
        }
        let x = self.attr_len(node, "x", Axis::X, ctx, &c.style, 0.0);
        let y = self.attr_len(node, "y", Axis::Y, ctx, &c.style, 0.0);
        let symbol = doc.nodes[target].is_svg("symbol");
        let mut tt = t.mul(&Transform::translate(x, y));
        if !symbol {
            tt = tt.mul(&self.element_transform(target));
        }
        self.active.push(target);
        self.depth += 1;
        let r = if symbol { self.bbox_children(target, &c, &tt) } else { self.bbox(target, &c, &tt) };
        self.depth -= 1;
        self.active.pop();
        r
    }

    #[inline(never)]
    fn bbox_leaf(&mut self, node: usize, ctx: &Ctx, t: &Transform) -> Option<Rect> {
        let st = &self.restyle(node, ctx)?.style;
        match self.doc.nodes[node].name() {
            "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {
                let p = self.shape_path(node, ctx, st)?;
                self.path_bbox(&p.transform_in(t, &self.m)?)
            }
            "text" => text::text_bbox(self, node, ctx, st, t),
            "image" => {
                let x = self.attr_len(node, "x", Axis::X, ctx, st, 0.0);
                let y = self.attr_len(node, "y", Axis::Y, ctx, st, 0.0);
                let w = self.attr_len(node, "width", Axis::X, ctx, st, 0.0);
                let h = self.attr_len(node, "height", Axis::Y, ctx, st, 0.0);
                Some(Rect::new(x, y, w, h).transform(t))
            }
            _ => None,
        }
    }

    #[inline(never)]
    fn path_bbox(&self, p: &Path) -> Option<Rect> {
        if !self.m.spend_n(p.segs.len(), cost::POINT) {
            return None;
        }
        p.bbox()
    }

    // ------------------------------------------------------------------ painting

    /// Fill a coverage region with a shader ([`crate::raster::paint_coverage`], the one paint loop pdf_core shares).
    pub fn paint_coverage(&self, canvas: &mut Pixmap, cov: &Coverage, sh: &Shader, opacity: f32) {
        crate::raster::paint_coverage_in(canvas, cov, sh, opacity, &self.m);
    }

    fn resolve_paint<'p>(&self, p: &'p Paint, ctx: &'p Ctx) -> Option<&'p Paint> {
        match p {
            Paint::ContextFill => ctx.ctx_fill.as_deref(),
            Paint::ContextStroke => ctx.ctx_stroke.as_deref(),
            other => Some(other),
        }
    }

    /// A shader for a paint, with `bbox` the user-space object bounding box. `None` = paint nothing.
    #[inline(never)]
    pub fn shader(&mut self, p: &Paint, st: &Style, bbox: Option<Rect>, ctx: &Ctx) -> Option<Kept<Shader>> {
        if matches!(p, Paint::ContextFill | Paint::ContextStroke) {
            if let Some(e) = ctx.ctx_elem.as_deref() {
                let rp = self.resolve_paint(p, ctx)?;
                let c2 = Ctx::bare(e.ts, e.vw, e.vh, e.style.clone());
                return self.shader(rp, &e.style, e.bbox, &c2);
            }
        }
        match self.resolve_paint(p, ctx)? {
            Paint::None | Paint::ContextFill | Paint::ContextStroke => None,
            Paint::Color(c) => self.m.keep(Shader::Solid(premul([c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a])), 0),
            Paint::CurrentColor => {
                let c = st.color;
                self.m.keep(Shader::Solid(premul([c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a])), 0)
            }
            Paint::Url(id, fb) => {
                let target = self.doc.by_id(id).filter(|&t| {
                    let n = &self.doc.nodes[t];
                    (n.is_svg("linearGradient") || n.is_svg("radialGradient") || n.is_svg("pattern")) && !self.resource_hidden(t)
                });
                match target {
                    Some(t) => {
                        if self.doc.nodes[t].is_svg("pattern") {
                            self.pattern_shader(t, bbox, ctx)
                        } else {
                            let sh = self.gradient_shader(t, bbox, ctx)?;
                            let n = match &sh {
                                Shader::Linear { stops, .. } | Shader::Radial { stops, .. } => stops.len() * core::mem::size_of::<Stop>(),
                                _ => 0,
                            };
                            self.m.keep(sh, n)
                        }
                    }
                    None => match fb {
                        Some(f) => self.shader(f, st, bbox, ctx),
                        None => None,
                    },
                }
            }
        }
    }

    /// Follow `href` on gradients/patterns: the chain of elements (self first), cycle-safe.
    fn href_chain(&self, node: usize, kinds: &[&str]) -> Vec<usize> {
        let mut out = alloc::vec![node];
        let mut cur = node;
        while let Some(t) = self.doc.nodes[cur].href().and_then(|h| h.strip_prefix('#')).and_then(|id| self.doc.by_id(id)) {
            if out.len() >= MAX_CHAIN || !self.m.spend(500) || out.contains(&t) || !kinds.iter().any(|k| self.doc.nodes[t].is_svg(k)) {
                break;
            }
            out.push(t);
            cur = t;
        }
        out
    }

    /// An attribute along an href chain, taken only from elements of the same kind as the first (Chromium
    /// inherits no attributes across linear/radial gradients — only stops).
    fn chain_attr<'d>(&'d self, chain: &[usize], a: &str) -> Option<&'d str> {
        let kind = self.doc.nodes[chain[0]].name();
        chain.iter().filter(|&&n| self.doc.nodes[n].name() == kind).find_map(|&n| self.doc.nodes[n].attr(a))
    }

    #[inline(never)]
    fn gradient_shader(&mut self, node: usize, bbox: Option<Rect>, ctx: &Ctx) -> Option<Shader> {
        let chain = self.href_chain(node, &["linearGradient", "radialGradient"]);
        // Stops: from the first element in the chain that has any.
        let stop_owner = chain.iter().copied().find(|&n| self.kids(n).any(|c| self.doc.nodes[c].is_svg("stop")));
        let mut stops: Vec<Stop> = Vec::new();
        if let Some(o) = stop_owner {
            for k in self.kids(o).filter(|&c| self.doc.nodes[c].is_svg("stop")) {
                let ks = Box::new(self.doc_style(k));
                if self.m.spent() || !self.m.grow(&mut stops, 1) {
                    return None;
                }
                let off = self.doc.nodes[k].attr("offset").map(|v| {
                    let v = v.trim();
                    if let Some(p) = v.strip_suffix('%') { p.trim().parse::<f64>().unwrap_or(0.0) / 100.0 } else { v.parse::<f64>().unwrap_or(0.0) }
                });
                let mut off = off.unwrap_or(0.0).clamp(0.0, 1.0);
                if let Some(l) = stops.last() {
                    off = off.max(l.offset);
                }
                let c = ks.stop_color;
                stops.push(Stop {
                    offset: off,
                    color: [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a * ks.stop_opacity as f32],
                });
            }
        }
        if stops.is_empty() {
            return None;
        }
        if stops.len() == 1 {
            return Some(Shader::Solid(premul(stops[0].color)));
        }
        let obb = self.chain_attr(&chain, "gradientUnits").map(|v| v.trim() != "userSpaceOnUse").unwrap_or(true);
        let gt = self.chain_attr(&chain, "gradientTransform").and_then(parse_transform).unwrap_or(Transform::IDENTITY);
        let spread = match self.chain_attr(&chain, "spreadMethod").map(|s| s.trim()) {
            Some("reflect") => Spread::Reflect,
            Some("repeat") => Spread::Repeat,
            _ => Spread::Pad,
        };
        let units = if obb {
            let b = bbox?;
            if b.w <= 0.0 || b.h <= 0.0 {
                return None;
            }
            Transform::new(b.w, 0.0, 0.0, b.h, b.x, b.y)
        } else {
            Transform::IDENTITY
        };
        let total = ctx.ts.mul(&units).mul(&gt);
        let inv = total.invert()?;
        let font_size = self.doc_font_size(node);
        let gl = |r: &Self, a: &str, axis: Axis, def: Length| -> f64 {
            let l = r.chain_attr(&chain, a).and_then(parse_length).unwrap_or(def);
            if obb {
                match l.unit {
                    style::Unit::Percent => l.v / 100.0,
                    _ => resolve(l, axis, 1.0, 1.0, font_size),
                }
            } else {
                resolve(l, axis, ctx.vw, ctx.vh, font_size)
            }
        };
        let is_linear = self.doc.nodes[node].is_svg("linearGradient");
        if is_linear {
            let x1 = gl(self, "x1", Axis::X, Length::pct(0.0));
            let y1 = gl(self, "y1", Axis::Y, Length::pct(0.0));
            let x2 = gl(self, "x2", Axis::X, Length::pct(100.0));
            let y2 = gl(self, "y2", Axis::Y, Length::pct(0.0));
            if x1 == x2 && y1 == y2 {
                // SVG 2 §14.3.2: the area is painted with the last stop's colour.
                return Some(Shader::Solid(premul(stops[stops.len() - 1].color)));
            }
            Some(Shader::Linear { inv, p1: (x1, y1), p2: (x2, y2), stops, spread })
        } else {
            let cx = gl(self, "cx", Axis::X, Length::pct(50.0));
            let cy = gl(self, "cy", Axis::Y, Length::pct(50.0));
            let r = gl(self, "r", Axis::Diag, Length::pct(50.0));
            let fx = if self.chain_attr(&chain, "fx").is_some() { gl(self, "fx", Axis::X, Length::pct(50.0)) } else { cx };
            let fy = if self.chain_attr(&chain, "fy").is_some() { gl(self, "fy", Axis::Y, Length::pct(50.0)) } else { cy };
            // A negative fr is treated as 0; r ≤ 0 paints the last stop (Chromium).
            let fr = gl(self, "fr", Axis::Diag, Length::pct(0.0)).max(0.0);
            if r <= 0.0 {
                return Some(Shader::Solid(premul(stops[stops.len() - 1].color)));
            }
            Some(Shader::Radial { inv, c: (cx, cy), r, f: (fx, fy), fr, stops, spread })
        }
    }

    #[inline(never)]
    fn pattern_shader(&mut self, node: usize, bbox: Option<Rect>, ctx: &Ctx) -> Option<Kept<Shader>> {
        if self.active.contains(&node) || self.depth > MAX_DEPTH || !self.m.level() {
            return None;
        }
        let chain = self.href_chain(node, &["pattern"]);
        let content = chain.iter().copied().find(|&n| self.kids(n).next().is_some());
        let obb = self.chain_attr(&chain, "patternUnits").map(|v| v.trim() != "userSpaceOnUse").unwrap_or(true);
        let cobb = self.chain_attr(&chain, "patternContentUnits").map(|v| v.trim() == "objectBoundingBox").unwrap_or(false);
        let pt = self.chain_attr(&chain, "patternTransform").and_then(parse_transform).unwrap_or(Transform::IDENTITY);
        let vb = self.chain_attr(&chain, "viewBox").and_then(parse_view_box);
        let par = self.chain_attr(&chain, "preserveAspectRatio").map(parse_par).unwrap_or_default();
        let font_size = self.doc_font_size(node);
        let gl = |r: &Self, a: &str, axis: Axis| -> f64 {
            let l = r.chain_attr(&chain, a).and_then(parse_length).unwrap_or(Length::ZERO);
            if obb {
                match l.unit {
                    style::Unit::Percent => l.v / 100.0,
                    _ => resolve(l, axis, 1.0, 1.0, font_size),
                }
            } else {
                resolve(l, axis, ctx.vw, ctx.vh, font_size)
            }
        };
        let (mut x, mut y, mut w, mut h) = (gl(self, "x", Axis::X), gl(self, "y", Axis::Y), gl(self, "width", Axis::X), gl(self, "height", Axis::Y));
        if obb || (cobb && vb.is_none()) {
            let b = bbox?;
            if obb {
                if b.w <= 0.0 || b.h <= 0.0 {
                    return None;
                }
                x = b.x + x * b.w;
                y = b.y + y * b.h;
                w *= b.w;
                h *= b.h;
            }
        }
        if !(w > 0.0 && h > 0.0) {
            return None;
        }
        let p = ctx.ts.mul(&pt);
        let sx = crate::fmath::hypot(p.a, p.b);
        let sy = crate::fmath::hypot(p.c, p.d);
        if !(sx > 0.0 && sy > 0.0) {
            return None;
        }
        let pw = (ceil(w * sx) as usize).clamp(1, 4096);
        let ph = (ceil(h * sy) as usize).clamp(1, 4096);
        let (kx, ky) = (pw as f64 / w, ph as f64 / h);
        let content_ts = if let Some(vb) = vb {
            if vb.w <= 0.0 || vb.h <= 0.0 {
                return None;
            }
            view_box_transform(&vb, &par, 0.0, 0.0, w, h)
        } else if cobb {
            let b = bbox?;
            Transform::new(b.w, 0.0, 0.0, b.h, 0.0, 0.0)
        } else {
            Transform::IDENTITY
        };
        let tile_ts = Transform::scale(kx, ky).mul(&content_ts);
        let mut tile = self.m.layer(pw, ph)?;
        if let Some(c) = content {
            let mut sub = self.sub(pw, ph);
            sub.active.push(node);
            let cctx = Ctx::bare(tile_ts, vb.map(|v| v.w).unwrap_or(ctx.vw), vb.map(|v| v.h).unwrap_or(ctx.vh), self.doc_style(c));
            for k in self.kids(c) {
                sub.render(k, &cctx, &mut tile);
            }
        }
        let inv_p = p.invert()?;
        let inv = Transform::scale(kx, ky).mul(&Transform::translate(-x, -y)).mul(&inv_p);
        Some(tile.map(|pix| Shader::Image { inv, pix, smooth: true, repeat: true, cubic: None }))
    }

    // ------------------------------------------------------------------ clip & mask

    #[inline(never)]
    pub fn clip_mask(&mut self, id: &str, bbox: Option<Rect>, ctx: &Ctx) -> ClipResult {
        let Some(cp) = self.doc.by_id(id).filter(|&c| self.doc.nodes[c].is_svg("clipPath")) else {
            return ClipResult::Ignore;
        };
        if self.active.contains(&cp) || self.depth > MAX_DEPTH || !self.m.level() {
            // A self-referencing clip path: Chromium ignores the recursive reference.
            return ClipResult::Ignore;
        }
        // Chromium treats a clipPath with `display: none` as an invalid reference (renders unclipped).
        if self.resource_hidden(cp) {
            return ClipResult::Ignore;
        }
        let cn = &self.doc.nodes[cp];
        let obb = cn.attr("clipPathUnits").map(|v| v.trim() == "objectBoundingBox").unwrap_or(false);
        let mut ts = ctx.ts.mul(&self.element_transform(cp));
        if obb {
            let Some(b) = bbox.filter(|b| b.w > 0.0 && b.h > 0.0) else { return ClipResult::Nothing };
            ts = ts.mul(&Transform::new(b.w, 0.0, 0.0, b.h, b.x, b.y));
        }
        // What cannot be clipped is not drawn: the clip may be what hides it.
        let Some(mut mask) = self.m.mask(self.w, self.h) else { return ClipResult::Nothing };
        self.active.push(cp);
        self.depth += 1;
        let base = Ctx::bare(ts, ctx.vw, ctx.vh, self.doc_style(cp));
        for k in self.kids(cp) {
            self.clip_child(k, &base, &mut mask);
        }
        // The clipPath's own clip-path intersects.
        let own = get(&self.props[cp], "clip-path").and_then(parse_func_iri);
        let mut result = ClipResult::Mask(mask);
        if let Some(oid) = own {
            match self.clip_mask(&oid, bbox, ctx) {
                ClipResult::Mask(m2) => {
                    if let ClipResult::Mask(m) = &mut result && self.m.spend_n(m.data.len(), cost::MASK) {
                        m.multiply(&m2);
                    }
                }
                ClipResult::Nothing => result = ClipResult::Nothing,
                ClipResult::Ignore => {}
            }
        }
        self.depth -= 1;
        self.active.pop();
        result
    }

    #[inline(never)]
    fn clip_child(&mut self, k: usize, base: &Ctx, mask: &mut Mask) {
        let own = get(&self.props[k], "clip-path").and_then(parse_func_iri);
        let Some((ctx, target)) = self.clip_target(k, base) else { return };
        // A shape without a clip of its own goes straight into the mask: no second one the size of the canvas.
        let text = self.doc.nodes[target].name() == "text";
        if !text && own.is_none() {
            if let Some(c) = self.clip_shape(target, &ctx) {
                mask.union_coverage(&c);
            }
            return;
        }
        let Some(mut local) = self.m.mask(self.w, self.h) else { return };
        if text {
            let parent = if target == k { base.style.clone() } else { self.style_of(&base.style, k) };
            let pc = base.boxed(ctx.ts, parent);
            text::clip_text(self, target, &pc, &mut local);
        } else if let Some(c) = self.clip_shape(target, &ctx) {
            local.union_coverage(&c);
        } else {
            return;
        }
        drop(ctx);
        // A child's own clip-path intersects that child only.
        if let Some(cid) = own {
            let bb = self.bbox(k, base, &Transform::IDENTITY);
            let cctx = base.boxed(base.ts.mul(&self.element_transform(k)), base.style.clone());
            match self.clip_mask(&cid, bb, &cctx) {
                ClipResult::Mask(m) => local.multiply(&m),
                ClipResult::Nothing => return,
                ClipResult::Ignore => {}
            }
        }
        for (a, b) in mask.data.iter_mut().zip(local.data.iter()) {
            let (x, y) = (*a as u32, *b as u32);
            *a = (x + y - crate::raster::div255(x * y)).min(255) as u8;
        }
    }

    /// The shape a child of a clip path stands for (itself, or what its `<use>` names), and what it is drawn in.
    #[inline(never)]
    fn clip_target(&self, k: usize, base: &Ctx) -> Option<(Box<Ctx>, usize)> {
        let shape = |n: &crate::xml::Node| n.is_svg_element() && matches!(n.name(), "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "text");
        let n = &self.doc.nodes[k];
        if !n.is_svg("use") && !shape(n) {
            return None;
        }
        let st = self.style_of(&base.style, k);
        if st.display_none {
            return None;
        }
        let ts = base.ts.mul(&self.element_transform(k));
        if !n.is_svg("use") {
            return Some((base.boxed(ts, st), k));
        }
        let t = n.href().and_then(|h| h.strip_prefix('#')).and_then(|id| self.doc.by_id(id)).filter(|&t| shape(&self.doc.nodes[t]))?;
        let x = self.attr_len(k, "x", Axis::X, base, &st, 0.0);
        let y = self.attr_len(k, "y", Axis::Y, base, &st, 0.0);
        let tstyle = self.style_of(&st, t);
        if tstyle.display_none {
            return None;
        }
        Some((base.boxed(ts.mul(&Transform::translate(x, y)).mul(&self.element_transform(t)), tstyle), t))
    }

    #[inline(never)]
    fn clip_shape(&self, target: usize, ctx: &Ctx) -> Option<Coverage> {
        if !ctx.style.visible {
            return None;
        }
        let p = self.shape_path(target, ctx, &ctx.style)?;
        self.cover(&p, &ctx.ts, ctx.style.clip_rule, ctx.style.aa)
    }

    /// `clip-path: circle() | ellipse() | inset() | polygon()` with an optional reference box (`fill-box`,
    /// `stroke-box`/`border-box` (the default), `view-box`), as a coverage mask. `None` when invalid.
    #[inline(never)]
    fn basic_shape_mask(&self, v: &str, st: &Style, bbox: Option<Rect>, ctx: &Ctx) -> Option<Kept<Mask>> {
        let v = v.trim();
        let open = v.find('(')?;
        let close = v.rfind(')')?;
        let func = v[..open].trim();
        // `)(` has its brackets the wrong way round (SR10652).
        let args = v.get(open + 1..close)?;
        let boxkw = v[close + 1..].trim();
        let r = match boxkw {
            "view-box" => Rect::new(0.0, 0.0, ctx.vw, ctx.vh),
            "fill-box" | "content-box" | "padding-box" => bbox?,
            _ => {
                let b = bbox?;
                let sw = if matches!(st.stroke, Paint::None) { 0.0 } else { self.stroke_style(st, ctx).map(|s| s.width).unwrap_or(0.0) };
                Rect::new(b.x - sw / 2.0, b.y - sw / 2.0, b.w + sw, b.h + sw)
            }
        };
        let lp = |t: &str, base: f64| -> Option<f64> {
            match t {
                "left" | "top" => Some(0.0),
                "center" => Some(base / 2.0),
                "right" | "bottom" => Some(base),
                _ => parse_length(t).map(|l| resolve(l, Axis::X, base, base, st.font_size)),
            }
        };
        let mut p = Path::new();
        match func {
            "circle" | "ellipse" => {
                let (radii, at) = match args.split_once(" at ") {
                    Some((a, b)) => (a.trim(), Some(b.trim())),
                    None if args.trim_start().starts_with("at ") => ("", Some(args.trim_start()[3..].trim())),
                    None => (args.trim(), None),
                };
                let (cx, cy) = match at {
                    Some(a) => {
                        let mut it = a.split_whitespace();
                        (lp(it.next()?, r.w)?, lp(it.next().unwrap_or("center"), r.h)?)
                    }
                    None => (r.w / 2.0, r.h / 2.0),
                };
                let side = |t: &str, horiz: bool, diag: bool| -> Option<f64> {
                    let (dx, dy) = (cx.min(r.w - cx), cy.min(r.h - cy));
                    let (fx, fy) = (cx.max(r.w - cx), cy.max(r.h - cy));
                    Some(match t {
                        "closest-side" => if diag { dx.min(dy) } else if horiz { dx } else { dy },
                        "farthest-side" => if diag { fx.max(fy) } else if horiz { fx } else { fy },
                        _ => {
                            let base = if diag { sqrt((r.w * r.w + r.h * r.h) / 2.0) } else if horiz { r.w } else { r.h };
                            lp(t, base)?
                        }
                    })
                };
                let toks: Vec<&str> = radii.split_whitespace().collect();
                let (rx, ry) = if func == "circle" {
                    let rr = side(toks.first().copied().unwrap_or("closest-side"), true, true)?;
                    (rr, rr)
                } else {
                    (side(toks.first().copied().unwrap_or("closest-side"), true, false)?, side(toks.get(1).copied().unwrap_or("closest-side"), false, false)?)
                };
                let (cx, cy) = (r.x + cx, r.y + cy);
                let k = 0.552_284_749_830_793_4;
                p.move_to(cx + rx, cy);
                p.cubic_to((cx + rx, cy + ry * k), (cx + rx * k, cy + ry), (cx, cy + ry));
                p.cubic_to((cx - rx * k, cy + ry), (cx - rx, cy + ry * k), (cx - rx, cy));
                p.cubic_to((cx - rx, cy - ry * k), (cx - rx * k, cy - ry), (cx, cy - ry));
                p.cubic_to((cx + rx * k, cy - ry), (cx + rx, cy - ry * k), (cx + rx, cy));
                p.close();
            }
            "inset" => {
                let main = args.split(" round ").next().unwrap_or("");
                let t: Vec<&str> = main.split_whitespace().collect();
                let g = |i: usize, base: f64| -> Option<f64> { lp(t.get(i)?, base) };
                let (top, right, bottom, left) = match t.len() {
                    1 => (g(0, r.h)?, g(0, r.w)?, g(0, r.h)?, g(0, r.w)?),
                    2 => (g(0, r.h)?, g(1, r.w)?, g(0, r.h)?, g(1, r.w)?),
                    3 => (g(0, r.h)?, g(1, r.w)?, g(2, r.h)?, g(1, r.w)?),
                    4 => (g(0, r.h)?, g(1, r.w)?, g(2, r.h)?, g(3, r.w)?),
                    _ => return None,
                };
                let (x0, y0, x1, y1) = (r.x + left, r.y + top, r.right() - right, r.bottom() - bottom);
                p.move_to(x0, y0);
                p.line_to(x1, y0);
                p.line_to(x1, y1);
                p.line_to(x0, y1);
                p.close();
            }
            "polygon" => {
                let mut first = true;
                for pt in args.split(',') {
                    let pt = pt.trim();
                    if pt == "nonzero" || pt == "evenodd" {
                        continue;
                    }
                    let mut it = pt.split_whitespace();
                    let x = r.x + lp(it.next()?, r.w)?;
                    let y = r.y + lp(it.next()?, r.h)?;
                    if first {
                        p.move_to(x, y);
                        first = false;
                    } else {
                        p.line_to(x, y);
                    }
                }
                p.close();
            }
            _ => return None,
        }
        let mut m = self.m.mask(self.w, self.h)?;
        if let Some(c) = self.cover(&p, &ctx.ts, FillRule::NonZero, true) {
            m.union_coverage(&c);
        }
        Some(m)
    }

    #[inline(never)]
    pub fn mask_mask(&mut self, id: &str, bbox: Option<Rect>, ctx: &Ctx) -> ClipResult {
        let Some(mk) = self.doc.by_id(id).filter(|&c| self.doc.nodes[c].is_svg("mask") && !self.resource_hidden(c)) else {
            return ClipResult::Ignore;
        };
        if self.active.contains(&mk) || self.depth > MAX_DEPTH || !self.m.level() {
            // A mask referencing itself (directly or through its content) is an invalid reference there.
            return ClipResult::Ignore;
        }
        let mn = &self.doc.nodes[mk];
        let obb = mn.attr("maskUnits").map(|v| v.trim() != "userSpaceOnUse").unwrap_or(true);
        let cobb = mn.attr("maskContentUnits").map(|v| v.trim() == "objectBoundingBox").unwrap_or(false);
        let mst = Box::new(self.doc_style(mk));
        let ml = |a: &str, axis: Axis, def: Length| -> f64 {
            let l = mn.attr(a).and_then(parse_length).unwrap_or(def);
            if obb {
                match l.unit {
                    style::Unit::Percent => l.v / 100.0,
                    _ => resolve(l, axis, 1.0, 1.0, mst.font_size),
                }
            } else {
                resolve(l, axis, ctx.vw, ctx.vh, mst.font_size)
            }
        };
        let (mut x, mut y, mut w, mut h) =
            (ml("x", Axis::X, Length::pct(-10.0)), ml("y", Axis::Y, Length::pct(-10.0)), ml("width", Axis::X, Length::pct(120.0)), ml("height", Axis::Y, Length::pct(120.0)));
        if obb || cobb {
            let Some(b) = bbox.filter(|b| b.w > 0.0 && b.h > 0.0) else { return ClipResult::Nothing };
            if obb {
                x = b.x + x * b.w;
                y = b.y + y * b.h;
                w *= b.w;
                h *= b.h;
            }
        }
        if !(w > 0.0 && h > 0.0) {
            return ClipResult::Nothing;
        }
        let content_ts = if cobb {
            let b = bbox.unwrap();
            ctx.ts.mul(&Transform::new(b.w, 0.0, 0.0, b.h, b.x, b.y))
        } else {
            ctx.ts
        };
        // Only the region matters: outside it the mask is zero whatever is drawn there.
        let region = self.cover_rect(x, y, w, h, &ctx.ts);
        let (Some(mut m), Some(region)) = (self.m.mask(self.w, self.h), region) else { return ClipResult::Nothing };
        let linear = mst.linear_rgb_interp;
        let Some(mut layer) = self.m.layer(self.w, self.h).filter(|_| self.m.spend_n(region.data.len(), if linear { cost::GAMMA } else { cost::GRADIENT })) else { return ClipResult::Nothing };
        self.active.push(mk);
        self.depth += 1;
        let alpha = mst.mask_alpha;
        let cctx = Ctx::bare(content_ts, ctx.vw, ctx.vh, *mst);
        for k in self.kids(mk) {
            self.render(k, &cctx, &mut layer);
        }
        for q in 0..region.data.len() {
            let p = (region.y + q / region.w) * self.w + region.x + q % region.w;
            let px = &layer.data[p * 4..p * 4 + 4];
            let a = px[3] as f64 / 255.0;
            let v = if alpha {
                a
            } else if a == 0.0 {
                0.0
            } else {
                let lin = |c: u8| {
                    let s = c as f64 / 255.0 / a;
                    if linear {
                        if s <= 0.04045 { s / 12.92 } else { crate::fmath::powf((s + 0.055) / 1.055, 2.4) }
                    } else {
                        s
                    }
                };
                (0.2125 * lin(px[0]) + 0.7154 * lin(px[1]) + 0.0721 * lin(px[2])) * a
            };
            let v = ((v * 255.0 + 0.5) as u32).min(255);
            m.data[p] = crate::raster::div255(v * region.data[q] as u32) as u8;
        }
        // `mask` on a <mask> element is not applied (Chromium ignores it; CSS Masking does not define it).
        let res = ClipResult::Mask(m);
        self.depth -= 1;
        self.active.pop();
        res
    }

    // ------------------------------------------------------------------ elements

    /// Enter a resource element (marker): `true` when it is already active (a cycle) or too deep.
    pub fn depth_guard(&mut self, n: usize) -> bool {
        if self.active.contains(&n) || self.depth > MAX_DEPTH || !self.m.level() {
            return true;
        }
        self.active.push(n);
        self.depth += 1;
        false
    }

    pub fn depth_release(&mut self) {
        self.active.pop();
        self.depth -= 1;
    }

    /// The root `<svg>`: its own group effects, then its children (the viewport transform is in `ctx`).
    pub fn render_root(&mut self, node: usize, ctx: &Ctx, canvas: &mut Pixmap) {
        // `display: none` on the root of an SVG image is ignored (Chromium renders it).
        let st = Style { display_none: false, ..self.style_of(&ctx.style, node) };
        self.root_font = st.font_size;
        // CSS `background-color` on the root element paints the canvas (the image's own background).
        if let Some(bg) = get(&self.props[node], "background-color").and_then(crate::color::parse_color) {
            let c = premul([bg.r as f32 / 255.0, bg.g as f32 / 255.0, bg.b as f32 / 255.0, bg.a]);
            for y in 0..self.h {
                if !self.m.spend_n(self.w, cost::SOLID) {
                    break;
                }
                for x in 0..self.w {
                    canvas.blend(x, y, c, 1.0);
                }
            }
        }
        self.root_lh = self.font_metrics(&st).3 * st.font_size;
        let ectx = ctx.boxed(ctx.ts, st);
        // Clip paths and masks on the outermost svg resolve in its CSS box (canvas pixels), not the viewBox.
        let mut box_ctx = ectx.clone();
        (box_ctx.ts, box_ctx.vw, box_ctx.vh) = (Transform::IDENTITY, self.w as f64, self.h as f64);
        self.with_effects_in(node, ctx, &box_ctx, &ectx, canvas, |r, c, l| r.children(node, c, l));
    }

    /// Render one element (and its subtree) in context `ctx` (whose style is the parent's computed style).
    pub fn render(&mut self, node: usize, ctx: &Ctx, canvas: &mut Pixmap) {
        if self.depth > MAX_DEPTH || self.m.spent() {
            return;
        }
        let n = &self.doc.nodes[node];
        if !n.is_svg_element() {
            return;
        }
        let name = n.name();
        if !matches!(
            name,
            "g" | "a" | "switch" | "svg" | "use" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "text" | "image"
        ) {
            return;
        }
        if !self.passes(n) {
            return;
        }
        // One level of the walk is this frame, `content`'s and `children`'s, and a picture nests as deep as it likes: what
        // a level needs is made on the heap, in frames that are gone again (SR10654: 48 nested `<g>` were 250 KB).
        let Some(e) = self.enter(node, ctx) else { return };
        self.depth += 1;
        if e.style.opacity < 1.0 || self.has_effects(node) {
            self.render_group(node, ctx, &e, canvas);
        } else {
            self.content(node, &e, &ctx.style, canvas);
        }
        self.depth -= 1;
    }

    /// The context of an element's own: its transform and its style. `None` when it draws nothing.
    #[inline(never)]
    fn enter(&self, node: usize, ctx: &Ctx) -> Option<Box<Ctx>> {
        let style = self.style_of(&ctx.style, node);
        if style.display_none {
            return None;
        }
        let ts = ctx.ts.mul(&self.element_transform(node));
        if !ts.is_finite() || ts.det() == 0.0 && self.doc.nodes[node].name() != "svg" {
            return None;
        }
        Some(ctx.boxed(ts, style))
    }

    #[inline(never)]
    fn has_effects(&self, node: usize) -> bool {
        let p = &self.props[node];
        let on = |a: &str| get(p, a).is_some_and(|v| v.trim() != "none");
        on("clip-path") || on("mask") || (on("filter") && get(p, "filter").is_some_and(|v| !v.trim().is_empty()))
    }

    /// An element with opacity, a clip, a mask or a filter: into a layer, and that onto the canvas.
    #[inline(never)]
    fn render_group(&mut self, node: usize, ctx: &Ctx, ectx: &Ctx, canvas: &mut Pixmap) {
        let st = &ectx.style;
        let p = &self.props[node];
        let clip = get(p, "clip-path").filter(|v| v.trim() != "none").map(|v| parse_func_iri(v));
        let mask = get(p, "mask").filter(|v| v.trim() != "none").map(|v| parse_func_iri(v));
        let filter = get(p, "filter").map(|v| v.trim()).filter(|v| !v.is_empty() && *v != "none");
        if st.opacity <= 0.0 {
            return;
        }
        // Clips and masks are found in the canvas's own space, as the element's depth was before it was entered.
        let bbox = if clip.is_some() || mask.is_some() {
            self.depth -= 1;
            let b = self.bbox(node, ctx, &Transform::IDENTITY);
            self.depth += 1;
            b
        } else {
            None
        };
        let filtered = match filter {
            Some(fv) => crate::filter::render_filtered(self, node, ctx, ectx, fv, |r, c, l| r.content(node, c, &ctx.style, l)),
            None => crate::filter::Outcome::Unfiltered,
        };
        let mut layer = match filtered {
            crate::filter::Outcome::Layer(l) => l,
            crate::filter::Outcome::Nothing => return,
            crate::filter::Outcome::Unfiltered => {
                let Some(mut layer) = self.group() else { return };
                self.content(node, ectx, &ctx.style, &mut layer);
                layer
            }
        };
        match clip {
            None => {}
            // Not a url(): a CSS basic shape (CSS Masking §6.1 / CSS Shapes 1 §3), else ignored.
            Some(None) => {
                let v = get(&self.props[node], "clip-path").unwrap_or("");
                match self.basic_shape_mask(v, st, bbox, ectx) {
                    Some(m) => layer.apply_mask(&m),
                    // An invalid shape clips nothing; one there was no budget for hides the element.
                    None if self.m.stopped().is_some() => return,
                    None => {}
                }
            }
            Some(Some(id)) => match self.clip_mask(&id, bbox, ectx) {
                ClipResult::Mask(m) => layer.apply_mask(&m),
                ClipResult::Ignore => {}
                ClipResult::Nothing => return,
            },
        }
        if let Some(Some(id)) = mask {
            match self.mask_mask(&id, bbox, ectx) {
                ClipResult::Mask(m) => layer.apply_mask(&m),
                // A reference to a missing element is ignored (Chromium renders the element unmasked).
                ClipResult::Ignore => {}
                ClipResult::Nothing => return,
            }
        }
        canvas.draw_pixmap(&layer, st.opacity as f32, None);
    }

    fn children(&mut self, node: usize, ctx: &Ctx, canvas: &mut Pixmap) {
        for k in self.kids(node) {
            self.render(k, ctx, canvas);
        }
    }

    fn content(&mut self, node: usize, ctx: &Ctx, parent: &Style, canvas: &mut Pixmap) {
        let st = &ctx.style;
        let name = self.doc.nodes[node].name();
        match name {
            "g" | "a" => self.children(node, ctx, canvas),
            "switch" => {
                for k in self.kids(node) {
                    let kn = &self.doc.nodes[k];
                    if !kn.is_svg_element() || !self.passes(kn) {
                        continue;
                    }
                    // The first child whose conditions pass is chosen even if it has display: none.
                    self.render(k, ctx, canvas);
                    break;
                }
            }
            "svg" => self.nested_svg(node, None, ctx, st, canvas),
            "use" => self.use_element(node, ctx, st, canvas),
            "text" => text::render_text(self, node, ctx, parent, canvas),
            "image" => self.image(node, ctx, st, canvas),
            _ => self.shape(node, ctx, canvas),
        }
    }

    #[inline(never)]
    fn shape(&mut self, node: usize, ctx: &Ctx, canvas: &mut Pixmap) {
        if let Some(path) = self.shape_path(node, ctx, &ctx.style)
            && let Some(_held) = self.m.keep((), path.segs.capacity() * core::mem::size_of::<geom::Seg>())
        {
            self.draw_path(&path, node, ctx, &ctx.style, canvas, true);
        }
    }

    /// Fill and stroke (in `paint-order`) a user-space path; `markers` adds marker rendering.
    #[inline(never)]
    pub fn draw_path(&mut self, path: &Path, node: usize, ctx: &Ctx, st: &Style, canvas: &mut Pixmap, markers: bool) {
        if !st.visible {
            return;
        }
        let bbox = self.path_bbox(path);
        let order: [u8; 3] = if st.markers_first {
            if st.stroke_first { [2, 1, 0] } else { [2, 0, 1] }
        } else if st.stroke_first {
            [1, 0, 2]
        } else {
            [0, 1, 2]
        };
        for o in order {
            match o {
                0 => self.fill_path(path, st, bbox, ctx, canvas),
                1 => self.stroke_path(path, st, bbox, ctx, canvas),
                _ => {
                    if markers {
                        crate::marker::render_markers(self, path, bbox, node, ctx, st, canvas);
                    }
                }
            }
        }
    }

    pub fn fill_path(&mut self, path: &Path, st: &Style, bbox: Option<Rect>, ctx: &Ctx, canvas: &mut Pixmap) {
        self.fill_path_ex(path, st, bbox, ctx, canvas, false);
    }

    /// Fill; `text` selects glyph rasterization (nonzero always — fill-rule does not apply to text — and
    /// Chromium's glyph-mask treatment, see [`crate::text`]).
    #[inline(never)]
    pub fn fill_path_ex(&mut self, path: &Path, st: &Style, bbox: Option<Rect>, ctx: &Ctx, canvas: &mut Pixmap, text: bool) {
        if matches!(st.fill, Paint::None) {
            return;
        }
        let Some(sh) = self.shader(&st.fill, st, bbox, ctx) else { return };
        let rule = if text { FillRule::NonZero } else { st.fill_rule };
        let Some(polys) = path.transform_in(&ctx.ts, &self.m).and_then(|p| p.flatten_in(crate::raster::FLATTEN_TOL, &self.m)) else { return };
        let aa = if text { st.text_aa } else { st.aa };
        if let Some(mut c) = fill_polys_in(&polys, rule, self.w, self.h, aa, text && TEXT_AAA, &self.m) {
            if text && TEXT_GAMMA {
                for v in c.data.iter_mut() {
                    *v = text_gamma(*v);
                }
            }
            self.paint_coverage(canvas, &c, &sh, st.fill_opacity as f32);
        }
    }

    pub fn stroke_style(&self, st: &Style, ctx: &Ctx) -> Option<StrokeStyle> {
        let width = self.len(st.stroke_width, Axis::Diag, ctx, st);
        if !(width > 0.0) {
            return None;
        }
        let dash = st.dasharray.as_ref().and_then(|d| {
            let v: Vec<f64> = d.iter().map(|l| self.len(*l, Axis::Diag, ctx, st)).collect();
            normalize_dashes(v)
        });
        let off = self.len(st.dashoffset, Axis::Diag, ctx, st);
        Some(StrokeStyle { width, cap: st.cap, join: st.join, miter_limit: st.miter_limit, dash: dash.map(|d| (d, off)) })
    }

    #[inline(never)]
    pub fn stroke_path(&mut self, path: &Path, st: &Style, bbox: Option<Rect>, ctx: &Ctx, canvas: &mut Pixmap) {
        if matches!(st.stroke, Paint::None) {
            return;
        }
        let Some(ss) = self.stroke_style(st, ctx) else { return };
        let Some(sh) = self.shader(&st.stroke, st, bbox, ctx) else { return };
        let Some(polys) = stroke_polys_in(path, &ss, &ctx.ts, &self.m) else { return };
        if let Some(c) = fill_polys_in(&polys, FillRule::NonZero, self.w, self.h, st.aa, false, &self.m) {
            self.paint_coverage(canvas, &c, &sh, st.stroke_opacity as f32);
        }
    }

    /// A new viewport (nested `<svg>`, or the `<symbol>`/`<svg>` a `<use>` instantiates; SVG 2 §8.2).
    #[inline(never)]
    pub fn nested_svg(&mut self, node: usize, use_wh: Option<(Option<f64>, Option<f64>)>, ctx: &Ctx, st: &Style, canvas: &mut Pixmap) {
        let Some((cctx, r)) = self.viewport(node, use_wh, ctx, st) else { return };
        if st.overflow_visible {
            return self.children(node, &cctx, canvas);
        }
        // Nothing inside the viewport, nothing to draw; else only its rectangle is composited.
        let Some(c) = self.cover_rect(r.x, r.y, r.w, r.h, &ctx.ts) else { return };
        let Some(mut layer) = self.m.layer(self.w, self.h).filter(|_| self.m.spend_n(c.data.len(), cost::COMPOSITE)) else { return };
        self.children(node, &cctx, &mut layer);
        canvas.draw_through(&layer, &c);
    }

    /// What a nested `<svg>` or a `<symbol>` draws its children in, and the rectangle it clips them to.
    #[inline(never)]
    fn viewport(&self, node: usize, use_wh: Option<(Option<f64>, Option<f64>)>, ctx: &Ctx, st: &Style) -> Option<(Box<Ctx>, Rect)> {
        let n = &self.doc.nodes[node];
        let x = self.attr_len(node, "x", Axis::X, ctx, st, 0.0);
        let y = self.attr_len(node, "y", Axis::Y, ctx, st, 0.0);
        let mut w = self.attr_len(node, "width", Axis::X, ctx, st, ctx.vw);
        let mut h = self.attr_len(node, "height", Axis::Y, ctx, st, ctx.vh);
        if n.attr("width").is_none() && get(&self.props[node], "width").is_none() {
            w = ctx.vw;
        }
        if n.attr("height").is_none() && get(&self.props[node], "height").is_none() {
            h = ctx.vh;
        }
        if let Some((uw, uh)) = use_wh {
            if let Some(v) = uw {
                w = v;
            }
            if let Some(v) = uh {
                h = v;
            }
        }
        if !(w > 0.0 && h > 0.0) {
            return None;
        }
        let vb = n.attr("viewBox").and_then(parse_view_box);
        let par = n.attr("preserveAspectRatio").map(parse_par).unwrap_or_default();
        let (inner, vw, vh) = match vb {
            Some(v) if v.w > 0.0 && v.h > 0.0 => (view_box_transform(&v, &par, x, y, w, h), v.w, v.h),
            Some(_) => return None,
            None => (Transform::translate(x, y), w, h),
        };
        let mut c = ctx.boxed(ctx.ts.mul(&inner), st.clone());
        (c.vw, c.vh) = (vw, vh);
        Some((c, Rect::new(x, y, w, h)))
    }

    #[inline(never)]
    fn use_element(&mut self, node: usize, ctx: &Ctx, st: &Style, canvas: &mut Pixmap) {
        let Some(target) = self.doc.nodes[node].href().and_then(|h| h.strip_prefix('#')).and_then(|id| self.doc.by_id(id)) else { return };
        // Cycles: the target is being instantiated already, or it contains this use.
        if self.active.contains(&target) || target == node || self.doc.is_ancestor(target, node) {
            return;
        }
        let cctx = self.use_ctx(node, ctx, st);
        self.active.push(target);
        let tn = &self.doc.nodes[target];
        if tn.is_svg("symbol") || tn.is_svg("svg") {
            self.use_viewport(node, target, ctx, &cctx, canvas);
        } else {
            self.render(target, &cctx, canvas);
        }
        self.active.pop();
    }

    /// What the target of a `<use>` is drawn in.
    #[inline(never)]
    fn use_ctx(&mut self, node: usize, ctx: &Ctx, st: &Style) -> Box<Ctx> {
        let x = self.attr_len(node, "x", Axis::X, ctx, st, 0.0);
        let y = self.attr_len(node, "y", Axis::Y, ctx, st, 0.0);
        let mut cctx = ctx.boxed(ctx.ts.mul(&Transform::translate(x, y)), st.clone());
        // The use element is the context element of its shadow tree (SVG 2 §13.3 context-fill/stroke).
        if !matches!(st.fill, Paint::ContextFill | Paint::ContextStroke) && !matches!(st.stroke, Paint::ContextFill | Paint::ContextStroke) {
            let pc = ctx.boxed(ctx.ts, self.doc_style(self.doc.nodes[node].parent.unwrap_or(0)));
            let bb = self.bbox(node, &pc, &Transform::IDENTITY);
            cctx.ctx_elem = Some(Box::new(CtxElem { bbox: bb, ts: ctx.ts, vw: ctx.vw, vh: ctx.vh, style: st.clone() }));
        }
        cctx.ctx_fill = self.resolve_paint(&st.fill, ctx).cloned().map(Box::new);
        cctx.ctx_stroke = self.resolve_paint(&st.stroke, ctx).cloned().map(Box::new);
        cctx
    }

    /// A `<use>` of a `<symbol>` or an `<svg>`.
    #[inline(never)]
    fn use_viewport(&mut self, node: usize, target: usize, ctx: &Ctx, cctx: &Ctx, canvas: &mut Pixmap) {
        let (n, tn) = (&self.doc.nodes[node], &self.doc.nodes[target]);
        let uw = n.attr("width").and_then(parse_length).map(|l| self.len(l, Axis::X, ctx, &cctx.style));
        let uh = n.attr("height").and_then(parse_length).map(|l| self.len(l, Axis::Y, ctx, &cctx.style));
        let symbol = tn.is_svg("symbol");
        // A transform on <symbol> is ignored (Chromium); on an <svg> target it applies (SVG 2).
        let tts = if symbol { cctx.ts } else { cctx.ts.mul(&self.element_transform(target)) };
        let mut own = cctx.boxed(tts, self.style_of(&cctx.style, target));
        if self.m.spent() || (own.style.display_none && !symbol) {
            return;
        }
        // symbol is display:none by UA style only outside of use; its own display property applies.
        own.style.display_none &= !symbol;
        // Group effects on the symbol/svg itself. (Their bounding box is found under the style of the use.)
        let around = cctx.boxed(tts, cctx.style.clone());
        self.with_effects_in(target, &around, &around, &own, canvas, |r, c, layer| r.nested_svg(target, Some((uw, uh)), c, &c.style, layer));
    }

    /// Run `f` with the opacity / clip-path / mask of `node` applied; `ctx` has the element's own style.
    /// `ectx`: the coordinate system clip paths and masks resolve in (for the root: its CSS box, unscaled).
    #[allow(clippy::too_many_arguments)]
    fn with_effects_in(&mut self, node: usize, pctx: &Ctx, ectx: &Ctx, ctx: &Ctx, canvas: &mut Pixmap, f: impl FnOnce(&mut Self, &Ctx, &mut Pixmap)) {
        if ctx.style.opacity < 1.0 || self.has_effects(node) {
            self.effects_in(node, pctx, ectx, ctx, canvas, f);
        } else {
            f(self, ctx, canvas);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn effects_in(&mut self, node: usize, pctx: &Ctx, ectx: &Ctx, ctx: &Ctx, canvas: &mut Pixmap, f: impl FnOnce(&mut Self, &Ctx, &mut Pixmap)) {
        let st = &ctx.style;
        let p = &self.props[node];
        let clip = get(p, "clip-path").and_then(parse_func_iri);
        let mask = get(p, "mask").and_then(parse_func_iri);
        let filter = get(p, "filter").map(|v| v.trim()).filter(|v| !v.is_empty() && *v != "none");
        if st.opacity >= 1.0 && clip.is_none() && mask.is_none() && filter.is_none() {
            f(self, ctx, canvas);
            return;
        }
        let bbox = self.bbox(node, pctx, &Transform::IDENTITY);
        // The bbox is in the content's user space; re-express it in the effects' space.
        let bbox = match ectx.ts.invert() {
            Some(inv) if ectx.ts != ctx.ts => bbox.map(|b| b.transform(&ctx.ts).transform(&inv)),
            _ => bbox,
        };
        let mut layer = match filter {
            Some(fv) => {
                // `f` is consumed only when a filter runs; an invalid filter renders unfiltered.
                let mut f = Some(f);
                let out = crate::filter::render_filtered(self, node, pctx, ctx, fv, |r, c, l| (f.take().unwrap())(r, c, l));
                match out {
                    crate::filter::Outcome::Layer(l) => l,
                    crate::filter::Outcome::Nothing => return,
                    crate::filter::Outcome::Unfiltered => {
                        let Some(mut layer) = self.group() else { return };
                        if let Some(f) = f.take() {
                            f(self, ctx, &mut layer);
                        }
                        layer
                    }
                }
            }
            None => {
                let Some(mut layer) = self.group() else { return };
                f(self, ctx, &mut layer);
                layer
            }
        };
        let ctx = ectx;
        if let Some(id) = clip {
            match self.clip_mask(&id, bbox, ctx) {
                ClipResult::Mask(m) => layer.apply_mask(&m),
                ClipResult::Ignore => {}
                ClipResult::Nothing => return,
            }
        }
        if let Some(id) = mask {
            match self.mask_mask(&id, bbox, ctx) {
                ClipResult::Mask(m) => layer.apply_mask(&m),
                ClipResult::Ignore => {}
                ClipResult::Nothing => return,
            }
        }
        canvas.draw_pixmap(&layer, st.opacity as f32, None);
    }

    #[inline(never)]
    fn image(&mut self, node: usize, ctx: &Ctx, st: &Style, canvas: &mut Pixmap) {
        if !st.visible {
            return;
        }
        let n = &self.doc.nodes[node];
        let Some(href) = n.href() else { return };
        // Unescaped, then decoded: both are read whole, each time the element is drawn.
        if !self.m.spend_n(href.len(), cost::TEXT) {
            return;
        }
        let Some((is_svg, data)) = crate::image::parse_data_url(href, &self.m) else { return };
        // Held while the picture in it is read and drawn.
        let Some(data) = self.m.keep(data, href.len()) else { return };
        let x = self.attr_len(node, "x", Axis::X, ctx, st, 0.0);
        let y = self.attr_len(node, "y", Axis::Y, ctx, st, 0.0);
        let wa = get(&self.props[node], "width").or(n.attr("width")).filter(|v| v.trim() != "auto").and_then(parse_length);
        let ha = get(&self.props[node], "height").or(n.attr("height")).filter(|v| v.trim() != "auto").and_then(parse_length);
        let par = n.attr("preserveAspectRatio").map(parse_par).unwrap_or_default();
        // Raster formats are sniffed; SVG needs its media type (Chromium refuses an untyped SVG data URL).
        if is_svg {
            if self.depth > 8 {
                return;
            }
            // The picture inside is parsed and drawn from this picture's budget.
            let mark = self.m.held();
            let Ok(sub) = crate::Svg::parse_with(&data, &self.m) else {
                self.m.release_to(mark);
                return;
            };
            let (iw, ih) = sub.size_f();
            let (w, h) = match (wa.map(|l| self.len(l, Axis::X, ctx, st)), ha.map(|l| self.len(l, Axis::Y, ctx, st))) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w * ih / iw),
                (None, Some(h)) => (h * iw / ih, h),
                (None, None) => (iw, ih),
            };
            if !(w > 0.0 && h > 0.0) {
                self.m.release_to(mark);
                return;
            }
            // The image's own viewBox (or its intrinsic size) maps into (x, y, w, h) with the referenced
            // document's own preserveAspectRatio — Chromium honours the <image> element's value for SVG images
            // only when it is `none` (stretch).
            let vb = sub.view_box.unwrap_or(Rect::new(0.0, 0.0, iw, ih));
            let ipar = if par.align.is_none() { par } else { sub.par };
            let t = ctx.ts.mul(&view_box_transform(&vb, &ipar, x, y, w, h));
            if let Some(c) = self.cover_rect(x, y, w, h, &ctx.ts)
                && let Some(mut layer) = self.m.layer(self.w, self.h)
                && self.m.level()
                && self.m.spend_n(c.data.len(), cost::COMPOSITE)
            {
                let mut r = Renderer::with_meter(&sub.doc, &sub.props, self.opts, self.w, self.h, self.m.clone());
                r.depth = self.depth + 4;
                sub.render_into(&mut r, t, vb, &mut layer);
                canvas.draw_through(&layer, &c);
            }
            self.m.release_to(mark);
            return;
        }
        let Some(dec) = self.opts.image_decoder else { return };
        let Some(img) = raster_image(dec, &data, &self.m) else { return };
        let (iw, ih) = img.size;
        // `auto` width/height (SVG 2 §12.3): the intrinsic size, or the other dimension times the aspect ratio.
        let (w, h) = match (wa.map(|l| self.len(l, Axis::X, ctx, st)), ha.map(|l| self.len(l, Axis::Y, ctx, st))) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ih / iw),
            (None, Some(h)) => (h * iw / ih, h),
            (None, None) => (iw, ih),
        };
        if !(w > 0.0 && h > 0.0) {
            return;
        }
        let it = view_box_transform(&Rect::new(0.0, 0.0, iw, ih), &par, x, y, w, h);
        // Draw the intersection of the viewport and the placed image.
        let ib = Rect::new(it.e, it.f, iw * it.a, ih * it.d);
        let x0 = x.max(ib.x);
        let y0 = y.max(ib.y);
        let x1 = (x + w).min(ib.right());
        let y1 = (y + h).min(ib.bottom());
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut r = Path::new();
        r.move_to(x0, y0);
        r.line_to(x1, y0);
        r.line_to(x1, y1);
        r.line_to(x0, y1);
        r.close();
        // Upscaled raster images: a cubic filter (IMAGE_CUBIC), as Chromium's high-quality image drawing does.
        let up = ctx.ts.mul(&it).mean_scale() > 1.0;
        let Some(sh) = img.shader(&ctx.ts.mul(&it), st.image_smooth, if up { IMAGE_CUBIC } else { None }) else { return };
        if let Some(c) = self.cover(&r, &ctx.ts, FillRule::NonZero, true) {
            self.paint_coverage(canvas, &c, &sh, 1.0);
        }
        let _ = sqrt(0.0);
    }
}

/// The decoder makes a picture at its full size or not at all. `false` once the callers' decoders make one smaller that does not
/// fit (exec-pixelsize: QUEUE SVGCALLERBUDGET).
const WHOLE_ONLY: bool = false;

/// The grey a picture is drawn as when it cannot be shown.
const NO_PICTURE: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

/// An `<image>`'s raster, premultiplied, or that there is one and it cannot be shown: a grey box, never nothing.
pub(crate) struct Inner {
    /// The pixels, and their bytes counted for as long as this lives.
    pix: Option<(Kept<Pixmap>, Kept<()>)>,
    /// The picture's own size, whatever it was made at.
    pub size: (f64, f64),
    /// How many of its pixels one of `pix` is across.
    k: f64,
}

impl Inner {
    /// What paints it. `it`: from its own size to the canvas.
    pub fn shader(self, it: &Transform, smooth: bool, cubic: Option<(f32, f32)>) -> Option<Shader> {
        let Some((pix, _held)) = self.pix else { return Some(Shader::Solid(NO_PICTURE)) };
        let inv = it.mul(&Transform::new(self.k, 0.0, 0.0, self.k, 0.0, 0.0)).invert()?;
        Some(Shader::Image { inv, pix: pix.take(), smooth: smooth || self.k > 1.0, repeat: false, cubic })
    }
}

/// The work an `<image>`'s raster is charged before the caller's decoder sees it, so the most the decoder may do: some fifty units
/// a pixel, its bytes, and what the smallest costs (tables, a block of input).
pub fn picture_work(data: &[u8]) -> Option<u64> {
    let (w, h) = crate::image::raster_size(data)?;
    Some((w as u64).saturating_mul(h as u64).saturating_mul(60).saturating_add((data.len() as u64).saturating_mul(24)).saturating_add(120_000))
}

/// Weighed by the size its header names before the caller's decoder sees it. `None`: not a picture of a kind we know.
pub(crate) fn raster_image(dec: crate::ImageDecoder, data: &[u8], m: &Rc<Meter>) -> Option<Inner> {
    let (w, h) = crate::image::raster_size(data).filter(|&(w, h)| w > 0 && h > 0)?;
    let grey = Inner { pix: None, size: (w as f64, h as f64), k: 1.0 };
    // The decoder's planes and the picture live together for a moment. What does not
    // fit is not asked of the meter, which would call the whole drawing refused: it is one grey box in it.
    let n = (w as u64).saturating_mul(h as u64);
    let work = picture_work(data)?;
    let fits = usize::try_from(n).ok().and_then(|n| n.checked_mul(12)).is_some_and(|n| m.has(n));
    if WHOLE_ONLY && !fits || work > m.left() / 8 * 7 || !m.spend(work) {
        return Some(grey);
    }
    let Some(img) = dec(data) else { return Some(grey) };
    let (dw, dh) = (img.width, img.height);
    let Some(n) = dw.checked_mul(dh).and_then(|n| n.checked_mul(4)).filter(|&n| n > 0 && img.rgba.len() >= n && m.has(n)) else { return Some(grey) };
    let held = m.keep((), n)?;
    let mut pix = Pixmap { w: dw, h: dh, data: img.rgba };
    pix.data.truncate(n);
    for d in pix.data.chunks_exact_mut(4) {
        let a = d[3] as u32;
        for c in &mut d[..3] {
            *c = crate::raster::div255(*c as u32 * a) as u8;
        }
    }
    // Made at a part of its size? It may lie on its side in the file.
    let (w, h) = if (w > h) != (dw > dh) && w != h { (h, w) } else { (w, h) };
    let k = (w + dw / 2) / dw;
    let part = |full: usize, made: usize| (full / k.max(1)).abs_diff(made) <= 1;
    let reduced = !WHOLE_ONLY && k > 1 && part(w, dw) && part(h, dh);
    let (size, k) = if reduced { ((w as f64, h as f64), k as f64) } else { ((dw as f64, dh as f64), 1.0) };
    Some(Inner { pix: Some((m.keep(pix, 0)?, held)), size, k })
}
