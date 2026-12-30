// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFHOST-2 — a streaming gzip (RFC 1952) + DEFLATE (RFC 1951) decoder, no_std + alloc.
//
// WHY STREAMING, BOTH ENDS. `SRC.TGZ` is ~5.6 MiB compressed and expands to tens of megabytes of
// tar. The kernel heap is 48 MiB (`allocator::HEAP_SIZE`), shared with everything else, and the
// source tree only grows. So neither end of this pipe is ever buffered whole:
//
//   * INPUT is pulled a byte at a time from a `ByteSource` the caller drives — in practice a FAT
//     cluster-chunk reader that also feeds the SHA-256 as it goes, so the file is read exactly once
//     for both the digest and the walk.
//   * OUTPUT is pushed a byte at a time into a `Sink` — in practice the tar walker, which only ever
//     holds one 512-byte block. The only sizeable allocation here is the mandatory 32 KiB DEFLATE
//     history window, plus the per-block Huffman tables.
//
// Streaming bounds MEMORY, not WORK, and the input is untrusted — see [`MAX_OUTPUT`] for the second
// bound, which is the one that keeps a compression bomb from turning a service pass into a stall.
//
// The Huffman decoder is the canonical count/symbol form from RFC 1951 §3.2.2 (the "puff" shape):
// decode bit-by-bit, comparing against the running count of codes of each length. It is not the
// fastest possible decoder — a real one would use a lookup table — but it is short enough to audit
// line by line, which is what a self-hosting rung needs from its first decompressor.

use alloc::vec::Vec;

use crate::crc::Crc32;

/// Everything that can go wrong between "the file is on the volume" and "the member list is real".
/// Each variant names a distinct falsifiable claim, so a FAIL line can say WHICH one broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InflateError {
    /// The source ran out of bytes mid-stream.
    TruncatedInput,
    /// Not a gzip member: bad magic, or a compression method other than DEFLATE.
    BadGzipHeader,
    /// A reserved DEFLATE block type (BTYPE=3), or a stored block whose LEN/~LEN disagree.
    BadBlock,
    /// A Huffman code table that is over-subscribed or incomplete where completeness is required.
    BadHuffmanTable,
    /// A symbol that decodes to no code in the active table.
    BadSymbol,
    /// A back-reference pointing further back than the bytes produced so far.
    BadDistance,
    /// The gzip trailer's CRC-32 or ISIZE disagrees with what we actually produced.
    TrailerMismatch,
    /// The stream tried to produce more than [`MAX_OUTPUT`] bytes — see that constant.
    OutputBudget,
    /// The sink refused a byte (the tar walker rejecting a malformed member).
    SinkRejected,
    /// FACET: not a zlib stream (RFC 1950 §2.2) — a compression method other than DEFLATE, a window
    /// size above 32 KiB, a preset dictionary we cannot supply, or a header whose FCHECK is wrong.
    BadZlibHeader,
    /// FACET: the zlib trailer's Adler-32 disagrees with what we actually produced. Distinct from
    /// [`InflateError::TrailerMismatch`] so a PNG's refusal names the checksum that failed rather
    /// than borrowing gzip's wording for a container it never had.
    AdlerMismatch,
    /// PIXELSIZE (SR10621): no room for the 32 KiB window.
    OutOfMemory,
}

/// The hard ceiling on decompressed output, and the one bound this decoder needs that RFC 1951 does
/// not give it.
///
/// MEMORY was never the exposure: nothing here accumulates with output (32 KiB window, one 512-byte
/// tar block, no growing buffer), and that property is what the module header claims. WORK was. The
/// input is an untrusted file — anyone who can write to the boot volume stages it — and DEFLATE's
/// maximum expansion is ~1032:1, so a *valid* stream can ask for effectively unbounded decoding from
/// a small file. Measured on the host harness with the identical sources: a 948 KiB gzip of zeros
/// (`head -c 1000000000 /dev/zero | gzip -9`) inflates to exactly 1 GB and every byte of it is
/// honestly produced — trailer CRC and ISIZE both check out, so no downstream claim can reject it.
/// At the fixture's own ~9 MiB the same ratio buys ~9.4 GB. `verify_source_once` is a synchronous,
/// non-yielding call inside a storage-service pass, so "unbounded decode" reads on the wire as a
/// device-service loop that stopped.
///
/// 512 MiB is ~17x the current payload (30.3 MB at base `3bc0ead0`) — deliberately generous, because
/// a ceiling that a growing tree grows into becomes a false FAIL, and the tree only grows. It is a
/// falsifiable claim either way: over it, the walk stops and says so by name.
pub const MAX_OUTPUT: u64 = 512 * 1024 * 1024;

