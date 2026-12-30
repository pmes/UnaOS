// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Glyph drawing's font half (ISO 32000-1 §9.4.4, §9.6.6, §9.7): [`GlyphSink::show`] turns a font resource and the
//! bytes of a shown string into the string's outline in TEXT SPACE and its horizontal displacement `tx`. The
//! renderer (PDF2) applies Tm x CTM, paints per the render mode Tr and advances Tm by `tx`; Type 3 glyphs come back
//! as CharProcs ([`Type3Glyph`]) for its content interpreter. One position loop ([`GlyphSink::layout`]) serves both
//! drawing and text extraction. `GlyphSink` is PDF2's `render::TextSink` (the adapter at the end of this file):
//! `page.render(&doc, dpi, &mut GlyphSink::new(&doc, fallback))` draws a page's text.
//!
//! Codes: one byte for simple fonts, the encoding CMap's codespace for Type 0. Code -> glyph: TrueType by the cmap
//! rules of §9.6.6.4 (non-symbolic: name -> AGL -> (3,1), else (1,0) by the name's MacRoman code, else the `post`
//! name; symbolic: (3,0) at code, 0xF000 / 0xF100 / 0xF200 + code, else (1,0) at code); CFF by glyph name through
//! the charset (CID-keyed: CID -> gid through the charset); Type 1 by name; CIDFontType2 by /CIDToGIDMap; a fallback
//! face by the Unicode the name (or /ToUnicode) gives.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, OnceCell, RefCell};

use font_core::cff::Cff;
use font_core::type1::Type1Font;
use font_core::{OutlineSink, Path, PathCmd};

use super::dict::{CidToGid, FontKind, PdfFont, Program, FLAG_SYMBOLIC};
use super::encoding::{MAX_NAME, agl, mac_roman_code};
use super::{Fallback, Matrix, apply, mul};
use crate::budget::cost;
use crate::object::{Dict, Object};
use crate::Document;

/// The text state a shown string needs (§9.3): Tfs, Tc, Tw, Th (1.0 = 100 %), Trise. Tm, the CTM and Tr are the
/// renderer's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextParams {
    pub size: f64,
    pub char_spacing: f64,
    pub word_spacing: f64,
    pub h_scale: f64,
    pub rise: f64,
}

impl Default for TextParams {
    fn default() -> Self {
        TextParams { size: 0.0, char_spacing: 0.0, word_spacing: 0.0, h_scale: 1.0, rise: 0.0 }
    }
}

/// A Type 3 glyph (PDF2's own type, `render::Type3Glyph`): its CharProc (decoded content), the font's /Resources
/// (empty: the page's apply), and `m`, glyph space -> text space; the renderer runs `proc_` under `m` x Tm x CTM.
pub use crate::render::Type3Glyph;

/// What a shown string draws: every glyph's outline in text space, the displacement `tx` (text space units, Tc / Tw /
/// Th applied), and the Type 3 glyphs to run.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub advance: f64,
    pub outline: Path,
    pub type3: Vec<Type3Glyph>,
}

/// A glyph reference into the font's program.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Glyph {
    Gid(u16),
    /// A Type 1 glyph name.
    Name(String),
    /// A Type 3 CharProc name.
    Proc(Vec<u8>),
    /// Nothing to draw (still advances).
    None,
}

/// One glyph of a shown string.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub code: u32,
    /// Type 0: the CID; simple fonts: the code.
    pub cid: u32,
    /// The text-space x of the glyph origin (the sum of the previous glyphs' tx).
    pub pen: f64,
    /// w0, text space at size 1.
    pub width: f64,
    /// This glyph's tx.
    pub advance: f64,
    pub glyph: Glyph,
}

