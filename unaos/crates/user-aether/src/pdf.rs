// CHARTER: Aether — shared-core pdf_core; the kernel PDF face (PDF4KERNEL, rmbp-ledger B999)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// PDF4KERNEL (rmbp-ledger B999): AETHER.ELF opens a PDF. CODEX §2: Aether owns the Web and the PDF line ("Chrome,
// Acrobat"); seam `shared-core` (BP-handlers-4): pdf_core parses and rasters, the SAME core handlers/aether/src/pdf
// opens with — a page is drawn by pdf_core's `Page::render` through `GlyphSink` exactly as the host's
// `PdfDocument::pixmap` draws it. No parser, filter, rasterizer or font reader lives here.
//
// MECHANISM. `main::load` hands every fetched body to [`take`]: a PDF (its Content-Type — the server's for a
// network page, `chrome::content_type` for a volume path — or the `%PDF-` sniff unless it says HTML: [`is_pdf`]) is
// opened as a [`View`] held by the `Page` beside an EMPTY document titled for it (the host's shape: the session history,
// Back / Forward, the title and every per-page reset stay `load`'s own). `main::lay` re-fits it at every layout
// ([`View::fit`]: the pages stacked 8 px apart, scaled so the widest fills the window less two gaps — the window is at
// most 288 px, so 96 dpi does not fit; PDF4-KERNEL-ZOOM owed) and sets `Page::doc_h`, so the ONE scroll clamp
// (`App::scroll_to`) and every scroll key (arrows, PageUp / PageDown, Space, Home / End, the wheel) move the stack
// unchanged. The frame paints [`View::paint`] in place of the layout tree (pages rendered on demand, the ones off the
// window dropped); the status line shows [`View::status`] ("Page p / n", the host's shape, without the zoom).
//
// SIZE (PDFRANGES, LEDGER SR10656). A file off a volume is read by ranges ([`Volume`], pdf_core's `Source` over SYS_PATH_READ): it
// may be of any size, what is held of it is in the 32 MiB below. One off the network is held up to `net::BODY_MAX` (4 MiB) and
// from there on written, sealed, to a file of our own as it comes in, up to `net::SPOOL_MAX` (512 MiB), opened from there like any
// other and removed with its page or with the program: spool.rs has the rules. (The server could be asked for ranges instead; not
// every one gives them, and each is a round trip an object: QUEUE PDFNETPROGRESS.)
//
// SENTENCES. Each stands in docs/dev/evidence/docsize/sentences.md with exactly when it shows; the two change together.
//
// NAMED DUPLICATION (PDF4-KERNEL-ONE owed): [`is_pdf`] and the stack geometry (GAP, BACKDROP, the tops, `page_at`,
// "Page p / n") restate handlers/aether/src/pdf/mod.rs :70, :182-187, :259-266, whose file is std; they move to one
// std-free host file both rings link by `#[path]`.
//
// ROOM (DOCSIZE, LEDGER SR10655-SR10661): a document has at most 32 MiB of what the heap and the kernel can still give, half
// of it because a block takes the next power of two; no block over 8 MiB. The page tree is an index and a page is read when it
// is drawn, so a book opens, and a page that cannot be read or drawn is in its place with a sentence on it ([`sorry`]): the
// document itself is refused only when the way to its first page cannot be read. All that one frame draws
// is paid from one sum: a page waits for the next frame, white, when the frame has not a whole page's work left. A picture is
// shown from fewer samples where it does not fit; what a page asked for and did not get is named (`refused=`, and in the
// status line), and that page is never PASS.
//
// WIRE, once per PDF navigation (before its `:: AETHER: nav` line):
// `:: AETHER: pdf -> PASS pages=<n> page=<p>/<n> dpi=<d> w=<px> h=<px> painted=<n> bytes=<n> ::` — page 1 rendered at
// the fit dpi, `w`/`h` its pixmap, `painted` its non-white pixels; `PART` for `PASS`, with `lost=<pages that cannot be read>` and
// `refused=<what>,<what>` before `bytes`, when there are any or something of page 1 was not drawn as the file asks; or `:: AETHER: pdf -> FAIL reason=<why> bytes=<n> ::`
// (syntax, encrypted, unsupported, depth, too-large, memory, loop, missing, inflate, password, read, no-pages, and of the network net-*), the window
// then showing a page that names the refusal.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::budget::{Limits, Live, Meter};
use pdf_core::render::Pixmap;
use pdf_core::{Budget, Document};

