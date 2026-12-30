// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE SMALL PICTURE OF A FILE (AMBERTHUMBS, LEDGER SR1483; Peter, R144: "images could show thumbnails or maybe better
//! everything hovered over could have something pop up to give user context"). CHARTER: Matrix — shared-core.
//!
//! What a picture, a film and a sound SHOW, made from a file a face reads through a [`ReadAt`], within the face's
//! [`Caps`], cancellable at every read, and kept in a [`Store`] (a memory-only [`Cache`]). Both faces link it: the by-size view's
//! card and cells (usage_core's `Previews` hook, answered by the host worker in Matrix) and, later, the Finder and the
//! UnaOS face. A text's first lines and a folder's words stay usage_core's card's: they are words, not pictures.
//!
//! | kind | shows | read |
//! |---|---|---|
//! | [`Kind::Picture`] | its (first) picture, fitted in the box, never stretched; a JPEG decoded at 1/2, 1/4 or 1/8, the smallest still covering the box; a camera RAW's own preview the same way, developed only when it has none that will do; a phone's HEIC by the small picture stored in it, else tile by tile ([`heif`]) | the head (facts) first, then the file whole, within the caps; of a RAW its preview's bytes only, of a HEIC its boxes and the pictures wanted |
//! | [`Kind::Film`] | its poster ([`poster::rule`], the first picture of the first [`poster::SAMPLES`] samples) and its length | the container's index and up to that many samples, never the file |
//! | [`Kind::Page`] | a PDF's first page, whole and as it is, else nothing ([`page`]) | the cross-reference and what that page needs, within the caps |
//! | [`Kind::Sound`] | a waveform strip of [`Caps::windows`] short windows spread over it ([`strip`]), and its length | the index and the windows, never the file |
//!
//! Anything refused, over a cap, cancelled or unreadable is [`Thumb::Nothing`]: the card says its words and draws no
//! picture, never a broken one. **No clock** (C2): the face's worker owns the deadline and sets the cancel flag; every
//! read through [`read::Counted`] checks it, so work stops within one read of it. **Nothing is written anywhere**: the
//! core reads through the face's source and hands back bytes in memory.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

pub use demux_core::heif::{Item as HeifItem, Nclx};
pub use demux_core::{Packet, ReadAt, ReadFault, Track};
/// The bare-audio byte source a face's [`Host`] hands back (audio_core's, named here so a face need not link audio_core).
pub use audio_core::io::Read as AudioRead;

pub mod about; // MATRIX-CARD-MEDIA (SR1922): what a film or a sound says of itself, beside its picture
pub mod cache;
pub mod heif;
pub mod page;
pub mod picture;
pub mod poster;
pub mod read;
pub mod scale;
pub mod store;
pub mod strip;

pub use cache::Cache;
pub use read::Counted;
pub use store::{Class, Identity, Store};

/// What a file is, for its picture (the face maps its own kinds to these: usage_core's `kind_of` from type_core).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Picture,
    Film,
    Sound,
    /// A document with pages (a PDF): its first.
    Page,
}

/// The caps a face sets (C4: a small machine sets them lower; nothing here is a buried constant but the host default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// The box a picture is fitted into (the card's preview box).
    pub box_w: u32,
    pub box_h: u32,
    /// A picture's pixels at most (width x height), read from its head before the body is read.
    pub max_pixels: u64,
    /// A picture's file at most, read whole only under this.
    pub max_file: u64,
    /// The head a picture's facts are read from.
    pub head: u64,
    /// A film's bytes at most per poster (index and samples), and the largest header element it may read whole.
    pub film_bytes: u64,
    pub film_head: u64,
    /// What is read at most for [`about::about`], of a film or a sound.
    pub about_bytes: u64,
    /// A sound's bytes at most per strip, and its windows.
    pub sound_bytes: u64,
    pub windows: u32,
    /// One window's length in milliseconds.
    pub window_ms: u32,
    /// JPEG-DCT-SCALE (SR1490): a JPEG is decoded at 1/2, 1/4 or 1/8 (pixel_core `decode_draft`), so its caps are its
    /// own: the file at most, the coefficients the decoder may hold (a progressive file keeps them all), and the
    /// SCALED output's pixels at most (the pixel cap judged on what is made, not on the file's size).
    pub jpeg_file: u64,
    pub coef_bytes: u64,
    pub jpeg_out_pixels: u64,
    /// SR2086: the pixels of all the tiles decoded for one phone's photo (each is held to [`Caps::picture_peak`] beside).
    pub tiled_pixels: u64,
    /// THUMB-PDF (SR1642): what a document's streams decode to at most, all together (its images apart), and its page's
    /// content alone.
    pub page_streams: u64,
    pub page_content: u64,
}

