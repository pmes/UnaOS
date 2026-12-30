// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The standard stream filters (ISO 32000-1 §7.4).
//!
//! FlateDecode is pixel_core's inflater (`zlib_inflate`, and `inflate_raw` when the zlib header is refused — the
//! http_core rule); this module adds no DEFLATE decoder of its own. Real files carry Flate streams whose Adler-32 is
//! wrong or missing, or that stop short: the bytes already produced are kept, as every reader does. The predictors
//! (§7.4.4.4): PNG 10-15 runs on pixel_core's `png::unfilter_rows` (PIXEL-UNFILTER SR316; the PDF lenient rules —
//! an unknown filter type reads as None, a short last row is kept — stay here); TIFF 2 lives here (pixel_core has none).
//! A picture's samples are not held: [`rows_in`] hands them on row by row, the last filter's bytes through the predictor
//! with one row above it.
//! The image codecs (DCT, JPX, CCITTFax, JBIG2) stop the chain: decoding stops at the first one and the result
//! carries the raw bytes and the filter's name (PDF2 decodes DCT through pixel_core::jpeg); [`bilevel`] then decodes
//! CCITTFax ([`ccitt`]) and JBIG2 ([`jbig2`], over the one MQ coder [`mq`]) to 1-bit rows (PDFFAX SR331). JPX decodes
//! through [`jpx`] (PDFJPX SR335, over the same [`mq`]), called by `render::image`.

use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

use pixel_core::inflate::{self, ByteSource, InflateError, Sink};

use crate::budget::{Meter, cost};
use crate::object::{Dict, Object, Stream};
use crate::source::{Feed, Held as Hold};
use crate::{Error, MAX_DECODED};

pub mod ccitt;
pub mod jbig2;
pub mod jpx;
pub mod mq;

/// A decoded stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub data: Vec<u8>,
    /// The image filter decoding stopped at (`DCTDecode`, `JPXDecode`, `CCITTFaxDecode`, `JBIG2Decode`): `data` is
    /// still in that codec.
    pub image_filter: Option<Vec<u8>>,
    /// That filter's /DecodeParms, when it had any.
    pub image_parms: Option<Dict>,
}

/// The longest /Filter chain undone. Each stage may hand the next a whole stream.
pub const MAX_STAGES: usize = 16;

/// Undo a stream's /Filter chain. `resolve` dereferences an indirect /Filter, /DecodeParms or parameter value. Paid for by `m`
/// (DOCSIZE SR10655): a stage that produces more than `most`, past the memory or past the
/// work is [`Error::TooLarge`], and nothing of it is kept.
pub fn decode_in(stream: &Stream, resolve: &dyn Fn(&Object) -> Object, most: usize, m: &Meter) -> Result<Decoded, Error> {
    let chain = chain(stream, resolve)?;
    // `None`: still the stream's own bytes, not copied yet.
    let mut held: Option<Vec<u8>> = None;
    for (name, parm) in chain {
        if let Some(full) = codec(&name) {
            return Ok(Decoded { data: own(held, stream, m)?, image_filter: Some(full.to_vec()), image_parms: parm });
        }
        held = Some(whole(&name, parm.as_ref(), own_or(held, stream), most, m)?);
    }
    Ok(Decoded { data: own(held, stream, m)?, image_filter: None, image_parms: None })
}

