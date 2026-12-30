// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Facet — shared-core
//!
//! RAWCORE (rmbp-ledger B444) — Facet opens a camera raw (Sony ARW, Canon CR2, Nikon NEF; a plain TIFF by its
//! preview). The decoder
//! is `raw_core` (the `no_std` core lux re-exports on the host), reached through `pixel_core::raw` — the seam;
//! this file only moves bytes from the VFS into it, so the kernel holds no second parser.
//!
//! * FULL ([`develop`], Facet's open): the IFDs are read from the file's head; the raw strip is STREAMED through
//!   `raw_core::RowDecoder::stream` (runs of rows, or — CR2's lossless JPEG, NEF's Huffman coding, RAWCOLOR B724 —
//!   the bit stream in windows, rows handed out in order) into `raw_core::Binner` at the window's integer
//!   scale `k` — one row of samples and one accumulator row are held, never the 24-to-60-megapixel mosaic
//!   (a 48 MiB kernel heap could not). A raw that fits the window (`k == 1`) is demosaiced bilinear whole.
//! * FAST ([`preview`], Quick Look and the wallpaper through `decode_file`): the embedded JPEG, decoded by
//!   pixel_core's JPEG decoder, box-reduced by the viewer's own `reduce_rgba`.
//! * HALF (RAWVIEW, B711 — the one call in [`preview`] when the file carries NO embedded JPEG): the strip streamed
//!   through `raw_core::Binner` at `k = 2 * j` with a `raw_core::WbTone` (the as-shot white balance, RAWCOLOR's colour
//!   matrix when the file or the table names one, a 2.2 gamma) — the half-size demosaic, reduced by `j` only when
//!   the half image is larger than the asked box.
//!
//! Wire: `[facet] raw path=<p> w=<n> h=<n> compression=<1 or 32767> preview=<ok|none> demosaic_ms=<n> k=<n>`;
//! `[raw] fmt=<arw|cr2|nef> mosaic=<w>x<h> bits=<n> matrix=<dng|table|none> demosaic=half ms=<n> coding=<craw|plain|packed|ljpeg|nikon>
//! half=<w>x<h> j=<n> wb=<asshot|sony|none> path=<p>`.
//! `tests rawcore` writes the synthetic ARWs (`raw_core::synth`) to the home, or — a home no fixture may write
//! (QEMU's FAT root) — runs the same legs on the bytes in RAM (UNAFSGROW's `img=ram` leg), opens them all three
//! ways, reads their facts: `:: RAWCORE: preview=ok mosaic=ok half=<w>x<h> store=<home|ram> … cr2=ok nef=ok
//! matrix=ok -> PASS ::` (the CR2/NEF legs on synthetic files in RAM). R80: run only when asked.

use alloc::string::String;
use alloc::vec::Vec;

use super::{budget, fit, over, shown_as, stopped, vfs_why, FacetError, Ihdr, CHUNK};
use crate::fs::pathauth::Actor;
use pixel_core::raw::{map_err, raw_core};

/// The head the IFDs are read from (an ARW's IFD0, SubIFD and EXIF IFD sit in its first few KiB).
const HEAD: u64 = 256 << 10;
/// PIXELSIZE (SR10623): the largest mosaic developed (a full-frame body's is 61 megapixels); it is streamed, so this is time.
const MAX_MOSAIC: u64 = 1 << 26;
/// What raw_core holds beside: its tables and rows, a window of 64 KiB for each slice of a CR2, the VFS's chunk.
const BESIDE: u64 = 3 << 20;

/// Is `path` a TIFF container Facet takes on this path (`II*\0` / `MM\0*`, at most [`super::MAX_FILE`])?
pub fn takes(mt: &Actor, path: &str, size: u64) -> bool {
    size >= 8 && size <= super::MAX_FILE && mt.read(path, 0, 8).map(|h| raw_core::is_tiff(&h)).unwrap_or(false)
}