impl Caps {
    /// The host default (MEASURE, docs/dev/evidence/wave36-seat/amberthumbs/probe.txt: a 24 Mpx JPEG decodes in 623 ms
    /// here; a 7 GB film's poster reads 90 KB; a 2-hour MP3's 40-window strip reads 1.3 MB).
    pub const HOST: Caps = Caps {
        box_w: 160,
        box_h: 120,
        max_pixels: 1 << 25,
        max_file: 32 << 20,
        head: 256 << 10,
        film_bytes: 16 << 20,
        film_head: 16 << 20,
        about_bytes: 4 << 20,
        sound_bytes: 4 << 20,
        windows: 40,
        window_ms: 250,
        jpeg_file: 64 << 20,
        coef_bytes: 96 << 20,
        jpeg_out_pixels: 1 << 22,
        tiled_pixels: 1 << 30, // five times a phone's 200 million
        page_streams: 48 << 20,
        page_content: 4 << 20,
    };

    /// The most memory one thumbnail holds at once, in bytes (C4): the largest of [`Caps::picture_peak`],
    /// [`Caps::film_peak`], [`Caps::sound_peak`] and [`Caps::page_peak`]. A face that makes one at a time holds this at
    /// most; one that makes several keeps them within it together by [`Host::hold`].
    /// At [`Caps::HOST`]: 2 x 32 MiB + 2 x 128 MiB + 256 KiB + the box, about 320 MiB; a small machine lowers the caps.
    pub fn peak_bytes(&self) -> u64 {
        self.picture_peak().max(self.film_peak()).max(self.sound_peak()).max(self.jpeg_peak()).max(self.page_peak())
    }
    /// A JPEG's (SR1490): its file in hand, its coefficients, the scaled planes (at most four components) and RGBA at
    /// the output cap, the head, the box.
    pub fn jpeg_peak(&self) -> u64 {
        self.jpeg_file
            .saturating_add(self.coef_bytes)
            .saturating_add(self.jpeg_out_pixels.saturating_mul(8))
            .saturating_add(self.head)
            .saturating_add(self.boxed())
    }
    /// A picture's: its file in hand and the decoder's copy of its compressed stream (a PNG's joined IDAT), its decoded
    /// RGBA and the decoder's working copy of the same size (a PNG's filtered rows), the head, the box (measured:
    /// tests/peak.rs holds a picture at the caps under it).
    pub fn picture_peak(&self) -> u64 {
        let frames = self.max_pixels.saturating_mul(4).saturating_mul(2);
        self.max_file.saturating_mul(2).saturating_add(frames).saturating_add(self.head).saturating_add(self.boxed())
    }
    /// A document's (SR1642; what is read of a larger one, SR1683): an image in it takes the thumbnail no further than [`Caps::picture_peak`]; without one, what
    /// [`Caps::page_beside`] says of a file at its cap.
    pub fn page_peak(&self) -> u64 {
        self.page_beside(self.max_file).max(self.picture_peak())
    }
    /// What the making of a `len`-byte document's page holds beside its images: the file and pdf_core's copy of it, what
    /// its streams decode to, the page as drawn and its masks and layers.
    pub fn page_beside(&self, len: u64) -> u64 {
        len.saturating_mul(2).saturating_add(self.page_streams).saturating_add(self.boxed() * (page::OVER * page::OVER) as u64 * 4)
    }
    /// A film's: the bytes read and two decoded frames at the pixel cap, the box.
    pub fn film_peak(&self) -> u64 {
        self.film_bytes.saturating_add(self.max_pixels.saturating_mul(4).saturating_mul(2)).saturating_add(self.boxed())
    }
    /// A sound's: the bytes read, held (a small one is sought in memory, SR1614) and in the decoder's hands, and one
    /// window's samples (at most [`strip::MAX_CHANNELS`] channels of f32 at [`strip::MAX_RATE`]).
    pub fn sound_peak(&self) -> u64 {
        self.sound_bytes.saturating_mul(2).saturating_add(strip::MAX_RATE as u64 * strip::MAX_CHANNELS as u64 * 4 * self.window_ms as u64 / 1000)
    }
    fn boxed(&self) -> u64 {
        self.box_w as u64 * self.box_h as u64 * 4
    }
}

