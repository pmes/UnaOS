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
// The Huffman decoder is the canonical count/symbol form from RFC 1951 §3.2.2 (the "puff" shape) with a lookup
// table over its first FAST_BITS bits (THUMB-FIRST-SCREEN, LEDGER SR1616: bit by bit was four fifths of a PNG's
// time); a longer code walks the counts as before. THE SOURCE'S CONTRACT: a byte is pulled only when the bits in hand
// do not settle the next code or field, never ahead, so at every return exactly ceil(bits used / 8) bytes were pulled
// (a git pack and an HTTP body go on past the stream). tests/inflate_differential.rs holds output, errors and pulls
// byte for byte against the bit-by-bit decoder this replaced.

use alloc::boxed::Box;
use alloc::vec;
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

/// A pull source of compressed bytes. `next()` returns `None` at end of input.
pub trait ByteSource {
    fn next(&mut self) -> Option<u8>;
    /// The bytes `next` would give from here, when the source holds them in memory: LOOKED AT, not pulled. Empty (the
    /// default): it cannot say, and every byte goes through `next`.
    fn ahead(&self) -> &[u8] {
        &[]
    }
    /// Pull `n` bytes of [`ByteSource::ahead`] at once (never more than it showed).
    fn skip(&mut self, n: usize) {
        for _ in 0..n {
            self.next();
        }
    }
}

/// A push sink for decompressed bytes.
pub trait Sink {
    /// True for a sink whose `push` never answers `Err`: the decoder may then hand it bytes in runs, since no
    /// refusal can come back to say at which byte (and how many source bytes in) to stop.
    const TAKES_ALL: bool = false;
    /// Consume one decompressed byte. `Err(())` aborts the whole inflate.
    fn push(&mut self, byte: u8) -> Result<(), ()>;
    /// Consume a run of them, in order: the same as pushing each (a sink that can take a run at once says so here).
    fn push_slice(&mut self, bytes: &[u8]) -> Result<(), ()> {
        for &b in bytes {
            self.push(b)?;
        }
        Ok(())
    }
}

// ── The bit reader ────────────────────────────────────────────────────────────────────────────
// DEFLATE packs codes LSB-first within each byte, except Huffman codes themselves, which are packed MSB-first: the
// lookup table is indexed by the bits as they arrive (a code reversed). Never more than 7 bits are left in hand
// between two reads, so `align` drops only the current byte's rest.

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

    /// One more byte into the bits in hand.
    #[inline]
    fn pull(&mut self) -> Result<(), InflateError> {
        let b = self.byte()? as u32;
        self.bit_buf |= b << self.bit_cnt;
        self.bit_cnt += 8;
        Ok(())
    }

    #[inline]
    fn bit(&mut self) -> Result<u32, InflateError> {
        self.bits(1)
    }

    /// `n` bits, LSB-first (RFC 1951 §3.1.1). `n <= 16`.
    #[inline]
    fn bits(&mut self, n: u32) -> Result<u32, InflateError> {
        while self.bit_cnt < n {
            self.pull()?;
        }
        let v = self.bit_buf & ((1 << n) - 1);
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(v)
    }

    /// Drop to the next byte boundary (stored blocks are byte-aligned).
    fn align(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
    }
}

// ── The Huffman decoder ───────────────────────────────────────────────────────────────────────

/// The lookup table's index bits: 1024 entries of 2 bytes (2 KiB, on the heap) a table, at most three tables at once.
const FAST_BITS: u32 = 10;

