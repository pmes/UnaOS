// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The document: objects resolved through the cross-reference, the page tree (ISO 32000-1 §7.7.3) and the
//! document information dictionary (§14.3.3).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use crate::filters::{self, Decoded};
use crate::lexer::{Lexer, Token, find, is_white};
use crate::object::{Dict, Object, Ref, Stream, parse_from, parse_indirect, text_string};
pub use crate::xref::XrefKind;
use crate::xref::{self, XrefEntry};
use crate::{Error, MAX_DEPTH, MAX_PAGES};

pub mod spans;

/// One page, its inheritable attributes already resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// /MediaBox as `[llx, lly, urx, ury]` (normalised so `ll < ur`; US Letter when absent).
    pub media_box: [f64; 4],
    /// /CropBox (the media box when absent).
    pub crop_box: [f64; 4],
    /// /Rotate, normalised to 0, 90, 180 or 270.
    pub rotate: i32,
    /// /Resources (empty when absent).
    pub resources: Dict,
    /// Every /Contents stream decoded and joined with a newline.
    pub contents: Vec<u8>,
    /// The page dictionary's own /Annots as written (a reference or an array; not inherited), null when absent
    /// (PDFFORMS SR326: `crate::annots` reads it).
    pub annots: Object,
    /// The page object's reference (`None` for a page written directly inside /Kids): what a destination names.
    pub obj: Option<Ref>,
}

/// The document information dictionary's text strings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
}

/// A decoded object stream: its data, where its objects start, and the (number, offset) pairs.
struct ObjStm {
    data: Vec<u8>,
    first: usize,
    pairs: Vec<(u32, usize)>,
}

/// Where a document's objects are read from: the file in hand, or a source (SR1683).
enum Body {
    Hand(Vec<u8>),
    At(spans::Source),
}

/// A parsed PDF. Single owner; the caches make `resolve` take `&self`.
pub struct Document {
    body: Body,
    entries: BTreeMap<u32, XrefEntry>,
    trailer: Dict,
    kind: XrefKind,
    version: String,
    cache: RefCell<BTreeMap<(u32, u16), Object>>,
    objstms: RefCell<BTreeMap<u32, ObjStm>>,
    busy: RefCell<BTreeSet<u32>>,
    crypt: Option<crate::crypt::Handler>,
    /// The bytes its streams may still decode to, all together ([`Document::parse_within`]).
    left: Cell<usize>,
}

impl Document {
    /// Parse a PDF with the empty user password: an unencrypted file, or an encrypted one that opens without a
    /// password (the common case). [`Document::parse_with_password`] for any other.
    pub fn parse(bytes: &[u8]) -> Result<Document, Error> {
        Document::parse_with_password(bytes, b"")
    }

    /// Parse a PDF: header, cross-reference (reconstructed when broken), trailer. An /Encrypt dictionary is opened
    /// with `password`, the user or the owner password (`crate::crypt`, PDFCRYPT SR315): [`Error::Password`] when it is
    /// neither, [`Error::Encrypted`] for a standard dictionary the handler cannot read.
    pub fn parse_with_password(bytes: &[u8], password: &[u8]) -> Result<Document, Error> {
        Document::open(bytes, password, usize::MAX)
    }

    /// THUMB-PDF (LEDGER SR1642): [`Document::parse`] for a caller with little room and time: everything the file's
    /// streams decode to (its index, object streams, fonts, page content; not images, which a render bounds one by
    /// one) comes to at most `most` bytes over the document's life; past that a stream answers [`Error::TooLarge`].
    pub fn parse_within(bytes: &[u8], most: usize) -> Result<Document, Error> {
        Document::open(bytes, b"", most)
    }

    fn open(bytes: &[u8], password: &[u8], most: usize) -> Result<Document, Error> {
        let left = Cell::new(most);
        let version = Document::version_in(bytes);
        if let Ok(loaded) = xref::load_within(bytes, &left) {
            let mut doc = Document::new(Body::Hand(bytes.to_vec()), loaded.entries, loaded.trailer, loaded.kind, version.clone(), left.clone());
            if doc.is_encrypted() {
                doc.open_crypt(password)?;
            }
            if doc.catalog().is_some() {
                return Ok(doc);
            }
        }
        Document::rebuild(bytes, version, password, left)
    }