/// What comes out of the filters, `row` bytes at a time, handed to `f` until it says `false` or the data ends: nothing but one
/// row (and the predictor's one above it) is held of the last stage, whatever it makes. A last short row is filled up with
/// zeros, and `true` says so.
pub fn rows_in(
    stream: &Stream,
    resolve: &dyn Fn(&Object) -> Object,
    most: usize,
    row: usize,
    m: &Meter,
    f: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<bool, Error> {
    let mut chain = chain(stream, resolve)?;
    if chain.iter().any(|(n, _)| codec(n).is_some()) {
        return Err(Error::Unsupported("image codec"));
    }
    // /Crypt undoes nothing here: the stage before it is the last.
    chain.retain(|(n, _)| n != b"Crypt");
    let last = chain.pop();
    let mut held: Option<Vec<u8>> = None;
    for (name, parm) in chain {
        held = Some(whole(&name, parm.as_ref(), own_or(held, stream), most, m)?);
    }
    let n = held.as_ref().map_or(stream.coded_len(), Vec::len);
    let mut cur = match &held {
        Some(v) => Feed::of(v, m),
        None => Feed::new(stream, m)?,
    };
    let _held = Hold::new(m, held.as_ref().map_or(0, Vec::len))?;
    let predict = match &last {
        Some((n, Some(p))) if matches!(n.as_slice(), b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW") => Predict::of(p)?,
        _ => None,
    };
    let mut out = Rows::new(predict, row, m, f)?;
    let r = match &last {
        Some((name, parm)) => {
            if !m.spend(cost::STAGE + n as u64 * cost::IN) {
                return Err(Error::TooLarge);
            }
            stage(name, parm.as_ref(), &mut cur, &mut out)
        }
        None => pour(&mut cur, &mut out),
    };
    match r {
        // It has all the rows it wants.
        Err(_) if out.full => Ok(()),
        Ok(()) => out.end(),
        r => r,
    }
    .map(|()| out.short)
}

/// The bytes as they are.
fn pour(cur: &mut Feed<'_>, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    loop {
        let b = cur.chunk();
        let n = b.len();
        if n == 0 {
            return cur.failed().map_or(Ok(()), Err);
        }
        out.all(b)?;
        cur.took(n);
    }
}

type Stage = (Vec<u8>, Option<Dict>);

/// The names of /Filter, each with its parameters.
fn chain(stream: &Stream, resolve: &dyn Fn(&Object) -> Object) -> Result<Vec<Stage>, Error> {
    let filter = resolve(stream.dict.get(b"Filter").unwrap_or(&Object::Null));
    let parms = resolve(stream.dict.get(b"DecodeParms").unwrap_or(&Object::Null));
    let names: Vec<Vec<u8>> = match &filter {
        Object::Name(n) => vec![n.clone()],
        Object::Array(a) if a.len() > MAX_STAGES => return Err(Error::TooLarge),
        Object::Array(a) => a.iter().filter_map(|o| resolve(o).as_name().map(|n| n.to_vec())).collect(),
        _ => Vec::new(),
    };
    let parm_of = |i: usize| -> Option<Dict> {
        let p = match &parms {
            Object::Array(a) => a.get(i).map(resolve),
            o if i == 0 => Some(o.clone()),
            _ => None,
        };
        p.and_then(|p| p.as_dict().cloned()).map(|d| {
            // Only the parameters a filter here reads: a dictionary may name a million others.
            let mut out = Dict::new();
            for (k, v) in d.iter().filter(|(k, _)| PARMS.contains(k)) {
                out.insert(k.to_vec(), resolve(v));
            }
            out
        })
    };
    Ok(names.into_iter().enumerate().map(|(i, n)| (n, parm_of(i))).collect())
}

/// The image codec a stream's decoding stops at, by its full name.
pub fn image_codec(stream: &Stream, resolve: &dyn Fn(&Object) -> Object) -> Option<&'static [u8]> {
    match resolve(stream.dict.get(b"Filter")?) {
        Object::Name(n) => codec(&n),
        Object::Array(a) => a.iter().take(MAX_STAGES).find_map(|o| resolve(o).as_name().and_then(codec)),
        _ => None,
    }
}

/// The stream's one filter is its image codec.
pub(crate) fn only_codec(stream: &Stream, resolve: &dyn Fn(&Object) -> Object) -> bool {
    match resolve(stream.dict.get(b"Filter").unwrap_or(&Object::Null)) {
        Object::Name(_) => true,
        Object::Array(a) => a.len() == 1,
        _ => false,
    }
}

/// The full name of a filter that is an image codec.
fn codec(name: &[u8]) -> Option<&'static [u8]> {
    Some(match name {
        b"DCTDecode" | b"DCT" => b"DCTDecode",
        b"JPXDecode" => b"JPXDecode",
        b"CCITTFaxDecode" | b"CCF" => b"CCITTFaxDecode",
        b"JBIG2Decode" => b"JBIG2Decode",
        _ => return None,
    })
}

fn own(held: Option<Vec<u8>>, first: &Stream, m: &Meter) -> Result<Vec<u8>, Error> {
    held.map_or_else(|| first.coded(m), Ok)
}

/// A stage's input: the stream's own bytes, or the last stage's.
enum Input<'a> {
    First(&'a Stream),
    Held(Vec<u8>),
}

fn own_or(held: Option<Vec<u8>>, first: &Stream) -> Input<'_> {
    held.map_or(Input::First(first), Input::Held)
}