struct Huffman {
    /// For every [`FAST_BITS`]-bit prefix as it arrives: `symbol << 4 | length`, or 0 when its code is longer (or none).
    fast: Vec<u16>,
    /// `counts[len]` = how many symbols have a code of that bit length (index 0 unused).
    counts: [u16; 16],
    /// Symbols ordered by (code length, symbol) — the canonical order.
    symbols: Vec<u16>,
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
        // The first code of each length (RFC 1951 §3.2.2 step 2), then each symbol's: reversed into the table.
        let mut next = [0u16; 16];
        for len in 1..15 {
            next[len + 1] = (next[len] + counts[len]) << 1;
        }
        let mut fast = vec![0u16; 1 << FAST_BITS];
        let mut symbols = vec![0u16; used];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
                let l = l as u32;
                if l <= FAST_BITS {
                    let mut i = (next[l as usize].reverse_bits() >> (16 - l)) as usize;
                    while i < fast.len() {
                        fast[i] = (sym as u16) << 4 | l as u16;
                        i += 1 << l;
                    }
                }
                next[l as usize] += 1;
            }
        }
        Ok(Self { fast, counts, symbols })
    }

    /// Decode one symbol: from the table when the bits in hand settle its code, else one more byte and again.
    #[inline]
    fn decode<S: ByteSource>(&self, br: &mut BitReader<'_, S>) -> Result<u16, InflateError> {
        loop {
            let e = self.fast[(br.bit_buf & ((1 << FAST_BITS) - 1)) as usize];
            let l = (e & 15) as u32;
            if l != 0 && l <= br.bit_cnt {
                br.bit_buf >>= l;
                br.bit_cnt -= l;
                return Ok(e >> 4);
            }
            if br.bit_cnt >= FAST_BITS {
                return self.decode_long(br);
            }
            br.pull()?;
        }
    }

    /// The symbol whose code opens `bits` and its length; None when no code of 15 bits or fewer does.
    #[inline]
    fn of(&self, bits: u64) -> Option<(u32, u32)> {
        let e = self.fast[(bits & ((1 << FAST_BITS) - 1)) as usize] as u32;
        if e != 0 { Some((e >> 4, e & 15)) } else { self.of_long(bits) }
    }

    #[cold]
    fn of_long(&self, bits: u64) -> Option<(u32, u32)> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= (bits >> (len - 1) & 1) as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).map(|&s| (s as u32, len as u32));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }

    /// The same, a bit at a time: until the accumulated code falls inside the range of codes of the current length
    /// (RFC 1951 §3.2.2). A code longer than the table's index, or none.
    #[cold]
    fn decode_long<S: ByteSource>(&self, br: &mut BitReader<'_, S>) -> Result<u16, InflateError> {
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

const WINDOW: usize = 32 * 1024;

/// The 32 KiB history window plus the running gzip trailer state. Every produced byte passes through
/// here exactly once: into the window (so back-references can find it), into the CRC (gzip's alone: `CRC` is false for
/// zlib and a bare stream, whose reports never carried one), and into the caller's sink.
struct Window<'a, K: Sink, const CRC: bool> {
    buf: Box<[u8; WINDOW]>,
    pos: usize,
    produced: u64,
    crc: Crc32,
    sink: &'a mut K,
}

impl<'a, K: Sink, const CRC: bool> Window<'a, K, CRC> {
    fn new(sink: &'a mut K) -> Self {
        Self {
            // Zeroed on the heap: never a 32 KiB value on the stack first.
            buf: vec![0u8; WINDOW].into_boxed_slice().try_into().expect("WINDOW bytes"),
            pos: 0,
            produced: 0,
            crc: Crc32::new(),
            sink,
        }
    }

    #[inline]
    fn emit(&mut self, b: u8) -> Result<(), InflateError> {
        // The output budget, enforced at the ONE place every produced byte passes through — literal,
        // back-reference and stored-block bytes all land here, so there is no second path to miss.
        if self.produced >= MAX_OUTPUT {
            return Err(InflateError::OutputBudget);
        }
        self.buf[self.pos] = b;
        self.pos = (self.pos + 1) & (WINDOW - 1);
        self.produced += 1;
        if CRC {
            self.crc.update(&[b]);
        }
        self.sink.push(b).map_err(|_| InflateError::SinkRejected)
    }

    /// The `n` bytes just written to the window's end by [`run`]: into the CRC and the sink.
    #[inline]
    fn flush(&mut self, n: usize) -> Result<(), InflateError> {
        if n == 0 {
            return Ok(());
        }
        let run = &self.buf[self.pos..self.pos + n];
        if CRC {
            self.crc.update(run);
        }
        self.sink.push_slice(run).map_err(|_| InflateError::SinkRejected)?;
        self.pos = (self.pos + n) & (WINDOW - 1);
        self.produced += n as u64;
        Ok(())
    }