    /// The header's version, looked for in the first 1024 bytes.
    fn version_in(bytes: &[u8]) -> String {
        match find(&bytes[..bytes.len().min(1024)], b"%PDF-", 0) {
            Some(p) => {
                let mut e = p + 5;
                while e < bytes.len() && !is_white(bytes[e]) && e - p < 16 {
                    e += 1;
                }
                String::from_utf8_lossy(&bytes[p + 5..e]).into_owned()
            }
            None => String::new(),
        }
    }

    fn new(body: Body, entries: BTreeMap<u32, XrefEntry>, trailer: Dict, kind: XrefKind, version: String, left: Cell<usize>) -> Self {
        Document {
            body,
            entries,
            trailer,
            kind,
            version,
            cache: RefCell::new(BTreeMap::new()),
            objstms: RefCell::new(BTreeMap::new()),
            busy: RefCell::new(BTreeSet::new()),
            crypt: None,
            left,
        }
    }

    /// The reconstruction path: scan for objects, add every object stream's members, find /Root.
    fn rebuild(bytes: &[u8], version: String, password: &[u8], left: Cell<usize>) -> Result<Document, Error> {
        let (entries, trailer) = xref::reconstruct(bytes);
        let mut doc = Document::new(Body::Hand(bytes.to_vec()), entries, trailer, XrefKind::Rebuilt, version, left);
        let (mut catalog, xref_dict) = doc.scan_members();
        if !doc.trailer.contains(b"Root") {
            if let Some(d) = xref_dict {
                for (k, v) in d.iter() {
                    if matches!(k, b"Root" | b"Info" | b"Encrypt" | b"ID") {
                        doc.trailer.insert(k.to_vec(), v.clone());
                    }
                }
            }
        }
        doc.cache.borrow_mut().clear();
        if doc.is_encrypted() {
            // The object streams decode only once the key is known: scan again.
            doc.open_crypt(password)?;
            catalog = doc.scan_members().0.or(catalog);
            doc.cache.borrow_mut().clear();
        }
        if doc.catalog().is_none() {
            // An object stream may hold the catalog; look again now that its members are listed.
            if catalog.is_none() {
                let nums: Vec<u32> = doc.entries.keys().copied().collect();
                catalog = nums.into_iter().find(|&n| {
                    doc.resolve(Ref { num: n, generation: 0 })
                        .ok()
                        .is_some_and(|o| o.as_dict().is_some_and(|d| d.name(b"Type") == Some(&b"Catalog"[..])))
                });
            }
            let Some(c) = catalog else { return Err(Error::Missing) };
            doc.trailer.insert(b"Root".to_vec(), Object::Ref(Ref { num: c, generation: 0 }));
        }
        if doc.catalog().is_none() {
            return Err(Error::Missing);
        }
        Ok(doc)
    }