/// The program, parsed for one string (font_core borrows the bytes; parsing is the table directory only).
enum Face<'a> {
    Sfnt(font_core::Font<'a>),
    Cff(Cff<'a>),
    Type1(&'a Type1Font),
    None,
}

impl Face<'_> {
    /// Glyph units -> glyph text space (1 = one text unit at size 1).
    fn matrix(&self) -> Matrix {
        match self {
            Face::Sfnt(f) => {
                let s = 1.0 / f.units_per_em.max(1) as f64;
                [s, 0.0, 0.0, s, 0.0, 0.0]
            }
            Face::Cff(c) => {
                let s = c.font_matrix_scale as f64;
                [s, 0.0, 0.0, s, 0.0, 0.0]
            }
            Face::Type1(t) => t.font_matrix.map(|v| v as f64),
            Face::None => [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
        }
    }
}

fn face<'a>(p: &'a Program<'_>) -> Face<'a> {
    match p {
        Program::Sfnt(b) => font_core::Font::parse(b).map(Face::Sfnt).unwrap_or(Face::None),
        Program::Cff(b) => Cff::parse(b, 0).map(Face::Cff).unwrap_or(Face::None),
        Program::Type1(t) => Face::Type1(t),
        Program::Fallback { data, bold } => match font_core::Font::parse(data) {
            Ok(f) if *bold && f.has_axis(*b"wght") => Face::Sfnt(f.with_variations(&[(*b"wght", 700.0)])),
            Ok(f) => Face::Sfnt(f),
            Err(_) => Face::None,
        },
        Program::None => Face::None,
    }
}

/// The most commands one glyph's outline keeps.
const MAX_CMDS: usize = 1 << 16;

/// A glyph's outline in its font's units and its own advance: read from the program once, however often it is shown.
struct Line {
    path: Path,
    width: f32,
}

impl Line {
    fn room(&self) -> bool {
        self.path.cmds.len() < MAX_CMDS
    }
    fn bytes(&self) -> usize {
        self.path.cmds.capacity() * core::mem::size_of::<PathCmd>() + 128
    }
}

impl OutlineSink for Line {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.room() {
            self.path.move_to(x, y);
        }
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if self.room() {
            self.path.line_to(x, y);
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.room() {
            self.path.quad_to(x1, y1, x, y);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.room() {
            self.path.curve_to(x1, y1, x2, y2, x, y);
        }
    }
    fn close(&mut self) {
        if self.room() {
            self.path.close();
        }
    }
}

/// Reading a glyph's outline from its program. What a hostile one costs is font_core's bound; this is what an ordinary one
/// does several times over, so that a page of many thousand different glyphs ends.
const READ: u64 = 40_000;

/// An outline sink that maps glyph units through `m` into a text-space [`Path`].
struct Xf<'a> {
    m: Matrix,
    out: &'a mut Path,
}

impl Xf<'_> {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        let (a, b) = apply(&self.m, x as f64, y as f64);
        (a as f32, b as f32)
    }
}

impl OutlineSink for Xf<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.out.move_to(a, b);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.out.line_to(a, b);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b) = self.p(x1, y1);
        let (c, d) = self.p(x, y);
        self.out.quad_to(a, b, c, d);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b) = self.p(x1, y1);
        let (c, d) = self.p(x2, y2);
        let (e, f) = self.p(x, y);
        self.out.curve_to(a, b, c, d, e, f);
    }
    fn close(&mut self) {
        self.out.close();
    }
}

fn subtable<'a>(f: &font_core::Font<'a>, platform: u16, encoding: u16) -> Option<font_core::cmap::CmapSubtable<'a>> {
    let c = f.cmap()?;
    (0..c.len()).filter_map(|i| c.subtable(i)).find(|s| s.platform_id == platform && s.encoding_id == encoding)
}

fn nz(g: Option<u16>) -> Option<u16> {
    g.filter(|&g| g != 0)
}

/// §9.6.6.4: a simple TrueType font's code -> gid.
fn truetype_gid(e: &Entry<'_>, doc: &Document, f: &font_core::Font<'_>, code: u32, name: Option<&str>) -> Option<u16> {
    let font = &e.font;
    let symbolic = font.flags & FLAG_SYMBOLIC != 0 || font.encoding.is_none();
    if let (false, Some(n)) = (symbolic, name) {
        if let Some(s) = subtable(f, 3, 1) {
            if let Some(g) = nz(agl(n).and_then(|t| t.chars().next()).and_then(|u| s.glyph(u as u32))) {
                return Some(g);
            }
        }
        if let Some(s) = subtable(f, 1, 0) {
            if let Some(g) = nz(mac_roman_code(n).and_then(|c| s.glyph(c as u32))) {
                return Some(g);
            }
        }
        if let Some(g) = e.named(doc, f, n) {
            return Some(g);
        }
    }
    if let Some(s) = subtable(f, 3, 0) {
        for base in [0u32, 0xF000, 0xF100, 0xF200] {
            if let Some(g) = nz(s.glyph(base + code)) {
                return Some(g);
            }
        }
    }
    for (p, e) in [(1, 0), (3, 1)] {
        if let Some(g) = subtable(f, p, e).and_then(|s| nz(s.glyph(code))) {
            return Some(g);
        }
    }
    None
}