/// One stage, its output held whole beside its input.
fn whole(name: &[u8], parm: Option<&Dict>, input: Input<'_>, most: usize, m: &Meter) -> Result<Vec<u8>, Error> {
    let (n, beside) = match &input {
        Input::First(s) => (s.coded_len(), 0),
        Input::Held(v) => (v.len(), v.len()),
    };
    if !m.spend(cost::STAGE + n as u64 * cost::IN) {
        return Err(Error::TooLarge);
    }
    if name == b"Crypt" {
        // PDFCRYPT (SR315): the security handler decrypted this stream on resolve (crypt.rs)
        return match input {
            Input::Held(v) => Ok(v),
            Input::First(s) => s.coded(m),
        };
    }
    let mut cur = match &input {
        Input::First(s) => Feed::new(s, m)?,
        Input::Held(v) => Feed::of(v, m),
    };
    let mut out = Out { v: Vec::new(), most, beside, m };
    stage(name, parm, &mut cur, &mut out)?;
    match name {
        b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW" => predict_with(out.v, parm, m, beside),
        _ => Ok(out.v),
    }
}

/// `cur` through the filter `name`, its predictor aside.
fn stage(name: &[u8], parm: Option<&Dict>, cur: &mut Feed<'_>, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    let r = match name {
        b"FlateDecode" | b"Fl" => flate_in(cur, out),
        b"LZWDecode" | b"LZW" => lzw_in(cur, parm.and_then(|p| p.int(b"EarlyChange")).unwrap_or(1) != 0, out),
        b"ASCIIHexDecode" | b"AHx" => hex_in(cur, out),
        b"ASCII85Decode" | b"A85" => a85_in(cur, out),
        b"RunLengthDecode" | b"RL" => run_in(cur, out),
        _ => Err(Error::Unsupported("stream filter")),
    };
    // Bytes that could not be read are not the end of the data.
    cur.failed().map_or(r, Err)
}

/// The /DecodeParms entries read by any filter here.
const PARMS: [&[u8]; 14] = [
    b"Predictor", b"Colors", b"BitsPerComponent", b"Columns", b"EarlyChange", b"K", b"Rows", b"BlackIs1",
    b"EncodedByteAlign", b"EndOfLine", b"EndOfBlock", b"DamagedRowsBeforeError", b"JBIG2Globals", b"ColorTransform",
];

/// Where a stage's bytes go.
trait Bytes<'m> {
    fn put(&mut self, b: u8) -> Result<(), Error>;
    fn all(&mut self, b: &[u8]) -> Result<(), Error> {
        b.iter().try_for_each(|&b| self.put(b))
    }
    fn meter(&self) -> &'m Meter;
}

/// One stage's whole output: never longer than `most`, grown within the memory left beside its input, and paid for as it
/// grows (each time the buffer is full), so a bomb stops where the budget does.
struct Out<'m> {
    v: Vec<u8>,
    most: usize,
    beside: usize,
    m: &'m Meter,
}

impl Out<'_> {
    /// `n` more bytes may be pushed.
    fn room(&mut self, n: usize) -> Result<(), Error> {
        if n > self.most.saturating_sub(self.v.len()) {
            return Err(Error::TooLarge);
        }
        if self.v.capacity() - self.v.len() >= n {
            return Ok(());
        }
        let had = self.v.capacity();
        let ok = self.m.grow_beside(&mut self.v, n, self.beside) && self.m.spend((self.v.capacity() - had) as u64 * cost::OUT / 2);
        if ok { Ok(()) } else { Err(Error::TooLarge) }
    }
}

impl<'m> Bytes<'m> for Out<'m> {
    #[inline]
    fn put(&mut self, b: u8) -> Result<(), Error> {
        self.room(1)?;
        self.v.push(b);
        Ok(())
    }
    fn all(&mut self, b: &[u8]) -> Result<(), Error> {
        self.room(b.len())?;
        self.v.extend_from_slice(b);
        Ok(())
    }
    fn meter(&self) -> &'m Meter {
        self.m
    }
}

/// The predictor of a stage's /DecodeParms.
#[derive(Clone, Copy)]
struct Predict {
    kind: i64,
    colors: usize,
    bpc: usize,
    /// Bytes a row without its filter-type byte.
    row: usize,
}

impl Predict {
    /// `None`: there is none.
    fn of(p: &Dict) -> Result<Option<Predict>, Error> {
        let kind = p.int(b"Predictor").unwrap_or(1);
        if kind <= 1 {
            return Ok(None);
        }
        let colors = p.int(b"Colors").unwrap_or(1);
        let bpc = p.int(b"BitsPerComponent").unwrap_or(8);
        let columns = p.int(b"Columns").unwrap_or(1);
        if !(1..=32).contains(&colors) || !matches!(bpc, 1 | 2 | 4 | 8 | 16) || !(1..=1 << 24).contains(&columns) {
            return Err(Error::Syntax("predictor parameters", 0));
        }
        if !matches!(kind, 2 | 10..=15) {
            return Err(Error::Unsupported("predictor"));
        }
        let row = (colors as usize * bpc as usize).checked_mul(columns as usize).ok_or(Error::TooLarge)?.div_ceil(8);
        Ok(Some(Predict { kind, colors: colors as usize, bpc: bpc as usize, row }))
    }