/// Why there is no picture (for the tests and the face's log; the card shows nothing for any of them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The face cancelled it (the pointer left, the view changed, the deadline passed).
    Cancelled,
    /// It would read more than its cap.
    OverBudget,
    /// Its picture is larger than the pixel cap, or its file than the file cap.
    TooLarge,
    /// The bytes are not a picture, a film or a sound this core reads, or they stop short.
    Unreadable,
    /// A film with no picture in reach, a sound with no way to seek.
    NoPicture,
}

/// A small picture, straight RGBA, top row first, `w * h * 4` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// What a file shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thumb {
    /// A picture, or a film's poster with the film's length. `of`: the size, as it is shown (upright, cropped), of the
    /// picture or the film it was made from (CARD-SIZE, LEDGER SR1785); None for a page, or where it is not known.
    Still { pic: Rgba, length_ns: Option<u64>, of: Option<(u32, u32)> },
    /// THUMB-HEIC (LEDGER SR1680): a photo by the small picture its camera stored beside it, which can be older than an
    /// edited photo; nothing replaces it, and the card says what it is. `of`: the photo's own size, as above.
    Stored { pic: Rgba, of: Option<(u32, u32)> },
    /// A sound's strip (one height 0..=255 per window) and its length. `window_us`: how long a stretch of the sound each height was drawn of, in
    /// microseconds: [`Caps::window_ms`], or less where the sound is faster than [`strip::MAX_RATE`] (LEDGER SR2115).
    Strip { peaks: Vec<u8>, length_ns: Option<u64>, window_us: u32 },
    /// A sound's length only (no way to seek into it within the cap).
    Length(u64),
    /// No picture: the card's words only.
    Nothing(Why),
}

impl Thumb {
    /// The bytes it holds (the cache's measure).
    pub fn bytes(&self) -> usize {
        match self {
            Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => pic.rgba.len(),
            Thumb::Strip { peaks, .. } => peaks.len(),
            _ => 0,
        }
    }
}

/// A film's first-picture decoder for one track (the host's registry, or the kernel's): the kernel Player's `Pic`.
pub trait FirstPicture {
    /// The picture this packet completes, if any; an error ends the search (the poster rule's own).
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()>;
    /// THUMB-HEVC-SPEED (SR1684): the picture it has decoded and holds back until later ones could no longer come before
    /// it, given up now; nothing is decoded after it. None: it holds none.
    fn held(&mut self) -> Option<Rgba> {
        None
    }
}

/// Font files a face hands [`Host::faces`]: upright regular ones, TrueType or OpenType, each optional.
#[derive(Clone, Default)]
pub struct Faces {
    pub sans: Option<Arc<[u8]>>,
    pub mono: Option<Arc<[u8]>>,
    /// Without one, `sans` stands for it.
    pub serif: Option<Arc<[u8]>>,
}

