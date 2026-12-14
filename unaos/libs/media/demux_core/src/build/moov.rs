// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-STREAM-TABLE (LEDGER SR1396): the ONE `moov` writer. The one-shot [`super::mp4_with`] / `mp4_fragmented` and the
//! streamed [`super::Mp4Stream::finish`] write their `moov` through it, from one [`Table`] per track, into an [`Out`]:
//! - `Vec<u8>`: the one-shot, the moov in memory as before;
//! - [`Count`]: the one-shot's moov length (the chunk offsets follow it), nothing kept;
//! - [`SinkOut`]: the stream's finish, the moov written straight to the file's end through one 64 KiB buffer.
//!
//! Each container box writes a placeholder size, its children, then its size: inside the buffer while its header is
//! still there, else one `Sink::write_at` below the file's end (the same kind of write as the mdat size's patch every
//! sink already takes). The bytes are the ones the writer wrote when each box was a `Vec` copied into its parent
//! (`tests/moov_bytes.rs`, pinned before the move).

use super::table::Table;
use super::{bx, entry_btrt, entry_colour, fbx, Mp4Extras, Mp4Options, Put, Sink, TrackSpec};
use crate::TrackKind;
use alloc::vec::Vec;

/// Where the moov goes.
pub(crate) trait Out {
    type E;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E>;
    /// The position the next byte goes to.
    fn at(&self) -> u64;
    /// Rewrite the 4 bytes at `at` (a box size), `at` below [`Out::at`].
    fn patch(&mut self, at: u64, b: [u8; 4]) -> Result<(), Self::E>;
}

impl Out for Vec<u8> {
    type E = core::convert::Infallible;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E> {
        self.extend_from_slice(b);
        Ok(())
    }
    fn at(&self) -> u64 {
        self.len() as u64
    }
    fn patch(&mut self, at: u64, b: [u8; 4]) -> Result<(), Self::E> {
        self[at as usize..at as usize + 4].copy_from_slice(&b);
        Ok(())
    }
}

/// The bytes a moov would take, none kept.
pub(crate) struct Count(pub u64);

impl Out for Count {
    type E = core::convert::Infallible;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E> {
        self.0 += b.len() as u64;
        Ok(())
    }
    fn at(&self) -> u64 {
        self.0
    }
    fn patch(&mut self, _: u64, _: [u8; 4]) -> Result<(), Self::E> {
        Ok(())
    }
}

/// The buffer [`SinkOut`] holds.
pub const SINK_BUF: usize = 64 * 1024;

/// The moov written to a [`Sink`] from `at` on: bytes gather in one [`SINK_BUF`] buffer, flushed whole when the next put
/// would overflow it (a put of [`SINK_BUF`] or more goes straight to the sink); a size whose header has left the buffer is
/// one `write_at` back. `patches` counts those.
pub(crate) struct SinkOut<'a, S: Sink> {
    sink: &'a mut S,
    /// The file offset of `buf[0]`.
    base: u64,
    buf: Vec<u8>,
    pub(crate) patches: u32,
    /// The furthest a patch reached back from the end written so far.
    pub(crate) reach: u64,
}

impl<'a, S: Sink> SinkOut<'a, S> {
    pub(crate) fn new(sink: &'a mut S, at: u64) -> Self {
        SinkOut { sink, base: at, buf: Vec::with_capacity(SINK_BUF), patches: 0, reach: 0 }
    }

    pub(crate) fn flush(&mut self) -> Result<(), S::Error> {
        if !self.buf.is_empty() {
            self.sink.write_at(self.base, &self.buf)?;
            self.base += self.buf.len() as u64;
            self.buf.clear();
        }
        Ok(())
    }
}

