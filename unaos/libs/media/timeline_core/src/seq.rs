// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: STRIAKSEQ (LEDGER SR9065) — the image-sequence reel's rules, ONE copy both faces call: the frame formats
//! ([`format`]), the numbered file name ([`number`]), the Player's reel-directory shape ([`dir_shape`]) and the upright
//! decode ([`decode`]). Stria's loader (`stria::nle::Sources::add_sequence`, `seq_frame`) and the kernel Player's EDL mode
//! (`video/vplay.rs` `seq_open` / `seq_frame`) read a sequence through these alone. Pure: no I/O, no lock.

use alloc::format;
use alloc::string::String;

/// The ONE table of sequence frame formats (STRIASEQMORE SR978's, moved): the suffix (case-insensitive) names the pixel_core
/// format its files must sniff as, and that format's name for a refusal (`not a <NAME> header`). `None`: not a sequence
/// format (TIFF / raw, SVG and everything else are refused at the suffix).
pub fn format(suffix: &str) -> Option<(pixel_core::Format, &'static str)> {
    use pixel_core::Format;
    let s = suffix.to_ascii_lowercase();
    [(".png", Format::Png, "PNG"), (".jpg", Format::Jpeg, "JPEG"), (".jpeg", Format::Jpeg, "JPEG"), (".gif", Format::Gif, "GIF"), (".bmp", Format::Bmp, "BMP"), (".qoi", Format::Qoi, "QOI"), (".webp", Format::WebP, "WebP")]
        .into_iter()
        .find(|e| s.ends_with(e.0))
        .map(|e| (e.1, e.2))
}

/// The file number a directory entry `name` carries under a sequence pattern `<stem>%0<width>d<suffix>` (width 0: `%d`):
/// `name` is `stem`, digits only, `suffix`, and the digits are the number written at that width (`0007` at width 4, `7` at
/// width 0; `007` at width 4 is no member). `None` for any other name (STRIAIMPORTIMAGESEQUENCE SR888's scan rule, moved).
pub fn number(stem: &str, width: usize, suffix: &str, name: &str) -> Option<u64> {
    let mid = name.strip_prefix(stem)?.strip_suffix(suffix)?;
    if mid.is_empty() || !mid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = mid.parse::<u64>().ok()?;
    (format!("{n:0width$}") == mid).then_some(n)
}

/// The kernel Player's reel DIRECTORY (`<dir>/<REEL>/`, frames named `<digits><ext>`, no stem): `(width, suffix)` read from
/// the name that sorts first among those that are digits followed by a [`format`] suffix. The suffix is kept as spelt
/// (FAT's `.PNG`); the width is the digit count when the digits start with `0` and are two or more, else 0 (`%d`). The
/// members are then the names [`number`] takes with stem `""`. `None`: no such name.
pub fn dir_shape<'a>(names: impl Iterator<Item = &'a str>) -> Option<(usize, String)> {
    let first = names
        .filter(|n| {
            let d = n.bytes().take_while(u8::is_ascii_digit).count();
            let ext = &n[d..];
            d > 0 && ext.len() > 1 && ext.starts_with('.') && !ext[1..].contains('.') && format(ext).is_some()
        })
        .min()?;
    let d = first.bytes().take_while(u8::is_ascii_digit).count();
    let width = if d > 1 && first.starts_with('0') { d } else { 0 };
    Some((width, String::from(&first[d..])))
}

/// What a caller of [`decode`] states.
pub use pixel_core::Budget;

/// A sequence file's picture: pixel_core's sniffing decode, turned upright by its EXIF orientation (STRIASEQTHREE SR9022's
/// rule, moved): a 5..=8 orientation swaps width and height.
/// An animated file is its first picture. The caller states its room.
pub fn decode(bytes: &[u8], budget: &Budget) -> Result<pixel_core::Image, pixel_core::Error> {
    upright(pixel_core::decode_first_frame_within(bytes, budget)?)
}

/// [`decode`] with every picture of an animated file (STRIASEQRATEEDL SR9053: a sequence slower than the project shows them in
/// turn), all of them within `budget`.
pub fn decode_frames(bytes: &[u8], budget: &Budget) -> Result<pixel_core::Image, pixel_core::Error> {
    upright(pixel_core::decode_within(bytes, budget)?)
}

fn upright(mut img: pixel_core::Image) -> Result<pixel_core::Image, pixel_core::Error> {
    img.apply_orientation();
    Ok(img)
}

