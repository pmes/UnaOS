// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the image-sequence reels, moved from the kernel's vplay.rs (STRIAKSEQ SR9065, STRIAKSEQSOUND
// SR9103, STRIAKSEQRATE SR9125, STRIAKSEQHOLD SR9176, STRIAKSEQHOLDDECODE SR9188). A reel with no movie file beside the EDL
// is a sequence when `<dir>/<REEL>/` holds frames named `<digits><ext>`; one the EDL gives a pattern (`* UNA SEQPATH`) is
// that pattern's files. The rules (names, rate, holes, the kept set, the decode) are timeline_core's `seq`; which file a
// tick shows and the walk past a bad one are its render core's, so the kernel's copies of those two loops go. An animated
// file shows its first picture, as in the kernel.
//
// A LISTING is served only inside the caller's own home (una-abi `PATH_R_LIST`). Elsewhere the files are found by asking
// for them: the first is numbered 0 or 1, and they run without a gap.
//
// Wire: `:: STRIA: edl reel <R> path=<pattern> codec=seq frames=<n> <w>x<h> ::`, `:: STRIA: edl seq skip reel=<R> frame=<n>
// why=<w> ::` once a file.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use timeline_core::render::{Error, SeqFacts};
use timeline_core::seq::{self, Kept};
use timeline_core::{Source, SourceId, Timebase};

use super::source::{err, OpenErr};
use crate::sys::{list_dir, read_file, stat};
use crate::Line;

/// The most a reel's kept pictures take (the kernel's), when the edit leaves it.
pub const KEPT_BYTES: usize = 16 << 20;
/// At most this many bad files are remembered a reel.
const BAD: usize = 16;
/// The digits a probed name may be padded to.
const WIDTHS: [usize; 8] = [0, 2, 3, 4, 5, 6, 7, 8];

type Stamp = (u64, u64);

/// One sequence reel: its files are `<stem><number at width><suffix>`, numbers `first..=last`.
pub struct Seq {
    pub id: SourceId,
    pub reel: String,
    stem: String,
    width: usize,
    suffix: String,
    first: u64,
    last: u64,
    /// The upright size of the first file.
    pub w: u32,
    pub h: u32,
    rate: seq::Rate,
    hold: bool,
    kept: Kept<Vec<u8>, Stamp>,
    /// Files that would not read or decode, each at the stamp it had.
    bad: Vec<(u64, Option<Stamp>)>,
}

/// A file's stamp: `Err` when it is gone, `None` where the volume keeps no time.
fn stamp(p: &str) -> Result<Option<Stamp>, i64> {
    stat(p.as_bytes()).map(|s| (s.mtime != 0).then_some((s.size, s.mtime)))
}

fn there(p: &str) -> bool {
    stat(p.as_bytes()).is_ok()
}

fn name(stem: &str, width: usize, suffix: &str, n: u64) -> String {
    alloc::format!("{}{:0w$}{}", stem, n, suffix, w = width)
}

/// `<stem>%d<suffix>` or `<stem>%0<w>d<suffix>` taken apart.
fn pattern(p: &str) -> Option<(&str, usize, &str)> {
    let (stem, rest) = p.split_at(p.find('%')?);
    let (w, suffix) = rest[1..].split_at(rest[1..].find('d')?);
    let width = if w.is_empty() { 0 } else { w.parse().ok().filter(|&w| w <= 20)? };
    Some((stem, width, &suffix[1..]))
}

