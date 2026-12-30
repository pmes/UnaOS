// CHARTER: Aether — shared-core pdf_core; the kernel PDF face (PDF4KERNEL, rmbp-ledger B999)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// PDF4KERNEL (rmbp-ledger B999): AETHER.ELF opens a PDF. CODEX §2: Aether owns the Web and the PDF line ("Chrome,
// Acrobat"); seam `shared-core` (BP-handlers-4): pdf_core parses and rasters, the SAME core handlers/aether/src/pdf
// opens with — a page is drawn by pdf_core's `Page::render` through `GlyphSink` exactly as the host's
// `PdfDocument::pixmap` draws it. No parser, filter, rasterizer or font reader lives here.
//
// MECHANISM. `main::load` hands every fetched body to [`take`]: a PDF (its Content-Type — `net::last_ctype` for a
// network page, `chrome::content_type` for a volume path — or the `%PDF-` sniff unless it says HTML: [`is_pdf`]) is
// opened as a [`View`] held by the `Page` beside an EMPTY document titled for it (the host's shape: the session history,
// Back / Forward, the title and every per-page reset stay `load`'s own). `main::lay` re-fits it at every layout
// ([`View::fit`]: the pages stacked 8 px apart, scaled so the widest fills the window less two gaps — the window is at
// most 288 px, so 96 dpi does not fit; PDF4-KERNEL-ZOOM owed) and sets `Page::doc_h`, so the ONE scroll clamp
// (`App::scroll_to`) and every scroll key (arrows, PageUp / PageDown, Space, Home / End, the wheel) move the stack
// unchanged. The frame paints [`View::paint`] in place of the layout tree (pages rendered on demand, the ones off the
// window dropped); the status line shows [`View::status`] ("Page p / n", the host's shape, without the zoom).
//
// CAP. A file off a volume is opened up to [`MAX_BYTES`] (8 MiB: pdf_core keeps its own copy of the body, and both are in the
// 32 MiB below), one off the network up to `net::BODY_MAX` (4 MiB); the host's cap is 64 MiB (`handlers/aether/src/pdf/mod.rs`
// MAX_BYTES, a std crate; PDF4-KERNEL-CAP owed). A volume read stops at `PAGE_MAX` (1 MiB): [`widen`] re-reads a `%PDF-` file over
// filled it, up to the cap.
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
// (over-cap, syntax, encrypted, unsupported, depth, too-large, loop, missing, inflate, password, no-pages), the window
// then showing a page that names the refusal.

use alloc::string::String;
use alloc::vec::Vec;

use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::budget::{Limits, Live, Meter};
use pdf_core::render::Pixmap;
use pdf_core::{Budget, Document};

use crate::paint::Canvas;
use crate::Line;

/// The largest PDF this program opens (see CAP above).
pub const MAX_BYTES: usize = 8 << 20;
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

/// A volume file over `PAGE_MAX` (its read answered `-E2BIG`): when its first bytes sniff as a PDF, the whole file up to
/// [`MAX_BYTES`] (over that is `-E2BIG` by name, never opened truncated); any other file stays `-E2BIG` — a page is
/// shown whole or refused, never cut (BUSYAPPS LEDGER SR10236).
pub fn widen(path: &str) -> Result<Vec<u8>, i64> {
    let mut head = [0u8; 5];
    let n = vein_ring3::files::read(vein_ring3::files::Files::Path, path.as_bytes(), 0, &mut head);
    if n < 0 {
        return Err(n);
    }
    if head[..n as usize] != b"%PDF-"[..] {
        return Err(una_abi::E2BIG);
    }
    vein_ring3::files::read_whole(path.as_bytes(), MAX_BYTES)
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
    }
}

/// The most one document takes, the heap's largest block, half the stack, and what is left to the rest of the program.
const ROOM: usize = 32 << 20;
const BLOCK: usize = 8 << 20;
const STACK: usize = 128 << 10;
const KEEP: usize = 4 << 20;

/// What the heap can still give: what it holds and has not handed out, and what the kernel would add.
fn free() -> usize {
    crate::HEAP.spare().saturating_add(vein_ring3::heap::room())
}

/// The room there is for a document of `len` bytes now (pdf_core keeps a copy of it).
fn budget(len: usize) -> Budget {
    let room = ROOM.min(free().saturating_sub(KEEP) / 2).saturating_sub(len);
    Budget::of_live(room, BLOCK, STACK, Live { free, keep: KEEP })
}

/// A page as it was drawn, and what was not.
struct Drawn {
    page: usize,
    pixmap: Pixmap,
    refused: Vec<&'static str>,
    /// Nothing of it was drawn: what the page says instead.
    sorry: Option<&'static str>,
}

/// What stands on a page that cannot be shown.
fn sorry(e: &pdf_core::Error) -> &'static str {
    match e {
        pdf_core::Error::TooLarge => "This page cannot be shown: it needs more memory or time than Aether has for one page here.",
        _ => "This page cannot be shown: the file is damaged here.",
    }
}

/// What the page says in place of a PDF that cannot be opened, `len` bytes of it (0: not known).
fn refusal(why: &str, len: usize) -> String {
    match why {
        "over-cap" => alloc::format!("This PDF is too large a file: Aether opens PDFs of up to {} MB from a disk and {} MB from the network.", MAX_BYTES >> 20, crate::net::BODY_MAX >> 20),
        "too-large" => String::from("There is not enough free memory to open this PDF. Close something and try again."),
        "password" => String::from("This PDF is locked with a password, and Aether cannot ask for one here."),
        "encrypted" => String::from("This PDF is locked in a way that Aether cannot open."),
        "no-pages" => String::from("This PDF has no pages."),
        _ if len > 0 => String::from("This PDF is damaged: Aether can find no page in it."),
        _ => String::from("This PDF could not be read."),
    }
}