/// PIXELSIZE (SR10621): the most bytes `n` bytes of DEFLATE can make: a match is at least 2 bits (a 1-bit length code, a
/// 1-bit distance code) and at most 258 bytes, 1032 to the byte.
pub const fn most_from(n: usize) -> usize {
    n.saturating_mul(1032)
}

/// PIXELSIZE (SR10621): the dynamic blocks a stream may have whatever its length.
const BLOCKS_FREE: u64 = 4096;

/// A pull source of compressed bytes. `next()` returns `None` at end of input.
pub trait ByteSource {
    fn next(&mut self) -> Option<u8>;
}

/// A push sink for decompressed bytes.
pub trait Sink {
    /// Consume one decompressed byte. `Err(())` aborts the whole inflate.
    fn push(&mut self, byte: u8) -> Result<(), ()>;
    /// PIXELSIZE (SR10620): the bytes it may be given: more than [`MAX_OUTPUT`] for a sink that keeps its own budget of work.
    fn most(&self) -> u64 {
        MAX_OUTPUT
    }
}

impl<S: ByteSource + ?Sized> ByteSource for &mut S {
    #[inline]
    fn next(&mut self) -> Option<u8> {
        (**self).next()
    }
}

// ── The bit reader ────────────────────────────────────────────────────────────────────────────
// DEFLATE packs codes LSB-first within each byte, except Huffman codes themselves, which are packed
// MSB-first as bits but are ACCUMULATED here one bit at a time by the decoder — so this reader only
// ever needs the LSB-first primitive.

struct BitReader<'a, S: ByteSource> {
    src: &'a mut S,
    bit_buf: u32,
    bit_cnt: u32,
    /// Total compressed bytes consumed — used only for the honest "how far did we get" report.
    consumed: u64,
}

impl<'a, S: ByteSource> BitReader<'a, S> {
    fn new(src: &'a mut S) -> Self {
        Self { src, bit_buf: 0, bit_cnt: 0, consumed: 0 }
    }

    #[inline]
    fn byte(&mut self) -> Result<u8, InflateError> {
        match self.src.next() {
            Some(b) => {
                self.consumed += 1;
                Ok(b)
            }
            None => Err(InflateError::TruncatedInput),
        }
    }

    #[inline]
    fn bit(&mut self) -> Result<u32, InflateError> {
        if self.bit_cnt == 0 {
            self.bit_buf = self.byte()? as u32;
            self.bit_cnt = 8;
        }
        let b = self.bit_buf & 1;
        self.bit_buf >>= 1;
        self.bit_cnt -= 1;
        Ok(b)
    }

    /// `n` bits, LSB-first (RFC 1951 §3.1.1). `n <= 16`.
    fn bits(&mut self, n: u32) -> Result<u32, InflateError> {
        let mut v = 0u32;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Ok(v)
    }

    /// Drop to the next byte boundary (stored blocks are byte-aligned).
    fn align(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
    }
}

// ── The Huffman decoder ───────────────────────────────────────────────────────────────────────

struct Huffman {
    /// `counts[len]` = how many symbols have a code of that bit length (index 0 unused).
    counts: [u16; 16],
    /// Symbols ordered by (code length, symbol) — the canonical order.
    symbols: [u16; 288],
}