/// The files of `stem`: `(width, suffix, first, last)`. `shape`: the pattern's, else read from the names.
fn find(stem: &str, shape: Option<(usize, String)>) -> Option<(usize, String, u64, u64)> {
    let cut = stem.rfind('/').map_or(0, |i| i + 1);
    let (dir, head) = stem.split_at(cut);
    if let Ok(names) = list_dir(dir.trim_end_matches('/').as_bytes()) {
        let (width, suffix) = shape.or_else(|| seq::dir_shape(names.iter().map(String::as_str)))?;
        let mut ns = names.iter().filter_map(|n| seq::number(head, width, &suffix, n));
        let n0 = ns.next()?;
        let (first, last) = ns.fold((n0, n0), |(a, b), n| (a.min(n), b.max(n)));
        return Some((width, suffix, first, last));
    }
    let at = |w: usize, x: &str| [1u64, 0].into_iter().find(|&n| there(&name(stem, w, x, n)));
    let (width, suffix, first) = match shape {
        Some((w, x)) => {
            let n = at(w, &x)?;
            (w, x, n)
        }
        None => [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".qoi", ".webp"].iter().flat_map(|x| WIDTHS.iter().map(move |&w| (w, *x))).find_map(|(w, x)| at(w, x).map(|n| (w, x.to_string(), n)))?,
    };
    let first = if first == 1 && there(&name(stem, width, &suffix, 0)) { 0 } else { first };
    // the last: doubled past, then halved back
    let (mut lo, mut step) = (first, 1u64);
    while there(&name(stem, width, &suffix, lo + step)) {
        lo += step;
        step *= 2;
    }
    while step > 0 {
        if there(&name(stem, width, &suffix, lo + step)) {
            lo += step;
        }
        step /= 2;
    }
    Some((width, suffix, first, lo))
}

impl Seq {
    /// Open source `s`, whose files lie beside the EDL at `dir`: `Ok(None)` when there is no such folder (the caller's
    /// `reel-missing` stands).
    pub fn open(s: &Source, dir: &str, tb: Timebase) -> Result<Option<Seq>, OpenErr> {
        let refuse = |code: &str, say: String| err(alloc::format!("{} reel={}", code, s.reel), say);
        let (stem, shape) = match &s.seq_path {
            Some(p) => {
                let (stem, w, x) = pattern(p).ok_or_else(|| refuse("seq-refused", alloc::format!("Reel {}: {} is not the name of numbered pictures.", s.reel, p)))?;
                (if stem.starts_with('/') { String::from(stem) } else { alloc::format!("{}/{}", dir, stem) }, Some((w, String::from(x))))
            }
            None => {
                let d = alloc::format!("{}/{}", dir, s.reel);
                if stat(d.as_bytes()).err() != Some(una_abi::EISDIR) {
                    return Ok(None);
                }
                (d + "/", None)
            }
        };
        let Some((width, suffix, first, last)) = find(&stem, shape) else {
            return Err(refuse("seq-refused", alloc::format!("Reel {}: there are no numbered pictures in {}.", s.reel, stem)));
        };
        let fine = || refuse("seq-rate", alloc::format!("The frame rate of reel {} does not fit this edit.", s.reel));
        let rate = seq::rate_tick(seq::source_rate(s), tb).map_err(|()| fine())?;
        let mut q = Seq { id: s.id, reel: s.reel.clone(), stem, width, suffix, first, last, w: 0, h: 0, rate, hold: s.seq_holes, kept: Kept(Vec::new(), 0), bad: Vec::new() };
        if s.duration > q.ticks() {
            return Err(refuse("seq-length", alloc::format!("This edit uses {} frames of reel {}, which has {}.", s.duration, s.reel, q.ticks())));
        }
        let d = q.file(first).read().map_err(|e| refuse(&alloc::format!("seq-read ({})", words(&e)), alloc::format!("Reel {}: its first picture could not be read or shown.", s.reel)))?;
        q.keep(first, &d);
        let (w, h) = (d.w, d.h);
        (q.w, q.h) = (w, h);
        let mut l = Line::new(b":: STRIA: edl reel ");
        l.put(s.reel.as_bytes()).put(b" path=").put(q.path(first).as_bytes()).put(b" codec=seq frames=").dec((last - first + 1) as i64);
        l.put(b" ").dec(w as i64).put(b"x").dec(h as i64).put(b" ::").wire();
        Ok(Some(q))
    }

    fn path(&self, n: u64) -> String {
        name(&self.stem, self.width, &self.suffix, n)
    }

    /// The files it holds.
    pub fn files(&self) -> u64 {
        self.last - self.first + 1
    }

    /// Its length in ticks.
    pub fn ticks(&self) -> i64 {
        seq::ticks(self.files(), self.rate)
    }

    pub fn facts(&self) -> SeqFacts {
        SeqFacts { first: self.first, last: self.last, w: self.w, h: self.h, rate: self.rate, hold: self.hold }
    }

    /// The model's rate and hole policy (an edit, an undo); a rate too fine for the tick was refused by the word.
    pub fn sync(&mut self, s: &Source, tb: Timebase) {
        self.hold = s.seq_holes;
        if let Ok(r) = seq::rate_tick(seq::source_rate(s), tb) {
            self.rate = r;
        }
    }

