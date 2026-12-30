// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): what reading or drawing a PDF may cost, whatever the file says. The caller states a
//! [`Budget`] ([`crate::Document::parse_within`]); the document keeps it and counts with svg_core's one [`Meter`].
//!
//! * [`Budget::read`]: the syntax. Tokens, objects resolved and copied, streams decoded. One call of a public function
//!   (a parse, `pages`, `outlines`, a page's render) has the whole of its work; the bytes held are the object cache, the
//!   object streams, the page index and whatever is being decoded, for as long as the document lives.
//! * [`Budget::draw`]: one page's drawing. Operators, paths, glyphs, pixels; the canvas, layers, clips and images held.
//!   Its `pixels` is also the largest single block the heap gives: no canvas and no picture is made larger.
//! * [`Budget::pictures`]: what a page may do beside that to go over its pictures' samples, each of them lent by its size.
//! * [`Budget::stream`]: the most bytes one filter stage may hold at once. A picture's samples are not held: they pass by
//!   rows ([`crate::filters::rows_in`]).
//!
//! A caller that draws more than one page at a time holds one [`Meter`] for them all (`Page::render_on`): each page's
//! allowance is what is left of it, at most this budget's.
//!
//! A depth is not a bound: a form of ten forms, twelve deep, is 10^12 drawings. So every reference followed is paid for
//! again each time. A picture too large for the room is drawn from fewer samples; what does not fit at all is left out (an
//! object reads as null, a picture is a grey box, a page keeps what was drawn so far, and `Rendered::refused` says so), or
//! the call returns [`crate::Error::TooLarge`]. The file's own bytes are the caller's to subtract from what it states.
//!
//! There is no default: [`Budget::of_room`] and [`Budget::of_live`] from the heap a program has, or [`Budget::for_host`].

pub use svg_core::budget::{Budget as Limits, Kept, Live, Meter, Stop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub read: Limits,
    pub draw: Limits,
    /// Work beside `draw`'s, for the samples of pictures as they come out of their filter and nothing else.
    pub pictures: u64,
    pub stream: usize,
}

impl Budget {
    /// The work of reading and of drawing one page in a ring-3 program on the metal: together under a second of the bench
    /// host for the worst page.
    pub const READ_WORK: u64 = 250_000_000;
    pub const DRAW_WORK: u64 = 600_000_000;
    /// The samples of one A4 page scanned at 600 dpi in four inks (139 MB, which no page can be shown without going over):
    /// [`cost::STREAMED`] a byte, lent to each picture by its own size and never more than this for a page.
    pub const PICTURE_WORK: u64 = 140_000_000 * cost::STREAMED;

    /// A program with `room` bytes for one document, the largest single block of its heap `block`, on a stack of at least
    /// twice `stack`: three eighths of the room for reading, seven sixteenths for drawing, the rest for what a call hands out.
    pub const fn of_room(room: usize, block: usize, stack: usize) -> Budget {
        let read = room / 8 * 3;
        let draw = room / 16 * 7;
        Budget {
            read: Limits { pixels: 0, work: Self::READ_WORK, mem: read, stack, live: None },
            draw: Limits { pixels: block as u64 / 4, work: Self::DRAW_WORK, mem: draw, stack, live: None },
            pictures: Self::PICTURE_WORK,
            stream: if read / 3 * 2 < block { read / 3 * 2 } else { block },
        }
    }

    /// The most work one page's reading and drawing are given.
    pub const fn page_work(&self) -> u64 {
        self.read.work + self.draw.work + self.pictures
    }

    /// [`Budget::of_room`] in a heap other parts of the program take from too: it is asked again at each allocation.
    pub const fn of_live(room: usize, block: usize, stack: usize, live: Live) -> Budget {
        let mut b = Self::of_room(room, block, stack);
        b.read.live = Some(live);
        b.draw.live = Some(live);
        b
    }

    /// A hosted program, which reads documents of hundreds of megabytes.
    pub const fn for_host() -> Budget {
        let l = Limits { pixels: 1 << 28, work: 8_000_000_000, mem: 2 << 30, stack: 512 << 10, live: None };
        Budget { read: l, draw: l, pictures: 0, stream: crate::MAX_DECODED }
    }
}