// ---- STRIAKSEQSOUND (LEDGER SR9103): the kept-frame set (named tail block) ----
// STRIASEQTHREE (SR9022)'s kept set, moved here so Stria's sequence reels (`stria::nle::SeqKept`, one per reel behind its
// Mutex) and the kernel Player (`video/vplay.rs` `SEQ_KEPT`, one per reel directory) keep frames by ONE rule. Pure: the
// caller owns the lock and takes the stamp (a stat) before a `get` or a `put`, never under the lock.

use alloc::sync::Arc;
use alloc::vec::Vec;

/// At most this many kept frames per reel (a short scrub back and forth reads no file).
pub const KEPT: usize = 8;
/// Stria's byte cap per reel (the newest frame is kept whatever its size); the Player passes its own, smaller cap.
pub const KEPT_BYTES: usize = 128 * 1024 * 1024;

/// The bytes a kept picture holds: RGBA `Vec<u8>` (Stria) or 0RGB `Vec<u32>` (the Player).
pub trait KeptBytes {
    fn kept_bytes(&self) -> usize;
}

impl KeptBytes for Vec<u8> {
    fn kept_bytes(&self) -> usize {
        self.len()
    }
}

impl KeptBytes for Vec<u32> {
    fn kept_bytes(&self) -> usize {
        self.len() * 4
    }
}

/// A reel's kept frames `(file number, w, h, picture, stamp)`, least recently used first, and the byte cap (`.1`). The
/// stamp is the caller's (Stria: length and modified time; the Player: size and mtime): a frame is served only while the
/// file's stamp is still the one it was kept with.
pub struct Kept<P, S>(pub Vec<(u64, u32, u32, Arc<P>, Option<S>)>, pub usize);

impl<P, S> Default for Kept<P, S> {
    fn default() -> Self {
        Kept(Vec::new(), KEPT_BYTES)
    }
}

impl<P: KeptBytes, S: PartialEq> Kept<P, S> {
    /// File number `n`'s kept frame when its stamp is `st` (taken just before); a hit moves to the back, a kept frame whose
    /// file changed or is gone (`st` None) is dropped and not served.
    pub fn get(&mut self, n: u64, st: Option<S>) -> Option<(u32, u32, Arc<P>)> {
        let i = self.0.iter().position(|e| e.0 == n)?;
        let e = self.0.remove(i);
        if st.is_none() || e.4 != st {
            return None;
        }
        let out = (e.1, e.2, e.3.clone());
        self.0.push(e);
        Some(out)
    }
    /// Keep file number `n`'s frame (replacing an older copy of it) at the back, then drop from the front while more than
    /// [`KEPT`] frames or more than `.1` bytes are kept, the newest always staying. A frame with no stamp is not kept (it
    /// would never be served).
    pub fn put(&mut self, n: u64, w: u32, h: u32, px: Arc<P>, stamp: Option<S>) {
        self.0.retain(|e| e.0 != n);
        if stamp.is_none() {
            return;
        }
        self.0.push((n, w, h, px, stamp));
        while self.0.len() > 1 && (self.0.len() > KEPT || self.0.iter().map(|e| e.3.kept_bytes()).sum::<usize>() > self.1) {
            self.0.remove(0);
        }
    }
}

// ---- STRIAKSEQRATE (LEDGER SR9125): the sequence rate (named tail block) ----
// A sequence reel's rate in frames a second `(n, d)` (STRIASEQRATEEDL SR9053's `Source::seq_rate`, `* UNA SEQRATE`) folded on
// the timeline's tick, and the two rules that read it: how many ticks a run of files lasts, and which file a tick shows.
// Stria's `Seq::ticks` / `Seq::file_at` / `seq_rate_tick` (STRIASEQREPORT SR943, STRIASEQMORE SR978) moved here, ONE copy the
// kernel Player's `SeqReel` calls too. Pure: no I/O, no lock.

/// A sequence rate on the timeline's tick: `(n, tick num, tick den * d, d)` for `n / d` frames a second (R = n over a tick of
/// `num / (den * d)` seconds); `None` = one file per tick (the default).
pub type Rate = Option<(u64, u64, u64, u64)>;

/// The document's sequence rate of source `s` (`None`: unset, one file per tick).
pub fn source_rate(s: &crate::Source) -> Option<(u64, u64)> {
    s.seq_rate
}