    /// The bytes its kept pictures may take from here on.
    pub fn cap(&mut self, bytes: usize) {
        self.kept.1 = bytes;
        while !self.kept.0.is_empty() && self.kept.0.iter().map(|e| e.3.len()).sum::<usize>() > bytes {
            self.kept.0.remove(0);
        }
    }

    pub fn exists(&self, n: u64) -> bool {
        there(&self.path(n))
    }

    /// File `n` is known bad, and still what it was.
    pub fn skipped(&self, n: u64) -> bool {
        self.bad.iter().any(|b| b.0 == n && stamp(&self.path(n)) == Ok(b.1))
    }

    /// No file is known bad.
    pub fn forget(&mut self) {
        self.bad.clear();
    }

    /// Remember file `n` as bad: `false` when it already was.
    pub fn skip(&mut self, n: u64, e: &Error) -> bool {
        if self.skipped(n) {
            return false;
        }
        let Ok(st) = stamp(&self.path(n)) else { return false };
        self.bad.retain(|b| b.0 != n);
        if self.bad.len() >= BAD {
            self.bad.remove(0);
        }
        self.bad.push((n, st));
        Line::new(b":: STRIA: edl seq skip reel=").put(self.reel.as_bytes()).put(b" frame=").dec(n as i64).put(b" why=").put(crate::ui::fit(&words(e), 80).as_bytes()).put(b" ::").wire();
        true
    }

    /// File `n`'s kept picture, when the file is unchanged.
    pub fn kept(&mut self, n: u64) -> Option<(u32, u32, Vec<u8>)> {
        self.kept.0.iter().find(|e| e.0 == n)?; // no stat for a picture not held
        let (w, h, px) = self.kept.get(n, stamp(&self.path(n)).ok()?)?;
        Some((w, h, (*px).clone()))
    }

    /// File `n`, to be read.
    pub fn file(&self, n: u64) -> File {
        File { path: self.path(n), suffix: self.suffix.clone() }
    }

    /// File `n`'s picture kept, when there is room for it.
    pub fn keep(&mut self, n: u64, d: &Decoded) {
        if d.rgba.len() <= self.kept.1 {
            self.kept.put(n, d.w, d.h, Arc::new(d.rgba.clone()), d.stamp);
        }
    }
}

/// One file of a sequence, for whoever reads it.
pub struct File {
    path: String,
    suffix: String,
}

/// A file's picture, upright, and its stamp from before it was read.
pub struct Decoded {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    stamp: Option<Stamp>,
}

impl File {
    pub fn read(&self) -> Result<Decoded, Error> {
        let p = &self.path;
        let Ok(stamp) = stamp(p) else { return Err(Error::Demux(alloc::format!("{} is missing", p))) };
        let bytes = read_file(p.as_bytes(), crate::FILE_CAP).map_err(|e| Error::Demux(alloc::format!("{} (code {})", p, e)))?;
        let (fmt, kind) = seq::format(&self.suffix).ok_or_else(|| Error::Decode(alloc::format!("{} is not a picture a sequence takes", p)))?;
        if pixel_core::sniff(&bytes) != Some(fmt) {
            return Err(Error::Decode(alloc::format!("{} is not a {} file", p, kind)));
        }
        let img = seq::decode(&bytes, &picture_room()).map_err(|e| Error::Decode(alloc::format!("{}: {}", p, e)))?;
        drop(bytes);
        Ok(Decoded { w: img.width, h: img.height, rgba: img.rgba, stamp })
    }
}

/// PIXELSIZE (SR10624): what a sequence's picture may take: of the program's room, asked again as it is taken, all but the
/// sound's and the buffers' share. The heap serves a power of two, so half of what is free is the most one buffer finds.
fn picture_room() -> pixel_core::Budget {
    let heap = pixel_core::Heap { free: crate::budget::room, keep: crate::budget::SIDE as u64, cap: una_abi::USER_WINDOW_BYTES as u64 };
    pixel_core::still_on(heap)
}

fn words(e: &Error) -> String {
    match e {
        Error::Demux(s) | Error::Decode(s) => s.clone(),
        e => alloc::format!("{:?}", e),
    }
}