use crate::paint::Canvas;
use crate::parts::Fetched;
use crate::spool::disk;
use crate::Line;

/// Device px between pages and around the stack (the host's GAP, CSS px at 100 %).
const GAP: f64 = 8.0;
/// The backdrop behind the pages (the host's BACKDROP, Chromium's PDF viewer grey), 0x00RRGGBB.
const BACKDROP: u32 = (82 << 16) | (86 << 8) | 89;
/// A page with no pixmap yet, or one the renderer refused: white (the host's).
const PAPER: u32 = 0x00FF_FFFF;

/// Whether a response is a PDF: its Content-Type names one, or (unless it says HTML) its body starts with `%PDF-`
/// (handlers/aether/src/pdf/mod.rs `is_pdf`'s rule).
pub fn is_pdf(ctype: &str, bytes: &[u8]) -> bool {
    let t = ctype.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    t == "application/pdf" || t == "application/x-pdf" || (t != "text/html" && bytes.starts_with(b"%PDF-"))
}

/// What a navigation brought.
pub enum Got {
    Bytes(Vec<u8>),
    /// A PDF that is on a disk.
    File(Volume),
}

/// A file read by ranges. One that came off the network is Aether's own, and goes with this.
pub struct Volume {
    path: String,
    pub len: u64,
    own: Option<crate::spool::Own>,
    /// The disk took nothing: there is no file.
    none: bool,
    was: Option<Seen>,
}

/// A file of the person's as it was when it was opened.
struct Seen {
    path: String,
    size: u64,
    id: u64,
    mtime: u64,
}

impl Seen {
    /// Why its pages cannot be read any more, and the word for the wire: it was saved anew since, it is gone, or its disk is. (One
    /// that is there and does not answer says so when it is read.)
    fn changed(&self) -> Option<(&'static str, &'static str)> {
        match vein_ring3::files::stat(self.path.as_bytes()) {
            Ok(s) => ((s.size, s.id, s.mtime) != (self.size, self.id, self.mtime)).then_some((CHANGED, "changed")),
            Err(una_abi::ENOENT) => Some((REMOVED, "removed")),
            // A volume that was taken out: the kernel says so for every name on it until it is back.
            Err(una_abi::ENODEV) => Some((NO_DISK, "no-disk")),
            Err(_) => None,
        }
    }
}

impl Volume {
    /// The PDF at `path`; `None`: there is none.
    fn open(path: &str) -> Option<Volume> {
        let mut head = [0u8; 5];
        let n = vein_ring3::files::read(vein_ring3::files::Files::Path, path.as_bytes(), 0, &mut head);
        if n <= 0 || !is_pdf(crate::chrome::content_type(path).unwrap_or(""), &head[..n as usize]) {
            return None;
        }
        let s = vein_ring3::files::stat(path.as_bytes()).ok()?;
        let was = Seen { path: String::from(path), size: s.size, id: s.id, mtime: s.mtime };
        Some(Volume { path: String::from(path), len: s.size, own: None, none: false, was: Some(was) })
    }

    /// An empty file of our own, made by the first [`Volume::append`].
    /// `said`: how long the server says it is.
    pub fn spool(said: u64) -> Result<Volume, &'static str> {
        let (path, own) = crate::spool::Own::new(said)?;
        Ok(Volume { path, len: 0, own: Some(own), none: false, was: None })
    }

    #[cfg(test)]
    pub fn of(own: crate::spool::Own) -> Volume {
        Volume { path: String::new(), len: 0, own: Some(own), none: false, was: None }
    }

    /// Whether one of our own may become `len` long.
    pub fn room(&self, len: u64) -> bool {
        self.own.as_ref().is_some_and(|o| o.room(&self.path, len))
    }

    /// It has come whole.
    pub fn whole(&self) {
        if let Some(o) = &self.own {
            o.whole(&self.path, self.len);
        }
    }

    /// `b` at the end of the file; it is sealed in its place first.
    pub fn append(&mut self, b: &mut [u8], req: &mut Vec<u8>) -> Result<(), i64> {
        use una_abi::{PATH_IO_HDR_LEN, PATH_IO_MAX};
        // Never in clear: with the key gone nothing is written. While this one is held the program's end waits before it removes the file.
        let _writing = match &self.own {
            Some(own) => Some(own.write(self.len, b).ok_or(una_abi::EIO)?),
            None => None,
        };
        let need = PATH_IO_HDR_LEN + self.path.len() + PATH_IO_MAX;
        if req.len() < need {
            req.try_reserve_exact(need - req.len()).map_err(|_| una_abi::ENOMEM)?;
            req.resize(need, 0);
        }
        for part in b.chunks(PATH_IO_MAX) {
            // Each ask waits up to 2 s for a busy volume. That alone is no reason to lose a download: it is asked again while the load has time.
            let n = loop {
                let n = disk::append(&self.path, self.len, part, req);
                if n != una_abi::EAGAIN || !crate::net::has_time() || crate::spool::over() {
                    break n;
                }
            };
            match n {
                n if n == part.len() as i64 => self.len += n as u64,
                n if n < 0 => {
                    self.none = self.len == 0 && n == una_abi::EACCES;
                    return Err(n);
                }
                _ => return Err(una_abi::EIO),
            }
        }
        if let Some(own) = &mut self.own {
            own.grown(&self.path, self.len);
        }
        Ok(())
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        if let Some(own) = &self.own {
            own.close(&self.path, self.none);
        }
    }
}