/// The character a fallback face draws for `code`: the encoding's name through the AGL, else /ToUnicode, else the
/// code itself when printable ASCII.
fn fallback_char(font: &PdfFont<'_>, code: u32) -> Option<char> {
    if font.kind != FontKind::Type0 {
        if let Some(c) = font.encoding.as_ref().and_then(|e| e.name(code as u8)).and_then(agl).and_then(|t| t.chars().next()) {
            return Some(c);
        }
    }
    if let Some(c) = font.to_unicode.as_ref().and_then(|m| m.unicode(code)).and_then(|t| t.chars().next()) {
        return Some(c);
    }
    (font.kind != FontKind::Type0 && (32..127).contains(&code)).then(|| code as u8 as char)
}

fn resolve(e: &Entry<'_>, doc: &Document, face: &Face<'_>, code: u32, cid: u32) -> Glyph {
    let font = &e.font;
    let name = || font.encoding.as_ref().and_then(|e| e.name(code as u8));
    if font.kind == FontKind::Type3 {
        return match name() {
            Some(n) if font.type3.as_ref().is_some_and(|t| t.char_procs.contains(n.as_bytes())) => Glyph::Proc(n.as_bytes().to_vec()),
            _ => Glyph::None,
        };
    }
    let gid = |g: Option<u16>| g.map(Glyph::Gid).unwrap_or(Glyph::None);
    if let Program::Fallback { .. } = font.program {
        return match face {
            Face::Sfnt(f) => gid(fallback_char(font, code).map(|c| f.glyph_index(c)).filter(|&g| g != 0)),
            _ => Glyph::None,
        };
    }
    let cff_cid = |cid: u32| -> Option<u16> {
        if font.cff_cids.is_empty() {
            return u16::try_from(cid).ok();
        }
        let c = u16::try_from(cid).ok()?;
        font.cff_cids.binary_search_by_key(&c, |e| e.0).ok().map(|i| font.cff_cids[i].1)
    };
    let cff_name = |n: &str| font.cff_names.binary_search_by(|e| e.0.as_str().cmp(n)).ok().map(|i| font.cff_names[i].1);
    match (font.kind, face) {
        (FontKind::Type0, Face::Sfnt(f)) => {
            if matches!(f.outlines, font_core::Outlines::Cff(_)) {
                return gid(cff_cid(cid));
            }
            gid(match &font.cid_to_gid {
                CidToGid::Identity => u16::try_from(cid).ok(),
                CidToGid::Map(m) => m.get(cid as usize).copied(),
            })
        }
        (FontKind::Type0, Face::Cff(_)) => gid(cff_cid(cid)),
        (_, Face::Type1(t)) => match name() {
            Some(n) if t.has_glyph(n) => Glyph::Name(String::from(n)),
            _ => Glyph::None,
        },
        (_, Face::Cff(_)) => gid(name().and_then(cff_name)),
        (_, Face::Sfnt(f)) => {
            if matches!(f.outlines, font_core::Outlines::Cff(_)) {
                if let Some(g) = name().and_then(cff_name) {
                    return Glyph::Gid(g);
                }
            }
            gid(truetype_gid(e, doc, f, code, name()))
        }
        _ => Glyph::None,
    }
}

/// w0 from the program when the dictionary gives no width (text space at size 1).
fn program_width(e: &Entry<'_>, doc: &Document, face: &Face<'_>, g: &Glyph) -> f64 {
    let m = face.matrix();
    match (face, g) {
        (Face::Sfnt(f), Glyph::Gid(g)) => f.advance(*g) as f64 * m[0],
        (Face::Cff(_), Glyph::Gid(_)) | (Face::Type1(_), Glyph::Name(_)) => e.line(doc, face, g).map_or(0.0, |l| l.width) as f64 * m[0],
        _ => 0.0,
    }
}

