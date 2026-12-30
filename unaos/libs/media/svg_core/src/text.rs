//! `<text>` / `<tspan>` (SVG 1.1 §10, SVG 2 §11): character collection with `xml:space` white-space handling
//! (§10.15), per-character `x`/`y`/`dx`/`dy`/`rotate` lists assigned innermost-first (§10.5), text chunks
//! started by absolute positions and aligned by `text-anchor` (§10.9.1), `letter-spacing`/`word-spacing`,
//! `baseline-shift` and `dominant-baseline`, `text-decoration`, font selection and per-character fallback
//! through [`crate::fonts::FontSet`], shaping (kerning, ligatures) and glyph outlines through font_core (SR48).
//! Glyphs are drawn as paths with the fill/stroke machinery, so gradients, patterns and strokes apply to text.

use crate::budget::cost;
use crate::fonts::FontSet;
use crate::geom::{Path, Rect, Transform};
use crate::raster::{Mask, Pixmap, fill_coverage_in};
use crate::render::{Ctx, Renderer};
use crate::style::{self, Anchor, Axis, Style, parse_length_list};
use crate::xml::Kind;
use alloc::string::String;
use alloc::vec::Vec;
use font_core::{OutlineSink, ShapeOptions};

#[derive(Clone)]
struct Ch {
    c: char,
    style: usize,
    x: Option<f64>,
    y: Option<f64>,
    dx: f64,
    dy: f64,
    rotate: f64,
    decor: u8,
    decor_style: usize,
    /// Accumulated baseline-shift of the enclosing text content elements (px, positive = down).
    bshift: f64,
}

struct Frame {
    xs: Vec<f64>,
    ys: Vec<f64>,
    dxs: Vec<f64>,
    dys: Vec<f64>,
    rots: Vec<f64>,
    count: usize,
}

struct Collector<'r, 'a> {
    r: &'r Renderer<'a>,
    ctx: &'r Ctx,
    styles: Vec<Style>,
    /// Per style: the element it belongs to and the enclosing element's style index.
    nodes: Vec<usize>,
    parents: Vec<Option<usize>>,
    stack: Vec<usize>,
    chars: Vec<Ch>,
    frames: Vec<Frame>,
}

impl Collector<'_, '_> {
    fn lens(&self, node: usize, a: &str, axis: Axis, st: &Style) -> Vec<f64> {
        let m = &self.r.m;
        // A number is two bytes at least, and is held twice for a moment. Its text was paid for with the element's style.
        let Some(v) = self.r.doc.nodes[node].attr(a).filter(|v| m.room(v.len().saturating_mul(24))).and_then(parse_length_list) else { return Vec::new() };
        let Some(mut out) = m.list(v.len()) else { return Vec::new() };
        out.extend(v.into_iter().map(|l| self.r.len(l, axis, self.ctx, st)));
        out
    }

    fn push_char(&mut self, c: char, style: usize, decor: u8, decor_style: usize, bshift: f64) {
        // Every enclosing element is asked for the character's place; what follows (its face, shape and outline) is paid
        // for here too, and held in some ten small records.
        if !self.r.m.spend(cost::GLYPH + 6 * self.frames.len() as u64) || !self.r.m.room((self.chars.len() + 1).saturating_mul(1000)) || !self.r.m.grow(&mut self.chars, 1) {
            return;
        }
        let (mut x, mut y, mut dx, mut dy, mut rot) = (None, None, None, None, None);
        for f in self.frames.iter().rev() {
            let k = f.count;
            if x.is_none() && k < f.xs.len() {
                x = Some(f.xs[k]);
            }
            if y.is_none() && k < f.ys.len() {
                y = Some(f.ys[k]);
            }
            if dx.is_none() && k < f.dxs.len() {
                dx = Some(f.dxs[k]);
            }
            if dy.is_none() && k < f.dys.len() {
                dy = Some(f.dys[k]);
            }
            if rot.is_none() && !f.rots.is_empty() {
                rot = Some(f.rots[k.min(f.rots.len() - 1)]);
            }
        }
        for f in self.frames.iter_mut() {
            f.count += 1;
        }
        self.chars.push(Ch { c, style, x, y, dx: dx.unwrap_or(0.0), dy: dy.unwrap_or(0.0), rotate: rot.unwrap_or(0.0), decor, decor_style, bshift });
    }