impl Huffman {
    /// Build from a code-length-per-symbol table. `allow_incomplete` exists for the one legal
    /// incomplete case in RFC 1951: a distance table with a single used code (or none at all, in a
    /// block that emits only literals).
    fn build(lengths: &[u8], allow_incomplete: bool) -> Result<Self, InflateError> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize > 15 {
                return Err(InflateError::BadHuffmanTable);
            }
            counts[l as usize] += 1;
        }
        counts[0] = 0; // symbols with length 0 are simply absent

        // Kraft check: `left` is the number of unused codes at each length. Negative = over-
        // subscribed (always fatal); positive at the end = incomplete (fatal unless allowed).
        let mut left: i32 = 1;
        for len in 1..16 {
            left <<= 1;
            left -= counts[len] as i32;
            if left < 0 {
                return Err(InflateError::BadHuffmanTable);
            }
        }
        let used: usize = counts[1..].iter().map(|&c| c as usize).sum();
        if left > 0 && !(allow_incomplete && used <= 1) {
            return Err(InflateError::BadHuffmanTable);
        }

        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + counts[len];
        }
        let mut symbols = [0u16; 288];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    /// Decode one symbol, consuming bits until the accumulated code falls inside the range of codes
    /// of the current length (RFC 1951 §3.2.2).
    fn decode<S: ByteSource>(&self, br: &mut BitReader<'_, S>) -> Result<u16, InflateError> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= br.bit()? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                let idx = (index + (code - first)) as usize;
                return self.symbols.get(idx).copied().ok_or(InflateError::BadSymbol);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(InflateError::BadSymbol)
    }
}

// RFC 1951 §3.2.5 — length codes 257..285 and distance codes 0..29.
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
/// The order the code-length code lengths arrive in for a dynamic block (RFC 1951 §3.2.7).
const CLEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

pub(crate) const WINDOW: usize = 32 * 1024;

/// The 32 KiB history window plus the running gzip trailer state. Every produced byte passes through
/// here exactly once: into the window (so back-references can find it), into the CRC, and into the
/// caller's sink.
struct Window<'a, K: Sink> {
    buf: Vec<u8>,
    pos: usize,
    produced: u64,
    crc: Crc32,
    most: u64,
    sink: &'a mut K,
}

impl<'a, K: Sink> Window<'a, K> {
    /// PIXELSIZE (SR10621): the window is made on the heap and fallibly (a boxed array may cross the caller's stack first,
    /// half of a kernel task's).
    fn new(sink: &'a mut K) -> Result<Self, InflateError> {
        let mut buf = Vec::new();
        buf.try_reserve_exact(WINDOW).map_err(|_| InflateError::OutOfMemory)?;
        buf.resize(WINDOW, 0);
        Ok(Self { buf, pos: 0, produced: 0, crc: Crc32::new(), most: sink.most(), sink })
    }

    #[inline]
    fn emit(&mut self, b: u8) -> Result<(), InflateError> {
        // The output budget, enforced at the ONE place every produced byte passes through — literal,
        // back-reference and stored-block bytes all land here, so there is no second path to miss.
        if self.produced >= self.most {
            return Err(InflateError::OutputBudget);
        }
        crate::steps::tick(1);
        self.buf[self.pos] = b;
        self.pos = (self.pos + 1) & (WINDOW - 1);
        self.produced += 1;
        self.crc.update(&[b]);
        self.sink.push(b).map_err(|_| InflateError::SinkRejected)
    }

    /// Copy `len` bytes from `dist` back in the history. Overlapping copies are correct and
    /// intentional (that is how DEFLATE encodes runs): each byte is emitted before the next is read.
    fn copy(&mut self, dist: usize, len: usize) -> Result<(), InflateError> {
        if dist == 0 || dist as u64 > self.produced || dist > WINDOW {
            return Err(InflateError::BadDistance);
        }
        for _ in 0..len {
            let b = self.buf[(self.pos + WINDOW - dist) & (WINDOW - 1)];
            self.emit(b)?;
        }
        Ok(())
    }
}