    fn tagged(&self) -> usize {
        usize::from(self.kind >= 10)
    }
}

/// A stage's output cut into rows of `want` bytes, through its predictor.
struct Rows<'a> {
    predict: Option<Predict>,
    /// The predictor's row above, and the one coming in, each with its filter-type byte.
    line: Vec<u8>,
    at: usize,
    row: Vec<u8>,
    want: usize,
    /// `f` wants no more.
    full: bool,
    /// The data ended inside a row.
    short: bool,
    m: &'a Meter,
    f: &'a mut dyn FnMut(&[u8]) -> bool,
    _lease: Hold<'a>,
}

impl<'a> Rows<'a> {
    fn new(predict: Option<Predict>, want: usize, m: &'a Meter, f: &'a mut dyn FnMut(&[u8]) -> bool) -> Result<Rows<'a>, Error> {
        let stride = predict.map_or(0, |p| p.row + p.tagged());
        let bytes = stride.checked_mul(2).and_then(|n| n.checked_add(want)).ok_or(Error::TooLarge)?;
        let lease = Hold::new(m, bytes)?;
        let line = svg_core::budget::zeroed(stride * 2).ok_or(Error::TooLarge)?;
        let mut row = Vec::new();
        row.try_reserve_exact(want).map_err(|_| Error::TooLarge)?;
        Ok(Rows { predict, line, at: 0, row, want, full: want == 0, short: false, m, f, _lease: lease })
    }

    /// Bytes of the picture itself.
    fn give(&mut self, mut b: &[u8]) -> Result<(), Error> {
        while !b.is_empty() {
            let n = (self.want - self.row.len()).min(b.len());
            self.row.extend_from_slice(&b[..n]);
            b = &b[n..];
            if self.row.len() == self.want {
                self.hand()?;
            }
        }
        Ok(())
    }

    fn hand(&mut self) -> Result<(), Error> {
        if !self.m.spend_n(self.want, cost::OUT / 2) {
            return Err(Error::TooLarge);
        }
        self.full = !(self.f)(&self.row);
        self.row.clear();
        if self.full { Err(Error::TooLarge) } else { Ok(()) }
    }

    /// The first `n` bytes of the row coming in are there: undone, handed on, and kept as the one above.
    fn undo(&mut self, p: Predict, n: usize) -> Result<(), Error> {
        let stride = p.row + p.tagged();
        if !self.m.spend_n(n, cost::BYTE * 2) {
            return Err(Error::TooLarge);
        }
        if p.kind == 2 {
            tiff(&mut self.line[stride..stride + n], p.row, p.colors, p.bpc);
        } else {
            if self.line[stride] > 4 {
                self.line[stride] = 0;
            }
            self.line[0] = 0;
            pixel_core::png::unfilter_rows((p.colors * p.bpc).div_ceil(8).max(1), stride, &mut self.line[..stride + n])
                .map_err(|_| Error::Unsupported("predictor"))?;
        }
        let line = core::mem::take(&mut self.line);
        let r = self.give(line.get(stride + p.tagged()..stride + n).unwrap_or(&[]));
        self.line = line;
        let (above, now) = self.line.split_at_mut(stride);
        above.copy_from_slice(now);
        self.at = 0;
        r
    }

    /// The data has ended: what there is of the last row.
    fn end(&mut self) -> Result<(), Error> {
        let r = match self.predict {
            Some(p) if self.at > p.tagged() => self.undo(p, self.at),
            _ => Ok(()),
        };
        if r.is_ok() && !self.row.is_empty() {
            self.short = true;
            self.row.resize(self.want, 0);
            let r = self.hand();
            return if self.full { Ok(()) } else { r };
        }
        if self.full { Ok(()) } else { r }
    }
}