/// A font read, and what has been read out of it, all counted by the document's meter until the sink drops it.
struct Entry<'f> {
    key: Dict,
    nodes: usize,
    font: PdfFont<'f>,
    code_work: u64,
    held: Cell<usize>,
    lines: RefCell<BTreeMap<Glyph, Rc<Line>>>,
    lines_held: Cell<usize>,
    procs: RefCell<BTreeMap<Vec<u8>, Rc<[u8]>>>,
    names: OnceCell<Vec<(String, u16)>>,
}

impl Entry<'_> {
    fn hold(&self, doc: &Document, n: usize) -> bool {
        let ok = doc.meter().hold(n);
        if ok {
            self.held.set(self.held.get() + n);
        }
        ok
    }

    /// The outline of `g`; `None` when there is nothing left to pay for it with.
    fn line(&self, doc: &Document, face: &Face<'_>, g: &Glyph) -> Option<Rc<Line>> {
        if let Some(l) = self.lines.borrow().get(g) {
            return Some(l.clone());
        }
        if !doc.pay(READ) {
            return None;
        }
        let mut l = Line { path: Path::new(), width: 0.0 };
        let w = match (face, g) {
            (Face::Sfnt(f), Glyph::Gid(g)) => {
                f.outline(*g, &mut l);
                None
            }
            (Face::Cff(c), Glyph::Gid(g)) => c.outline(*g, &mut l),
            (Face::Type1(t), Glyph::Name(n)) => t.outline(n, &mut l),
            _ => None,
        };
        l.width = w.unwrap_or(0.0);
        let l = Rc::new(l);
        let n = l.bytes();
        // The outlines of one font have an eighth of what reading may hold; the oldest page of them makes way.
        if self.lines_held.get() + n > doc.budget().read.mem / 8 {
            self.lines.borrow_mut().clear();
            let had = self.lines_held.replace(0);
            self.held.set(self.held.get() - had);
            doc.meter().free(had);
        }
        if self.hold(doc, n) {
            self.lines_held.set(self.lines_held.get() + n);
            self.lines.borrow_mut().insert(g.clone(), l.clone());
        }
        Some(l)
    }

    /// The decoded procedure of a Type 3 glyph.
    fn proc_(&self, doc: &Document, name: &[u8]) -> Option<Rc<[u8]>> {
        if let Some(p) = self.procs.borrow().get(name) {
            return Some(p.clone());
        }
        let Object::Stream(s) = doc.get(self.font.type3.as_ref()?.char_procs.get(name)?) else { return None };
        let data = doc.decode(&s).ok()?.data;
        if !self.hold(doc, data.len() + 64) {
            return None;
        }
        let p: Rc<[u8]> = data.into();
        self.procs.borrow_mut().insert(name.to_vec(), p.clone());
        Some(p)
    }

    /// The first glyph of that name. font_core walks the `post` table from its start for every glyph, so the square of the
    /// glyphs is paid for, once.
    fn named(&self, doc: &Document, f: &font_core::Font<'_>, name: &str) -> Option<u16> {
        let v = self.names.get_or_init(|| {
            let n = f.num_glyphs as u64;
            let mut v = Vec::new();
            if !doc.meter().room(n as usize * 64) || !doc.pay(n * (cost::NODE + n / 2)) {
                return v;
            }
            for g in 0..f.num_glyphs {
                if let Some(s) = f.glyph_name(g) {
                    if !doc.pay(s.len() as u64 / 4) {
                        break;
                    }
                    if s.len() <= MAX_NAME {
                        v.push((s, g));
                    }
                }
            }
            v.sort();
            v.dedup_by(|b, a| a.0 == b.0);
            let bytes = v.iter().map(|e| e.0.len() + 48).sum();
            if !self.hold(doc, bytes) {
                v = Vec::new();
            }
            v
        });
        v.binary_search_by(|e| e.0.as_str().cmp(name)).ok().map(|i| v[i].1)
    }
}

/// The font-resource cache and the glyph pipeline. One per page render (or extraction); it owns its fonts.
pub struct GlyphSink<'d, 'f> {
    doc: &'d Document,
    fallback: Fallback<'f>,
    /// Keyed by the font dictionary's value (the renderer hands the resolved dictionary).
    fonts: Vec<Entry<'f>>,
}

