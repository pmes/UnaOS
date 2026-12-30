// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The document: objects resolved through the cross-reference, the page tree (ISO 32000-1 §7.7.3) and the
//! document information dictionary (§14.3.3).

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};

use crate::budget::{Budget, Meter, cost};
use crate::filters::{self, Decoded};
use crate::lexer::{Lexer, Token, find, is_white};
use crate::object::{Dict, Object, Ref, Stream, Weight, parse_from, parse_indirect_file, text_string};
use crate::source::{File, Source};
pub use crate::xref::XrefKind;
use crate::tree::{Index, Level};
use crate::xref::{self, XrefEntry};
use crate::{Error, MAX_DEPTH};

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
    /// Every /Contents stream decoded and joined with a newline. Empty when the document's budget (SR10655) had no
    /// room for one more page's, and of a page asked for alone ([`Document::page`]): [`Document::contents_of`] reads them then, as the renderer does.
    pub contents: Vec<u8>,
    /// /Contents as written, when `contents` was left empty for want of room.
    later: Option<Object>,
    /// The page dictionary's own /Annots as written (a reference or an array; not inherited), null when absent
    /// (PDFFORMS SR326: `crate::annots` reads it).
    pub annots: Object,
    /// Why it could not be read, when it could not: it has its place in the list and nothing on it.
    pub(crate) lost: Option<Error>,
    /// The page object's reference (`None` for a page written directly inside /Kids): what a destination names.
    pub obj: Option<Ref>,
}

impl Page {
    /// One that could not be read.
    pub(crate) fn lost(size: [f32; 2], why: Error) -> Page {
        let b = [0.0, 0.0, size[0] as f64, size[1] as f64];
        Page { media_box: b, crop_box: b, rotate: 0, resources: Dict::new(), contents: Vec::new(), later: None, annots: Object::Null, lost: Some(why), obj: None }
    }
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

/// A parsed PDF. Single owner; the caches make `resolve` take `&self`.
pub struct Document {
    file: Rc<File>,
    entries: BTreeMap<u32, XrefEntry>,
    /// There was no room for all of them: an object that is not there is refused, not null.
    short: Cell<bool>,
    /// Its tables are wrong, and it is what was found without them.
    damaged: bool,
    trailer: Dict,
    kind: XrefKind,
    version: String,
    cache: RefCell<BTreeMap<(u32, u16), (Object, Weight)>>,
    objstms: RefCell<BTreeMap<u32, ObjStm>>,
    busy: RefCell<BTreeSet<u32>>,
    crypt: Option<crate::crypt::Handler>,
    /// DOCSIZE (SR10655): what a call may cost, its count, how many calls deep we are, and the bytes both caches hold.
    limit: Budget,
    meter: Meter,
    turns: Cell<u32>,
    cached: Cell<usize>,
    /// Of these, the object streams'.
    streams: Cell<usize>,
    /// The bytes of the lists this call is making for its caller.
    given: Cell<usize>,
    /// The page index once it was read, and the /Pages node opened last (`crate::tree`).
    pub(crate) index: RefCell<Option<Result<Rc<Index>, Error>>>,
    pub(crate) opened: RefCell<Option<Rc<Level>>>,
}

/// One call from outside: the whole of the work again, counted until the outermost one ends.
pub(crate) struct Turn<'a>(&'a Document);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.turns.set(self.0.turns.get() - 1);
    }
}

impl Document {
    /// Parse a PDF with the empty user password: an unencrypted file, or an encrypted one that opens without a
    /// password (the common case). [`Document::parse_within`] for any other. `limit`: what this and every later call on it may cost.
    pub fn parse(bytes: &[u8], limit: &Budget) -> Result<Document, Error> {
        Document::parse_within(bytes, b"", limit)
    }