/// An open PDF: the document, the stack of its pages at the current fit, and the rendered pages.
pub struct View {
    doc: Document,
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
    /// Parse `bytes` (pdf_core) and read its page tree; the refusal's name otherwise.
    pub fn open(bytes: &[u8], faces: Fallback<'static>) -> Result<View, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("over-cap");
        }
        let doc = Document::parse(bytes, &budget(bytes.len())).map_err(why)?;
        let sizes = doc.page_sizes().map_err(why)?;
        if sizes.is_empty() {
            return Err("no-pages");
        }
        let mut tops = Vec::new();
        tops.try_reserve_exact(sizes.len()).map_err(|_| "too-large")?;
        Ok(View { doc, sizes, tops, scale: 0.0, w: 0, cache: Vec::new(), faces })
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
        let part = self.cache.iter().any(|d| d.page == p && !d.refused.is_empty());
        alloc::format!("Page {} / {}{}", p + 1, self.sizes.len(), if part { " - parts of it could not be drawn" } else { "" })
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
                let mut sink = GlyphSink::new(&self.doc, self.faces);
                let drawn = self.doc.page(i).and_then(|p| p.render_on(&self.doc, self.dpi(), &mut sink, sum));
                drop(sink);
                let d = match drawn {
                    Ok(r) => Drawn { page: i, pixmap: r.pixmap, refused: r.refused, sorry: None },
                    Err(e) => Drawn { page: i, pixmap: Pixmap { w: 0, h: 0, data: Vec::new() }, sorry: Some(sorry(&e)), refused: alloc::vec![why(e)] },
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
        self.cache.retain(|d| d.page + 1 >= a && d.page <= b + 1);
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

/// `main::load`'s hook: a fetched PDF becomes (an empty document titled for it, its [`View`]) or (a page naming the
/// refusal, None); any other answer passes through. `w` is the page's width, `vh` its view above the status line.
pub fn take(
    path: &str,
    fetched: Result<(Vec<u8>, String), i64>,
    fonts: &crate::txt::Fonts,
    w: i32,
    vh: i32,
) -> (Result<(Vec<u8>, String), i64>, Option<View>) {
    let (bytes, got) = match fetched {
        Ok(t) => t,
        // A file past the cap is not one that is not there.
        Err(e) if (e == una_abi::E2BIG || e == crate::net::BODY_MAX as i64) && says_pdf(path) => {
            Line::new(b":: AETHER: pdf -> ").put(b"FAIL reason=over-cap bytes=0 ::").wire();
            return (Ok((refused_page(path, "over-cap", 0), String::from(path))), None);
        }
        Err(e) => return (Err(e), None),
    };
    let ctype = if crate::net::is_net(path) { crate::net::last_ctype() } else { crate::chrome::content_type(&got).map(String::from) };
    if !is_pdf(ctype.as_deref().unwrap_or(""), &bytes) {
        return (Ok((bytes, got)), None);
    }
    let n = bytes.len();
    let faces = {
        let t = fonts.0.borrow();
        Fallback { sans: t.sans_face, mono: t.mono_face, serif: None }
    };
    let mut l = Line::new(b":: AETHER: pdf -> ");
    match View::open(&bytes, faces) {
        Ok(mut v) => {
            drop(bytes);
            v.fit(w);
            let pages = v.sizes.len() as i64;
            let shown = v.page_at(vh as f64 / 2.0) as i64 + 1;
            let dpi = (v.dpi() + 0.5) as i64;
            let sum = v.frame();
            let lost = v.doc.pages_lost().unwrap_or(0) as i64;
            let none = Drawn { page: 0, pixmap: Pixmap { w: 0, h: 0, data: Vec::new() }, refused: Vec::new(), sorry: None };
            let d = v.render(0, &sum).unwrap_or(&none);
            let painted = d.pixmap.data.chunks_exact(4).filter(|p| !(p[0] == 255 && p[1] == 255 && p[2] == 255)).count();
            l.put(if d.refused.is_empty() && d.pixmap.w > 0 && lost == 0 { b"PASS pages=" } else { b"PART pages=" }).dec(pages);
            l.put(b" page=").dec(shown).put(b"/").dec(pages);
            l.put(b" dpi=").dec(dpi).put(b" w=").dec(d.pixmap.w as i64).put(b" h=").dec(d.pixmap.h as i64).put(b" painted=").dec(painted as i64);
            if lost > 0 {
                l.put(b" lost=").dec(lost);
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
            let html = refused_page(&got, r, n);
            (Ok((html, got)), None)
        }
    }
}

/// A path that says it is a PDF's (`net`'s refusal of a long body has the cap for its code).
fn says_pdf(path: &str) -> bool {
    crate::chrome::content_type(path).is_some_and(|t| is_pdf(t, b""))
}

/// The page in place of a PDF that was refused.
fn refused_page(got: &str, why: &str, n: usize) -> Vec<u8> {
    alloc::format!(
        "<!doctype html><title>Aether</title><style>body{{color:#5a1010}}</style><h1>This PDF cannot be opened</h1>\
<p>{}</p><p><code>{}</code> ({})</p><p>Backspace goes back.</p>",
        refusal(why, n),
        crate::esc(got),
        why
    )
    .into_bytes()
}