/// What a completed walk of one gzip member produced.
pub struct GzipReport {
    /// Decompressed byte count (checked against the gzip trailer's ISIZE, mod 2^32).
    pub uncompressed: u64,
    /// Compressed bytes consumed, including the header and trailer.
    pub compressed: u64,
    /// CRC-32 of the decompressed stream, checked against the trailer.
    pub crc: u32,
}

/// Decompress one gzip member from `src`, pushing every decompressed byte into `sink`.
///
/// The gzip trailer is CHECKED, not merely skipped: a decoder that silently produced garbage would
/// still be internally consistent, but it could not also reproduce the CRC-32 and length the packer
/// stamped. That check is what makes `files=` on the witness line a claim about the real tree rather
/// than about whatever this decoder happened to emit.
pub fn gunzip<S: ByteSource, K: Sink>(
    src: &mut S,
    sink: &mut K,
) -> Result<GzipReport, InflateError> {
    let mut br = BitReader::new(src);

    // --- RFC 1952 §2.3 header ---
    if br.byte()? != 0x1F || br.byte()? != 0x8B {
        return Err(InflateError::BadGzipHeader);
    }
    if br.byte()? != 0x08 {
        // CM: only DEFLATE is defined.
        return Err(InflateError::BadGzipHeader);
    }
    let flg = br.byte()?;
    for _ in 0..6 {
        br.byte()?; // MTIME(4) + XFL + OS
    }
    if flg & 0x04 != 0 {
        // FEXTRA
        let xlen = br.byte()? as u32 | ((br.byte()? as u32) << 8);
        for _ in 0..xlen {
            br.byte()?;
        }
    }
    if flg & 0x08 != 0 {
        // FNAME, NUL-terminated
        while br.byte()? != 0 {}
    }
    if flg & 0x10 != 0 {
        // FCOMMENT, NUL-terminated
        while br.byte()? != 0 {}
    }
    if flg & 0x02 != 0 {
        // FHCRC
        br.byte()?;
        br.byte()?;
    }

    // --- RFC 1951 deflate stream ---
    let mut win = Window::new(sink)?;
    deflate_body(&mut br, &mut win)?;

    // --- RFC 1952 §2.3.1 trailer: CRC32 then ISIZE, both little-endian ---
    br.align();
    let produced = win.produced;
    let got_crc = win.crc.finish();
    let mut want_crc = 0u32;
    for i in 0..4 {
        want_crc |= (br.byte()? as u32) << (8 * i);
    }
    let mut want_isize = 0u32;
    for i in 0..4 {
        want_isize |= (br.byte()? as u32) << (8 * i);
    }
    if got_crc != want_crc || want_isize != (produced as u32) {
        return Err(InflateError::TrailerMismatch);
    }

    Ok(GzipReport {
        uncompressed: produced,
        compressed: br.consumed,
        crc: got_crc,
    })
}