/// Where a raw's bytes come from: a VFS path, or a buffer already in memory (RAWVIEW M1: `tests rawcore` on a
/// medium no fixture may write).
pub(super) enum Src<'a> {
    /// (The function is its caller's stop flag.)
    Vfs(&'a Actor, &'a str, fn() -> bool),
    Mem(&'a [u8]),
}

impl Src<'_> {
    fn name(&self) -> &str {
        match self {
            Src::Vfs(_, p, _) => p,
            Src::Mem(_) => "ram",
        }
    }
    fn stop(&self) -> fn() -> bool {
        match self {
            Src::Vfs(_, _, s) => *s,
            Src::Mem(_) => || false,
        }
    }
}

fn rd(src: &Src, off: u64, len: usize) -> Result<Vec<u8>, FacetError> {
    let mut out: Vec<u8> = Vec::new();
    if out.try_reserve_exact(len).is_err() {
        return Err(FacetError::OutOfMemory(len));
    }
    let (mt, path) = match src {
        Src::Mem(b) => {
            let s = usize::try_from(off).ok().and_then(|o| b.get(o..o.checked_add(len)?)).ok_or_else(|| FacetError::Vfs(String::from("short-read")))?;
            out.extend_from_slice(s);
            return Ok(out);
        }
        Src::Vfs(mt, path, _) => (*mt, *path),
    };
    while out.len() < len {
        if src.stop()() {
            return Err(stopped());
        }
        let want = core::cmp::min(CHUNK, len - out.len());
        let b = mt.read(path, off + out.len() as u64, want).map_err(|e| FacetError::Vfs(vfs_why(e)))?;
        if b.is_empty() {
            return Err(FacetError::Vfs(String::from("short-read")));
        }
        out.extend_from_slice(&b);
    }
    Ok(out)
}

/// PIXELSIZE (SR10623): `len` bytes of `src` at `at`, read by ranges; the first VFS error is kept for the caller.
struct Part<'a, 'b> {
    src: &'a Src<'b>,
    at: u64,
    len: u64,
    err: core::cell::RefCell<Option<FacetError>>,
}

impl pixel_core::Source for Part<'_, '_> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        match rd(self.src, self.at + at, out.len()) {
            Ok(b) => out.copy_from_slice(&b),
            Err(e) => {
                self.err.borrow_mut().get_or_insert(e);
                return false;
            }
        }
        true
    }
}

/// PIXELSIZE (SR10623): the picture in `len` bytes of `src` at `at`, as pixel_core makes it for a box: no more of the file is
/// held than its format needs.
pub(super) fn show(src: &Src, at: u64, len: u64, bw: usize, bh: usize) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    let p = Part { src, at, len, err: core::cell::RefCell::new(None) };
    match pixel_core::decode_reduced_from(&p, (bw as u32, bh as u32), &budget(src.stop())) {
        Ok(r) => Ok(shown_as(src.name(), r)), // KERNEL-ANIM-ICC (B974): a preview's APP2 through Facet's still path
        Err(e) => Err(p.err.into_inner().unwrap_or(FacetError::Pixel(e))),
    }
}

/// RAWCOLOR (B724): the strip of `src` at `base` as a `raw_core::Source` (strip-relative fetches); the first VFS
/// error is kept for the caller, the core sees `Truncated`.
struct StripSrc<'a, 'b> {
    src: &'a Src<'b>,
    base: u64,
    err: Option<FacetError>,
}

impl raw_core::Source for StripSrc<'_, '_> {
    fn fetch(&mut self, off: u64, len: usize) -> Result<Vec<u8>, raw_core::Error> {
        rd(self.src, self.base + off, len).map_err(|e| {
            if self.err.is_none() {
                self.err = Some(e);
            }
            raw_core::Error::Truncated
        })
    }
}

impl StripSrc<'_, '_> {
    /// A core error, or the VFS error that caused it.
    fn why(&mut self, e: raw_core::Error) -> FacetError {
        self.err.take().unwrap_or(FacetError::Pixel(map_err(e)))
    }
}