    fn walk(&mut self, node: usize, parent_style: &Style, decor: u8, decor_style: usize, preserve_parent: bool, bshift: f64) {
        let n = &self.r.doc.nodes[node];
        let st = self.r.style_of(parent_style, node);
        if st.display_none {
            return;
        }
        let preserve = st.preserve_space || (preserve_parent && style::get(&self.r.props[node], "xml:space").is_none());
        let sidx = self.styles.len();
        let bshift = bshift + baseline_shift(self.r, &st);
        self.styles.push(st.clone());
        self.nodes.push(node);
        self.parents.push(self.stack.last().copied());
        self.stack.push(sidx);
        let (decor, decor_style) = if st.decoration != 0 { (st.decoration | decor, sidx) } else { (decor, decor_style) };
        let frame = Frame {
            xs: self.lens(node, "x", Axis::X, &st),
            ys: self.lens(node, "y", Axis::Y, &st),
            dxs: self.lens(node, "dx", Axis::X, &st),
            dys: self.lens(node, "dy", Axis::Y, &st),
            rots: n.attr("rotate").filter(|v| self.r.m.room(v.len().saturating_mul(12))).and_then(crate::geom::number_list).unwrap_or_default(),
            count: 0,
        };
        self.frames.push(frame);
        // The styles of all the elements are kept side by side.
        if !self.r.m.room(self.styles.iter().map(|s| s.heap() + core::mem::size_of::<Style>()).sum()) || !self.r.m.spend_n(self.styles.len(), 10) {
            self.frames.pop();
            self.stack.pop();
            return;
        }
        let doc = self.r.doc;
        for &k in &n.children {
            match &doc.nodes[k].kind {
                Kind::Text(t) => {
                    if !self.r.m.spend_n(t.len(), 2) {
                        break;
                    }
                    for c in t.chars() {
                        let c = match c {
                            '\n' | '\r' if !preserve => continue,
                            '\n' | '\r' | '\t' => ' ',
                            c => c,
                        };
                        if c == ' ' && !preserve {
                            // Collapse runs, drop leading spaces.
                            match self.chars.last() {
                                None => continue,
                                Some(l) if l.c == ' ' => continue,
                                _ => {}
                            }
                        }
                        self.push_char(c, sidx, decor, decor_style, bshift);
                    }
                }
                Kind::Element { .. } => {
                    let kn = &self.r.doc.nodes[k];
                    if kn.is_svg("tspan") || kn.is_svg("a") {
                        self.walk(k, &st, decor, decor_style, preserve, bshift);
                    }
                }
                _ => {}
            }
        }
        self.frames.pop();
        self.stack.pop();
    }
}

/// One drawable run: glyph outlines in user space and the style that paints them.
pub struct Run {
    pub style: usize,
    pub path: Path,
    pub decorations: Vec<(u8, usize, Path)>,
    deco_segs: Vec<DecoSeg>,
}

#[derive(Clone, Copy)]
struct DecoSeg {
    bit: u8,
    style: usize,
    x0: f64,
    x1: f64,
    y: f64,
    y0: f64,
    y1: f64,
    rot: f64,
}

pub struct Layout {
    pub styles: Vec<Style>,
    /// Per style index: its element and the enclosing element's style index.
    pub nodes: Vec<usize>,
    pub parents: Vec<Option<usize>>,
    pub runs: Vec<Run>,
    pub bbox: Option<Rect>,
}

struct Sink {
    t: Transform,
    path: Path,
}