    /// The header's version (`1.7`), empty when the file has no `%PDF-` header.
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn xref_kind(&self) -> XrefKind {
        self.kind
    }

    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }

    /// How many objects the cross-reference names.
    pub fn object_count(&self) -> usize {
        self.entries.len()
    }

    fn is_encrypted(&self) -> bool {
        self.trailer.get(b"Encrypt").is_some_and(|o| !o.is_null())
    }

    /// The document catalog (/Root), when it resolves to a dictionary.
    pub fn catalog(&self) -> Option<Dict> {
        match self.get(self.trailer.get(b"Root")?) {
            Object::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// Resolve an indirect reference. A free or absent object is null (§7.3.10).
    pub fn resolve(&self, r: Ref) -> Result<Object, Error> {
        self.resolve_depth(r, 0)
    }

    fn resolve_depth(&self, r: Ref, depth: usize) -> Result<Object, Error> {
        if depth > MAX_DEPTH {
            return Err(Error::Depth);
        }
        if let Some(o) = self.cache.borrow().get(&(r.num, r.generation)) {
            return Ok(o.clone());
        }
        if !self.busy.borrow_mut().insert(r.num) {
            return Err(Error::Loop);
        }
        let out = self.load(r, depth);
        self.busy.borrow_mut().remove(&r.num);
        let obj = out?;
        self.cache.borrow_mut().insert((r.num, r.generation), obj.clone());
        Ok(obj)
    }

    fn load(&self, r: Ref, depth: usize) -> Result<Object, Error> {
        match self.entries.get(&r.num).copied() {
            None | Some(XrefEntry::Free) => Ok(Object::Null),
            Some(XrefEntry::InFile { offset, .. }) => {
                let mut len_of = |lr: Ref| self.resolve_depth(lr, depth + 1).ok().and_then(|o| o.as_int());
                let (got, obj) = match &self.body {
                    Body::Hand(b) if offset >= b.len() => return Err(Error::Syntax("object offset past the end", offset)),
                    Body::Hand(b) => parse_indirect(b, offset, &mut len_of)?,
                    Body::At(s) => s.object(offset, &mut len_of)?,
                };
                if got.num != r.num {
                    return Err(Error::Syntax("xref offset names another object", offset));
                }
                Ok(self.decrypt(got, obj))
            }
            Some(XrefEntry::InStream { stm, idx }) => {
                self.load_objstm(stm, depth + 1)?;
                let cache = self.objstms.borrow();
                let o = cache.get(&stm).ok_or(Error::Missing)?;
                // The pair at `idx` should name this object; when it does not, look for it by number.
                let off = match o.pairs.get(idx as usize) {
                    Some(&(n, off)) if n == r.num => off,
                    _ => match o.pairs.iter().find(|(n, _)| *n == r.num) {
                        Some(&(_, off)) => off,
                        None => return Ok(Object::Null),
                    },
                };
                let at = o.first.saturating_add(off);
                if at >= o.data.len() {
                    return Err(Error::Syntax("object stream offset past its data", at));
                }
                let mut lx = Lexer::at(&o.data, at);
                match lx.next() {
                    Some(t) => parse_from(t, &mut lx, 0),
                    None => Ok(Object::Null),
                }
            }
        }
    }

    /// Decode object stream `num` (§7.5.7) into the cache once.
    fn load_objstm(&self, num: u32, depth: usize) -> Result<(), Error> {
        if self.objstms.borrow().contains_key(&num) {
            return Ok(());
        }
        let obj = self.resolve_depth(Ref { num, generation: 0 }, depth + 1)?;
        let Object::Stream(s) = obj else { return Err(Error::Syntax("object stream is not a stream", 0)) };
        let n = s.dict.get(b"N").map(|o| self.get(o)).and_then(|o| o.as_int()).unwrap_or(0);
        let first = s.dict.get(b"First").map(|o| self.get(o)).and_then(|o| o.as_int()).unwrap_or(0);
        if n < 0 || first < 0 || n as usize > crate::MAX_OBJECTS {
            return Err(Error::Syntax("object stream /N or /First", 0));
        }
        let data = self.decode(&s)?.data;
        let mut lx = Lexer::new(&data);
        let mut pairs = Vec::new();
        for _ in 0..n {
            match (lx.next(), lx.next()) {
                (Some(Token::Int(a)), Some(Token::Int(b))) if a >= 0 && b >= 0 && a <= u32::MAX as i64 => {
                    pairs.push((a as u32, b as usize))
                }
                _ => break,
            }
        }
        self.objstms.borrow_mut().insert(num, ObjStm { data, first: first as usize, pairs });
        Ok(())
    }

    /// Follow references (up to [`MAX_DEPTH`]) to a direct object; anything unresolvable is null.
    pub fn get(&self, o: &Object) -> Object {
        let mut cur = o.clone();
        for _ in 0..MAX_DEPTH {
            match cur {
                Object::Ref(r) => cur = self.resolve(r).unwrap_or(Object::Null),
                other => return other,
            }
        }
        Object::Null
    }

    /// Undo a stream's filters, resolving indirect filter parameters through this document.
    pub fn decode(&self, s: &Stream) -> Result<Decoded, Error> {
        let d = filters::decode_within(s, &|o| self.get(o), self.left.get())?;
        self.left.set(self.left.get().saturating_sub(d.data.len()));
        Ok(d)
    }

    /// THUMB-PDF (LEDGER SR1642): [`Document::decode`] to at most `most` bytes, apart from what the document may still
    /// decode: an image's, whose size its dictionary states.
    pub(crate) fn decode_image(&self, s: &Stream, most: usize) -> Result<Decoded, Error> {
        filters::decode_within(s, &|o| self.get(o), most)
    }

    /// The page tree walked in order (§7.7.3): /Kids, inherited /Resources /MediaBox /CropBox /Rotate; a node
    /// reached twice is a loop.
    pub fn pages(&self) -> Result<Vec<Page>, Error> {
        self.leaves(None)
    }

    /// THUMB-PDF (LEDGER SR1642): the first page alone: [`Document::pages`]' walk, stopped there, its content read whole
    /// or refused: a stream that does not decode is its error (`pages` leaves such a stream out), and content over
    /// `max_content` bytes is [`Error::TooLarge`]. [`Error::Missing`] when there is no page.
    pub fn first_page(&self, max_content: usize) -> Result<Page, Error> {
        self.leaves(Some(max_content))?.pop().ok_or(Error::Missing)
    }

    /// The walk both are: every page, or (`first`) the first with its content whole within the bound.
    fn leaves(&self, first: Option<usize>) -> Result<Vec<Page>, Error> {
        let cat = self.catalog().ok_or(Error::Missing)?;
        let root = cat.get(b"Pages").ok_or(Error::Missing)?;
        let mut visited = BTreeSet::new();
        if let Some(r) = root.as_ref() {
            visited.insert(r);
        }
        let node = match self.get(root) {
            Object::Dict(d) => d,
            _ => return Err(Error::Missing),
        };
        let mut out = Vec::new();
        self.walk(&node, root.as_ref(), Inherit::default(), 0, &mut visited, &mut out, first)?;
        Ok(out)
    }

    fn walk(
        &self,
        node: &Dict,
        me: Option<Ref>,
        mut inh: Inherit,
        depth: usize,
        visited: &mut BTreeSet<Ref>,
        out: &mut Vec<Page>,
        first: Option<usize>,
    ) -> Result<(), Error> {
        if depth > MAX_DEPTH {
            return Err(Error::Depth);
        }
        if let Object::Dict(d) = self.get(node.get(b"Resources").unwrap_or(&Object::Null)) {
            inh.resources = Some(d);
        }
        if let Some(b) = self.rect(node.get(b"MediaBox")) {
            inh.media = Some(b);
        }
        if let Some(b) = self.rect(node.get(b"CropBox")) {
            inh.crop = Some(b);
        }
        if let Some(r) = node.get(b"Rotate").map(|o| self.get(o)).and_then(|o| o.as_int()) {
            inh.rotate = Some(r);
        }
        let is_tree = match node.name(b"Type") {
            Some(b"Pages") => true,
            Some(b"Page") => false,
            _ => node.contains(b"Kids"),
        };
        if is_tree {
            let kids = self.get(node.get(b"Kids").unwrap_or(&Object::Null));
            for kid in kids.as_array().unwrap_or(&[]) {
                if let Some(r) = kid.as_ref() {
                    if !visited.insert(r) {
                        return Err(Error::Loop);
                    }
                }
                if let Object::Dict(d) = self.get(kid) {
                    self.walk(&d, kid.as_ref(), inh.clone(), depth + 1, visited, out, first)?;
                    if first.is_some() && !out.is_empty() {
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }
        if out.len() >= MAX_PAGES {
            return Err(Error::TooLarge);
        }
        let media = inh.media.unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let rot = inh.rotate.unwrap_or(0).rem_euclid(360);
        let rotate = (((rot + 45) / 90) % 4 * 90) as i32;
        out.push(Page {
            media_box: media,
            crop_box: inh.crop.unwrap_or(media),
            rotate,
            resources: inh.resources.unwrap_or_default(),
            contents: self.contents(node.get(b"Contents"), first)?,
            annots: node.get(b"Annots").cloned().unwrap_or(Object::Null),
            obj: me,
        });
        Ok(())
    }

    /// Every /Contents stream decoded and joined with a newline; a stream that does not decode is skipped (a viewer
    /// draws what it can), unless they are wanted `whole`, within that many bytes.
    fn contents(&self, c: Option<&Object>, whole: Option<usize>) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut add = |o: Object| {
            if let Object::Stream(s) = o {
                match (self.decode(&s), whole) {
                    (Ok(d), most) => {
                        if !out.is_empty() {
                            out.push(b'\n');
                        }
                        if most.is_some_and(|m| d.data.len() > m.saturating_sub(out.len())) {
                            return Err(Error::TooLarge);
                        }
                        out.extend_from_slice(&d.data);
                    }
                    (Err(e), Some(_)) => return Err(e),
                    (Err(_), None) => {}
                }
            }
            Ok(())
        };
        match self.get(c.unwrap_or(&Object::Null)) {
            Object::Array(a) => a.iter().try_for_each(|o| add(self.get(o)))?,
            o => add(o)?,
        }
        Ok(out)
    }

    pub(crate) fn rect(&self, o: Option<&Object>) -> Option<[f64; 4]> {
        let a = self.get(o?);
        let a = a.as_array()?;
        if a.len() != 4 {
            return None;
        }
        let mut v = [0.0; 4];
        for (slot, x) in v.iter_mut().zip(a) {
            *slot = self.get(x).as_f64()?;
        }
        Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
    }

    /// The /Info dictionary's text strings.
    pub fn info(&self) -> Info {
        let Object::Dict(d) = self.get(self.trailer.get(b"Info").unwrap_or(&Object::Null)) else {
            return Info::default();
        };
        let s = |k: &[u8]| d.get(k).map(|o| self.get(o)).and_then(|o| o.as_str().map(text_string));
        Info {
            title: s(b"Title"),
            author: s(b"Author"),
            subject: s(b"Subject"),
            keywords: s(b"Keywords"),
            creator: s(b"Creator"),
            producer: s(b"Producer"),
        }
    }

    /// The reconstruction scan (§7.5 fallback): every object stream's members listed in `entries` (an entry the scan
    /// already has wins), and the catalog and an xref-stream dictionary that names /Root, when found.
    fn scan_members(&mut self) -> (Option<u32>, Option<Dict>) {
        let nums: Vec<u32> = self.entries.keys().copied().collect();
        let mut extra = Vec::new();
        let mut catalog = None;
        let mut xref_dict = None;
        for num in nums {
            let Ok(obj) = self.resolve(Ref { num, generation: 0 }) else { continue };
            let Some(d) = obj.as_dict() else { continue };
            match d.name(b"Type") {
                Some(b"ObjStm") => {
                    if self.load_objstm(num, 0).is_ok() {
                        if let Some(o) = self.objstms.borrow().get(&num) {
                            for (idx, (n, _)) in o.pairs.iter().enumerate() {
                                extra.push((*n, XrefEntry::InStream { stm: num, idx: idx as u32 }));
                            }
                        }
                    }
                }
                Some(b"Catalog") => catalog = Some(num),
                Some(b"XRef") if d.contains(b"Root") => xref_dict = Some(d.clone()),
                _ => {}
            }
        }
        for (n, e) in extra {
            self.entries.entry(n).or_insert(e);
        }
        (catalog, xref_dict)
    }

    /// Open the trailer's /Encrypt with `password` (`crate::crypt::Handler::open`), then drop every object and object
    /// stream decoded before the key was known.
    fn open_crypt(&mut self, password: &[u8]) -> Result<(), Error> {
        let enc_obj = self.trailer.get(b"Encrypt").cloned().unwrap_or(Object::Null);
        let encrypt_num = enc_obj.as_ref().map(|r| r.num);
        let Object::Dict(enc) = self.get(&enc_obj) else { return Err(Error::Encrypted) };
        let id0 = match self.get(self.trailer.get(b"ID").unwrap_or(&Object::Null)) {
            Object::Array(a) => a.first().map(|o| self.get(o)).and_then(|o| o.as_str().map(<[u8]>::to_vec)),
            _ => None,
        }
        .unwrap_or_default();
        let handler = crate::crypt::Handler::open(&enc, &id0, encrypt_num, password, &|o| self.get(o))?;
        self.crypt = Some(handler);
        self.cache.borrow_mut().clear();
        self.objstms.borrow_mut().clear();
        Ok(())
    }

    /// The one decryption hook: a top-level object as parsed, through the security handler when the file has one.
    fn decrypt(&self, r: Ref, obj: Object) -> Object {
        match &self.crypt {
            Some(h) => h.decrypt_object(r, obj),
            None => obj,
        }
    }

    /// `none`, or the security handler's kind (`crate::crypt::Handler::kind`: rc4-40, rc4-128, aesv2, aesv3, ...).
    pub fn encryption(&self) -> &'static str {
        self.crypt.as_ref().map_or("none", |h| h.kind())
    }

    /// The opened security handler, when the file is encrypted.
    pub fn security(&self) -> Option<&crate::crypt::Handler> {
        self.crypt.as_ref()
    }
}

#[derive(Clone, Default)]
struct Inherit {
    resources: Option<Dict>,
    media: Option<[f64; 4]>,
    crop: Option<[f64; 4]>,
    rotate: Option<i64>,
}

// =================================================================================================
// PDF4-OUTLINE (LEDGER SR374): the document outline (ISO 32000-1 §12.3.3), the bookmarks panel's model.
// =================================================================================================

/// The most outline items one document may list.
pub const MAX_OUTLINE: usize = 1 << 16;

/// One outline item, in pre-order (a parent before its children, siblings in /Next order).
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineItem {
    /// /Title through the one text-string decoder (`text_string`); empty when absent.
    pub title: String,
    /// 0 for the outline's top items, one more per /First step.
    pub level: usize,
    /// /Dest through the one destination resolver, else /A through the one action reader (`annots::link`).
    pub action: Option<crate::annots::LinkAction>,
    /// /Count positive: the item is open (its children shown); negative or absent: closed.
    pub open: bool,
    /// The item's direct children.
    pub kids: usize,
    /// PDF4-OUTLINE-STYLE (SR387): /C, the title's DeviceRGB colour (each component clamped to 0..1); None when absent
    /// or not three numbers.
    pub color: Option<[f64; 3]>,
    /// /F bit 1 (ISO 32000-1 Table 153): the title is italic.
    pub italic: bool,
    /// /F bit 2: the title is bold.
    pub bold: bool,
}

impl Document {
    /// The outline (empty when the catalog names none), destinations resolved against this document's pages.
    pub fn outlines(&self) -> Result<Vec<OutlineItem>, Error> {
        let refs: Vec<Option<Ref>> = self.pages()?.iter().map(|p| p.obj).collect();
        self.outlines_with(&refs)
    }

    /// The outline with destinations resolved against `page_refs` (each page's object reference, in page order).
    /// A /First or /Next chain that reaches an item twice is refused as [`Error::Loop`], nesting past [`MAX_DEPTH`]
    /// as [`Error::Depth`], more than [`MAX_OUTLINE`] items as [`Error::TooLarge`].
    pub fn outlines_with(&self, page_refs: &[Option<Ref>]) -> Result<Vec<OutlineItem>, Error> {
        let mut out = Vec::new();
        let Some(cat) = self.catalog() else { return Ok(out) };
        let Object::Dict(root) = self.get(cat.get(b"Outlines").unwrap_or(&Object::Null)) else { return Ok(out) };
        let Some(first) = root.get(b"First") else { return Ok(out) };
        let mut seen = BTreeSet::new();
        outline_walk(self, first, 0, page_refs, &mut seen, &mut out)?;
        Ok(out)
    }
}

/// Append the sibling chain starting at `first` (and each one's children) at `level`; returns the chain's length.
fn outline_walk(
    doc: &Document,
    first: &Object,
    level: usize,
    page_refs: &[Option<Ref>],
    seen: &mut BTreeSet<Ref>,
    out: &mut Vec<OutlineItem>,
) -> Result<usize, Error> {
    if level > MAX_DEPTH {
        return Err(Error::Depth);
    }
    let mut cur = Some(first.clone());
    let mut n = 0;
    while let Some(o) = cur.take() {
        if let Some(r) = o.as_ref() {
            if !seen.insert(r) {
                return Err(Error::Loop);
            }
        }
        let Object::Dict(d) = doc.get(&o) else { break };
        if out.len() >= MAX_OUTLINE {
            return Err(Error::TooLarge);
        }
        let title = d.get(b"Title").map(|t| doc.get(t)).and_then(|t| t.as_str().map(text_string)).unwrap_or_default();
        let open = d.get(b"Count").map(|c| doc.get(c)).and_then(|c| c.as_int()).is_some_and(|c| c > 0);
        let action = crate::annots::link(doc, &d, page_refs);
        let color = outline_color(doc, d.get(b"C"));
        let f = d.get(b"F").map(|f| doc.get(f)).and_then(|f| f.as_int()).unwrap_or(0);
        let at = out.len();
        out.push(OutlineItem { title, level, action, open, kids: 0, color, italic: f & 1 != 0, bold: f & 2 != 0 });
        if let Some(kid) = d.get(b"First") {
            out[at].kids = outline_walk(doc, kid, level + 1, page_refs, seen, out)?;
        }
        n += 1;
        cur = d.get(b"Next").cloned();
    }
    Ok(n)
}

/// PDF4-OUTLINE-STYLE (SR387): an item's /C as three components clamped to 0..1 (None unless three numbers).
fn outline_color(doc: &Document, c: Option<&Object>) -> Option<[f64; 3]> {
    let c = doc.get(c?);
    let a = c.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let mut v = [0.0; 3];
    for (o, x) in a.iter().zip(v.iter_mut()) {
        *x = doc.get(o).as_f64()?.clamp(0.0, 1.0);
    }
    Some(v)
}