/// The RFC 1951 block loop, from the first `BFINAL` bit to the end of the last block, leaving the bit
/// reader positioned on the first bit after it.
///
/// LIFTED OUT OF [`gunzip`] BY FACET, verbatim and with no behaviour change, for one reason: the PNG
/// viewer needs the SAME decoder behind a zlib (RFC 1950) wrapper instead of a gzip (RFC 1952) one,
/// and the two containers differ ONLY in their header and trailer. A second copy of this loop would
/// be a second decoder to audit and a second place for a back-reference bug to hide, which is exactly
/// what the module header's "short enough to audit line by line" claim is worth protecting. The
/// wrappers stay separate — they check different checksums and must say so by name.
fn deflate_body<S: ByteSource, K: Sink>(
    br: &mut BitReader<'_, S>,
    win: &mut Window<'_, K>,
) -> Result<(), InflateError> {
    let mut blocks = 0u64;
    let mut fixed: Option<(Huffman, Huffman)> = None; // PIXELSIZE (SR10621): built once a stream; an empty fixed block is 10 bits
    loop {
        let last = br.bit()?;
        let btype = br.bits(2)?;
        match btype {
            0 => {
                br.align();
                let len = br.byte()? as u32 | ((br.byte()? as u32) << 8);
                let nlen = br.byte()? as u32 | ((br.byte()? as u32) << 8);
                if len != (!nlen & 0xFFFF) {
                    return Err(InflateError::BadBlock);
                }
                for _ in 0..len {
                    let b = br.byte()?;
                    win.emit(b)?;
                }
            }
            1 => {
                if fixed.is_none() {
                    fixed = Some(fixed_tables()?);
                }
                if let Some((lit, dist)) = &fixed {
                    inflate_block(br, win, lit, dist)?;
                }
            }
            2 => {
                crate::steps::tick(512);
                // PIXELSIZE (SR10621): its code tables are about a microsecond, and twelve bytes that make nothing can ask
                // for them. No encoder's blocks are 32 bytes on average: the tables alone are longer.
                blocks += 1;
                if blocks > BLOCKS_FREE + br.consumed / 32 {
                    return Err(InflateError::BadBlock);
                }
                let (lit, dist) = dynamic_tables(br)?;
                inflate_block(br, win, &lit, &dist)?;
            }
            _ => return Err(InflateError::BadBlock),
        }
        if last == 1 {
            return Ok(());
        }
    }
}

/// What a completed walk of one zlib stream produced. The gzip twin of this is [`GzipReport`]; the
/// checksum is the container's own, so the field is named for it rather than for "the checksum".
pub struct ZlibReport {
    /// Decompressed byte count.
    pub uncompressed: u64,
    /// Compressed bytes consumed, including the 2-byte header and the 4-byte trailer.
    pub compressed: u64,
    /// Adler-32 of the decompressed stream, checked against the trailer.
    pub adler: u32,
}

/// A sink that Adler-32s every byte on its way through to the real one.
///
/// The checksum lives HERE rather than in [`Window`] because [`Window`] is on `gunzip`'s hot path and
/// gzip does not want an Adler: a field added there would cost every SELFHOST-2 byte a second
/// accumulator for a container it never uses. Wrapping is free when nobody wraps.
struct AdlerSink<'a, K: Sink> {
    inner: &'a mut K,
    a: u32,
    b: u32,
    /// Bytes absorbed since the last reduction — see [`ADLER_NMAX`].
    since: usize,
}

/// The classic zlib `NMAX`: the largest `n` for which `b` cannot overflow `u32` before a reduction.
/// Reducing per byte would cost two divisions per pixel byte over a ~6.9 MB screenshot; this makes it
/// two per 5552.
const ADLER_NMAX: usize = 5552;
/// Adler-32's modulus — the largest prime below 65536 (RFC 1950 §9).
const ADLER_BASE: u32 = 65521;

impl<'a, K: Sink> AdlerSink<'a, K> {
    fn new(inner: &'a mut K) -> Self {
        Self { inner, a: 1, b: 0, since: 0 }
    }

    #[inline]
    fn reduce(&mut self) {
        self.a %= ADLER_BASE;
        self.b %= ADLER_BASE;
        self.since = 0;
    }

    fn finish(&mut self) -> u32 {
        self.reduce();
        (self.b << 16) | self.a
    }
}

impl<K: Sink> Sink for AdlerSink<'_, K> {
    #[inline]
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        self.a += byte as u32;
        self.b += self.a;
        self.since += 1;
        if self.since >= ADLER_NMAX {
            self.reduce();
        }
        self.inner.push(byte)
    }
    fn most(&self) -> u64 {
        self.inner.most()
    }
}