impl OutlineSink for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.t.apply(x as f64, y as f64);
        self.path.move_to(p.0, p.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.t.apply(x as f64, y as f64);
        self.path.line_to(p.0, p.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let a = self.t.apply(x1 as f64, y1 as f64);
        let p = self.t.apply(x as f64, y as f64);
        self.path.quad_to(a, p);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let a = self.t.apply(x1 as f64, y1 as f64);
        let b = self.t.apply(x2 as f64, y2 as f64);
        let p = self.t.apply(x as f64, y as f64);
        self.path.cubic_to(a, b, p);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

struct Placed {
    ch: usize,
    face: usize,
    glyph: u16,
    x: f64,
    y: f64,
    advance: f64,
    chunk: usize,
}

/// `baseline-shift` of one element (CSS Inline 3 / SVG 1.1 §10.9.2), positive = down. `sub`/`super` move by
/// half the font's ascent + descent — what Chromium does (measured against its rendering).
fn baseline_shift(r: &Renderer, st: &Style) -> f64 {
    let half = || {
        r.opts
            .fonts
            .and_then(|fs| fs.select(&st.font_family, st.font_weight, st.italic).and_then(|i| fs.faces[i].font().map(|f| {
                let (a, d, _) = f.line_metrics();
                (a as f64 - d as f64) / 2.0 / f.units_per_em as f64 * st.font_size
            })))
            .unwrap_or(st.font_size * 0.6)
    };
    match st.baseline_shift.as_deref() {
        Some("sub") => half(),
        Some("super") => -half(),
        Some("baseline") | None => 0.0,
        Some(v) => match style::parse_length(v) {
            Some(l) if l.unit == style::Unit::Percent => -l.v / 100.0 * st.font_size,
            Some(l) => -style::resolve(l, Axis::X, 0.0, 0.0, st.font_size),
            None => 0.0,
        },
    }
}

fn baseline_offset(st: &Style, font: &font_core::Font) -> f64 {
    let s = st.font_size / font.units_per_em as f64;
    let (asc, desc, _) = font.line_metrics();
    let (asc, desc) = (asc as f64 * s, desc as f64 * s);
    let xh = font.os2.and_then(|o| o.x_height).map(|v| v as f64 * s).unwrap_or(asc * 0.5);
    let y = match st.dominant_baseline.as_deref() {
        Some("middle") => xh / 2.0,
        Some("central") => (asc + desc) / 2.0,
        Some("hanging") => asc * 0.8,
        Some("mathematical") => asc * 0.5,
        Some("text-before-edge") | Some("text-top") | Some("before-edge") => asc,
        Some("text-after-edge") | Some("text-bottom") | Some("after-edge") | Some("ideographic") => desc,
        _ => 0.0,
    };
    y
}

pub fn layout(r: &Renderer, node: usize, ctx: &Ctx, parent: &Style) -> Option<Layout> {
    let fonts: &FontSet = r.opts.fonts?;
    let mut col = Collector { r, ctx, styles: Vec::new(), nodes: Vec::new(), parents: Vec::new(), stack: Vec::new(), chars: Vec::new(), frames: Vec::new() };
    col.walk(node, parent, 0, 0, false, 0.0);
    // Trailing space (default white-space handling).
    let root_preserve = col.styles.first().map(|s| s.preserve_space).unwrap_or(false);
    if !root_preserve {
        while col.chars.last().map(|c| c.c == ' ' && !col.styles[c.style].preserve_space).unwrap_or(false) {
            col.chars.pop();
        }
    }
    let styles = col.styles;
    let (nodes, parents) = (col.nodes, col.parents);
    let chars = col.chars;
    if chars.is_empty() {
        return Some(Layout { styles, nodes, parents, runs: Vec::new(), bbox: None });
    }
    // Font face per character (with fallback).
    let mut faces = r.m.list(chars.len())?;
    let mut primary_cache: Vec<Option<usize>> = r.m.list(styles.len())?;
    primary_cache.resize(styles.len(), None);
    for ch in &chars {
        let st = &styles[ch.style];
        let p = match primary_cache[ch.style] {
            Some(p) => Some(p),
            None => {
                let p = fonts.select(&st.font_family, st.font_weight, st.italic);
                primary_cache[ch.style] = p;
                p
            }
        };
        let Some(p) = p else { return None };
        let has = fonts.faces[p].font().map(|f| f.glyph_index(ch.c) != 0).unwrap_or(false);
        let f = if has || ch.c == ' ' || ch.c.is_control() || !r.m.spend_n(fonts.faces.len(), 100) { p } else { fonts.fallback_for(ch.c, st.font_weight, st.italic, p).unwrap_or(p) };
        faces.push(f);
    }
    // Shaping runs: consecutive characters with the same face and the same spacing/size parameters are shaped
    // together (kerning and ligatures cross tspan boundaries); x/y/dx/dy then adjust each cluster (SVG 2 §11.8).
    let mut placed: Vec<Placed> = Vec::new();
    let (mut px, mut py) = (0.0f64, 0.0f64);
    let mut chunk = 0usize;
    let key = |c: &Ch, f: usize| {
        let st = &styles[c.style];
        (f, st.font_size.to_bits(), st.letter_spacing.to_bits(), st.word_spacing.to_bits(), st.kerning)
    };
    let mut i = 0;
    while i < chars.len() {
        let k0 = key(&chars[i], faces[i]);
        let mut j = i + 1;
        // An absolute x or y starts a new text chunk: Chromium does not shape (kern) across it; dx/dy it does.
        while j < chars.len() && key(&chars[j], faces[j]) == k0 && chars[j].x.is_none() && chars[j].y.is_none() {
            j += 1;
        }
        let face = &fonts.faces[faces[i]];
        let Some(font) = face.font() else {
            i = j;
            continue;
        };
        let st0 = &styles[chars[i].style];
        let scale = st0.font_size / font.units_per_em as f64;
        let text: String = chars[i..j].iter().map(|c| c.c).collect();
        let byte_to_char: Vec<usize> = {
            let mut v = alloc::vec![0usize; text.len() + 1];
            for (ci, (b, _)) in text.char_indices().enumerate() {
                v[b] = ci;
            }
            v
        };
        let opts = ShapeOptions { kerning: st0.kerning, ligatures: st0.letter_spacing == 0.0 };
        // font_core returns glyphs in VISUAL order (UAX #9 + per-run direction). Only the run's first LOGICAL
        // character can carry an absolute x/y (the run is cut there), so it positions the run's start before any
        // glyph is placed; dx/dy of the others apply as their clusters come by.
        // The paragraph direction is CSS `direction` (initial ltr), not UAX #9 P2/P3 — as in a browser.
        let dir = if st0.rtl { font_core::Direction::Rtl } else { font_core::Direction::Ltr };
        let glyphs = font_core::shape_dir(&font, &text, &opts, dir);
        {
            let c = &chars[i];
            if c.x.is_some() || c.y.is_some() {
                if let Some(x) = c.x {
                    px = x;
                }
                if let Some(y) = c.y {
                    py = y;
                }
                if !placed.is_empty() {
                    chunk += 1;
                }
            }
            px += c.dx;
            py += c.dy;
        }
        for (gi, g) in glyphs.iter().enumerate() {
            let ci = i + byte_to_char[g.cluster.min(text.len())];
            let cluster_start = gi == 0 || glyphs[gi - 1].cluster != g.cluster;
            if cluster_start && ci != i {
                let c = &chars[ci];
                px += c.dx;
                py += c.dy;
            }
            let cst = &styles[chars[ci].style];
            let bo = baseline_offset(cst, &font) + chars[ci].bshift;
            // Letter spacing once per cluster (after its last glyph).
            let cluster_end = glyphs.get(gi + 1).map(|n| n.cluster != g.cluster).unwrap_or(true);
            let mut adv = g.x_advance as f64 * scale;
            if cluster_end {
                adv += st0.letter_spacing;
                if chars[ci].c == ' ' {
                    adv += st0.word_spacing;
                }
            }
            if !r.m.grow(&mut placed, 1) {
                return None;
            }
            placed.push(Placed { ch: ci, face: faces[i], glyph: g.glyph, x: px + g.x_offset as f64 * scale, y: py - g.y_offset as f64 * scale + bo, advance: adv, chunk });
            px += adv;
        }
        i = j;
    }
    // text-anchor per chunk.
    let nchunks = chunk + 1;
    let (mut chunk_end, mut chunk_begin, mut chunk_anchor, mut seen) = (r.m.list(nchunks)?, r.m.list(nchunks)?, r.m.list(nchunks)?, r.m.list(nchunks)?);
    chunk_end.resize(nchunks, 0.0f64);
    chunk_begin.resize(nchunks, f64::INFINITY);
    chunk_anchor.resize(nchunks, Anchor::Start);
    seen.resize(nchunks, false);
    for p in &placed {
        let c = p.chunk;
        if !seen[c] {
            seen[c] = true;
            chunk_anchor[c] = styles[chars[p.ch].style].anchor;
            chunk_begin[c] = p.x;
        }
        chunk_begin[c] = chunk_begin[c].min(p.x);
        chunk_end[c] = chunk_end[c].max(p.x + p.advance);
    }
    for p in placed.iter_mut() {
        let c = p.chunk;
        let w = chunk_end[c] - chunk_begin[c];
        match chunk_anchor[c] {
            Anchor::Middle => p.x -= w / 2.0,
            Anchor::End => p.x -= w,
            Anchor::Start => {}
        }
    }
    // Outlines into runs (one per style), decorations, and the cell bbox.
    let mut runs: Vec<Run> = Vec::new();
    let mut bounds = crate::geom::Bounds::new();
    let mut any = false;
    let mut held = 0usize; // segments of the runs so far
    for p in &placed {
        let ch = &chars[p.ch];
        let st = &styles[ch.style];
        let face = &fonts.faces[p.face];
        let Some(font) = face.font() else { continue };
        let s = st.font_size / font.units_per_em as f64;
        let rot = Transform::rotate(ch.rotate);
        let gt = Transform::translate(p.x, p.y).mul(&rot).mul(&Transform::scale(s, -s));
        let (asc, desc, _) = font.line_metrics();
        let cell = [(0.0, asc as f64), (p.advance / s, asc as f64), (p.advance / s, desc as f64), (0.0, desc as f64)];
        for c in cell {
            bounds.add(gt.apply(c.0, c.1));
            any = true;
        }
        let mut sink = Sink { t: gt, path: Path::new() };
        font.outline(p.glyph, &mut sink);
        held = held.saturating_add(sink.path.segs.len());
        if !r.m.spend_n(sink.path.segs.len(), cost::POINT) || !r.m.room(held.saturating_mul(2 * core::mem::size_of::<crate::geom::Seg>())) {
            break;
        }
        let run = match runs.last_mut() {
            Some(r) if r.style == ch.style => r,
            _ => {
                runs.push(Run { style: ch.style, path: Path::new(), decorations: Vec::new(), deco_segs: Vec::new() });
                runs.last_mut().unwrap()
            }
        };
        run.path.extend(&sink.path);
        if ch.decor != 0 {
            // Chromium's decoration metrics (measured): thickness font-size/10; underline centred on the
            // font's underline position; overline sitting on the ascent line; line-through centred at 2/3
            // of the x-height.
            let dst = &styles[ch.decor_style];
            let ds = dst.font_size / font.units_per_em as f64;
            let t = dst.font_size / 10.0;
            let up = font.post.map(|p| p.underline_position as f64).unwrap_or(-(font.units_per_em as f64) / 10.0) * ds;
            let xh = font.os2.and_then(|o| o.x_height).filter(|&v| v > 0).unwrap_or(asc / 2) as f64 * ds;
            let lines: [(u8, f64); 3] = [
                (style::DECOR_UNDERLINE, -up),
                (style::DECOR_OVERLINE, -(asc as f64) * ds - t / 2.0),
                (style::DECOR_LINE_THROUGH, -xh * 2.0 / 3.0),
            ];
            for (bit, off) in lines {
                if ch.decor & bit == 0 {
                    continue;
                }
                let seg = DecoSeg { bit, style: ch.decor_style, x0: p.x, x1: p.x + p.advance, y: p.y, y0: off - t / 2.0, y1: off + t / 2.0, rot: ch.rotate };
                // Merge with the previous segment when it continues it (one rectangle per decorated run).
                match run.deco_segs.iter_mut().rev().find(|d| d.bit == bit) {
                    Some(d) if d.style == seg.style && d.rot == 0.0 && seg.rot == 0.0 && d.y == seg.y && d.y0 == seg.y0 && (d.x1 - seg.x0).abs() < 1e-6 => d.x1 = seg.x1,
                    _ => run.deco_segs.push(seg),
                }
            }
        }
    }
    for run in runs.iter_mut() {
        for d in core::mem::take(&mut run.deco_segs) {
            let base = Transform::translate(d.x0, d.y).mul(&Transform::rotate(d.rot));
            let w = d.x1 - d.x0;
            let q: Vec<(f64, f64)> = [(0.0, d.y0), (w, d.y0), (w, d.y1), (0.0, d.y1)].iter().map(|&(x, y)| base.apply(x, y)).collect();
            let mut path = Path::new();
            path.move_to(q[0].0, q[0].1);
            path.line_to(q[1].0, q[1].1);
            path.line_to(q[2].0, q[2].1);
            path.line_to(q[3].0, q[3].1);
            path.close();
            run.decorations.push((d.bit, d.style, path));
        }
    }
    Some(Layout { styles, nodes, parents, runs, bbox: if any { bounds.rect() } else { None } })
}

pub fn render_text(r: &mut Renderer, node: usize, ctx: &Ctx, parent: &Style, canvas: &mut Pixmap) {
    let Some(lay) = layout(r, node, ctx, parent) else { return };
    // Runs inside a <tspan> with a `filter` (SVG 2) render together through it: group the runs by their
    // innermost filtered tspan, each group drawn where its first run falls in document order.
    let owner = |mut s: usize| -> Option<usize> {
        loop {
            let n = lay.nodes[s];
            if n != node && style::get(&r.props[n], "filter").map(|v| !v.trim().is_empty() && v.trim() != "none").unwrap_or(false) {
                return Some(s);
            }
            s = lay.parents[s]?;
        }
    };
    let mut groups: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    for (i, run) in lay.runs.iter().enumerate() {
        // Its ancestors, and the groups so far, are walked for each run.
        if !r.m.spend_n(groups.len() + 256.min(lay.nodes.len()), 10) {
            break;
        }
        let o = owner(run.style);
        match groups.iter_mut().find(|g| o.is_some() && g.0 == o) {
            Some(g) => g.1.push(i),
            None => groups.push((o, alloc::vec![i])),
        }
    }
    for (o, runs) in &groups {
        let Some(o) = *o else {
            for &i in runs {
                draw_run(r, &lay, i, ctx, canvas);
            }
            continue;
        };
        let onode = lay.nodes[o];
        let fv = String::from(style::get(&r.props[onode], "filter").unwrap_or(""));
        let mut gb: Option<Rect> = None;
        for &i in runs {
            if let Some(b) = lay.runs[i].path.bbox() {
                gb = Some(gb.map(|a| a.union(&b)).unwrap_or(b));
            }
        }
        let ectx = Ctx { style: lay.styles[o].clone(), ..ctx.clone() };
        let lay_ref = &lay;
        match crate::filter::render_filtered_bbox(r, onode, gb, &ectx, &fv, |r2, c, l| {
            for &i in runs {
                draw_run(r2, lay_ref, i, c, l);
            }
        }) {
            crate::filter::Outcome::Layer(l) => canvas.draw_pixmap(&l, 1.0, None),
            crate::filter::Outcome::Nothing => {}
            crate::filter::Outcome::Unfiltered => {
                for &i in runs {
                    draw_run(r, &lay, i, ctx, canvas);
                }
            }
        }
    }
}

fn draw_run(r: &mut Renderer, lay: &Layout, i: usize, ctx: &Ctx, canvas: &mut Pixmap) {
    let bbox = lay.bbox;
    let run = &lay.runs[i];
    let rs = &lay.styles[run.style];
    if !rs.visible {
        return;
    }
    // Underline and overline under the text, line-through over it (CSS Text Decoration 3 §3).
    for (bit, ds, d) in &run.decorations {
        if *bit != style::DECOR_LINE_THROUGH {
            let dst = lay.styles[*ds].clone();
            r.fill_path(d, &dst, bbox, ctx, canvas);
            r.stroke_path(d, &dst, bbox, ctx, canvas);
        }
    }
    let rs = rs.clone();
    if rs.stroke_first {
        r.stroke_path(&run.path, &rs, bbox, ctx, canvas);
        r.fill_path_ex(&run.path, &rs, bbox, ctx, canvas, true);
    } else {
        r.fill_path_ex(&run.path, &rs, bbox, ctx, canvas, true);
        r.stroke_path(&run.path, &rs, bbox, ctx, canvas);
    }
    for (bit, ds, d) in &run.decorations {
        if *bit == style::DECOR_LINE_THROUGH {
            let dst = lay.styles[*ds].clone();
            r.fill_path(d, &dst, bbox, ctx, canvas);
            r.stroke_path(d, &dst, bbox, ctx, canvas);
        }
    }
}

pub fn text_bbox(r: &mut Renderer, node: usize, ctx: &Ctx, _st: &Style, t: &Transform) -> Option<Rect> {
    let lay = layout(r, node, ctx, &ctx.style)?;
    lay.bbox.map(|b| b.transform(t))
}

pub fn clip_text(r: &mut Renderer, node: usize, ctx: &Ctx, mask: &mut Mask) {
    let Some(lay) = layout(r, node, ctx, &ctx.style) else { return };
    for run in &lay.runs {
        let rs = &lay.styles[run.style];
        if !rs.visible {
            continue;
        }
        if let Some(c) = run.path.transform_in(&ctx.ts, &r.m).and_then(|p| fill_coverage_in(&p, rs.clip_rule, r.w, r.h, rs.aa, &r.m)) {
            mask.union_coverage(&c);
        }
    }
}
