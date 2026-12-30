// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): what reading or drawing a PDF may cost, whatever the file says. The caller names a
//! [`Budget`] ([`crate::Document::parse_within`]); the document keeps it and counts with svg_core's one [`Meter`].
//!
//! * [`Budget::read`]: the syntax. Tokens, objects resolved and copied, streams decoded. One call of a public function
//!   (a parse, `pages`, `outlines`, a page's render) has the whole of it; the bytes held are the object cache, the
//!   object streams and whatever is being decoded.
//! * [`Budget::draw`]: one page's drawing. Operators, paths, glyphs, pixels; the canvas, layers, clips and images held.
//! * [`Budget::stream`]: the most bytes one filter stage may produce.
//!
//! A depth is not a bound: a form of ten forms, twelve deep, is 10^12 drawings. So every reference followed is paid for
//! again each time. What does not fit is left out (an object reads as null, a page keeps what was drawn so far, and
//! `Rendered::refused` says "budget"), or the call returns [`crate::Error::TooLarge`]. The file's own bytes are not
//! counted: the caller chose how many to hand in.

pub use svg_core::budget::{Budget as Limits, Kept, Meter, Stop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub read: Limits,
    pub draw: Limits,
    pub stream: usize,
}

impl Budget {
    /// One page in a ring-3 program on the metal: under a second of the bench host for the worst page, and 32 MiB in all:
    /// 12 for reading, 14 for drawing, and three eighths of the reading figure again for a list of pages handed out. The stack
    /// is half of AETHER.ELF's 256 KiB (1 MiB with SR10595).
    pub const PAGE: Budget = Budget {
        read: Limits { work: 250_000_000, mem: 12 << 20, stack: 128 << 10 },
        draw: Limits { work: 430_000_000, mem: 14 << 20, stack: 128 << 10 },
        stream: 8 << 20,
    };
    /// A hosted program, which reads documents of hundreds of megabytes.
    pub const HOSTED: Budget = Budget {
        read: Limits { work: 8_000_000_000, mem: 2 << 30, stack: 512 << 10 },
        draw: Limits { work: 8_000_000_000, mem: 2 << 30, stack: 512 << 10 },
        stream: crate::MAX_DECODED,
    };
    /// What [`crate::Document::parse`] and every function without a budget use: [`Budget::PAGE`] where there is no
    /// operating system underneath, [`Budget::HOSTED`] elsewhere.
    pub const DEFAULT: Budget = if cfg!(target_os = "none") { Budget::PAGE } else { Budget::HOSTED };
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
    /// A byte out of a filter, a byte into one, and starting one.
    pub const OUT: u64 = 8;
    pub const IN: u64 = 8;
    pub const STAGE: u64 = 4000;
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
    /// One evaluation of a function's operator or sample corner.
    pub const EVAL: u64 = 40;
    /// A fax row whatever is in it, a bit read, and building the run tables.
    pub const ROW: u64 = 150;
    pub const BIT: u64 = 10;
    pub const TABLES: u64 = 60_000;
    /// JBIG2: a pixel through the arithmetic coder, one copied, one placed symbol, one segment's contexts and tables.
    pub const PIXEL: u64 = 30;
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