/// The rate `(n, d)` against the timeline's tick `tb` as [`Rate`]; `Err` when `tb.den * d` overflows.
pub fn rate_tick(rate: Option<(u64, u64)>, tb: crate::Timebase) -> Result<Rate, ()> {
    let Some((n, d)) = rate else { return Ok(None) };
    let den = tb.den.max(1).checked_mul(d).ok_or(())?;
    Ok(Some((n, tb.num.max(1), den, d)))
}

/// The ticks `count` files last: `count` at one file per tick, else ceil(count * den / (R * num)), exact.
pub fn ticks(count: u64, rate: Rate) -> i64 {
    let Some((r, num, den, _)) = rate else { return count as i64 };
    let per = (r as i128 * num as i128).max(1);
    ((count as i128 * den as i128 + per - 1) / per) as i64
}

/// The file number shown at source tick `k` of a run starting at file `first`: `first + k` at one file per tick, else
/// `first + floor(k * R * num / den)`, exact (`None` on overflow).
pub fn file_at(first: u64, k: u64, rate: Rate) -> Option<u64> {
    let Some((r, num, den, _)) = rate else { return first.checked_add(k) };
    let off = k as u128 * r as u128 * num as u128 / den.max(1) as u128;
    first.checked_add(u64::try_from(off).ok()?)
}

/// STRIARENDER (LEDGER SR1359): the canvas of file `n` an animated sequence file shows at source tick `k` of a reel starting
/// at file `first`: `k` minus the file's first tick (`ticks(n - first)`, the inverse of [`file_at`]); 0 at one file per tick.
/// Moved from Stria's `Seq::frame_in`, the render core's pick (both faces).
pub fn frame_in(first: u64, k: i64, n: u64, rate: Rate) -> usize {
    usize::try_from(k.saturating_sub(ticks(n.saturating_sub(first), rate))).unwrap_or(0)
}

// ---- STRIAKSEQRATEFACE (LEDGER SR9151): the rate word's rule (named tail block) ----
// The `seqrate` word's ladder, its next-above pick and the reel's length at the new rate (STRIASEQFACE SR9088's, moved from
// Stria's `Sources::seq_rerate`): ONE rule the host face's `seqrate` / `@` and the kernel Player's `@` key call; both commit
// what it returns through `EditorState::set_seq_rate`. The host keeps its parser, its open rate and its doc-rate refusal.
// Pure: no I/O, no lock.

/// The rates (frames a second) the bare word steps through.
pub const LADDER: [u64; 7] = [12, 15, 24, 25, 30, 50, 60];

/// The next [`LADDER`] rate above `cur` (`(n, d)` frames a second), wrapping to the first.
pub fn next_rate(cur: (u64, u64)) -> (u64, u64) {
    LADDER.iter().find(|&&f| f as u128 * cur.1 as u128 > cur.0 as u128).map_or((LADDER[0], 1), |&f| (f, 1))
}

/// The word on a reel of `files` files now playing at `now` (`None`: one file a tick, the timeline's rate): `want`, else
/// [`next_rate`] above it. `Ok(None)` when the reel already plays at that rate, else `Ok(Some((rate, ticks)))` the rate and
/// the reel's length at it on `tb`; `Err` when the rate is too fine for the tick ([`rate_tick`]).
pub fn rerate(now: Option<(u64, u64)>, want: Option<(u64, u64)>, files: u64, tb: crate::Timebase) -> Result<Option<((u64, u64), i64)>, ()> {
    let cur = now.unwrap_or((tb.den.max(1), tb.num.max(1)));
    let want = want.unwrap_or_else(|| next_rate(cur));
    if now == Some(want) {
        return Ok(None);
    }
    Ok(Some((want, ticks(files, rate_tick(Some(want), tb)?))))
}

// ---- STRIAKSEQHOLD (LEDGER SR9176): the hole pick (named tail block) ----
// Which file a sequence reel shows for file number `n` under its hole policy (STRIASEQHOLES SR9137 / STRIASEQHOLESMORE
// SR9159's walk, lifted): ONE rule the kernel Player's `seq_frame` calls with its stat probe and Stria's `Seq::present` calls
// too (STRIASEQHOLESLIFT SR9875). Pure: no I/O, no lock; the caller's `present` probes.