/// Decompress one zlib stream (RFC 1950) from `src`, pushing every decompressed byte into `sink`.
///
/// FACET's entry, and deliberately a SIBLING of [`gunzip`] rather than a second decoder: PNG's IDAT
/// payload is a zlib stream, which is the identical DEFLATE body between a 2-byte header and a
/// 4-byte big-endian Adler-32 instead of gzip's 10-byte header and 8-byte CRC/ISIZE trailer.
/// [`deflate_body`] is the shared half.
///
/// THE TRAILER IS CHECKED, for [`gunzip`]'s reason restated in this container's terms: a decoder that
/// produced garbage would still be internally consistent, but it could not also reproduce the
/// Adler-32 the encoder stamped over the ORIGINAL bytes. That check is what makes `[facet] decoded
/// … inflate=OK` a claim about the image on the medium rather than about whatever this decoder
/// happened to emit — and it is why a corrupted IDAT surfaces as a named refusal instead of as
/// plausible-looking noise on the glass.
///
/// The 32 KiB window bound is asserted rather than assumed: RFC 1950's `CINFO` may name a window up
/// to 32 KiB and no more, and [`WINDOW`] is exactly that, so a stream claiming more is refused at the
/// header instead of silently mis-resolving a back-reference later.
pub fn zlib_inflate<S: ByteSource, K: Sink>(
    src: &mut S,
    sink: &mut K,
) -> Result<ZlibReport, InflateError> {
    let mut adler_sink = AdlerSink::new(sink);
    let mut br = BitReader::new(src);

    // --- RFC 1950 §2.2 header: CMF then FLG ---
    let cmf = br.byte()?;
    let flg = br.byte()?;
    if cmf & 0x0F != 8 {
        return Err(InflateError::BadZlibHeader); // CM: only DEFLATE is defined
    }
    if (cmf >> 4) > 7 {
        return Err(InflateError::BadZlibHeader); // CINFO > 7 => a window larger than 32 KiB
    }
    if ((cmf as u32) << 8 | flg as u32) % 31 != 0 {
        return Err(InflateError::BadZlibHeader); // FCHECK
    }
    if flg & 0x20 != 0 {
        return Err(InflateError::BadZlibHeader); // FDICT: we have no preset dictionary to supply
    }

    let mut win = Window::new(&mut adler_sink)?;
    deflate_body(&mut br, &mut win)?;
    let produced = win.produced;
    drop(win);

    // --- RFC 1950 §2.2 trailer: ADLER32, BIG-endian (gzip's is little — this is the trap) ---
    br.align();
    let mut want = 0u32;
    for _ in 0..4 {
        want = (want << 8) | br.byte()? as u32;
    }
    let got = adler_sink.finish();
    if got != want {
        return Err(InflateError::AdlerMismatch);
    }

    Ok(ZlibReport { uncompressed: produced, compressed: br.consumed, adler: got })
}

fn fixed_tables() -> Result<(Huffman, Huffman), InflateError> {
    let mut lit = [0u8; 288];
    for (i, l) in lit.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    // 32 five-bit distance codes, not 30: the fixed table is DEFINED over 32 slots (RFC 1951 §3.2.6),
    // and building it that way keeps it complete so the strict Kraft check above stays strict. Codes
    // 30 and 31 can never legally appear; `inflate_block` rejects them on decode.
    let dist = [5u8; 32];
    Ok((Huffman::build(&lit, false)?, Huffman::build(&dist, false)?))
}

fn dynamic_tables<S: ByteSource>(
    br: &mut BitReader<'_, S>,
) -> Result<(Huffman, Huffman), InflateError> {
    let hlit = br.bits(5)? as usize + 257;
    let hdist = br.bits(5)? as usize + 1;
    let hclen = br.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(InflateError::BadHuffmanTable);
    }

    let mut clen = [0u8; 19];
    for i in 0..hclen {
        clen[CLEN_ORDER[i]] = br.bits(3)? as u8;
    }
    let clen_tab = Huffman::build(&clen, false)?;

    // The code-length alphabet encodes the two real tables back to back.
    let total = hlit + hdist;
    let mut lengths = [0u8; 286 + 30];
    let mut i = 0usize;
    while i < total {
        let sym = clen_tab.decode(br)?;
        match sym {
            0..=15 => {
                lengths[i] = sym as u8;
                i += 1;
            }
            16 => {
                // Repeat the PREVIOUS length 3..6 times — illegal as the first symbol.
                if i == 0 {
                    return Err(InflateError::BadHuffmanTable);
                }
                let prev = lengths[i - 1];
                let n = 3 + br.bits(2)? as usize;
                if i + n > total {
                    return Err(InflateError::BadHuffmanTable);
                }
                for _ in 0..n {
                    lengths[i] = prev;
                    i += 1;
                }
            }
            17 | 18 => {
                let n = if sym == 17 {
                    3 + br.bits(3)? as usize
                } else {
                    11 + br.bits(7)? as usize
                };
                if i + n > total {
                    return Err(InflateError::BadHuffmanTable);
                }
                i += n; // lengths are already 0
            }
            _ => return Err(InflateError::BadSymbol),
        }
    }

    let lit = Huffman::build(&lengths[..hlit], false)?;
    // A block that emits only literals legally carries a degenerate distance table.
    let dist = Huffman::build(&lengths[hlit..total], true)?;
    Ok((lit, dist))
}