/// What the face supplies: its decoders and its bare-audio reader (the host's ONE `file_at::Reader`).
pub trait Host {
    /// A decoder for this video track (None: no decoder for its codec).
    fn video(&mut self, track: &Track) -> Option<Box<dyn FirstPicture>>;
    /// THUMB-HEIC (SR1680): one coded picture of a phone's photo (`item`, HEVC or AV1, `data` its bytes) as it is stored,
    /// its transforms not applied; `colour` is the photo's own where the item says none. None: no decoder, or refused.
    fn still(&mut self, _item: &HeifItem, _colour: Option<Nclx>, _data: &[u8]) -> Option<Rgba> {
        None
    }
    /// HEIF-STREAM-COLOUR (LEDGER SR1834): the primaries and the transfer (H.273) the coded picture `data` of `item` states in its
    /// own headers; None: none, or no reader.
    fn colours(&mut self, _item: &HeifItem, _data: &[u8]) -> Option<(u16, u16)> {
        None
    }
    /// THUMB-FIRST-SCREEN (SR1608): what is being made will hold at most `bytes` at once, said before they are taken
    /// (until then it holds its head, [`Caps::head`]). Said again when that changes: the new figure replaces the last,
    /// whose bytes are gone by then. A face that makes several at a time waits here until its one budget has room; a
    /// face that makes one at a time need do nothing.
    fn hold(&mut self, _bytes: u64) {}
    /// THUMB-PDF (SR1642): the faces a page's text is drawn with where the file leaves its fonts out (none: such a page
    /// shows its kind's icon).
    fn faces(&mut self) -> Faces {
        Faces::default()
    }
    /// A bare audio file's byte source over `src` (MP3 / FLAC / WAV / Ogg / AIFF / ADTS), reading only through it.
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn AudioRead>;
}

/// THUMB-EXIF-SMALL (SR1609): what `src` can show AT ONCE, from its first bytes alone, until [`make`]'s real picture
/// replaces it (it always must: a camera's own small picture can be older than the photo). Only a photo's embedded
/// picture that covers `at_least` as it will be shown; None costs one read of the head, which `make` reads too. It is a
/// [`Thumb::Still`] whose `of` is the PHOTO's size, the one `make` will say (CARD-SIZE-QUICK, LEDGER SR1825).
pub fn quick(kind: Kind, src: Arc<dyn ReadAt>, caps: &Caps, at_least: (u32, u32), cancel: &Arc<AtomicBool>) -> Option<Thumb> {
    match kind {
        Kind::Picture => picture::glance(src, caps, at_least, cancel, false).first,
        _ => None,
    }
}

/// What a file's head says at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    /// A picture's size as it is shown (upright, cropped): [`make`]'s `of`, before it is made. A film's lies in its index
    /// and is not said.
    pub size: Option<(u32, u32)>,
    /// [`quick`]'s first picture.
    pub first: Option<Thumb>,
}

/// THUMB-GLANCE (LEDGER SR1831): [`quick`], and the picture's size beside it, from the same one read of the head (an HEIF's
/// boxes): a face leaves a place of the picture's own shape before there is a picture.
pub fn glance(kind: Kind, src: Arc<dyn ReadAt>, caps: &Caps, at_least: (u32, u32), cancel: &Arc<AtomicBool>) -> Glance {
    match kind {
        Kind::Picture => picture::glance(src, caps, at_least, cancel, true),
        _ => Glance::default(),
    }
}

/// THE choice: what `kind` shows for the file `src`, within `caps`, stopping within one read of `cancel`. What it answers after `cancel`
/// was set may be less than there is (a dark film's first picture, SR1860): a face keeps it only if its own time limit set it.
pub fn make(kind: Kind, src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Thumb {
    match kind {
        Kind::Picture => picture::make(src, caps, cancel, host),
        Kind::Film => poster::make(src, caps, cancel, host),
        Kind::Sound => strip::make(src, caps, cancel, host),
        Kind::Page => page::make(src, caps, cancel, host),
    }
}