    /// Parse a PDF: header, cross-reference (reconstructed when broken), trailer. An /Encrypt dictionary is opened
    /// with `password`, the user or the owner password (`crate::crypt`, PDFCRYPT SR315): [`Error::Password`] when it is
    /// neither, [`Error::Encrypted`] for a standard dictionary the handler cannot read.
    /// `limit`: what this and every later call on the document may cost.
    pub fn parse_within(bytes: &[u8], password: &[u8], limit: &Budget) -> Result<Document, Error> {
        let mut buf = Vec::new();
        buf.try_reserve_exact(bytes.len()).map_err(|_| Error::TooLarge)?;
        buf.extend_from_slice(bytes);
        Document::parse_source(Box::new(buf), password, limit)
    }

    /// PDFRANGES (SR10655): [`Document::parse_within`] of a file that need not be in memory. What is asked of the document is
    /// read from `source` then, some of it kept ([`crate::source`]); its length is no part of what the document takes.
    pub fn parse_source(source: Box<dyn Source>, password: &[u8], limit: &Budget) -> Result<Document, Error> {
        let file = File::new(source)?;
        let mut meter = Meter::owned(limit.read);
        let r = Document::open(&file, password, limit, &mut meter);
        if file.failed() {
            return Err(Error::Read);
        }
        // What the parse could not pay for is not "missing": the whole answer is unknown.
        match r {
            Err(_) if meter.spent() => Err(Error::TooLarge),
            // One that was put together again is shown as far as it was found.
            Ok(d) if d.meter.spent() && d.kind != XrefKind::Rebuilt => Err(Error::TooLarge),
            Ok(d) => {
                d.turns.set(0);
                Ok(d)
            }
            e => e,
        }
    }

    /// `meter` goes into the document, and comes back when there is none.
    fn open(file: &Rc<File>, password: &[u8], limit: &Budget, meter: &mut Meter) -> Result<Document, Error> {
        // The blocks of the file that are kept; they stay as long as the document.
        if !meter.hold(file.kept()) {
            return Err(Error::TooLarge);
        }
        let mut bytes = [0u8; 1024 + 16];
        let n = file.read(0, &mut bytes, meter)?;
        let bytes = &bytes[..n];
        let head = &bytes[..bytes.len().min(1024)];
        let version = match find(head, b"%PDF-", 0) {
            Some(p) => {
                let mut e = p + 5;
                while e < bytes.len() && !is_white(bytes[e]) && e - p < 16 {
                    e += 1;
                }
                String::from_utf8_lossy(&bytes[p + 5..e]).into_owned()
            }
            None => String::new(),
        };
        // Half of the work at most, and then three quarters of what is left, so that a file whose tables cost too much is still
        // opened by what was found of it.
        let (all, half) = (meter.left(), meter.left() / 2);
        let loaded = meter.within(half, || xref::load_in(file, meter, limit.stream));
        // Its tables were read to where they are wrong, or lead nowhere; not to where the work or the room ended.
        let damaged = all - meter.left() < half && meter.stopped().is_none() && !loaded.as_ref().is_ok_and(|l| l.short);
        if let Ok(loaded) = loaded {
            let mut doc = Document::new(file, loaded.entries, loaded.trailer, loaded.kind, version.clone(), limit, meter)?;
            doc.short.set(loaded.short);
            if doc.is_encrypted() {
                doc.open_crypt(password).map_err(|e| if doc.meter.spent() { Error::TooLarge } else { e })?;
            }
            if doc.catalog().is_some() {
                return Ok(doc);
            }
            *meter = doc.meter;
            meter.release_to(file.kept());
        }
        if meter.spent() {
            return Err(Error::TooLarge);
        }
        match Document::rebuild(file, version, password, limit, meter) {
            Ok(mut d) => {
                d.damaged = damaged;
                Ok(d)
            }
            // Too long to be put together again is not what is wrong with it.
            Err(Error::TooLarge) if damaged => Err(Error::Missing),
            e => e,
        }
    }