impl<'m> Bytes<'m> for Rows<'m> {
    #[inline]
    fn put(&mut self, b: u8) -> Result<(), Error> {
        match self.predict {
            _ if self.full => Err(Error::TooLarge),
            Some(p) => {
                let stride = p.row + p.tagged();
                self.line[stride + self.at] = b;
                self.at += 1;
                if self.at == stride { self.undo(p, stride) } else { Ok(()) }
            }
            None => {
                self.row.push(b);
                if self.row.len() == self.want { self.hand() } else { Ok(()) }
            }
        }
    }
    fn all(&mut self, mut b: &[u8]) -> Result<(), Error> {
        if self.full {
            return Err(Error::TooLarge);
        }
        let Some(p) = self.predict else { return self.give(b) };
        let stride = p.row + p.tagged();
        while !b.is_empty() {
            let n = (stride - self.at).min(b.len());
            self.line[stride + self.at..stride + self.at + n].copy_from_slice(&b[..n]);
            self.at += n;
            b = &b[n..];
            if self.at == stride {
                self.undo(p, stride)?;
            }
        }
        Ok(())
    }
    fn meter(&self) -> &'m Meter {
        self.m
    }
}

/// A single filter on its own, paid for by `m`.
fn alone(m: &Meter, f: impl FnOnce(&mut Out<'_>) -> Result<(), Error>) -> Result<Vec<u8>, Error> {
    let mut out = Out { v: Vec::new(), most: MAX_DECODED, beside: 0, m };
    f(&mut out)?;
    Ok(out.v)
}

/// The stream, each byte nothing comes out of paid for ([`cost::QUIET`]) but for what the output has earned.
struct Source<'a, 'f> {
    from: &'a mut Feed<'f>,
    m: &'a Meter,
    /// Bytes read since the last one came out, and what the output may still pay for.
    quiet: &'a Cell<u32>,
    credit: &'a Cell<u64>,
}

impl ByteSource for Source<'_, '_> {
    #[inline]
    fn next(&mut self) -> Option<u8> {
        let v = self.from.next()?;
        let q = self.quiet.get();
        self.quiet.set(q + 1);
        if q > 1 {
            let c = self.credit.get();
            self.credit.set(c.saturating_sub(cost::QUIET));
            if c < cost::QUIET && !self.m.spend(cost::QUIET - c) {
                return None;
            }
        }
        Some(v)
    }
}

struct Inflated<'a, 'm> {
    to: &'a mut dyn Bytes<'m>,
    quiet: &'a Cell<u32>,
    credit: &'a Cell<u64>,
    err: Option<Error>,
}

impl Sink for Inflated<'_, '_> {
    #[inline]
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        self.quiet.set(0);
        self.credit.set((self.credit.get() + cost::CREDIT).min(cost::CREDIT_MOST));
        self.to.put(byte).map_err(|e| self.err = Some(e))
    }
}

/// FlateDecode without predictor: zlib (RFC 1950), or a bare DEFLATE stream when the zlib header is refused.
pub fn flate(data: &[u8], m: &Meter) -> Result<Vec<u8>, Error> {
    alone(m, |o| flate_in(&mut Feed::of(data, m), o))
}

fn flate_in<'m>(data: &mut Feed<'_>, out: &mut dyn Bytes<'m>) -> Result<(), Error> {
    let m = out.meter();
    for zlib in [true, false] {
        let (quiet, credit) = (Cell::new(0), Cell::new(cost::CREDIT_MOST));
        data.rewind();
        let mut src = Source { from: &mut *data, m, quiet: &quiet, credit: &credit };
        let mut to = Inflated { to: &mut *out, quiet: &quiet, credit: &credit, err: None };
        let r = if zlib { inflate::zlib_inflate(&mut src, &mut to).map(|_| ()) } else { inflate::inflate_raw(&mut src, &mut to).map(|_| ()) };
        let err = to.err.take();
        return match r {
            // Nothing has come out of a stream whose header is refused.
            Err(InflateError::BadZlibHeader) if zlib => continue,
            // The data is whole; only the trailer is wrong or missing, or the stream stops short: keep what was produced.
            Ok(()) | Err(InflateError::AdlerMismatch) => Ok(()),
            Err(InflateError::TruncatedInput) => if m.spent() { Err(Error::TooLarge) } else { Ok(()) },
            Err(InflateError::SinkRejected) => Err(err.unwrap_or(Error::TooLarge)),
            Err(e) => Err(Error::Inflate(inflate::inflate_reason(e))),
        };
    }
    Ok(())
}

fn predict_with(mut data: Vec<u8>, parm: Option<&Dict>, m: &Meter, beside: usize) -> Result<Vec<u8>, Error> {
    let Some(p) = parm.map(Predict::of).transpose()?.flatten() else { return Ok(data) };
    // In place: no second copy.
    if !m.room(data.len() + beside) || !m.spend_n(data.len(), cost::BYTE * 2) {
        return Err(Error::TooLarge);
    }
    undo(&mut data, p)?;
    Ok(data)
}