/// What each thing costs, in work units of about a nanosecond (`examples/pdfcost.rs`).
pub mod cost {
    /// A token, and each of its bytes.
    pub const TOKEN: u64 = 25;
    pub const BYTE: u64 = 2;
    /// An object put into an array or a dictionary, and one copied.
    pub const NODE: u64 = 60;
    pub const COPY: u64 = 30;
    /// A reference looked up.
    pub const RESOLVE: u64 = 250;
    /// A key compared while looking for another.
    pub const KEY: u64 = 4;
    /// A byte searched for a word.
    pub const FIND: u64 = 3;
    /// Going to a place in the file, and a byte read there: a disk that gives some 250 MB a second.
    pub const SEEK: u64 = 20_000;
    pub const READ: u64 = 4;
    /// A byte of a file read through once for its objects: read, searched for two words, its share of the way there.
    pub const PASSED: u64 = READ + 2 * FIND + 1;
    /// A byte out of a filter, a byte into one, and starting one.
    pub const OUT: u64 = 8;
    pub const IN: u64 = 8;
    pub const STAGE: u64 = 4000;
    /// A byte of a Flate stream nothing came out of: an empty block is ten bits, and pixel_core builds the fixed tables for
    /// each. What did come out pays for the tables of an ordinary block: this much a byte, up to that much.
    pub const QUIET: u64 = 700;
    pub const CREDIT: u64 = 3;
    pub const CREDIT_MOST: u64 = 100_000;
    /// A content operator, and saving the graphics state.
    pub const OP: u64 = 250;
    pub const SAVE: u64 = 400;
    /// Entering a form, a glyph procedure or an annotation.
    pub const FORM: u64 = 2000;
    /// A character code taken to a glyph; a point of its outline; a font's tables read again.
    pub const CODE: u64 = 400;
    pub const POINT: u64 = 40;
    pub const FACE: u64 = 4000;
    /// An image sample taken to RGB.
    pub const SAMPLE: u64 = 10;
    /// A byte of a picture's samples on its way: out of its filter, through its predictor, into a sum.
    pub const STREAMED: u64 = OUT / 2 + 2 * BYTE + GATHER;
    /// A sample, or a run of 24 bits, added to a reduced picture's sums.
    pub const GATHER: u64 = 2;
    /// One evaluation of a function's operator or sample corner.
    pub const EVAL: u64 = 15;
    /// A fax row whatever is in it, a bit read, and building the run tables.
    pub const ROW: u64 = 150;
    pub const BIT: u64 = 10;
    pub const TABLES: u64 = 60_000;
    /// JBIG2: a pixel through the arithmetic coder, and a byte the coder took in (its shifts and its surprises); a pixel of a
    /// refinement; a byte of eight pixels copied; one placed symbol; one segment's contexts and tables.
    pub const PIXEL: u64 = 7;
    pub const CODED: u64 = 90;
    pub const REFINED: u64 = 34;
    pub const PLACE: u64 = 2;
    pub const SYMBOL: u64 = 500;
    pub const SEGMENT: u64 = 40_000;
    /// JPEG 2000: a sample in one coding pass, one taken through a wavelet level, one written out; a code-block, a precinct
    /// of one band, a packet, a block looked at in a packet's header.
    pub const PASS: u64 = 14;
    pub const WAVELET: u64 = 60;
    pub const PLANE: u64 = 10;
    pub const BLOCK: u64 = 60;
    pub const PRECINCT: u64 = 400;
    pub const PACKET: u64 = 150;
    pub const HEADER: u64 = 40;
    /// The mask bytes multiplied under a paint.
    pub const MASK: u64 = 4;
}

/// Bytes an object is counted as: its own size, and what a growing list keeps to spare.
pub const NODE_BYTES: usize = 112;
/// Bytes a cross-reference entry is counted as, the map's own nodes with it.
pub const ENTRY_BYTES: usize = 64;