impl<S: Sink> Out for SinkOut<'_, S> {
    type E = S::Error;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E> {
        if self.buf.len() + b.len() > SINK_BUF {
            self.flush()?;
        }
        if b.len() >= SINK_BUF {
            self.sink.write_at(self.base, b)?;
            self.base += b.len() as u64;
        } else {
            self.buf.extend_from_slice(b);
        }
        Ok(())
    }
    fn at(&self) -> u64 {
        self.base + self.buf.len() as u64
    }
    fn patch(&mut self, at: u64, b: [u8; 4]) -> Result<(), Self::E> {
        if at >= self.base {
            let o = (at - self.base) as usize;
            self.buf[o..o + 4].copy_from_slice(&b);
            Ok(())
        } else {
            self.patches += 1;
            self.reach = self.reach.max(self.base - at);
            self.sink.write_at(at, &b)
        }
    }
}

/// Open box `kind`: its header with a 0 size; the header's position for [`close`].
pub(crate) fn open<O: Out>(o: &mut O, kind: &[u8; 4]) -> Result<u64, O::E> {
    let at = o.at();
    let mut h = [0u8; 8];
    h[4..].copy_from_slice(kind);
    o.put(&h)?;
    Ok(at)
}

/// Open full box `kind` (version, 24-bit flags).
pub(crate) fn open_full<O: Out>(o: &mut O, kind: &[u8; 4], version: u8, flags: u32) -> Result<u64, O::E> {
    let at = open(o, kind)?;
    let f = flags.to_be_bytes();
    o.put(&[version, f[1], f[2], f[3]])?;
    Ok(at)
}

/// Close the box opened at `at`: its size, `at` to here.
pub(crate) fn close<O: Out>(o: &mut O, at: u64) -> Result<(), O::E> {
    let n = (o.at() - at) as u32;
    o.patch(at, n.to_be_bytes())
}