/// §7.4.4.4: undo predictor `predictor` (1 none, 2 TIFF, 10-15 PNG with a per-row filter-type byte).
pub fn predict(data: &[u8], predictor: i64, colors: usize, bpc: usize, columns: usize) -> Result<Vec<u8>, Error> {
    let mut v = data.to_vec();
    match predictor {
        1 => {}
        2 | 10..=15 => {
            let row = colors.checked_mul(bpc).and_then(|v| v.checked_mul(columns)).ok_or(Error::TooLarge)?.div_ceil(8);
            undo(&mut v, Predict { kind: predictor, colors, bpc, row })?;
        }
        _ => return Err(Error::Unsupported("predictor")),
    }
    Ok(v)
}

fn undo(data: &mut Vec<u8>, p: Predict) -> Result<(), Error> {
    if p.kind == 2 {
        tiff(data, p.row, p.colors, p.bpc);
        Ok(())
    } else {
        png(data, p.row, (p.colors * p.bpc).div_ceil(8).max(1))
    }
}

fn tiff(out: &mut [u8], row: usize, colors: usize, bpc: usize) {
    if row == 0 {
        return;
    }
    for line in out.chunks_mut(row) {
        match bpc {
            8 => {
                for i in colors..line.len() {
                    line[i] = line[i].wrapping_add(line[i - colors]);
                }
            }
            16 => {
                let step = colors * 2;
                let mut i = step;
                while i + 1 < line.len() {
                    let a = u16::from_be_bytes([line[i], line[i + 1]]);
                    let b = u16::from_be_bytes([line[i - step], line[i - step + 1]]);
                    let v = a.wrapping_add(b).to_be_bytes();
                    line[i] = v[0];
                    line[i + 1] = v[1];
                    i += 2;
                }
            }
            _ => {
                // 1, 2 or 4 bits per sample, packed MSB-first.
                let mask = (1u16 << bpc) - 1;
                let samples = line.len() * 8 / bpc;
                let get = |l: &[u8], s: usize| -> u16 {
                    let bit = s * bpc;
                    ((l[bit / 8] >> (8 - bpc - bit % 8)) as u16) & mask
                };
                for s in colors..samples {
                    let v = (get(line, s) + get(line, s - colors)) & mask;
                    let bit = s * bpc;
                    let shift = 8 - bpc - bit % 8;
                    line[bit / 8] = (line[bit / 8] & !((mask as u8) << shift)) | ((v as u8) << shift);
                }
            }
        }
    }
}

/// PNG predictors 10-15 through pixel_core's ONE unfilter. PDF policy around it: an unknown filter type reads as None
/// (remapped to 0 first), a short trailing row is unfiltered and kept (the shared fn's last-row rule), and the
/// filter-type bytes are dropped from the output.
fn png(buf: &mut Vec<u8>, row: usize, bpp: usize) -> Result<(), Error> {
    let stride = row + 1;
    for i in (0..buf.len()).step_by(stride) {
        if buf[i] > 4 {
            buf[i] = 0;
        }
    }
    pixel_core::png::unfilter_rows(bpp, stride, buf).map_err(|_| Error::Unsupported("predictor"))?;
    let mut w = 0usize;
    for i in 0..buf.len() {
        if i % stride != 0 {
            buf[w] = buf[i];
            w += 1;
        }
    }
    buf.truncate(w);
    Ok(())
}

/// §7.4.4.2 LZWDecode: MSB-first codes of 9 to 12 bits, 256 = clear, 257 = end of data. With `early` the code width
/// grows one code early (the default /EarlyChange 1).
pub fn lzw(data: &[u8], early: bool, m: &Meter) -> Result<Vec<u8>, Error> {
    alone(m, |o| lzw_in(&mut Feed::of(data, m), early, o))
}