    fn new(
        file: &Rc<File>,
        entries: BTreeMap<u32, XrefEntry>,
        trailer: Dict,
        kind: XrefKind,
        version: String,
        limit: &Budget,
        meter: &mut Meter,
    ) -> Result<Self, Error> {
        let meter = core::mem::replace(meter, Meter::owned(limit.read));
        if !meter.hold(entries.len().saturating_mul(crate::budget::ENTRY_BYTES)) {
            return Err(Error::TooLarge);
        }
        Ok(Document {
            file: file.clone(),
            entries,
            short: Cell::new(false),
            damaged: false,
            trailer,
            kind,
            version,
            cache: RefCell::new(BTreeMap::new()),
            objstms: RefCell::new(BTreeMap::new()),
            busy: RefCell::new(BTreeSet::new()),
            crypt: None,
            limit: *limit,
            meter,
            turns: Cell::new(1),
            cached: Cell::new(0),
            streams: Cell::new(0),
            given: Cell::new(0),
            index: RefCell::new(None),
            opened: RefCell::new(None),
        })
    }

    /// Enter a call: the outermost one has the whole of the read budget's work.
    pub(crate) fn turn(&self) -> Turn<'_> {
        self.turn_of(u64::MAX)
    }

    /// [`Document::turn`] with `work` of it at most, when it is the outermost.
    pub(crate) fn turn_of(&self, work: u64) -> Turn<'_> {
        if self.turns.get() == 0 {
            self.meter.renew_with(work);
            self.given.set(0);
        }
        self.turns.set(self.turns.get() + 1);
        Turn(self)
    }

    /// What reading is counted with ([`Budget::read`]).
    pub(crate) fn meter(&self) -> &Meter {
        &self.meter
    }

    /// `n` units of work before doing them; `false`: do not.
    pub(crate) fn pay(&self, n: u64) -> bool {
        self.meter.spend(n)
    }

    /// `n` more bytes go into what this call hands out: they fit beside the rest of it, and are paid for.
    pub(crate) fn give(&self, n: usize) -> bool {
        let sum = self.given.get().saturating_add(n);
        let ok = self.meter.room(sum) && self.meter.spend(n as u64 / 8);
        if ok {
            self.given.set(sum);
        }
        ok
    }

    /// The budget this document was opened with.
    pub fn budget(&self) -> &Budget {
        &self.limit
    }

    /// The work units, the most bytes held and the deepest stack of the last call.
    pub fn used(&self) -> (u64, usize, usize) {
        self.meter.used()
    }

    /// The file it is read from: its length, and how much of it was read.
    pub fn file(&self) -> &File {
        &self.file
    }

    /// The bytes the caches hold.
    pub(crate) fn cached(&self) -> usize {
        self.cached.get()
    }

    /// Drop every cached object and object stream.
    fn forget(&self) {
        self.cache.borrow_mut().clear();
        if let Ok(mut s) = self.objstms.try_borrow_mut() {
            s.clear();
        }
        self.streams.set(0);
        self.meter.free(self.cached.replace(0));
    }

    /// Drop the cached objects; an object stream is more work to read again than all that is in it.
    fn forget_objects(&self) {
        self.cache.borrow_mut().clear();
        self.meter.free(self.cached.get() - self.streams.get());
        self.cached.set(self.streams.get());
    }

    /// Count `n` more cached bytes, dropping what is cached when they do not fit beside it. The caches have half of the room
    /// at most, so that what is read is not refused for want of what was read before.
    fn cache_room(&self, n: usize) -> bool {
        let full = || !self.meter.has(n) || self.cached.get().saturating_add(n) > self.limit.read.mem / 2;
        if full() {
            self.forget_objects();
            if full() {
                self.forget();
            }
        }
        let ok = self.meter.has(n) && self.meter.hold(n);
        if ok {
            self.cached.set(self.cached.get() + n);
        }
        ok
    }

    /// The reconstruction path: scan for objects, add every object stream's members, find /Root.
    fn rebuild(file: &Rc<File>, version: String, password: &[u8], limit: &Budget, meter: &mut Meter) -> Result<Document, Error> {
        // One pass over a file that is not in memory is paid for beside the work of a call.
        let once = if file.in_memory() { 0 } else { (file.len() as u64).saturating_mul(cost::PASSED).min(crate::tree::FIRST_LOOK) };
        let keep = meter.left() / 4;
        meter.set_aside(once);
        let found = meter.lend(once, || {
            meter.within(meter.left() - keep, || match file.whole() {
                Some(b) => xref::reconstruct_in(b, meter),
                None => xref::reconstruct_file(file, meter),
            })
        });
        meter.set_aside(0);
        let (entries, trailer, short) = found;
        let mut doc = Document::new(file, entries, trailer, XrefKind::Rebuilt, version, limit, meter)?;
        doc.short.set(short);
        match doc.find_root(password) {
            Ok(()) => Ok(doc),
            Err(_) if doc.meter.spent() || doc.short.get() => Err(Error::TooLarge),
            Err(e) => Err(e),
        }
    }

    fn find_root(&mut self, password: &[u8]) -> Result<(), Error> {
        let doc = self;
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
        doc.forget();
        if doc.is_encrypted() {
            // The object streams decode only once the key is known: scan again.
            doc.open_crypt(password)?;
            catalog = doc.scan_members().0.or(catalog);
            doc.forget();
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
        Ok(())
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

    /// The file is damaged: its objects were looked for without its tables, from its first byte as far as one pass goes. A page
    /// that is lost may not be in it.
    pub fn damaged(&self) -> bool {
        self.damaged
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
        let _turn = self.turn();
        self.resolve_depth(r, 0)
    }

    fn resolve_depth(&self, r: Ref, depth: usize) -> Result<Object, Error> {
        if depth > MAX_DEPTH {
            return Err(Error::Depth);
        }
        if !self.meter.spend(cost::RESOLVE) {
            return Err(Error::TooLarge);
        }
        if !self.meter.level() {
            return Err(Error::Depth);
        }
        if let Some((o, w)) = self.cache.borrow().get(&(r.num, r.generation)) {
            return self.copy(o, w);
        }
        if !self.busy.borrow_mut().insert(r.num) {
            return Err(Error::Loop);
        }
        let failures = self.file.failures();
        let out = self.load(r, depth);
        self.busy.borrow_mut().remove(&r.num);
        let obj = out?;
        // Read while the work ran out: it may be cut short.
        if self.meter.spent() {
            return Err(Error::TooLarge);
        }
        let w = obj.weight();
        // A large one is read again the next time, and one that something was not read for (its length).
        if failures == self.file.failures() && self.limit.read.mem / 8 >= w.held() && self.cache_room(w.held()) {
            let kept = self.copy(&obj, &w)?;
            if let Some((_, old)) = self.cache.borrow_mut().insert((r.num, r.generation), (kept, w)) {
                self.meter.free(old.held());
                self.cached.set(self.cached.get().saturating_sub(old.held()));
            }
        }
        Ok(obj)
    }

    /// A copy, when it fits and is paid for.
    fn copy(&self, o: &Object, w: &Weight) -> Result<Object, Error> {
        if self.meter.room(w.held()) && self.meter.spend(w.work()) { Ok(o.clone()) } else { Err(Error::TooLarge) }
    }

    fn load(&self, r: Ref, depth: usize) -> Result<Object, Error> {
        match self.entries.get(&r.num).copied() {
            None if self.short.get() => {
                self.meter.note(crate::budget::Stop::Memory);
                Err(Error::TooLarge)
            }
            None | Some(XrefEntry::Free) => Ok(Object::Null),
            Some(XrefEntry::InFile { offset, .. }) => {
                if offset >= self.file.len() {
                    return Err(Error::Syntax("object offset past the end", offset));
                }
                let mut len_of = |lr: Ref| self.resolve_depth(lr, depth + 1).ok().and_then(|o| o.as_int());
                let (got, obj, _) = parse_indirect_file(&self.file, offset, &mut len_of, &self.meter)?;
                if got.num != r.num {
                    return Err(Error::Syntax("xref offset names another object", offset));
                }
                self.decrypt(got, obj)
            }
            Some(XrefEntry::InStream { stm, idx }) => {
                self.load_objstm(stm, depth + 1)?;
                let cache = self.objstms.borrow();
                let o = cache.get(&stm).ok_or(Error::Missing)?;
                // The pair at `idx` should name this object; when it does not, look for it by number.
                let off = match o.pairs.get(idx as usize) {
                    Some(&(n, off)) if n == r.num => off,
                    _ if !self.meter.spend_n(o.pairs.len(), 1) => return Err(Error::TooLarge),
                    _ => match o.pairs.iter().find(|(n, _)| *n == r.num) {
                        Some(&(_, off)) => off,
                        None => return Ok(Object::Null),
                    },
                };
                let at = o.first.saturating_add(off);
                if at >= o.data.len() {
                    return Err(Error::Syntax("object stream offset past its data", at));
                }
                let mut lx = Lexer::metered(&o.data, at, &self.meter);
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
        let failures = self.file.failures();
        let obj = self.resolve_depth(Ref { num, generation: 0 }, depth + 1)?;
        let Object::Stream(s) = obj else { return Err(Error::Syntax("object stream is not a stream", 0)) };
        let n = s.dict.get(b"N").map(|o| self.get(o)).and_then(|o| o.as_int()).unwrap_or(0);
        let first = s.dict.get(b"First").map(|o| self.get(o)).and_then(|o| o.as_int()).unwrap_or(0);
        if n < 0 || first < 0 || n as usize > crate::MAX_OBJECTS {
            return Err(Error::Syntax("object stream /N or /First", 0));
        }
        let data = self.decode(&s)?.data;
        let mut lx = Lexer::metered(&data, 0, &self.meter);
        let mut pairs = Vec::new();
        for _ in 0..n {
            if !self.meter.grow_beside(&mut pairs, 1, data.len()) {
                return Err(Error::TooLarge);
            }
            match (lx.next(), lx.next()) {
                (Some(Token::Int(a)), Some(Token::Int(b))) if a >= 0 && b >= 0 && a <= u32::MAX as i64 => {
                    pairs.push((a as u32, b as usize))
                }
                _ => break,
            }
        }
        if failures != self.file.failures() {
            return Err(Error::Read);
        }
        let held = data.len() + pairs.len() * 16;
        if self.meter.spent() || !self.cache_room(held) {
            return Err(Error::TooLarge);
        }
        self.streams.set(self.streams.get() + held);
        self.objstms.borrow_mut().insert(num, ObjStm { data, first: first as usize, pairs });
        Ok(())
    }

    /// Follow references (up to [`MAX_DEPTH`]) to a direct object; anything unresolvable is null.
    pub fn get(&self, o: &Object) -> Object {
        self.fetch(o).unwrap_or(Object::Null)
    }

    /// [`Document::get`], and why there is nothing.
    pub(crate) fn fetch(&self, o: &Object) -> Result<Object, Error> {
        let _turn = self.turn();
        let mut r = match o {
            Object::Ref(r) => *r,
            Object::Null | Object::Bool(_) | Object::Int(_) | Object::Real(_) => return Ok(o.clone()),
            o => return self.copy(o, &o.weight()),
        };
        for _ in 1..MAX_DEPTH {
            match self.resolve_depth(r, 0)? {
                Object::Ref(n) => r = n,
                o => return Ok(o),
            }
        }
        Err(Error::Depth)
    }

    /// Undo a stream's filters, resolving indirect filter parameters through this document.
    pub fn decode(&self, s: &Stream) -> Result<Decoded, Error> {
        let _turn = self.turn();
        filters::decode_in(s, &|o| self.get(o), self.limit.stream, &self.meter)
    }

    /// The page `node` is, with what it inherits. `contents`: how many bytes of decoded contents may still be read now, all
    /// the pages of a list together; `None`: they are left where they are.
    pub(crate) fn page_of(&self, node: Dict, me: Option<Ref>, mut inh: Inherit, contents: Option<&mut usize>) -> Result<Page, Error> {
        inh.take(self, &node, true);
        let own = node.get(b"Annots").map(Object::weight).unwrap_or_default();
        let shared = inh.resources.as_ref().map(|d| d.weight()).unwrap_or_default();
        // A page whose lists were read while the work ran out would be wrong.
        if !self.give(own.held() + shared.held() + core::mem::size_of::<Page>()) || !self.pay(own.work() + shared.work()) {
            return Err(Error::TooLarge);
        }
        let (contents, later) = match contents {
            Some(room) => self.page_contents(node.get(b"Contents"), room),
            None => (Vec::new(), node.get(b"Contents").cloned()),
        };
        if self.meter.spent() || inh.short {
            return Err(Error::TooLarge);
        }
        Ok(Page {
            media_box: inh.media_box(),
            crop_box: inh.crop_box(),
            rotate: inh.rotation(),
            resources: inh.resources.map(|d| Rc::try_unwrap(d).unwrap_or_else(|d| (*d).clone())).unwrap_or_default(),
            contents,
            later,
            annots: node.get(b"Annots").cloned().unwrap_or(Object::Null),
            lost: None,
            obj: me,
        })
    }

    /// Every /Contents stream decoded and joined with a newline; a stream that does not decode is skipped (a viewer
    /// draws what it can).
    fn contents(&self, c: &Object) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut add = |o: Object| {
            let Object::Stream(s) = o else { return true };
            match self.decode(&s) {
                Ok(d) => {
                    let n = d.data.len() + 1;
                    if out.len() + n > self.limit.stream || !self.meter.grow_beside(&mut out, n, d.data.len()) {
                        self.meter.note(crate::budget::Stop::Memory);
                        return false;
                    }
                    if !out.is_empty() {
                        out.push(b'\n');
                    }
                    out.extend_from_slice(&d.data);
                }
                // The page says that a part of it is not there.
                Err(Error::TooLarge) => self.meter.note(crate::budget::Stop::Memory),
                Err(_) => {}
            }
            !self.meter.spent()
        };
        match self.get(c) {
            Object::Array(a) => {
                let _whole = a.iter().all(|o| add(self.get(o)));
            }
            o => {
                add(o);
            }
        }
        out
    }

    /// A listed page's contents, or, where the list has no more room for them, what to read them from. Half of the
    /// call's work is kept for the rest of the tree.
    fn page_contents(&self, c: Option<&Object>, room: &mut usize) -> (Vec<u8>, Option<Object>) {
        let Some(c) = c else { return (Vec::new(), None) };
        let half = self.limit.read.work / 2;
        if *room > 0 && self.meter.left() > half {
            let v = self.contents(c);
            if v.len() <= *room && self.meter.left() > half {
                *room -= v.len();
                return (v, None);
            }
        }
        *room = 0;
        (Vec::new(), Some(c.clone()))
    }

    /// A page's decoded /Contents: the page's own copy, or read now when the list of pages had no room for it.
    pub fn contents_of<'p>(&self, page: &'p Page) -> alloc::borrow::Cow<'p, [u8]> {
        match &page.later {
            None => alloc::borrow::Cow::Borrowed(&page.contents),
            Some(c) => {
                let _turn = self.turn();
                alloc::borrow::Cow::Owned(self.contents(c))
            }
        }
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
        let _turn = self.turn();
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
        // A quarter of the work is kept to open what was found.
        let keep = self.meter.left() / 4;
        let mut extra = Vec::new();
        let mut catalog = None;
        let mut xref_dict = None;
        for num in nums {
            if self.meter.left() < keep {
                self.short.set(true);
                break;
            }
            let obj = match self.resolve(Ref { num, generation: 0 }) {
                Ok(o) => o,
                Err(e) => {
                    self.short.set(self.short.get() || e == Error::TooLarge);
                    continue;
                }
            };
            let Some(d) = obj.as_dict() else { continue };
            match d.name(b"Type") {
                Some(b"ObjStm") => {
                    let read = self.load_objstm(num, 0);
                    self.short.set(self.short.get() || read == Err(Error::TooLarge));
                    if read.is_ok() {
                        if let Some(o) = self.objstms.borrow().get(&num) {
                            let n = self.entries.len() + extra.len() + o.pairs.len();
                            if !xref::entries_fit(&self.meter, n, 0) || !self.meter.grow(&mut extra, o.pairs.len()) || !self.meter.spend_n(o.pairs.len(), cost::NODE) {
                                self.short.set(true);
                                break;
                            }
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
        let before = self.entries.len();
        for (n, e) in extra {
            self.entries.entry(n).or_insert(e);
        }
        self.meter.hold((self.entries.len() - before) * crate::budget::ENTRY_BYTES);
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
        self.forget();
        Ok(())
    }

    /// The one decryption hook: a top-level object as parsed, through the security handler when the file has one.
    fn decrypt(&self, r: Ref, obj: Object) -> Result<Object, Error> {
        match &self.crypt {
            Some(h) => {
                let w = obj.weight();
                let work = crate::crypt::OBJECT_WORK + w.strings as u64 * crate::crypt::STRING_WORK + w.bytes as u64 * crate::crypt::BYTE_WORK;
                if !self.meter.room(w.held().saturating_mul(2)) || !self.meter.spend(work) {
                    return Err(Error::TooLarge);
                }
                Ok(h.decrypt_object(r, obj))
            }
            None => Ok(obj),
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

/// What a page takes from the nodes above it.
#[derive(Clone, Default)]
pub(crate) struct Inherit {
    pub(crate) resources: Option<Rc<Dict>>,
    media: Option<[f64; 4]>,
    crop: Option<[f64; 4]>,
    rotate: Option<i64>,
    /// The /Resources that count are there and could not be read: a page without them would be wrong.
    short: bool,
}

impl Inherit {
    /// What `node` says itself wins; its /Resources only when they are wanted.
    pub(crate) fn take(&mut self, doc: &Document, node: &Dict, resources: bool) {
        if resources {
            match doc.fetch(node.get(b"Resources").unwrap_or(&Object::Null)) {
                Ok(Object::Dict(d)) => (self.resources, self.short) = (Some(Rc::new(d)), false),
                Err(Error::TooLarge) => self.short = true,
                _ => {}
            }
        }
        if let Some(b) = doc.rect(node.get(b"MediaBox")) {
            self.media = Some(b);
        }
        if let Some(b) = doc.rect(node.get(b"CropBox")) {
            self.crop = Some(b);
        }
        if let Some(r) = node.get(b"Rotate").map(|o| doc.get(o)).and_then(|o| o.as_int()) {
            self.rotate = Some(r);
        }
    }

    pub(crate) fn media_box(&self) -> [f64; 4] {
        self.media.unwrap_or([0.0, 0.0, 612.0, 792.0])
    }

    pub(crate) fn crop_box(&self) -> [f64; 4] {
        self.crop.unwrap_or(self.media_box())
    }

    /// 0, 90, 180 or 270.
    pub(crate) fn rotation(&self) -> i32 {
        let rot = self.rotate.unwrap_or(0).rem_euclid(360);
        (((rot + 45) / 90) % 4 * 90) as i32
    }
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
        let _turn = self.turn();
        let refs = self.page_refs()?;
        self.outlines_with(&refs)
    }

    /// The outline with destinations resolved against `page_refs` (each page's object reference, in page order).
    /// A /First or /Next chain that reaches an item twice is refused as [`Error::Loop`], nesting past [`MAX_DEPTH`]
    /// as [`Error::Depth`], more than [`MAX_OUTLINE`] items as [`Error::TooLarge`].
    pub fn outlines_with(&self, page_refs: &[Option<Ref>]) -> Result<Vec<OutlineItem>, Error> {
        let _turn = self.turn();
        let mut out = Vec::new();
        let Some(cat) = self.catalog() else { return Ok(out) };
        let Object::Dict(root) = self.get(cat.get(b"Outlines").unwrap_or(&Object::Null)) else { return Ok(out) };
        let Some(first) = root.get(b"First") else { return Ok(out) };
        let mut seen = BTreeSet::new();
        outline_walk(self, first, 0, page_refs, &mut seen, &mut out)?;
        if self.meter.spent() { Err(Error::TooLarge) } else { Ok(out) }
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
    if level > MAX_DEPTH || !doc.meter().level() {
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
        let uri = match &action {
            Some(crate::annots::LinkAction::Uri(u)) => u.len(),
            _ => 64,
        };
        if !doc.give(title.len() + uri + 2 * core::mem::size_of::<OutlineItem>()) || !doc.pay(cost::FORM) {
            return Err(Error::TooLarge);
        }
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