/// The file number shown for `n` of a reel holding numbers `first..=last`: refuse (`!hold`) is `n` itself, `present` never
/// called; hold is `n` when present, else the nearest present at or below `n` (down to `first`), else the nearest present
/// above it (up to `last`), else `n` (the caller's read refuses it by name).
pub fn hold_pick(n: u64, first: u64, last: u64, hold: bool, mut present: impl FnMut(u64) -> bool) -> u64 {
    if !hold {
        return n;
    }
    (first..=n).rev().chain(n.saturating_add(1)..=last).find(|&m| present(m)).unwrap_or(n)
}

// ---- STRIAKSEQHOLDDECODE (LEDGER SR9188): the walk-on after a bad file (named tail block) ----
// Under hold a present file that will not read or decode is a hole too (STRIASEQHOLESMORE SR9159's retry, lifted): after
// each failure the caller records the file in its own `bad` set and asks again; the next try is [`hold_pick`] over files
// present and not bad, bounded by [`HOLD_TRIES`] failures, then give up (the caller refuses its last failure by name). ONE
// rule the kernel Player's `seq_frame` loops on and Stria's `seq_frame_hold` calls too (STRIASEQHOLESLIFT SR9875). Pure.

/// At most this many unreadable files one frame pick walks past before it refuses (Stria's `SEQ_HOLD_TRIES`).
pub const HOLD_TRIES: usize = 8;

/// The file number to try for `n` of a reel holding `first..=last` after `tries` read / decode failures, each recorded by the
/// caller in its `bad` set: the first try (`tries == 0`) is [`hold_pick`] over files `present` and not `bad` (refuse: `n`);
/// after a failure `None` (give up, refuse the last failure by name) under refuse, past [`HOLD_TRIES`], or when the pick
/// lands on a bad number (nothing usable left); else that pick. `Some(n)` of a missing `n` is the caller's missing refusal.
pub fn hold_next(n: u64, first: u64, last: u64, hold: bool, tries: usize, mut present: impl FnMut(u64) -> bool, mut bad: impl FnMut(u64) -> bool) -> Option<u64> {
    if tries > 0 && (!hold || tries > HOLD_TRIES) {
        return None;
    }
    let m = hold_pick(n, first, last, hold, |m| !bad(m) && present(m));
    if tries > 0 && bad(m) { None } else { Some(m) }
}

// ---- STRIASEQFACEDIALOGSCAN (LEDGER SR10014): the folder's numbered runs (named tail block) ----
// SR9961's row owed offering the folder's numbered runs (NLE-SEQ-FACE-DIALOG-SCAN). [`dir_shape`] reads only the stemless
// Player shape, so the stem-ful rule is built ON it and on [`number`], never a second shape rule. Pure and `alloc`-only (no
// std): this module is linked into the kernel build of timeline_core, though the kernel never calls `dir_runs`.

/// STRIASEQFACEDIALOGSCAN (SR10014): a directory entry's run key `(stem, suffix)`: the suffix is the last `.`-suffix,
/// spelt as is, that [`format`] takes; before it a non-empty digit run; the stem is what precedes the digits (may be
/// empty). `None`: no such name (no suffix, a suffix no format takes, no digits before it).
fn run_key(name: &str) -> Option<(&str, &str)> {
    let dot = name.rfind('.')?;
    let (head, ext) = name.split_at(dot);
    if ext.len() < 2 || format(ext).is_none() {
        return None;
    }
    let d = head.bytes().rev().take_while(u8::is_ascii_digit).count();
    (d > 0).then(|| (&head[..head.len() - d], ext))
}

/// STRIASEQFACEDIALOGSCAN (SR10014): the numbered runs among a directory's entry `names`, as `(stem, width, suffix, files)`
/// in byte order of the stem, then the suffix as spelt (the largest run is NOT first). Per run key ([`run_key`]) the width
/// and suffix are [`dir_shape`]'s over the names holding that stem and ending in that suffix, the stem stripped; `files`
/// counts the names [`number`] takes under `(stem, width, suffix)`. Empty: no run.
pub fn dir_runs(names: &[&str]) -> alloc::vec::Vec<(String, usize, String, u64)> {
    let mut keys: alloc::vec::Vec<(&str, &str)> = names.iter().filter_map(|n| run_key(n)).collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .filter_map(|(stem, ext)| {
            let (width, suffix) = dir_shape(names.iter().filter_map(|n| n.strip_prefix(stem)).filter(|r| r.ends_with(ext)))?;
            let files = names.iter().filter(|n| number(stem, width, &suffix, n).is_some()).count() as u64;
            Some((String::from(stem), width, suffix, files))
        })
        .collect()
}