impl Drop for GlyphSink<'_, '_> {
    fn drop(&mut self) {
        for e in &self.fonts {
            self.doc.meter().free(e.held.get());
        }
    }
}

impl<'d, 'f> GlyphSink<'d, 'f> {
    pub fn new(doc: &'d Document, fallback: Fallback<'f>) -> Self {
        GlyphSink { doc, fallback, fonts: Vec::new() }
    }

    pub(crate) fn doc(&self) -> &'d Document {
        self.doc
    }

    fn index(&mut self, d: &Dict) -> usize {
        let doc = self.doc;
        if let Some(i) = self.fonts.iter().position(|e| {
            doc.pay(cost::KEY * e.nodes as u64);
            e.key == *d
        }) {
            return i;
        }
        let w = d.weight();
        let mut font = PdfFont::load(doc, d, &self.fallback);
        // The fonts of a page have a third of what reading may hold; the first ones read make way.
        let most = doc.budget().read.mem / 3;
        let mut n = font.held() + w.held();
        if n > most {
            font.shed(&self.fallback);
            n = font.held() + w.held();
        }
        while !self.fonts.is_empty() && (n + self.fonts.iter().map(|e| e.held.get()).sum::<usize>() > most || doc.meter().spare() < n) {
            let e = self.fonts.remove(0);
            doc.meter().free(e.held.get());
        }
        let mut key = d.clone();
        if !doc.meter().hold(n) {
            // Not even without its program: nothing of it is kept, and it draws nothing.
            key = Dict::new();
            font = PdfFont::load(doc, &key, &Fallback::default());
            n = 0;
        }
        self.fonts.push(Entry {
            key,
            nodes: w.nodes,
            code_work: font.code_work(),
            font,
            held: Cell::new(n),
            lines: RefCell::default(),
            lines_held: Cell::new(0),
            procs: RefCell::default(),
            names: OnceCell::new(),
        });
        self.fonts.len() - 1
    }

    /// The font a dictionary reads as (loaded once).
    pub fn font(&mut self, d: &Dict) -> &PdfFont<'f> {
        let i = self.index(d);
        &self.fonts[i].font
    }

    /// The glyph positions of a shown string and its total tx.
    pub fn layout(&mut self, d: &Dict, bytes: &[u8], p: &TextParams) -> (Vec<Placed>, f64) {
        let i = self.index(d);
        let e = &self.fonts[i];
        layout_in(e, self.doc, &face(&e.font.program), bytes, p)
    }

    /// The displacement alone (for a caller that draws nothing).
    pub fn displacement(&mut self, d: &Dict, bytes: &[u8], p: &TextParams) -> f64 {
        self.layout(d, bytes, p).1
    }

    /// Draw a shown string: its outline in text space, its tx, its Type 3 glyphs.
    pub fn show(&mut self, d: &Dict, bytes: &[u8], p: &TextParams) -> Shown {
        let i = self.index(d);
        let doc = self.doc;
        let e = &self.fonts[i];
        let font = &e.font;
        let face = face(&font.program);
        let (placed, advance) = layout_in(e, doc, &face, bytes, p);
        let gm = face.matrix();
        let mut out = Shown { advance, ..Shown::default() };
        for g in &placed {
            let place: Matrix = [p.size * p.h_scale, 0.0, 0.0, p.size, g.pen, p.rise];
            match (&g.glyph, &face) {
                (Glyph::Proc(name), _) => {
                    let Some(t3) = font.type3.as_ref() else { continue };
                    let Some(proc_) = e.proc_(doc, name) else { continue };
                    out.type3.push(Type3Glyph { proc_, resources: t3.resources.clone(), m: mul(&font.font_matrix, &place) });
                }
                (Glyph::None, _) => {}
                (g, _) => {
                    let Some(l) = e.line(doc, &face, g) else { break };
                    let n = l.path.cmds.len();
                    // Kept twice: here, and in the renderer's own shape (`to_svg`).
                    let bytes = (out.outline.cmds.len() + n) * 2 * (core::mem::size_of::<PathCmd>() + core::mem::size_of::<svg_core::geom::Seg>());
                    if !doc.meter().room(bytes) || !doc.pay(n as u64 * cost::POINT) {
                        break;
                    }
                    replay(&l.path, &mut Xf { m: mul(&gm, &place), out: &mut out.outline });
                }
            }
        }
        out
    }
}