fn lzw_in(data: &mut Feed<'_>, early: bool, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    #[derive(Clone, Copy)]
    struct E {
        prefix: u16,
        byte: u8,
        first: u8,
        len: u32,
    }
    const NONE: u16 = u16::MAX;
    let e = early as u32;
    let mut table: Vec<E> = (0..258u32)
        .map(|i| E { prefix: NONE, byte: i as u8, first: i as u8, len: if i < 256 { 1 } else { 0 } })
        .collect();
    let (mut acc, mut nbits, mut pos) = (0u32, 0u32, 0usize);
    let mut width = 9u32;
    let mut seq = [0u8; 4098];
    let mut prev: Option<u16> = None;
    loop {
        while nbits < width {
            let Some(b) = data.next() else { return Ok(()) };
            pos += 1;
            acc = (acc << 8) | b as u32;
            nbits += 8;
        }
        let code = (acc >> (nbits - width)) & ((1 << width) - 1);
        nbits -= width;
        acc &= (1u32 << nbits) - 1;
        if code == 256 {
            table.truncate(258);
            width = 9;
            prev = None;
            continue;
        }
        if code == 257 {
            break;
        }
        let next = table.len() as u32;
        let entry = if code < next && table[code as usize].len > 0 {
            table[code as usize]
        } else if code == next && prev.is_some() {
            // KwKwK: the code being defined, = prev + prev's first byte.
            let p = table[prev.unwrap() as usize];
            E { prefix: prev.unwrap(), byte: p.first, first: p.first, len: p.len + 1 }
        } else {
            return Err(Error::Syntax("lzw code out of range", pos));
        };
        if let Some(p) = prev {
            if next < 4096 {
                let pe = table[p as usize];
                table.push(E { prefix: p, byte: entry.first, first: pe.first, len: pe.len + 1 });
            }
        }
        // Emit the sequence by walking its prefix chain backwards. No code stands for more bytes than there are codes.
        let len = (entry.len as usize).min(seq.len());
        let mut c = if code < next { code as u16 } else { (table.len() - 1) as u16 };
        for k in (0..len).rev() {
            let t = table[c as usize];
            seq[k] = t.byte;
            c = t.prefix;
        }
        out.all(&seq[..len])?;
        prev = Some(if code < next { code as u16 } else { (table.len() - 1) as u16 });
        let n = table.len() as u32 + e;
        width = if n >= 2048 { 12 } else if n >= 1024 { 11 } else if n >= 512 { 10 } else { 9 };
    }
    Ok(())
}

/// §7.4.2 ASCIIHexDecode: `>` ends the data, white space is skipped, an odd final digit is followed by a 0.
pub fn ascii_hex(data: &[u8], m: &Meter) -> Result<Vec<u8>, Error> {
    alone(m, |o| hex_in(&mut Feed::of(data, m), o))
}

fn hex_in(data: &mut Feed<'_>, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    let mut hi: Option<u8> = None;
    let mut i = 0;
    while let Some(c) = data.next() {
        i += 1;
        let v = match c {
            b'>' => break,
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            c if crate::lexer::is_white(c) => continue,
            _ => return Err(Error::Syntax("ASCIIHexDecode digit", i - 1)),
        };
        match hi.take() {
            Some(h) => out.put(h << 4 | v)?,
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.put(h << 4)?;
    }
    Ok(())
}

/// §7.4.3 ASCII85Decode: `z` is four zero bytes, `~>` ends the data, a final partial group of n characters is n-1
/// bytes. A leading `<~` is tolerated.
pub fn ascii85(data: &[u8], m: &Meter) -> Result<Vec<u8>, Error> {
    alone(m, |o| a85_in(&mut Feed::of(data, m), o))
}

fn a85_in(data: &mut Feed<'_>, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    if data.chunk().starts_with(b"<~") {
        data.took(2);
    }
    let mut group = [0u8; 5];
    let mut n = 0usize;
    let mut i = 0;
    while let Some(c) = data.next() {
        i += 1;
        match c {
            b'~' => break,
            b'z' if n == 0 => out.all(&[0, 0, 0, 0])?,
            b'!'..=b'u' => {
                group[n] = c - b'!';
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
                    if v > u32::MAX as u64 {
                        return Err(Error::Syntax("ASCII85Decode group overflow", i - 1));
                    }
                    out.all(&(v as u32).to_be_bytes())?;
                    n = 0;
                }
            }
            c if crate::lexer::is_white(c) => {}
            _ => return Err(Error::Syntax("ASCII85Decode character", i - 1)),
        }
    }
    if n > 1 {
        for slot in group.iter_mut().skip(n) {
            *slot = 84;
        }
        let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64).min(u32::MAX as u64);
        out.all(&(v as u32).to_be_bytes()[..n - 1])?;
    }
    Ok(())
}

/// §7.4.5 RunLengthDecode: length byte 0-127 copies the next n+1 bytes, 129-255 repeats the next byte 257-n times,
/// 128 ends the data.
pub fn run_length(data: &[u8], m: &Meter) -> Result<Vec<u8>, Error> {
    alone(m, |o| run_in(&mut Feed::of(data, m), o))
}