impl pdf_core::source::Source for Volume {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, out: &mut [u8]) -> bool {
        let ok = disk::read(&self.path, at, out) == out.len() as i64;
        ok && self.own.as_ref().is_none_or(|own| own.seal(at, out))
    }
}

/// `main::load`'s read of the volume: a PDF is opened where it is, whatever its size; anything else is `main::read_volume`'s.
pub fn read(path: &str) -> Fetched {
    let of = |got| Fetched { got, ctype: None, lost: None };
    let twin = path.starts_with("/system/").then(|| alloc::format!("/boot{path}"));
    for t in core::iter::once(path).chain(twin.as_deref()) {
        if let Some(v) = Volume::open(t) {
            return of(Ok((Got::File(v), String::from(t))));
        }
    }
    of(crate::read_volume(path).map(|(b, at)| (Got::Bytes(b), at)))
}

/// pdf_core's refusal, named for the wire.
fn why(e: pdf_core::Error) -> &'static str {
    match e {
        pdf_core::Error::Syntax(..) => "syntax",
        pdf_core::Error::Encrypted => "encrypted",
        pdf_core::Error::Unsupported(_) => "unsupported",
        pdf_core::Error::Depth => "depth",
        pdf_core::Error::TooLarge => "too-large",
        pdf_core::Error::Loop => "loop",
        pdf_core::Error::Missing => "missing",
        pdf_core::Error::Inflate(_) => "inflate",
        pdf_core::Error::Password => "password",
        pdf_core::Error::Read => "read",
    }
}

/// The most one document takes, the heap's largest block, half the stack, and what is left to the rest of the program.
const ROOM: usize = 32 << 20;
const BLOCK: usize = 8 << 20;
const STACK: usize = 128 << 10;
const KEEP: usize = 4 << 20;

/// What the heap can still give: what it holds and has not handed out, and what the kernel would add.
fn free() -> usize {
    #[cfg(test)]
    return 64 << 20; // the host's test has no such heap
    #[cfg(not(test))]
    crate::HEAP.spare().saturating_add(vein_ring3::heap::room())
}

/// The room there is for a document now, `held` bytes of it taken by its file.
fn budget(held: usize) -> Budget {
    let room = room().saturating_sub(held);
    Budget::of_live(room, BLOCK, STACK, Live { free, keep: KEEP })
}

/// What there is for a document now.
fn room() -> usize {
    ROOM.min(free().saturating_sub(KEEP) / 2)
}

/// [`room`] before any page was opened: this program's window is 64 MiB with the program in it, so it is less than [`ROOM`].
static AT_FIRST: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// At the program's start, before the first page.
pub fn begin(win: i64) {
    AT_FIRST.store(room(), core::sync::atomic::Ordering::Relaxed);
    crate::spool::begin(win);
}

/// A document gets less than half of what one alone got: other tabs, or other programs, have the memory.
fn short() -> bool {
    room() < AT_FIRST.load(core::sync::atomic::Ordering::Relaxed) / 2
}

/// A page as it was drawn, and what was not.
struct Drawn {
    page: usize,
    pixmap: Pixmap,
    refused: Vec<&'static str>,
    /// Nothing of it was drawn: what the page says instead.
    sorry: Option<&'static str>,
    /// The disk did not give it: it is asked again when the page comes back to the window.
    again: bool,
}