fn replay(p: &Path, out: &mut impl OutlineSink) {
    for c in &p.cmds {
        match *c {
            PathCmd::MoveTo(x, y) => out.move_to(x, y),
            PathCmd::LineTo(x, y) => out.line_to(x, y),
            PathCmd::QuadTo(a, b, x, y) => out.quad_to(a, b, x, y),
            PathCmd::CubicTo(a, b, c, d, x, y) => out.curve_to(a, b, c, d, x, y),
            PathCmd::Close => out.close(),
        }
    }
}

fn layout_in(e: &Entry<'_>, doc: &Document, face: &Face<'_>, bytes: &[u8], p: &TextParams) -> (Vec<Placed>, f64) {
    let font = &e.font;
    // A string's codes, their places and names; and for each a walk down the lists of its font (its `cmap` tables four times).
    let tables = if let Face::Sfnt(f) = face { f.cmap().map_or(0, |c| c.len() as u64) } else { 0 };
    let each = core::mem::size_of::<Placed>() + core::mem::size_of::<Type3Glyph>() + 64;
    let work = (e.code_work + 40 * tables).saturating_mul(bytes.len() as u64).saturating_add(cost::FACE);
    if !doc.meter().room(bytes.len().saturating_mul(each)) || !doc.pay(work) {
        return (Vec::new(), 0.0);
    }
    let codes: Vec<(u32, usize)> = match (&font.kind, &font.cmap) {
        (FontKind::Type0, Some(m)) => m.codes(bytes),
        _ => bytes.iter().map(|&b| (b as u32, 1)).collect(),
    };
    let mut pen = 0.0;
    let mut out = Vec::with_capacity(codes.len());
    for (code, len) in codes {
        let cid = match (&font.kind, &font.cmap) {
            (FontKind::Type0, Some(m)) => m.cid(code),
            _ => code,
        };
        let glyph = resolve(e, doc, face, code, cid);
        let width = match font.dict_width(code, cid) {
            Some(w) if font.kind == FontKind::Type3 => w * font.font_matrix[0],
            Some(w) => w / 1000.0,
            None if font.kind == FontKind::Type3 => 0.0,
            None => program_width(e, doc, face, &glyph),
        };
        let ws = if code == 32 && len == 1 { p.word_spacing } else { 0.0 };
        let advance = (width * p.size + p.char_spacing + ws) * p.h_scale;
        out.push(Placed { code, cid, pen, width, advance, glyph });
        pen += advance;
    }
    (out, pen)
}

/// PDF2's font seam (`render::TextSink`, SR313): the run's text state in, the string's glyphs out. The outline goes
/// from font_core's path shape to svg_core's (the renderer's), command for command.
impl crate::render::TextSink for GlyphSink<'_, '_> {
    fn text(&mut self, r: &crate::render::TextRun) -> crate::render::Glyphs {
        let p = TextParams { size: r.size, char_spacing: r.char_spacing, word_spacing: r.word_spacing, h_scale: r.h_scale, rise: r.rise };
        let s = self.show(r.font, r.bytes, &p);
        crate::render::Glyphs { advance: s.advance, outline: to_svg(&s.outline), type3: s.type3 }
    }
}

fn to_svg(p: &Path) -> svg_core::geom::Path {
    let mut out = svg_core::geom::Path::new();
    let f = |x: f32, y: f32| (x as f64, y as f64);
    for c in &p.cmds {
        match *c {
            PathCmd::MoveTo(x, y) => out.move_to(x as f64, y as f64),
            PathCmd::LineTo(x, y) => out.line_to(x as f64, y as f64),
            PathCmd::QuadTo(a, b, x, y) => out.quad_to(f(a, b), f(x, y)),
            PathCmd::CubicTo(a, b, c2, d, x, y) => out.cubic_to(f(a, b), f(c2, d), f(x, y)),
            PathCmd::Close => out.close(),
        }
    }
    out
}