    /// Copy `len` bytes from `dist` back in the history. Overlapping copies are correct and
    /// intentional (that is how DEFLATE encodes runs): each byte is emitted before the next is read.
    fn copy(&mut self, dist: usize, len: usize) -> Result<(), InflateError> {
        if dist == 0 || dist as u64 > self.produced || dist > WINDOW {
            return Err(InflateError::BadDistance);
        }
        // The budget, as `emit` holds it: the bytes under it are produced, then the refusal.
        let fits = (MAX_OUTPUT - self.produced).min(len as u64) as usize;
        let (mut left, mut dist) = (fits, dist);
        while left > 0 {
            // A run that neither wraps the window nor reads a byte it has not written yet.
            let from = (self.pos + WINDOW - dist) & (WINDOW - 1);
            let n = left.min(dist).min(WINDOW - self.pos).min(WINDOW - from);
            self.buf.copy_within(from..from + n, self.pos);
            let run = &self.buf[self.pos..self.pos + n];
            if CRC {
                self.crc.update(run);
            }
            self.sink.push_slice(run).map_err(|_| InflateError::SinkRejected)?;
            self.pos = (self.pos + n) & (WINDOW - 1);
            self.produced += n as u64;
            left -= n;
            // A repeating run: what lies behind now holds the period twice, so twice as far back is the same bytes.
            if n == dist && 2 * dist <= WINDOW {
                dist *= 2;
            }
        }
        if fits < len { Err(InflateError::OutputBudget) } else { Ok(()) }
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
    let mut win = Window::<_, true>::new(sink);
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
fn deflate_body<S: ByteSource, K: Sink, const CRC: bool>(
    br: &mut BitReader<'_, S>,
    win: &mut Window<'_, K, CRC>,
) -> Result<(), InflateError> {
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
                let (lit, dist) = fixed_tables()?;
                inflate_block(br, win, &lit, &dist)?;
            }
            2 => {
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
    const TAKES_ALL: bool = K::TAKES_ALL;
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
    #[inline]
    fn push_slice(&mut self, bytes: &[u8]) -> Result<(), ()> {
        for run in bytes.chunks(ADLER_NMAX) {
            if self.since + run.len() > ADLER_NMAX {
                self.reduce();
            }
            // Sixteen at a time: b gains 16 a and each byte by how many sums it is in.
            let (sixteens, rest) = run.as_chunks::<16>();
            for c in sixteens {
                let (mut s, mut w) = (0u32, 0u32);
                for (i, &x) in c.iter().enumerate() {
                    s += x as u32;
                    w += (16 - i as u32) * x as u32;
                }
                self.b += 16 * self.a + w;
                self.a += s;
            }
            for &b in rest {
                self.a += b as u32;
                self.b += self.a;
            }
            self.since += run.len();
        }
        self.inner.push_slice(bytes)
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

    let mut win = Window::<_, false>::new(&mut adler_sink);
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
    let mut lengths = vec![0u8; total];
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
    let dist = Huffman::build(&lengths[hlit..], true)?;
    Ok((lit, dist))
}

fn inflate_block<S: ByteSource, K: Sink, const CRC: bool>(
    br: &mut BitReader<'_, S>,
    win: &mut Window<'_, K, CRC>,
    lit: &Huffman,
    dist: &Huffman,
) -> Result<(), InflateError> {
    if K::TAKES_ALL && run(br, win, lit, dist)? {
        return Ok(());
    }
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

/// THUMB-FIRST-SCREEN (SR1616): a block's symbols while the source shows at least 8 bytes ahead, for a sink that takes
/// all: 56 bits in hand at a time (a length, its extra bits, a distance and its own are at most 48), the bytes made
/// handed on in runs, when the window wraps and at the return. True at the block's end; false when the bytes ahead (or the output budget) run short, for the loop above to
/// finish at the same bit. The bytes looked at and not used are never pulled: at every return, an error's too, the
/// source stands at the byte after the last bit used.
fn run<S: ByteSource, K: Sink, const CRC: bool>(
    br: &mut BitReader<'_, S>,
    win: &mut Window<'_, K, CRC>,
    lit: &Huffman,
    dist: &Huffman,
) -> Result<bool, InflateError> {
    let (mut buf, mut cnt, mut at) = (br.bit_buf as u64, br.bit_cnt, 0usize);
    let mut n = 0usize; // bytes in the window, not yet handed on
    let data = br.src.ahead();
    let r = loop {
        let Some(w) = data.get(at..at + 8) else { break Ok(false) };
        if win.produced + n as u64 + 4 + 258 > MAX_OUTPUT {
            break Ok(false);
        }
        buf |= u64::from_le_bytes(w.try_into().unwrap()) << cnt;
        at += (63 - cnt as usize) >> 3;
        cnt |= 56;
        // Up to two literals, then the symbol after them: 15 + 15 bits leave 26, so a third symbol refills first.
        let Some((mut sym, mut l)) = lit.of(buf) else {
            cnt -= 15;
            break Err(InflateError::BadSymbol);
        };
        buf >>= l;
        cnt -= l;
        if sym < 256 {
            win.buf[(win.pos + n) & (WINDOW - 1)] = sym as u8;
            n += 1;
            if win.pos + n == WINDOW {
                if let Err(e) = win.flush(core::mem::take(&mut n)) {
                    break Err(e);
                }
            }
            // A second symbol only if it is a literal of the table (at most 10 bits): 41 bits were left.
            let e = lit.fast[(buf & ((1 << FAST_BITS) - 1)) as usize] as u32;
            if e == 0 || e >> 4 >= 256 {
                continue;
            }
            (sym, l) = (e >> 4, e & 15);
            buf >>= l;
            cnt -= l;
            win.buf[(win.pos + n) & (WINDOW - 1)] = sym as u8;
            n += 1;
            if win.pos + n == WINDOW {
                if let Err(e) = win.flush(core::mem::take(&mut n)) {
                    break Err(e);
                }
            }
            continue;
        }
        if sym == 256 {
            break Ok(true);
        }
        if sym > 285 {
            break Err(InflateError::BadSymbol);
        }
        let i = sym as usize - 257;
        let x = LEN_EXTRA[i] as u32;
        let len = LEN_BASE[i] as usize + (buf & ((1 << x) - 1)) as usize;
        buf >>= x;
        cnt -= x;
        let Some((d, l)) = dist.of(buf) else {
            cnt -= 15;
            break Err(InflateError::BadSymbol);
        };
        buf >>= l;
        cnt -= l;
        if d >= 30 {
            break Err(InflateError::BadSymbol);
        }
        let x = DIST_EXTRA[d as usize] as u32;
        let far = DIST_BASE[d as usize] as usize + (buf & ((1 << x) - 1)) as usize;
        buf >>= x;
        cnt -= x;
        let to = win.pos + n;
        if far <= to && to + len < WINDOW {
            // Wholly inside the window as it lies: copied there, handed on with the run.
            let (mut to, mut far, mut left) = (to, far, len);
            while left > 0 {
                let k = left.min(far);
                win.buf.copy_within(to - far..to - far + k, to);
                (to, left, far) = (to + k, left - k, 2 * far); // the run repeats: twice as far back is the same bytes
            }
            n += len;
            continue;
        }
        if let Err(e) = win.flush(core::mem::take(&mut n)).and_then(|()| win.copy(far, len)) {
            break Err(e);
        }
    };
    // The whole bytes in hand go back unpulled; the last byte's rest stays, as `bits` leaves it. (A stream that ends
    // inside `ahead` never pulls past it: `at` counts only bytes that were there.)
    let used = at - cnt as usize / 8;
    br.bit_cnt = cnt % 8;
    br.bit_buf = buf as u32 & ((1 << br.bit_cnt) - 1);
    br.src.skip(used);
    br.consumed += used as u64;
    win.flush(n)?;
    r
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
    let mut win = Window::<_, false>::new(sink);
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
    }
}