fn info_of(src: &Src, size: u64) -> Result<raw_core::RawInfo, FacetError> {
    let head = rd(src, 0, core::cmp::min(size, HEAD) as usize)?;
    raw_core::parse(&head).map_err(|e| FacetError::Pixel(map_err(e)))
}

/// FAST: the embedded JPEG, decoded and box-reduced into `bw x bh`.
pub fn preview(mt: &Actor, path: &str, size: u64, bw: usize, bh: usize, stop: fn() -> bool) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    preview_src(&Src::Vfs(mt, path, stop), size, bw, bh)
}

fn preview_src(src: &Src, size: u64, bw: usize, bh: usize) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    let info = match info_of(src, size) {
        Ok(i) if i.strip.is_some() || i.preview_in(size).is_some() => i,
        _ => return show(src, 0, size, bw, bh), // a plain TIFF
    };
    let Some((o, l)) = info.preview_in(size) else {
        // RAWVIEW (B711): no embedded JPEG — Quick Look shows the half-size develop (white-balanced, gamma 2.2).
        return half_with(src, size, bw, bh, &info);
    };
    // PIXELSIZE (SR10623): one too large even at its smallest is passed over for the half-size develop.
    match show(src, o, l, bw, bh) {
        Err(FacetError::Pixel(e)) if e.is_too_large() && !src.stop()() && info.strip.is_some() => half_with(src, size, bw, bh, &info),
        r => r,
    }
}

/// FULL: the raw strip developed into `bw x bh` (one `[facet] raw` line).
pub fn develop(mt: &Actor, path: &str, size: u64, bw: usize, bh: usize, stop: fn() -> bool) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    develop_src(&Src::Vfs(mt, path, stop), size, bw, bh)
}

fn develop_src(src: &Src, size: u64, bw: usize, bh: usize) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    match info_of(src, size) {
        Ok(info) if info.strip.is_some() => develop_with(src, size, bw, bh, &info),
        _ => preview_src(src, size, bw, bh),
    }
}

/// The decoder of strip `s` (a CR2's geometry read from its strip's head).
fn open_strip(src: &Src, s: &raw_core::Strip) -> Result<raw_core::RowDecoder, FacetError> {
    let mut ss = StripSrc { src, base: s.offset, err: None };
    let d = raw_core::RowDecoder::open(s, &mut ss).map_err(|e| ss.why(e))?;
    if d.width as u64 * d.height as u64 > MAX_MOSAIC {
        return Err(FacetError::Pixel(pixel_core::Error::TooLarge));
    }
    Ok(d)
}

/// Stream mosaic rows `0..rows` of strip `s` through `d` (`raw_core::RowDecoder::stream`: runs of rows, or a bit
/// stream in windows), handing each decoded row to `f` in order — one row of samples held, never the mosaic.
fn stream_rows(src: &Src, s: &raw_core::Strip, d: &raw_core::RowDecoder, rows: usize, f: impl FnMut(usize, &[u16])) -> Result<(), FacetError> {
    let mut ss = StripSrc { src, base: s.offset, err: None };
    d.stream(&mut ss, rows, f).map_err(|e| ss.why(e))
}

/// The scale a `w x h` picture is developed at for the box, `per` bytes held for each pixel of the answer: a box a quarter
/// smaller is tried until `b` bears it (PIXELSIZE SR10623). Its work is charged.
fn scale(w: usize, h: usize, bw: usize, bh: usize, b: &pixel_core::Budget, per: impl Fn(usize) -> u64) -> Result<(usize, usize, usize), FacetError> {
    let (mut bw, mut bh) = (bw, bh);
    loop {
        let (k, ow, oh) = fit(w as u32, h as u32, bw, bh).ok_or(FacetError::NoWindow("fit"))?;
        match b.take((ow * oh) as u64 * per(k)) {
            Ok(()) => return Ok((k, ow, oh)),
            Err(e) if bw < 64 || bh < 64 => return Err(over(e)),
            Err(_) => (bw, bh) = (bw * 3 / 4, bh * 3 / 4),
        }
    }
}