pub(crate) fn u32s<O: Out>(o: &mut O, xs: &[u32]) -> Result<(), O::E> {
    let mut b = [0u8; 16];
    for (k, x) in xs.iter().enumerate() {
        b[k * 4..k * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    o.put(&b[..xs.len() * 4])
}

/// A `Vec` or [`Count`]'s error (none).
pub(crate) fn ok<T>(r: Result<T, core::convert::Infallible>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => match e {},
    }
}

pub(crate) const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

pub(crate) fn sample_entry(t: &TrackSpec, extra: &[u8]) -> Vec<u8> {
    let mut e = alloc::vec![0u8; 6];
    e.u16b(1);
    match t.kind {
        TrackKind::Audio => {
            e.extend_from_slice(&[0u8; 8]);
            e.u16b(t.channels);
            e.u16b(if t.bit_depth == 0 { 16 } else { t.bit_depth });
            e.u32b(0);
            e.u32b(t.sample_rate << 16);
        }
        _ => {
            e.extend_from_slice(&[0u8; 16]);
            e.u16b(t.width);
            e.u16b(t.height);
            e.u32b(0x0048_0000);
            e.u32b(0x0048_0000);
            e.u32b(0);
            e.u16b(1);
            e.extend_from_slice(&[0u8; 32]);
            e.u16b(0x0018);
            e.u16b(0xFFFF);
        }
    }
    if let Some(k) = t.config_box {
        e.extend_from_slice(&bx(&k, &t.config));
    }
    e.extend_from_slice(extra);
    bx(&t.fourcc, &e)
}

pub(crate) fn mvhd(movie_ts: u32, dur: u64, next_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.u32b(0);
    b.u32b(0);
    b.u32b(movie_ts);
    b.u32b(dur as u32);
    b.u32b(0x0001_0000);
    b.u16b(0x0100);
    b.extend_from_slice(&[0u8; 10]);
    for m in MATRIX {
        b.u32b(m);
    }
    b.extend_from_slice(&[0u8; 24]);
    b.u32b(next_id);
    fbx(b"mvhd", 0, 0, &b)
}

/// STRIACHAPTERSMP4 (SR9076): `udta` holding one `chpl` of `ch` ((start ns, title)), or nothing when `ch` is empty.
/// (The `chpl` ffmpeg's movenc writes and mov_read_chpl reads: a FullBox version 1 flags 0, a u32 0, a u8 count, then per
/// chapter a u64 start in 100 ns units, a u8 title length and the title's UTF-8 bytes cut to 255 bytes at a char boundary;
/// at most the first 255 chapters.)
pub(crate) fn udta_chpl(ch: &[(i64, alloc::string::String, Option<i64>)]) -> Vec<u8> {
    if ch.is_empty() {
        return Vec::new();
    }
    let take = &ch[..ch.len().min(255)];
    let mut b = Vec::new();
    b.u32b(0);
    b.push(take.len() as u8);
    for (ns, title, _) in take {
        b.u64b((*ns).max(0) as u64 / 100);
        let mut n = title.len().min(255);
        while !title.is_char_boundary(n) {
            n -= 1;
        }
        b.push(n as u8);
        b.extend_from_slice(&title.as_bytes()[..n]);
    }
    bx(b"udta", &fbx(b"chpl", 1, 0, &b))
}

/// One track's `trak`. `t` is its table (empty on the fragmented road, where `progressive` is false: no samples, duration
/// 0, no `sdtp`); its chunk offsets are written plus `base` (`co64` when `opts.co64`, else the low 32 bits in `stco`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn trak<O: Out>(o: &mut O, s: &TrackSpec, t: &Table, opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, base: u64, progressive: bool) -> Result<(), O::E> {
    let media_dur = if progressive { t.duration() } else { 0 };
    let movie_dur = media_dur * movie_ts as u64 / s.timescale.max(1) as u64;
    let trak = open(o, b"trak")?;

    let mut tkhd = Vec::new();
    tkhd.u32b(0);
    tkhd.u32b(0);
    tkhd.u32b(s.id);
    tkhd.u32b(0);
    tkhd.u32b(movie_dur as u32);
    tkhd.extend_from_slice(&[0u8; 8]);
    tkhd.u16b(0);
    tkhd.u16b(0);
    tkhd.u16b(if s.kind == TrackKind::Audio { 0x0100 } else { 0 });
    tkhd.u16b(0);
    for m in MATRIX {
        tkhd.u32b(m);
    }
    tkhd.u32b((s.width as u32) << 16);
    tkhd.u32b((s.height as u32) << 16);
    o.put(&fbx(b"tkhd", 0, 3, &tkhd))?;

    if let Some((_, list)) = x.edit_lists.iter().find(|e| e.0 == s.id) {
        let mut el = Vec::new();
        el.u32b(list.len() as u32);
        for &(seg, media_time, rate) in list {
            el.u32b(seg);
            el.u32b(media_time as i32 as u32);
            el.u32b(rate as u32);
        }
        o.put(&bx(b"edts", &fbx(b"elst", 0, 0, &el)))?;
    } else if let Some(&(_, empty, media_time)) = opts.edits.iter().find(|e| e.0 == s.id) {
        let mut el = Vec::new();
        let n = if empty > 0 { 2 } else { 1 };
        el.u32b(n);
        if empty > 0 {
            el.u32b(empty);
            el.u32b(u32::MAX); // media_time −1
            el.u32b(0x0001_0000);
        }
        el.u32b(movie_dur as u32);
        el.u32b(media_time as i32 as u32);
        el.u32b(0x0001_0000);
        o.put(&bx(b"edts", &fbx(b"elst", 0, 0, &el)))?;
    }

    let mdia = open(o, b"mdia")?;
    let mut mdhd = Vec::new();
    mdhd.u32b(0);
    mdhd.u32b(0);
    mdhd.u32b(s.timescale);
    mdhd.u32b(media_dur as u32);
    mdhd.u16b(0x55C4);
    mdhd.u16b(0);
    o.put(&fbx(b"mdhd", 0, 0, &mdhd))?;

    let mut hdlr = Vec::new();
    hdlr.u32b(0);
    hdlr.extend_from_slice(match s.kind {
        TrackKind::Video => b"vide",
        TrackKind::Audio => b"soun",
        TrackKind::Other => b"meta",
    });
    hdlr.extend_from_slice(&[0u8; 12]);
    hdlr.extend_from_slice(b"UnaOS\0");
    o.put(&fbx(b"hdlr", 0, 0, &hdlr))?;

    let minf = open(o, b"minf")?;
    o.put(&match s.kind {
        TrackKind::Audio => fbx(b"smhd", 0, 0, &[0u8; 4]),
        _ => fbx(b"vmhd", 0, 1, &[0u8; 8]),
    })?;
    let mut dref = Vec::new();
    dref.u32b(1);
    dref.extend_from_slice(&fbx(b"url ", 0, 1, &[]));
    o.put(&bx(b"dinf", &fbx(b"dref", 0, 0, &dref)))?;

    let stbl = open(o, b"stbl")?;
    let mut stsd = Vec::new();
    stsd.u32b(1);
    stsd.extend_from_slice(&sample_entry(s, &[entry_colour(x, s.id), entry_btrt(x, s.id)].concat()));
    o.put(&fbx(b"stsd", 0, 0, &stsd))?;

    let (n, runs) = t.stts();
    let at = open_full(o, b"stts", 0, 0)?;
    u32s(o, &[n as u32])?;
    for (c, d) in runs {
        u32s(o, &[c, d])?;
    }
    close(o, at)?;

    if let Some((n, runs)) = t.ctts() {
        let at = open_full(o, b"ctts", 1, 0)?;
        u32s(o, &[n as u32])?;
        for (c, off) in runs {
            u32s(o, &[c, off as u32])?;
        }
        close(o, at)?;
    }

    let samples = t.len();
    let chunk = opts.chunk.max(1);
    let (full, rem) = (samples / chunk, samples % chunk);
    let at = open_full(o, b"stsc", 0, 0)?;
    u32s(o, &[(full > 0) as u32 + (rem > 0) as u32])?;
    if full > 0 {
        u32s(o, &[1, chunk as u32, 1])?;
    }
    if rem > 0 {
        u32s(o, &[full as u32 + 1, rem as u32, 1])?;
    }
    close(o, at)?;

    let at = open_full(o, b"stsz", 0, 0)?;
    u32s(o, &[0, samples as u32])?;
    for z in t.sizes() {
        u32s(o, &[z])?;
    }
    close(o, at)?;

    let at = open_full(o, if opts.co64 { b"co64" } else { b"stco" }, 0, 0)?;
    u32s(o, &[t.chunks() as u32])?;
    for off in t.offsets() {
        let off = base.wrapping_add(off);
        if opts.co64 {
            o.put(&off.to_be_bytes())?;
        } else {
            u32s(o, &[off as u32])?;
        }
    }
    close(o, at)?;

    if let Some((n, keys)) = t.stss() {
        let at = open_full(o, b"stss", 0, 0)?;
        u32s(o, &[n as u32])?;
        for k in keys {
            u32s(o, &[k])?;
        }
        close(o, at)?;
    }

    if let Some((_, b)) = x.sdtp.iter().find(|e| e.0 == s.id).filter(|_| progressive) {
        let at = open_full(o, b"sdtp", 0, 0)?;
        o.put(b)?;
        close(o, at)?;
    }
    close(o, stbl)?;
    close(o, minf)?;
    close(o, mdia)?;
    close(o, trak)
}

/// The progressive `moov`: mvhd, one `trak` per (spec, table) with its chunk offsets plus `base`, the chapters' `udta`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn moov<O: Out>(o: &mut O, tracks: &[(&TrackSpec, &Table)], opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, base: u64) -> Result<(), O::E> {
    let next_id = tracks.iter().map(|(s, _)| s.id).max().unwrap_or(0) + 1;
    let movie_dur = tracks.iter().map(|(s, t)| t.duration() * movie_ts as u64 / s.timescale.max(1) as u64).max().unwrap_or(0);
    let at = open(o, b"moov")?;
    o.put(&mvhd(movie_ts, movie_dur, next_id))?;
    for (s, t) in tracks {
        trak(o, s, t, opts, x, movie_ts, base, true)?;
    }
    o.put(&udta_chpl(&x.chapters))?; // STRIACHAPTERSMP4 (SR9076): the chapters, none when empty
    close(o, at)
}
