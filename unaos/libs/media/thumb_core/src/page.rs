// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A document's thumbnail: a PDF's first page (THUMB-PDF, LEDGER SR1642), drawn by pdf_core at [`OVER`] times the box and
//! box-averaged down, so a line of text is an even grey and a scan is averaged, not one pixel in twenty-five.
//!
//! **The page as it is, or no picture.** Whatever could not be drawn (an image, a pattern, a form, a mask, a blend
//! pdf_core refuses by name; content that does not decode) and more than one glyph in [`LOST`] with nothing to draw it
//! with, make it [`Why::NoPicture`]: the file keeps its kind's icon. A page is never shown in part, and never with boxes
//! for letters. A PDF need not carry its fonts; those it leaves out are drawn with the face's own ([`Host::faces`]), and
//! a face that has none shows such a page's icon, not a blank sheet.
//!
//! **Read by its parts** (THUMB-PDF-SPANS SR1683): the cross-reference and what the first page needs, not the file, so a
//! file's size does not matter (a dozen scans are 35 MB, their first page 3). A file that cannot be opened so, or whose
//! offsets turn out to lie, is read whole as before when it is within [`Caps::max_file`]; over it, it keeps its icon.
//!
//! **Within the face's caps**: what is read ([`Caps::max_file`], by either road), its streams at most [`Caps::page_streams`] together,
//! its page's content at most [`Caps::page_content`], and no image that would take the thumbnail past
//! [`Caps::picture_peak`]; each is said to [`Host::hold`] first. Drawing reads nothing, so every [`LOOK`] operators the
//! source is asked for no bytes: that is where a face's meter looks at what the thumbnail has spent, and where its flag
//! ends a page with a million lines in it.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;

use demux_core::ReadAt;
use demux_core::at::read_exact;
use pdf_core::{Document, Spans};
use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::render::{Bounds, Glyphs, TextRun, TextSink, Watch};

use crate::read::Counted;
use crate::{Caps, Host, Rgba, Thumb, Why, picture, scale};

/// How many times the box the page is drawn at.
pub const OVER: u32 = 3;
/// A page with more than one glyph in this many that nothing could draw is not shown (a chosen figure: at this size a
/// missing bullet is not seen, a missing word is).
pub const LOST: usize = 50;
/// The operators drawn between two looks at the source.
pub const LOOK: u32 = 64;
/// One string's bytes at most (a printed line is a hundred): a longer one is not drawn.
const LONGEST: usize = 64 << 10;

/// The first page `src` shows, within `caps`.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<core::sync::atomic::AtomicBool>, host: &mut dyn Host) -> Thumb {
    let len = src.len();
    // By its parts, then perhaps whole: each road within the file cap.
    let src = Counted::new(src, caps.max_file.saturating_mul(2), cancel.clone());
    page(&src, len, caps, host).unwrap_or_else(|w| Thumb::Nothing(src.stopped().unwrap_or(w)))
}

/// The counted source as pdf_core reads it.
struct Parts(Arc<Counted>);
impl Spans for Parts {
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        read_exact(&*self.0, at, out).is_ok()
    }
}

/// Ends the page when the face says so, and tells it what an image will hold.
struct Eye<'a> {
    src: &'a Counted,
    host: &'a mut dyn Host,
    beside: u64,
    ops: u32,
}
impl Watch for Eye<'_> {
    fn stop(&mut self) -> bool {
        self.ops += 1;
        // A read of no bytes: the face's clock is behind its source (there is none here), and this is its look.
        self.ops % LOOK == 0 && (self.src.read_at(0, &mut []).is_err() || self.src.cancelled())
    }
    fn hold(&mut self, bytes: u64) {
        self.host.hold(self.beside + bytes);
    }
}

/// pdf_core's glyphs, but for a string past [`LONGEST`], which counts as lost.
struct Text<'d, 'f> {
    glyphs: GlyphSink<'d, 'f>,
    too_long: bool,
}
impl TextSink for Text<'_, '_> {
    fn text(&mut self, r: &TextRun) -> Glyphs {
        if r.bytes.len() > LONGEST {
            self.too_long = true;
            return Glyphs::default();
        }
        self.glyphs.text(r)
    }
}

fn why(e: pdf_core::Error) -> Why {
    if e == pdf_core::Error::TooLarge { Why::TooLarge } else { Why::Unreadable }
}

fn page(src: &Arc<Counted>, len: u64, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    let beside = caps.page_beside(len.min(caps.max_file)); // either road reads no more than that, and keeps it twice at most
    host.hold(beside);
    if src.cancelled() {
        return Err(Why::Cancelled); // before the room is taken: a face may have waited in `Host::hold` until now
    }
    match Document::parse_at(Box::new(Parts(src.clone())), caps.page_streams as usize, caps.max_file) {
        Ok(doc) => {
            let r = first(&doc, src, beside, caps, host);
            if !doc.strayed() {
                return r;
            }
        }
        Err(e @ (pdf_core::Error::Password | pdf_core::Error::Encrypted)) => return Err(why(e)),
        Err(_) => {}
    }
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    if len > caps.max_file {
        return Err(Why::TooLarge);
    }
    let mut bytes = vec![0u8; len as usize];
    read_exact(&**src, 0, &mut bytes).map_err(|_| Why::Unreadable)?;
    let doc = Document::parse_within(&bytes, caps.page_streams as usize).map_err(why)?;
    drop(bytes);
    first(&doc, src, beside, caps, host)
}

/// `doc`'s first page made small.
fn first(doc: &Document, src: &Arc<Counted>, beside: u64, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    let page = doc.first_page(caps.page_content as usize).map_err(why)?;
    if src.cancelled() {
        return Err(Why::Cancelled);
    }

    let b = page.crop_box;
    let (w, h) = if page.rotate % 180 == 0 { (b[2] - b[0], b[3] - b[1]) } else { (b[3] - b[1], b[2] - b[0]) };
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return Err(Why::Unreadable);
    }
    // As large as the box holds it: a page has no pixels of its own.
    let s = (caps.box_w as f64 / w).min(caps.box_h as f64 / h);
    let side = |v: f64, most: u32| ((v * s + 0.5) as u32).clamp(1, most);

    let faces = host.faces();
    let fallback = Fallback { sans: faces.sans.as_deref(), mono: faces.mono.as_deref(), serif: faces.serif.as_deref() };
    let mut text = Text { glyphs: GlyphSink::new(doc, fallback), too_long: false };
    let mut eye = Eye { src, host, beside, ops: 0 };
    let bounds = Bounds {
        watch: &mut eye,
        max_image: caps.picture_peak().saturating_sub(beside),
        max_content: caps.page_content as usize,
        jpeg: picture::limits(caps),
    };
    let r = page.render_within(doc, 72.0 * s * OVER as f64, &mut text, bounds).map_err(why)?;
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    let (shown, lost) = (text.glyphs.shown, text.glyphs.lost);
    if !r.refused.is_empty() || text.too_long || lost * LOST > shown {
        return Err(Why::NoPicture);
    }
    // White paper under everything, so the page is opaque and its bytes are straight RGBA already.
    let p = r.pixmap;
    let (dw, dh) = (side(w, caps.box_w).min(p.w as u32), side(h, caps.box_h).min(p.h as u32));
    let pic: Rgba = scale::into_size(p.w as u32, p.h as u32, &p.data, dw, dh).ok_or(Why::Unreadable)?;
    Ok(Thumb::Still { pic, length_ns: None, of: None })
}