impl Drawn {
    fn none(page: usize, sorry: Option<&'static str>, why: &'static str) -> Drawn {
        Drawn { page, pixmap: Pixmap { w: 0, h: 0, data: Vec::new() }, refused: alloc::vec![why], sorry, again: false }
    }
}

/// What stands on a page that cannot be shown. `short`: there was little memory when it was drawn. `damaged`: the document is.
fn sorry(e: &pdf_core::Error, short: bool, damaged: bool) -> &'static str {
    match e {
        pdf_core::Error::TooLarge if short => "There may be too little free memory to show this page. Closing other tabs or programs may help.",
        pdf_core::Error::TooLarge => "This page is too large or complex for Aether to show.",
        pdf_core::Error::Missing if damaged => "This PDF is damaged. Aether cannot find this page in it.",
        _ => "Aether cannot read this page.",
    }
}

const UNREAD: &str = "This page could not be read from the disk.";
/// The same of a file of our own: the person never put it on a disk.
const UNREAD_OWN: &str = "Aether could not read back its copy of this PDF. Load it again.";
const CHANGED: &str = "This PDF was changed after you opened it. Open it again.";
const REMOVED: &str = "This PDF was moved or removed after you opened it.";
const NO_DISK: &str = "The disk that this PDF is on is no longer there.";

/// What the page says in place of a PDF that cannot be opened.
fn refusal(why: &str) -> String {
    let mb = |n: u64| n >> 20;
    let held = mb(crate::net::BODY_MAX as u64);
    String::from(match why {
        "net-over-cap" => return alloc::format!("This PDF is larger than {} MB, the most Aether opens from the network. Aether opens larger ones from a disk.", mb(crate::net::SPOOL_MAX)),
        "net-compressed" => return alloc::format!("This PDF is larger than {held} MB and the server sent it compressed. Aether opens such PDFs only up to {held} MB."),
        "net-no-room" => return alloc::format!("Aether keeps at most {} MB of PDFs from the network at once, and this one does not fit beside those that are open or loading. Close one of them and try again.", mb(crate::net::SPOOL_MAX)),
        "net-no-home" => return alloc::format!("This PDF is larger than {held} MB. To open it, Aether must keep it in your home folder for a while, and this session has none."),
        "net-too-large" => "The server did not send the PDF you asked for.",
        "net-no-write" => return alloc::format!("This PDF is larger than {held} MB. To open it, Aether must keep it in your home folder for a while, and Aether is not allowed to write there."),
        "net-disk" => "This PDF could not be saved to the disk while it was loading. The disk may be full.",
        "net-timeout" => "This PDF took too long to load.",
        "net-lost" => "This PDF did not arrive completely. Try again.",
        "memory" | "net-memory" => "There may be too little free memory to open this PDF. Closing other tabs or programs may help.",
        "too-large" => "This PDF is too large or complex for Aether to open.",
        "password" => "This PDF needs a password. Aether does not open password-protected PDFs yet.",
        "encrypted" => "This PDF uses a kind of protection that Aether does not support.",
        "no-pages" => "This PDF has no pages.",
        "read" => "This PDF could not be read from the disk.",
        "read-own" => UNREAD_OWN,
        _ => "Aether cannot read this PDF. It may be damaged.",
    })
}

/// An open PDF: the document, the stack of its pages at the current fit, and the rendered pages.
pub struct View {
    doc: Document,
    /// The file it is read from, when that is the person's.
    was: Option<Seen>,
    /// Each page's size in points as rendered (/CropBox, /Rotate applied — the host's `sizes`).
    sizes: Vec<(f32, f32)>,
    /// Each page's top in document px at the current fit.
    tops: Vec<f64>,
    /// Device px per point at the current fit (0 until the first `fit`).
    scale: f64,
    /// The window width the stack was fitted to.
    w: i32,
    /// The pages on (or next to) the window, at the current fit.
    cache: Vec<Drawn>,
    /// The faces unembedded fonts are drawn with (the DejaVu faces txt.rs read off the volume).
    faces: Fallback<'static>,
}