fn pack(rgba: &[u8], n: usize, b: &pixel_core::Budget) -> Result<Vec<u32>, FacetError> {
    let mut px: Vec<u32> = b.empty(n).map_err(over)?;
    px.extend(rgba.chunks_exact(4).take(n).map(|p| 0xFF00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
    Ok(px)
}

/// HALF (RAWVIEW, B711): the half-size demosaic of the strip — each 2x2 CFA cell one RGB, white-balanced, gamma
/// 2.2 — reduced by `j` when the half image exceeds `bw x bh`. The `Ihdr` names the HALF image. One `[raw]` line.
fn half_with(src: &Src, size: u64, bw: usize, bh: usize, info: &raw_core::RawInfo) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    let t0 = crate::arch::ms();
    let px_err = |e: raw_core::Error| FacetError::Pixel(map_err(e));
    let s = info.strip.as_ref().ok_or(px_err(raw_core::Error::NoRaw))?;
    if s.offset.checked_add(s.len).map(|e| e > size).unwrap_or(true) {
        return Err(px_err(raw_core::Error::Truncated));
    }
    let d = open_strip(src, s)?;
    let tone = raw_core::WbTone::with_matrix(s.black, s.white, d.max_code, info.wb.as_ref(), info.matrix.as_ref()).map_err(px_err)?;
    let (hw, hh) = (d.width / 2, d.height / 2);
    let b = budget(src.stop());
    b.spend(pixel_core::cost::raw_rows(d.width as u64, d.height as u64, false)).map_err(over)?;
    b.take(BESIDE).map_err(over)?;
    let (j, ow, oh) = scale(hw, hh, bw, bh, &b, |_| 8)?;
    b.give((ow * oh * 4) as u64); // `pack` takes it
    let k = 2 * j;
    let mut bin = raw_core::Binner::new(k, ow, oh, s.cfa).map_err(px_err)?;
    stream_rows(src, s, &d, oh * k, |y, row| bin.row(y, row, &tone))?;
    let px = pack(&bin.rgba, ow * oh, &b)?;
    let bits = if d.max_code == 0 { s.bits as u32 } else { 16 - d.max_code.leading_zeros() };
    serial_println!(
        "[raw] fmt={} mosaic={}x{} bits={} matrix={} demosaic=half ms={} coding={} half={}x{} j={} wb={} path={}",
        info.fmt.name(), d.width, d.height, bits, raw_core::MatrixSource::name(info.matrix_source), crate::arch::ms().saturating_sub(t0), d.coding(), hw, hh, j,
        raw_core::Wb::name(info.wb.as_ref()), src.name()
    );
    Ok((Ihdr { width: hw as u32, height: hh as u32, depth: 8, colour: 6, interlaced: false }, j, ow, oh, px))
}

fn develop_with(src: &Src, size: u64, bw: usize, bh: usize, info: &raw_core::RawInfo) -> Result<(Ihdr, usize, usize, usize, Vec<u32>), FacetError> {
    let t0 = crate::arch::ms();
    let px_err = |e: raw_core::Error| FacetError::Pixel(map_err(e));
    let s = info.strip.as_ref().ok_or(px_err(raw_core::Error::NoRaw))?;
    if s.offset.checked_add(s.len).map(|e| e > size).unwrap_or(true) {
        return Err(px_err(raw_core::Error::Truncated));
    }
    let d = open_strip(src, s)?;
    let tone = raw_core::Tone::new(s.black, s.white, d.max_code).map_err(px_err)?;
    let (mw, mh) = (d.width as u32, d.height as u32);
    let b = budget(src.stop());
    b.spend(pixel_core::cost::raw_rows(mw as u64, mh as u64, true)).map_err(over)?;
    b.take(BESIDE).map_err(over)?;
    // At its full size the mosaic is held beside the two pictures.
    let (k, ow, oh) = scale(d.width, d.height, bw, bh, &b, |k| if k == 1 { 10 } else { 8 })?;
    b.give((ow * oh * 4) as u64); // `pack` takes it
    let rgba: Vec<u8> = if k == 1 {
        let n = d.width * d.height;
        let mut m: Vec<u16> = Vec::new();
        if m.try_reserve_exact(n).is_err() {
            return Err(FacetError::OutOfMemory(n * 2));
        }
        m.resize(n, 0);
        let w = d.width;
        stream_rows(src, s, &d, d.height, |y, row| m[y * w..(y + 1) * w].copy_from_slice(&row[..w]))?;
        let full = raw_core::bilinear_rgba(&m, d.width, d.height, &s.cfa, &tone).map_err(px_err)?;
        // `fit` drops nothing at k == 1, so the full image is the base.
        full
    } else {
        let mut bin = raw_core::Binner::new(k, ow, oh, s.cfa).map_err(px_err)?;
        // rows past the last full block are dropped, as `fit` says
        stream_rows(src, s, &d, oh * k, |y, row| bin.row(y, row, &tone))?;
        bin.rgba
    };
    let (w, h) = if k == 1 { (mw as usize, mh as usize) } else { (ow, oh) };
    let px = pack(&rgba, w * h, &b)?;
    serial_println!(
        "[facet] raw path={} w={} h={} compression={} preview={} demosaic_ms={} k={}",
        src.name(), mw, mh, s.compression, if info.preview_in(size).is_some() { "ok" } else { "none" }, crate::arch::ms().saturating_sub(t0), k
    );
    Ok((Ihdr { width: mw, height: mh, depth: 8, colour: 6, interlaced: false }, k, w, h, px))
}

// ── `tests rawcore` ─────────────────────────────────────────────────────────────────────────────────

/// `tests rawcore` — three SYNTHETIC ARWs (`raw_core::synth`): A = 64x32 uncompressed 14-bit with its preview;
/// C = a 64x2 cRAW twin; B = 64x32 with NO preview and Sony's as-shot levels (2, 1, 1.5) in an encrypted SR2SubIFD
/// over a grey scene. Written to the home — or, when the home is a medium no fixture may write (QEMU's FAT root,
/// B588), held in RAM and read through the same `Src` (UNAFSGROW's `img=ram` leg): never a SKIP for the medium.
/// Legs: the type (`image/x-sony-arw`, A and B), the container (IFDs, strip), the FAST path (A's preview through
/// pixel_core's JPEG decoder), the FULL path at k=1 and k=2 and C's cRAW, the MOSAIC (every sample of A's 14-bit
/// strip and C's delta blocks against the codes written), the HALF path (Quick Look on B: 32x16, white-balanced
/// grey, R = G = B), and ATTRCOLUMNS's facts (stored on a writable home, computed otherwise). R80: only when asked.
/// RAWCOLOR (B724) legs, on synthetic files in RAM: a 64x32 CR2 with no preview and a sliced lossless-JPEG strip
/// (`[1, 40, 24]`), a 14-bit lossless NEF and a 12-bit NEF through a linearisation curve — each typed
/// (`image/x-canon-cr2`, `image/x-nikon-nef`), its mosaic decoded sample for sample, Quick Look's half path 32x16;
/// the matrix: B takes dcraw's `ILCE-7` row (`matrix=table`, rows summing to 4096, grey kept), a twin carrying a
/// DNG ColorMatrix2 takes it (`matrix=dng`, grey kept).
/// No real camera file is involved: a real raw's first flight is the `[facet] raw` / `[raw]` line on Peter's card.
pub fn selftest() {
    use raw_core::synth::{self, Coding, Opts};
    let mt = crate::shell::vfs_mount_table();
    let home0 = crate::fs::trash::home_base();
    // FIXTURESAFE (SR10275): on the home the raws go in a fresh folder `<home>/RAWTEST` this run makes
    // (fs::fixture::Fx); when that name is taken the fixture reads from RAM instead (`why=folder-exists`), as it does on
    // an unwritable home. Before, <home>/RAWTEST.ARW, RAWTESTC.ARW and RAWTESTB.ARW were unlinked first.
    let mut fx: Option<crate::fs::fixture::Fx> = None;
    let mut why = "home";
    if let Some(k) = crate::fs::vfs::home_unwritable(&mt, &home0) {
        why = if k == "fat" { "home-not-writable(fat)" } else { "home-not-writable" };
    } else {
        match crate::fs::fixture::Fx::open(&mt, &home0, "RAWTEST") {
            Ok(f) => fx = Some(f),
            Err(_) => why = "folder-exists",
        }
    }
    let home = fx.as_ref().map(|f| String::from(f.dir())).unwrap_or(home0);
    let (pa, pc, pb) = (alloc::format!("{}/RAWTEST.ARW", home), alloc::format!("{}/RAWTESTC.ARW", home), alloc::format!("{}/RAWTESTB.ARW", home));
    let (w, h) = (64u32, 32u32);
    let file = synth::arw(w, h, &synth::ramp(w, h), Coding::Plain14);
    let codes: Vec<u16> = (0..64 * 2).map(|i| 200 + (i % 64) as u16).collect();
    let craw = synth::arw(64, 2, &codes, Coding::Craw);
    let lv = [2048u16, 1024, 1024, 1536];
    let bare = synth::arw_with(w, h, &synth::grey(w, h, lv), Coding::Plain14, Opts { preview: false, wb_rggb: Some(lv), ..Opts::default() });
    // M1 (B711): the home when a fixture may write it (QEMUSKIP's one question), else RAM.
    if let Some(f) = fx.as_mut() {
        for (p, b) in [(&pa, &file), (&pc, &craw), (&pb, &bare)] {
            if !f.file_at(&mt, p, b) {
                why = "home-write-refused";
                break;
            }
        }
    }
    if why != "home" {
        if let Some(f) = fx.take() {
            let _ = f.close(&mt);
        }
    }
    let on_home = why == "home";
    let k = Actor::kernel(); // the fixture's own files
    let (sa, sc, sb) = if on_home { (Src::Vfs(&k, &pa, || false), Src::Vfs(&k, &pc, || false), Src::Vfs(&k, &pb, || false)) } else { (Src::Mem(&file), Src::Mem(&craw), Src::Mem(&bare)) };
    let (mime, tsrc) = if on_home {
        let (m, s) = crate::fs::filetype::type_of_in(&mt, &pa);
        (m, s.name())
    } else {
        (String::from(crate::fs::filetype::sniff(&file).unwrap_or("-")), "sniffed")
    };
    let mime_b = crate::fs::filetype::sniff(&bare).unwrap_or("-");
    let size = file.len() as u64;
    let info = raw_core::parse(&file);
    let tiff_ok = info.as_ref().map(|i| i.strip.is_some()).unwrap_or(false);
    let ifds = info.as_ref().map(|i| i.ifds).unwrap_or(0);
    let prev = preview_src(&sa, size, 32, 32).map(|(i, k, ow, oh, _)| (i.width, i.height, k, ow, oh));
    let full = develop_src(&sa, size, 128, 128).map(|(_, k, ow, oh, px)| (k, ow, oh, px.len()));
    let bin = develop_src(&sa, size, 32, 16).map(|(_, k, ow, oh, px)| (k, ow, oh, px.len()));
    let cr = develop_src(&sc, craw.len() as u64, 128, 128).map(|(_, k, ow, oh, _)| (k, ow, oh));
    let j = pixel_core::decode_jpeg_on(synth::PREVIEW_JPEG, crate::allocator::ROOM).map(|i| (i.width, i.height)).ok();
    let preview_ok = matches!((&prev, j), (Ok((pw, ph, ..)), Some((jw, jh))) if *pw == jw && *ph == jh);
    let demosaic_ok = matches!(full, Ok((1, 64, 32, 2048))) && matches!(bin, Ok((2, 32, 16, 512))) && matches!(cr, Ok((1, 64, 2)));
    // M2: the mosaic, sample for sample — A's 14-bit containers and C's 8-bit delta blocks (no curve tag: dcraw's
    // default, `curve[code << 1] >> 2` = 8 * code).
    let decode_all = |f: &[u8]| -> Option<Vec<u16>> {
        let s = raw_core::parse(f).ok()?.strip?;
        let d = raw_core::RowDecoder::new(&s).ok()?;
        d.all(f.get(s.offset as usize..(s.offset + s.len) as usize)?).ok()
    };
    let mosaic_ok = decode_all(&file).as_deref() == Some(&synth::ramp(w, h)[..])
        && decode_all(&craw).map(|m| m.iter().zip(&codes).all(|(&got, &c)| got == c * 8) && m.len() == codes.len()).unwrap_or(false);
    // M3: Quick Look on B (no preview) — the half-size develop, white-balanced: every pixel grey.
    let half = preview_src(&sb, bare.len() as u64, 128, 128).map(|(i, k, ow, oh, px)| {
        let grey = px.iter().all(|&p| (p >> 16) & 0xff == p & 0xff && (p >> 8) & 0xff == p & 0xff);
        (i.width, i.height, k, ow, oh, grey)
    });
    let wb_b = raw_core::parse(&bare).ok().and_then(|i| i.wb);
    // RAWCOLOR (B724): CR2 and NEF in RAM — typed, the mosaic sample for sample, Quick Look's half path.
    let grey_of = |px: &[u32]| px.iter().all(|&p| (p >> 16) & 0xff == p & 0xff && (p >> 8) & 0xff == p & 0xff);
    let cm = synth::ramp_even(64, 32);
    let cr2f = synth::cr2(64, 32, &cm, synth::Cr2Opts { preview: false, slices: Some([1, 40, 24]) });
    let nefl = synth::nef(64, 32, &cm, synth::NefCoding::Lossless14);
    let nefc = synth::nef(64, 32, &cm, synth::NefCoding::Curve12);
    let leg = |f: &[u8], want: &str| -> (bool, String) {
        let typed = crate::fs::filetype::sniff(f) == Some(want);
        let mosaic = decode_all(f).as_deref() == Some(&cm[..]);
        let half = preview_src(&Src::Mem(f), f.len() as u64, 128, 128).map(|(i, k, ow, oh, _)| (i.width, i.height, k, ow, oh));
        let ok = typed && mosaic && matches!(half, Ok((32, 16, 1, 32, 16)));
        (ok, alloc::format!("typed={} mosaic={} half={:?}", typed, mosaic, half.map_err(|e| e.reason())))
    };
    let (cr2_ok, cr2_why) = leg(&cr2f, crate::fs::filetype::IMAGE_CR2);
    let (nefl_ok, nefl_why) = leg(&nefl, crate::fs::filetype::IMAGE_NEF);
    let (nefc_ok, nefc_why) = leg(&nefc, crate::fs::filetype::IMAGE_NEF);
    let nef_ok = nefl_ok && nefc_ok;
    // The matrix: B by the table (half_ok's grey ran through it), a DNG twin by its ColorMatrix2.
    let dngf = synth::arw_with(w, h, &synth::grey(w, h, lv), Coding::Plain14, Opts { preview: false, wb_rggb: Some(lv), color_matrix2: Some([4913, -541, -202, -6130, 13513, 2906, -1564, 2151, 7183]), ..Opts::default() });
    let ib = raw_core::parse(&bare).ok();
    let idng = raw_core::parse(&dngf).ok();
    let rows_q = |m: Option<[[i32; 3]; 3]>| m.map(|m| m.iter().all(|r| r.iter().sum::<i32>() == raw_core::matrix::Q)).unwrap_or(false);
    let dng_half = preview_src(&Src::Mem(&dngf), dngf.len() as u64, 128, 128).map(|(.., px)| grey_of(&px)).unwrap_or(false);
    let src_b = ib.as_ref().and_then(|i| i.matrix_source);
    let src_dng = idng.as_ref().and_then(|i| i.matrix_source);
    let matrix_ok = src_b == Some(raw_core::MatrixSource::Table)
        && rows_q(ib.as_ref().and_then(|i| i.matrix))
        && src_dng == Some(raw_core::MatrixSource::Dng)
        && rows_q(idng.as_ref().and_then(|i| i.matrix))
        && dng_half;
    serial_println!(
        "[rawcore] cr2 {} | nef lossless {} | nef curve {} | matrix b={} dng={} dng_grey={}",
        cr2_why, nefl_why, nefc_why, raw_core::MatrixSource::name(src_b), raw_core::MatrixSource::name(src_dng), dng_half
    );
    let half_ok = matches!(half, Ok((32, 16, 1, 32, 16, true))) && wb_b.map(|x| x.src) == Some(raw_core::WbSource::Sony);
    let (hw, hh) = half.as_ref().map(|t| (t.0, t.1)).unwrap_or((0, 0));
    let r = if on_home { Some(crate::fs::attrfacts::refresh_in(&mt, &pa, true)) } else { None };
    let facts = match r {
        Some(crate::fs::attrfacts::Refresh::Wrote(n)) => n,
        _ => pixel_core::raw::facts(&file).map(|f| f.count()).unwrap_or(0),
    };
    let taken = if on_home { mt.get_attr(&pa, crate::fs::attrfacts::TAKEN, crate::fs::vfs::KERNEL_PRINCIPAL).ok() } else { None };
    let attrs_ok = match r {
        Some(crate::fs::attrfacts::Refresh::Wrote(_)) => taken == Some(crate::fs::vfs::AttrValue::Int(synth::TAKEN_UNIX)),
        Some(crate::fs::attrfacts::Refresh::NoAttrs) | None => true, // a FAT home or RAM: the facts are computed, not stored
        _ => false,
    };
    if let Some(f) = fx.take() {
        let _ = f.close(&mt);
    }
    serial_println!(
        "[rawcore] store={} type={} src={} type_b={} prev={:?} full={:?} bin={:?} craw={:?} half={:?} facts_write={:?}",
        why, mime, tsrc, mime_b, prev.as_ref().map(|p| (p.0, p.1)).map_err(|e| e.reason()), full.map_err(|e| e.reason()), bin.map_err(|e| e.reason()), cr.map_err(|e| e.reason()),
        half.as_ref().map_err(|e| e.reason()), r
    );
    let typed = mime == crate::fs::filetype::IMAGE_ARW && mime_b == crate::fs::filetype::IMAGE_ARW;
    let ok = typed && tiff_ok && ifds == 4 && preview_ok && demosaic_ok && mosaic_ok && half_ok && facts >= 8 && attrs_ok && cr2_ok && nef_ok && matrix_ok;
    let okw = |b: bool| if b { "ok" } else { "fail" };
    serial_println!(
        ":: RAWCORE: preview={} mosaic={} half={}x{} store={} type={} tiff={} ifds={} demosaic={} wb={} facts={} cr2={} nef={} matrix={} -> {} :: source=synthetic(no real camera file yet)",
        okw(preview_ok), okw(mosaic_ok), hw, hh, if on_home { "home" } else { "ram" }, mime,
        okw(tiff_ok), ifds, okw(demosaic_ok), raw_core::Wb::name(wb_b.as_ref()), facts,
        okw(cr2_ok), okw(nef_ok), okw(matrix_ok), if ok { "PASS" } else { "FAIL" }
    );
}