fn inflate_block<S: ByteSource, K: Sink>(
    br: &mut BitReader<'_, S>,
    win: &mut Window<'_, K>,
    lit: &Huffman,
    dist: &Huffman,
) -> Result<(), InflateError> {
    loop {
        let sym = lit.decode(br)?;
        match sym {
            0..=255 => win.emit(sym as u8)?,
            256 => return Ok(()), // end of block
            257..=285 => {
                let idx = (sym - 257) as usize;
                let len = LEN_BASE[idx] as usize + br.bits(LEN_EXTRA[idx] as u32)? as usize;
                let dsym = dist.decode(br)? as usize;
                if dsym >= 30 {
                    return Err(InflateError::BadSymbol);
                }
                let d = DIST_BASE[dsym] as usize + br.bits(DIST_EXTRA[dsym] as u32)? as usize;
                win.copy(d, len)?;
            }
            _ => return Err(InflateError::BadSymbol),
        }
    }
}

/// A human-readable reason for a FAIL line.
/// What a completed raw DEFLATE (RFC 1951, no container) walk produced.
pub struct RawReport {
    /// Decompressed byte count.
    pub uncompressed: u64,
    /// Compressed bytes consumed.
    pub compressed: u64,
}

/// Decompress one bare RFC 1951 stream (no zlib/gzip wrapper) from `src` into `sink`.
///
/// HTTPCORE (SR51): the third sibling over the ONE [`deflate_body`]. HTTP's `deflate` content-coding is
/// defined as zlib (RFC 9110 §8.4.1.2), but servers that send a bare DEFLATE stream under that name exist,
/// so `http_core` tries [`zlib_inflate`] first and falls back here only when the zlib header is refused —
/// exactly what browsers do. There is no checksum to check: the container is the one that carries it.
pub fn inflate_raw<S: ByteSource, K: Sink>(src: &mut S, sink: &mut K) -> Result<RawReport, InflateError> {
    let mut br = BitReader::new(src);
    let mut win = Window::new(sink)?;
    deflate_body(&mut br, &mut win)?;
    Ok(RawReport { uncompressed: win.produced, compressed: br.consumed })
}

pub fn inflate_reason(e: InflateError) -> &'static str {
    match e {
        InflateError::TruncatedInput => "input ended mid-stream",
        InflateError::BadGzipHeader => "not a gzip/DEFLATE member",
        InflateError::BadBlock => "malformed deflate block",
        InflateError::BadHuffmanTable => "malformed huffman table",
        InflateError::BadSymbol => "undecodable symbol",
        InflateError::BadDistance => "back-reference past the window",
        InflateError::TrailerMismatch => "gzip trailer crc/isize mismatch",
        InflateError::OutputBudget => "decompressed output exceeded the 512 MiB budget",
        InflateError::SinkRejected => "tar walk rejected the stream",
        InflateError::BadZlibHeader => "not a zlib/DEFLATE stream",
        InflateError::AdlerMismatch => "zlib trailer adler-32 mismatch",
        InflateError::OutOfMemory => "no room for the 32 KiB window",
    }
}