fn run_in(data: &mut Feed<'_>, out: &mut dyn Bytes<'_>) -> Result<(), Error> {
    while let Some(l) = data.next() {
        if l == 128 {
            break;
        }
        if l < 128 {
            let mut left = l as usize + 1;
            while left > 0 {
                let b = data.chunk();
                let n = b.len().min(left);
                if n == 0 {
                    return Ok(());
                }
                out.all(&b[..n])?;
                data.took(n);
                left -= n;
            }
        } else {
            let Some(b) = data.next() else { break };
            out.all(&[b; 128][..257 - l as usize])?;
        }
    }
    Ok(())
}

/// CCITTFaxDecode and JBIG2Decode (PDFFAX SR331): `dec` stopped at one of them (its `image_filter`); its rows, packed 1-bit
/// and `w` wide (`w.div_ceil(8)` bytes), cropped or white-padded, in the PDF sample sense (§7.4.6-7.4.7: black is 0, or 1
/// under CCITT /BlackIs1 true), are handed to `f` one at a time, `h` of them at most, until it says `false`. The
/// /JBIG2Globals stream is undone by [`decode_in`] itself; `resolve` dereferences its entries. `Ok`: the byte a row that
/// was left out has (white); `None`: rows are missing.
///
/// A fax row is decoded from the one above it. A JBIG2 page is held whole, at one bit a pixel.
pub fn bilevel_rows(
    dec: &Decoded,
    resolve: &dyn Fn(&Object) -> Object,
    w: usize,
    h: usize,
    m: &Meter,
    f: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<Option<u8>, Error> {
    let parms = dec.image_parms.as_ref();
    let int = |k: &[u8]| parms.and_then(|p| p.get(k)).map(resolve).and_then(|o| o.as_int());
    let flag = |k: &[u8], dflt: bool| match parms.and_then(|p| p.get(k)).map(resolve) {
        Some(Object::Bool(b)) => b,
        _ => dflt,
    };
    let dst = w.div_ceil(8);
    let _lease = Hold::new(m, dst)?;
    let mut row = svg_core::budget::zeroed(dst).ok_or(Error::TooLarge)?;
    let mut left = h;
    // `from`, `bw` pixels wide, onto a row of the picture's width.
    let mut hand = |from: &[u8], bw: usize, white: u8, flip: u8| {
        if left == 0 || !m.spend_n(dst, 2) {
            return false;
        }
        left -= 1;
        for (i, o) in row.iter_mut().enumerate() {
            let b = from.get(i).map_or(white, |b| b ^ flip);
            *o = match (i * 8 + 8).saturating_sub(bw) {
                0 => b,
                // Past the coded width there is only white.
                n if n >= 8 => white,
                n => b & (0xFF << n) | white & !(0xFF << n),
            };
        }
        f(&row) && left > 0
    };
    match dec.image_filter.as_deref() {
        Some(b"CCITTFaxDecode") => {
            let p = ccitt::Params {
                k: int(b"K").unwrap_or(0),
                columns: int(b"Columns").filter(|&c| c > 0).map_or(1728, |c| c as usize),
                rows: int(b"Rows").filter(|&r| r > 0).map_or(h, |r| (r as usize).min(h)),
                black_is_1: flag(b"BlackIs1", false),
                byte_align: flag(b"EncodedByteAlign", false),
                end_of_line: flag(b"EndOfLine", false),
                end_of_block: flag(b"EndOfBlock", true),
            };
            let white = if p.black_is_1 { 0 } else { 0xFF };
            let all = ccitt::rows_in(&dec.data, &p, m, &mut |r| hand(r, p.columns, white, 0))?;
            Ok(all.then_some(white))
        }
        Some(b"JBIG2Decode") => {
            let globals = match parms.and_then(|p| p.get(b"JBIG2Globals")).map(resolve) {
                Some(Object::Stream(g)) => Some(decode_in(&g, resolve, m.spare(), m)?.data),
                _ => None,
            };
            let _globals = Hold::new(m, globals.as_ref().map_or(0, Vec::len))?;
            let (bm, all) = jbig2::page_in(&dec.data, globals.as_deref(), m)?;
            let _page = Hold::new(m, bm.data.len())?;
            for y in 0..bm.h {
                if !hand(bm.row(y), bm.w, 0xFF, 0xFF) {
                    break;
                }
            }
            Ok(all.then_some(0xFF))
        }
        _ => Err(Error::Unsupported("image codec")),
    }
}