impl View {
    /// Open what `got` is (pdf_core) and read its page tree; the refusal's name otherwise.
    pub fn open(got: Got, faces: Fallback<'static>) -> Result<View, &'static str> {
        let own = matches!(&got, Got::File(f) if f.own.is_some());
        let (src, held, was): (Box<dyn pdf_core::source::Source>, usize, _) = match got {
            Got::Bytes(b) => {
                let held = b.capacity();
                (Box::new(b), held, None)
            }
            Got::File(mut f) => {
                let was = f.was.take();
                (Box::new(f), 0, was)
            }
        };
        // Asked before: what a failed one held is free again after it.
        let few = short();
        let why = |e| match e {
            pdf_core::Error::TooLarge if few => "memory",
            pdf_core::Error::Read if own => "read-own",
            e => why(e),
        };
        let doc = Document::parse_source(src, b"", &budget(held)).map_err(why)?;
        let sizes = doc.page_sizes().map_err(why)?;
        if sizes.is_empty() {
            return Err("no-pages");
        }
        let mut tops = Vec::new();
        tops.try_reserve_exact(sizes.len()).map_err(|_| "too-large")?;
        Ok(View { doc, was, sizes, tops, scale: 0.0, w: 0, cache: Vec::new(), faces })
    }

    /// Stack the pages for a window `w` px wide (the widest page fills it less two gaps); the stack's height, which
    /// `main::lay` makes the page's `doc_h`. A new scale drops every rendered page.
    pub fn fit(&mut self, w: i32) -> f32 {
        let widest = self.sizes.iter().fold(1.0f32, |m, s| if s.0 > m { s.0 } else { m }) as f64;
        let lane = (w as f64 - 2.0 * GAP).max(16.0);
        let scale = lane / widest;
        if scale != self.scale {
            self.cache.clear();
        }
        self.scale = scale;
        self.w = w;
        self.tops.clear();
        let mut y = GAP;
        for s in &self.sizes {
            self.tops.push(y);
            y += s.1 as f64 * scale + GAP;
        }
        y as f32
    }

    /// The render dpi of the current fit.
    fn dpi(&self) -> f64 {
        self.scale * 72.0
    }

    /// The page whose band holds document y `y` (the host's `page_at`).
    fn page_at(&self, y: f64) -> usize {
        self.tops.partition_point(|&t| t <= y).saturating_sub(1)
    }

    /// "Page p / n": p is the page under the centre of a view `vh` px tall scrolled to `scroll` (the host's `status`); and
    /// whether all of it is there.
    pub fn status(&self, scroll: f32, vh: i32) -> String {
        let p = self.page_at(scroll as f64 + vh as f64 / 2.0);
        let what = match self.cache.iter().find(|d| d.page == p) {
            Some(d) if d.sorry.is_some() => " - this page could not be drawn",
            Some(d) if !d.refused.is_empty() => " - parts of it could not be drawn",
            _ => "",
        };
        alloc::format!("Page {} / {}{}", p + 1, self.sizes.len(), what)
    }

    /// Page `i`'s box in document px: centred in the window, at its top.
    fn rect(&self, i: usize) -> (i32, i32, i32, i32) {
        let (pw, ph) = (self.sizes[i].0 as f64 * self.scale, self.sizes[i].1 as f64 * self.scale);
        (((self.w as f64 - pw) / 2.0) as i32, self.tops[i] as i32, pw as i32, ph as i32)
    }

    /// What one frame's pages may cost together, with what is kept of them: one page's room, and its work with half as much again
    /// of what is not for its pictures.
    fn frame(&self) -> Meter {
        let b = self.doc.budget();
        let sum = Meter::owned(Limits { work: b.page_work() + (b.read.work + b.draw.work) / 2, ..b.draw });
        self.cache.iter().for_each(|d| drop(sum.hold(d.pixmap.data.len())));
        sum
    }

    /// Page `i` rendered at the current fit (pdf_core `Page::render_on` through `GlyphSink`, the host's pixmap call), once; a
    /// page the renderer refused is kept as a 0 x 0 pixmap and says so. `None`: it waits, `sum` has
    /// not a whole page's work left.
    fn render(&mut self, i: usize, sum: &Meter) -> Option<&Drawn> {
        let at = match self.cache.iter().position(|d| d.page == i) {
            Some(at) => at,
            None if sum.left() < self.doc.budget().page_work() => return None,
            None => {
                let few = short();
                let d = if let Some((s, word)) = self.was.as_ref().and_then(Seen::changed) {
                    // What is known of the old file says nothing of the bytes of the new one.
                    Drawn { again: true, ..Drawn::none(i, Some(s), word) }
                } else {
                    let mut sink = GlyphSink::new(&self.doc, self.faces);
                    let drawn = self.doc.page(i).and_then(|p| p.render_on(&self.doc, self.dpi(), &mut sink, sum));
                    drop(sink);
                    match drawn {
                        Ok(r) => Drawn { page: i, pixmap: r.pixmap, again: r.refused.contains(&"file not read"), refused: r.refused, sorry: None },
                        Err(e @ pdf_core::Error::Read) => Drawn { again: true, ..Drawn::none(i, Some(if self.was.is_some() { UNREAD } else { UNREAD_OWN }), why(e)) },
                        Err(e) => Drawn::none(i, Some(sorry(&e, few, self.doc.damaged())), why(e)),
                    }
                };
                sum.hold(d.pixmap.data.len());
                self.cache.push(d);
                self.cache.len() - 1
            }
        };
        self.cache.get(at)
    }

    /// The frame: the backdrop, then every page on the window (`scroll` = the document y at its top), rendered on
    /// demand; pages more than one away from the window give their pixmaps back. `true`: a page waits for another frame.
    pub fn paint(&mut self, cv: &mut Canvas, scroll: f32, fonts: &crate::txt::Fonts) -> bool {
        cv.fill(0, 0, cv.w, cv.h, BACKDROP);
        if self.tops.len() != self.sizes.len() {
            return false; // not fitted yet
        }
        let (a, b) = (self.page_at(scroll as f64), self.page_at(scroll as f64 + cv.h as f64));
        self.cache.retain(|d| (d.page + 1 >= a && d.page <= b + 1) && !(d.again && !(a..=b).contains(&d.page)));
        let sum = self.frame();
        let mut waits = false;
        for i in a..=b {
            let (x, y, w, h) = self.rect(i);
            let y = y - scroll as i32;
            cv.fill(x, y, w, h, PAPER);
            match self.render(i, &sum) {
                Some(Drawn { sorry: Some(s), .. }) => words(cv, fonts, s, (x, y, w, h)),
                Some(d) => blit(cv, &d.pixmap, x, y),
                None => waits = true,
            }
        }
        waits
    }

    /// The document's title: /Info /Title when it says anything, else the file's name (the host's shape).
    fn title(&self, got: &str) -> String {
        match self.doc.info().title.map(|t| String::from(t.trim())).filter(|t| !t.is_empty()) {
            Some(t) => t,
            None => String::from(got.rsplit('/').next().unwrap_or(got)),
        }
    }
}

/// `s` in lines at the top of a page's box.
fn words(cv: &mut Canvas, fonts: &crate::txt::Fonts, s: &str, (x, y, w, h): (i32, i32, i32, i32)) {
    const INK: u32 = 0x005A_1010;
    let (sel, size, gap) = (layout_core::FontSel::default(), crate::chrome::font(), 6);
    let mut t = fonts.0.borrow_mut();
    let (up, down, lead) = t.line_metrics(sel, size);
    let mut base = (y + gap) as f32 + up;
    let mut rest = s;
    while !rest.is_empty() && base + down <= (y + h) as f32 {
        // As many words as fit, and one at least.
        let mut end = rest.find(' ').unwrap_or(rest.len());
        while end < rest.len() {
            let next = rest[end + 1..].find(' ').map_or(rest.len(), |n| end + 1 + n);
            if t.measure(&rest[..next], sel, size) > (w - 2 * gap) as f32 {
                break;
            }
            end = next;
        }
        t.draw((x + gap) as f32, base, &rest[..end], sel, size, INK, &mut |gx, gy, cov| {
            if gx >= x && gx < x + w {
                cv.blend(gx, gy, INK, cov)
            }
        });
        rest = rest[end..].trim_start();
        base += up + down + lead;
    }
}

/// A premultiplied RGBA pixmap over white onto the canvas at (`x0`, `y0`), clipped.
fn blit(cv: &mut Canvas, pm: &Pixmap, x0: i32, y0: i32) {
    for py in 0..pm.h {
        let y = y0 + py as i32;
        if y < 0 || y >= cv.h {
            continue;
        }
        for px in 0..pm.w {
            let x = x0 + px as i32;
            if x < 0 || x >= cv.w {
                continue;
            }
            let o = (py * pm.w + px) * 4;
            let inv = 255 - pm.data[o + 3] as u32;
            let c = |v: u8| (v as u32 + inv).min(255);
            cv.px[(y * cv.w + x) as usize] = (c(pm.data[o]) << 16) | (c(pm.data[o + 1]) << 8) | c(pm.data[o + 2]);
        }
    }
}

/// `main::arrive`'s hook: a fetched PDF becomes (an empty document titled for it, its [`View`]) or (a page naming the
/// refusal, None); any other answer passes through. `w` is the page's width, `vh` its view above the status line.
pub fn take(
    path: &str,
    Fetched { got: fetched, ctype, lost }: Fetched,
    fonts: &crate::txt::Fonts,
    w: i32,
    vh: i32,
) -> (Result<(Vec<u8>, String), i64>, Option<View>) {
    let (file, got) = match (fetched, lost) {
        (Ok(t), _) => t,
        // A PDF that did not come is not one that is not there.
        (Err(_), Some(why)) => {
            Line::new(b":: AETHER: pdf -> ").put(b"FAIL reason=").put(why.as_bytes()).put(b" bytes=0 ::").wire();
            if crate::PAGES_LANE {
                Line::new(b":: AETHER: page says=").put(refusal(why).as_bytes()).put(b" ::").wire();
            }
            return (Ok((refused_page(path, why), String::from(path))), None);
        }
        (Err(e), None) => return (Err(e), None),
    };
    let (n, file) = match file {
        Got::Bytes(bytes) => {
            let ctype = if crate::net::is_net(path) { ctype } else { crate::chrome::content_type(&got).map(String::from) };
            if !is_pdf(ctype.as_deref().unwrap_or(""), &bytes) {
                return (Ok((bytes, got)), None);
            }
            (bytes.len(), Got::Bytes(bytes))
        }
        Got::File(f) => (f.len as usize, Got::File(f)),
    };
    let faces = {
        let t = fonts.0.borrow();
        Fallback { sans: t.sans_face, mono: t.mono_face, serif: None }
    };
    let mut l = Line::new(b":: AETHER: pdf -> ");
    match View::open(file, faces) {
        Ok(mut v) => {
            v.fit(w);
            let pages = v.sizes.len() as i64;
            let shown = v.page_at(vh as f64 / 2.0) as i64 + 1;
            let dpi = (v.dpi() + 0.5) as i64;
            let sum = v.frame();
            let lost = v.doc.pages_lost().unwrap_or(0) as i64;
            let damaged = v.doc.damaged();
            let none = Drawn::none(0, None, "later");
            let d = v.render(0, &sum).unwrap_or(&none);
            let painted = d.pixmap.data.chunks_exact(4).filter(|p| !(p[0] == 255 && p[1] == 255 && p[2] == 255)).count();
            l.put(if d.refused.is_empty() && d.pixmap.w > 0 && lost == 0 { b"PASS pages=" } else { b"PART pages=" }).dec(pages);
            l.put(b" page=").dec(shown).put(b"/").dec(pages);
            l.put(b" dpi=").dec(dpi).put(b" w=").dec(d.pixmap.w as i64).put(b" h=").dec(d.pixmap.h as i64).put(b" painted=").dec(painted as i64);
            if lost > 0 {
                l.put(b" lost=").dec(lost);
            }
            if damaged {
                l.put(b" damaged=1");
            }
            for (i, what) in d.refused.iter().enumerate() {
                l.put(if i == 0 { b" refused=" } else { b"," });
                what.split(' ').enumerate().for_each(|(i, w)| {
                    l.put(if i == 0 { b"" } else { b"-" }).put(w.as_bytes());
                });
            }
            l.put(b" bytes=").dec(n as i64).put(b" ::");
            l.wire();
            let html = alloc::format!("<!doctype html><title>{}</title>", crate::esc(&v.title(&got)));
            (Ok((html.into_bytes(), got)), Some(v))
        }
        Err(r) => {
            l.put(b"FAIL reason=").put(r.as_bytes()).put(b" bytes=").dec(n as i64).put(b" ::");
            l.wire();
            let html = refused_page(&got, r);
            (Ok((html, got)), None)
        }
    }
}

/// The page in place of a PDF that was refused.
fn refused_page(got: &str, why: &str) -> Vec<u8> {
    alloc::format!(
        "<!doctype html><title>Aether</title><style>body{{color:#5a1010}}</style><h1>This PDF cannot be opened</h1>\
<p>{}</p><p><code>{}</code> ({})</p><p>Backspace goes back.</p>",
        refusal(why),
        crate::esc(&crate::elide::address_text(got)),
        why
    )
    .into_bytes()
}
